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
//! Each loop counts how often it goes around. That tells which loops are worth
//! more than a draft.

use std::ops::Range;

use super::arch::{Assembler, Jump, REACH, Register};
use super::compiler::Functions;
use crate::program::{Action, Program, Step};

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

/// The value of a step's cell, and one for the other cells it changes. Where the
/// code can be entered, the first one has the value of the current cell.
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
}

/// What's known about a cell's value.
#[derive(Clone, Copy)]
enum Known {
    Number(u32),
    /// It's in `VALUE`, and so are other bits unless it's trimmed. It may also be
    /// known that it isn't 0.
    There {
        trimmed: bool,
        some: bool,
    },
}

/// Where the parts are that all steps share.
#[derive(Default)]
struct Parts {
    leave: usize,
    over: usize,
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
}

/// A loop that hasn't ended yet, and what's known about the one around it.
struct Open {
    index: usize,
    /// The jump over it, unless it always runs.
    skip: Option<Jump>,
    /// What's still known about the cells after any number of rounds.
    window: Window,
    /// Whether a round can end to the right of the cell where it began.
    right: bool,
    /// Where it begins, as in [`Writer::moved`].
    start: i32,
    /// The last cell that has to be on the tape when a round of it or of a loop
    /// around it ends, if the code doesn't check that then.
    needs: i32,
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
    /// The only cell with a value that's known, by its distance.
    known: Option<(i32, Known)>,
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
            known: None,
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
    fn begin(&mut self) {
        let functions = self.functions;
        self.code.enter_somewhere();
        self.parts.over = self.code.position();
        self.code.pass_top_bit();
        self.parts.leave = self.code.position();
        self.code.finish();
        self.parts.print = self.code.position();
        let stop = self.code.call_to_print(functions.print);
        self.stop(stop);
        self.parts.read = self.code.position();
        let stop = self.code.call_to_read(functions.read, functions.input);
        self.stop(stop);
        self.parts.round = self.code.position();
        let stop = self.code.call_for_round(functions.round);
        self.stop(stop);
    }

    /// Ends the program, or lets the steps take over: whoever has just been
    /// called knows which.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn stop(&mut self, jump: Jump) {
        self.code.land(jump);
        self.code.leave_with(ELSEWHERE, self.parts.leave);
    }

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
            Action::Open { left, right, .. } => self.open(index, (left, right)),
            Action::Scan { end, change } => {
                last = self.search(index, end as usize, change, 0);
            }
            Action::ReturnScan { turn: end, .. } => {
                last = self.search(index, end as usize, 0, 0);
            }
            Action::Hunt { end, plus } => last = self.search(index, end as usize, 0, plus),
            Action::Output => self.print(),
            Action::Input => self.read(),
            Action::Stay => {}
            // The loops of this program have been worked out before.
            _ => return None,
        }
        Some(last)
    }

    /// Checks whether the pointer stays on the tape up to the next bracket. These
    /// steps run one after the other, so it gets to all of their cells.
    #[cold]
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn widen(&mut self, first: usize) -> Option<()> {
        let program = self.program;
        let (mut at, mut left, mut right) = (self.at, self.at, self.at);
        let mut last = first;
        loop {
            last = match program.steps[last].action {
                Action::Stay
                | Action::Add(_)
                | Action::Set(_)
                | Action::AddClose { .. }
                | Action::Output
                | Action::Input => last,
                Action::Move { end, .. } | Action::Split { end, .. } => end as usize,
                Action::Transfer(index) => program.transfers[index as usize].end,
                _ => break,
            };
            last += 1;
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
            self.known = match self.known {
                Some((at, known)) if at == by => Some((0, known)),
                _ => None,
            };
        }
    }

    /// The value of the current step's cell, if that's known.
    #[inline(always)]
    fn number(&self) -> Option<u32> {
        match self.known {
            Some((at, Known::Number(number))) if at == self.at => Some(self.code.trimmed(number)),
            _ => None,
        }
    }

    /// Loads the value of the current step's cell, unless it's there already.
    /// Returns whether it's trimmed.
    #[inline(always)]
    fn load(&mut self) -> bool {
        match self.known {
            Some((at, Known::There { trimmed, .. })) if at == self.at => return trimmed,
            Some((at, Known::Number(number))) if at == self.at => {
                let number = self.code.trimmed(number);
                self.code.set(VALUE, number);
                self.is_there(true, number != 0);
            }
            _ => {
                self.code.load(VALUE, self.at);
                self.is_there(true, false);
            }
        }
        true
    }

    fn is_there(&mut self, trimmed: bool, some: bool) {
        self.known = Some((self.at, Known::There { trimmed, some }));
    }

    /// Whether the value of the current step's cell is there and surely not 0.
    fn is_some(&self) -> bool {
        matches!(self.known, Some((at, Known::There { some: true, .. })) if at == self.at)
    }

    #[inline(always)]
    fn add(&mut self, amount: u32) {
        if let Some(number) = self.number() {
            return self.store_number(number.wrapping_add(amount));
        }
        // Most loops count down from their cell's value, which isn't 0 before.
        let trimmed = self.load() && self.is_some() && amount == u32::MAX;
        self.code.add(VALUE, VALUE, amount);
        self.code.store(VALUE, self.at);
        self.is_there(trimmed, false);
    }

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
        self.known = Some((self.at, Known::Number(number)));
    }

    fn print(&mut self) {
        self.io = true;
        match self.number() {
            Some(number) => self.code.set(VALUE, number),
            None => {
                self.load();
            }
        }
        self.code.print_or_call(self.parts.print);
    }

    fn read(&mut self) {
        self.io = true;
        // If the input has ended, the cell may keep its value.
        self.load();
        self.code.call_part(self.parts.read);
        self.code.store(VALUE, self.at);
        self.is_there(true, false);
    }

    /// Adds multiples of a cell to others and sets some, unless it's 0. The loop
    /// that does this goes as far to the left and right as `bounds` says.
    #[inline(always)]
    fn transfer(
        &mut self,
        step: usize,
        bounds: (i32, i32),
        adds: &[(i32, u32)],
        sets: &[(i32, u32)],
    ) {
        if self.number() == Some(0) {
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
        let trimmed = self.load();
        let (window, runs) = (self.window, self.is_some());
        let outside = left < window.left || right > window.last();
        let mut skip = None;
        if (outside || !sets.is_empty()) && !runs {
            skip = Some(self.code.test(VALUE, 0, trimmed, true));
        }
        if outside {
            self.check(left, right, step);
        }
        for &(distance, times) in adds {
            self.code.load(OTHER, to(distance));
            self.code.add_times(OTHER, OTHER, VALUE, times);
            self.code.store(OTHER, to(distance));
        }
        for &(distance, number) in sets {
            self.code.store_number(number, to(distance));
        }
        self.store_number(0);
        if runs {
            self.window.left = left.min(self.window.left);
            self.window.right = right.max(self.window.right);
        } else {
            self.window = window;
        }
        self.land(skip);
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
    fn after_loop(&mut self, end: usize) {
        self.known = Some((0, Known::Number(0)));
        self.enter_here(end + 1);
    }

    /// A jump that's taken if the current cell is 0, or none if it never is.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn jump_if_zero(&mut self) -> Option<Jump> {
        match self.number() {
            Some(0) => Some(self.code.jump()),
            Some(_) => None,
            None => {
                let trimmed = self.load();
                (!self.is_some()).then(|| self.code.test(VALUE, 0, trimmed, true))
            }
        }
    }

    /// Writes the start of a loop that can move the pointer to the left or right.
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
        self.open.push(Open {
            index: self.loops.len(),
            skip,
            window: self.window,
            right,
            start: self.moved,
            needs,
            steps: std::mem::take(&mut self.steps),
            io: std::mem::take(&mut self.io),
        });
        self.loops.push(Loop {
            start,
            end: start,
            outer: self.open.iter().rev().nth(1).map(|open| open.index),
            steps: 0,
            next: 0,
            io: false,
            moves: left || right,
        });
        self.known = match self.known {
            Some((0, Known::There { trimmed, .. })) => Some((
                0,
                Known::There {
                    trimmed,
                    some: true,
                },
            )),
            _ => None,
        };
        self.code.align();
        self.enter_here(start + 1);
    }

    /// Writes the end of a loop.
    fn close(&mut self, end: usize) {
        self.go();
        let Some(open) = self.open.pop() else {
            unreachable!("each bracket has a partner");
        };
        if open.right && self.window.last() < open.window.room {
            // The next round relies on it.
            if let Some(outside) = self.code.check(None, Some(0), true) {
                self.outside.push((outside, self.before, end));
            }
        }
        let next = self.loops.len();
        let this = &mut self.loops[open.index];
        (this.end, this.next) = (end, next);
        (this.steps, this.io) = (self.steps, self.io);
        let start = this.start;
        (self.steps, self.io) = (open.steps, open.io | self.io);
        if self.number() == Some(0) {
            self.code.count_down(open.index);
        } else {
            let trimmed = self.load();
            let round = self.places[start + 1 - self.first].at as usize;
            self.code.count_round(VALUE, trimmed, open.index, round);
            let done = self.code.test(VALUE, 0, true, true);
            self.code.leave_with(start as u32 + 1, self.parts.over);
            self.code.land(done);
        }
        self.land(open.skip);
        self.window = open.window;
        self.moved = open.start;
        self.after_loop(end);
    }
}
