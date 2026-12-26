//! A first version of some steps in machine code.
//!
//! This turns one step after the other into a few instructions, without looking
//! at what a loop does. That takes about as long as running each step a few
//! times, so it's worth it long before working out the loops is. Steps that get
//! to an end of the tape are up to the engine, which goes on from there.
//!
//! Every cell that the pointer has been at is on the tape, and so are all between
//! two of them. The code only has to check that where a step goes further. The
//! last cells of the tape are up to the engine as well, except on a short one.
//! Then each check to the right also holds for that many more cells, and most
//! steps need none.
//!
//! Each change goes to the tape at once, so the engine can always take over. But
//! the values of the last few cells also stay in registers up to the next
//! bracket, because it takes a while to load what has just been stored.
//!
//! Each loop counts how often it goes around. That tells which loops are worth
//! more than a draft.

use std::ops::Range;

use super::arch::{Assembler, Jump, REACH, Register};
use super::compiler::Functions;
use crate::program::{Action, Division, Program, Step};

/// Where a program is if a loop's routine knows that, or if it has to stop.
pub const ELSEWHERE: u32 = u32::MAX;
/// Added to the step if a loop's counter is over.
pub const OVER: u32 = 1 << 31;
/// Where the code can be entered.
#[derive(Clone, Copy)]
pub struct Entry {
    pub at: u32,
    /// How many cells there have to be on the tape after the current one. The
    /// code won't check that any more.
    pub room: i32,
}

/// For a step where it can't be entered.
pub const NOWHERE: Entry = Entry {
    at: u32::MAX,
    room: 0,
};

/// How many cells a search looks at before it calls a function.
const NEAR: usize = 4;

/// How many cells can have their values in registers. Every cell has one that it
/// shares with those this far away. All of them have the value of the current
/// cell where the code can be entered.
const HELD: usize = 8;
const REGISTERS: Range<usize> = 1..1 + HELD;

/// For a value that goes to a function or comes from one, and for a cell that
/// shares the register of another one that's needed at the same time.
const VALUE: Register = Register::PASSED;
const OTHER: Register = Register::new(0);

/// What's known about the code.
pub struct Draft {
    /// Where it can be entered, by step from the first one on.
    pub places: Vec<Entry>,
    /// All loops, in order.
    pub loops: Vec<Loop>,
    /// The part that lets a loop's routine run what's left of the loop.
    pub round: usize,
}

/// A loop of a draft.
pub struct Loop {
    pub start: usize,
    pub end: usize,
    /// The loop around it.
    pub outer: Option<usize>,
    /// How many steps are in it, without those in its loops.
    pub steps: u32,
    /// Which loop is the first one after those in it.
    pub next: usize,
    /// Whether there's input or output in it.
    pub io: bool,
    /// Whether a round of it, or of a loop in it, can end at another cell than it
    /// began.
    pub moves: bool,
    /// Whether it runs at most once each time. The code can't be entered at its
    /// start or end then.
    pub once: bool,
    pub inside: Inside,
}

/// What's in a loop, apart from loops that run at most once each time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Inside {
    /// Only steps that a draft does well.
    Steps,
    /// No other loops than searches.
    Searches,
    Loops,
}

/// What's known about the values of cells. The cells are counted like
/// [`Writer::moved`], and there's a bit for each register.
#[derive(Clone, Copy, Default)]
struct Values {
    /// Which cells' values are in the registers, if there's one.
    cells: [i32; HELD],
    there: u8,
    /// Whether all other bits of the register are 0.
    trimmed: u8,
    /// Whether the value isn't 0 for sure.
    some: u8,
    /// The last cell that was set to a number.
    number: Option<(i32, u32)>,
}

impl Values {
    /// Two ways come together here, and these are the values on the other one.
    #[inline]
    fn meet(&mut self, other: &Self) {
        let mut same = 0;
        for i in 0..HELD {
            same |= u8::from(self.cells[i] == other.cells[i]) << i;
        }
        self.there &= other.there & same;
        self.trimmed &= other.trimmed;
        self.some &= other.some;
        if self.number != other.number {
            self.number = None;
        }
    }
}

/// Where the parts are that all steps share.
#[derive(Default)]
struct Parts {
    leave: usize,
    print: usize,
    read: usize,
    round: usize,
}

/// Which cells are on the tape for sure, by their distance from the pointer.
#[derive(Clone, Copy)]
struct Window {
    /// The first and the last one that the pointer has been at.
    left: i32,
    right: i32,
    /// The last one that's there because the pointer isn't at one of the last
    /// cells of the tape.
    room: i32,
}

impl Window {
    /// The last cell that's on the tape for sure.
    fn last(self) -> i32 {
        self.right.max(self.room)
    }

    /// Two ways come together here, and this is what's known on the other one.
    fn meet(&mut self, other: Self) {
        self.left = self.left.max(other.left);
        self.right = self.right.min(other.right);
        self.room = self.room.min(other.room);
    }
}

/// A loop that hasn't ended yet, and what's known about the one around it.
struct Open {
    index: usize,
    /// The jump over it, unless it always runs.
    skip: Option<Jump>,
    /// What's known at that jump, if the loop runs at most once.
    once: Option<Values>,
    /// What's still known about the cells after any number of rounds.
    window: Window,
    /// Whether a round can end to the right of the cell where it began.
    right: bool,
    /// Where it begins, as in [`Writer::moved`].
    start: i32,
    /// The last cell that has to be on the tape when a round of it or of a loop
    /// around it ends, if the code doesn't check that then.
    needs: i32,
    /// Whether its counter is in a register.
    held: bool,
    steps: u32,
    io: bool,
}

struct Writer<'a> {
    program: &'a Program<'a>,
    functions: &'a Functions,
    code: Assembler<'a>,
    first: usize,
    places: Vec<Entry>,
    parts: Parts,
    loops: Vec<Loop>,
    /// The loops around the current step.
    open: Vec<Open>,
    /// How many steps of the innermost loop there are so far, and whether one is
    /// input or output.
    steps: u32,
    io: bool,
    /// How far the current step's cell is from the pointer, and the one before it.
    at: i32,
    before: i32,
    /// How far the code has moved the pointer, without loops that have ended.
    moved: i32,
    window: Window,
    /// How many of the last cells of the tape are up to the engine.
    last: i32,
    /// Whether the ends of the tape are joined. A cell that the pointer has been
    /// at can be at the other end then.
    wrap: bool,
    values: Values,
    /// The last instructions, if they only store a number in the cell at this
    /// distance.
    stored: Option<(Range<usize>, i32)>,
    /// The jumps for cells that aren't on the tape, a move, and the step that
    /// the engine goes on with then.
    outside: Vec<(Jump, i32, usize)>,
    /// Where the code begins that these jumps are in.
    since: usize,
}

impl Draft {
    /// Writes these steps into the room, and also returns how many instructions
    /// that takes. Returns nothing if there are too many, or if some move is too
    /// far.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    pub fn new(
        program: &Program,
        steps: Range<usize>,
        functions: &Functions,
        scale: u32,
        (last, wrap): (usize, bool),
        room: &mut [u32],
    ) -> Option<(usize, Self)> {
        let mut writer = Writer {
            program,
            functions,
            code: Assembler::new(scale, room),
            first: steps.start,
            places: vec![NOWHERE; steps.len() + 1],
            parts: Parts::default(),
            loops: Vec::with_capacity(64),
            open: Vec::with_capacity(16),
            steps: 0,
            io: false,
            at: 0,
            before: 0,
            moved: 0,
            window: Window {
                left: 0,
                right: 0,
                room: 0,
            },
            last: last as i32,
            wrap,
            values: Values::default(),
            stored: None,
            outside: Vec::with_capacity(16),
            since: 0,
        };
        writer.begin();
        let mut next = steps.start;
        while next < steps.end {
            next = writer.step(next, program.steps[next])? + 1;
            // What's rare takes about as much room as the rest at most.
            if writer.code.position() - writer.since > REACH / 4 {
                writer.rest();
            }
        }
        writer.go();
        writer.code.leave_with(steps.end as u32, writer.parts.leave);
        writer.rare();
        let draft = Self {
            places: writer.places,
            loops: writer.loops,
            round: writer.parts.round,
        };
        Some((writer.code.count()?, draft))
    }
}

impl Writer<'_> {
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn begin(&mut self) {
        let functions = self.functions;
        self.code.enter_somewhere(REGISTERS);
        self.parts.leave = self.code.position();
        self.code.finish();
        let keep = self.code.position();
        self.code.keep_registers();
        self.parts.print = self.code.position();
        let stop = self.code.call_to_print(functions.print, keep);
        self.stop(stop);
        self.parts.read = self.code.position();
        let stop = self
            .code
            .call_to_read(functions.read, functions.input, keep);
        self.stop(stop);
        self.parts.round = self.code.position();
        let stop = self.code.call_for_round(functions.round, REGISTERS);
        self.stop(stop);
    }

    /// Ends the program, or lets the steps take over: whoever has just been
    /// called knows which.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn stop(&mut self, jump: Jump) {
        self.code.land(jump);
        self.code.leave_with(ELSEWHERE, self.parts.leave);
    }

    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn enter_here(&mut self, step: usize) {
        let needs = self.open.last().map_or(i32::MIN, |open| open.needs);
        self.places[step - self.first] = Entry {
            at: self.code.position() as u32,
            room: self.window.room.max(needs.saturating_sub(self.moved)),
        };
        self.stored = None;
    }

    fn land(&mut self, jump: Option<Jump>) {
        if let Some(jump) = jump {
            self.code.land(jump);
            self.stored = None;
        }
    }

    /// Ends a part of the code, because most jumps don't lead far enough to leave
    /// everything else to the end.
    fn rest(&mut self) {
        let on = self.code.jump();
        self.rare();
        for open in &mut self.open {
            open.skip = open.skip.map(|skip| self.code.extend(skip));
        }
        self.code.land(on);
        self.since = self.code.position();
    }

    /// Writes what the steps up to here rarely need.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn rare(&mut self) {
        for (jump, by, step) in std::mem::take(&mut self.outside) {
            self.code.land(jump);
            self.code.travel(by);
            self.code.leave_with(step as u32, self.parts.leave);
        }
    }

    /// Writes a step. Returns the last one it stands for.
    #[inline(always)]
    fn step(&mut self, index: usize, step: Step) -> Option<usize> {
        self.before = self.at;
        self.at = self.at.checked_add(step.by)?;
        if self.at < self.window.left || self.at > self.window.last() {
            self.widen(index)?;
        }
        self.steps += 1;
        let mut last = index;
        match step.action {
            Action::Add(amount) | Action::AddClose { amount, .. } => self.add(amount),
            Action::Move { end, to } => {
                let bounds = (to.min(0), to.max(0));
                self.transfer(index, bounds, &[(to, 1)], &[]);
                last = end as usize;
            }
            Action::Split { end, first, second } => {
                let (a, b) = (first.into(), second.into());
                let bounds = (0.min(a).min(b), 0.max(a).max(b));
                self.transfer(index, bounds, &[(a, 1), (b, 1)], &[]);
                last = end as usize;
            }
            Action::Transfer(number) => {
                let transfer = &self.program.transfers[number as usize];
                let bounds = (transfer.left, transfer.right);
                self.transfer(index, bounds, &transfer.adds, &transfer.sets);
                last = transfer.end;
            }
            Action::Set(number) => self.store_number(number),
            Action::Close(_) => self.close(index),
            Action::Open { end, .. } if self.runs_once(index, end as usize) => {
                self.open_once(index);
            }
            Action::Open { left, right, .. } => self.open(index, (left, right)),
            Action::Scan { end, change } => {
                last = self.search(index, end as usize, change, 0);
            }
            Action::ReturnScan { turn: end, .. } => {
                last = self.search(index, end as usize, 0, 0);
            }
            Action::Hunt { end, plus } => last = self.search(index, end as usize, 0, plus),
            Action::Divide { end, division } => {
                last = end as usize;
                self.divide(index, last, division);
            }
            Action::Output => self.print(),
            Action::Input => self.read(),
            Action::Stay => {}
            // The loops of this program have been worked out before.
            _ => return None,
        }
        Some(last)
    }

    /// The step after this one, or nothing if it's a bracket.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn next(&self, step: usize) -> Option<usize> {
        Some(match self.program.steps[step].action {
            Action::Stay
            | Action::Add(_)
            | Action::Set(_)
            | Action::AddClose { .. }
            | Action::Output
            | Action::Input => step + 1,
            Action::Move { end, .. } | Action::Split { end, .. } => end as usize + 1,
            Action::Transfer(index) => self.program.transfers[index as usize].end + 1,
            _ => return None,
        })
    }

    /// Checks whether the pointer stays on the tape up to the next bracket. These
    /// steps run one after the other, so it gets to all of their cells.
    #[cold]
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn widen(&mut self, first: usize) -> Option<()> {
        let program = self.program;
        let (mut at, mut left, mut right) = (self.at, self.at, self.at);
        let mut last = first;
        while let Some(next) = self.next(last) {
            last = next;
            let Some(step) = program.steps.get(last) else {
                break;
            };
            at = at.checked_add(step.by)?;
            (left, right) = (left.min(at), right.max(at));
        }
        if last == first {
            // The pointer moves in any case, and then that's easier to check.
            self.go();
            (left, right) = (0, 0);
        }
        self.check(left, right, first);
        self.window.left = left.min(self.window.left);
        self.window.right = right.max(self.window.right);
        Some(())
    }

    /// Lets the engine take over at this step if one of these cells isn't on the
    /// tape.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn check(&mut self, left: i32, right: i32, step: usize) {
        let left = (left < self.window.left).then_some(left);
        // That it isn't one of the last cells of the tape says more.
        let right = (right > self.window.last()).then(|| (right - self.last).max(0));
        if let Some(right) = right {
            self.window.room = right + self.last;
        }
        if let Some(outside) = self.code.check(left, right, true) {
            // The pointer has to be at the cell before that.
            self.outside.push((outside, self.before, step));
        }
    }

    /// Moves the pointer to the current step's cell.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn go(&mut self) {
        let by = std::mem::take(&mut self.at);
        if by != 0 {
            self.code.travel(by);
            self.before -= by;
            let moved = self.moved.checked_add(by);
            self.code.failed |= moved.is_none();
            self.moved = moved.unwrap_or(0);
            // If one of these is too far away to say how far, fewer cells are.
            let Window { left, right, room } = self.window;
            self.window = Window {
                left: left.saturating_sub(by),
                right: right.saturating_sub(by),
                room: room.saturating_sub(by),
            };
        }
    }

    /// Which cell this is, no matter where the pointer is, and the register for its
    /// value.
    fn cell(&self, at: i32) -> (i32, usize) {
        let cell = self.moved.wrapping_add(at);
        (cell, cell as usize % HELD)
    }

    fn register(&self, at: i32) -> Register {
        Register::new(REGISTERS.start + self.cell(at).1)
    }

    /// If a cell's value is in its register: whether that's trimmed, and whether
    /// it isn't 0 for sure.
    #[inline(always)]
    fn value(&self, at: i32) -> Option<(bool, bool)> {
        let (cell, slot) = self.cell(at);
        let is = |bits: u8| bits >> slot & 1 != 0;
        let Values {
            there,
            trimmed,
            some,
            ..
        } = self.values;
        (is(there) && self.values.cells[slot] == cell).then_some((is(trimmed), is(some)))
    }

    #[inline(always)]
    fn note_value(&mut self, at: i32, trimmed: bool, some: bool) {
        let (cell, slot) = self.cell(at);
        let values = &mut self.values;
        let set = |bits: u8, yes: bool| bits & !(1 << slot) | u8::from(yes) << slot;
        values.cells[slot] = cell;
        values.there |= 1 << slot;
        values.trimmed = set(values.trimmed, trimmed);
        values.some = set(values.some, some);
        if values.number.is_some_and(|(other, _)| other == cell) {
            values.number = None;
        }
    }

    #[inline(always)]
    fn note_number(&mut self, at: i32, number: u32) {
        let (cell, slot) = self.cell(at);
        let values = &mut self.values;
        if values.cells[slot] == cell {
            values.there &= !(1 << slot);
        }
        values.number = Some((cell, self.code.trimmed(number)));
    }

    fn forget(&mut self) {
        self.values.there = 0;
        self.values.number = None;
    }

    /// The value of a cell, if that's known.
    #[inline(always)]
    fn number(&self, at: i32) -> Option<u32> {
        let (cell, number) = self.values.number?;
        (cell == self.cell(at).0).then_some(number)
    }

    /// Loads the value of the current step's cell into its register, unless it's
    /// there already. Returns whether it's trimmed, and whether it isn't 0 for sure.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn load(&mut self) -> (bool, bool) {
        if let Some(value) = self.value(self.at) {
            return value;
        }
        let register = self.register(self.at);
        let number = self.number(self.at);
        match number {
            Some(number) => self.code.set(register, number),
            None => self.code.load(register, self.at),
        }
        let some = number.is_some_and(|number| number != 0);
        self.note_value(self.at, true, some);
        (true, some)
    }

    #[inline(always)]
    fn add(&mut self, amount: u32) {
        if let Some(number) = self.number(self.at) {
            return self.store_number(number.wrapping_add(amount));
        }
        let (trimmed, some) = self.load();
        let register = self.register(self.at);
        self.code.add(register, register, amount);
        self.code.store(register, self.at);
        // Most loops count down from their cell's value, which isn't 0 before.
        self.note_value(self.at, trimmed && some && amount == u32::MAX, false);
    }

    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn store_number(&mut self, number: u32) {
        let mut start = self.code.position();
        if let Some((stored, at)) = self.stored.take()
            && (stored.end, at) == (start, self.at)
        {
            // Nobody has seen the last number.
            start = stored.start;
            self.code.go_back_to(start);
        }
        self.code.store_number(number, self.at);
        self.stored = Some((start..self.code.position(), self.at));
        self.note_number(self.at, number);
    }

    /// Takes the value of the current step's cell to where a function gets it.
    fn pass(&mut self) {
        if let Some(number) = self.number(self.at) {
            self.code.set(VALUE, number);
        } else {
            self.load();
            self.code.copy(VALUE, self.register(self.at));
        }
    }

    fn print(&mut self) {
        self.io = true;
        self.pass();
        self.code.print_or_call(self.parts.print);
    }

    fn read(&mut self) {
        self.io = true;
        // If the input has ended, the cell may keep its value.
        self.pass();
        self.code.call_part(self.parts.read);
        self.code.store(VALUE, self.at);
        self.code.copy(self.register(self.at), VALUE);
        self.note_value(self.at, true, false);
    }

    /// Adds multiples of a cell to others and sets some, unless it's 0. The loop
    /// that does this goes as far to the left and right as `bounds` says.
    #[inline(never)]
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn transfer(
        &mut self,
        step: usize,
        bounds: (i32, i32),
        adds: &[(i32, u32)],
        sets: &[(i32, u32)],
    ) {
        if self.number(self.at) == Some(0) {
            return;
        }
        let at = self.at;
        // A sum that doesn't fit is too far for the assembler in any case.
        let to = |distance: i32| at.saturating_add(distance);
        let (left, right) = (to(bounds.0), to(bounds.1));
        if self.last > 0 {
            // It doesn't matter here whether the loop runs at all, and then this
            // is known for the steps after it too.
            self.check(self.window.left, right, step);
        }
        let (trimmed, runs) = self.load();
        let (window, values) = (self.window, self.values);
        let outside = left < window.left || right > window.last();
        let from = self.register(at);
        let mut skip = None;
        if (outside || !sets.is_empty()) && !runs {
            skip = Some(self.code.test(from, 0, trimmed, true));
        }
        if outside {
            self.check(left, right, step);
        }
        for &(distance, times) in adds {
            self.add_times(to(distance), from, times);
        }
        for &(distance, number) in sets {
            self.code.store_number(number, to(distance));
            self.note_number(to(distance), number);
        }
        self.store_number(0);
        if runs {
            self.window.left = left.min(self.window.left);
            self.window.right = right.max(self.window.right);
        } else {
            self.window = window;
        }
        if skip.is_some() {
            self.land(skip);
            self.values.meet(&values);
            self.note_number(at, 0);
        }
    }

    /// Adds a register times a number to a cell.
    #[inline(always)]
    fn add_times(&mut self, at: i32, from: Register, times: u32) {
        let mut to = self.register(at);
        let shared = to == from;
        if shared {
            to = OTHER;
        }
        if self.number(at) == Some(0) {
            self.code.times(to, from, times);
        } else {
            if self.value(at).is_none() {
                self.code.load(to, at);
            }
            self.code.add_times(to, to, from, times);
        }
        self.code.store(to, at);
        if !shared {
            self.note_value(at, false, false);
        } else if self.number(at).is_some() {
            self.values.number = None;
        }
    }

    /// Whether the move of a search is so short that this many of them can't go
    /// past the cells after the tape.
    fn is_near(&self, step: usize, moves: usize) -> bool {
        self.program.steps[step].by.unsigned_abs() as usize <= super::MARGIN / moves
    }

    /// Writes a loop that only moves, and may add something to each cell on the
    /// way. Or it adds a number to its cell, and takes that back from the first
    /// one that holds just that. Returns the last step this is for, which isn't
    /// the loop's end if it's too much for a search.
    fn search(&mut self, start: usize, end: usize, change: u32, plus: u32) -> usize {
        let step = if plus == 0 { end } else { end - 1 };
        let by = self.program.steps[step].by;
        let (left, right) = (by < 0, by > 0);
        let moves = if plus == 0 { 1 } else { NEAR };
        if change != 0 || !self.is_near(step, moves) {
            self.open(start, (left, right));
            return start;
        }
        self.go();
        let done = self.jump_if_zero();
        if plus != 0 {
            self.add(plus);
        }
        let wanted = self.code.trimmed(plus);
        let near: [_; NEAR] = std::array::from_fn(|i| {
            let at = (i as i32 + 1) * by;
            if plus == 0 {
                self.code.look(at)
            } else {
                self.code.look_for(wanted, at)
            }
        });
        self.code.travel(NEAR as i32 * by);
        // The search can begin at one of the last cells.
        self.code
            .call_to_travel(self.functions.far, by, wanted, self.last);
        let mut arrived = [None; NEAR];
        arrived[0] = Some(self.code.jump());
        for i in (0..NEAR).rev() {
            self.code.land(near[i]);
            self.code.travel((i as i32 + 1) * by);
            if i > 0 {
                arrived[i] = Some(self.code.jump());
            }
        }
        for jump in arrived.into_iter().flatten() {
            self.code.land(jump);
        }
        if let Some(outside) = self.code.check(left.then_some(0), right.then_some(0), true) {
            // The engine makes the move that leaves the tape.
            self.outside.push((outside, -by, step));
        }
        if plus != 0 {
            self.code.store_number(0, 0);
        }
        self.land(done);
        self.window = self.after_rounds((left, right));
        self.after_loop(end);
        end
    }

    /// Lets a function run a loop that divides. If that's not possible at once,
    /// it's up to the engine.
    fn divide(&mut self, start: usize, end: usize, division: Division) {
        let right = self.at.saturating_add(division.reach() as i32);
        self.check(self.window.left, right, start);
        self.go();
        let done = self.jump_if_zero();
        let Division {
            copies,
            rest,
            least,
        } = division;
        let numbers = [copies.into(), rest.into(), least.into()];
        let failed = self.code.call_with_numbers(self.functions.divide, numbers);
        self.outside.push((failed, self.before, start));
        self.land(done);
        self.window = self.after_rounds((true, true));
        self.after_loop(end);
    }

    /// What's still known about the cells after any number of rounds of a loop
    /// that begins here. It can move the pointer to the left or right.
    fn after_rounds(&self, (left, right): (bool, bool)) -> Window {
        let window = self.window;
        Window {
            left: if left || self.wrap { 0 } else { window.left },
            right: if right || self.wrap { 0 } else { window.right },
            // The engine makes sure of so many when it enters the code.
            room: window.room.min(self.last),
        }
    }

    /// The current cell is 0 after every loop.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn after_loop(&mut self, end: usize) {
        self.forget();
        self.note_number(0, 0);
        self.enter_here(end + 1);
    }

    /// A jump that's taken if the current cell is 0, or none if it never is. Then
    /// its value is in its register, and trimmed.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn jump_if_zero(&mut self) -> Option<Jump> {
        if self.number(self.at) == Some(0) {
            return Some(self.code.jump());
        }
        let (trimmed, some) = self.load();
        let register = self.register(self.at);
        if !trimmed {
            self.code.trim(register, register);
        }
        (!some).then(|| self.code.test(register, 0, true, true))
    }

    /// Whether a loop runs at most once each time because the last thing it does
    /// is to make its cell 0, and only if it always ends where it began.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn runs_once(&self, start: usize, end: usize) -> bool {
        let steps = &self.program.steps;
        let ends_with_0 = match steps[end - 1].action {
            Action::Set(number) => self.code.trimmed(number) == 0,
            // Every loop does.
            Action::Close(_) => true,
            _ => false,
        };
        let moves = !matches!(
            steps[start].action,
            Action::Open {
                left: false,
                right: false,
                ..
            }
        );
        ends_with_0 && steps[end].by == 0 && !moves
    }

    /// What's in the loop that starts here.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn look_into(&self, start: usize) -> Inside {
        let mut inside = Inside::Steps;
        let mut step = start + 1;
        loop {
            step = match self.program.steps[step].action {
                Action::Open { end, .. } if self.runs_once(step, end as usize) => step + 1,
                Action::Close(first) if first as usize != start => step + 1,
                Action::Close(_) => return inside,
                Action::Scan { end, .. }
                | Action::ReturnScan { turn: end, .. }
                | Action::Hunt { end, .. } => {
                    inside = Inside::Searches;
                    end as usize + 1
                }
                Action::Divide { end, .. } => end as usize + 1,
                _ => match self.next(step) {
                    Some(next) => next,
                    None => return Inside::Loops,
                },
            };
        }
    }

    /// Writes the start of a loop that runs at most once each time. What's known
    /// stays known then.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn open_once(&mut self, start: usize) {
        let skip = self.jump_if_zero();
        let needs = self.open.last().map_or(i32::MIN, |open| open.needs);
        let values = self.values;
        self.begin_loop(
            start,
            false,
            Inside::Steps,
            Open {
                index: self.loops.len(),
                skip,
                once: Some(values),
                window: self.window,
                right: false,
                start: self.moved,
                needs,
                held: false,
                steps: 0,
                io: false,
            },
        );
        self.note_value(self.at, true, true);
    }

    /// Notes a loop that begins here.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn begin_loop(&mut self, start: usize, moves: bool, inside: Inside, mut open: Open) {
        self.loops.push(Loop {
            start,
            end: start,
            outer: self.open.last().map(|open| open.index),
            steps: 0,
            next: 0,
            io: false,
            moves,
            once: open.once.is_some(),
            inside,
        });
        open.steps = std::mem::take(&mut self.steps);
        open.io = std::mem::take(&mut self.io);
        self.open.push(open);
    }

    /// Notes that the innermost loop ends here.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn end_loop(&mut self, end: usize) -> Open {
        let Some(open) = self.open.pop() else {
            unreachable!("each bracket has a partner");
        };
        let next = self.loops.len();
        let this = &mut self.loops[open.index];
        (this.end, this.next) = (end, next);
        (this.steps, this.io) = (self.steps, self.io);
        (self.steps, self.io) = (open.steps, open.io | self.io);
        open
    }

    /// Writes the end of a loop that runs at most once each time.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn close_once(&mut self, end: usize) {
        let open = self.end_loop(end);
        self.code.count_down(Some(open.index));
        // The pointer has to be where it is if the loop doesn't run.
        let by = open.start - self.moved;
        let at = std::mem::replace(&mut self.at, by);
        self.go();
        self.at = at - by;
        debug_assert_eq!(self.number(self.at), Some(0));
        if let (Some(_), Some(values)) = (open.skip, open.once) {
            self.land(open.skip);
            self.window.meet(open.window);
            self.values.meet(&values);
            self.note_number(self.at, 0);
        }
    }

    /// Writes the start of a loop that can move the pointer to the left or right.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn open(&mut self, start: usize, (left, right): (bool, bool)) {
        self.go();
        if right && self.window.last() < self.last / 2 {
            // Every round would have to check that otherwise.
            self.window.room = self.last;
            if let Some(outside) = self.code.check(None, Some(0), true) {
                self.outside.push((outside, self.before, start));
            }
        }
        let skip = self.jump_if_zero();
        // Every round begins here, and all of them at this cell or none if it
        // doesn't move.
        self.window = self.after_rounds((left, right));
        let mut needs = self.open.last().map_or(i32::MIN, |open| open.needs);
        if right {
            // Then the same goes for all loops around it.
            needs = i32::MIN;
        } else if self.window.room > 0 {
            needs = needs.max(self.moved.saturating_add(self.window.room));
        }
        let (index, inside) = (self.loops.len(), self.look_into(start));
        let held = inside == Inside::Steps;
        self.begin_loop(
            start,
            left || right,
            inside,
            Open {
                index,
                skip,
                once: None,
                window: self.window,
                right,
                start: self.moved,
                needs,
                held,
                steps: 0,
                io: false,
            },
        );
        self.forget();
        self.note_value(0, true, true);
        if held {
            self.code.hold_counter(index);
        }
        self.code.align();
        self.enter_here(start + 1);
    }

    /// Writes the end of a loop.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn close(&mut self, end: usize) {
        if self.open.last().is_some_and(|open| open.once.is_some()) {
            return self.close_once(end);
        }
        self.go();
        let open = self.end_loop(end);
        let start = self.loops[open.index].start;
        if open.right && self.window.last() < open.window.room {
            // The next round relies on it.
            if let Some(outside) = self.code.check(None, Some(0), true) {
                self.outside.push((outside, self.before, end));
            }
        }
        // The next round expects the value where it was in the last one.
        let first = Register::new(REGISTERS.start + open.start as usize % HELD);
        let number = self.number(0);
        let runs_again = number != Some(0);
        let register = self.register(0);
        match (number, self.value(0)) {
            (Some(0), _) => {}
            (Some(number), _) => self.code.set(first, number),
            (_, None) => self.code.load(first, 0),
            (_, Some((false, _))) => self.code.trim(first, register),
            (_, Some(_)) if register != first => self.code.copy(first, register),
            _ => {}
        }
        self.code.count_down((!open.held).then_some(open.index));
        if runs_again {
            let round = self.places[start + 1 - self.first].at as usize;
            self.code.next_round(first, round);
        }
        if open.held {
            self.code.drop_counter(open.index);
        }
        if runs_again {
            // Its counter is over then.
            let over = self.code.test(first, 0, true, false);
            self.outside.push((over, 0, OVER as usize + start + 1));
        }
        self.land(open.skip);
        self.window = open.window;
        self.moved = open.start;
        self.after_loop(end);
    }
}
