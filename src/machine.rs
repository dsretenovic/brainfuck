//! Running: a tape of cells, a pointer, and the steps of a program.

use std::io::{self, Read, Write};
use std::num::NonZeroUsize;
use std::ops::Range;
use std::ptr;
use std::sync::atomic::AtomicPtr;
use std::sync::atomic::Ordering::{Relaxed, Release};

use crate::program::nest::Nest;
use crate::program::{Action, Division, Program, Step, Transfer};

#[cfg(all(target_arch = "aarch64", any(target_os = "linux", target_os = "macos")))]
mod jit;
#[cfg(not(all(target_arch = "aarch64", any(target_os = "linux", target_os = "macos"))))]
#[path = "machine/no_jit.rs"]
#[allow(dead_code)]
mod jit;
// Some of it is only for the JIT.
#[cfg_attr(
    not(all(target_arch = "aarch64", any(target_os = "linux", target_os = "macos"))),
    allow(dead_code)
)]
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
    /// Whether to turn loops into machine code, where turbofuck can.
    pub jit: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cell_size: CellSize::default(),
            eof: Eof::default(),
            tape: DEFAULT_TAPE,
            wrap: false,
            jit: true,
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

/// Somewhere to print. Programs do that a byte at a time.
pub trait Output: Write {
    /// Where the next bytes can go without a call for each of them.
    fn room(&self) -> &'static Room {
        static NONE: Room = Room::none();
        &NONE
    }

    /// The program hasn't ended soon, and it may stop printing for a while. So
    /// what it prints can't wait for its end any more.
    fn be_prompt(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Output for Vec<u8> {}
impl Output for io::Sink {}

/// Room for the next bytes of some output. Whoever provides it can take away
/// what's left at any time, even in the middle of [`Room::put`].
#[repr(C)]
#[derive(Debug)]
pub struct Room {
    /// Where the next byte goes.
    next: AtomicPtr<u8>,
    end: AtomicPtr<u8>,
}

impl Room {
    pub const fn none() -> Self {
        Self {
            next: AtomicPtr::new(ptr::null_mut()),
            end: AtomicPtr::new(ptr::null_mut()),
        }
    }

    /// Where the next byte goes.
    pub fn next(&self) -> *mut u8 {
        self.next.load(Relaxed)
    }

    /// Lets the next bytes go here.
    ///
    /// # Safety
    ///
    /// Only the program may write to these bytes until the room is taken away.
    pub unsafe fn open(&self, next: *mut u8, end: *mut u8) {
        self.next.store(next, Relaxed);
        self.end.store(end, Relaxed);
    }

    /// Takes away what's left. The next byte is written with a call then.
    pub fn close(&self) {
        self.end.store(ptr::null_mut(), Relaxed);
    }

    /// Adds a byte, or says that there's no room.
    #[inline]
    fn put(&self, byte: u8) -> bool {
        let next = self.next();
        if next >= self.end.load(Relaxed) {
            return false;
        }
        // SAFETY: `open` has promised that.
        unsafe { next.write(byte) };
        // Whoever looks at it in between doesn't see this byte yet.
        self.next.store(next.wrapping_add(1), Release);
        true
    }
}

/// Runs a program from start to end.
#[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
pub fn run(
    program: &mut Program,
    settings: &Settings,
    input: &mut dyn Read,
    output: &mut dyn Output,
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

/// Runs a program on a new tape.
fn execute<C: Cell>(
    program: &mut Program,
    settings: &Settings,
    input: &mut dyn Read,
    output: &mut dyn Output,
) -> Result<(), Stop> {
    let mut io = Io::new(Input::new(input), output, settings.eof);
    // `vec!` asks the system for zeros, which it only provides where the program
    // goes. That's why a long tape costs nothing.
    let mut memory = vec![C::default(); settings.tape.get() + 2 * jit::MARGIN];
    let mut tape = Tape {
        cells: &mut memory[jit::MARGIN..][..settings.tape.get()],
        wrap: settings.wrap,
    };
    if settings.jit && jit::SUPPORTED {
        with_jit(program, &mut tape, &mut io)
    } else {
        without_jit(program, &mut tape, &mut io, Place::default())
    }
}

/// Runs a program a few steps at a time, until its loops are worked out as far
/// as that's worth it, and then the rest in one go.
fn without_jit<C: Cell>(
    program: &mut Program,
    tape: &mut Tape<C>,
    io: &mut Io,
    mut place: Place,
) -> Result<(), Stop> {
    let mut nests = Vec::new();
    let mut learned = nest::Learned::default();
    let mut limit = program.patience.steps;
    if limit == 0 {
        io.be_prompt()?;
        program.work_out();
    }
    loop {
        let new = program.nests[nests.len()..].iter();
        nests.extend(new.map(|nest| nest::Routines::new(nest, None)));
        let mut shared = nest::Shared::new(program, io, learned);
        let mut run = Run {
            program,
            tape,
            nests: &nests,
            shared: &mut shared,
        };
        if limit == 0 {
            return run.steps::<TO_THE_END>(place).map(|_| ());
        }
        place = run.steps::<SOME>(Place {
            left: limit,
            ..place
        })?;
        if place.step >= program.steps.len() {
            return Ok(());
        }
        shared.io.be_prompt()?;
        learned = shared.learned;
        if program.has_run(place.last) {
            limit = 0;
        }
    }
}

/// Runs a program one step after the other, and turns each loop that takes a
/// while into machine code. No other loop is around such a loop, so the program
/// never gets there again once it has ended.
fn with_jit<C: Cell>(program: &mut Program, tape: &mut Tape<C>, io: &mut Io) -> Result<(), Stop> {
    let mut nests = Vec::new();
    let mut learned = nest::Learned::default();
    let mut place = Place::default();
    let (mut outer, mut first) = (0, true);
    loop {
        let mut shared = nest::Shared::new(program, io, learned);
        let mut run = Run {
            program,
            tape,
            nests: &[],
            shared: &mut shared,
        };
        let Some(steps) = run.until_worth_it(&mut place, &mut outer, first)? else {
            return Ok(());
        };
        let Some(draft) = jit::Draft::new(&mut shared, tape, steps.clone()) else {
            return without_jit(program, tape, io, place);
        };
        learned = shared.learned;
        (outer, first) = (steps.end, false);
        place = with_draft(program, tape, io, &mut learned, &mut nests, draft, place)?;
    }
}

/// How often a draft comes back before what the program has printed goes out. It
/// comes back every few microseconds, or a bit later for very large programs, and
/// most of them end sooner than that.
const EARLY: u32 = 16;

/// Runs a part of a program with its draft, compiles loops once they are worth
/// it, and returns where the program goes on after that part.
fn with_draft<C: Cell>(
    program: &mut Program,
    tape: &mut Tape<C>,
    io: &mut Io,
    learned: &mut nest::Learned<C>,
    nests: &mut Vec<nest::Routines<C>>,
    mut draft: jit::Draft,
    mut place: Place,
) -> Result<Place, Stop> {
    let mut early = 0..EARLY;
    loop {
        let mut shared = nest::Shared::new(program, io, std::mem::take(learned));
        // The loops are up to the draft.
        let mut run = Run {
            program,
            tape,
            nests: &[],
            shared: &mut shared,
        };
        let chosen = loop {
            let ran = draft.run(nests, run.tape.cells, place, run.shared)?;
            if early.next().is_none() {
                run.shared.io.be_prompt()?;
            }
            match ran {
                Ran::Steps(at) => {
                    // It can only go on after a jump.
                    place = run.steps::<SOME>(at)?;
                    if !draft.has(place.step) {
                        *learned = shared.learned;
                        return Ok(place);
                    }
                }
                Ran::Over(at) => {
                    place = at;
                    let jit = &run.shared.learned.jit;
                    if let Some(chosen) = draft.choose(at.step - 1, at.pointer, program, jit) {
                        break chosen;
                    }
                }
            }
        };
        // A routine can take any amount of time.
        shared.io.be_prompt()?;
        *learned = shared.learned;
        program.work_out_loop(chosen.start, chosen.end, chosen.repeats);
        if chosen.repeats {
            learned.cache = LoopCache::after_draft(chosen.start);
        }
        let new = program.nests[nests.len()..].iter();
        nests.extend(new.map(|nest| nest::Routines::new(nest, Some(jit::exits(nest, program)))));
        let routines = |seen: &nest::Seen| match program.steps[seen.start].action {
            Action::Nest(index) => Some(&nests[index as usize]),
            _ => None,
        };
        let seen = draft.seen(chosen.loops);
        for this in &seen {
            let outer = this.outer.map(|outer| &seen[outer]);
            // To remember a loop also takes care of one that it runs only once.
            let covered = outer.is_some_and(|outer| {
                this.runs < 2 * outer.runs && routines(outer).is_some_and(|nest| nest.is_better())
            });
            if let Some(nest) = routines(this) {
                nest.after_draft(this, covered, tape.cells.len(), learned);
            }
        }
        if let Action::Nest(index) = program.steps[chosen.start].action {
            draft.link::<C>(&program.nests[index as usize], &mut learned.jit);
        }
    }
}

/// A loop that's worth more than a draft.
struct Chosen {
    /// Its first and last step.
    start: usize,
    end: usize,
    /// This loop and those in it, by number.
    loops: Range<usize>,
    /// Whether its rounds may repeat.
    repeats: bool,
}

/// What a draft needs before it can go on.
#[allow(dead_code, reason = "without a JIT, there are no drafts")]
enum Ran {
    /// The next steps have to run without it.
    Steps(Place),
    /// A loop's counter is over.
    Over(Place),
}

/// How many steps a loop takes with these cells, up to a limit.
#[cold]
fn steps_taken<C: Cell>(program: &Program, nest: &Nest, cells: &[C], pointer: usize) -> u32 {
    const LIMIT: u32 = 256;
    let place = Place {
        pointer,
        step: nest.start + 1,
        left: LIMIT,
        until: nest.end + 1,
        last: 0,
    };
    let (taken, _) = experiment(program, cells, place, LoopCache::default());
    taken.map_or(LIMIT, |place| LIMIT - place.left)
}

/// Runs steps without I/O on a private tape that ends after these cells.
fn experiment<C: Cell>(
    program: &Program,
    cells: &[C],
    place: Place,
    cache: LoopCache<C>,
) -> (Result<Place, Stop>, LoopCache<C>) {
    let (mut nothing, mut nowhere) = (io::empty(), io::sink());
    let mut io = Io::new(Input::new(&mut nothing), &mut nowhere, Eof::Zero);
    let mut shared = nest::Shared::new(program, &mut io, nest::Learned::default());
    shared.learned.cache = cache;
    let mut run = Run {
        program,
        tape: &mut Tape {
            cells: &mut cells.to_vec(),
            wrap: false,
        },
        nests: &[],
        shared: &mut shared,
    };
    (run.steps::<RECORD>(place), shared.learned.cache)
}

/// Where a program is.
#[derive(Clone, Copy)]
struct Place {
    pointer: usize,
    step: usize,
    /// How many steps it can take.
    left: u32,
    /// The step to stop at, or at the first one after it.
    until: usize,
    /// The step that took the last of `left`.
    last: usize,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            pointer: 0,
            step: 0,
            left: u32::MAX,
            until: usize::MAX,
            last: 0,
        }
    }
}

/// How to run: without a limit, for some steps, or for some steps as an
/// experiment, which takes no shortcuts through whole loops.
const TO_THE_END: u8 = 0;
const SOME: u8 = 1;
const RECORD: u8 = 2;

/// A program that's running, and everything it works with.
struct Run<'a, 'i, 's, 't, C> {
    program: &'a Program<'a>,
    tape: &'a mut Tape<'t, C>,
    nests: &'a [nest::Routines<C>],
    shared: &'a mut nest::Shared<'s, 'i, C>,
}

impl<C: Cell> Run<'_, '_, '_, '_, C> {
    /// Runs one step after the other until one of the loops that no other one is
    /// around has taken so long that it's worth a draft. Returns the steps for
    /// that, or nothing once the program has ended.
    ///
    /// The step `outer` isn't in a loop, and comes before `place` or right there.
    fn until_worth_it(
        &mut self,
        place: &mut Place,
        outer: &mut usize,
        first: bool,
    ) -> Result<Option<Range<usize>>, Stop> {
        let program = self.program;
        let (count, draft) = (program.steps.len(), program.patience.draft);
        // A look now and then takes less time than to count each loop's steps.
        let some = (draft / 6).max(1);
        let (mut all, mut here) = (0, 0);
        loop {
            *place = self.steps::<SOME>(Place {
                left: some,
                ..*place
            })?;
            if place.step >= count {
                return Ok(None);
            }
            let before = *outer;
            let mut end = program.last(*outer) + 1;
            while end <= place.step {
                *outer = end;
                end = program.last(end) + 1;
            }
            all += some;
            here = if *outer == before { here + some } else { 0 };
            // The memory for the code takes most of the time, unless it's there.
            let size = end - *outer;
            let worth = if first {
                draft.saturating_mul((size / 512).max(1) as u32)
            } else {
                0
            };
            if *outer == place.step || here < worth && all / 2 < worth {
                continue;
            }
            // Loops that follow a small one share its code.
            while end < count && end - *outer < 256 {
                end = program.last(end) + 1;
            }
            return Ok(Some(*outer..end));
        }
    }

    /// Runs the program from this place on and returns where it stopped.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn steps<const MODE: u8>(&mut self, mut place: Place) -> Result<Place, Stop> {
        let Self {
            program,
            tape,
            nests,
            shared,
        } = self;
        let program = *program;
        let Place {
            mut pointer,
            step: mut next,
            ..
        } = place;
        let zero = C::default();
        // Finding it takes a while, and nobody asks where an experiment ended.
        let stop = |edge: Edge, step| match edge {
            _ if MODE == RECORD => Stop::BeforeTape(0),
            Edge::Left(moves) => Stop::BeforeTape(program.offset(step, moves)),
            Edge::Right(moves) => Stop::AfterTape(program.offset(step, moves)),
        };
        let mut step = program.steps.get(next);
        // Where the steps it can take would end if there were no jumps. Each jump
        // moves that along, so all other steps get by without counting. A jump is
        // also where it stops then.
        let mut goal = next as isize + place.left as isize;
        macro_rules! jump {
            ($to:expr) => {{
                let to: usize = $to;
                if MODE == SOME {
                    let after = (next + 1) as isize;
                    if goal <= after {
                        place.last = (goal - 1) as usize;
                        next = to;
                        break;
                    }
                    goal += to as isize - after;
                }
                next = to;
                step = program.steps.get(next);
                continue;
            }};
        }
        // Goes on after a routine that couldn't do all of its work. This doesn't
        // stop before the next step, because that can be one that starts outside
        // of the tape and only ends on it.
        macro_rules! take_over {
            () => {{
                if let Some(stop) = shared.io.stop.take() {
                    return Err(stop);
                }
                pointer = shared.pointer;
                if MODE == SOME {
                    goal += shared.step as isize - (next + 1) as isize;
                }
                next = shared.step;
                step = program.original(next);
                continue;
            }};
        }
        // Lets a loop's routine run it to its end.
        macro_rules! run_nest {
            ($index:expr) => {{
                let index: usize = $index;
                let at = nests[index].run(nests, tape.cells, pointer, shared);
                if at == nest::LEFT {
                    take_over!();
                }
                pointer = at;
                jump!(program.after[index]);
            }};
        }
        macro_rules! another_round {
            ($index:expr) => {{
                let index: usize = $index;
                if MODE == RECORD {
                    jump!(program.nests[index].start + 1);
                }
                run_nest!(index);
            }};
        }
        // A jump fetches its own next step instead of sharing the fetch at the end
        // of the loop. That makes it a branch the processor can predict, where one
        // shared fetch would wait for the cell every time.
        while let Some(&Step { by, action }) = step {
            if MODE == RECORD {
                if place.left == 0 || next >= place.until {
                    break;
                }
                place.left -= 1;
            }
            pointer = tape
                .shift(pointer, by as isize)
                .map_err(|edge| stop(edge, next))?;
            let cell = &mut tape.cells[pointer];
            match action {
                Action::Stay => {}
                Action::Add(amount) => *cell = cell.plus(amount),
                Action::Output => shared.io.print(cell.low_byte())?,
                Action::Input => shared.io.read(cell)?,
                Action::Open { end, .. } => {
                    if *cell == zero {
                        jump!(end as usize + 1);
                    }
                }
                Action::Divide { end, division } => {
                    if *cell == zero || divide(&mut tape.cells[pointer..], division) {
                        jump!(end as usize + 1);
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
                        .map_err(|edge| stop(edge, next + 1))?;
                    if tape.cells[pointer] != zero {
                        jump!(start as usize + 1);
                    }
                    next += 1;
                }
                Action::Set(value) => *cell = zero.plus(value),
                Action::ReturnScan { turn, change } => {
                    let turn = turn as usize;
                    let stride = program.steps[turn].by as isize;
                    let at = tape
                        .scan(pointer, stride, 0)
                        .map_err(|edge| stop(edge, turn))?;
                    tape.cells[at] = zero.plus(change);
                    // The outward scan proved every preceding cell on this
                    // stride nonzero. The return scan may start where we did.
                    // If the addition wraps to zero it must stop at the turn.
                    if tape.cells[at] == zero {
                        pointer = at;
                    }
                    jump!(turn + 2);
                }
                Action::Scan { end, change } => {
                    let end = end as usize;
                    let stride = program.steps[end].by as isize;
                    pointer = tape
                        .scan(pointer, stride, change)
                        .map_err(|edge| stop(edge, end))?;
                    jump!(end + 1);
                }
                Action::Hunt { end, plus } => {
                    let end = end as usize;
                    let stride = program.steps[end - 1].by as isize;
                    pointer = tape
                        .hunt(pointer, stride, plus)
                        .map_err(|edge| stop(edge, end - 1))?;
                    jump!(end + 1);
                }
                Action::Move { end, to } => {
                    if tape.distribute(pointer, [to as isize]) {
                        jump!(end as usize + 1);
                    }
                }
                Action::Split { end, first, second } => {
                    if tape.distribute(pointer, [first as isize, second as isize]) {
                        jump!(end as usize + 1);
                    }
                }
                Action::Repeat { start, nest } => {
                    let cache = &mut shared.learned.cache;
                    if MODE == RECORD {
                        if Some(start as usize) == cache.start {
                            if pointer != 0 || *cell == zero {
                                break;
                            }
                            cache.after.copy_from_slice(tape.cells);
                            cache.rounds += 1;
                        }
                    } else if *cell != zero {
                        match nests.get(nest as usize) {
                            // A loop that never repeats itself runs as a nest instead.
                            Some(watched) if watched.trials.get() == 0 => {
                                another_round!(nest as usize);
                            }
                            Some(watched) => watched.watch(cache, program, tape.cells, pointer),
                            None => {
                                cache.repeat(program, start as usize, &mut tape.cells[pointer..]);
                            }
                        }
                    }
                    if tape.cells[pointer] != zero {
                        jump!(start as usize + 1);
                    }
                }
                Action::Nest(index) => {
                    let index = index as usize;
                    if *cell == zero {
                        jump!(program.after[index]);
                    }
                    let starts = |nest: &nest::Routines<C>| nest.trials.get() == 0;
                    if MODE != RECORD && nests.get(index).is_some_and(starts) {
                        run_nest!(index);
                    }
                }
                Action::Round(index) => {
                    if *cell != zero {
                        another_round!(index as usize);
                    }
                }
                Action::AddRound {
                    nest,
                    amount,
                    shift,
                } => {
                    *cell = cell.plus(amount);
                    pointer = tape
                        .shift(pointer, shift as isize)
                        .map_err(|edge| stop(edge, next + 1))?;
                    if tape.cells[pointer] != zero {
                        another_round!(nest as usize);
                    }
                    next += 1;
                }
                Action::Block(index) => {
                    let block = &program.blocks[index as usize];
                    let at = if MODE == RECORD || block.reach >= tape.cells.len() {
                        shared.pointer = pointer;
                        shared.step = next;
                        nest::LEFT
                    } else {
                        nest::block(block, nests, tape.cells, pointer, shared)
                    };
                    if at == nest::LEFT {
                        take_over!();
                    }
                    pointer = at;
                    jump!(block.end);
                }
                Action::Close(start) => {
                    if *cell != zero {
                        jump!(start as usize + 1);
                    }
                }
                Action::Transfer(index) => {
                    let transfer = &program.transfers[index as usize];
                    // Without the shortcut, the loop's own steps come next.
                    if *cell == zero || tape.transfer(pointer, transfer) {
                        jump!(transfer.end + 1);
                    }
                }
            }
            next += 1;
            step = program.steps.get(next);
        }
        (place.pointer, place.step) = (pointer, next);
        Ok(place)
    }
}

// A loop can revisit the same handful of cells many times before it
// touches the rest of the tape. Keep one entry, and only attempt to
// record after a long run of jumps back to the same loop. These limits
// affect the cost of a miss, never what the program computes.
const WINDOW: usize = 28;
const WARMUP: u64 = 8192;
/// After how many rounds without a repetition a loop stops being watched, and
/// after how many that moved the pointer.
const TRIAL: u32 = WARMUP as u32 + 1024;
const MOVES: u32 = 16;

/// How many steps an experiment with such a loop can take.
const EXPERIMENT: u32 = 65_536;

struct LoopCache<C> {
    start: Option<usize>,
    visits: u64,
    before: [C; WINDOW],
    after: [C; WINDOW],
    rounds: usize,
    /// Whether to learn again: not yet, in this round, or never.
    again: Option<bool>,
    /// Where the last round ended.
    pointer: usize,
}

impl<C: Default> Default for LoopCache<C> {
    fn default() -> Self {
        Self {
            start: None,
            visits: 0,
            before: std::array::from_fn(|_| C::default()),
            after: std::array::from_fn(|_| C::default()),
            rounds: 0,
            again: Some(false),
            pointer: 0,
        }
    }
}

impl<C: Cell> LoopCache<C> {
    /// For a loop that has already gone around for as long as it has to.
    fn after_draft(start: usize) -> Self {
        Self {
            start: Some(start),
            visits: WARMUP - 1,
            ..Self::default()
        }
    }

    #[inline]
    fn repeat(&mut self, program: &Program, start: usize, cells: &mut [C]) -> bool {
        if self.start != Some(start) {
            self.start = Some(start);
            self.visits = 0;
            self.rounds = 0;
            self.again = Some(false);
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
            self.again = self.again.map(|_| true);
        } else if self.again == Some(true) {
            // A counter that just began anew goes through more rounds from
            // here than from where it was the first time.
            self.again = None;
            let (before, after, rounds) = (self.before, self.after, self.rounds);
            self.rounds = 0;
            self.learn(program, start, window);
            if self.rounds <= rounds {
                (self.before, self.after, self.rounds) = (before, after, rounds);
            }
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
        let place = Place {
            step: start + 1,
            left: EXPERIMENT,
            ..Place::default()
        };
        // Where it ends doesn't matter, only what it saves on the way.
        (_, *self) = experiment(program, window, place, std::mem::take(self));
    }
}

/// A cell's value: an unsigned number that wraps around.
trait Cell: Copy + Default + PartialEq + From<u8> + 'static {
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

/// Runs a loop that divides all at once, if that's possible. The first of these
/// cells is its own, and isn't 0.
#[inline]
#[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
fn divide<C: Cell>(cells: &mut [C], division: Division) -> bool {
    let Division {
        copies,
        rest,
        least,
    } = division;
    let Some(([number, copy], _)) = cells.split_first_chunk() else {
        return false;
    };
    let (number, copy) = (*number, *copy);
    let after = 1 + usize::from(copies);
    let Some([divisor, remainder, quotient, zeros @ ..]) = cells
        .get_mut(after..)
        .and_then(|cells| cells.first_chunk_mut::<5>())
    else {
        return false;
    };
    let value = |cell: C| u64::from(cell.times(1));
    let cell = |value: u64| C::default().plus(value as u32);
    let [now, by, before] = [number, *divisor, *remainder].map(value);
    let (rest, sum) = (u64::from(rest), by + before);
    // All of the sum has to fit into the remainder.
    let fits = by != 0 && sum <= value(cell(u64::MAX)) && sum >= rest + u64::from(least);
    if !fits || *zeros != [C::default(); 2] {
        return false;
    }
    let (period, rounds) = (sum - rest, before + now - rest);
    let left = rounds % period;
    *quotient = quotient.plus((rounds / period) as u32);
    *remainder = cell(left + rest);
    *divisor = cell(period - left);
    if copies {
        cells[1] = copy.plus(now as u32);
    }
    cells[0] = C::default();
    true
}

/// The cells, and what happens at their ends.
struct Tape<'a, C> {
    cells: &'a mut [C],
    wrap: bool,
}

/// The end of the tape a move ran into, after this many moves that were fine.
enum Edge {
    Left(usize),
    Right(usize),
}

impl<C: Cell> Tape<'_, C> {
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

    /// Searches for a 0 from this cell on, and adds to the ones on the way.
    #[inline]
    fn scan(&mut self, mut at: usize, stride: isize, change: u32) -> Result<usize, Edge> {
        let zero = C::default();
        if change == 0 {
            return self.find(at, stride, zero);
        }
        while self.cells[at] != zero {
            self.cells[at] = self.cells[at].plus(change);
            at = self.shift(at, stride)?;
        }
        Ok(at)
    }

    /// Adds to this cell and takes the same back from the next one that holds just
    /// that. If this one is 0, that's this one again and nothing changes.
    #[inline]
    fn hunt(&mut self, at: usize, stride: isize, plus: u32) -> Result<usize, Edge> {
        self.cells[at] = self.cells[at].plus(plus);
        let at = self.find(at, stride, C::default().plus(plus))?;
        self.cells[at] = C::default();
        Ok(at)
    }

    /// Searches for a value from this cell on.
    ///
    /// Tests a block together so long searches can use vector instructions.
    /// Leaves the final move and any wrapping to the ordinary bounds check.
    #[inline]
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn find(&self, mut at: usize, stride: isize, wanted: C) -> Result<usize, Edge> {
        if self.cells[at] != wanted {
            // Many scans end on the very next cell.
            at = self.shift(at, stride)?;
            if self.cells[at] == wanted {
                return Ok(at);
            }
            match stride {
                1 => at = self.skip::<1, 16>(at, wanted, true),
                -1 => at = self.skip::<1, 16>(at, wanted, false),
                2 => at = self.skip::<2, 31>(at, wanted, true),
                -2 => at = self.skip::<2, 31>(at, wanted, false),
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
                        if self.cells[a] == wanted {
                            return Ok(a);
                        }
                        if self.cells[b] == wanted {
                            return Ok(b);
                        }
                        if self.cells[c] == wanted {
                            return Ok(c);
                        }
                        if self.cells[d] == wanted {
                            return Ok(d);
                        }
                        at = d;
                    }
                }
            }
            while self.cells[at] != wanted {
                at = self.shift(at, stride)?;
            }
        }
        Ok(at)
    }

    #[inline]
    fn skip<const STRIDE: usize, const WIDTH: usize>(
        &self,
        mut at: usize,
        wanted: C,
        right: bool,
    ) -> usize {
        debug_assert_eq!(WIDTH, 15 * STRIDE + 1);
        while let Some(chunk) = if right {
            self.cells[at..].first_chunk::<WIDTH>()
        } else {
            self.cells[..=at].last_chunk::<WIDTH>()
        } {
            // Include both ends of the block. Use | so all 16 comparisons
            // are independent, then find the exact cell one step at a time.
            if (0..16).fold(false, |found, i| found | (chunk[i * STRIDE] == wanted)) {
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
        let on_tape = |by: i32| pointer.wrapping_add_signed(by as isize) < self.cells.len();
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
            let cell = &mut self.cells[pointer.wrapping_add_signed(distance as isize)];
            *cell = cell.plus(value.times(factor));
        }
        for &(distance, value) in &transfer.sets {
            self.cells[pointer.wrapping_add_signed(distance as isize)] = C::default().plus(value);
        }
    }
}

/// A program's input and output.
struct Io<'a> {
    input: Input<'a>,
    output: &'a mut dyn Output,
    room: &'static Room,
    eof: Eof,
    /// Why machine code had to stop the program.
    stop: Option<Stop>,
}

impl<'a> Io<'a> {
    fn new(input: Input<'a>, output: &'a mut dyn Output, eof: Eof) -> Self {
        let room = output.room();
        Self {
            input,
            output,
            room,
            eof,
            stop: None,
        }
    }

    #[inline]
    fn print(&mut self, byte: u8) -> Result<(), Stop> {
        if self.room.put(byte) {
            return Ok(());
        }
        self.output.write_all(&[byte]).map_err(Stop::Output)
    }

    /// Sees to it that what's printed comes out soon from now on.
    fn be_prompt(&mut self) -> Result<(), Stop> {
        self.output.be_prompt().map_err(Stop::Output)
    }

    fn read<C: Cell>(&mut self, cell: &mut C) -> Result<(), Stop> {
        match (self.input.next(self.output)?, self.eof) {
            (Some(byte), _) => *cell = C::from(byte),
            (None, Eof::Zero) => *cell = C::default(),
            (None, Eof::MinusOne) => *cell = C::default().plus(u32::MAX),
            (None, Eof::Unchanged) => {}
        }
        Ok(())
    }
}

/// The program's input, one byte at a time.
struct Input<'a> {
    reader: &'a mut dyn Read,
    buffer: Vec<u8>,
    waiting: Waiting,
    ended: bool,
}

/// The part of a buffer that's waiting to be read. Machine code takes bytes from
/// it too.
#[repr(C)]
struct Waiting {
    next: *const u8,
    end: *const u8,
}

impl<'a> Input<'a> {
    /// How many bytes to ask for at once.
    const SIZE: usize = 8192;

    fn new(reader: &'a mut dyn Read) -> Self {
        Self {
            reader,
            buffer: Vec::new(),
            waiting: Waiting {
                next: ptr::null(),
                end: ptr::null(),
            },
            ended: false,
        }
    }

    /// The next byte, or nothing once the input has ended.
    #[inline]
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn next(&mut self, output: &mut dyn Output) -> Result<Option<u8>, Stop> {
        if self.waiting.next == self.waiting.end && !self.fill(output)? {
            return Ok(None);
        }
        let next = self.waiting.next;
        // SAFETY: at least one byte is waiting.
        unsafe {
            self.waiting.next = next.add(1);
            Ok(Some(*next))
        }
    }

    /// Waits for more bytes, or says that the input has ended. On a terminal
    /// that's only a key press, so it's remembered rather than asked for again.
    fn fill(&mut self, output: &mut dyn Output) -> Result<bool, Stop> {
        if self.ended {
            return Ok(false);
        }
        // Reading can wait for an answer to what the program just printed.
        output.flush().map_err(Stop::Output)?;
        if self.buffer.is_empty() {
            self.buffer = vec![0; Self::SIZE];
        }
        let count = loop {
            match self.reader.read(&mut self.buffer) {
                Ok(count) => break count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(Stop::Input(error)),
            }
        };
        let Range { start, end } = self.buffer[..count].as_ptr_range();
        self.waiting = Waiting { next: start, end };
        self.ended = count == 0;
        Ok(!self.ended)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_requires_the_same_loop_and_all_the_same_cells() {
        let mut program = Program::parse(b"[-->+<]").unwrap();
        program.work_out();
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
