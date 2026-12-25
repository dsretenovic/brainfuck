//! Parsing: Brainfuck source into steps the machine can run.
//!
//! Every byte that isn't one of the eight commands is a comment. Repeated
//! commands are joined, each bracket learns where its partner is, and loops
//! that only change nearby cells are worked out in advance.

use std::fmt;

pub(crate) mod nest;
use nest::{Block, Nest, Starts};

/// One step of a program: move the pointer, then act on the cell it reached.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Step {
    /// How many cells to move right, or left when negative.
    pub by: isize,
    pub action: Action,
}

/// What a step does. Loops point at other steps by index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    /// Nothing: the step is only a move.
    Stay,
    /// `+` and `-`: add this to the cell. Subtracting 1 is adding `u32::MAX`,
    /// which is -1 in every cell size once the extra bits are gone.
    Add(u32),
    /// A clear loop, followed by any additions on the same cell.
    Set(u32),
    /// Move until a zero, adding to each cell before leaving it.
    Scan { end: usize, change: u32 },
    /// Find a zero, change it, then search in the opposite direction.
    ReturnScan { turn: usize, change: u32 },
    /// A transfer to just one cell, such as `[->+<]`.
    Move { end: usize, to: i32 },
    /// A transfer that adds the source to two different cells.
    Split { end: usize, first: i16, second: i16 },
    /// `.`
    Output,
    /// `,`
    Input,
    /// `[`: when the cell is 0, continue after the `]` at this index.
    Open(usize),
    /// Add, then move and test the closing bracket in one step.
    AddClose {
        start: usize,
        amount: u32,
        shift: i16,
    },
    /// Either bracket of a loop that one routine can run.
    Nest(usize),
    /// The first of several steps that run as one.
    Block(usize),
    /// `]`: unless the cell is 0, continue after the `[` at this index.
    Close(usize),
    /// A back edge where a long run of iterations can be remembered.
    Repeat { start: usize, nest: usize },
    /// The `[` of a loop the machine can do at once, as this [`Transfer`] says.
    Transfer(usize),
}

/// A loop that counts its cell to 0 and adds to or overwrites its neighbors.
/// For example, `[->+++<]` adds three times its cell to the next one. In
/// `[->[-]+++<]` only the last round matters, leaving 3 in the next cell.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Transfer {
    /// The loop's `]`.
    pub end: usize,
    /// How far the loop moves to the left and right of its cell. The shortcut
    /// is only right while all of that is on the tape.
    pub left: isize,
    pub right: isize,
    /// Cells to add to, by distance, and how many times the loop's cell.
    pub adds: Vec<(isize, u32)>,
    /// Final values for cells reset on each pass, if the loop ran at all.
    pub sets: Vec<(isize, u32)>,
}

impl Transfer {
    fn of(program: &Program, start: usize, end: usize) -> Option<Self> {
        let (mut at, mut left, mut right) = (0, 0, 0);
        let mut adds: Vec<(isize, u32)> = Vec::new();
        let mut sets: Vec<(isize, u32)> = Vec::new();

        // Walk backwards from the closing bracket. A later reset makes all
        // earlier writes to that cell irrelevant, even in an inner transfer.
        let mut i = end;
        while i > start {
            let mut step = program.steps[i];
            if i != end
                && let Action::Close(open) = step.action
            {
                i = open;
                step = program.steps[i];
                let Action::Transfer(index) = step.action else {
                    return None;
                };
                let inner = &program.transfers[index];
                if !inner.sets.is_empty()
                    || inner
                        .adds
                        .iter()
                        .any(|&(to, _)| !sets.iter().any(|&(cell, _)| cell == at + to))
                {
                    return None;
                }
                left = left.min(at + inner.left);
                right = right.max(at + inner.right);
                // Only the source being cleared survives.
                step.action = Action::Set(0);
            }
            match step.action {
                Action::Stay | Action::Close(_) => {}
                Action::Add(_) | Action::Set(_) if sets.iter().any(|&(to, _)| to == at) => {}
                Action::Add(amount) => match adds.iter_mut().find(|(to, _)| *to == at) {
                    Some((_, total)) => *total = total.wrapping_add(amount),
                    None => adds.push((at, amount)),
                },
                Action::Set(value) => {
                    let extra = adds
                        .iter()
                        .position(|&(to, _)| to == at)
                        .map_or(0, |j| adds.swap_remove(j).1);
                    sets.push((at, value.wrapping_add(extra)));
                }
                _ => return None,
            }
            at -= step.by;
            left = left.min(at);
            right = right.max(at);
            i -= 1;
        }
        if at != 0 {
            return None;
        }
        let own = adds.iter().position(|(to, _)| *to == 0)?;
        // Counting down goes around as many times as the cell says; counting
        // up goes on until the cell wraps to 0, which is minus that many.
        let rounds = match adds.swap_remove(own).1 {
            u32::MAX => 1,
            1 => u32::MAX,
            _ => return None,
        };
        for (_, amount) in &mut adds {
            *amount = amount.wrapping_mul(rounds);
        }
        Some(Self {
            end,
            left,
            right,
            adds,
            sets,
        })
    }
}

/// A bracket without a partner, by its offset in the source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Unmatched {
    pub bracket: char,
    pub offset: usize,
}

/// A place in the source the way editors count it: from 1, and in characters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Location {
    pub line: usize,
    pub column: usize,
}

impl Location {
    pub fn of(source: &[u8], offset: usize) -> Self {
        let before = &source[..offset];
        let newlines = before.iter().filter(|&&byte| byte == b'\n').count();
        let line_start = before
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |newline| newline + 1);
        Self {
            line: newlines + 1,
            column: String::from_utf8_lossy(&before[line_start..])
                .chars()
                .count()
                + 1,
        }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.line, self.column)
    }
}

/// How many consecutive cells a local loop may use.
pub(crate) const LOCAL_CELLS: usize = 8;

/// A parsed program.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Program {
    pub steps: Vec<Step>,
    pub transfers: Vec<Transfer>,
    pub(crate) nests: Vec<Nest>,
    pub(crate) blocks: Vec<Block>,
    /// Where each step starts in the source.
    offsets: Vec<usize>,
}

impl Program {
    /// Parses source code, or returns every bracket that has no partner.
    pub fn parse(source: &[u8]) -> Result<Self, Vec<Unmatched>> {
        let mut program = Self::default();
        let mut open = Vec::new();
        let mut unmatched = Vec::new();
        for (offset, &byte) in source.iter().enumerate() {
            match byte {
                b'+' => program.add(1, offset),
                b'-' => program.add(u32::MAX, offset),
                b'>' => program.shift(1, offset),
                b'<' => program.shift(-1, offset),
                b'.' => program.act(Action::Output, offset),
                b',' => program.act(Action::Input, offset),
                b'[' => {
                    program.act(Action::Open(0), offset);
                    open.push((program.steps.len() - 1, offset));
                }
                b']' => match open.pop() {
                    Some((start, _)) => program.close(start, offset),
                    None => unmatched.push(Unmatched {
                        bracket: ']',
                        offset,
                    }),
                },
                _ => {}
            }
        }
        unmatched.extend(open.into_iter().map(|(_, offset)| Unmatched {
            bracket: '[',
            offset,
        }));
        if unmatched.is_empty() {
            program.specialize();
            Ok(program)
        } else {
            unmatched.sort_by_key(|bracket| bracket.offset);
            Err(unmatched)
        }
    }

    /// Keep the original steps in place. An optimized loop can then fall
    /// through to its body if its assumptions fail at runtime.
    fn specialize(&mut self) {
        let (nests, mut by_start) = nest::find(self);
        by_start.retain(|index| !nests[index].repeats);
        let blocks = self.find_blocks(&nests, &by_start);
        self.back_edges();
        self.transfers();
        self.combine_steps();
        self.nests(nests);
        self.blocks(blocks);
    }

    /// Finds steps that always run one after the other.
    fn find_blocks(&self, nests: &[Nest], by_start: &Starts) -> Vec<Block> {
        let mut blocks = Vec::new();
        let mut start = 0;
        while start < self.steps.len() {
            let (mut end, mut length) = (start, 0);
            while let Some(step) = self.steps.get(end) {
                end = match step.action {
                    Action::Stay | Action::Add(_) | Action::Set(_) => end,
                    Action::Transfer(index) => self.transfers[index].end,
                    Action::Scan { end, .. } => end,
                    Action::Open(close) if by_start.get(end).is_some() => close,
                    _ => break,
                } + 1;
                length += 1;
            }
            if length >= 4 {
                blocks.extend(Block::of(self, start..end, nests, by_start));
            }
            start = end + 1;
        }
        blocks
    }

    /// Joins the steps of each block.
    fn blocks(&mut self, mut blocks: Vec<Block>) {
        for (index, block) in blocks.iter_mut().enumerate() {
            let action = Action::Block(index);
            block.first = std::mem::replace(&mut self.steps[block.start], Step { by: 0, action });
        }
        self.blocks = blocks;
    }

    /// Lets each nest's brackets lead to its routine.
    fn nests(&mut self, mut nests: Vec<Nest>) {
        for (index, nest) in nests.iter().enumerate() {
            self.steps[nest.start].action = Action::Nest(index);
            match &mut self.steps[nest.end].action {
                Action::Repeat { nest: watched, .. } if nest.repeats => *watched = index,
                action => *action = Action::Nest(index),
            }
        }
        // Where a loop ends right before the `]` of another, that one ends as
        // well. The outer loops come last.
        for index in (0..nests.len()).rev() {
            if let Some(&Step { by: 0, action }) = self.steps.get(nests[index].next)
                && let Action::Nest(outer) = action
                && nests[outer].end == nests[index].next
            {
                nests[index].next = nests[outer].next;
            }
        }
        self.nests = nests;
    }

    /// Looks out for repetition in the outermost loops without I/O.
    fn back_edges(&mut self) {
        let mut io = 0;
        let mut i = 0;
        while i < self.steps.len() {
            if io < i || i == 0 {
                let is_io = |step: &Step| matches!(step.action, Action::Input | Action::Output);
                let next = self.steps[i..].iter().position(is_io);
                io = next.map_or(self.steps.len(), |distance| i + distance);
            }
            if let Action::Open(end) = self.steps[i].action
                && end < io
            {
                self.steps[end].action = Action::Repeat {
                    start: i,
                    nest: usize::MAX,
                };
                i = end;
            }
            i += 1;
        }
    }

    /// Inner transfers are needed to analyze their enclosing loops. Once
    /// parsing is done, inline the most frequent kinds in the step itself.
    fn transfers(&mut self) {
        for i in 0..self.steps.len() {
            let Action::Transfer(index) = self.steps[i].action else {
                continue;
            };
            // Checking the destinations must cover all intermediate moves.
            let step = &mut self.steps[i];
            let t = &self.transfers[index];
            if !t.sets.is_empty() {
                continue;
            }
            let bounds = (t.left, t.right);
            let end = t.end;
            match *t.adds.as_slice() {
                [(to, 1)] if bounds == (to.min(0), to.max(0)) => {
                    if let Ok(to) = i32::try_from(to) {
                        step.action = Action::Move { end, to };
                    }
                }
                [(a, 1), (b, 1)] if bounds == (a.min(b).min(0), a.max(b).max(0)) => {
                    if let (Ok(first), Ok(second)) = (i16::try_from(a), i16::try_from(b)) {
                        step.action = Action::Split { end, first, second };
                    }
                }
                _ => {}
            }
        }
    }

    /// Does two steps that often follow each other as one.
    fn combine_steps(&mut self) {
        for i in 0..self.steps.len().saturating_sub(1) {
            let Step { by, action } = self.steps[i + 1];
            match (self.steps[i].action, action) {
                (Action::Scan { end, change: 0 }, _) => {
                    if let Some(
                        [
                            Step {
                                by: 0,
                                action: Action::Add(change),
                            },
                            Step {
                                by: 0,
                                action:
                                    Action::Scan {
                                        end: back,
                                        change: 0,
                                    },
                            },
                        ],
                    ) = self.steps.get(end + 1..=end + 2)
                        && self.steps[end].by == -self.steps[*back].by
                    {
                        self.steps[i].action = Action::ReturnScan {
                            turn: end,
                            change: *change,
                        };
                    }
                }
                (Action::Add(amount), Action::Close(start)) => {
                    if let Ok(shift) = i16::try_from(by) {
                        self.steps[i].action = Action::AddClose {
                            start,
                            amount,
                            shift,
                        };
                    }
                }
                _ => {}
            }
        }
    }

    /// Where a step starts in the source.
    pub fn offset(&self, step: usize) -> usize {
        self.offsets[step]
    }

    fn push(&mut self, step: Step, offset: usize) {
        self.steps.push(step);
        self.offsets.push(offset);
    }

    /// Gives the action to the move before it, or to a step of its own.
    fn act(&mut self, action: Action, offset: usize) {
        match self.steps.last_mut() {
            Some(step) if step.action == Action::Stay => step.action = action,
            _ => self.push(Step { by: 0, action }, offset),
        }
    }

    fn add(&mut self, amount: u32, offset: usize) {
        match self.steps.last_mut() {
            Some(Step {
                action: Action::Add(total) | Action::Set(total),
                ..
            }) => *total = total.wrapping_add(amount),
            _ => self.act(Action::Add(amount), offset),
        }
    }

    /// Joins moves only in the same direction and with nothing in between, so
    /// a move off the tape can be traced to the exact command.
    fn shift(&mut self, by: isize, offset: usize) {
        if let (Some(step), Some(start)) = (self.steps.last_mut(), self.offsets.last())
            && step.action == Action::Stay
            && step.by.signum() == by
            && start + step.by.unsigned_abs() == offset
        {
            step.by += by;
        } else {
            let action = Action::Stay;
            self.push(Step { by, action }, offset);
        }
    }

    fn close(&mut self, start: usize, offset: usize) {
        self.act(Action::Close(start), offset);
        let end = self.steps.len() - 1;
        let stride = self.steps[end].by;
        let change = match &self.steps[start + 1..end] {
            [] => Some(0),
            [
                Step {
                    by: 0,
                    action: Action::Add(amount),
                },
            ] => Some(*amount),
            _ => None,
        };
        if let Some(change) = change {
            if stride != 0 {
                self.steps[start].action = Action::Scan { end, change };
                return;
            }
            if matches!(change, 1 | u32::MAX) {
                self.steps.truncate(start + 1);
                self.offsets.truncate(start + 1);
                self.steps[start].action = Action::Set(0);
                return;
            }
        }

        self.steps[start].action = match Transfer::of(self, start, end) {
            Some(transfer) => {
                self.transfers.push(transfer);
                Action::Transfer(self.transfers.len() - 1)
            }
            None => Action::Open(end),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unmatched(source: &str) -> Vec<(char, usize)> {
        Program::parse(source.as_bytes())
            .expect_err("a bracket has no partner")
            .iter()
            .map(|unmatched| (unmatched.bracket, unmatched.offset))
            .collect()
    }

    #[test]
    fn every_bracket_without_a_partner_is_named_in_order() {
        assert_eq!(unmatched("["), [('[', 0)]);
        assert_eq!(unmatched("+]"), [(']', 1)]);
        assert_eq!(unmatched("]["), [(']', 0), ('[', 1)]);
        assert_eq!(unmatched("[[-]"), [('[', 0)]);
        assert_eq!(unmatched("[-]]"), [(']', 3)]);
        assert_eq!(
            unmatched("[ ] ] [ [ ] ["),
            [(']', 4), ('[', 6), ('[', 12)],
            "each one shows, not only the first"
        );
    }

    #[test]
    fn locations_count_lines_and_characters() {
        let source = "one\ntwo ]\r\n\n\u{161}\u{1f9e0}]".as_bytes();
        let location = |offset| Location::of(source, offset).to_string();
        assert_eq!(location(0), "1:1");
        assert_eq!(location(3), "1:4", "a line feed belongs to its own line");
        assert_eq!(location(4), "2:1");
        assert_eq!(location(8), "2:5");
        assert_eq!(location(source.len() - 1), "4:3");
    }

    #[test]
    fn commands_are_joined_only_where_nothing_can_tell() {
        let steps = |source: &str| Program::parse(source.as_bytes()).unwrap().steps.len();
        assert_eq!(steps("+++"), 1);
        assert_eq!(steps("++ and -- more"), 1);
        assert_eq!(steps(">>>+"), 1, "a move joins the command after it");
        assert_eq!(steps("><"), 2, "the first move can leave the tape");
        assert_eq!(steps("> >"), 2, "either move can be the one that does");
    }

    #[test]
    fn steps_that_often_follow_each_other_run_as_one() {
        use Action::*;
        let step = |source: &[u8], i: usize| Program::parse(source).unwrap().steps[i].action;
        assert!(matches!(step(b"[>>]+[<<]", 0), ReturnScan { .. }));
        assert!(matches!(step(b"[>>]+[<]", 0), Scan { .. }));
        assert!(matches!(step(b"[>]+[-<]", 0), Scan { .. }));
        assert!(matches!(step(b"[.-]", 2), AddClose { .. }));
        assert!(matches!(step(b"[->+<]", 0), Move { .. }));
        assert!(matches!(step(b"[->+>+<<]", 0), Split { .. }));
        assert!(matches!(step(b"[->++<]", 0), Transfer(_)));
        // Four steps make a block, unless something has to happen in between.
        assert!(matches!(step(b">+>-[-]>[->+<]", 0), Block(0)));
        assert!(matches!(step(b">+>-.>[->+<]", 0), Add(1)));
    }

    #[test]
    fn outer_loops_with_a_routine_end_when_their_last_inner_loop_does() {
        let program = Program::parse(b",[>[>[-<+<+>>]<[-]]]").unwrap();
        let nests = &program.nests;
        assert!(nests.iter().all(|nest| nest.next == program.steps.len()));
    }

    #[test]
    fn only_loops_without_io_can_be_replayed() {
        let cached = |source: &[u8]| {
            Program::parse(source)
                .unwrap()
                .steps
                .iter()
                .filter(|s| matches!(s.action, Action::Repeat { .. }))
                .count()
        };
        assert_eq!(cached(b"[--]"), 1);
        assert_eq!(cached(b"[--[--]]"), 1);
        assert_eq!(cached(b"[[.]-]"), 0);
        assert_eq!(cached(b"[[,]-]"), 0);
        assert_eq!(cached(b"[--].[--]"), 2);
    }

    #[test]
    fn clearing_and_adding_at_the_same_cell_make_one_step() {
        for source in [b">[-]++", b">[+]++"] {
            let program = Program::parse(source).unwrap();
            assert_eq!(
                program.steps,
                [Step {
                    by: 1,
                    action: Action::Set(2)
                }]
            );
        }
    }

    #[test]
    fn only_loops_that_count_to_0_are_worked_out() {
        let worked_out = |source: &str| Program::parse(source.as_bytes()).unwrap().transfers.len();
        for source in ["[->[-]<]", "[->+<]", "[>++>-<<-]", "[- comment >+<]"] {
            assert_eq!(worked_out(source), 1, "{source}");
        }
        for source in ["[]", "[>]", "[--]", "[->+]", "[-.]", "[-,]", "[->[-]<+]"] {
            assert_eq!(worked_out(source), 0, "{source}");
        }
    }
}
