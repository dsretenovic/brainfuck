//! Running: a tape of cells, a pointer, and the steps of a program.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::num::NonZeroUsize;

use crate::program::nest::Nest;
use crate::program::{Action, Program, Step, Transfer};

mod nest;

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
    interpret::<C, false>(
        program,
        settings.eof,
        &mut Input::new(input),
        output,
        Tape::<C>::new(settings),
        (0, 0),
        &mut LoopCache::default(),
    )
    .map(|_| ())
}

/// How many steps a loop takes with these cells, up to a limit.
#[cold]
fn steps_taken<C: Cell>(program: &Program, nest: &Nest, cells: &[C], pointer: usize) -> u32 {
    const LIMIT: u32 = 256;
    let tape = Tape {
        cells: cells.to_vec(),
        wrap: false,
    };
    let left = interpret::<C, true>(
        program,
        Eof::Zero,
        &mut Input::new(&mut io::empty()),
        &mut io::sink(),
        tape,
        (pointer, nest.start + 1),
        &mut LoopCache {
            limit: LIMIT,
            until: nest.end + 1,
            ..LoopCache::default()
        },
    );
    left.map_or(LIMIT, |left| LIMIT - left)
}

/// Runs a program from this cell and step on.
fn interpret<C: Cell, const RECORD: bool>(
    program: &Program,
    eof: Eof,
    input: &mut Input,
    output: &mut dyn Write,
    mut tape: Tape<C>,
    (mut pointer, mut next): (usize, usize),
    cache: &mut LoopCache<C>,
) -> Result<u32, Stop> {
    let zero = C::default();
    let mut step = program.steps.get(next);
    let nests: Vec<_> = if RECORD {
        Vec::new()
    } else {
        let size = tape.cells.len();
        let nests = program.nests.iter();
        nests.map(|n| nest::Routines::<C>::new(n, size)).collect()
    };
    // Loops that may repeat themselves are watched for a while.
    let mut trials: Vec<u32> = if RECORD {
        Vec::new()
    } else {
        let watched = |nest: &Nest| matches!(program.steps[nest.end].action, Action::Repeat { .. });
        let nests = program.nests.iter();
        nests
            .map(|nest| if watched(nest) { 0 } else { TRIAL })
            .collect()
    };
    let blocks: Vec<_> = {
        let size = tape.cells.len();
        program.blocks.iter().map(|b| b.reach() < size).collect()
    };
    let mut shared = nest::Shared::new(program);
    // Bound speculative work even when a nested loop runs for a long time.
    let mut budget = cache.limit;
    // A jump fetches its own next step instead of sharing the fetch at the end
    // of the loop. That makes it a branch the processor can predict, where one
    // shared fetch would wait for the cell every time.
    while let Some(&Step { by, action }) = step {
        if RECORD {
            if budget == 0 || next == cache.until {
                break;
            }
            budget -= 1;
        }
        pointer = tape
            .shift(pointer, by)
            .map_err(|edge| edge.stop(program.offset(next)))?;
        let cell = &mut tape.cells[pointer];
        match action {
            Action::Stay => {}
            Action::Add(amount) => *cell = cell.plus(amount),
            Action::Output => output.write_all(&[cell.low_byte()]).map_err(Stop::Output)?,
            Action::Input => match (input.next(output)?, eof) {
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
            Action::AddClose {
                start,
                amount,
                shift,
            } => {
                *cell = cell.plus(amount);
                pointer = tape
                    .shift(pointer, shift as isize)
                    .map_err(|e| e.stop(program.offset(next + 1)))?;
                if tape.cells[pointer] != zero {
                    next = start + 1;
                    step = program.steps.get(next);
                    continue;
                }
                next += 1;
            }
            Action::Set(value) => *cell = zero.plus(value),
            Action::ReturnScan { turn, change } => {
                let stride = program.steps[turn].by;
                let at = tape
                    .scan(pointer, stride, 0)
                    .map_err(|e| e.stop(program.offset(turn)))?;
                tape.cells[at] = zero.plus(change);
                // The outward scan proved every preceding cell on this
                // stride nonzero. The return scan may start where we did.
                // If the addition wraps to zero it must stop at the turn.
                if tape.cells[at] == zero {
                    pointer = at;
                }
                next = turn + 2;
                step = program.steps.get(next);
                continue;
            }
            Action::Scan { end, change } => {
                let stride = program.steps[end].by;
                pointer = tape
                    .scan(pointer, stride, change)
                    .map_err(|edge| edge.stop(program.offset(end)))?;
                next = end + 1;
                step = program.steps.get(next);
                continue;
            }
            Action::Move { end, to } => {
                if tape.distribute(pointer, [to as isize]) {
                    next = end + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
            Action::Split { end, first, second } => {
                if tape.distribute(pointer, [first as isize, second as isize]) {
                    next = end + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
            Action::Repeat { start, nest } => {
                if RECORD {
                    if Some(start) == cache.start {
                        if pointer != 0 || *cell == zero {
                            return Ok(0);
                        }
                        cache.after.copy_from_slice(&tape.cells);
                        cache.rounds += 1;
                    }
                } else if *cell != zero {
                    // A loop that never repeats itself runs as a nest instead.
                    let native = trials.get(nest).is_some_and(|&n| n >= TRIAL);
                    if native {
                        let at = nests[nest].run(&nests, &mut tape.cells, pointer, &mut shared);
                        next = if at == nest::LEFT {
                            pointer = shared.pointer;
                            shared.step
                        } else {
                            pointer = at;
                            next + 1
                        };
                        step = program.steps.get(next);
                        continue;
                    }
                    let repeated = cache.repeat(program, start, &mut tape.cells[pointer..]);
                    if let Some(trials) = trials.get_mut(nest) {
                        *trials = if repeated { 0 } else { *trials + 1 };
                    }
                }
                if tape.cells[pointer] != zero {
                    next = start + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
            Action::Nest(index) => {
                let nest = &program.nests[index];
                next = if *cell == zero {
                    nest.next
                } else if RECORD || trials[index] < TRIAL {
                    nest.start + 1
                } else {
                    let at = nests[index].run(&nests, &mut tape.cells, pointer, &mut shared);
                    if at == nest::LEFT {
                        pointer = shared.pointer;
                        shared.step
                    } else {
                        pointer = at;
                        nest.next
                    }
                };
                step = program.steps.get(next);
                continue;
            }
            Action::Block(index) => {
                let block = &program.blocks[index];
                let at = if RECORD || !blocks[index] {
                    shared.pointer = pointer;
                    shared.step = next;
                    nest::LEFT
                } else {
                    nest::block(block, &nests, &mut tape.cells, pointer, &mut shared)
                };
                if at != nest::LEFT {
                    pointer = at;
                    next = block.end;
                    step = program.steps.get(next);
                    continue;
                }
                pointer = shared.pointer;
                next = shared.step;
                step = if next == block.start {
                    Some(&block.first)
                } else {
                    program.steps.get(next)
                };
                continue;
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
    Ok(budget)
}

// A loop can revisit the same handful of cells many times before it
// touches the rest of the tape. Keep one entry, and only attempt to
// record after a long run of jumps back to the same loop. These limits
// affect the cost of a miss, never what the program computes.
const WINDOW: usize = 28;
const WARMUP: usize = 8192;
/// After how many rounds without a repetition a loop stops being watched.
const TRIAL: u32 = WARMUP as u32 + 1024;

struct LoopCache<C> {
    /// How many steps an experiment can take, and the step that ends it.
    limit: u32,
    until: usize,
    start: Option<usize>,
    visits: usize,
    before: [C; WINDOW],
    after: [C; WINDOW],
    rounds: usize,
}

impl<C: Cell> Default for LoopCache<C> {
    fn default() -> Self {
        Self {
            limit: 65_536,
            until: usize::MAX,
            start: None,
            visits: 0,
            before: [C::default(); WINDOW],
            after: [C::default(); WINDOW],
            rounds: 0,
        }
    }
}

impl<C: Cell> LoopCache<C> {
    #[inline]
    fn repeat(&mut self, program: &Program, start: usize, cells: &mut [C]) -> bool {
        if self.start != Some(start) {
            self.start = Some(start);
            self.visits = 0;
            self.rounds = 0;
        }
        self.visits = self.visits.saturating_add(1);
        if self.visits < WARMUP {
            return false;
        }
        let Some(window) = cells.first_chunk_mut::<WINDOW>() else {
            return false;
        };
        if self.visits == WARMUP {
            self.learn(program, start, window);
        }
        let repeats = self.rounds > 1 && *window == self.before;
        if repeats {
            *window = self.after;
        }
        repeats
    }

    /// Run the same interpreter on a private, non-wrapping tape. The parser
    /// excludes I/O. Only complete rounds that returned to the starting cell
    /// with a nonzero value are saved. A move beyond the window ends the
    /// experiment, so replay cannot depend on cells outside the comparison.
    #[cold]
    fn learn(&mut self, program: &Program, start: usize, window: &[C; WINDOW]) {
        self.before = *window;
        let tape = Tape {
            cells: window.to_vec(),
            wrap: false,
        };
        let _ = interpret::<C, true>(
            program,
            Eof::Zero,
            &mut Input::new(&mut io::empty()),
            &mut io::sink(),
            tape,
            (0, start + 1),
            self,
        );
    }
}

/// A cell's value: an unsigned number that wraps around.
trait Cell: Copy + Default + PartialEq + From<u8> {
    fn plus(self, amount: u32) -> Self;
    fn times(self, factor: u32) -> u32;
    fn low_byte(self) -> u8;

    /// Goes on with a search from a cell on the tape. Stops at a cell with the
    /// wanted value, or at the last one before the end of the tape.
    ///
    /// # Safety
    ///
    /// `at` has to be less than `len`, the length of the tape.
    unsafe fn far(cells: *const Self, len: usize, at: usize, by: isize, wanted: Self) -> usize {
        unsafe { nest::far(cells, len, at, by, wanted) }
    }
}

macro_rules! cell {
    ($($size:ty { $($far:tt)* })*) => {$(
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

            $($far)*
        }
    )*};
}

cell! {
    u8 {
        unsafe fn far(cells: *const Self, len: usize, at: usize, by: isize, wanted: Self) -> usize {
            unsafe { nest::far_bytes(cells, len, at, by, wanted) }
        }
    }
    u16 {}
    u32 {}
}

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

    /// Fast path for one or two destinations with unit multipliers.
    #[inline]
    fn distribute<const N: usize>(&mut self, at: usize, offsets: [isize; N]) -> bool {
        if self.cells[at] == C::default() {
            return true;
        }
        let targets = offsets.map(|d| at.wrapping_add_signed(d));
        if targets.iter().any(|&to| to >= self.cells.len()) {
            return false;
        }
        let value = std::mem::take(&mut self.cells[at]).times(1);
        for to in targets {
            self.cells[to] = self.cells[to].plus(value);
        }
        true
    }

    /// Test a block together so long searches can use vector instructions.
    /// Leave the final move and any wrapping to the ordinary bounds check.
    #[inline]
    fn scan(&mut self, mut at: usize, stride: isize, change: u32) -> Result<usize, Edge> {
        let zero = C::default();
        if change != 0 {
            while self.cells[at] != zero {
                self.cells[at] = self.cells[at].plus(change);
                at = self.shift(at, stride)?;
            }
            return Ok(at);
        }
        if self.cells[at] != zero {
            // Many scans end on the very next cell.
            at = self.shift(at, stride)?;
            if self.cells[at] == zero {
                return Ok(at);
            }
            match stride {
                1 => at = self.skip::<1, 16>(at, true),
                -1 => at = self.skip::<1, 16>(at, false),
                2 => at = self.skip::<2, 31>(at, true),
                -2 => at = self.skip::<2, 31>(at, false),
                _ => {
                    // For less common strides check the end of a group
                    // once. All intervening moves go the same way.
                    let step = stride as usize;
                    let last = step.wrapping_mul(4);
                    while at.wrapping_add(last) < self.cells.len()
                        && stride.unsigned_abs() <= isize::MAX as usize / 4
                    {
                        let a = at.wrapping_add(step);
                        let b = a.wrapping_add(step);
                        let c = b.wrapping_add(step);
                        let d = c.wrapping_add(step);
                        if self.cells[a] == zero {
                            return Ok(a);
                        }
                        if self.cells[b] == zero {
                            return Ok(b);
                        }
                        if self.cells[c] == zero {
                            return Ok(c);
                        }
                        if self.cells[d] == zero {
                            return Ok(d);
                        }
                        at = d;
                    }
                }
            }
            while self.cells[at] != zero {
                at = self.shift(at, stride)?;
            }
        }
        Ok(at)
    }

    #[inline]
    fn skip<const STRIDE: usize, const WIDTH: usize>(&self, mut at: usize, right: bool) -> usize {
        debug_assert_eq!(WIDTH, 15 * STRIDE + 1);
        while let Some(chunk) = if right {
            self.cells[at..].first_chunk::<WIDTH>()
        } else {
            self.cells[..=at].last_chunk::<WIDTH>()
        } {
            // Include both ends of the block. Use | so all 16 comparisons
            // are independent, then find the exact cell one step at a time.
            if (0..16).fold(false, |found, i| {
                found | (chunk[i * STRIDE] == C::default())
            }) {
                break;
            }
            if right {
                at += WIDTH - 1;
            } else {
                at -= WIDTH - 1;
            }
        }
        at
    }

    /// Does a whole loop at once, or says it can't because the loop goes past
    /// an end of the tape.
    #[inline]
    fn transfer(&mut self, pointer: usize, transfer: &Transfer) -> bool {
        let on_tape = |distance| pointer.wrapping_add_signed(distance) < self.cells.len();
        if !on_tape(transfer.left) || !on_tape(transfer.right) {
            return false;
        }
        self.apply_transfer(pointer, transfer);
        true
    }

    #[inline]
    fn apply_transfer(&mut self, pointer: usize, transfer: &Transfer) {
        let value = std::mem::take(&mut self.cells[pointer]);
        for &(distance, factor) in &transfer.adds {
            let cell = &mut self.cells[pointer.wrapping_add_signed(distance)];
            *cell = cell.plus(value.times(factor));
        }
        for &(distance, value) in &transfer.sets {
            self.cells[pointer.wrapping_add_signed(distance)] = C::default().plus(value);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_requires_the_same_loop_and_all_the_same_cells() {
        let program = Program::parse(b"[-->+<]").unwrap();
        let mut cache = LoopCache::<u8> {
            start: Some(0),
            visits: WARMUP - 1,
            ..LoopCache::default()
        };
        let mut input = [0; WINDOW];
        input[0] = 10;
        let mut cells = input;
        cache.repeat(&program, 0, &mut cells);
        assert_eq!(cache.rounds, 4);
        assert_eq!(&cells[..2], &[2, 4]);

        cells = input;
        cells[WINDOW - 1] = 1;
        cache.repeat(&program, 0, &mut cells);
        assert_eq!(&cells[..2], &[10, 0]);
        cells = input;
        cache.repeat(&program, 0, &mut cells);
        assert_eq!(&cells[..2], &[2, 4]);
        cells = input;
        cache.repeat(&program, 1, &mut cells);
        assert_eq!(cells, input);
    }
}
