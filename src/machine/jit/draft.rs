//! A first version of some steps in machine code.
//!
//! This turns one step after the other into a few instructions, without looking
//! at what a loop does. That takes about as long as running each step a few
//! times, so it's worth it long before working out the loops is. Steps that get
//! to an end of the tape are up to the engine, which goes on from there.
//!
//! Every cell that the pointer has been at is on the tape. So the code only has
//! to check that where a step goes further than those before it.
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
/// Where the code can't be entered.
pub const NOWHERE: u32 = u32::MAX;

/// How many cells a search looks at before it calls a function.
const NEAR: usize = 4;

/// The value of a step's cell, and one for the other cells it changes. Where the
/// code can be entered, the first one has the value of the current cell.
const VALUE: Register = Register::PASSED;
const OTHER: Register = Register::new(0);

/// What's known about the code.
pub struct Draft {
    /// Where it can be entered, by step from the first one on.
    pub places: Vec<u32>,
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
    /// It's in `VALUE`, and so are other bits unless it's trimmed.
    There {
        trimmed: bool,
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

/// The first and the last of some cells, by their distance from the pointer.
type Window = (i32, i32);

/// A loop that hasn't ended yet, and what's known about the one around it.
struct Open {
    index: usize,
    /// The jump over it, unless it always runs.
    skip: Option<Jump>,
    /// Which cells are on the tape for sure where it begins.
    window: Window,
    steps: u32,
    io: bool,
}

struct Writer<'a> {
    program: &'a Program<'a>,
    functions: &'a Functions,
    code: Assembler<'a>,
    first: usize,
    places: Vec<u32>,
    parts: Parts,
    loops: Vec<Loop>,
    /// The loops around the current step.
    open: Vec<Open>,
    /// How many steps of the innermost loop there are so far, and whether one is
    /// input or output.
    steps: u32,
    io: bool,
    /// How far the current step's cell is from the pointer.
    at: i32,
    /// Which cells are on the tape for sure.
    window: Window,
    /// Whether the ends of the tape are joined. A cell that the pointer has been
    /// at can be at the other end then.
    wrap: bool,
    /// The only cell with a value that's known, by its distance.
    known: Option<(i32, Known)>,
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
        wrap: bool,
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
            window: (0, 0),
            wrap,
            known: None,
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
        self.places[step - self.first] = self.code.position() as u32;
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
        let before = self.at;
        self.at = before.checked_add(step.by)?;
        if self.at < self.window.0 || self.at > self.window.1 {
            self.widen(index, before)?;
        }
        self.steps += 1;
        let mut last = index;
        match step.action {
            Action::Add(amount) | Action::AddClose { amount, .. } => self.add(amount),
            Action::Move { end, to } => {
                let bounds = (to.min(0), to.max(0));
                self.transfer((index, before), bounds, &[(to, 1)], &[]);
                last = end as usize;
            }
            Action::Split { end, first, second } => {
                let (a, b) = (first.into(), second.into());
                let bounds = (0.min(a).min(b), 0.max(a).max(b));
                self.transfer((index, before), bounds, &[(a, 1), (b, 1)], &[]);
                last = end as usize;
            }
            Action::Transfer(number) => {
                let transfer = &self.program.transfers[number as usize];
                let bounds = (transfer.left, transfer.right);
                self.transfer((index, before), bounds, &transfer.adds, &transfer.sets);
                last = transfer.end;
            }
            Action::Set(number) => self.store_number(number),
            Action::Close(_) => self.close(index),
            Action::Open { moves, .. } => self.open(index, moves),
            Action::Scan { end, change: 0 } | Action::ReturnScan { turn: end, .. }
                if self.is_near(end as usize, 1) =>
            {
                last = end as usize;
                self.search(last, last, 0);
            }
            // The step before the last one moves.
            Action::Hunt { end, plus } if self.is_near(end as usize - 1, NEAR) => {
                last = end as usize;
                self.search(last, last - 1, plus);
            }
            Action::Scan { .. } | Action::ReturnScan { .. } | Action::Hunt { .. } => {
                self.open(index, true);
            }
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
    fn widen(&mut self, first: usize, before: i32) -> Option<()> {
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
        self.check(left, right, before, first);
        self.window = (left.min(self.window.0), right.max(self.window.1));
        Some(())
    }

    /// Lets the engine take over at this step if one of these cells isn't on the
    /// tape. The pointer has to be at another one for that.
    fn check(&mut self, left: i32, right: i32, before: i32, step: usize) {
        let left = (left < self.window.0).then_some(left);
        let right = (right > self.window.1).then_some(right);
        if let Some(outside) = self.code.check(left, right, true) {
            self.outside.push((outside, before, step));
        }
    }

    /// Moves the pointer to the current step's cell.
    fn go(&mut self) {
        let by = std::mem::take(&mut self.at);
        if by != 0 {
            self.code.travel(by);
            // If one of these is too far away to say how far, fewer cells are.
            let (left, right) = self.window;
            self.window = (left.saturating_sub(by), right.saturating_sub(by));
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
            Some((at, Known::There { trimmed })) if at == self.at => return trimmed,
            Some((at, Known::Number(number))) if at == self.at => {
                self.code.set(VALUE, self.code.trimmed(number));
            }
            _ => self.code.load(VALUE, self.at),
        }
        self.known = Some((self.at, Known::There { trimmed: true }));
        true
    }

    #[inline(always)]
    fn add(&mut self, amount: u32) {
        if let Some(number) = self.number() {
            return self.store_number(number.wrapping_add(amount));
        }
        self.load();
        self.code.add(VALUE, VALUE, amount);
        self.code.store(VALUE, self.at);
        self.known = Some((self.at, Known::There { trimmed: false }));
    }

    fn store_number(&mut self, number: u32) {
        self.code.store_number(number, self.at);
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
        self.known = Some((self.at, Known::There { trimmed: true }));
    }

    /// Adds multiples of a cell to others and sets some, unless it's 0. The loop
    /// that does this goes as far to the left and right as `bounds` says.
    #[inline(always)]
    fn transfer(
        &mut self,
        (step, before): (usize, i32),
        bounds: Window,
        adds: &[(i32, u32)],
        sets: &[(i32, u32)],
    ) {
        if self.number() == Some(0) {
            return;
        }
        let trimmed = self.load();
        let at = self.at;
        // A sum that doesn't fit is too far for the assembler in any case.
        let to = |distance: i32| at.saturating_add(distance);
        let (left, right) = (to(bounds.0), to(bounds.1));
        let outside = left < self.window.0 || right > self.window.1;
        let mut skip = None;
        if outside || !sets.is_empty() {
            skip = Some(self.code.test(VALUE, 0, trimmed, true));
        }
        if outside {
            // The loop only goes there if it runs at all, so that says nothing
            // about the steps after it.
            self.check(left, right, before, step);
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
        if let Some(skip) = skip {
            self.code.land(skip);
        }
    }

    /// Whether the move of a search is so short that this many of them can't go
    /// past the cells after the tape.
    fn is_near(&self, step: usize, moves: usize) -> bool {
        self.program.steps[step].by.unsigned_abs() as usize <= super::MARGIN / moves
    }

    /// Writes a loop up to this end as a search. It adds a number to its cell,
    /// and takes that back from the first one that holds just that. This step is
    /// the one that moves.
    fn search(&mut self, end: usize, step: usize, plus: u32) {
        self.go();
        let by = self.program.steps[step].by;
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
        self.code.call_to_travel(self.functions.far, by, wanted);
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
        let (left, right) = if by < 0 {
            (Some(0), None)
        } else {
            (None, Some(0))
        };
        if let Some(outside) = self.code.check(left, right, true) {
            // The engine makes the move that leaves the tape.
            self.outside.push((outside, -by, step));
        }
        if plus != 0 {
            self.code.store_number(0, 0);
        }
        if let Some(done) = done {
            self.code.land(done);
        }
        self.window = (0, 0);
        self.after_loop(end);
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
                Some(self.code.test(VALUE, 0, trimmed, true))
            }
        }
    }

    /// Writes the start of a loop.
    fn open(&mut self, start: usize, moves: bool) {
        self.go();
        let skip = self.jump_if_zero();
        self.open.push(Open {
            index: self.loops.len(),
            skip,
            window: self.window,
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
            moves,
        });
        // Every round begins here, and all of them at this cell or none.
        if moves || self.wrap {
            self.window = (0, 0);
        }
        if let Some((_, Known::Number(_))) = self.known {
            self.known = None;
        }
        self.enter_here(start + 1);
    }

    /// Writes the end of a loop.
    fn close(&mut self, end: usize) {
        self.go();
        let Some(open) = self.open.pop() else {
            unreachable!("each bracket has a partner");
        };
        let next = self.loops.len();
        let this = &mut self.loops[open.index];
        (this.end, this.next) = (end, next);
        (this.steps, this.io) = (self.steps, self.io);
        let (start, moves) = (this.start, this.moves);
        (self.steps, self.io) = (open.steps, open.io | self.io);
        if self.number() == Some(0) {
            self.code.count_down(open.index);
        } else {
            let trimmed = self.load();
            let round = self.places[start + 1 - self.first] as usize;
            self.code.count_round(VALUE, trimmed, open.index, round);
            let done = self.code.test(VALUE, 0, true, true);
            self.code.leave_with(start as u32 + 1, self.parts.over);
            self.code.land(done);
        }
        if let Some(skip) = open.skip {
            self.code.land(skip);
        }
        self.window = open.window;
        if moves || self.wrap {
            self.window = (0, 0);
        }
        self.after_loop(end);
    }
}
