//! Loops small enough for one routine to run, together with the loops inside
//! them. The original steps stay in place, so a routine can hand over to them
//! at an edge of the tape or at a loop it can't run.

use std::ops::Range;

use super::{Action, Division, LOCAL_CELLS, Program, Step};

/// The most items a nest can hold.
pub(crate) const ITEMS: usize = 14;
/// How many values one routine can carry from round to round.
pub(crate) const CARRIED: usize = 6;
/// How many cells a counted loop can change besides its own.
pub(crate) const COUNTED: usize = 4;
/// How many cells to look at together.
const MANY: usize = 64;
/// How deep loops can be nested in one routine.
const DEPTH: usize = 200;

/// What an item does. Between two searches or loops the pointer stands still
/// and items name cells by their distance from it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum Kind {
    /// Not an item.
    #[default]
    None,
    /// `to += plus`
    Add,
    /// `to = plus`
    Set,
    /// `to += from * times + plus`
    Mix,
    /// `to = from * times + plus`
    Copy,
    /// The items up to `Fi` only count if `to` isn't 0.
    If,
    Fi,
    /// Move to `to`, then on by `from` until a cell is 0.
    Seek,
    /// The same, adding `plus` to each cell on the way.
    SeekAdd,
    /// Move to `to` and run another nest there until its cell is 0.
    Loop,
    /// Move to `to`. If that cell isn't 0, the steps have to take over.
    Leave,
    /// Take `from`, add `plus`, and add it to the same cell of the next round.
    /// The sum only has to be stored after the last round.
    Carry,
    /// The same for the cell the loop tests.
    Count,
    /// Move `from` to the same cell of the previous round, which is 0 by then.
    Pull,
    /// Add `times` to `to` for each of the first `plus` times the loop's cell
    /// can be counted down.
    Rungs,
    /// Count the loop's cell down by up to `plus`, but not below 0.
    Down,
    /// `Seek` back along the way the pointer just came. None of those cells is
    /// 0, so it can start where that way began.
    Return,
    /// The same after a `Return`, along the way before that one.
    Unwind,
    /// `Seek`, and on the way do what the loop after it would do on the way
    /// back.
    Slide,
    /// `Seek` along the same way as in the round before. All but the last
    /// `plus` cells of that way are the same.
    Resume,
    /// Print `to`. This and the next one are only in the items of a loop that's
    /// too much for one routine.
    Output,
    /// Read `to`.
    Input,
    /// All of a loop that divides. Only the JIT has a use for this.
    Divide,
}

/// How many bits of a shape each kind takes.
const KIND_BITS: usize = 5;

impl Kind {
    /// Whether it changes a cell and leaves the pointer alone.
    pub fn is_straight(self) -> bool {
        matches!(self, Self::Add | Self::Set | Self::Mix | Self::Copy)
    }

    /// Whether it's a search that changes none of the cells it tests.
    pub fn searches(self) -> bool {
        matches!(
            self,
            Self::Seek | Self::Return | Self::Unwind | Self::Slide | Self::Resume
        )
    }

    /// The kind with this letter in the name of a shape.
    pub(crate) const fn of(letter: u8) -> Self {
        match letter {
            b'A' => Self::Add,
            b'Z' => Self::Set,
            b'M' => Self::Mix,
            b'C' => Self::Copy,
            b'I' => Self::If,
            b'F' => Self::Fi,
            b'S' => Self::Seek,
            b'T' => Self::SeekAdd,
            b'L' => Self::Loop,
            b'X' => Self::Leave,
            b'K' => Self::Carry,
            b'J' => Self::Count,
            b'P' => Self::Pull,
            b'R' => Self::Rungs,
            b'D' => Self::Down,
            b'U' => Self::Return,
            b'Y' => Self::Unwind,
            b'V' => Self::Slide,
            b'W' => Self::Resume,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Item {
    pub to: i32,
    pub from: i32,
    pub times: u32,
    pub plus: u32,
    /// After an item that moves the pointer, the cells that have to be on the
    /// tape for the items up to the next such item, and the step to go on
    /// with if they aren't.
    pub window: Window,
    /// The step of a search or loop, or the index of the nest for `Loop`.
    pub index: u32,
}

/// A range of cells around the pointer.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Window {
    pub left: i32,
    /// How many cells beyond `left` it reaches.
    pub span: u32,
    pub step: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Nest {
    pub start: usize,
    pub end: usize,
    pub items: [Item; ITEMS],
    /// The kinds of its items, and at least one `None` after them.
    pub kinds: [Kind; ITEMS + 1],
    /// The same as one number.
    pub shape: u128,
    pub window: Window,
    /// How far each round moves the pointer.
    pub shift: i32,
    /// Whether the first round is always the last.
    pub once: bool,
    /// Whether the loop does nothing but search for a 0.
    search: bool,
    pub depth: usize,
    /// The index of this nest in the program.
    pub id: usize,
    /// The first and last cell the whole loop can touch, if that's known.
    bounds: Option<(i32, i32)>,
    /// Whether a later round could begin with the same cells as an earlier one,
    /// often enough to look out for it.
    pub repeats: bool,
    /// Whether it has a loop somewhere that only the steps can run. They're
    /// likely to run what's around that loop too.
    pub leaves: bool,
    /// Whether it's too much for one routine: [`Long`] says what it does.
    pub long: bool,
    /// What it divides, if it does that.
    pub division: Option<Division>,
}

/// What a loop does, whatever its length, also with input and output.
#[derive(Debug, Default)]
pub(crate) struct Long {
    pub items: Vec<(Kind, Item)>,
    pub window: Window,
    pub shift: i32,
}

/// A few values by cell, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cells<V>(Vec<(i32, V)>);

impl<V> Default for Cells<V> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<V> Cells<V> {
    fn find(&self, at: i32) -> Result<usize, usize> {
        self.0.binary_search_by_key(&at, |&(cell, _)| cell)
    }

    fn get(&self, at: i32) -> Option<&V> {
        self.find(at).ok().map(|i| &self.0[i].1)
    }

    fn insert(&mut self, at: i32, value: V) {
        match self.find(at) {
            Ok(i) => self.0[i].1 = value,
            Err(i) => self.0.insert(i, (at, value)),
        }
    }

    fn remove(&mut self, at: i32) {
        if let Ok(i) = self.find(at) {
            self.0.remove(i);
        }
    }
}

/// Where the nest that starts at a step is among the nests, for some of the
/// steps.
pub(crate) struct Starts {
    first: usize,
    nests: Vec<Option<u32>>,
}

impl Starts {
    pub fn new(steps: Range<usize>) -> Self {
        Self {
            first: steps.start,
            nests: vec![None; steps.len()],
        }
    }

    pub fn get(&self, step: usize) -> Option<usize> {
        self.nests[step - self.first].map(|index| index as usize)
    }

    pub fn set(&mut self, step: usize, index: usize) {
        self.nests[step - self.first] = Some(index as u32);
    }

    /// Forgets the nests that aren't as wanted.
    pub fn retain(&mut self, wanted: impl Fn(usize) -> bool) {
        for nest in &mut self.nests {
            *nest = nest.filter(|&index| wanted(index as usize));
        }
    }
}

/// The value of a cell in terms of the values when the stretch began.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Value {
    plus: u32,
    /// Cells and how many times each. Never 0 times.
    terms: Cells<u32>,
}

impl Value {
    fn cell(at: i32) -> Self {
        Self {
            plus: 0,
            terms: Cells(vec![(at, 1)]),
        }
    }

    fn constant(plus: u32) -> Self {
        Self {
            plus,
            terms: Cells::default(),
        }
    }

    fn add(&mut self, other: &Self, times: u32) {
        self.plus = self.plus.wrapping_add(other.plus.wrapping_mul(times));
        for &(at, n) in &other.terms.0 {
            let more = n.wrapping_mul(times);
            let total = self.terms.get(at).map_or(more, |n| n.wrapping_add(more));
            if total == 0 {
                self.terms.remove(at);
            } else {
                self.terms.insert(at, total);
            }
        }
    }
}

/// Collects the items of a nest.
#[derive(Default)]
struct Builder {
    items: Vec<(Kind, Item)>,
    /// Cells the current stretch has changed, or whose value is known.
    values: Cells<Value>,
    /// The same changes in their original order, in case they depend on each
    /// other in a circle.
    plain: Vec<(Kind, Item)>,
    /// Constants from before the stretch, which don't need to be stored.
    known: Cells<u32>,
    left: i32,
    right: i32,
    step: u32,
    /// Where the window of the current stretch belongs.
    window_of: Option<usize>,
    first: Window,
    /// Where the stretch began and which cells were touched, as distances from
    /// the start of the loop. Nothing once a search has moved the pointer.
    base: Option<i32>,
    bounds: (i32, i32),
    /// How deep the loops in it are nested.
    depth: usize,
    /// How many items are too many.
    limit: usize,
    /// Whether there can be input and output.
    io: bool,
}

impl Builder {
    /// Begins with another stretch of steps, keeping only the memory.
    fn restart(&mut self, step: usize, base: Option<i32>, limit: usize) {
        self.items.clear();
        self.values.0.clear();
        self.plain.clear();
        self.known.0.clear();
        *self = Self {
            items: std::mem::take(&mut self.items),
            values: std::mem::take(&mut self.values),
            plain: std::mem::take(&mut self.plain),
            known: std::mem::take(&mut self.known),
            step: step as u32,
            base,
            limit,
            io: self.io,
            ..Self::default()
        };
    }

    fn value(&self, at: i32) -> Value {
        self.values.get(at).cloned().unwrap_or_else(|| {
            self.known
                .get(at)
                .map_or_else(|| Value::cell(at), |&plus| Value::constant(plus))
        })
    }

    fn reach(&mut self, at: i32) {
        self.left = self.left.min(at);
        self.right = self.right.max(at);
    }

    fn add(&mut self, at: i32, plus: u32) {
        let mut value = self.value(at);
        value.plus = value.plus.wrapping_add(plus);
        self.values.insert(at, value);
        self.plain.push(change(Kind::Add, at, 0, 0, plus));
    }

    fn set(&mut self, at: i32, plus: u32) {
        self.values.insert(at, Value::constant(plus));
        self.plain.push(change(Kind::Set, at, 0, 0, plus));
    }

    /// Empties a cell into others.
    fn transfer(&mut self, at: i32, adds: &[(i32, u32)]) {
        let source = self.value(at);
        for &(to, times) in adds {
            let mut value = self.value(to);
            value.add(&source, times);
            self.values.insert(to, value);
            self.plain.push(change(Kind::Mix, to, at, times, 0));
        }
        self.set(at, 0);
    }

    /// Writes the changes so far as items.
    fn flush(&mut self) {
        if let [(kind, item)] = *self.plain
            && (kind == Kind::Set || kind == Kind::Add && item.plus != 0)
            && self.known.get(item.to).is_none()
        {
            // Most often there's just one change.
            self.items.push((kind, item));
            if kind == Kind::Set {
                self.known.insert(item.to, item.plus);
            }
        } else if !self.plain.is_empty() {
            self.flush_several();
        }
        self.plain.clear();
        self.values.0.clear();
    }

    fn flush_several(&mut self) {
        let changes = |&&(at, ref value): &&(i32, Value)| match self.known.get(at) {
            Some(&plus) => *value != Value::constant(plus),
            None => *value != Value::cell(at),
        };
        let changed: Vec<_> = self.values.0.iter().filter(changes).cloned().collect();
        match ordered(&changed) {
            Some(items) if items.len() <= self.plain.len() => self.items.extend(items),
            _ => self.items.extend(&self.plain),
        }
        for (at, value) in &self.values.0 {
            if value.terms.0.is_empty() {
                self.known.insert(*at, value.plus);
            } else if *value != Value::cell(*at) {
                self.known.remove(*at);
            }
        }
    }

    /// Ends the stretch with an item that moves the pointer.
    fn travel(&mut self, kind: Kind, item: Item, next: usize) {
        self.flush();
        self.close_window();
        self.items.push((kind, item));
        self.window_of = Some(self.items.len() - 1);
        self.known.0.clear();
        self.known.insert(0, 0);
        (self.left, self.right) = (0, 0);
        self.step = next as u32;
    }

    fn close_window(&mut self) {
        if let Some(base) = self.base {
            self.touch(base + self.left, base + self.right);
        }
        let window = Window {
            left: self.left,
            span: (self.right - self.left) as u32,
            step: self.step,
        };
        match self.window_of {
            Some(i) => self.items[i].1.window = window,
            None => self.first = window,
        }
    }
}

impl Builder {
    /// Adds these steps, and returns where they leave the pointer.
    fn steps(
        &mut self,
        program: &Program,
        steps: Range<usize>,
        nests: &[Nest],
        by_start: &Starts,
    ) -> Option<i32> {
        let mut at = 0_i32;
        let mut i = steps.start;
        while i < steps.end {
            if self.items.len() + self.plain.len() > self.limit {
                return None;
            }
            // Keep the work small for long stretches.
            if self.values.0.len() > MANY {
                self.flush();
                if self.known.0.len() > 16 * MANY {
                    self.known.0.clear();
                }
            }
            let Step { by, action } = *program.original(i)?;
            at = at
                .checked_add(by)
                .filter(|at| at.unsigned_abs() < 1 << 28)?;
            self.reach(at);
            let moved = |index: usize| Item {
                to: at,
                times: by as u32,
                index: index as u32,
                ..Item::default()
            };
            match action {
                Action::Stay => {}
                Action::Add(plus) | Action::AddClose { amount: plus, .. } => self.add(at, plus),
                Action::Set(plus) => self.set(at, plus),
                Action::Output if self.io => {
                    self.flush();
                    self.items.push(change(Kind::Output, at, 0, 0, 0));
                }
                Action::Input if self.io => {
                    self.flush();
                    self.items.push(change(Kind::Input, at, 0, 0, 0));
                    self.known.remove(at);
                }
                Action::Transfer(_) | Action::Move { .. } | Action::Split { .. } => {
                    let t = program.transfer(i)?;
                    let cell = |distance: i32| at.checked_add(distance);
                    self.reach(cell(t.left)?);
                    self.reach(cell(t.right)?);
                    let adds = t
                        .adds
                        .iter()
                        .map(|&(to, times)| Some((cell(to)?, times)))
                        .collect::<Option<Vec<_>>>()?;
                    if t.sets.is_empty() {
                        self.transfer(at, &adds);
                    } else {
                        self.flush();
                        self.items.push(change(Kind::If, at, 0, 0, 0));
                        for &(to, times) in &adds {
                            self.items.push(change(Kind::Mix, to, at, times, 0));
                            self.known.remove(to);
                        }
                        for &(to, plus) in &t.sets {
                            self.items.push(change(Kind::Set, cell(to)?, 0, 0, plus));
                            self.known.remove(cell(to)?);
                        }
                        self.items.push(change(Kind::Set, at, 0, 0, 0));
                        self.items.push((Kind::Fi, Item::default()));
                        self.known.insert(at, 0);
                    }
                    i = t.end;
                }
                Action::Scan { .. } | Action::ReturnScan { .. } => {
                    let (close, change) = match action {
                        Action::Scan { end, change } => (end as usize, change),
                        Action::ReturnScan { turn, .. } => (turn as usize, 0),
                        _ => return None,
                    };
                    let item = Item {
                        from: program.steps[close].by,
                        plus: change,
                        ..moved(i)
                    };
                    let kind = if change == 0 {
                        Kind::Seek
                    } else {
                        Kind::SeekAdd
                    };
                    self.travel(kind, item, close + 1);
                    self.base = None;
                    at = 0;
                    i = close;
                }
                Action::Open { .. }
                | Action::Divide { .. }
                | Action::Hunt { .. }
                | Action::Nest(_) => {
                    let inner = by_start.get(i).map(|index| (index, &nests[index]));
                    let close = match action {
                        Action::Nest(index) => nests[index as usize].end,
                        Action::Open { end, .. }
                        | Action::Divide { end, .. }
                        | Action::Hunt { end, .. } => end as usize,
                        _ => return None,
                    };
                    match inner {
                        Some((_, nest)) if nest.search => {
                            let item = Item {
                                to: at,
                                ..nest.items[0]
                            };
                            self.travel(Kind::Seek, item, close + 1);
                            self.base = None;
                            at = 0;
                        }
                        Some((_, nest)) if nest.is_condition() => {
                            self.flush();
                            self.reach(at + nest.window.left);
                            self.reach(at + nest.window.left + nest.window.span as i32);
                            self.items.push(change(Kind::If, at, 0, 0, 0));
                            for (kind, item) in nest.items() {
                                let item = Item {
                                    to: item.to + at,
                                    from: item.from + at,
                                    ..item
                                };
                                self.items.push((kind, item));
                                self.known.remove(item.to);
                            }
                            self.items.push((Kind::Fi, Item::default()));
                            self.known.insert(at, 0);
                        }
                        Some((index, nest)) if nest.depth < DEPTH => {
                            self.depth = self.depth.max(nest.depth + 1);
                            self.travel(Kind::Loop, moved(index), close + 1);
                            self.base = self.base.zip(nest.bounds).map(|(base, (left, right))| {
                                self.touch(base + at + left, base + at + right);
                                base + at
                            });
                            at = 0;
                        }
                        _ => {
                            self.travel(Kind::Leave, moved(i), close + 1);
                            self.base = None;
                            at = 0;
                        }
                    }
                    i = close;
                }
                _ => return None,
            }
            i += 1;
        }
        Some(at)
    }

    /// Whether all that happens to the loop's own cell in a round is that it's
    /// counted down by 1.
    fn counts_down(&self, nests: &[Nest]) -> bool {
        let mut counted = 0;
        let mut at = 0;
        for &(kind, item) in &self.items {
            match kind {
                Kind::Loop => {
                    at += item.to;
                    let bounds = nests[item.index as usize].bounds;
                    if bounds.is_none_or(|(left, right)| (left..=right).contains(&-at)) {
                        return false;
                    }
                }
                Kind::If | Kind::Fi => {}
                _ if !kind.is_straight() => return false,
                _ if at + item.to != 0 => {}
                Kind::Add if item.plus == u32::MAX => counted += 1,
                _ => return false,
            }
        }
        counted == 1
    }

    fn touch(&mut self, left: i32, right: i32) {
        self.bounds = (self.bounds.0.min(left), self.bounds.1.max(right));
    }
}

fn change(kind: Kind, to: i32, from: i32, times: u32, plus: u32) -> (Kind, Item) {
    let item = Item {
        to,
        from,
        times,
        plus,
        ..Item::default()
    };
    (kind, item)
}

/// Turns final values into changes that can run one after the other, or says
/// that some of them need each other's old values.
fn ordered(changed: &[(i32, Value)]) -> Option<Vec<(Kind, Item)>> {
    // For each cell: its changes, the cells it has to come before, and the
    // one it has to come after.
    let mut nodes = Vec::new();
    for &(at, ref value) in changed {
        let mut rest = value.clone();
        let keeps = rest.terms.get(at).is_some_and(|&n| n == 1);
        if keeps {
            rest.terms.remove(at);
        }
        // A sum another cell already holds needn't be added up again.
        let shared = (rest.terms.0.len() > 1)
            .then(|| {
                changed.iter().find_map(|&(other, ref sum)| {
                    let same = other != at
                        && sum.terms == rest.terms
                        // Of two equal sums, only one can wait for the other.
                        && (other < at || sum.terms.get(other).is_some());
                    same.then(|| (other, rest.plus.wrapping_sub(sum.plus)))
                })
            })
            .flatten();
        let first = if keeps { Kind::Mix } else { Kind::Copy };
        let (items, before, after) = if let Some((other, plus)) = shared {
            (vec![change(first, at, other, 1, plus)], vec![], Some(other))
        } else if rest.terms.0.is_empty() {
            let kind = if keeps { Kind::Add } else { Kind::Set };
            (vec![change(kind, at, 0, 0, rest.plus)], vec![], None)
        } else {
            // A cell that goes into its own sum has to be read first.
            let mut terms: Vec<_> = rest.terms.0.clone();
            terms.sort_by_key(|&(from, _)| from != at);
            let items = terms
                .iter()
                .enumerate()
                .map(|(i, &(from, times))| {
                    if i == 0 {
                        change(first, at, from, times, rest.plus)
                    } else {
                        change(Kind::Mix, at, from, times, 0)
                    }
                })
                .collect();
            let before = rest
                .terms
                .0
                .iter()
                .map(|&(from, _)| from)
                .filter(|&from| from != at)
                .collect();
            (items, before, None)
        };
        nodes.push((at, items, before, after));
    }
    let mut out = Vec::new();
    while !nodes.is_empty() {
        let ready = (0..nodes.len()).find(|&i| {
            let (at, _, _, after) = &nodes[i];
            let waits = nodes
                .iter()
                .any(|(other, _, before, _)| other != at && before.contains(at));
            let early = after.is_some_and(|sum| nodes.iter().any(|(other, ..)| *other == sum));
            !waits && !early
        })?;
        out.extend(nodes.remove(ready).1);
    }
    Some(out)
}

/// Finds cells that each round passes on to the next one, or takes over from
/// it, so that they needn't be stored and loaded again in between.
fn move_along(items: &mut Vec<(Kind, Item)>, shift: i32) {
    use Kind::{Add, Carry, Copy, Count, Mix, Pull, Set};
    let simple = |&(kind, _): &(Kind, Item)| matches!(kind, Add | Set | Mix | Copy);
    if shift == 0 || !items.iter().all(simple) {
        return;
    }
    let mut moves = Vec::new();
    while moves.len() < CARRIED
        && let Some((mix, set, kind)) = (0..items.len()).find_map(|mix| {
            let (Mix, a) = items[mix] else { return None };
            let set = (mix + 1..items.len()).find(|&set| {
                let (kind, b) = items[set];
                kind == Set && b.to == a.from && b.plus == 0
            })?;
            let kind = match a.to - a.from {
                by if by == shift && a.from == 0 => Count,
                by if by == shift => Carry,
                by if by == -shift && a.plus == 0 => Pull,
                _ => return None,
            };
            // Nothing else may touch these cells, in this round or another.
            let track = |cell: i32| (cell - a.from) % shift == 0;
            let shared = items.iter().enumerate().any(|(i, &(kind, item))| {
                let reads = matches!(kind, Mix | Copy) && track(item.from);
                i != mix && i != set && (reads || track(item.to))
            });
            let tested = a.from != 0 && track(0);
            (a.times == 1 && !shared && !tested).then_some((mix, set, kind))
        })
    {
        let item = items[mix].1;
        items.remove(set);
        items.remove(mix);
        moves.push((kind, item));
    }
    // The order of these makes no difference, so there can be fewer shapes.
    moves.sort_by_key(|&(kind, item)| (kind != Count, kind == Pull, item.from));
    items.splice(0..0, moves);
}

/// Digits are often counted with `[->+<[->+<[->+<[...]]]]`, where each level
/// counts one down and adds the same to other cells. Joins a level with those
/// inside it.
fn join_ladder(items: &mut Vec<(Kind, Item)>, nests: &[Nest]) {
    let Some(((Kind::Loop, down), adds)) = items.split_last() else {
        return;
    };
    let counts = adds
        .iter()
        .any(|&(kind, item)| kind == Kind::Add && item.to == 0 && item.plus == u32::MAX);
    if down.to != 0 || !counts || adds.iter().any(|&(kind, _)| kind != Kind::Add) {
        return;
    }
    let nest = &nests[down.index as usize];
    let inner: Vec<_> = nest.items().collect();
    let others = adds.iter().filter(|(_, item)| item.to != 0);
    // The inner level is either a ladder already or its last level.
    let (rungs, rest) = match inner.iter().position(|&(kind, _)| kind == Kind::Down) {
        Some(end) => {
            let same = end == adds.len() - 1
                && others
                    .clone()
                    .zip(&inner)
                    .all(|((_, a), (_, b))| a.to == b.to && a.plus == b.times);
            if !same {
                return;
            }
            (inner[end].1.plus + 1, &inner[end + 1..])
        }
        None => {
            let ends = matches!(
                inner.get(adds.len()),
                Some((Kind::Loop | Kind::Leave, item)) if item.to == 0
            );
            if nest.shift != 0 || inner.len() != adds.len() + 1 || !ends {
                return;
            }
            if inner[..adds.len()] != *adds {
                return;
            }
            (2, &inner[adds.len()..])
        }
    };
    let mut joined: Vec<_> = others
        .map(|(_, item)| change(Kind::Rungs, item.to, 0, item.plus, rungs))
        .collect();
    joined.push(change(Kind::Down, 0, 0, 0, rungs));
    joined.extend_from_slice(rest);
    *items = joined;
}

/// Whether the steps would have to take over in every round before the routine
/// has done much, as in `[[.>]<]`. The loop's own cell isn't 0 at that point.
fn leaves_at_once(items: &[(Kind, Item)]) -> bool {
    for &(kind, item) in items {
        match kind {
            Kind::Leave => return item.to == 0,
            _ if !kind.is_straight() || item.to == 0 => return false,
            _ => {}
        }
    }
    false
}

/// Finds searches that go back the way the pointer just came, and those right
/// before a loop that moves values along the same way.
fn link(items: &mut [(Kind, Item)], nests: &[Nest]) {
    for i in 0..items.len() {
        let way = match items[i] {
            (kind, item) if kind.searches() => item.from,
            (Kind::Loop, item) => match nests[item.index as usize].way() {
                Some(way) => way,
                None => continue,
            },
            _ => continue,
        };
        let straight = items[i + 1..]
            .iter()
            .take_while(|(kind, _)| kind.is_straight());
        let end = i + 1 + straight.count();
        let Some(&(kind, next)) = items.get(end) else {
            continue;
        };
        let between = &items[i + 1..end];
        if kind == Kind::Seek && next.from == -way {
            // The pointer is on a 0 now, and all cells on the way were not.
            let Some(changed) = changed_before(between, way) else {
                continue;
            };
            let back = next.to % way == 0 && next.to / way < -changed;
            if back || next.to == 0 && changed == 0 && fills(between) {
                items[end].0 = Kind::Return;
                if changed == 0 {
                    link_way_before(items, i, end);
                }
            }
        } else if let (Kind::Seek, Kind::Loop, []) = (items[i].0, kind, between)
            && next.to == -way
            && nests[next.index as usize].slides(-way)
        {
            items[i].0 = Kind::Slide;
        }
    }
}

/// After a way there and back, looks for another way back along the search
/// before those two.
fn link_way_before(items: &mut [(Kind, Item)], there: usize, back: usize) {
    let way = items[back].1.from;
    let straight = |&(kind, _): &(Kind, Item)| kind.is_straight();
    let Some(first) = items[..there].iter().rposition(|item| !straight(item)) else {
        return;
    };
    let Some(last) = items[back + 1..].iter().position(|item| !straight(item)) else {
        return;
    };
    let last = back + 1 + last;
    // The cells of that way and the 0 at its end have to stay as they are.
    let clear = |changes: &[(Kind, Item)]| {
        let beyond = |to: i32| to % way != 0 || to / way < 0;
        changes.iter().all(|(_, item)| beyond(item.to))
    };
    let along = |to: i32, way: i32| to % way == 0 && to / way > 0;
    if items[first].0 == Kind::Seek
        && items[first].1.from == -way
        && items[there].0 == Kind::Seek
        && along(items[there].1.to, -way)
        && items[last].0 == Kind::Seek
        && items[last].1.from == way
        && along(items[last].1.to, way)
        && clear(&items[first + 1..there])
        && clear(&items[back + 1..last])
    {
        items[last].0 = Kind::Unwind;
    }
}

/// Finds the search a loop begins with, if the loop changes something at its
/// end and then goes back to where it began. The next round takes the same way.
fn link_rounds(items: &mut [(Kind, Item)], shift: i32) {
    let Some(((Kind::Seek, first), rest)) = items.split_first_mut() else {
        return;
    };
    let way = first.from;
    let Some(back) = rest.iter().position(|&(kind, _)| !kind.is_straight()) else {
        return;
    };
    let returns = rest[back].0 == Kind::Return && rest[back].1.from == -way;
    let after = &rest[back + 1..];
    let clear = |&(kind, item): &(Kind, Item)| {
        kind.is_straight() && (item.to % way != 0 || item.to == shift)
    };
    let Some(changed) = changed_before(&rest[..back], way) else {
        return;
    };
    let filled = changed > 0 || fills(&rest[..back]);
    if returns && filled && after.iter().all(clear) {
        first.plus = changed as u32;
        items[0].0 = Kind::Resume;
    }
}

/// How many of the last cells of a way may have changed, if it's just a few.
fn changed_before(changes: &[(Kind, Item)], way: i32) -> Option<i32> {
    let distances = changes.iter().filter(|(_, item)| item.to % way == 0);
    let changed = distances.map(|(_, item)| -item.to / way).fold(0, i32::max);
    (changed < 8).then_some(changed)
}

/// Whether the changes surely leave something in the current cell, which was 0.
fn fills(changes: &[(Kind, Item)]) -> bool {
    let mut here = changes.iter().filter(|(_, item)| item.to == 0);
    let filled = |&(kind, item): &(Kind, Item)| {
        matches!(kind, Kind::Add | Kind::Set) && item.plus as u8 != 0
    };
    here.next().is_some_and(filled) && here.next().is_none()
}

/// Finds the loops starting at these steps that can run as a nest, inner ones
/// first. That can be all of them, even those that are too much for one routine.
pub(super) fn find(
    program: &Program,
    nests: &mut Vec<Nest>,
    by_start: &mut Starts,
    steps: Range<usize>,
    all: bool,
) {
    let mut b = Builder::default();
    for start in steps.rev() {
        let action = program.steps[start].action;
        if let Action::Open { end, .. } | Action::Divide { end, .. } | Action::Hunt { end, .. } =
            action
        {
            let end = end as usize;
            let mut nest = match Nest::of(&mut b, program, start, end, nests, by_start) {
                Some(nest) => {
                    by_start.set(start, nests.len());
                    nest
                }
                None if all => Nest::long(start, end),
                None => continue,
            };
            nest.id = nests.len();
            if let Action::Divide { division, .. } = action
                && !nest.long
            {
                nest.division = Some(division);
            }
            nests.push(nest);
        }
    }
}

impl Long {
    /// Works out all of a loop once the loops in it have been found.
    pub fn of(program: &Program, nest: &Nest) -> Option<Self> {
        let steps = nest.start + 1..nest.end;
        let mut by_start = Starts::new(steps.clone());
        for step in steps.clone() {
            if let Some(&Step { action, .. }) = program.original(step)
                && let Action::Nest(index) = action
            {
                by_start.set(step, index as usize);
            }
        }
        let mut b = Builder {
            io: true,
            ..Builder::default()
        };
        b.restart(nest.start + 1, None, usize::MAX);
        let at = b.steps(program, steps, &program.nests, &by_start)?;
        let shift = at.checked_add(program.steps[nest.end].by)?;
        b.reach(shift);
        b.flush();
        b.close_window();
        link(&mut b.items, &program.nests);
        Some(Self {
            items: b.items,
            window: b.first,
            shift,
        })
    }
}

impl Nest {
    /// A loop that's too much for one routine.
    fn long(start: usize, end: usize) -> Self {
        Self {
            start,
            end,
            items: [Item::default(); ITEMS],
            kinds: [Kind::None; ITEMS + 1],
            shape: 0,
            window: Window::default(),
            shift: 0,
            once: false,
            search: false,
            depth: 1,
            id: 0,
            bounds: None,
            repeats: true,
            leaves: true,
            long: true,
            division: None,
        }
    }

    fn of(
        b: &mut Builder,
        program: &Program,
        start: usize,
        end: usize,
        nests: &[Self],
        by_start: &Starts,
    ) -> Option<Self> {
        let steps = &program.steps;
        b.restart(start + 1, Some(0), 2 * ITEMS);
        let at = b.steps(program, start + 1..end, nests, by_start)?;
        let shift = at.checked_add(steps[end].by)?;
        b.reach(shift);
        b.flush();
        b.close_window();
        move_along(&mut b.items, shift);
        // Moves with comments in between are still a search.
        let straight = b.first.span == shift.unsigned_abs();
        let straight = b.items.is_empty() && shift != 0 && straight;
        let shift = if straight {
            b.items.push((
                Kind::Seek,
                Item {
                    from: shift,
                    index: start as u32 + 1,
                    window: Window {
                        step: end as u32 + 1,
                        ..Window::default()
                    },
                    ..Item::default()
                },
            ));
            b.base = None;
            0
        } else {
            shift
        };
        if shift == 0 {
            join_ladder(&mut b.items, nests);
        }
        if b.items.len() > ITEMS || leaves_at_once(&b.items) {
            return None;
        }
        link(&mut b.items, nests);
        link_rounds(&mut b.items, shift);
        let search = match *b.items.as_slice() {
            [(Kind::Seek, item)] => {
                let direct = b.first.span == 0 && item.window.span == 0;
                item.to == 0 && shift == 0 && (straight || direct)
            }
            _ => false,
        };
        let once = shift == 0 && b.known.get(0) == Some(&0) && b.window_of.is_none();
        let mut items = [Item::default(); ITEMS];
        let mut kinds = [Kind::None; ITEMS + 1];
        let mut shape = 0;
        for (i, &(kind, item)) in b.items.iter().enumerate() {
            items[i] = item;
            kinds[i] = kind;
            shape |= (kind as u128) << (KIND_BITS * i);
        }
        Some(Self {
            start,
            end,
            items,
            kinds,
            shape,
            window: b.first,
            shift,
            once,
            search,
            depth: b.depth + 1,
            id: 0,
            bounds: b.base.filter(|base| base + shift == 0).map(|_| b.bounds),
            repeats: match b.base {
                None => true,
                Some(base) => base + shift == 0 && !b.counts_down(nests),
            },
            leaves: b.items.iter().any(|&(kind, item)| match kind {
                Kind::Leave => true,
                Kind::Loop => nests[item.index as usize].leaves,
                _ => false,
            }),
            long: false,
            division: None,
        })
    }

    pub fn items(&self) -> impl Iterator<Item = (Kind, Item)> {
        let kinds = self.kinds.iter().take_while(|&&kind| kind != Kind::None);
        kinds.copied().zip(self.items.iter().copied())
    }

    /// The length of its longest window.
    pub fn reach(&self) -> usize {
        let windows = self.items.iter().map(|item| item.window.span);
        windows.fold(self.window.span, u32::max) as usize
    }

    /// The first of the few cells the whole loop can touch, if there are few
    /// enough to remember and the loop is long enough to be worth it.
    pub fn local(&self) -> Option<i32> {
        let (left, right) = self.bounds?;
        let long = self.end - self.start >= 6;
        (long && ((right - left) as usize) < LOCAL_CELLS).then_some(left)
    }

    /// Whether each round takes from its cell what the one before added to it.
    pub fn is_hunt(&self) -> bool {
        let [a, b, ..] = &self.items;
        let ends = [a.to, b.to];
        self.shape == shape("AA")
            && self.shift != 0
            && self.window.left == self.shift.min(0)
            && self.window.span == self.shift.unsigned_abs()
            && (ends == [0, self.shift] || ends == [self.shift, 0])
            && a.plus.wrapping_add(b.plus) == 0
    }

    /// How far each round of such a loop moves, and what it adds to its cell.
    pub fn hunt(&self) -> Option<(i32, u32)> {
        let [a, b, ..] = &self.items;
        let plus = if a.to == 0 { a.plus } else { b.plus };
        self.is_hunt().then_some((self.shift, plus))
    }

    /// Whether the loop only searches and adds, so that its rounds may be all
    /// the same.
    pub fn retraces(&self) -> bool {
        let searches = self.items().filter(|(kind, _)| kind.searches()).count();
        let additions = self.items().filter(|&(kind, _)| kind == Kind::Add).count();
        searches > 1 && additions > 1 && searches + additions == self.items().count()
    }

    /// Whether all rounds do the same once one of them has ended where it began.
    /// That's so if the loop only searches and adds, and never changes a cell
    /// that one of its searches looks at.
    pub fn lap(&self) -> Option<Lap> {
        if !self.retraces() {
            return None;
        }
        let searches = self.items().filter(|(kind, _)| kind.searches());
        let searches: Vec<_> = searches.map(|(_, item)| (item.to, item.from)).collect();
        // From where one search has ended to where another one has. The start of
        // the round counts as the first of them, and comes after the last one.
        let between = |from: usize, to: usize| {
            let (mut distance, mut at) = (Distance::default(), from);
            while at != to {
                if let Some(&(to, by)) = searches.get(at) {
                    distance.search(to, by);
                    at += 1;
                } else {
                    distance.cells += self.shift;
                    at = 0;
                }
            }
            distance
        };
        let mut lap = Lap::default();
        let mut ended = 0;
        for (i, (kind, item)) in self.items().enumerate() {
            if kind != Kind::Add {
                ended += 1;
                continue;
            }
            for (search, &(to, by)) in searches.iter().enumerate() {
                let after = between(search + 1, ended).and(item.to);
                let before = between(ended, search).and(to - item.to);
                if !after.avoids(by) && !before.avoids(by) {
                    return None;
                }
            }
            let (before, after) = (
                between(0, ended).and(item.to),
                between(ended, 0).and(-item.to),
            );
            if before.is_zero() || after.is_zero() {
                lap.own |= 1 << i;
                lap.step = lap.step.wrapping_add(item.plus);
            } else if !before.is_some() && !after.is_some() {
                lap.maybe |= 1 << i;
            }
        }
        (lap.step % 2 == 1).then_some(lap)
    }

    /// If the loop moves along the tape and leaves something in each cell that
    /// it tested, how far each round moves.
    fn way(&self) -> Option<i32> {
        let way = self.shift;
        if way == 0 {
            return None;
        }
        let tested = |cell: i32| cell % way == 0;
        let keeps = |(kind, item): (Kind, Item)| match kind {
            Kind::Set if item.to == 0 => item.plus as u8 != 0,
            Kind::Add | Kind::Set | Kind::Mix | Kind::Copy => !tested(item.to),
            Kind::Carry | Kind::Pull => !tested(item.from),
            _ => false,
        };
        self.items().all(keeps).then_some(way)
    }

    /// Whether the loop only moves a value from each round to the one before.
    fn slides(&self, way: i32) -> bool {
        self.shape == shape("P") && self.shift == way
    }

    /// The cells that a loop changes besides its own, if each round counts that
    /// one down and does the same sums with the others.
    pub fn counted(&self) -> Option<Vec<i32>> {
        let mut cells = Vec::new();
        let mut counts = 0;
        for (kind, item) in self.items() {
            let reads = matches!(kind, Kind::Mix | Kind::Copy);
            let counter = (kind, item.to, item.plus) == (Kind::Add, 0, u32::MAX);
            counts += usize::from(counter);
            if !(reads || matches!(kind, Kind::Add | Kind::Set))
                || (item.to == 0 && !counter)
                || (reads && item.from == 0)
            {
                return None;
            }
            for cell in [Some(item.to), reads.then_some(item.from)]
                .into_iter()
                .flatten()
            {
                if cell != 0 && !cells.contains(&cell) {
                    cells.push(cell);
                }
            }
        }
        let few = (1..=COUNTED).contains(&cells.len());
        (self.shift == 0 && counts == 1 && few).then_some(cells)
    }

    /// Whether this is a condition around a few changes, not really a loop.
    fn is_condition(&self) -> bool {
        self.once
            && self.items().count() <= 4
            && self
                .items()
                .all(|(kind, _)| matches!(kind, Kind::Add | Kind::Set | Kind::Mix | Kind::Copy))
    }
}

/// A loop whose rounds all do the same once one of them has ended where it began.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Lap {
    /// What each round adds to the loop's own cell. That's an odd number.
    pub step: u32,
    /// The items that do so, as bits, and those that only do so if a search has
    /// ended at a certain cell.
    pub own: u32,
    pub maybe: u32,
}

/// How far apart two places are, if there may be searches between them: some
/// cells, and any number of times what each of the searches moves at once.
#[derive(Clone, Copy, Debug, Default)]
struct Distance {
    cells: i32,
    /// Whether any search goes to the left, and to the right.
    left: bool,
    right: bool,
    /// The largest number that divides how far each of them moves. 0 if there
    /// are none.
    stride: u32,
}

impl Distance {
    fn and(self, cells: i32) -> Self {
        Self {
            cells: self.cells + cells,
            ..self
        }
    }

    fn search(&mut self, to: i32, by: i32) {
        self.cells += to;
        self.left |= by < 0;
        self.right |= by > 0;
        self.stride = divisor(self.stride, by.unsigned_abs());
    }

    fn is_zero(self) -> bool {
        self.stride == 0 && self.cells == 0
    }

    /// Whether it surely isn't 0.
    fn is_some(self) -> bool {
        self.cells > 0 && !self.left
            || self.cells < 0 && !self.right
            || !self.cells.unsigned_abs().is_multiple_of(self.stride)
    }

    /// Whether a search that goes this way from the second place to somewhere
    /// surely doesn't meet the first one.
    fn avoids(self, by: i32) -> bool {
        let leads = if by < 0 {
            self.cells < 0 && !self.right
        } else {
            self.cells > 0 && !self.left
        };
        let stride = divisor(self.stride, by.unsigned_abs());
        leads || !self.cells.unsigned_abs().is_multiple_of(stride)
    }
}

/// The largest number that divides both.
fn divisor(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { divisor(b, a % b) }
}

/// Steps between two brackets, or between input and output, that can run as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    pub start: usize,
    pub end: usize,
    /// What the first step was before it became the start of a block.
    pub first: Step,
    /// The kinds of its items, and a last one that's `None`.
    pub kinds: Vec<Kind>,
    pub items: Vec<Item>,
    pub window: Window,
    /// How far it moves the pointer.
    pub shift: i32,
    /// The length of its longest window.
    pub reach: usize,
}

impl Block {
    pub fn of(
        program: &Program,
        steps: Range<usize>,
        nests: &[Nest],
        by_start: &Starts,
    ) -> Option<Self> {
        let mut b = Builder::default();
        b.restart(steps.start, None, usize::MAX);
        let shift = b.steps(program, steps.clone(), nests, by_start)?;
        b.flush();
        b.close_window();
        link(&mut b.items, nests);
        let (mut kinds, items): (Vec<_>, Vec<_>) = b.items.into_iter().unzip();
        kinds.push(Kind::None);
        let windows = items.iter().map(|item: &Item| item.window.span);
        let reach = windows.fold(b.first.span, u32::max) as usize;
        Some(Self {
            start: steps.start,
            end: steps.end,
            first: program.steps[steps.start],
            kinds,
            items,
            window: b.first,
            shift,
            reach,
        })
    }
}

/// The number for a shape written as the letters of its kinds.
pub(crate) const fn shape(letters: &str) -> u128 {
    let letters = letters.as_bytes();
    let (mut shape, mut i, mut n) = (0, 0, 0);
    while i < letters.len() {
        let kind = Kind::of(letters[i]) as u128;
        if kind != 0 {
            shape |= kind << (KIND_BITS * n);
            n += 1;
        }
        i += 1;
    }
    shape
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nests(source: &str) -> Vec<Nest> {
        let mut program = Program::parse(source.as_bytes()).unwrap();
        program.work_out();
        program.nests
    }

    /// The nest of the program's last loop to end.
    fn nest(source: &str) -> Nest {
        let nests = nests(source);
        nests.into_iter().max_by_key(|nest| nest.end).unwrap()
    }

    #[test]
    fn loops_become_the_changes_they_make() {
        for (source, letters) in [
            // Additions, clears and copies, whatever the order they come in.
            ("[->+>]", "AA"),
            ("[[-]>+<]", "ZA"),
            ("[+>[-]+++<<-->>]", "AAZ"),
            ("[>[-]>[-]<<[->+>+<<]>]", "CCZ"),
            // Values that move along with the pointer.
            ("[[->+<]>]", "J"),
            ("[>[->>+<<]<<<]", "P"),
            ("[->[->>+<<]>]", "KA"),
            // Searches, and the ways back.
            ("[->[>]<]", "AS"),
            ("[-<[<]+[>]>]", "ASZU"),
            ("[->>[>>]>>[>>]+[<<]<<[<<]]", "ASSZUY"),
            ("[[>]+[<]>-]", "WZUA"),
            // Loops inside, and those that can't run in one go.
            ("[-[->[>]<]>]", "AL"),
            ("[-[.]]", "AX"),
        ] {
            let nest = nests(source).pop();
            let found: Vec<_> = nest.unwrap().items().map(|(kind, _)| kind).collect();
            let expected: Vec<_> = letters.bytes().map(Kind::of).collect();
            assert_eq!(found, expected, "{source}");
        }
    }

    #[test]
    fn digits_counted_level_by_level_make_a_ladder() {
        let nest = nest("[->+<[->+<[->+<[->+<[-[>]]]]]]");
        assert_eq!(nest.kinds[..2], [Kind::Rungs, Kind::Down]);
        assert_eq!(nest.items[1].plus, 4);
    }

    #[test]
    fn only_a_plain_search_for_its_own_value_is_a_hunt() {
        assert!(nest("[->+]").is_hunt());
        assert!(nest("[-<+]").is_hunt());
        assert!(!nest("[->++]").is_hunt());
        assert!(!nest("[->>+<]").is_hunt());
        // It also touches the cell before.
        assert!(!nest("[-<+<>]").is_hunt());
    }

    #[test]
    fn rounds_are_only_the_same_if_no_search_looks_at_a_cell_that_changes() {
        let lap = |source| nest(source).lap().map(|lap| (lap.step, lap.own, lap.maybe));
        // Out along one row, and back along the same one or another.
        assert_eq!(lap("[->>[>]>+<<[<]<]"), Some((u32::MAX, 0b0001, 0)));
        assert_eq!(lap("[>>>>[>>>]>+<<<<[<<<]<+++]"), Some((3, 0b1000, 0)));
        // If the search ends right away, the addition is to the loop's own cell.
        assert_eq!(
            lap("[>>[>>>]<<+<[<<<]>-]"),
            Some((u32::MAX, 0b1000, 0b0010))
        );
        for source in [
            // The next search goes one cell further, or less far.
            "[->>[>]+<[<]<]",
            "[->>[>]<-<[<]<]",
            // It's never clear how often it goes around.
            "[-->>[>]>+<<[<]<]",
            // It does more than that.
            "[->>[>]>[-]<<[<]<]",
        ] {
            assert_eq!(lap(source), None, "{source}");
        }
    }

    #[test]
    fn a_way_back_is_only_known_while_its_cells_stay_as_they_were() {
        let kinds = |source| nest(source).kinds;
        for source in ["[-[>]+[<]]", "[->[>]>+<<[<]]"] {
            assert!(kinds(source).contains(&Kind::Return), "{source}");
        }
        for source in ["[-[>]<[-]>+[<]]", "[-[>][<]]", "[-[>]+[<<]]"] {
            assert!(!kinds(source).contains(&Kind::Return), "{source}");
        }
    }

    /// Such a loop has no routine, so nothing would run it if this failed.
    #[test]
    fn a_loop_of_any_length_can_be_worked_out() {
        for name in ["collatz", "dbfi", "isort", "rot13", "sierpinski", "wc"] {
            let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/programs/cristofani");
            let source = std::fs::read(format!("{folder}/{name}.b")).unwrap();
            let mut program = Program::parse(&source).unwrap();
            let mut long = 0;
            let mut step = 0;
            while step < program.steps.len() {
                if let Action::Open { end, .. } = program.steps[step].action {
                    program.work_out_loop(step, end as usize, false);
                    step = end as usize;
                }
                step += 1;
            }
            for nest in program.nests.iter().filter(|nest| nest.long) {
                assert!(Long::of(&program, nest).is_some(), "{name}: {}", nest.start);
                long += 1;
            }
            assert!(long > 0, "{name}");
        }
    }

    #[test]
    fn a_loop_is_watched_unless_it_surely_gets_somewhere() {
        assert!(nest("[-->+<]").repeats);
        for source in ["[->[->+>+<<]<]", "[>[->+>+<<]>]", "[.[-->+<]]"] {
            assert!(!nest(source).repeats, "{source}");
        }
    }
}
