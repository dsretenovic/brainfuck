//! Parsing: Brainfuck source into steps the machine can run.
//!
//! Every byte that isn't one of the eight commands is a comment. Repeated
//! commands are joined, each bracket learns where its partner is, and loops
//! that only change nearby cells are worked out in advance.

use std::fmt;

mod patterns;
pub(crate) use patterns::{Change, CopyCell, Lookup, Motion, Search, Travel, Walk};
pub use patterns::{Effect, Sweep};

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
    /// A loop that does the same work at each position along the tape.
    Sweep(usize),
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
    /// Set the cell before a loop of scans and additions.
    SetWalk { walk: usize, value: u32, shift: i16 },
    /// A loop that follows a sequence of scans.
    Walk(usize),
    /// Use a scratch cell to copy without consuming the source.
    Copy(usize),
    /// Clear a second cell if the first was nonzero.
    IfClear { end: usize, to: i32 },
    /// Clear a nonzero cell and add to a neighbor once.
    IfAdd { end: usize, to: i16, amount: i16 },
    /// A moving loop whose nested tests depend on a single byte.
    Lookup(usize),
    /// A loop that can be replayed given its initial cells.
    Local { end: usize, slot: u32 },
    /// Remember the final cells when a local loop exits.
    Save { start: usize, slot: u32 },
    /// `]`: unless the cell is 0, continue after the `[` at this index.
    Close(usize),
    /// A back edge where a long run of iterations can be remembered.
    Repeat(usize),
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
    pub sweeps: Vec<Sweep>,
    pub(crate) lookups: Vec<Lookup>,
    pub(crate) copies: Vec<CopyCell>,
    pub(crate) walks: Vec<Walk>,
    pub(crate) locals: Vec<isize>,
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
        self.transfers_and_back_edges();
        self.moving_loops();
        self.local_loops();
        self.conditionals();
        self.combine_steps();
    }

    /// Inner transfers are needed to analyze their enclosing loops. Once
    /// parsing is done, inline the most frequent kinds in the step itself.
    fn transfers_and_back_edges(&mut self) {
        let mut next_io = self.steps.len();
        for i in (0..self.steps.len()).rev() {
            let index = match self.steps[i].action {
                Action::Input | Action::Output => {
                    next_io = i;
                    continue;
                }
                Action::Open(end) if end < next_io => {
                    self.steps[end].action = Action::Repeat(i);
                    continue;
                }
                Action::Transfer(index) => index,
                _ => continue,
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

    fn moving_loops(&mut self) {
        // Only the outermost loop without I/O in each region needs a cache.
        let mut covered = 0;
        for i in 0..self.steps.len() {
            let Action::Open(end) = self.steps[i].action else {
                continue;
            };
            if let Some(lookup) = Lookup::of(&self.steps, i, end) {
                self.steps[i].action = Action::Lookup(self.lookups.len());
                self.lookups.push(lookup);
            } else if let Some(sweep) = Sweep::of(self, i, end) {
                self.steps[i].action = Action::Sweep(self.sweeps.len());
                self.sweeps.push(sweep);
            } else if let Some(walk) = Walk::of(self, i, end) {
                self.steps[i].action = Action::Walk(self.walks.len());
                self.walks.push(walk);
            }
            if i < covered || !matches!(self.steps[i].action, Action::Open(_)) {
                self.steps[end].action = Action::Close(i);
            } else if matches!(self.steps[end].action, Action::Repeat(_)) {
                covered = end;
            }
        }
    }

    fn local_loops(&mut self) {
        // Ignore very small loops where the cost of a cache miss dominates.
        // Cap the work spent analyzing a single loop, even at extreme depth.
        for i in 0..self.steps.len() {
            let Action::Open(end) = self.steps[i].action else {
                continue;
            };
            if !(6..=160).contains(&(end - i)) {
                continue;
            }
            if let Some(left) = self.local(i, end) {
                let Ok(slot) = u32::try_from(self.locals.len()) else {
                    break;
                };
                self.locals.push(left);
                self.steps[i].action = Action::Local { end, slot };
                self.steps[end].action = Action::Save { start: i, slot };
            }
        }
    }

    /// Turn a guarded addition or clearing transfer into a conditional
    /// update of a single neighbor.
    fn conditionals(&mut self) {
        for i in 0..self.steps.len() {
            match self.steps[i].action {
                Action::Open(end) if end == i + 3 => {
                    if let [
                        Step {
                            by: 0,
                            action: Action::Set(0),
                        },
                        Step {
                            by,
                            action: Action::Add(v),
                        },
                        Step { by: back, .. },
                    ] = self.steps[i + 1..=end]
                        && by != 0
                        && by == -back
                        && let Ok(to) = i16::try_from(by)
                        && let Ok(amount) = i16::try_from(v as i32)
                    {
                        self.steps[i].action = Action::IfAdd { end, to, amount };
                    }
                }
                Action::Transfer(index) => {
                    let t = &self.transfers[index];
                    if let [(to, 0)] = *t.sets.as_slice()
                        && t.adds.is_empty()
                        && (t.left, t.right) == (to.min(0), to.max(0))
                        && let Ok(to) = i32::try_from(to)
                    {
                        self.steps[i].action = Action::IfClear { end: t.end, to };
                    }
                }
                _ => {}
            }
        }
    }

    /// Look ahead in source order so the steps of a copy are still visible.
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
                (Action::Set(value), Action::Walk(walk)) => {
                    if let Ok(shift) = i16::try_from(by) {
                        self.steps[i].action = Action::SetWalk { walk, value, shift };
                    }
                }
                (Action::Set(0), _) => {
                    if let Some(copy) = CopyCell::of(&self.steps, i) {
                        self.steps[i].action = Action::Copy(self.copies.len());
                        self.copies.push(copy);
                    }
                }
                _ => {}
            }
        }
    }

    /// Every nested loop must return to its guard. A single pass over the
    /// moves then gives the complete set of cells the whole loop can touch.
    fn local(&self, start: usize, end: usize) -> Option<isize> {
        let (mut at, mut left, mut right) = (0, 0, 0);
        for i in start + 1..=end {
            let step = self.steps[i];
            at += step.by;
            left = left.min(at);
            right = right.max(at);
            if (right - left) as usize >= LOCAL_CELLS {
                return None;
            }
            match step.action {
                Action::Input
                | Action::Output
                | Action::Scan { .. }
                | Action::Sweep(_)
                | Action::Walk(_)
                | Action::Lookup(_) => return None,
                Action::Close(open) | Action::Repeat(open) => {
                    // Check the net displacement of every nested loop separately.
                    if self.steps[open + 1..=i].iter().map(|s| s.by).sum::<isize>() != 0 {
                        return None;
                    }
                }
                _ => {}
            }
        }
        (at == 0).then_some(left)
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
    fn shortcuts_cover_common_loop_shapes() {
        use Action::*;
        let first = |source: &[u8]| Program::parse(source).unwrap().steps[0].action;
        assert!(matches!(first(b"[>>]+[<<]"), ReturnScan { .. }));
        assert!(matches!(first(b"[>>]+[<]"), Scan { .. }));
        assert!(matches!(first(b"[>]+[-<]"), Scan { .. }));
        assert!(matches!(first(b"[[-]>+<]"), IfAdd { .. }));
        assert!(matches!(first(b"[->>[-]<<]"), IfClear { .. }));
        assert!(matches!(first(b"[->[->+<]<]"), Local { .. }));
        assert!(matches!(first(b"[>[->+<[->>+<<[->+<]]]>>]"), Lookup(_)));
        assert!(matches!(first(b"[-]>[+[->>]>+<]"), SetWalk { .. }));
        assert!(matches!(first(b"[>[<]>[->]<->+]"), Walk(_)));
        assert!(matches!(first(b"[-[->>+<<]>>]"), Sweep(_)));
        let program = Program::parse(b"[-]>[-]<<[->+>+<<]>>[-<<+>>]<[->>[-]<<]").unwrap();
        let Copy(copy) = program.steps[0].action else {
            panic!("missing copy")
        };
        assert!(program.copies[copy].clear.is_some());
    }

    #[test]
    fn a_replayed_loop_must_be_local_even_when_inner_loops_are_skipped() {
        for source in [
            "[->.[->+<]<]",
            "[->,[->+<]<]",
            "[->[>]<<]",
            "[->[->+>]<<]",
            "[->>>>>>>[->+<]<<<<<<<]",
        ] {
            let program = Program::parse(source.as_bytes()).unwrap();
            assert!(
                !matches!(program.steps[0].action, Action::Local { .. }),
                "{source}"
            );
        }
    }

    #[test]
    fn only_loops_without_io_can_be_replayed() {
        let cached = |source: &[u8]| {
            Program::parse(source)
                .unwrap()
                .steps
                .iter()
                .filter(|s| matches!(s.action, Action::Repeat(_)))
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
