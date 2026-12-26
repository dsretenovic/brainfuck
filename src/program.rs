//! Parsing: Brainfuck source into steps the machine can run.
//!
//! Every byte that isn't one of the eight commands is a comment. Repeated
//! commands are joined, each bracket learns where its partner is, and loops
//! that only change nearby cells are worked out in advance.
//!
//! Working out the other loops takes longer than running them a few times, and
//! many programs do no more than that. So it only happens once a program has
//! run for a while, and first where it spends that time.

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

// Some of it is only for the JIT.
#[cfg_attr(
    not(all(target_arch = "aarch64", any(target_os = "linux", target_os = "macos"))),
    allow(dead_code)
)]
pub(crate) mod nest;
mod parser;
use nest::{Block, Nest, Starts};
use parser::Parser;

/// One step of a program: move the pointer, then act on the cell it reached.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Step {
    /// How many cells to move right, or left when negative.
    pub by: i32,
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
    Scan { end: u32, change: u32 },
    /// Find a zero, change it, then search in the opposite direction.
    ReturnScan { turn: u32, change: u32 },
    /// `[` of a loop like `[-<+]`. Each round takes back from a cell what the
    /// next one adds to it, so the loop looks for a cell that holds just that.
    Hunt { end: u32, plus: u32 },
    /// A transfer to just one cell, such as `[->+<]`.
    Move { end: u32, to: i32 },
    /// A transfer that adds the source to two different cells.
    Split { end: u32, first: i16, second: i16 },
    /// `.`
    Output,
    /// `,`
    Input,
    /// `[`: when the cell is 0, continue after the `]` at this index. A round may
    /// end to the left or to the right of the cell where it began.
    Open { end: u32, left: bool, right: bool },
    /// `[` of a loop that divides. If that's not possible at once, its steps come
    /// next.
    Divide { end: u32, division: Division },
    /// Add, then move and test the closing bracket in one step.
    AddClose { start: u32, amount: u32, shift: i16 },
    /// `[` of a loop that one routine can run.
    Nest(u32),
    /// `]` of such a loop.
    Round(u32),
    /// Add, then do the same as [`Action::Round`] in one step.
    AddRound { nest: u32, amount: u32, shift: i16 },
    /// The first of several steps that run as one.
    Block(u32),
    /// `]`: unless the cell is 0, continue after the `[` at this index.
    Close(u32),
    /// A back edge where a long run of iterations can be remembered.
    Repeat { start: u32, nest: u32 },
    /// The `[` of a loop the machine can do at once, as this [`Transfer`] says.
    Transfer(u32),
}

/// What a loop like `[->-[>+>>]>[+[-<+>]>+>>]<<<<<]` does: it divides its cell
/// by the next one. The remainder and the quotient are in the two cells after
/// that, and then come two that have to be 0.
///
/// Each round takes 1 from the first two cells and adds 1 to the remainder. When
/// nothing is left of the divisor, it gets back what the remainder has, and the
/// quotient goes up by 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Division {
    /// Whether the loop also adds its cell to the next one, and all others come
    /// after that.
    pub copies: bool,
    /// What the remainder begins with then.
    pub rest: u8,
    /// The fewest rounds from there until nothing is left of the divisor again.
    /// The loop does something else if it takes fewer.
    pub least: u8,
}

impl Division {
    /// The usual ways to write such a loop.
    const LOOPS: [(&[u8], Self); 4] = [
        (b"[->-[>+>>]>[+[-<+>]>+>>]<<<<<]", Self::new(false, 0, 2)),
        (b"[->-[>+>>]>[[-<+>]+>+>>]<<<<<]", Self::new(false, 1, 1)),
        (b"[->>+<-[>>>]>[[<+>-]>+>>]<<<<<]", Self::new(false, 0, 1)),
        (b"[->+>-[>+>>]>[+[-<+>]>+>>]<<<<<<]", Self::new(true, 0, 2)),
    ];

    const fn new(copies: bool, rest: u8, least: u8) -> Self {
        Self {
            copies,
            rest,
            least,
        }
    }

    /// Finds out whether the loop that this source begins with is one of them.
    fn of(source: &[u8]) -> Option<Self> {
        let commands = source.iter().filter(|byte| b"+-<>[].,".contains(byte));
        Self::LOOPS.iter().find_map(|&(text, division)| {
            let same = commands.clone().take(text.len()).eq(text);
            same.then_some(division)
        })
    }

    /// The distance to the last cell that the loop gets to.
    pub fn reach(self) -> usize {
        5 + usize::from(self.copies)
    }
}

/// A loop that counts its cell to 0 and adds to or overwrites its neighbors.
/// For example, `[->+++<]` adds three times its cell to the next one. In
/// `[->[-]+++<]` only the last round matters, leaving 3 in the next cell.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Transfer {
    /// The loop's `]`.
    pub end: usize,
    /// How far the loop moves to the left and right of its cell. The shortcut
    /// is only right while all of that is on the tape.
    pub left: i32,
    pub right: i32,
    /// Cells to add to, by distance, and how many times the loop's cell.
    pub adds: Vec<(i32, u32)>,
    /// Final values for cells reset on each pass, if the loop ran at all.
    pub sets: Vec<(i32, u32)>,
}

impl Transfer {
    /// Works out the loop between two brackets, or says it isn't a transfer.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn work_out(&mut self, program: &Program, start: usize, end: usize) -> Option<()> {
        self.adds.clear();
        self.sets.clear();
        let Self { adds, sets, .. } = self;
        let (mut at, mut left, mut right) = (0_i32, 0, 0);

        // Walk backwards from the closing bracket. A later reset makes all
        // earlier writes to that cell irrelevant, even in an inner transfer.
        let mut i = end;
        while i > start {
            let mut step = program.steps[i];
            if i != end
                && let Action::Close(open) = step.action
            {
                i = open as usize;
                step = program.steps[i];
                let inner = program.transfer(i)?;
                if !inner.sets.is_empty()
                    || inner.adds.iter().any(|&(to, _)| {
                        !sets
                            .iter()
                            .any(|&(cell, _)| Some(cell) == at.checked_add(to))
                    })
                {
                    return None;
                }
                left = left.min(at.checked_add(inner.left)?);
                right = right.max(at.checked_add(inner.right)?);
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
            at = at.checked_sub(step.by)?;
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
        for (_, amount) in adds {
            *amount = amount.wrapping_mul(rounds);
        }
        (self.end, self.left, self.right) = (end, left, right);
        Some(())
    }

    /// The most frequent kinds fit in the step itself. Checking the
    /// destinations then has to cover all moves on the way.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn as_action(&self) -> Option<Action> {
        if !self.sets.is_empty() {
            return None;
        }
        let (end, bounds) = (index(self.end), (self.left, self.right));
        match *self.adds.as_slice() {
            [(to, 1)] if bounds == (to.min(0), to.max(0)) => Some(Action::Move { end, to }),
            [(a, 1), (b, 1)] if bounds == (a.min(b).min(0), a.max(b).max(0)) => {
                Some(Action::Split {
                    end,
                    first: a.try_into().ok()?,
                    second: b.try_into().ok()?,
                })
            }
            _ => None,
        }
    }
}

/// A step's index as other steps store it.
fn index(step: usize) -> u32 {
    u32::try_from(step).expect("a program this long needs 64 GB of memory")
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

/// How long to wait before working out loops, without a JIT and with one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Patience {
    /// How many steps to run, about, before looking where the program is. With 0
    /// all loops are worked out at once.
    pub steps: u32,
    /// How many steps to run for each one there is to work out. It takes about
    /// as long to work a step out as to run it this many times.
    pub times: u32,
    /// How many more steps to count than there are. Working out even the
    /// smallest loop takes a while, because that code has to be loaded first.
    pub extra: u32,
    /// How many steps to run in a loop that no other one is around before it
    /// becomes simple machine code. A large loop has to run more of them, because
    /// it takes longer to write.
    pub draft: u32,
    /// How many steps of that code a loop has to run for each one in it before
    /// it's compiled.
    pub worth: u32,
    /// How many steps all loops have to run together before the first one is
    /// compiled. The compiler has to be loaded for it, which takes longer than to
    /// compile a small loop. If a loop is most likely to become faster, it takes a
    /// third of that, and if it's a lot faster, nothing.
    pub first: u32,
    /// How often a loop has to have gone around to be compiled instead of one in
    /// it. Its code only runs from its next round on.
    pub rounds: u32,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            steps: 1024,
            times: 4,
            extra: 4096,
            draft: 1536,
            worth: 200,
            first: 250_000,
            rounds: 2,
        }
    }
}

/// An outermost loop without input or output. It's worked out together with
/// all loops in it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Region {
    start: usize,
    end: usize,
    /// Whether no other loop is around it.
    alone: bool,
    /// How many steps ran in it, about.
    ran: u64,
    worked_out: bool,
}

/// A parsed program.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Program<'a> {
    source: &'a [u8],
    pub steps: Vec<Step>,
    pub transfers: Vec<Transfer>,
    pub(crate) nests: Vec<Nest>,
    /// The step to go on with after each nest.
    pub(crate) after: Vec<usize>,
    pub(crate) blocks: Vec<Block>,
    pub patience: Patience,
    regions: Vec<Region>,
    has_regions: bool,
    /// How many steps ran.
    ran: u64,
    worked_out: bool,
}

impl<'a> Program<'a> {
    /// Parses source code, or returns every bracket that has no partner.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    pub fn parse(source: &'a [u8]) -> Result<Self, Vec<Unmatched>> {
        Parser::<false>::new(source).read().0
    }

    /// Where one of the moves of a step is in the source, after this many others.
    /// Only an error message needs this, so it's worth reading the source again
    /// instead of keeping it for all steps.
    pub fn offset(&self, step: usize, moves: usize) -> usize {
        let (_, offsets) = Parser::<true>::new(self.source).read();
        let start = offsets[step];
        let commands = self.source[start..].iter().enumerate();
        let mut moved = commands.filter(|(_, byte)| matches!(byte, b'<' | b'>'));
        start + moved.nth(moves).map_or(0, |(distance, _)| distance)
    }

    /// The only cell that the flat loop between two brackets adds its own to,
    /// if that's all it does.
    fn moves_to(&self, start: usize, end: usize) -> Option<i32> {
        let [
            Step {
                by: a,
                action: Action::Add(first),
            },
            Step {
                by: b,
                action: Action::Add(second),
            },
            Step { by: back, .. },
        ] = self.steps[start + 1..=end]
        else {
            return None;
        };
        // One of the two cells is the loop's own.
        let (to, sum) = if a == 0 { (b, second) } else { (a, first) };
        let own = if a == 0 { first } else { second };
        let there = a.wrapping_add(b).wrapping_add(back) == 0 && (a == 0 || back == 0);
        let counts = own == u32::MAX && sum == 1 || own == 1 && sum == u32::MAX;
        (there && counts).then_some(to)
    }

    /// Prepares a loop without a shortcut.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn end_loop(&mut self, start: usize, end: usize, (left, right): (bool, bool)) {
        let stride = self.steps[end].by;
        self.steps[start].action = match self.steps[start + 1..end] {
            [
                Step {
                    by: 0,
                    action: Action::Add(plus),
                },
                Step {
                    action: Action::Add(minus),
                    ..
                },
            ] if stride == 0 && plus.wrapping_add(minus) == 0 => Action::Hunt {
                end: index(end),
                plus,
            },
            _ => Action::Open {
                end: index(end),
                left,
                right,
            },
        };
        if let Action::Add(amount) = self.steps[end - 1].action
            && let Ok(shift) = i16::try_from(stride)
        {
            let start = index(start);
            self.steps[end - 1].action = Action::AddClose {
                start,
                amount,
                shift,
            };
        }
    }

    /// Joins the search that starts here with one in the opposite direction
    /// right before it, if there's only a change between them.
    fn join_scans(&mut self, start: usize, stride: i32) {
        if let Action::Scan { change: 0, .. } = self.steps[start].action
            && self.steps[start].by == 0
            && start >= 2
            && let Step {
                by: 0,
                action: Action::Add(change),
            } = self.steps[start - 1]
            && let Step {
                by,
                action: Action::Close(first),
            } = self.steps[start - 2]
            && by == -stride
            && let Action::Scan { end, change: 0 } = self.steps[first as usize].action
        {
            self.steps[first as usize].action = Action::ReturnScan { turn: end, change };
        }
    }

    /// The last step of the loop that starts here, or the step itself.
    pub(crate) fn last(&self, step: usize) -> usize {
        match self.steps[step].action {
            Action::Open { end, .. }
            | Action::Divide { end, .. }
            | Action::Scan { end, .. }
            | Action::ReturnScan { turn: end, .. }
            | Action::Hunt { end, .. }
            | Action::Move { end, .. }
            | Action::Split { end, .. } => end as usize,
            Action::Transfer(index) => self.transfers[index as usize].end,
            _ => step,
        }
    }

    /// What the loop that starts here does, if it's a transfer.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    pub(crate) fn transfer(&self, start: usize) -> Option<Cow<'_, Transfer>> {
        let (end, adds) = match self.original(start)?.action {
            Action::Transfer(index) => {
                return Some(Cow::Borrowed(&self.transfers[index as usize]));
            }
            Action::Move { end, to } => (end, vec![(to, 1)]),
            Action::Split { end, first, second } => {
                (end, vec![(first.into(), 1), (second.into(), 1)])
            }
            _ => return None,
        };
        Some(Cow::Owned(Transfer {
            end: end as usize,
            left: adds.iter().fold(0, |left, &(to, _)| left.min(to)),
            right: adds.iter().fold(0, |right, &(to, _)| right.max(to)),
            adds,
            sets: Vec::new(),
        }))
    }

    /// Finds the outermost loops without I/O, unless that has been done before.
    fn find_regions(&mut self) {
        if std::mem::replace(&mut self.has_regions, true) {
            return;
        }
        // The loops around a step, and how much I/O came before each.
        let mut around = Vec::new();
        let mut io = 0;
        for (end, step) in self.steps.iter().enumerate() {
            match step.action {
                Action::Output | Action::Input => io += 1,
                Action::Open { .. } | Action::Divide { .. } => around.push((end, io)),
                Action::Close(start) => {
                    let start = start as usize;
                    let this = around.pop_if(|&mut (first, _)| first == start);
                    if this != Some((start, io)) {
                        continue;
                    }
                    while self.regions.pop_if(|inner| inner.start > start).is_some() {}
                    self.regions.push(Region {
                        start,
                        end,
                        alone: around.is_empty(),
                        ran: 0,
                        worked_out: false,
                    });
                }
                _ => {}
            }
        }
    }

    /// Notes that the program ran as many steps as [`Patience`] says, and this
    /// one was the last. Then it may be worth it to work out the loops around it,
    /// or even everything. Returns whether nothing is left to work out.
    pub(crate) fn has_run(&mut self, step: usize) -> bool {
        let Patience {
            steps,
            times,
            extra,
            ..
        } = self.patience;
        self.find_regions();
        let worth =
            |ran: u64, length: usize| ran >= (length as u64 + u64::from(extra)) * u64::from(times);
        self.ran += u64::from(steps);
        // Much of a program may never run, so all of it has to wait twice as long.
        if worth(self.ran / 2, self.steps.len()) {
            self.work_out();
        } else if let Some(last) = self
            .regions
            .partition_point(|region| region.start <= step)
            .checked_sub(1)
            && step <= self.regions[last].end
        {
            let region = &mut self.regions[last];
            region.ran += u64::from(steps);
            if !region.worked_out && worth(region.ran, region.end - region.start) {
                self.work_out_region(last);
            }
        }
        self.worked_out
    }

    /// Works out all loops. The original steps stay in place, so an optimized
    /// loop can fall through to its body if its assumptions fail, and a program
    /// that's already running can go on from any step.
    pub fn work_out(&mut self) {
        if self.worked_out {
            return;
        }
        self.worked_out = true;
        self.find_regions();
        for index in 0..self.regions.len() {
            if !self.regions[index].worked_out {
                self.work_out_region(index);
            }
        }
        // What's left are loops with I/O and the steps outside of loops.
        let known = self.nests.len();
        let regions = std::mem::take(&mut self.regions);
        let mut starts = Starts::new(0..self.steps.len());
        for (index, nest) in self.nests.iter().enumerate() {
            starts.set(nest.start, index);
        }
        let mut nests = std::mem::take(&mut self.nests);
        // Inner loops first, and none that are in a region.
        let mut before = self.steps.len();
        for region in regions.iter().rev() {
            nest::find(self, &mut nests, &mut starts, region.end + 1..before, false);
            before = region.start;
        }
        nest::find(self, &mut nests, &mut starts, 0..before, false);
        for nest in &mut nests[known..] {
            // Only a loop without I/O can repeat itself.
            nest.repeats = false;
        }
        starts.retain(|index| !nests[index].repeats);
        let blocks = self.find_blocks(&nests, &starts, 0..self.steps.len(), &regions, 0);
        self.regions = regions;
        self.install(nests, known, blocks);
        for nest in 0..known {
            self.end_with_outer(nest);
        }
    }

    /// Works out a loop and those in it for the JIT, except for the ones that have
    /// been before. The loop's rounds may repeat.
    pub(crate) fn work_out_loop(&mut self, start: usize, end: usize, repeats: bool) {
        let known = self.nests.len();
        let mut nests = std::mem::take(&mut self.nests);
        let mut starts = Starts::new(start..end);
        for (i, step) in self.steps.iter().enumerate().take(end).skip(start) {
            if let Action::Nest(index) = step.action
                && !nests[index as usize].long
            {
                starts.set(i, index as usize);
            }
        }
        nest::find(self, &mut nests, &mut starts, start..end, true);
        for (i, nest) in nests.iter_mut().enumerate().skip(known) {
            nest.repeats &= repeats && nest.start == start;
            self.steps[nest.start].action = Action::Nest(index(i));
            self.after.push(nest.end + 1);
        }
        self.nests = nests;
        if repeats {
            self.watch(start, end);
        }
    }

    /// Lets the end of a loop look out for rounds that repeat.
    fn watch(&mut self, start: usize, end: usize) {
        self.steps[end].action = Action::Repeat {
            start: index(start),
            nest: u32::MAX,
        };
        // Its `]` has to have its turn.
        if let Action::AddClose { amount, .. } = self.steps[end - 1].action {
            self.steps[end - 1].action = Action::Add(amount);
        }
    }

    /// Works out a loop without I/O and all loops in it.
    fn work_out_region(&mut self, region: usize) {
        let region = &mut self.regions[region];
        region.worked_out = true;
        let Region {
            start, end, alone, ..
        } = *region;
        let known = self.nests.len();
        let mut nests = std::mem::take(&mut self.nests);
        let mut starts = Starts::new(start..end);
        nest::find(self, &mut nests, &mut starts, start..end, false);
        for nest in &mut nests[known..] {
            // A loop inside another starts often and rarely runs for long.
            nest.repeats &= alone && nest.start == start;
        }
        starts.retain(|index| !nests[index].repeats);
        let blocks = self.find_blocks(&nests, &starts, start..end, &[], end);
        self.watch(start, end);
        self.install(nests, known, blocks);
    }

    /// A step as it was before it became the start of a block.
    pub(crate) fn original(&self, step: usize) -> Option<&Step> {
        let step = self.steps.get(step)?;
        match step.action {
            Action::Block(index) => Some(&self.blocks[index as usize].first),
            _ => Some(step),
        }
    }

    /// Finds steps that always run one after the other. The loops without I/O
    /// among them have had their turn already. Only steps in a loop are worth it,
    /// and the first ones are up to `looped`.
    fn find_blocks(
        &self,
        nests: &[Nest],
        starts: &Starts,
        steps: Range<usize>,
        all: &[Region],
        mut looped: usize,
    ) -> Vec<Block> {
        let mut regions = all;
        let mut blocks = Vec::new();
        // Loops that need their steps are part of a block, but can have blocks
        // of their own.
        let mut inside = Vec::new();
        let mut start = steps.start;
        while start < steps.end {
            if let [region, rest @ ..] = regions
                && region.start <= start
            {
                if region.end < start {
                    regions = rest;
                    continue;
                }
                if region.start < start || starts.get(start).is_none() {
                    start = region.end + 1;
                    continue;
                }
            }
            let worth = start < looped;
            let (mut end, mut length) = (start, 0);
            while end < steps.end {
                end = match self.steps[end].action {
                    Action::Stay | Action::Add(_) | Action::Set(_) | Action::AddClose { .. } => end,
                    Action::Transfer(index) => self.transfers[index as usize].end,
                    Action::Move { end, .. }
                    | Action::Split { end, .. }
                    | Action::Scan { end, .. }
                    | Action::ReturnScan { turn: end, .. } => end as usize,
                    Action::Open { end: close, .. }
                    | Action::Divide { end: close, .. }
                    | Action::Hunt { end: close, .. } => {
                        let Some(index) = starts.get(end) else {
                            looped = looped.max(close as usize);
                            break;
                        };
                        if nests[index].leaves {
                            inside.push(end + 1..nests[index].end);
                        }
                        nests[index].end
                    }
                    // This one is in a region, so its inside is done already.
                    Action::Nest(_) => {
                        let Some(index) = starts.get(end) else { break };
                        nests[index].end
                    }
                    _ => break,
                } + 1;
                length += 1;
            }
            if worth && length >= 4 {
                blocks.extend(Block::of(self, start..end, nests, starts));
            }
            start = end + 1;
        }
        for steps in inside {
            let first = all.partition_point(|region| region.end < steps.start);
            let looped = steps.end;
            blocks.extend(self.find_blocks(nests, starts, steps, &all[first..], looped));
        }
        blocks
    }

    /// Lets the brackets of new nests lead to their routines, and the first
    /// step of each block to all of it.
    fn install(&mut self, nests: Vec<Nest>, known: usize, blocks: Vec<Block>) {
        self.nests = nests;
        for i in known..self.nests.len() {
            let (id, nest) = (index(i), &self.nests[i]);
            self.steps[nest.start].action = Action::Nest(id);
            match &mut self.steps[nest.end].action {
                Action::Repeat { nest: watched, .. } if nest.repeats => *watched = id,
                action => *action = Action::Round(id),
            }
            if let Action::AddClose { amount, shift, .. } = self.steps[nest.end - 1].action {
                self.steps[nest.end - 1].action = Action::AddRound {
                    nest: id,
                    amount,
                    shift,
                };
            }
            self.after.push(nest.end + 1);
        }
        // The outer loops come last.
        for i in (known..self.nests.len()).rev() {
            self.end_with_outer(i);
        }
        for mut block in blocks {
            let action = Action::Block(index(self.blocks.len()));
            block.first = std::mem::replace(&mut self.steps[block.start], Step { by: 0, action });
            self.blocks.push(block);
        }
    }

    /// Where a loop ends right before the `]` of another, that one ends as well.
    fn end_with_outer(&mut self, nest: usize) {
        let after = self.after[nest];
        if let Some(&Step { by: 0, action }) = self.steps.get(after)
            && let Action::Round(outer) = action
        {
            self.after[nest] = self.after[outer as usize];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program with all its loops worked out.
    fn worked_out(source: &str) -> Program<'_> {
        let mut program = Program::parse(source.as_bytes()).unwrap();
        program.work_out();
        program
    }

    fn unmatched(source: &str) -> Vec<(char, usize)> {
        Program::parse(source.as_bytes())
            .expect_err("a bracket has no partner")
            .iter()
            .map(|unmatched| (unmatched.bracket, unmatched.offset))
            .collect()
    }

    #[test]
    fn a_loop_only_divides_if_all_of_its_commands_say_so() {
        let divides = |source: &str| {
            let program = Program::parse(source.as_bytes()).unwrap();
            let action = program.steps[0].action;
            matches!(action, Action::Divide { .. })
        };
        for (text, _) in Division::LOOPS {
            assert!(divides(std::str::from_utf8(text).unwrap()));
        }
        assert!(divides("[- >- [>+>>] or >[+[-<+>] >+>>] and back <<<<<]"));
        assert!(!divides("[->-[>+>>]>[+[-<+>]>+>>]<<<<<.]"));
        assert!(!divides("[->-[>+>>]>[+[-<+>]>+>>]<<<<<<]"));
        assert!(!divides("[->-[>+>>]>[+[-<+>]>+>>>]<<<<<]"));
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
        assert_eq!(steps("> and >"), 1, "both leave it at the same end");
    }

    #[test]
    fn steps_that_often_follow_each_other_run_as_one() {
        use Action::*;
        let step = |source: &str, i: usize| worked_out(source).steps[i].action;
        assert!(matches!(step("[>>]+[<<]", 0), ReturnScan { .. }));
        assert!(matches!(step("[>>]+[<]", 0), Scan { .. }));
        assert!(matches!(step("[>]+[-<]", 0), Scan { .. }));
        assert!(matches!(step("[.-]", 2), AddClose { .. }));
        assert!(matches!(step("[->+<]", 0), Move { .. }));
        assert!(matches!(step("[->+>+<<]", 0), Split { .. }));
        assert!(matches!(step("[->++<]", 0), Transfer(_)));
        let parsed = |source: &str| Program::parse(source.as_bytes()).unwrap().steps[0].action;
        assert!(matches!(parsed("[--<<++]"), Hunt { end: 3, .. }));
        assert!(matches!(parsed("[--<<+]"), Open { end: 3, .. }));
        assert!(matches!(parsed("[--<<++>]"), Open { end: 3, .. }));
        // Four steps in a loop make a block, unless something has to happen in
        // between.
        assert!(matches!(step("[>+>-[-]>[->+<].]", 1), Block(0)));
        assert!(matches!(step("[>+>-.>[->+<].]", 1), Add(1)));
        assert!(matches!(step(">+>-[-]>[->+<].", 0), Add(1)));
    }

    #[test]
    fn outer_loops_with_a_routine_end_when_their_last_inner_loop_does() {
        let program = worked_out(",[>[>[-<+<+>>]<[-]]]");
        let end = program.steps.len();
        assert_eq!(program.after, vec![end; program.nests.len()]);
    }

    #[test]
    fn only_loops_without_io_can_be_replayed() {
        let cached = |source: &str| {
            worked_out(source)
                .steps
                .iter()
                .filter(|s| matches!(s.action, Action::Repeat { .. }))
                .count()
        };
        assert_eq!(cached("[--]"), 1);
        assert_eq!(cached("[--[--]]"), 1);
        assert_eq!(cached("[[.]-]"), 0);
        assert_eq!(cached("[[,]-]"), 0);
        assert_eq!(cached("[--].[--]"), 2);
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
        let transfers = |source: &str| {
            let program = Program::parse(source.as_bytes()).unwrap();
            let steps = 0..program.steps.len();
            steps.filter(|&i| program.transfer(i).is_some()).count()
        };
        for source in ["[->[-]<]", "[->+<]", "[>++>-<<-]", "[- comment >+<]"] {
            assert_eq!(transfers(source), 1, "{source}");
        }
        for source in ["[]", "[>]", "[--]", "[->+]", "[-.]", "[-,]", "[->[-]<+]"] {
            assert_eq!(transfers(source), 0, "{source}");
        }
    }
}
