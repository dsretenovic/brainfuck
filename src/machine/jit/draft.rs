//! A first version of a whole program in machine code.
//!
//! This turns one step after the other into a few instructions, without looking
//! at what a loop does. That takes about as long as running each step a few
//! times, so it's worth it long before working out the loops is. Steps that get
//! to an end of the tape are up to the engine, which goes on from there.
//!
//! Each loop counts how often it goes around. That tells which loops are worth
//! more than a draft.

use super::arch::{Assembler, Jump, REACH, Register};
use super::compiler::Functions;
use crate::program::{Action, Program};

/// Where a program is if a loop's routine knows that, or if it has to stop.
pub const ELSEWHERE: u32 = u32::MAX;
/// Added to the step if a loop's counter is over.
pub const OVER: u32 = 1 << 31;
/// Where the code can't be entered.
pub const NOWHERE: u32 = u32::MAX;

/// How many cells a search looks at before it calls a function.
const NEAR: usize = 4;
/// How many steps share one check whether they stay on the tape, at most.
const TOGETHER: usize = 1024;

/// The value of a step's cell, and one for the other cells it changes.
const VALUE: Register = Register::new(0);
const OTHER: Register = Register::new(1);

/// The code, and where it can be entered, by step.
pub struct Draft {
    pub code: Assembler,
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
    print: usize,
    read: usize,
    round: usize,
}

struct Writer<'a> {
    program: &'a Program<'a>,
    functions: &'a Functions,
    code: Assembler,
    places: Vec<u32>,
    parts: Parts,
    loops: Vec<Loop>,
    /// The loops around the current step, and the jumps over them. Those that
    /// always run have none.
    open: Vec<(usize, Option<Jump>)>,
    /// How far the current step's cell is from the pointer.
    at: i32,
    /// The only cell with a value that's known, by its distance.
    known: Option<(i32, Known)>,
    /// The jumps for cells that aren't on the tape, a move, and the step that
    /// the engine goes on with then.
    outside: Vec<(Jump, i32, usize)>,
    /// The jumps for a byte that there's no room for, where to go on after it,
    /// and its cell.
    full: Vec<(Jump, usize, i32)>,
    /// The same if no byte is waiting to be read.
    empty: Vec<(Jump, usize, i32)>,
    /// The jumps for counters that are over, and which loop's they are.
    over: Vec<(Jump, usize)>,
    /// Where the code begins that some of these jumps are in.
    since: usize,
}

impl Draft {
    /// Writes all steps. Returns nothing if some move is too far.
    pub fn new(program: &Program, functions: &Functions, scale: u32) -> Option<Self> {
        let count = program.steps.len();
        let mut writer = Writer {
            program,
            functions,
            code: Assembler::with_room(scale, 128 + 8 * count),
            places: vec![NOWHERE; count + 1],
            parts: Parts::default(),
            loops: Vec::new(),
            open: Vec::new(),
            at: 0,
            // The tape is empty when a program starts.
            known: Some((0, Known::Number(0))),
            outside: Vec::new(),
            full: Vec::new(),
            empty: Vec::new(),
            over: Vec::new(),
            since: 0,
        };
        writer.begin();
        let mut next = 0;
        while next < count {
            next = writer.steps(next)?;
            // What's rare takes about as much room as the rest at most.
            if writer.code.position() - writer.since > REACH / 4 {
                writer.rest();
            }
        }
        writer.enter_here(count);
        writer.leave(count);
        writer.rare();
        let Writer {
            code,
            places,
            loops,
            parts,
            ..
        } = writer;
        (!code.failed).then_some(Self {
            code,
            places,
            loops,
            round: parts.round,
        })
    }
}

impl Writer<'_> {
    fn begin(&mut self) {
        let functions = self.functions;
        self.code.enter_somewhere();
        self.parts.leave = self.code.position();
        self.code.finish();
        self.parts.print = self.function(functions.print);
        self.parts.read = self.function(functions.read);
        self.parts.round = self.code.position();
        let left = self.code.call_for_round(functions.round);
        self.code.land(left);
        self.code.leave_with(ELSEWHERE, self.parts.leave);
    }

    /// Calls a function, and leaves for good if that returns 0.
    fn function(&mut self, address: usize) -> usize {
        let start = self.code.position();
        let stop = self.code.call_and_return(address);
        self.code.land(stop);
        self.code.leave_with(ELSEWHERE, self.parts.leave);
        start
    }

    fn leave(&mut self, step: usize) {
        self.code.leave_with(step as u32, self.parts.leave);
    }

    fn enter_here(&mut self, step: usize) {
        self.places[step] = self.code.position() as u32;
    }

    /// Ends a part of the code, because most jumps don't lead far enough to leave
    /// everything else to the end.
    fn rest(&mut self) {
        let on = self.code.jump();
        self.rare();
        for (_, skip) in &mut self.open {
            *skip = skip.map(|skip| self.code.extend(skip));
        }
        self.code.land(on);
        self.since = self.code.position();
    }

    /// Writes what the steps up to here rarely need.
    fn rare(&mut self) {
        for (jump, by, step) in std::mem::take(&mut self.outside) {
            self.code.land(jump);
            self.code.travel(by);
            self.leave(step);
        }
        for (full, next, at) in std::mem::take(&mut self.full) {
            self.code.land(full);
            self.code.call_part(self.parts.print);
            self.code.load(VALUE, at);
            let back = self.code.jump();
            self.code.land_at(back, next);
        }
        for (empty, next, at) in std::mem::take(&mut self.empty) {
            self.code.land(empty);
            self.code.load(VALUE, at);
            self.code.pass_sum(VALUE, 0);
            self.code.call_part(self.parts.read);
            self.code.receive(VALUE);
            let back = self.code.jump();
            self.code.land_at(back, next);
        }
        for (over, index) in std::mem::take(&mut self.over) {
            let Loop { start, end, .. } = self.loops[index];
            let after = self.places[end + 1];
            if after == NOWHERE {
                // The loop has only just ended.
                self.over.push((over, index));
                continue;
            }
            self.code.land(over);
            let ended = self.code.look(0);
            self.code.land_at(ended, after as usize);
            self.code
                .leave_with(OVER | (start as u32 + 1), self.parts.leave);
        }
    }

    /// How far the steps go to the left and right that always run one after the
    /// other from here on, and where they end: often with a bracket.
    fn survey(&self, first: usize) -> Option<(i32, i32, usize)> {
        let (mut at, mut left, mut right) = (0_i32, 0, 0);
        let mut next = first;
        while let Some(step) = self.program.steps.get(next)
            && next < first + TOGETHER
        {
            at = at.checked_add(step.by)?;
            let (a, b, end) = match step.action {
                Action::Stay
                | Action::Add(_)
                | Action::Set(_)
                | Action::AddClose { .. }
                | Action::Output
                | Action::Input => (0, 0, next),
                Action::Move { end, to } => (to, 0, end as usize),
                Action::Split { end, first, second } => (first.into(), second.into(), end as usize),
                Action::Transfer(index) => {
                    let transfer = &self.program.transfers[index as usize];
                    (transfer.left, transfer.right, transfer.end)
                }
                _ => {
                    (left, right) = (left.min(at), right.max(at));
                    break;
                }
            };
            let (a, b) = (at.checked_add(a)?, at.checked_add(b)?);
            (left, right) = (left.min(at).min(a).min(b), right.max(at).max(a).max(b));
            next = end + 1;
        }
        Some((left, right, next))
    }

    /// Writes the steps up to the next bracket, and that one too, or fewer.
    /// Returns the step to go on with.
    fn steps(&mut self, first: usize) -> Option<usize> {
        let (left, right, end) = self.survey(first)?;
        self.enter_here(first);
        let far = |cell: i32| (cell != 0).then_some(cell);
        if let Some(outside) = self.code.check(far(left), far(right), true) {
            self.outside.push((outside, 0, first));
        }
        self.at = 0;
        let mut next = first;
        let mut count = 0;
        while next < end {
            next = self.step(next) + 1;
            count += 1;
        }
        // Only a bracket ends them any sooner.
        let bracket = self
            .program
            .steps
            .get(end)
            .filter(|_| end < first + TOGETHER);
        if let Some(&(around, _)) = self.open.last() {
            self.loops[around].steps += count + u32::from(bracket.is_some());
        }
        let Some(step) = bracket else {
            self.go(0);
            return Some(end);
        };
        self.go(step.by);
        match step.action {
            Action::Close(_) => self.close(end),
            Action::Scan {
                end: close,
                change: 0,
            }
            | Action::ReturnScan { turn: close, .. }
                if self.search(close as usize) =>
            {
                return Some(close as usize + 1);
            }
            _ => {
                let skip = self.jump_if_zero();
                let outer = self.open.last().map(|&(outer, _)| outer);
                self.open.push((self.loops.len(), skip));
                self.loops.push(Loop {
                    start: end,
                    end,
                    outer,
                    steps: 0,
                    next: 0,
                    io: false,
                });
                self.known = None;
            }
        }
        Some(end + 1)
    }

    /// Moves the pointer to the current step's cell, and further by this much.
    fn go(&mut self, by: i32) {
        let to = self.at + by;
        self.code.travel(to);
        self.at = 0;
        self.known = self.known.map(|(at, known)| (at - to, known));
    }

    /// The value of the current step's cell, if that's known.
    fn number(&self) -> Option<u32> {
        match self.known {
            Some((at, Known::Number(number))) if at == self.at => Some(self.code.trimmed(number)),
            _ => None,
        }
    }

    /// Loads the value of the current step's cell, unless it's there already.
    /// Returns whether it's trimmed.
    fn load(&mut self) -> bool {
        match self.known {
            Some((at, Known::There { trimmed })) if at == self.at => trimmed,
            _ => {
                match self.number() {
                    Some(number) => self.code.set(VALUE, number),
                    None => self.code.load(VALUE, self.at),
                }
                self.known = Some((self.at, Known::There { trimmed: true }));
                true
            }
        }
    }

    /// A jump that's taken if the current step's cell is 0, or none if it never
    /// is.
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

    /// Writes a step that isn't a bracket. Returns the last one it stands for.
    fn step(&mut self, index: usize) -> usize {
        let step = self.program.steps[index];
        self.at += step.by;
        let at = self.at;
        if let (Action::Input | Action::Output, Some(&(around, _))) =
            (step.action, self.open.last())
        {
            self.loops[around].io = true;
        }
        match step.action {
            Action::Add(amount) | Action::AddClose { amount, .. } => {
                if let Some(number) = self.number() {
                    self.store_number(number.wrapping_add(amount));
                } else {
                    self.load();
                    self.code.add(VALUE, VALUE, amount);
                    self.code.store(VALUE, at);
                    self.known = Some((at, Known::There { trimmed: false }));
                }
            }
            Action::Set(number) => self.store_number(number),
            Action::Output => {
                if let Some(number) = self.number() {
                    self.code.pass_known(number);
                } else {
                    self.load();
                    self.code.pass_sum(VALUE, 0);
                }
                let full = self.code.print();
                self.full.push((full, self.code.position(), at));
            }
            Action::Input => {
                let empty = self.code.take(VALUE, self.functions.input);
                self.empty.push((empty, self.code.position(), at));
                self.code.store(VALUE, at);
                self.known = Some((at, Known::There { trimmed: true }));
            }
            Action::Move { end, to } => {
                self.transfer(&[(to, 1)], &[]);
                return end as usize;
            }
            Action::Split { end, first, second } => {
                self.transfer(&[(first.into(), 1), (second.into(), 1)], &[]);
                return end as usize;
            }
            Action::Transfer(index) => {
                let transfer = &self.program.transfers[index as usize];
                self.transfer(&transfer.adds, &transfer.sets);
                return transfer.end;
            }
            _ => {}
        }
        index
    }

    fn store_number(&mut self, number: u32) {
        self.code.store_number(number, self.at);
        self.known = Some((self.at, Known::Number(number)));
    }

    fn transfer(&mut self, adds: &[(i32, u32)], sets: &[(i32, u32)]) {
        if self.number() == Some(0) {
            return;
        }
        let trimmed = self.load();
        // What's set stays as it is if the loop doesn't run.
        let skip = (!sets.is_empty()).then(|| self.code.test(VALUE, 0, trimmed, true));
        for &(distance, times) in adds {
            self.code.load(OTHER, self.at + distance);
            self.code.add_times(OTHER, OTHER, VALUE, times);
            self.code.store(OTHER, self.at + distance);
        }
        for &(distance, number) in sets {
            self.code.store_number(number, self.at + distance);
        }
        self.store_number(0);
        if let Some(skip) = skip {
            self.code.land(skip);
        }
    }

    /// Writes a search for a 0, unless it could go past the cells after the tape
    /// at once.
    fn search(&mut self, close: usize) -> bool {
        let by = self.program.steps[close].by;
        if by.unsigned_abs() as usize > super::MARGIN {
            return false;
        }
        let done = self.jump_if_zero();
        let near: [_; NEAR] = std::array::from_fn(|i| self.code.look((i as i32 + 1) * by));
        self.code.travel(NEAR as i32 * by);
        self.code.call_to_travel(self.functions.far, by);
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
            self.outside.push((outside, -by, close));
        }
        if let Some(done) = done {
            self.code.land(done);
        }
        self.known = Some((0, Known::Number(0)));
        true
    }

    /// Writes the end of a loop.
    fn close(&mut self, end: usize) {
        let Some((index, skip)) = self.open.pop() else {
            unreachable!("each bracket has a partner");
        };
        let next = self.loops.len();
        let this = &mut self.loops[index];
        (this.end, this.next) = (end, next);
        if let (true, Some(outer)) = (this.io, this.outer) {
            self.loops[outer].io = true;
        }
        self.code.count_down(index);
        if self.number() != Some(0) {
            self.over.push((self.code.is_over(), index));
            let trimmed = self.load();
            let round = self.places[self.loops[index].start + 1] as usize;
            if self.code.position() - round < REACH / 2 {
                let again = self.code.test(VALUE, 0, trimmed, false);
                self.code.land_at(again, round);
            } else {
                let done = self.code.test(VALUE, 0, trimmed, true);
                let again = self.code.jump();
                self.code.land_at(again, round);
                self.code.land(done);
            }
        }
        if let Some(skip) = skip {
            self.code.land(skip);
        }
        self.known = Some((0, Known::Number(0)));
    }
}
