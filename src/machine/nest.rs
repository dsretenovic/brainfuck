//! Runs a whole loop, and the loops inside it, in one routine.
//!
//! Each shape of loop has a routine of its own, made by the macros below from
//! the letters of its items. A routine only runs while everything it touches
//! is on the tape. Otherwise it stops between two items, and the original
//! steps go on from there.

mod wide;

use std::cell::{Cell as Changing, OnceCell};

use super::jit::{self, Jit, Way};
use super::{Cell, Io};
use crate::program::nest::{Block, CARRIED, COUNTED, ITEMS, Item, Kind, Nest, Window, shape};
use crate::program::{LOCAL_CELLS, Program};
pub(super) use wide::far_bytes;

/// The pointer a routine returns when the steps have to take over.
pub(super) const LEFT: usize = usize::MAX;

type Cells<C> = [C; LOCAL_CELLS];

/// How many entries the memory has, as a power of 2.
const MEMORY_BITS: u32 = 12;

/// What all routines of a program share.
pub(super) struct Shared<'a, 'i, C> {
    pub program: &'a Program<'a>,
    pub io: &'a mut Io<'i>,
    /// Where the steps take over.
    pub pointer: usize,
    pub step: usize,
    /// The first cell of the tape and how many there are, and all routines. Only
    /// machine code needs to find them here.
    pub tape: (*mut C, usize),
    pub all: *const [Routines<C>],
    pub learned: Learned<C>,
}

/// What a program's loops have left behind for later.
#[derive(Default)]
pub(super) struct Learned<C> {
    /// What they have done before: which loop, and its cells before and after.
    memory: Vec<(usize, Cells<C>, Cells<C>)>,
    pub jit: Jit,
}

impl<'a, 'i, C: Cell> Shared<'a, 'i, C> {
    pub fn new(program: &'a Program, io: &'a mut Io<'i>, learned: Learned<C>) -> Self {
        Self {
            program,
            io,
            pointer: 0,
            step: 0,
            tape: (std::ptr::null_mut(), 0),
            all: &[],
            learned,
        }
    }
}

type Routine<C> = unsafe fn(&Nest, &[Routines<C>], *mut C, usize, usize, &mut Shared<C>) -> usize;

/// A nest with the routine for its shape.
pub(super) struct Routines<C> {
    routine: Changing<Routine<C>>,
    /// The routine that does the work, if `routine` tries to avoid it.
    plain: Changing<Routine<C>>,
    /// The first of the cells to remember.
    left: Changing<i32>,
    /// How often the loop ran, how much work that was, and how often a shortcut
    /// saved it.
    runs: Changing<u32>,
    work: Changing<u32>,
    hits: Changing<u32>,
    /// What a counted loop does, for each number of rounds.
    table: OnceCell<Box<Table>>,
    /// How many rounds the steps still have to watch it, if it may repeat itself.
    pub trials: Changing<u32>,
    /// How often it still has to go around before it's compiled. Nothing without
    /// a JIT.
    rounds: Option<Changing<u32>>,
    /// How many rounds it did before that.
    seen: Changing<u32>,
    /// Its machine code, and whether it has been compiled, even if that wasn't
    /// possible.
    code: Changing<usize>,
    compiled: Changing<bool>,
    /// How often that code has left because of a loop that was new, and how often
    /// that may happen before it's compiled again.
    new: Changing<u32>,
    limit: Changing<u32>,
    state: Changing<State>,
    nest: Nest,
}

/// How a loop's routine was chosen.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State {
    /// It wasn't, because the loop has never run.
    New,
    /// It does all the work.
    Plain,
    /// It finds out whether there's something better.
    Trying,
    /// It has found something better.
    Better,
}

/// The effect of some rounds of a counted loop on each of its cells: how many
/// times each cell goes into it, and what's added.
type Sums = [[u32; COUNTED + 1]; COUNTED];

struct Table {
    cells: Vec<i32>,
    sums: [Sums; 256],
}

impl Table {
    fn of(nest: &Nest) -> Option<Box<Self>> {
        let cells = nest.counted()?;
        let find = |at: i32| cells.iter().position(|&cell| cell == at);
        let mut sums: Vec<Sums> = vec![[[0; COUNTED + 1]; COUNTED]; 256];
        for (i, sum) in sums[0].iter_mut().enumerate() {
            sum[i] = 1;
        }
        for rounds in 1..sums.len() {
            let mut now = sums[rounds - 1];
            for (kind, item) in nest.items() {
                let Some(to) = find(item.to) else { continue };
                let mut sum = match kind {
                    Kind::Add | Kind::Mix => now[to],
                    _ => [0; COUNTED + 1],
                };
                if let (Kind::Mix | Kind::Copy, Some(from)) = (kind, find(item.from)) {
                    for (sum, value) in sum.iter_mut().zip(now[from]) {
                        *sum = sum.wrapping_add(value.wrapping_mul(item.times));
                    }
                }
                sum[COUNTED] = sum[COUNTED].wrapping_add(item.plus);
                now[to] = sum;
            }
            sums[rounds] = now;
        }
        let sums = sums.try_into().ok()?;
        Some(Box::new(Self { cells, sums }))
    }
}

/// Chooses a loop's routine when it runs for the first time. Most loops of a
/// large program never do.
unsafe fn choose<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let this = all.get_unchecked(nest.id);
        this.choose(len);
        (this.routine.get())(nest, all, cells, len, pointer, shared)
    }
}

impl<C: Cell> Routines<C> {
    /// A loop is compiled after this many rounds, if it can be.
    pub fn new(nest: &Nest, rounds: Option<u32>) -> Self {
        let first = if nest.long { all_at_once } else { choose };
        let trials = match rounds {
            _ if nest.repeats => super::TRIAL,
            Some(1..) if nest.long => u32::MAX,
            _ => 0,
        };
        Self {
            routine: Changing::new(first),
            plain: Changing::new(first),
            left: Changing::new(0),
            runs: Changing::new(0),
            work: Changing::new(0),
            hits: Changing::new(0),
            table: OnceCell::new(),
            trials: Changing::new(trials),
            rounds: rounds.map(Changing::new),
            seen: Changing::new(0),
            code: Changing::new(0),
            compiled: Changing::new(false),
            new: Changing::new(0),
            limit: Changing::new(rounds.map_or(0, |rounds| 1.max(rounds / 32))),
            state: Changing::new(State::New),
            nest: nest.clone(),
        }
    }

    /// How the machine code of the loop around this one should run it.
    pub fn way(&self, outer: &Self) -> Way {
        match self.state.get() {
            State::New => Way::Leave,
            // Machine code can do all rounds of a lap at once too.
            State::Better if self.nest.lap().is_none() => Way::Call,
            _ if self.seen.get() <= outer.seen.get() / RARE => Way::Aside,
            _ => Way::Compile,
        }
    }

    /// Compiles the loop, or rather the one around it if that goes around almost
    /// as often and isn't much larger. It would be compiled soon as well, and
    /// this one with it. That code begins with the next round there, so this loop
    /// waits for as long again before it's compiled on its own.
    fn compile_hot(&self, all: &[Self], shared: &mut Shared<C>) {
        let mut chosen = self;
        for outer in &all[self.nest.id + 1..] {
            let (inside, around) = (&chosen.nest, &outer.nest);
            if around.start > inside.start || around.end < inside.end {
                continue;
            }
            // Its steps may still watch it, or it may have something better.
            let ready = around.long
                || outer.trials.get() == 0
                    && matches!(outer.state.get(), State::Plain | State::Trying);
            if around.end - around.start > LARGER * (inside.end - inside.start)
                || outer.seen.get() < self.seen.get() / RARE
                || outer.compiled.get()
                || !ready
            {
                break;
            }
            chosen = outer;
        }
        chosen.compile(all, shared);
        if !std::ptr::eq(chosen, self)
            && let (Some(rounds), Some(next)) = (&self.rounds, &chosen.rounds)
        {
            rounds.set(self.seen.get());
            next.set(1);
        }
    }

    /// Turns the loop into machine code, or settles for the best routine there
    /// is without it.
    fn compile(&self, all: &[Self], shared: &mut Shared<C>) {
        self.compiled.set(true);
        let code = jit::compile(shared, all, self.nest.id);
        let plain = match code {
            Some(code) => {
                self.code.set(code);
                native
            }
            None if self.nest.long => stand_aside,
            None => routine(self.nest.shape).unwrap_or(any),
        };
        if self.nest.long {
            self.state.set(State::Plain);
            // The steps go on with it if that's not possible.
            self.trials.set(if code.is_some() { 0 } else { u32::MAX });
        }
        self.plain.set(plain);
        if self.state.get() == State::Plain {
            self.routine.set(plain);
        }
    }

    /// Whether a routine runs the loop from the start.
    #[inline]
    pub fn starts(&self) -> bool {
        let steps = self.trials.get() > 0;
        if steps {
            self.saw_round();
            if self.state.get() == State::New {
                self.state.set(State::Plain);
            }
        }
        !steps
    }

    /// Whether a routine goes on with a loop that ran by its steps so far, which
    /// it does as soon as it's compiled.
    pub fn goes_on(&self, all: &[Self], shared: &mut Shared<C>) -> bool {
        if self.trials.get() > 0
            && let Some(rounds) = &self.rounds
            && rounds.get() > 0
        {
            self.saw_round();
            rounds.set(rounds.get() - 1);
            if rounds.get() == 0 && !self.compiled.get() {
                self.compile_hot(all, shared);
            }
        }
        self.trials.get() == 0
    }

    #[inline]
    fn saw_round(&self) {
        self.seen.set(self.seen.get().saturating_add(1));
    }

    /// Notes that the loop's machine code has left because of one that it was
    /// compiled without.
    pub fn found_new(&self, new: &Self, all: &[Self], shared: &mut Shared<C>) {
        if new.state.get() == State::New {
            if new.nest.long {
                new.state.set(State::Plain);
            } else {
                new.choose(shared.tape.1);
            }
        }
        self.new.set(self.new.get() + 1);
        if self.new.get() >= self.limit.get() {
            self.new.set(0);
            self.limit.set(self.limit.get().saturating_mul(2));
            self.compile(all, shared);
        }
    }

    fn choose(&self, cells: usize) {
        let nest = &self.nest;
        let fits = nest.reach() < cells;
        let plain = if !fits {
            stand_aside
        } else if nest.is_hunt() {
            hunt
        } else if self.rounds.is_some() {
            warm
        } else {
            routine(nest.shape).unwrap_or(any)
        };
        let left = nest.local().filter(|_| fits && cells >= LOCAL_CELLS);
        let (routine, state) = if left.is_some() {
            (watch as Routine<C>, State::Trying)
        } else if fits && nest.retraces() {
            (retrace as _, State::Trying)
        } else if fits && nest.counted().is_some() {
            (count_down as _, State::Trying)
        } else if !fits || nest.is_hunt() {
            (plain, State::Better)
        } else {
            (plain, State::Plain)
        };
        self.state.set(state);
        self.routine.set(routine);
        self.plain.set(plain);
        self.left.set(left.unwrap_or(0));
    }

    /// Looks at how much work the first runs are, and lets a better routine take
    /// over if it's enough. Returns whether that happened.
    ///
    /// The first runs may have less to do than those that follow, so there's a
    /// second look before the plain routine is the last word.
    fn judge(&self, better: Routine<C>, worth: [u32; 2], work: impl FnOnce() -> u32) -> bool {
        let runs = self.runs.get();
        self.runs.set(runs + 1);
        if runs % REVIEW < TRIALS {
            self.work.set(self.work.get().saturating_add(work()));
        }
        if runs % REVIEW != TRIALS - 1 {
            return false;
        }
        let worth = worth[usize::from(self.rounds.is_some())];
        let worth = self.work.replace(0) >= TRIALS * worth;
        if worth {
            self.runs.set(0);
            self.routine.set(better);
            self.state.set(State::Better);
        } else if runs > REVIEW {
            self.give_up();
        }
        worth
    }

    /// Lets the plain routine do the work from now on.
    fn give_up(&self) {
        self.routine.set(self.plain.get());
        self.state.set(State::Plain);
    }

    /// Runs the loop until its cell is 0, starting with a cell that isn't.
    #[inline]
    pub fn run(
        &self,
        all: &[Self],
        cells: &mut [C],
        pointer: usize,
        shared: &mut Shared<C>,
    ) -> usize {
        assert!(pointer < cells.len());
        // SAFETY: the pointer is on the tape, and so is every cell a routine
        // touches: it checks the window of each stretch before it starts it,
        // and `new` made sure that a window is never longer than the tape.
        unsafe { self.enter(all, cells.as_mut_ptr(), cells.len(), pointer, shared) }
    }

    /// The same without looking whether the pointer is on the tape.
    pub unsafe fn enter(
        &self,
        all: &[Self],
        cells: *mut C,
        len: usize,
        pointer: usize,
        shared: &mut Shared<C>,
    ) -> usize {
        unsafe { (self.routine.get())(&self.nest, all, cells, len, pointer, shared) }
    }
}

/// How many runs to look at before choosing a routine, and after how many to
/// look again.
const TRIALS: u32 = 16;
const REVIEW: u32 = 1024;
/// A loop with this many times fewer rounds than another one is rare.
const RARE: u32 = 8;
/// How many times the steps of a loop the one around it can have to be compiled
/// in its place.
const LARGER: usize = 2;
/// How many steps or rounds a run has to take on average to be worth it, first
/// without and then with a JIT.
const REMEMBER: [u32; 2] = [16, 64];
const LOOK_UP: [u32; 2] = [2, 16];

/// Finds out whether a loop that stays within a few cells is worth remembering.
unsafe fn watch<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let this = all.get_unchecked(nest.id);
        let first = pointer.wrapping_add_signed(this.left.get() as isize);
        if first <= len - LOCAL_CELLS {
            let before = &*cells.add(first).cast::<Cells<C>>();
            let steps = || super::steps_taken(shared.program, nest, before, pointer - first);
            let memory = &mut shared.learned.memory;
            if this.judge(remember, REMEMBER, steps) && memory.is_empty() {
                let nothing = [C::default(); LOCAL_CELLS];
                *memory = vec![(0, nothing, nothing); 1 << MEMORY_BITS];
            }
        }
        (this.plain.get())(nest, all, cells, len, pointer, shared)
    }
}

/// Runs a loop that stays within a few cells, unless it has already run with
/// the same values in them.
unsafe fn remember<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let this = all.get_unchecked(nest.id);
        let first = pointer.wrapping_add_signed(this.left.get() as isize);
        if first > len - LOCAL_CELLS {
            return (this.plain.get())(nest, all, cells, len, pointer, shared);
        }
        let block = cells.add(first).cast::<Cells<C>>();
        let before = *block;
        let runs = this.runs.get() + 1;
        this.runs.set(runs);
        if runs == REVIEW {
            this.runs.set(0);
            if this.hits.replace(0) < REVIEW / 2 {
                this.give_up();
            }
        }
        // Low bytes are enough to choose an entry. All of every cell, and the
        // loop itself, have to be the same to use it.
        let id = nest.id + 1;
        let bits = u64::from_le_bytes(before.map(Cell::low_byte)) ^ id as u64;
        let hash = (bits.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - MEMORY_BITS)) as usize;
        let entry = shared.learned.memory.get_unchecked(hash);
        if entry.0 == id && entry.1 == before {
            *block = entry.2;
            this.hits.set(this.hits.get() + 1);
            return pointer;
        }
        let at = (this.plain.get())(nest, all, cells, len, pointer, shared);
        if at != LEFT {
            shared.learned.memory[hash] = (id, before, *block);
        }
        at
    }
}

/// Runs a loop of searches and additions. If a round ends where it began and
/// none of its additions is on the way of a search, the next rounds take the
/// same way, so all of them can be done at once.
unsafe fn retrace<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let this = all.get_unchecked(nest.id);
        let carried = [0; CARRIED];
        let mut r = Runner {
            items: &nest.items,
            all,
            cells,
            len,
            pointer,
            shared,
            carried,
            began: 0,
            ways: [(0, 0); 2],
            way: (LEFT, 0),
        };
        if !r.fits(nest.window) {
            return LEFT;
        }
        let mut ways = [(0, 0); ITEMS];
        let mut changes = [(0, 0); ITEMS];
        let (mut searches, mut additions) = (0, 0);
        for (i, (kind, item)) in nest.items().enumerate() {
            let cell = r.pointer.wrapping_add_signed(item.to as isize);
            if kind.searches() {
                if !r.seek::<PLAIN>(i) {
                    return LEFT;
                }
                ways[searches] = (cell.min(r.pointer), cell.max(r.pointer));
                searches += 1;
            } else {
                r.add(i);
                changes[additions] = (cell, item.plus);
                additions += 1;
            }
        }
        r.pointer = r.pointer.wrapping_add_signed(nest.shift as isize);
        let at = r.pointer;
        let left = *r.cell(0);
        // Don't keep trying with a loop that rarely gains from it.
        let runs = this.runs.get() + 1;
        this.runs.set(runs);
        if runs == REVIEW {
            this.runs.set(0);
            if this.hits.replace(0) < REVIEW / 8 {
                this.give_up();
            } else {
                this.state.set(State::Better);
            }
        }
        if left == C::default() {
            return at;
        }
        let ways = &ways[..searches];
        let changes = &changes[..additions];
        let step = changes.iter().filter(|&&(cell, _)| cell == pointer);
        let step = step.fold(0_u32, |sum, &(_, plus)| sum.wrapping_add(plus));
        let clear = |&(cell, _): &(usize, u32)| ways.iter().all(|w| cell < w.0 || cell > w.1);
        if at == pointer && (step == 1 || step == u32::MAX) && changes.iter().all(clear) {
            this.hits.set(this.hits.get() + 1);
            let rounds = left.times(step.wrapping_neg());
            for &(cell, plus) in changes {
                let cell = cells.add(cell);
                *cell = (*cell).plus(plus.wrapping_mul(rounds));
            }
            return at;
        }
        (this.plain.get())(nest, all, cells, len, at, r.shared)
    }
}

/// Runs a counted loop. If it often takes several rounds, a table says what
/// they add up to.
unsafe fn count_down<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let this = all.get_unchecked(nest.id);
        let rounds = (*cells.add(pointer)).times(1);
        this.judge(look_up, LOOK_UP, || rounds);
        (this.plain.get())(nest, all, cells, len, pointer, shared)
    }
}

unsafe fn look_up<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let this = all.get_unchecked(nest.id);
        let left = pointer.wrapping_add_signed(nest.window.left as isize);
        let rounds = (*cells.add(pointer)).times(1) as usize;
        if left >= len - nest.window.span as usize || rounds >= 256 {
            return (this.plain.get())(nest, all, cells, len, pointer, shared);
        }
        let table = this.table.get_or_init(|| Table::of(nest).unwrap());
        let sums = table.sums.get_unchecked(rounds);
        let cell = |i: usize| {
            let by = *table.cells.get_unchecked(i) as isize;
            cells.add(pointer.wrapping_add_signed(by))
        };
        let count = table.cells.len();
        let mut values = [0; COUNTED];
        for (i, value) in values.iter_mut().enumerate().take(count) {
            *value = (*cell(i)).times(1);
        }
        for (i, sum) in sums.iter().enumerate().take(count) {
            let products = sum
                .iter()
                .zip(values)
                .map(|(times, value)| times.wrapping_mul(value));
            let total = products.fold(sum[COUNTED], u32::wrapping_add);
            *cell(i) = C::default().plus(total);
        }
        *cells.add(pointer) = C::default();
        pointer
    }
}

/// Runs a loop like `[->+]`, which hands a value from cell to cell. Nothing
/// else changes on the way, so it's a search for the cell where the two add up
/// to 0.
unsafe fn hunt<C: Cell>(
    nest: &Nest,
    _: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let (by, plus) = nest.hunt().unwrap_unchecked();
        let by = by as isize;
        let wanted = C::default().plus(plus);
        let first = cells.add(pointer);
        *first = (*first).plus(plus);
        let next = pointer.wrapping_add_signed(by);
        let at = if next < len {
            C::far(cells, len, next, by, wanted)
        } else {
            pointer
        };
        let found = next < len && *cells.add(at) == wanted;
        let last = cells.add(at);
        *last = (*last).plus(plus.wrapping_neg());
        if found {
            return at;
        }
        shared.pointer = at;
        shared.step = nest.start + 1;
        LEFT
    }
}

/// For a nest that doesn't fit on the tape.
unsafe fn stand_aside<C: Cell>(
    nest: &Nest,
    _: &[Routines<C>],
    _: *mut C,
    _: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    shared.pointer = pointer;
    shared.step = nest.start + 1;
    LEFT
}

/// Looks at four cells at a time while they are on the tape.
#[inline(never)]
pub(super) unsafe fn far<C: Cell>(
    cells: *const C,
    len: usize,
    mut at: usize,
    by: isize,
    wanted: C,
) -> usize {
    let last = by.wrapping_mul(4);
    if by.unsigned_abs() < isize::MAX as usize / 8 {
        while at.wrapping_add_signed(last) < len {
            for i in 0..4 {
                let cell = at.wrapping_add_signed(by * i);
                if unsafe { *cells.add(cell) } == wanted {
                    return cell;
                }
            }
            at = at.wrapping_add_signed(last);
        }
    }
    unsafe { near(cells, len, at, by, wanted) }
}

/// Looks at one cell at a time.
#[inline]
unsafe fn near<C: Cell>(cells: *const C, len: usize, mut at: usize, by: isize, wanted: C) -> usize {
    while unsafe { *cells.add(at) } != wanted {
        let next = at.wrapping_add_signed(by);
        if next >= len {
            break;
        }
        at = next;
    }
    at
}

/// What a search does besides moving on: nothing, add to the cells it passes,
/// or one of the shortcuts described at [`Kind`].
const PLAIN: u8 = 0;
const ADD: u8 = 1;
const RETURN: u8 = 2;
const SLIDE: u8 = 3;
const RESUME: u8 = 4;
const UNWIND: u8 = 5;

struct Runner<'a, 'b, 'i, C> {
    items: &'a [Item],
    all: &'a [Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &'a mut Shared<'b, 'i, C>,
    /// Values on their way to the next round.
    carried: [u32; CARRIED],
    /// Where the last search or loop began.
    began: usize,
    /// Where the last two searches began and ended.
    ways: [(usize, usize); 2],
    /// Where the first search of the last round began and ended.
    way: (usize, usize),
}

impl<C: Cell> Runner<'_, '_, '_, C> {
    #[inline(always)]
    fn item(&self, i: usize) -> &Item {
        &self.items[i]
    }

    /// The cell at this distance from the pointer.
    #[inline(always)]
    unsafe fn cell(&self, by: i32) -> *mut C {
        unsafe {
            self.cells
                .add(self.pointer.wrapping_add_signed(by as isize))
        }
    }

    #[inline(always)]
    fn fits(&mut self, window: Window) -> bool {
        let left = self.pointer.wrapping_add_signed(window.left as isize);
        if left < self.len - window.span as usize {
            return true;
        }
        self.leave(self.pointer, window.step)
    }

    #[cold]
    #[inline(never)]
    fn leave(&mut self, pointer: usize, step: u32) -> bool {
        self.shared.pointer = pointer;
        self.shared.step = step as usize;
        false
    }

    #[inline(always)]
    unsafe fn add(&mut self, i: usize) {
        unsafe {
            let item = self.item(i);
            let cell = self.cell(item.to);
            *cell = (*cell).plus(item.plus);
        }
    }

    #[inline(always)]
    unsafe fn set(&mut self, i: usize) {
        unsafe {
            let item = self.item(i);
            *self.cell(item.to) = C::default().plus(item.plus);
        }
    }

    #[inline(always)]
    unsafe fn mix(&mut self, i: usize) {
        unsafe {
            let item = self.item(i);
            let value = (*self.cell(item.from)).times(item.times);
            let cell = self.cell(item.to);
            *cell = (*cell).plus(value.wrapping_add(item.plus));
        }
    }

    #[inline(always)]
    unsafe fn copy(&mut self, i: usize) {
        unsafe {
            let item = self.item(i);
            let value = (*self.cell(item.from)).times(item.times);
            *self.cell(item.to) = C::default().plus(value.wrapping_add(item.plus));
        }
    }

    #[inline(always)]
    unsafe fn carry(&mut self, i: usize) {
        unsafe {
            let item = self.item(i);
            let cell = self.cell(item.from);
            let plus = item.plus;
            self.carried[i] = (*cell)
                .times(1)
                .wrapping_add(self.carried[i])
                .wrapping_add(plus);
            *cell = C::default();
        }
    }

    #[inline(always)]
    unsafe fn put_down(&mut self, i: usize) {
        unsafe {
            let cell = self.cell(self.item(i).from);
            *cell = (*cell).plus(self.carried[i]);
        }
    }

    /// Before the first round, the cell to move to may hold something. Add it
    /// to the first one that moves there.
    #[inline(always)]
    unsafe fn prepare_pull(&mut self, i: usize) {
        unsafe {
            let item = self.item(i);
            let cell = self.cell(item.from);
            *cell = (*cell).plus((*self.cell(item.to)).times(1));
        }
    }

    #[inline(always)]
    unsafe fn pull(&mut self, i: usize) {
        unsafe {
            let item = self.item(i);
            *self.cell(item.to) = *self.cell(item.from);
        }
    }

    /// The last cell that was moved is still there.
    #[inline(always)]
    unsafe fn finish_pull(&mut self, i: usize) {
        unsafe { *self.cell(self.item(i).to) = C::default() }
    }

    #[inline(always)]
    unsafe fn rungs(&mut self, i: usize) {
        unsafe {
            let item = self.item(i);
            let count = (*self.cell(0)).times(1).min(item.plus);
            let cell = self.cell(item.to);
            *cell = (*cell).plus(count.wrapping_mul(item.times));
        }
    }

    #[inline(always)]
    unsafe fn down(&mut self, i: usize) {
        unsafe {
            let cell = self.cell(0);
            let left = (*cell).times(1).saturating_sub(self.item(i).plus);
            *cell = C::default().plus(left);
        }
    }

    #[inline(always)]
    unsafe fn holds(&self, i: usize) -> bool {
        unsafe { *self.cell(self.item(i).to) != C::default() }
    }

    #[inline(always)]
    unsafe fn seek<const MODE: u8>(&mut self, i: usize) -> bool {
        unsafe {
            let item = self.item(i);
            let (by, plus, window) = (item.from as isize, item.plus, item.window);
            let mut at = self.pointer.wrapping_add_signed(item.to as isize);
            if MODE == SLIDE && *self.cells.add(at) != C::default() && self.slide(i, at) {
                self.pointer = at;
                self.began = at;
                return true;
            }
            if MODE == RETURN && (self.began < at) == (by < 0) {
                at = self.began;
            }
            if MODE == UNWIND {
                let (began, ended) = self.ways[0];
                if self.pointer == ended && (began < at) == (by < 0) {
                    at = began;
                }
            }
            self.began = at;
            if MODE == RESUME && self.way.0 == at {
                at = self.way.1;
            }
            let mut near = 4_u32;
            loop {
                let cell = self.cells.add(at);
                if *cell == C::default() {
                    break;
                }
                let next = at.wrapping_add_signed(by);
                if next >= self.len {
                    let item = self.item(i);
                    let before = at.wrapping_sub(item.times as i32 as usize);
                    return self.leave(before, item.index);
                }
                if MODE == ADD {
                    *cell = (*cell).plus(plus);
                }
                at = next;
                if MODE != ADD {
                    near = near.wrapping_sub(1);
                    if near == 0 {
                        at = C::far(self.cells, self.len, at, by, C::default());
                    }
                }
            }
            self.pointer = at;
            if MODE == PLAIN || MODE == RESUME {
                self.ways = [self.ways[1], (self.began, at)];
            }
            if MODE == RESUME {
                // The next round has to look at the cells that may change.
                let same = at.wrapping_add_signed(-by * plus as isize);
                let valid = same == self.began || (same > self.began) == (by > 0);
                self.way = (if valid { self.began } else { LEFT }, same);
            }
            self.fits(window)
        }
    }

    /// Searches for a 0 from this cell on, and on the way does what the loop
    /// after the search would do on its way back. Returns whether it did.
    #[inline(always)]
    unsafe fn slide(&mut self, i: usize, start: usize) -> bool {
        unsafe {
            let by = self.item(i).from as isize;
            let nest = &self.all.get_unchecked(self.item(i + 1).index as usize).nest;
            let from = nest.items[0].from as isize;
            let window = nest.window;
            // The other loop may be too long for the tape at all.
            let room = self.len.saturating_sub(window.span as usize);
            let fits = |at: usize| at.wrapping_add_signed(window.left as isize) < room;
            if !fits(start) {
                return false;
            }
            let mut at = start;
            let mut held = C::default();
            // Four rounds at a time, while none of them is the last.
            let zero = C::default();
            let cell = |at: usize, i: isize| self.cells.add(at.wrapping_add_signed(by * i));
            while fits(at)
                && fits(at.wrapping_add_signed(by * 3))
                && *cell(at, 0) != zero
                && *cell(at, 1) != zero
                && *cell(at, 2) != zero
                && *cell(at, 3) != zero
            {
                let first = at.wrapping_add_signed(from);
                let values = [0, 1, 2, 3].map(|i| *cell(first, i));
                *cell(first, 0) = held;
                *cell(first, 1) = values[0];
                *cell(first, 2) = values[1];
                *cell(first, 3) = values[2];
                held = values[3];
                at = at.wrapping_add_signed(by * 4);
            }
            // Each round checks the window of the next one, whose cells are
            // all this loop touches.
            while fits(at) && *self.cells.add(at) != C::default() {
                let cell = self.cells.add(at.wrapping_add_signed(from));
                held = std::mem::replace(&mut *cell, held);
                at = at.wrapping_add_signed(by);
            }
            // The moves between the two loops have to stay on the tape too.
            let between = self.item(i).window;
            let first = at.wrapping_add_signed(between.left as isize);
            if fits(at) && first < self.len - between.span as usize {
                let cell = self.cells.add(at.wrapping_add_signed(from));
                *cell = (*cell).plus(held.times(1));
                return true;
            }
            // Too close to the end of the tape. Put everything back.
            while at != start {
                at = at.wrapping_add_signed(-by);
                let cell = self.cells.add(at.wrapping_add_signed(from));
                held = std::mem::replace(&mut *cell, held);
            }
            false
        }
    }

    #[inline(always)]
    unsafe fn inner(&mut self, i: usize) -> bool {
        unsafe {
            let item = self.item(i);
            let (window, index) = (item.window, item.index);
            self.pointer = self.pointer.wrapping_add_signed(item.to as isize);
            self.began = self.pointer;
            if *self.cell(0) != C::default() {
                let inner = self.all.get_unchecked(index as usize);
                self.pointer = (inner.routine.get())(
                    &inner.nest,
                    self.all,
                    self.cells,
                    self.len,
                    self.pointer,
                    self.shared,
                );
                if self.pointer == LEFT {
                    return false;
                }
            }
            self.fits(window)
        }
    }

    #[inline(always)]
    unsafe fn stop(&mut self, i: usize) -> bool {
        unsafe {
            let item = *self.item(i);
            self.pointer = self.pointer.wrapping_add_signed(item.to as isize);
            if *self.cell(0) != C::default() {
                let before = self.pointer.wrapping_sub(item.times as i32 as usize);
                return self.leave(before, item.index);
            }
            self.fits(item.window)
        }
    }
}

impl<C: Cell> Runner<'_, '_, '_, C> {
    /// Does what each item says, one after the other, up to one without a kind.
    #[inline(always)]
    unsafe fn round(&mut self, kind: impl Fn(usize) -> Kind) -> bool {
        unsafe {
            let mut i = 0;
            loop {
                let on = match kind(i) {
                    // Input and output are never among a routine's items.
                    Kind::None | Kind::Output | Kind::Input => return true,
                    Kind::Add => {
                        self.add(i);
                        true
                    }
                    Kind::Set => {
                        self.set(i);
                        true
                    }
                    Kind::Mix => {
                        self.mix(i);
                        true
                    }
                    Kind::Copy => {
                        self.copy(i);
                        true
                    }
                    Kind::If => {
                        if !self.holds(i) {
                            while kind(i) != Kind::Fi {
                                i += 1;
                            }
                        }
                        true
                    }
                    Kind::Fi => true,
                    Kind::Seek => self.seek::<PLAIN>(i),
                    Kind::Return => self.seek::<RETURN>(i),
                    Kind::Unwind => self.seek::<UNWIND>(i),
                    Kind::Slide => self.seek::<SLIDE>(i),
                    Kind::Resume => self.seek::<RESUME>(i),
                    Kind::SeekAdd => self.seek::<ADD>(i),
                    Kind::Loop => self.inner(i),
                    Kind::Leave => self.stop(i),
                    Kind::Carry | Kind::Count => {
                        self.carry(i);
                        true
                    }
                    Kind::Pull => {
                        self.pull(i);
                        true
                    }
                    Kind::Rungs => {
                        self.rungs(i);
                        true
                    }
                    Kind::Down => {
                        self.down(i);
                        true
                    }
                };
                if !on {
                    return false;
                }
                i += 1;
            }
        }
    }
}

/// Runs a block, and returns where it leaves the pointer. Being part of the main
/// loop makes programs that need the steps a lot up to a fifth faster.
#[inline(always)]
pub(super) fn block<C: Cell>(
    block: &Block,
    all: &[Routines<C>],
    cells: &mut [C],
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    let len = cells.len();
    let carried = [0; CARRIED];
    let cells = cells.as_mut_ptr();
    let mut r = Runner {
        items: &block.items,
        all,
        cells,
        len,
        pointer,
        shared,
        carried,
        began: 0,
        ways: [(0, 0); 2],
        way: (LEFT, 0),
    };
    // SAFETY: as for a nest. There's a last kind that ends the round.
    let done = unsafe { r.fits(block.window) && r.round(|i| *block.kinds.get_unchecked(i)) };
    if done {
        r.pointer.wrapping_add_signed(block.shift as isize)
    } else {
        LEFT
    }
}

/// Compiles a loop that's too much for any other routine when it's run as a
/// whole for the first time.
unsafe fn all_at_once<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let this = all.get_unchecked(nest.id);
        this.compile(all, shared);
        (this.plain.get())(nest, all, cells, len, pointer, shared)
    }
}

/// Runs a loop's machine code.
unsafe fn native<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let code = all.get_unchecked(nest.id).code.get();
        jit::enter(code, all, cells, len, pointer, shared)
    }
}

/// Runs a loop item by item until it has gone around often enough to compile it.
unsafe fn warm<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe {
        let this = all.get_unchecked(nest.id);
        let mut at = pointer;
        if let Some(rounds) = &this.rounds
            && rounds.get() > 0
        {
            at = one_by_one::<C, true>(nest, all, cells, len, pointer, shared);
            if at == LEFT || rounds.get() > 0 {
                return at;
            }
        }
        // It isn't done yet.
        if !this.compiled.get() {
            this.compile_hot(all, shared);
        }
        (this.plain.get())(nest, all, cells, len, at, shared)
    }
}

/// Runs a nest whose shape has no routine of its own, item by item.
unsafe fn any<C: Cell>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    unsafe { one_by_one::<C, false>(nest, all, cells, len, pointer, shared) }
}

/// Does all rounds of a nest item by item, or only as many as it has to go
/// around before it's compiled.
#[inline(always)]
unsafe fn one_by_one<C: Cell, const COUNTED: bool>(
    nest: &Nest,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    let carried = [0; CARRIED];
    let mut r = Runner {
        items: &nest.items,
        all,
        cells,
        len,
        pointer,
        shared,
        carried,
        began: 0,
        ways: [(0, 0); 2],
        way: (LEFT, 0),
    };
    let is_move = |kind: &&Kind| matches!(kind, Kind::Count | Kind::Carry | Kind::Pull);
    let moves = nest.kinds.iter().take_while(is_move).enumerate();
    let counts = nest.kinds[0] == Kind::Count;
    unsafe {
        if !r.fits(nest.window) {
            return LEFT;
        }
        for (i, kind) in moves.clone() {
            if *kind == Kind::Pull {
                r.prepare_pull(i);
            }
        }
        loop {
            if COUNTED {
                all.get_unchecked(nest.id).saw_round();
            }
            if !r.round(|i| nest.kinds[i]) {
                return LEFT;
            }
            r.pointer = r.pointer.wrapping_add_signed(nest.shift as isize);
            let held = if counts { r.carried[0] } else { 0 };
            let mut done = (*r.cell(0)).plus(held) == C::default();
            if COUNTED
                && !done
                && let Some(rounds) = &all.get_unchecked(nest.id).rounds
            {
                rounds.set(rounds.get() - 1);
                done = rounds.get() == 0;
            }
            if done || !r.fits(nest.window) {
                for (i, kind) in moves {
                    if *kind == Kind::Pull {
                        r.finish_pull(i);
                    } else {
                        r.put_down(i);
                    }
                }
                return if done { r.pointer } else { LEFT };
            }
        }
    }
}

/// The name of a shape. Brackets stand for the items of a condition.
macro_rules! name {
    () => { "" };
    (($($inner:tt)*) $($rest:tt)*) => { concat!("I", name!($($inner)*), "F", name!($($rest)*)) };
    ($kind:ident $($rest:tt)*) => { concat!(stringify!($kind), name!($($rest)*)) };
}

macro_rules! count {
    () => { 0 };
    ($first:tt $($rest:tt)*) => { 1 + count!($($rest)*) };
}

/// The work of one round.
macro_rules! work {
    ($r:ident $i:ident;) => {};
    ($r:ident $i:ident; ($($inner:tt)*) $($rest:tt)*) => {
        if $r.holds($i) {
            $i += 1;
            work!($r $i; $($inner)*);
            $i += 1;
        } else {
            $i += 2 + count!($($inner)*);
        }
        work!($r $i; $($rest)*);
    };
    ($r:ident $i:ident; A $($rest:tt)*) => { $r.add($i); $i += 1; work!($r $i; $($rest)*); };
    ($r:ident $i:ident; Z $($rest:tt)*) => { $r.set($i); $i += 1; work!($r $i; $($rest)*); };
    ($r:ident $i:ident; M $($rest:tt)*) => { $r.mix($i); $i += 1; work!($r $i; $($rest)*); };
    ($r:ident $i:ident; C $($rest:tt)*) => { $r.copy($i); $i += 1; work!($r $i; $($rest)*); };
    ($r:ident $i:ident; J $($rest:tt)*) => { $r.carry($i); $i += 1; work!($r $i; $($rest)*); };
    ($r:ident $i:ident; K $($rest:tt)*) => { $r.carry($i); $i += 1; work!($r $i; $($rest)*); };
    ($r:ident $i:ident; P $($rest:tt)*) => { $r.pull($i); $i += 1; work!($r $i; $($rest)*); };
    ($r:ident $i:ident; R $($rest:tt)*) => { $r.rungs($i); $i += 1; work!($r $i; $($rest)*); };
    ($r:ident $i:ident; D $($rest:tt)*) => { $r.down($i); $i += 1; work!($r $i; $($rest)*); };
    ($r:ident $i:ident; S $($rest:tt)*) => {
        if !$r.seek::<PLAIN>($i) { return LEFT; }
        $i += 1; work!($r $i; $($rest)*);
    };
    ($r:ident $i:ident; U $($rest:tt)*) => {
        if !$r.seek::<RETURN>($i) { return LEFT; }
        $i += 1; work!($r $i; $($rest)*);
    };
    ($r:ident $i:ident; Y $($rest:tt)*) => {
        if !$r.seek::<UNWIND>($i) { return LEFT; }
        $i += 1; work!($r $i; $($rest)*);
    };
    ($r:ident $i:ident; V $($rest:tt)*) => {
        if !$r.seek::<SLIDE>($i) { return LEFT; }
        $i += 1; work!($r $i; $($rest)*);
    };
    ($r:ident $i:ident; W $($rest:tt)*) => {
        if !$r.seek::<RESUME>($i) { return LEFT; }
        $i += 1; work!($r $i; $($rest)*);
    };
    ($r:ident $i:ident; T $($rest:tt)*) => {
        if !$r.seek::<ADD>($i) { return LEFT; }
        $i += 1; work!($r $i; $($rest)*);
    };
    ($r:ident $i:ident; L $($rest:tt)*) => {
        if !$r.inner($i) { return LEFT; }
        $i += 1; work!($r $i; $($rest)*);
    };
    ($r:ident $i:ident; X $($rest:tt)*) => {
        if !$r.stop($i) { return LEFT; }
        $i += 1; work!($r $i; $($rest)*);
    };
}

/// What has to happen before the first round.
macro_rules! before {
    ($r:ident $i:ident; P $($rest:tt)*) => { $r.prepare_pull($i); $i += 1; before!($r $i; $($rest)*); };
    ($r:ident $i:ident; J $($rest:tt)*) => { $i += 1; before!($r $i; $($rest)*); };
    ($r:ident $i:ident; K $($rest:tt)*) => { $i += 1; before!($r $i; $($rest)*); };
    ($r:ident $i:ident; $($rest:tt)*) => {};
}

/// What has to happen after the last one.
macro_rules! after {
    ($r:ident $i:ident; P $($rest:tt)*) => { $r.finish_pull($i); $i += 1; after!($r $i; $($rest)*); };
    ($r:ident $i:ident; J $($rest:tt)*) => { $r.put_down($i); $i += 1; after!($r $i; $($rest)*); };
    ($r:ident $i:ident; K $($rest:tt)*) => { $r.put_down($i); $i += 1; after!($r $i; $($rest)*); };
    ($r:ident $i:ident; $($rest:tt)*) => {};
}

/// Whether the loop goes on.
macro_rules! goes_on {
    ($r:ident; J $($rest:tt)*) => {
        (*$r.cell(0)).plus($r.carried[0]) != C::default()
    };
    ($r:ident; $($rest:tt)*) => {
        *$r.cell(0) != C::default()
    };
}

macro_rules! routines {
    ($([$($item:tt)*])*) => {
        /// The routine for a shape, if it has one of its own.
        ///
        /// The compiler turns this into a binary search. A table would do as well,
        /// but on some systems every address in it makes turbofuck start later.
        fn routine<C: Cell>(wanted: u128) -> Option<Routine<C>> {
            $(if wanted == const { shape(name!($($item)*)) } {
                #[allow(unused_assignments, unused_mut, unused_variables)]
                unsafe fn run<C: Cell>(
                    nest: &Nest,
                    all: &[Routines<C>],
                    cells: *mut C,
                    len: usize,
                    pointer: usize,
                    shared: &mut Shared<C>,
                ) -> usize {
                    let carried = [0; CARRIED];
                    let mut r = Runner { items: &nest.items, all, cells, len, pointer, shared, carried, began: 0, ways: [(0, 0); 2], way: (LEFT, 0) };
                    unsafe {
                        if !r.fits(nest.window) {
                            return LEFT;
                        }
                        let mut i = 0;
                        before!(r i; $($item)*);
                        loop {
                            let mut i = 0;
                            work!(r i; $($item)*);
                            r.pointer = r.pointer.wrapping_add_signed(nest.shift as isize);
                            let done = !goes_on!(r; $($item)*);
                            if done || !r.fits(nest.window) {
                                let mut i = 0;
                                after!(r i; $($item)*);
                                return if done { r.pointer } else { LEFT };
                            }
                        }
                    }
                }
                return Some(run::<C>);
            })*
            None
        }

        #[cfg(test)]
        const SHAPES: &[&str] = &[$(name!($($item)*)),*];
    };
}

routines! {
    []
    [A]
    [C]
    [J]
    [K]
    [L]
    [M]
    [P]
    [S]
    [T]
    [U]
    [X]
    [Z]
    [A A]
    [A C]
    [A L]
    [A M]
    [A S]
    [A T]
    [A U]
    [A X]
    [A Z]
    [C A]
    [C C]
    [C L]
    [C M]
    [C S]
    [C T]
    [C U]
    [C X]
    [C Z]
    [D L]
    [J A]
    [J C]
    [J K]
    [J M]
    [J P]
    [J Z]
    [K A]
    [K C]
    [K K]
    [K M]
    [K P]
    [K Z]
    [L A]
    [L C]
    [L L]
    [L M]
    [L S]
    [L T]
    [L U]
    [L X]
    [L Z]
    [M A]
    [M C]
    [M L]
    [M M]
    [M S]
    [M T]
    [M U]
    [M X]
    [M Z]
    [P A]
    [P C]
    [P M]
    [P P]
    [P Z]
    [S A]
    [S C]
    [S L]
    [S M]
    [S S]
    [S T]
    [S U]
    [S X]
    [S Z]
    [T A]
    [T C]
    [T L]
    [T M]
    [T S]
    [T T]
    [T U]
    [T X]
    [T Z]
    [U A]
    [U C]
    [U L]
    [U M]
    [U S]
    [U T]
    [U U]
    [U X]
    [U Z]
    [V L]
    [X A]
    [X C]
    [X L]
    [X M]
    [X S]
    [X T]
    [X U]
    [X X]
    [X Z]
    [Z A]
    [Z C]
    [Z L]
    [Z M]
    [Z S]
    [Z T]
    [Z U]
    [Z X]
    [Z Z]
    [A A A]
    [A A L]
    [A A S]
    [A A X]
    [A L A]
    [A L L]
    [A L S]
    [A L T]
    [A L X]
    [A L Z]
    [A M Z]
    [A S S]
    [A T A]
    [A Z Z]
    [C C Z]
    [C M Z]
    [C Z A]
    [C Z Z]
    [J A A]
    [J A C]
    [J A M]
    [J A Z]
    [J C A]
    [J C C]
    [J C M]
    [J C Z]
    [J K A]
    [J K C]
    [J K K]
    [J K M]
    [J K P]
    [J K Z]
    [J M A]
    [J M C]
    [J M M]
    [J M Z]
    [J P A]
    [J P C]
    [J P M]
    [J P P]
    [J P Z]
    [J Z A]
    [J Z C]
    [J Z M]
    [J Z Z]
    [K A A]
    [K A C]
    [K A M]
    [K A Z]
    [K C A]
    [K C C]
    [K C M]
    [K C Z]
    [K K A]
    [K K C]
    [K K K]
    [K K M]
    [K K P]
    [K K Z]
    [K M A]
    [K M C]
    [K M M]
    [K M Z]
    [K P A]
    [K P C]
    [K P M]
    [K P P]
    [K P Z]
    [K Z A]
    [K Z C]
    [K Z M]
    [K Z Z]
    [L L A]
    [L S A]
    [M A Z]
    [M M Z]
    [M Z A]
    [M Z L]
    [M Z M]
    [M Z S]
    [M Z T]
    [M Z Z]
    [P A A]
    [P A C]
    [P A M]
    [P A Z]
    [P C A]
    [P C C]
    [P C M]
    [P C Z]
    [P M A]
    [P M C]
    [P M M]
    [P M Z]
    [P P A]
    [P P C]
    [P P M]
    [P P Z]
    [P Z A]
    [P Z C]
    [P Z M]
    [P Z Z]
    [R D L]
    [R D X]
    [S A A]
    [T S A]
    [X Z A]
    [Z Z A]
    [Z Z Z]
    [A A A A]
    [A A A L]
    [A A L L]
    [A A L S]
    [A A M Z]
    [A L A L]
    [A L A X]
    [A L C Z]
    [A L L A]
    [A L L S]
    [A L M Z]
    [A L S A]
    [A L Z A]
    [A M M Z]
    [A M Z L]
    [A S A U]
    [A S S A]
    [A T S A]
    [A X M Z]
    [A X Z A]
    [A Z Z A]
    [C Z A A]
    [J K A A]
    [J K A C]
    [J K A M]
    [J K A Z]
    [J K C A]
    [J K C C]
    [J K C M]
    [J K C Z]
    [J K K A]
    [J K K C]
    [J K K K]
    [J K K M]
    [J K K P]
    [J K K Z]
    [J K M A]
    [J K M C]
    [J K M M]
    [J K M Z]
    [J K P A]
    [J K P C]
    [J K P M]
    [J K P P]
    [J K P Z]
    [J K Z A]
    [J K Z C]
    [J K Z M]
    [J K Z Z]
    [J P A A]
    [J P A C]
    [J P A M]
    [J P A Z]
    [J P C A]
    [J P C C]
    [J P C M]
    [J P C Z]
    [J P M A]
    [J P M C]
    [J P M M]
    [J P M Z]
    [J P P A]
    [J P P C]
    [J P P M]
    [J P P Z]
    [J P Z A]
    [J P Z C]
    [J P Z M]
    [J P Z Z]
    [K K A A]
    [K K A C]
    [K K A M]
    [K K A Z]
    [K K C A]
    [K K C C]
    [K K C M]
    [K K C Z]
    [K K K A]
    [K K K C]
    [K K K K]
    [K K K M]
    [K K K P]
    [K K K Z]
    [K K M A]
    [K K M C]
    [K K M M]
    [K K M Z]
    [K K P A]
    [K K P C]
    [K K P M]
    [K K P P]
    [K K P Z]
    [K K Z A]
    [K K Z C]
    [K K Z M]
    [K K Z Z]
    [K P A A]
    [K P A C]
    [K P A M]
    [K P A Z]
    [K P C A]
    [K P C C]
    [K P C M]
    [K P C Z]
    [K P M A]
    [K P M C]
    [K P M M]
    [K P M Z]
    [K P P A]
    [K P P C]
    [K P P M]
    [K P P Z]
    [K P Z A]
    [K P Z C]
    [K P Z M]
    [K P Z Z]
    [L L M Z]
    [M A M Z]
    [M A Z L]
    [M A Z Z]
    [M C M Z]
    [M C Z Z]
    [M M Z A]
    [M M Z Z]
    [M Z A L]
    [M Z C Z]
    [M Z L A]
    [M Z L L]
    [M Z M M]
    [P P A A]
    [P P A C]
    [P P A M]
    [P P A Z]
    [P P C A]
    [P P C C]
    [P P C M]
    [P P C Z]
    [P P M A]
    [P P M C]
    [P P M M]
    [P P M Z]
    [P P Z A]
    [P P Z C]
    [P P Z M]
    [P P Z Z]
    [S A S A]
    [S A U A]
    [S L A T]
    [S L S L]
    [S T A A]
    [S X A T]
    [W A U A]
    [Z C Z Z]
    [Z L L Z]
    [A A A L L]
    [A A A S L]
    [A A L A A]
    [A ( A Z )]
    [A ( Z A )]
    [A L A X Z]
    [A L L L Z]
    [A Z C Z L]
    [A Z M Z L]
    [C Z L C Z]
    [C Z L T A]
    [J K K K A]
    [J K K K C]
    [J K K K K]
    [J K K K M]
    [J K K K P]
    [J K K K Z]
    [J K K P A]
    [J K K P C]
    [J K K P M]
    [J K K P P]
    [J K K P Z]
    [J K P P A]
    [J K P P C]
    [J K P P M]
    [J K P P Z]
    [K K K K A]
    [K K K K C]
    [K K K K M]
    [K K K K P]
    [K K K K Z]
    [K K K P A]
    [K K K P C]
    [K K K P M]
    [K K K P P]
    [K K K P Z]
    [K K P P A]
    [K K P P C]
    [K K P P M]
    [K K P P Z]
    [L A T Z S]
    [L S A U L]
    [L S M Z X]
    [M A Z M Z]
    [M C C C Z]
    [M C M Z A]
    [M C Z M Z]
    [M M C Z Z]
    [M M Z C Z]
    [M M Z L L]
    [M Z L C Z]
    [M Z L M Z]
    [S A T S Z]
    [S S Z L S]
    [W Z U A A]
    [W Z Z U A]
    [Z C C Z Z]
    [Z C M Z A]
    [Z L L L L]
    [Z M M Z Z]
    [Z X Z C Z]
    [A A A L C Z]
    [A A A L Z S]
    [A A A S L A]
    [A A A S Z L]
    [A A A Z L X]
    [A A ( A Z )]
    [A A L M M Z]
    [A A L S C Z]
    [A A S Z U Z]
    [A ( A Z A )]
    [A ( A Z ) L]
    [A ( A Z Z )]
    [A ( Z A ) A]
    [A M A M Z A]
    [A M M M Z L]
    [A S S A U S]
    [A S S A U Y]
    [A S S Z U Y]
    [A Z L A C Z]
    [A Z Z L L A]
    [C M C Z L Z]
    [C Z C Z L L]
    [( M Z Z Z )]
    [J K K K K A]
    [J K K K K C]
    [J K K K K M]
    [J K K K K P]
    [J K K K K Z]
    [J K K K P A]
    [J K K K P C]
    [J K K K P M]
    [J K K K P P]
    [J K K K P Z]
    [J K K P P A]
    [J K K P P C]
    [J K K P P M]
    [J K K P P Z]
    [K K K K P A]
    [K K K K P C]
    [K K K K P M]
    [K K K K P P]
    [K K K K P Z]
    [K K K P P A]
    [K K K P P C]
    [K K K P P M]
    [K K K P P Z]
    [M M Z L L L]
    [M Z A T S A]
    [M Z L V L Z]
    [M Z M Z M Z]
    [S S A U S A]
    [V L A S S L]
    [W Z Z Z U A]
    [Z ( Z Z ) A]
    [Z M M Z L S]
    [Z Z A L L A]
    [Z Z Z Z Z Z]
    [A A A A L S L]
    [A A A L S A L]
    [A A A L S A X]
    [A A C M Z L L]
    [A A ( M A Z )]
    [A A ( M Z A )]
    [A A L Z S A Z]
    [A A S S A U Y]
    [A ( M Z Z ) A]
    [A ( Z A ) M Z]
    [A ( Z Z ) M Z]
    [A L ( C Z A )]
    [A L L L L L X]
    [A S Z A A S Z]
    [J K K K K P A]
    [J K K K K P C]
    [J K K K K P M]
    [J K K K K P Z]
    [J K K K P P A]
    [J K K K P P C]
    [J K K K P P M]
    [J K K K P P Z]
    [K K K K P P A]
    [K K K K P P C]
    [K K K K P P M]
    [K K K K P P Z]
    [M A Z L C A Z]
    [M M Z L L C Z]
    [M M Z L M C Z]
    [M M Z M A L L]
    [M Z ( A M Z )]
    [M Z L C Z L Z]
    [S S A T L S L]
    [S S Z U S A A]
    [Z C C Z Z Z Z]
    [A A A A L S X A]
    [A A A ( A M Z )]
    [A A A ( M A Z )]
    [A A A L S M M Z]
    [A A ( C Z A A )]
    [A L L A A L L A]
    [A L Z L A Z L Z]
    [A S A S Z L L Z]
    [A Z A A A A L X]
    [L L L A L Z A A]
    [M M C Z L M Z A]
    [M M Z L M M Z Z]
    [M M Z L X C Z L]
    [M Z L C Z L Z L]
    [M Z L V L Z M Z]
    [M Z M Z M Z M Z]
    [S S A Z A U S A]
    [S S Z L Z A S S]
    [A A A A A A A L Z]
    [A ( M M Z Z ) M Z]
    [A L A Z L Z A L Z]
    [A L L Z Z A L L A]
    [A L Z A L A Z L Z]
    [A L Z L Z A L Z A]
    [A Z Z L C Z L C Z]
    [A Z Z L C Z X C Z]
    [M M Z L C M Z C Z]
    [M M Z L M M Z C Z]
    [M Z C Z ( M Z Z )]
    [M Z M Z ( M A Z )]
    [A A L L L L A A M Z]
    [A L L L L L L L L L]
    [M M Z ( Z A ) A L A]
    [M M Z L M Z L S L S]
    [M Z A ( A Z Z A ) L]
    [L S C Z L ( M Z ) Z L]
    [M A M A Z ( Z M Z ) Z]
    [M M Z A ( Z Z ) L A A]
    [Z A Z C ( Z Z ) M A Z]
    [A ( M Z Z ) A C M Z M Z]
    [A M M Z A L Z ( A A Z )]
    [A M M Z ( Z Z ) ( A Z )]
    [M M A A M Z ( Z A ) X A]
    [M M M Z A A ( Z A ) X A]
    [M M Z L S S S Z U S S Z]
    [A M Z L A L Z A L S Z L S]
    [A Z Z ( Z C Z ) C Z X C Z]
    [W Z Z Z Z Z Z Z Z Z Z U A]
    [A L L A A Z Z L L Z Z L L A]
    [A L L A Z Z A L L Z Z L L A]
    [A M M Z ( A Z A ) ( Z A Z )]
    [A S S M ( A Z ) C M C Z L L]
    [A Z Z ( Z C Z ) C Z ( A Z )]
    [C Z Z ( Z Z ) ( C Z Z ) A A]
    [M M Z A ( A Z A ) ( Z A Z )]
    [M M Z A ( A Z A ) ( Z Z A )]
    [M Z L A A A L S A L L Z L L]
    [S L S Z T L L L T X L X L T]
    [Z Z ( Z C Z ) C Z ( A Z ) A]
}

#[cfg(test)]
mod tests {
    use super::SHAPES;

    #[test]
    fn every_shape_is_listed_once() {
        let mut shapes = SHAPES.to_vec();
        shapes.sort_unstable();
        shapes.dedup();
        assert_eq!(shapes.len(), SHAPES.len());
    }
}
