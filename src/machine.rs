//! Running: a tape of cells, a pointer, and the steps of a program.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::num::NonZeroUsize;

use crate::program::{Action, LOCAL_CELLS, Program, Step, Transfer};

mod moving;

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
        0,
        &mut LoopCache::default(),
    )
}

fn interpret<C: Cell, const RECORD: bool>(
    program: &Program,
    eof: Eof,
    input: &mut Input,
    output: &mut dyn Write,
    mut tape: Tape<C>,
    mut next: usize,
    cache: &mut LoopCache<C>,
) -> Result<(), Stop> {
    let zero = C::default();
    let mut pointer = 0;
    let mut step = program.steps.get(next);
    let mut memo = if RECORD {
        Memo::default()
    } else {
        Memo::new(program)
    };
    // Bound speculative work even when a nested loop runs for a long time.
    let mut budget = 65_536;
    // A jump fetches its own next step instead of sharing the fetch at the end
    // of the loop. That makes it a branch the processor can predict, where one
    // shared fetch would wait for the cell every time.
    while let Some(&Step { by, action }) = step {
        if RECORD {
            if budget == 0 {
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
            Action::SetWalk { walk, value, shift } => {
                *cell = zero.plus(value);
                pointer = tape
                    .shift(pointer, shift as isize)
                    .map_err(|e| e.stop(program.offset(next + 1)))?;
                let walk = &program.walks[walk];
                // Keep the speculative pass bounded even for nested scans.
                if RECORD {
                    return Ok(());
                }
                pointer = tape.walk(pointer, walk)?;
                next = walk.end + 1;
                step = program.steps.get(next);
                continue;
            }
            Action::Copy(index) => {
                let copy = &program.copies[index];
                let from = pointer.wrapping_add_signed(copy.from);
                let to = pointer.wrapping_add_signed(copy.to);
                let temp = pointer.wrapping_add_signed(copy.temp);
                if from < tape.cells.len()
                    && to < tape.cells.len()
                    && temp < tape.cells.len()
                    && copy
                        .clear
                        .is_none_or(|d| pointer.wrapping_add_signed(d) < tape.cells.len())
                {
                    let src = tape.cells[from];
                    tape.cells[temp] = zero;
                    if let Some(dest) = copy.clear {
                        tape.cells[to] = zero;
                        if src != zero {
                            tape.cells[pointer.wrapping_add_signed(dest)] = zero;
                        }
                        pointer = to;
                    } else {
                        tape.cells[to] = if copy.replace {
                            src
                        } else {
                            tape.cells[to].plus(src.times(1))
                        };
                        pointer = temp;
                    }
                    next = copy.end + 1;
                    step = program.steps.get(next);
                    continue;
                }
                // The first step of a copy was a clear. Resume after it.
                tape.cells[pointer] = zero;
            }
            Action::IfAdd { end, to, amount } => {
                let dest = pointer.wrapping_add_signed(to as isize);
                let empty = *cell == zero;
                if empty || dest < tape.cells.len() {
                    if !empty {
                        tape.cells[pointer] = zero;
                        tape.cells[dest] = tape.cells[dest].plus(amount as u32);
                    }
                    next = end + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
            Action::IfClear { end, to } => {
                let dest = pointer.wrapping_add_signed(to as isize);
                let empty = *cell == zero;
                if empty || dest < tape.cells.len() {
                    if !empty {
                        tape.cells[pointer] = zero;
                        tape.cells[dest] = zero;
                    }
                    next = end + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
            Action::Walk(index) => {
                let walk = &program.walks[index];
                if RECORD {
                    return Ok(());
                }
                pointer = tape.walk(pointer, walk)?;
                next = walk.end + 1;
                step = program.steps.get(next);
                continue;
            }
            Action::Lookup(index) => {
                let table = &program.lookups[index];
                if *cell == zero
                    || (std::mem::size_of::<C>() == 1 && tape.lookup(&mut pointer, table))
                {
                    next = table.end + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
            Action::Local { end, slot } => {
                if *cell == zero || (!RECORD && memo.enter(slot as usize, pointer, &mut tape.cells))
                {
                    next = end + 1;
                    step = program.steps.get(next);
                    continue;
                }
            }
            Action::Save { start, slot } => {
                if *cell != zero {
                    next = start + 1;
                    step = program.steps.get(next);
                    continue;
                }
                if !RECORD {
                    memo.leave(slot as usize, pointer, &tape.cells);
                }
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
            Action::Sweep(index) => {
                let sweep = &program.sweeps[index];
                if *cell == zero || tape.sweep(&mut pointer, sweep, &program.transfers) {
                    next = sweep.end + 1;
                    step = program.steps.get(next);
                    continue;
                }
                // At an edge, execute the original steps to handle wrapping
                // or report exactly which command left the tape.
            }
            Action::Repeat(start) => {
                if RECORD {
                    if Some(start) == cache.start {
                        if pointer != 0 || *cell == zero {
                            return Ok(());
                        }
                        cache.after.copy_from_slice(&tape.cells);
                        cache.rounds += 1;
                    }
                } else if *cell != zero {
                    cache.repeat(program, start, &mut tape.cells[pointer..]);
                }
                if tape.cells[pointer] != zero {
                    next = start + 1;
                    step = program.steps.get(next);
                    continue;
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

type Block<C> = [C; LOCAL_CELLS];
const HASH_BITS: u32 = 12;

/// Each invocation has its own table. A slot identifies a loop, so nested
/// loops have distinct pending inputs. The tape position is irrelevant
/// because all accesses stay in the window and the pointer comes back.

#[derive(Default)]
struct Memo<C> {
    active: Vec<(isize, Block<C>, usize)>,
    entries: Vec<(usize, Block<C>, Block<C>)>,
}

impl<C: Cell> Memo<C> {
    fn new(program: &Program) -> Self {
        Self {
            active: program
                .locals
                .iter()
                .map(|&left| (left, [C::default(); LOCAL_CELLS], 0))
                .collect(),
            entries: vec![
                (0, [C::default(); LOCAL_CELLS], [C::default(); LOCAL_CELLS]);
                if program.locals.is_empty() {
                    0
                } else {
                    1 << HASH_BITS
                }
            ],
        }
    }

    #[inline]
    fn enter(&mut self, slot: usize, ptr: usize, cells: &mut [C]) -> bool {
        let (left, before, key) = &mut self.active[slot];
        let Some(values) = cells
            .get_mut(ptr.wrapping_add_signed(*left)..)
            .and_then(|c| c.first_chunk_mut::<LOCAL_CELLS>())
        else {
            return false;
        };
        // Low bytes suffice to choose a bucket. Compare every bit of
        // every cell and the loop identity before using a saved result.
        let bits = u64::from_le_bytes(values.map(Cell::low_byte));
        let hash =
            ((bits ^ slot as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - HASH_BITS)) as usize;
        let (tag, input, output) = &self.entries[hash];
        if *tag == slot + 1 && input == values {
            *values = *output;
            return true;
        }
        *before = *values;
        *key = hash;
        false
    }

    #[inline]
    fn leave(&mut self, slot: usize, ptr: usize, cells: &[C]) {
        let (left, before, key) = self.active[slot];
        if let Some(after) = cells
            .get(ptr.wrapping_add_signed(left)..)
            .and_then(|c| c.first_chunk::<LOCAL_CELLS>())
        {
            self.entries[key] = (slot + 1, before, *after);
        }
    }
}

// A loop can revisit the same handful of cells many times before it
// touches the rest of the tape. Keep one entry, and only attempt to
// record after a long run of jumps back to the same loop. These limits
// affect the cost of a miss, never what the program computes.
const WINDOW: usize = 28;
const WARMUP: usize = 8192;

#[derive(Default)]
struct LoopCache<C> {
    start: Option<usize>,
    visits: usize,
    before: [C; WINDOW],
    after: [C; WINDOW],
    rounds: usize,
}

impl<C: Cell> LoopCache<C> {
    #[inline]
    fn repeat(&mut self, program: &Program, start: usize, cells: &mut [C]) {
        if self.start != Some(start) {
            self.start = Some(start);
            self.visits = 0;
            self.rounds = 0;
        }
        self.visits = self.visits.saturating_add(1);
        if self.visits < WARMUP {
            return;
        }
        let Some(window) = cells.first_chunk_mut::<WINDOW>() else {
            return;
        };
        if self.visits == WARMUP {
            self.learn(program, start, window);
        }
        if self.rounds > 1 && *window == self.before {
            *window = self.after;
        }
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
            start + 1,
            self,
        );
    }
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
    fn local_cache_checks_the_high_bits_and_requires_a_full_window() {
        let program = Program::parse(b"[->[->+<]<]").unwrap();
        let mut cache = Memo::<u32>::new(&program);
        let mut input = [0; LOCAL_CELLS];
        input[0] = 1;
        input[1] = 7;
        let mut after = [0; LOCAL_CELLS];
        after[2] = 7;
        assert!(!cache.enter(0, 0, &mut input));
        cache.leave(0, 0, &after);

        let mut wide = input;
        wide[1] += 1 << 24;
        assert!(!cache.enter(0, 0, &mut wide));
        assert_eq!(wide[1], (1 << 24) + 7);
        assert!(!cache.enter(0, 1, &mut input));
        assert!(cache.enter(0, 0, &mut input));
        assert_eq!(input, after);
    }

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
