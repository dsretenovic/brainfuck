//! Running: a tape of cells, a pointer, and the steps of a program.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::num::NonZeroUsize;

use crate::program::{Action, Program, Step, Transfer};

/// How many bits a cell has. Its value wraps around at both ends.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CellSize {
    #[default]
    Bits8,
    Bits16,
    Bits32,
}

/// What `,` does to the cell once the input has ended.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Eof {
    #[default]
    Zero,
    MinusOne,
    Unchanged,
}

/// Enough for programs that need far more than the classic 30,000 cells, and
/// still few enough that one running away to the right soon stops.
pub const DEFAULT_TAPE: NonZeroUsize = NonZeroUsize::new(10_000_000).unwrap();

/// The choices Brainfuck leaves to its implementations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Settings {
    pub cell_size: CellSize,
    pub eof: Eof,
    /// How many cells the tape has. The pointer starts at the first one.
    pub tape: NonZeroUsize,
    /// Whether the ends of the tape are joined.
    pub wrap: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cell_size: CellSize::default(),
            eof: Eof::default(),
            tape: DEFAULT_TAPE,
            wrap: false,
        }
    }
}

/// Why a program stopped before its end.
#[derive(Debug)]
pub enum Stop {
    /// The `<` at this offset in the source moved left of the first cell.
    BeforeTape(usize),
    /// The `>` at this offset in the source moved right of the last cell.
    AfterTape(usize),
    Input(io::Error),
    Output(io::Error),
}

/// Runs a program from start to end.
pub fn run(
    program: &Program,
    settings: &Settings,
    input: &mut dyn Read,
    output: &mut dyn Write,
) -> Result<(), Stop> {
    let result = match settings.cell_size {
        CellSize::Bits8 => execute::<u8>(program, settings, input, output),
        CellSize::Bits16 => execute::<u16>(program, settings, input, output),
        CellSize::Bits32 => execute::<u32>(program, settings, input, output),
    };
    // What a program printed before it stopped still has to come out.
    let flushed = output.flush().map_err(Stop::Output);
    result.and(flushed)
}

fn execute<C: Cell>(
    program: &Program,
    settings: &Settings,
    input: &mut dyn Read,
    output: &mut dyn Write,
) -> Result<(), Stop> {
    let zero = C::default();
    let mut input = Input::new(input);
    let mut tape = Tape::<C>::new(settings);
    let mut pointer = 0;
    let mut next = 0;
    let mut step = program.steps.first();
    // A jump fetches its own next step instead of sharing the fetch at the end
    // of the loop. That makes it a branch the processor can predict, where one
    // shared fetch would wait for the cell every time: half the speed.
    while let Some(&Step { by, action }) = step {
        let moved = |tape: &Tape<C>, pointer| {
            tape.shift(pointer, by)
                .map_err(|edge| edge.stop(program.offset(next)))
        };
        pointer = moved(&tape, pointer)?;
        let cell = &mut tape.cells[pointer];
        match action {
            Action::Stay => {}
            Action::Add(amount) => *cell = cell.plus(amount),
            Action::Output => output.write_all(&[cell.low_byte()]).map_err(Stop::Output)?,
            Action::Input => match (input.next(output)?, settings.eof) {
                (Some(byte), _) => *cell = C::from(byte),
                (None, Eof::Zero) => *cell = zero,
                (None, Eof::MinusOne) => *cell = zero.plus(u32::MAX),
                (None, Eof::Unchanged) => {}
            },
            Action::Open(end) => {
                if *cell == zero {
                    next = end + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
            // A loop that only moves, such as `[>>]`, looks for a 0 right here.
            Action::Close(start) if start + 1 == next => {
                while tape.cells[pointer] != zero {
                    pointer = moved(&tape, pointer)?;
                }
            }
            Action::Close(start) => {
                if *cell != zero {
                    next = start + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
            Action::Transfer(index) => {
                let transfer = &program.transfers[index];
                // Without the shortcut, the loop's own steps come next.
                if *cell == zero || tape.transfer(pointer, transfer) {
                    next = transfer.end + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
        }
        next += 1;
        step = program.steps.get(next);
    }
    Ok(())
}

/// A cell's value: an unsigned number that wraps around.
trait Cell: Copy + Default + PartialEq + From<u8> {
    fn plus(self, amount: u32) -> Self;
    fn times(self, factor: u32) -> u32;
    fn low_byte(self) -> u8;
}

macro_rules! cell {
    ($($size:ty),*) => {$(
        impl Cell for $size {
            fn plus(self, amount: u32) -> Self {
                self.wrapping_add(amount as Self)
            }

            fn times(self, factor: u32) -> u32 {
                u32::from(self).wrapping_mul(factor)
            }

            fn low_byte(self) -> u8 {
                self as u8
            }
        }
    )*};
}

cell!(u8, u16, u32);

/// The cells, and what happens at their ends.
struct Tape<C> {
    cells: Vec<C>,
    wrap: bool,
}

/// The end of the tape a move ran into, after this many moves that were fine.
enum Edge {
    Left(usize),
    Right(usize),
}

impl Edge {
    fn stop(self, offset: usize) -> Stop {
        match self {
            Self::Left(moves) => Stop::BeforeTape(offset + moves),
            Self::Right(moves) => Stop::AfterTape(offset + moves),
        }
    }
}

impl<C: Cell> Tape<C> {
    /// `vec!` asks the system for zeros, which it only provides where the
    /// program goes. That's why a long tape costs nothing.
    fn new(settings: &Settings) -> Self {
        Self {
            cells: vec![C::default(); settings.tape.get()],
            wrap: settings.wrap,
        }
    }

    /// Where the pointer is after a move.
    #[inline]
    fn shift(&self, pointer: usize, by: isize) -> Result<usize, Edge> {
        // Left of the first cell wraps to a huge number, so one test is enough.
        let to = pointer.wrapping_add_signed(by);
        if to < self.cells.len() {
            Ok(to)
        } else {
            self.shift_past_end(pointer, by)
        }
    }

    #[cold]
    #[inline(never)]
    fn shift_past_end(&self, pointer: usize, by: isize) -> Result<usize, Edge> {
        let size = self.cells.len();
        if self.wrap {
            let to = pointer as i128 + by as i128;
            Ok(to.rem_euclid(size as i128) as usize)
        } else if by < 0 {
            Err(Edge::Left(pointer))
        } else {
            Err(Edge::Right(size - 1 - pointer))
        }
    }

    /// Does a whole loop at once, or says it can't because the loop goes past
    /// an end of the tape.
    #[inline]
    fn transfer(&mut self, pointer: usize, transfer: &Transfer) -> bool {
        let on_tape = |distance| pointer.wrapping_add_signed(distance) < self.cells.len();
        if !on_tape(transfer.left) || !on_tape(transfer.right) {
            return false;
        }
        let value = std::mem::take(&mut self.cells[pointer]);
        for &(distance, factor) in &transfer.adds {
            let cell = &mut self.cells[pointer.wrapping_add_signed(distance)];
            *cell = cell.plus(value.times(factor));
        }
        true
    }
}

/// The program's input, one byte at a time.
struct Input<'a> {
    reader: BufReader<&'a mut dyn Read>,
    ended: bool,
}

impl<'a> Input<'a> {
    fn new(input: &'a mut dyn Read) -> Self {
        Self {
            reader: BufReader::new(input),
            ended: false,
        }
    }

    /// The next byte, or nothing once the input has ended. On a terminal the
    /// end is only a key press, so it's remembered rather than asked for again.
    fn next(&mut self, output: &mut dyn Write) -> Result<Option<u8>, Stop> {
        if self.ended {
            return Ok(None);
        }
        if self.reader.buffer().is_empty() {
            // Reading can wait for an answer to what the program just printed.
            output.flush().map_err(Stop::Output)?;
        }
        let byte = loop {
            match self.reader.fill_buf() {
                Ok(bytes) => break bytes.first().copied(),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(Stop::Input(error)),
            }
        };
        self.reader.consume(usize::from(byte.is_some()));
        self.ended = byte.is_none();
        Ok(byte)
    }
}
