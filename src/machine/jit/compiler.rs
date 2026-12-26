//! Turns a loop and the loops in it into machine code.
//!
//! While it writes the code, the compiler keeps track of which cells are in
//! registers and which of them hold a number it knows. A cell only goes back
//! to the tape when the pointer moves somewhere unknown, or when the code
//! leaves. That works because most loops come back to where they began, so
//! the compiler knows how far away each cell is.

use std::cmp::Reverse;
use std::rc::Rc;

use super::MARGIN;
use super::arch::{Assembler, Jump, Register};
use crate::program::nest::{self, Item, Kind, Long, Window};
use crate::program::{Action, Division, Program};

type Items = [(Kind, Item)];

/// How to run a loop inside the one that's compiled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Way {
    /// It has never run, so the code leaves if it has to after all.
    Leave,
    /// The engine has something better for it than compiled code.
    Call,
    Compile,
    /// The same, but it rarely runs, so its code is out of the way of the rest.
    Aside,
}

impl Way {
    fn compiles(self) -> bool {
        matches!(self, Self::Compile | Self::Aside)
    }
}

/// The functions that compiled code calls.
#[derive(Clone, Copy)]
pub struct Functions {
    /// Goes on with a search.
    pub far: usize,
    /// Hands over to the steps.
    pub leave: usize,
    /// Runs another loop.
    pub run: usize,
    /// Runs a loop that divides.
    pub divide: usize,
    /// Prints a byte when there's no room for it.
    pub print: usize,
    /// Reads a byte when none is waiting.
    pub read: usize,
    pub round: usize,
    /// Where the ones that are waiting are, for [`Assembler::take`].
    pub input: [usize; 2],
}

/// How the steps go on when compiled code leaves.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Exit {
    /// How many cells to the left of the pointer they begin, and with which
    /// step.
    pub back: i32,
    pub step: u32,
    /// The search right before that, if there was one.
    pub search: Option<Search>,
    /// The loop that had never run before, if it's because of one.
    pub new: Option<u32>,
}

impl Exit {
    /// The steps go on right here, with this one.
    fn at(step: u32) -> Self {
        Self {
            back: 0,
            step,
            search: None,
            new: None,
        }
    }
}

/// A search that may have gone past the end of the tape.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Search {
    pub by: i32,
    /// What it added to each cell.
    pub plus: u32,
    pub back: i32,
    pub step: u32,
}

/// What the compiler knows about the value of a cell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Value {
    Known(u32),
    /// A register and a number that has to be added.
    Held(Register, u32),
}
use Value::{Held, Known};

/// A cell whose value the compiler knows or has in a register.
#[derive(Clone, Copy, Debug)]
struct Cached {
    /// The distance from the pointer's register.
    at: i32,
    value: Value,
    /// Whether the tape still has an older value.
    dirty: bool,
    /// Whether code further on expects it where it is.
    fixed: bool,
    /// When it was used last.
    used: u32,
}

/// What the compiler knows about the value in a register.
#[derive(Clone, Copy, Debug, Default)]
struct Facts {
    /// The bits above the size of a cell are 0.
    trimmed: bool,
    /// The others aren't all 0.
    nonzero: bool,
}

/// What a loop does with one of its cells in a round.
#[derive(Clone, Copy, Debug)]
struct Use {
    at: i32,
    /// About how often it's used.
    weight: u32,
    writes: u32,
    /// Whether the only change is that it's counted down by 1.
    counted: bool,
    /// Its value at the end of the round, if that's always the same.
    end: Option<u32>,
}

/// What some items do with the cells around the pointer.
#[derive(Clone, Debug, Default)]
struct Uses {
    /// The cells in order.
    cells: Vec<Use>,
    bounds: Bounds,
}

/// The distances to the first and last of some cells.
type Bounds = (i32, i32);

/// What a loop does, before any code is written.
struct Info {
    items: Vec<(Kind, Item)>,
    way: Way,
    /// What a whole round does. Nothing if it moves the pointer to a place that
    /// isn't known in advance.
    uses: Option<Uses>,
    /// How far a round moves the pointer altogether, if that's known, and how
    /// far after its last item.
    total: i32,
    shift: i32,
    window: Window,
    /// The loop's first step.
    start: u32,
    /// How many items it has, with those of the loops in it.
    size: usize,
    /// Whether all rounds are the same once one ends where it began.
    lap: Option<nest::Lap>,
}

impl Info {
    /// What the loop does if it ends where it began.
    fn stays(&self) -> Option<&Uses> {
        self.uses.as_ref().filter(|_| self.total == 0)
    }
}

/// How many registers have to be free for the code between two loops.
const SPARE: usize = 5;
/// How many cells a search looks at itself before it calls a function.
const NEAR: usize = 6;
/// How many items the code for one loop can have. The loops in it that don't
/// fit are called instead.
const LARGEST: usize = 4096;
/// How many cells to keep track of at the same time.
const MOST: usize = 48;
/// How many rounds an inner loop is supposed to run each time.
const ROUNDS: u32 = 8;

/// Code that leaves: a jump to it, how the steps go on, and what has to be done
/// before.
struct Leaving {
    jump: Jump,
    exit: Exit,
    cells: Vec<(i32, Value)>,
    slide: Option<Slide>,
}

/// A search that moves values along, each to the next cell of its kind.
#[derive(Clone, Copy)]
struct Slide {
    by: i32,
    /// The distance to the first of these cells.
    from: i32,
    /// Where it began.
    start: Register,
    /// The value on its way to the next cell.
    held: Register,
    spare: Register,
}

/// A long search.
struct Far {
    jump: Jump,
    by: i32,
    /// How far to move the pointer before and after it.
    before: i32,
    after: i32,
    /// Where the code goes on.
    back: usize,
}

/// A loop like `[->+]` that doesn't end within a few cells.
struct Hunt {
    jump: Jump,
    nest: u32,
    /// What it has added to its first cell, and where that is.
    plus: u32,
    start: i32,
    /// How far to move the pointer afterwards.
    after: i32,
    /// Where the code goes on.
    back: usize,
}

/// The rest of a loop's rounds, which all take the same way.
struct Lap {
    /// Taken if a round has ended where it began.
    jump: Jump,
    before: State,
    step: u32,
    changes: Vec<Change>,
    /// Where the code goes on, and where it does if there's another round after
    /// all.
    back: usize,
    next: usize,
}

/// An addition at a place that's in a register.
#[derive(Clone, Copy)]
struct Change {
    place: Register,
    plus: u32,
    /// Whether that may be the loop's own cell.
    maybe: bool,
}

/// What the compiler collects for a [`Lap`] while it writes a round.
struct Trace {
    lap: nest::Lap,
    /// Where the round began.
    began: Register,
    changes: Vec<Change>,
}

/// Prints a byte when there's no room for it.
struct Printing {
    jump: Jump,
    value: Value,
    /// Where the code goes on.
    back: usize,
}

/// Reads a byte when none is waiting.
struct Reading {
    jump: Jump,
    /// The cell, its value if that isn't on the tape, and where the next one has
    /// to be.
    at: i32,
    before: Option<Value>,
    to: Register,
    back: usize,
}

/// What the compiler knows at some point of the code.
#[derive(Clone)]
struct State {
    cells: Vec<Cached>,
    users: [u8; Register::COUNT],
    facts: [Facts; Register::COUNT],
    at: i32,
    bounds: Bounds,
    began: Option<Register>,
    again: Option<(Register, Register)>,
    shift: i32,
}

/// A loop that rarely runs.
struct Aside {
    /// Taken if it has to run after all.
    jump: Jump,
    item: Item,
    /// What follows it.
    rest: Vec<(Kind, Item)>,
    before: State,
    /// How everything has to be where the code goes on.
    after: State,
    back: usize,
}

/// Says how to run a loop, and gets the loop around it if that's compiled too.
type Choice<'a> = &'a dyn Fn(usize, Option<usize>) -> Way;

pub struct Compiler<'a> {
    program: &'a Program<'a>,
    way: Choice<'a>,
    functions: Functions,
    code: Assembler<'a>,
    /// All bits of a cell.
    mask: u32,
    infos: Vec<Option<Rc<Info>>>,
    cells: Vec<Cached>,
    /// How many of these cells need each register. One that remembers a place on
    /// the tape is needed once.
    users: [u8; Register::COUNT],
    facts: [Facts; Register::COUNT],
    /// Where the program's pointer is, as seen from its register.
    at: i32,
    /// The cells that surely are on the tape. If nothing is known about an end,
    /// it's as far away as it can be on the other side.
    bounds: Bounds,
    /// Where the last way along the tape began, if the next one goes back.
    began: Option<Register>,
    /// The same for the first way of a loop's round, and from where the next
    /// round can go on if it takes the same way.
    again: Option<(Register, Register)>,
    /// How far the round of the innermost loop that wanders moves the pointer
    /// after its last item.
    shift: i32,
    time: u32,
    /// The additions of a round that may be the last one that has to be run.
    trace: Option<Trace>,
    asides: Vec<Aside>,
    laps: Vec<Lap>,
    leaving: Vec<Leaving>,
    far: Vec<Far>,
    hunts: Vec<Hunt>,
    /// Jumps to the end from where another function has already left.
    left: Vec<Jump>,
    printing: Vec<Printing>,
    reading: Vec<Reading>,
    /// Calls that keep all registers.
    calls: Vec<Jump>,
}

impl<'a> Compiler<'a> {
    pub fn new(
        program: &'a Program,
        way: Choice<'a>,
        functions: Functions,
        scale: u32,
        room: &'a mut [u32],
    ) -> Self {
        Self {
            program,
            way,
            functions,
            code: Assembler::new(scale, room),
            mask: u32::MAX >> (32 - (8 << scale)),
            infos: (0..program.nests.len()).map(|_| None).collect(),
            cells: Vec::new(),
            users: [0; Register::COUNT],
            facts: [Facts::default(); Register::COUNT],
            at: 0,
            bounds: (0, 0),
            began: None,
            again: None,
            shift: 0,
            time: 0,
            trace: None,
            asides: Vec::new(),
            laps: Vec::new(),
            leaving: Vec::new(),
            far: Vec::new(),
            hunts: Vec::new(),
            left: Vec::new(),
            printing: Vec::new(),
            reading: Vec::new(),
            calls: Vec::new(),
        }
    }

    /// Compiles a loop that starts at a cell that isn't 0. The numbers of its
    /// exits begin with the one given. Returns how many instructions it takes.
    pub fn compile(mut self, nest: usize, exits: usize) -> Option<(usize, Vec<Exit>)> {
        let info = self.look_into(nest, None);
        self.code.enter();
        if let Some(uses) = info.stays() {
            self.check(uses.bounds, Exit::at(info.window.step));
            self.stay(&info.items, uses, 0, true, true);
            self.flush();
        } else {
            self.wander(&info);
        }
        self.code.finish();
        let exits = self.finish(exits);
        Some((self.code.count()?, exits))
    }

    /// Writes the code that rarely runs: some loops, long searches and exits.
    fn finish(&mut self, first: usize) -> Vec<Exit> {
        while let Some(aside) = self.asides.pop() {
            self.run_aside(aside);
        }
        for lap in std::mem::take(&mut self.laps) {
            self.run_lap(lap);
        }
        for far in std::mem::take(&mut self.far) {
            self.code.land(far.jump);
            self.code.travel(far.before);
            self.code.call_to_travel(self.functions.far, far.by, 0, 0);
            self.code.travel(far.after);
            let jump = self.code.jump();
            self.code.land_at(jump, far.back);
        }
        for hunt in std::mem::take(&mut self.hunts) {
            self.code.land(hunt.jump);
            // The engine starts from the beginning.
            let first = Register::new(0);
            self.code.load(first, hunt.start);
            self.code
                .store_sum(first, hunt.plus.wrapping_neg(), hunt.start);
            self.code.travel(hunt.start);
            self.hand_over(hunt.nest);
            self.code.travel(hunt.after);
            let jump = self.code.jump();
            self.code.land_at(jump, hunt.back);
        }
        for Printing { jump, value, back } in std::mem::take(&mut self.printing) {
            self.code.land(jump);
            self.pass(value);
            self.call(self.functions.print);
            let jump = self.code.jump();
            self.code.land_at(jump, back);
        }
        for reading in std::mem::take(&mut self.reading) {
            self.code.land(reading.jump);
            match reading.before {
                Some(value) => self.pass(value),
                None => {
                    self.code.load(reading.to, reading.at);
                    self.code.pass_sum(reading.to, 0);
                }
            }
            self.call(self.functions.read);
            self.code.receive(reading.to);
            let jump = self.code.jump();
            self.code.land_at(jump, reading.back);
        }
        if !self.calls.is_empty() {
            for call in std::mem::take(&mut self.calls) {
                self.code.land(call);
            }
            self.code.keep_registers();
        }
        let mut exits: Vec<Exit> = Vec::new();
        let mut together = Vec::new();
        for leaving in std::mem::take(&mut self.leaving) {
            let Leaving {
                jump,
                exit,
                cells,
                slide,
            } = leaving;
            self.code.land(jump);
            if let Some(slide) = slide {
                self.slide_back(slide);
            }
            for (at, value) in cells {
                self.store(value, at);
            }
            if exits.last() != Some(&exit) {
                exits.push(exit);
            }
            self.code.pass_number((first + exits.len() - 1) as u32);
            together.push(self.code.jump());
        }
        if !together.is_empty() {
            for jump in together {
                self.code.land(jump);
            }
            self.code.call_with_number(self.functions.leave);
        }
        for jump in std::mem::take(&mut self.left) {
            self.code.land(jump);
        }
        self.code.exit();
        exits
    }
}

/// What a loop does, before any code is written.
impl Compiler<'_> {
    fn inspect(&mut self, index: usize) -> Rc<Info> {
        match &self.infos[index] {
            Some(info) => Rc::clone(info),
            None => unreachable!("the loop around it comes first"),
        }
    }

    /// Finds out what a loop does, and the loops in it.
    fn look_into(&mut self, index: usize, outer: Option<usize>) -> Rc<Info> {
        let nest = &self.program.nests[index];
        let mut info = Info {
            items: Vec::new(),
            way: (self.way)(index, outer),
            uses: None,
            total: 0,
            shift: nest.shift,
            window: nest.window,
            start: nest.start as u32,
            size: 1,
            lap: nest.lap(),
        };
        if let Some(division) = nest.division {
            let item = Item {
                index: index as u32,
                ..Item::default()
            };
            info.items = vec![(Kind::Divide, item)];
            info.uses = Some(Uses::of(division));
        } else if info.way.compiles() {
            let mut items = Vec::new();
            if nest.long {
                let long = Long::of(self.program, nest).unwrap_or_else(|| {
                    self.code.failed = true;
                    Long::default()
                });
                (items, info.window, info.shift) = (long.items, long.window, long.shift);
            } else {
                items.extend(nest.items());
            }
            for (kind, item) in items {
                let (kind, item) = self.whole(kind, item);
                // The registers take care of what's carried from round to round.
                if matches!(kind, Kind::Count | Kind::Carry | Kind::Pull) {
                    let mix = Item { times: 1, ..item };
                    let set = Item {
                        to: item.from,
                        plus: 0,
                        ..item
                    };
                    info.items.extend([(Kind::Mix, mix), (Kind::Set, set)]);
                } else {
                    info.items.push((kind, item));
                }
                if kind == Kind::Loop {
                    info.size += self.look_into(item.index as usize, Some(index)).size;
                }
            }
            info.size += info.items.len();
            if info.size > LARGEST {
                (info.way, info.size) = (Way::Call, 1);
            }
        }
        if info.way.compiles() && info.uses.is_none() {
            let (mut uses, count, at) = self.survey(&info.items);
            if count == info.items.len() {
                info.total = at + info.shift;
                uses.read(info.total);
                uses.reach(0, bounds(info.window));
                info.uses = Some(uses);
            }
        }
        let info = Rc::new(info);
        self.infos[index] = Some(Rc::clone(&info));
        info
    }

    /// Loops that only the steps could run so far can be part of the code.
    fn whole(&self, kind: Kind, item: Item) -> (Kind, Item) {
        if kind == Kind::Leave
            && let Some(step) = self.program.original(item.index as usize)
            && let Action::Nest(index) = step.action
        {
            return (Kind::Loop, Item { index, ..item });
        }
        (kind, item)
    }

    /// Finds out what items do with the cells around the pointer, up to one that
    /// moves it to a place that isn't known in advance. Also returns how many
    /// items that are and where they leave the pointer.
    fn survey(&mut self, items: &Items) -> (Uses, usize, i32) {
        let mut uses = Uses::default();
        let (mut i, mut at) = (0, 0);
        while let Some(&(kind, item)) = items.get(i) {
            let (to, from) = (at + item.to, at + item.from);
            match kind {
                Kind::Add => {
                    let cell = uses.write(to);
                    cell.counted = cell.writes == 1 && item.plus & self.mask == self.mask;
                    cell.end = cell.end.map(|end| end.wrapping_add(item.plus) & self.mask);
                }
                Kind::Set => uses.write(to).end = Some(item.plus & self.mask),
                Kind::Mix | Kind::Copy => {
                    let source = uses.read(from).end;
                    let more = source.map(|n| n.wrapping_mul(item.times).wrapping_add(item.plus));
                    let cell = uses.write(to);
                    let before = if kind == Kind::Copy {
                        Some(0)
                    } else {
                        cell.end
                    };
                    let sum = before.zip(more).map(|(a, b)| a.wrapping_add(b));
                    cell.end = sum.map(|sum| sum & self.mask);
                }
                Kind::If => {
                    let inside = condition(&items[i + 1..]);
                    let (inner, ..) = self.survey(inside);
                    uses.read(to);
                    uses.include(&inner, at, 1, to);
                    i += inside.len() + 1;
                }
                Kind::Rungs => {
                    uses.read(at);
                    uses.write(to).end = None;
                }
                Kind::Down => uses.write(at).end = None,
                Kind::Output => drop(uses.read(to)),
                Kind::Input => uses.write(to).end = None,
                Kind::Loop | Kind::Leave => {
                    uses.read(to);
                    if kind == Kind::Loop {
                        let info = self.inspect(item.index as usize);
                        if info.way != Way::Leave {
                            let Some(inner) = info.stays() else { break };
                            uses.include(inner, to, ROUNDS, to);
                            uses.reach(to, inner.bounds);
                        }
                    }
                    at = to;
                    uses.read(at).end = Some(0);
                    uses.reach(at, bounds(item.window));
                }
                _ => {
                    uses.read(to);
                    break;
                }
            }
            i += 1;
        }
        (uses, i, at)
    }

    /// Whether an item moves the pointer to a place that isn't known in advance.
    fn wanders(&mut self, (kind, item): (Kind, Item)) -> bool {
        if kind == Kind::Loop {
            let info = self.inspect(item.index as usize);
            return info.way != Way::Leave && info.stays().is_none();
        }
        kind.searches() || kind == Kind::SeekAdd
    }

    /// The cells that have to be on the tape for some items, up to the next one
    /// that wanders. The window is that of the first items.
    fn reach(&mut self, items: &Items, window: Window) -> Bounds {
        let mut uses = Uses {
            bounds: bounds(window),
            ..Uses::default()
        };
        let mut at = 0;
        for &(kind, item) in items {
            if self.wanders((kind, item)) {
                break;
            }
            if !matches!(kind, Kind::Loop | Kind::Leave) {
                continue;
            }
            at += item.to;
            uses.reach(at, bounds(item.window));
            if kind == Kind::Loop
                && let Some(inner) = self.inspect(item.index as usize).stays()
            {
                uses.reach(at, inner.bounds);
            }
        }
        uses.bounds
    }
}

fn bounds(window: Window) -> Bounds {
    (window.left, window.left + window.span as i32)
}

/// The items of the condition that these are the rest of.
fn condition(items: &Items) -> &Items {
    let end = items.iter().position(|&(kind, _)| kind == Kind::Fi);
    &items[..end.unwrap_or(items.len())]
}

/// Whether the next search goes back the way that ends before these items.
fn goes_back(items: &Items) -> bool {
    let next = items.iter().find(|(kind, _)| !kind.is_straight());
    next.is_some_and(|&(kind, _)| kind == Kind::Return)
}

impl Uses {
    /// What a loop that divides does all at once.
    fn of(division: Division) -> Self {
        let mut uses = Self::default();
        let last = division.reach() as i32;
        uses.reach(0, (0, last));
        for at in 1..=last - 2 {
            uses.write(at);
        }
        uses.read(last - 1);
        uses.read(last);
        uses.write(0).end = Some(0);
        uses
    }

    fn reach(&mut self, at: i32, (left, right): Bounds) {
        self.bounds.0 = self.bounds.0.min(at + left);
        self.bounds.1 = self.bounds.1.max(at + right);
    }

    fn get(&self, at: i32) -> Option<&Use> {
        let i = self.cells.binary_search_by_key(&at, |cell| cell.at).ok()?;
        Some(&self.cells[i])
    }

    fn writes(&self, at: i32) -> bool {
        self.get(at).is_some_and(|cell| cell.writes > 0)
    }

    fn cell(&mut self, at: i32, weight: u32) -> &mut Use {
        let i = self.cells.binary_search_by_key(&at, |cell| cell.at);
        let i = i.unwrap_or_else(|i| {
            let cell = Use {
                at,
                weight: 0,
                writes: 0,
                counted: false,
                end: None,
            };
            self.cells.insert(i, cell);
            i
        });
        let cell = &mut self.cells[i];
        cell.weight = cell.weight.saturating_add(weight);
        cell
    }

    fn read(&mut self, at: i32) -> &mut Use {
        self.cell(at, 1)
    }

    fn write(&mut self, at: i32) -> &mut Use {
        let cell = self.cell(at, 1);
        cell.writes += 1;
        cell.counted = false;
        cell
    }

    /// Adds what a loop or condition does some cells further on. It may not run
    /// at all, but only if the cell at `tested` is 0.
    fn include(&mut self, inner: &Self, by: i32, rounds: u32, tested: i32) {
        for inner in &inner.cells {
            let at = by + inner.at;
            let cell = self.cell(at, inner.weight.saturating_mul(rounds));
            if inner.writes == 0 {
                continue;
            }
            cell.counted = cell.writes == 0 && rounds == 1 && inner.counted;
            cell.writes += inner.writes;
            let before = if at == tested { Some(0) } else { cell.end };
            cell.end = before.filter(|_| inner.end == before);
        }
    }
}

/// Which cells are in registers.
impl Compiler<'_> {
    fn find(&self, at: i32) -> Option<usize> {
        self.cells.iter().position(|cell| cell.at == at)
    }

    fn known(&self, at: i32) -> Option<u32> {
        match self.cells[self.find(at)?].value {
            Known(number) => Some(number),
            Held(..) => None,
        }
    }

    /// Whether a cell is 0, if that's known.
    fn is_zero(&self, at: i32) -> Option<bool> {
        match self.cells[self.find(at)?].value {
            Known(number) => Some(number == 0),
            Held(register, 0) if self.facts[register.index()].nonzero => Some(false),
            Held(..) => None,
        }
    }

    fn need(&mut self, value: Value) {
        if let Held(register, _) = value {
            self.users[register.index()] += 1;
        }
    }

    fn release(&mut self, value: Value) {
        if let Held(register, _) = value {
            self.users[register.index()] -= 1;
        }
    }

    /// Notes the value of a cell.
    fn note(&mut self, at: i32, value: Value, dirty: bool) {
        let value = match value {
            Known(number) => Known(number & self.mask),
            Held(register, plus) => Held(register, plus & self.mask),
        };
        self.time += 1;
        self.need(value);
        if let Some(i) = self.find(at) {
            self.release(self.cells[i].value);
            let cell = &mut self.cells[i];
            (cell.value, cell.dirty, cell.used) = (value, dirty, self.time);
        } else {
            self.cells.push(Cached {
                at,
                value,
                dirty,
                fixed: false,
                used: self.time,
            });
        }
    }

    /// Changes the value of a cell.
    fn put(&mut self, at: i32, value: Value) {
        self.note(at, value, true);
    }

    fn drop(&mut self, i: usize) {
        self.release(self.cells[i].value);
        self.cells.swap_remove(i);
    }

    fn store(&mut self, value: Value, at: i32) {
        match value {
            Known(number) => self.code.store_number(number, at),
            Held(register, 0) => self.code.store(register, at),
            Held(register, plus) => self.code.store_sum(register, plus, at),
        }
    }

    /// Brings the tape up to date for a cell.
    fn save(&mut self, i: usize) {
        let Cached {
            at, value, dirty, ..
        } = self.cells[i];
        if !dirty {
            return;
        }
        if let Held(register, plus) = value
            && plus != 0
            && self.users[register.index()] == 1
        {
            // The sum may be needed again.
            self.bring(register, value);
            self.cells[i].value = Held(register, 0);
        }
        self.store(self.cells[i].value, at);
        self.cells[i].dirty = false;
    }

    /// Brings the tape up to date.
    fn flush(&mut self) {
        for i in 0..self.cells.len() {
            self.save(i);
        }
    }

    /// The cells that aren't up to date on the tape.
    fn unsaved(&self) -> Vec<(i32, Value)> {
        let dirty = self.cells.iter().filter(|cell| cell.dirty);
        dirty.map(|cell| (cell.at, cell.value)).collect()
    }

    /// Forgets all cells. The tape has to be up to date.
    fn forget(&mut self) {
        for cell in std::mem::take(&mut self.cells) {
            debug_assert!(!cell.dirty);
            self.release(cell.value);
        }
    }

    /// Finds a register for a new value, but takes none of these.
    fn register(&mut self, taken: &[Register]) -> Register {
        loop {
            let free = |&i: &usize| self.users[i] == 0 && !taken.contains(&Register::new(i));
            if let Some(i) = (0..Register::COUNT).find(free) {
                self.facts[i] = Facts::default();
                return Register::new(i);
            }
            if !self.make_way(taken) {
                self.code.failed = true;
                return Register::new(0);
            }
        }
    }

    /// Gives up the cell that hasn't been used for the longest time.
    fn make_way(&mut self, taken: &[Register]) -> bool {
        let in_register = |cell: &Cached| match cell.value {
            Held(register, _) => !taken.contains(&register),
            Known(_) => false,
        };
        let oldest = (0..self.cells.len())
            .filter(|&i| in_register(&self.cells[i]))
            .min_by_key(|&i| (self.cells[i].fixed, self.cells[i].used));
        let Some(i) = oldest else { return false };
        self.save(i);
        self.drop(i);
        true
    }

    /// Keeps track of fewer cells if it's too many.
    fn tidy(&mut self) {
        while self.cells.len() > MOST {
            let cells = self.cells.iter().enumerate();
            let oldest = cells.min_by_key(|(_, cell)| (cell.fixed, cell.used));
            let Some((i, _)) = oldest else { return };
            self.save(i);
            self.drop(i);
        }
    }

    /// The value of a cell, from the tape if it has to be.
    fn value(&mut self, at: i32, taken: &[Register]) -> Value {
        if let Some(i) = self.find(at) {
            self.time += 1;
            self.cells[i].used = self.time;
            return self.cells[i].value;
        }
        let register = self.register(taken);
        self.code.load(register, at);
        self.facts[register.index()].trimmed = true;
        self.note(at, Held(register, 0), false);
        Held(register, 0)
    }

    /// A register for the next value of a cell: the one it has, unless something
    /// else needs that too.
    fn target(&mut self, at: i32, taken: &[Register]) -> Register {
        if let Some(i) = self.find(at)
            && let Held(register, _) = self.cells[i].value
            && self.users[register.index()] == 1
        {
            return register;
        }
        self.register(taken)
    }

    /// Puts a value in a register.
    fn bring(&mut self, to: Register, value: Value) {
        self.facts[to.index()] = match value {
            Known(number) => {
                let number = number & self.mask;
                self.code.set(to, number);
                Facts {
                    trimmed: true,
                    nonzero: number != 0,
                }
            }
            Held(from, plus) => {
                let plus = plus & self.mask;
                if plus != 0 || from != to {
                    self.code.add(to, from, plus);
                }
                let facts = if from == Register::SPARE {
                    Facts::default()
                } else {
                    self.facts[from.index()]
                };
                if plus == 0 {
                    facts
                } else {
                    // Counting down anything but 0 leaves the bits above alone.
                    Facts {
                        trimmed: facts.trimmed && facts.nonzero && plus == self.mask,
                        nonzero: false,
                    }
                }
            }
        };
    }

    /// Gives a cell a register that has just its value and that nothing else
    /// needs.
    fn own(&mut self, at: i32) {
        let Some(i) = self.find(at) else { return };
        let Cached { value, dirty, .. } = self.cells[i];
        let taken = match value {
            Held(register, _) => vec![register],
            Known(_) => vec![],
        };
        let to = self.target(at, &taken);
        if value != Held(to, 0) {
            self.bring(to, value);
            self.note(at, Held(to, 0), dirty);
        }
    }

    /// Puts several values in registers that can hold each other's old values.
    fn exchange(&mut self, mut moves: Vec<(Register, Value)>) {
        let reads = |value: Value, register| matches!(value, Held(from, _) if from == register);
        while !moves.is_empty() {
            let ready = (0..moves.len()).find(|&i| {
                let mut others = moves.iter().enumerate().filter(|&(j, _)| i != j);
                others.all(|(_, &(_, value))| !reads(value, moves[i].0))
            });
            if let Some(i) = ready {
                let (to, value) = moves.swap_remove(i);
                self.bring(to, value);
                continue;
            }
            // They wait for each other in a circle.
            let first = moves[0].0;
            self.code.copy(Register::SPARE, first);
            for (_, value) in &mut moves {
                if let Held(from, _) = value
                    && *from == first
                {
                    *from = Register::SPARE;
                }
            }
        }
    }

    /// Makes everything as it was at the head of a loop, for the next round.
    fn restore(&mut self, head: &[Cached], facts: &[Facts]) {
        let mut i = 0;
        while let Some(cell) = self.cells.get(i) {
            if head.iter().any(|kept| kept.at == cell.at) {
                i += 1;
            } else {
                self.save(i);
                self.drop(i);
            }
        }
        let (mut moves, mut loads) = (Vec::new(), Vec::new());
        for kept in head {
            let now = self.find(kept.at);
            if let Some(i) = now
                && !kept.dirty
            {
                self.save(i);
            }
            // The compiler only says that it knows a number at the head of a
            // loop if each round ends with it.
            let Held(home, plus) = kept.value else {
                continue;
            };
            match now.map(|i| self.cells[i].value) {
                Some(value) if value == kept.value => {}
                Some(Known(number)) => moves.push((home, Known(number.wrapping_sub(plus)))),
                Some(Held(from, more)) => moves.push((home, Held(from, more.wrapping_sub(plus)))),
                None => loads.push((home, kept.at, plus)),
            }
        }
        self.exchange(moves);
        for (home, at, plus) in loads {
            self.code.load(home, at);
            self.facts[home.index()] = Facts {
                trimmed: true,
                nonzero: false,
            };
            self.bring(home, Held(home, plus.wrapping_neg()));
        }
        self.forget_all();
        for kept in head {
            self.need(kept.value);
            if let Held(home, _) = kept.value {
                let i = home.index();
                if facts[i].trimmed && !self.facts[i].trimmed {
                    self.code.trim(home, home);
                    self.facts[i].trimmed = true;
                }
            }
        }
        self.cells = head.to_vec();
    }

    /// Forgets all cells, even if the tape isn't up to date.
    fn forget_all(&mut self) {
        for cell in std::mem::take(&mut self.cells) {
            self.release(cell.value);
        }
    }
}

/// Where the pointer is.
impl Compiler<'_> {
    /// Moves the pointer's register.
    fn rebase(&mut self, by: i32) {
        if by != 0 {
            self.code.travel(by);
            self.moved(by);
        }
    }

    /// Notes that the pointer's register has moved.
    fn moved(&mut self, by: i32) {
        self.at -= by;
        self.bounds.0 = self.bounds.0.saturating_sub(by);
        self.bounds.1 = self.bounds.1.saturating_sub(by);
        for cell in &mut self.cells {
            cell.at -= by;
        }
    }

    /// Those of two ends that may not be on the tape.
    fn unsure(&self, (left, right): Bounds) -> (Option<i32>, Option<i32>) {
        let left = (left < self.bounds.0).then_some(left);
        let right = (right > self.bounds.1).then_some(right);
        (left, right)
    }

    /// Leaves unless all these cells are on the tape.
    fn check(&mut self, cells: Bounds, exit: Exit) {
        let (left, right) = self.unsure(cells);
        if let Some(jump) = self.code.check(left, right, true) {
            self.leave(jump, exit);
        }
        self.reached(cells);
    }

    /// Notes that these cells are on the tape.
    fn reached(&mut self, (left, right): Bounds) {
        self.bounds.0 = self.bounds.0.min(left);
        self.bounds.1 = self.bounds.1.max(right);
    }

    /// Only keeps what's also true for another way that leads here.
    fn meet(&mut self, (left, right): Bounds) {
        self.bounds.0 = self.bounds.0.max(left);
        self.bounds.1 = self.bounds.1.min(right);
    }

    /// Lets a jump lead to code that leaves.
    fn leave(&mut self, jump: Jump, exit: Exit) {
        let cells = self.unsaved();
        self.leaving.push(Leaving {
            jump,
            exit,
            cells,
            slide: None,
        });
    }

    /// The pointer has moved in this direction, but it isn't known how far.
    fn lose(&mut self, by: i32) {
        if by < 0 {
            self.bounds.0 = i32::MAX;
        } else {
            self.bounds.1 = i32::MIN;
        }
    }

    /// A register for a place on the tape, if one is free that keeps its value
    /// when a function is called.
    fn place(&mut self) -> Option<Register> {
        let free = |&i: &usize| self.users[i] == 0;
        let i = (Register::KEPT..Register::COUNT).find(free)?;
        self.users[i] = 1;
        Some(Register::new(i))
    }

    /// Remembers where the pointer is, because a search will come back to it.
    fn mark(&mut self) {
        if let Some(place) = self.place() {
            self.code.mark(place, self.at);
            self.began = Some(place);
        }
    }

    /// Leaves unless the cells that some items need are on the tape. The window
    /// is that of the first ones, and the steps before them have run.
    fn check_next(&mut self, items: &Items, window: Window, search: Option<Search>) {
        let (left, right) = self.reach(items, window);
        let exit = Exit {
            back: -self.at,
            search,
            ..Exit::at(window.step)
        };
        self.check((self.at + left, self.at + right), exit);
    }

    /// Whether the cells that some items need are among these.
    fn has_next(&mut self, cells: Bounds, items: &Items, window: Window) -> bool {
        let (left, right) = self.reach(items, window);
        cells.0 <= self.at + left && self.at + right <= cells.1
    }

    /// How far some items at the end of a round move the pointer, up to the next
    /// one that wanders or else to the end.
    fn ahead(&mut self, items: &Items) -> i32 {
        let mut to = 0;
        for &(kind, item) in items {
            let wanders = self.wanders((kind, item));
            if wanders || matches!(kind, Kind::Loop | Kind::Leave) {
                to += item.to;
            }
            if wanders {
                return to;
            }
        }
        to + self.shift
    }

    /// Jumps if a cell is 0, or if it isn't. Nothing means that it never does.
    fn test(&mut self, at: i32, zero: bool) -> Option<Jump> {
        if let Some(is_zero) = self.is_zero(at) {
            return (is_zero == zero).then(|| self.code.jump());
        }
        match self.value(at, &[]) {
            Known(_) => None,
            Held(register, plus) => {
                let trimmed = self.facts[register.index()].trimmed;
                Some(self.code.test(register, plus, trimmed, zero))
            }
        }
    }
}

/// The code for items.
impl Compiler<'_> {
    fn items(&mut self, items: &Items) {
        let mut i = 0;
        while let Some(&(kind, item)) = items.get(i) {
            self.tidy();
            let (to, from) = (self.at + item.to, self.at + item.from);
            let rest = &items[i + 1..];
            match kind {
                Kind::Add => {
                    self.trace(i, to, item.plus);
                    self.add(to, item.plus);
                }
                Kind::Set => self.put(to, Known(item.plus)),
                Kind::Mix => self.mix(to, from, item.times, item.plus),
                Kind::Copy => {
                    let value = self.value(from, &[]);
                    self.put_product(to, value, item.times, item.plus);
                }
                Kind::If => {
                    let inside = condition(rest);
                    let (uses, ..) = self.survey(inside);
                    self.stay(inside, &uses, to, false, false);
                    i += inside.len() + 1;
                }
                Kind::Rungs | Kind::Down => i += self.ladder(&items[i..]),
                Kind::Divide => self.divide(item.index),
                Kind::Output => self.print(to),
                Kind::Input => self.read(to),
                Kind::Loop => self.inner(item, rest),
                Kind::Leave => self.stop(to, item.times as i32, item.index, None),
                Kind::Seek
                | Kind::SeekAdd
                | Kind::Return
                | Kind::Unwind
                | Kind::Slide
                | Kind::Resume => self.seek(kind, item, rest),
                Kind::None | Kind::Fi | Kind::Count | Kind::Carry | Kind::Pull => {
                    unreachable!("{kind:?} on its own")
                }
            }
            i += 1;
        }
    }

    /// Passes a value to a function.
    fn pass(&mut self, value: Value) {
        match value {
            Known(number) => self.code.pass_known(number),
            Held(register, plus) => self.code.pass_sum(register, plus),
        }
    }

    /// Calls a function with the value that has just been passed.
    fn call(&mut self, function: usize) {
        let (call, stopped) = self.code.call_with_value(function);
        self.calls.push(call);
        self.left.push(stopped);
    }

    fn print(&mut self, at: i32) {
        let value = self.value(at, &[]);
        self.pass(value);
        let jump = self.code.print();
        let back = self.code.position();
        self.printing.push(Printing { jump, value, back });
    }

    fn read(&mut self, at: i32) {
        let before = self.find(at).map(|cell| self.cells[cell].value);
        let to = self.target(at, &[]);
        let jump = self.code.take(to, self.functions.input);
        let back = self.code.position();
        self.reading.push(Reading {
            jump,
            at,
            before,
            to,
            back,
        });
        self.facts[to.index()] = Facts {
            trimmed: true,
            nonzero: false,
        };
        self.put(at, Held(to, 0));
    }

    fn add(&mut self, at: i32, plus: u32) {
        match self.value(at, &[]) {
            Known(number) => self.put(at, Known(number.wrapping_add(plus))),
            Held(register, more) => self.put(at, Held(register, more.wrapping_add(plus))),
        }
    }

    /// `to += from * times + plus`
    fn mix(&mut self, to: i32, from: i32, times: u32, plus: u32) {
        match self.value(from, &[]) {
            Known(number) => self.add(to, number.wrapping_mul(times).wrapping_add(plus)),
            Held(register, more) => {
                let plus = more.wrapping_mul(times).wrapping_add(plus);
                self.mix_in(to, register, times, plus);
            }
        }
    }

    fn mix_in(&mut self, to: i32, from: Register, times: u32, plus: u32) {
        if times & self.mask == 0 {
            return self.add(to, plus);
        }
        match self.value(to, &[from]) {
            Known(number) => {
                let sum = plus.wrapping_add(number);
                self.put_product(to, Held(from, 0), times, sum);
            }
            Held(register, more) => {
                let sum = self.target(to, &[from, register]);
                self.code.add_times(sum, register, from, times);
                self.facts[sum.index()] = Facts::default();
                self.put(to, Held(sum, more.wrapping_add(plus)));
            }
        }
    }

    /// `to = value * times + plus`
    fn put_product(&mut self, to: i32, value: Value, times: u32, plus: u32) {
        let (from, more) = match value {
            Known(number) => {
                let sum = number.wrapping_mul(times).wrapping_add(plus);
                return self.put(to, Known(sum));
            }
            Held(register, more) => (register, more),
        };
        let plus = more.wrapping_mul(times).wrapping_add(plus);
        match times & self.mask {
            0 => self.put(to, Known(plus)),
            1 => self.put(to, Held(from, plus)),
            _ => {
                let product = self.target(to, &[from]);
                self.code.times(product, from, times);
                self.facts[product.index()] = Facts::default();
                self.put(to, Held(product, plus));
            }
        }
    }

    /// A register with just the value of a cell.
    fn trimmed(&mut self, at: i32) -> Register {
        self.value(at, &[]);
        self.own(at);
        let Held(register, _) = self.value(at, &[]) else {
            unreachable!("it has a register of its own")
        };
        if !self.facts[register.index()].trimmed {
            self.code.trim(register, register);
            self.facts[register.index()].trimmed = true;
        }
        register
    }

    /// Runs all levels of a ladder at once. Returns how many items follow the
    /// first one.
    fn ladder(&mut self, items: &Items) -> usize {
        let count = items.iter().take_while(|&&(kind, _)| kind == Kind::Rungs);
        let count = count.count();
        let (rungs, most) = (&items[..count], items[count].1.plus);
        if let Some(number) = self.known(self.at) {
            let taken = number.min(most);
            for &(_, item) in rungs {
                self.add(self.at + item.to, taken.wrapping_mul(item.times));
            }
            self.put(self.at, Known(number - taken));
            return count;
        }
        let value = self.trimmed(self.at);
        if !rungs.is_empty() {
            let taken = self.register(&[value]);
            self.code.smaller(taken, value, most);
            self.users[taken.index()] += 1;
            for &(_, item) in rungs {
                self.mix_in(self.at + item.to, taken, item.times, 0);
            }
            self.users[taken.index()] -= 1;
        }
        let value = self.trimmed(self.at);
        self.code.reduce(value, value, most);
        self.facts[value.index()].nonzero = false;
        self.put(self.at, Held(value, 0));
        count
    }

    /// Runs a loop that divides all at once, or leaves if that's not possible. Its
    /// cell isn't 0.
    fn divide(&mut self, nest: u32) {
        let nest = &self.program.nests[nest as usize];
        let Some(division) = nest.division else {
            unreachable!("there's only an item for loops that divide")
        };
        let Division {
            copies,
            rest,
            least,
        } = division;
        let at = self.at;
        let exit = Exit {
            back: -at,
            ..Exit::at(nest.start as u32 + 1)
        };
        let divisor = at + 1 + i32::from(copies);
        let (remainder, quotient) = (divisor + 1, divisor + 2);
        for zero in [quotient + 1, quotient + 2] {
            if let Some(jump) = self.test(zero, false) {
                self.leave(jump, exit);
            }
        }
        // None of these registers can be taken for something else now.
        let [number, by, before] = [at, divisor, remainder].map(|at| {
            let register = self.trimmed(at);
            self.users[register.index()] += 1;
            register
        });
        let period = self.register(&[]);
        self.users[period.index()] += 1;
        let result = self.register(&[]);
        self.users[result.index()] += 1;

        // All of the sum has to fit into the remainder.
        self.code.sum_up(period, by, before);
        let jump = self.code.exceeds(period);
        self.leave(jump, exit);
        let jump = self.code.test(by, 0, true, true);
        self.leave(jump, exit);
        let fewest = rest + least;
        if fewest > 1 {
            let jump = self.code.is_below(period, fewest.into());
            self.leave(jump, exit);
        }
        self.code
            .divide([result, before], [number, before], rest.into(), period);
        self.code.subtract(by, period, before);
        self.facts[before.index()] = Facts {
            trimmed: true,
            nonzero: false,
        };
        self.facts[by.index()] = Facts {
            trimmed: true,
            nonzero: true,
        };
        self.facts[result.index()] = Facts::default();
        self.put(remainder, Held(before, rest.into()));
        self.put(divisor, Held(by, 0));
        self.mix_in(quotient, result, 1, 0);
        if copies {
            self.mix_in(at + 1, number, 1, 0);
        }
        self.put(at, Known(0));
        for register in [number, by, before, period, result] {
            self.users[register.index()] -= 1;
        }
    }

    /// Leaves if the cell isn't 0. The steps go on with this one, which starts
    /// with a move.
    fn stop(&mut self, to: i32, by: i32, step: u32, new: Option<u32>) {
        self.at = to;
        if let Some(jump) = self.test(to, false) {
            let exit = Exit {
                back: by - to,
                step,
                search: None,
                new,
            };
            self.leave(jump, exit);
        }
        let dirty = self.find(to).is_some_and(|i| self.cells[i].dirty);
        self.note(to, Known(0), dirty);
    }
}

/// The code for loops and searches.
impl Compiler<'_> {
    fn inner(&mut self, item: Item, rest: &Items) {
        let info = self.inspect(item.index as usize);
        let to = self.at + item.to;
        if info.way == Way::Leave {
            return self.stop(to, item.times as i32, info.start, Some(item.index));
        }
        self.at = to;
        if info.way == Way::Aside && self.is_zero(to).is_none() {
            return self.put_aside(item, &info, rest);
        }
        self.run(item, &info, rest);
    }

    /// Lets a loop that rarely runs do so out of the way of the others.
    fn put_aside(&mut self, item: Item, info: &Info, rest: &Items) {
        let to = self.at;
        let changes = |at: i32| {
            let uses = info.stays();
            at != to && uses.is_none_or(|uses| uses.writes(at - to))
        };
        // Each cell that it may change has to be in a register that nothing else
        // needs, or on the tape.
        let mut i = 0;
        while let Some(&Cached { at, value, .. }) = self.cells.get(i) {
            if !changes(at) {
                i += 1;
                continue;
            }
            if let Held(register, _) = value
                && self.users[register.index()] == 1
            {
                self.facts[register.index()].nonzero = false;
                i += 1;
            } else {
                self.save(i);
                self.drop(i);
            }
        }
        let Some(jump) = self.test(to, false) else {
            return;
        };
        let before = self.state();
        let dirty = self.find(to).is_some_and(|i| self.cells[i].dirty);
        self.note(to, Known(0), dirty);
        self.check_next(rest, item.window, None);
        self.asides.push(Aside {
            jump,
            item,
            rest: rest.to_vec(),
            before,
            after: self.state(),
            back: self.code.position(),
        });
    }

    fn run_aside(&mut self, aside: Aside) {
        let Aside {
            jump,
            item,
            rest,
            before,
            after,
            back,
        } = aside;
        self.code.land(jump);
        self.set_state(before);
        // Its cell isn't 0.
        self.own(self.at);
        if let Some(i) = self.find(self.at)
            && let Held(register, _) = self.cells[i].value
        {
            self.facts[register.index()].nonzero = true;
        }
        let info = self.inspect(item.index as usize);
        self.run(item, &info, &rest);
        if let Some(place) = self.began.take() {
            self.users[place.index()] -= 1;
        }
        self.rebase(self.at - after.at);
        let exit = Exit {
            back: -self.at,
            ..Exit::at(item.window.step)
        };
        self.check(after.bounds, exit);
        self.restore(&after.cells, &after.facts);
        let jump = self.code.jump();
        self.code.land_at(jump, back);
    }

    fn state(&self) -> State {
        State {
            cells: self.cells.clone(),
            users: self.users,
            facts: self.facts,
            at: self.at,
            bounds: self.bounds,
            began: self.began,
            again: self.again,
            shift: self.shift,
        }
    }

    fn set_state(&mut self, state: State) {
        self.cells = state.cells;
        self.users = state.users;
        self.facts = state.facts;
        self.at = state.at;
        self.bounds = state.bounds;
        self.began = state.began;
        self.again = state.again;
        self.shift = state.shift;
    }

    /// Runs a loop right here. The pointer is at its cell.
    fn run(&mut self, item: Item, info: &Info, rest: &Items) {
        let to = self.at;
        if let Some(uses) = info.stays() {
            return self.stay(&info.items, uses, to, true, false);
        }
        let hunt = self.program.nests[item.index as usize].hunt();
        if let Some((by, plus)) = hunt.filter(|_| info.way == Way::Call)
            && by.unsigned_abs() as usize * NEAR <= MARGIN
        {
            return self.hunt(item, by, plus, rest);
        }
        self.flush();
        self.rebase(to);
        if goes_back(rest) {
            self.mark();
        }
        if self.is_zero(0) == Some(true) {
            return self.check_next(rest, item.window, None);
        }
        let skip = self.test(0, true);
        let before = self.bounds;
        if info.way == Way::Call {
            self.forget();
            self.hand_over(item.index);
            self.bounds = (0, 0);
        } else {
            self.wander(info);
        }
        self.join(skip, before, item, rest, None);
    }

    /// Lets the engine run a loop. The pointer's register is at its cell, and
    /// the tape is up to date.
    fn hand_over(&mut self, nest: u32) {
        self.code.pass_number(nest);
        self.code.call_with_number(self.functions.run);
        let jump = self.code.arrive();
        self.left.push(jump);
    }

    /// Runs a loop like `[->+]`, which hands a value from cell to cell. It ends
    /// at the first cell that has the same value already.
    fn hunt(&mut self, item: Item, by: i32, plus: u32, rest: &Items) {
        self.flush();
        if goes_back(rest) {
            self.mark();
        }
        if self.is_zero(self.at) == Some(true) {
            return self.check_next(rest, item.window, None);
        }
        let mut skip = self.test(self.at, true);
        self.add(self.at, plus);
        self.flush();
        self.forget();
        let ahead = self.ahead(rest);
        let (start, to) = (self.at, self.at + ahead);
        self.moved(to);
        let before = self.bounds;
        let first = skip.take_if(|_| to != 0);
        let mut found: Vec<_> = first.map(|jump| (jump, start)).into_iter().collect();
        for at in (1..=NEAR as i32).map(|step| start + step * by) {
            found.push((self.code.look_for(plus & self.mask, at), at));
        }
        let jump = self.code.jump();
        self.end_search(found, ahead);
        self.hunts.push(Hunt {
            jump,
            nest: item.index,
            plus,
            start,
            after: ahead,
            back: self.code.position(),
        });
        self.code.store_number(0, self.at);
        self.lose(by);
        if first.is_some() {
            self.meet(before);
        }
        self.join(skip, before, item, rest, None);
    }

    /// Goes on after a loop or search, also where it was skipped. All cells but
    /// the current one are unknown then.
    fn join(
        &mut self,
        skip: Option<Jump>,
        before: Bounds,
        item: Item,
        rest: &Items,
        search: Option<Search>,
    ) {
        self.forget();
        if self.has_next(before, rest, item.window) {
            self.check_next(rest, item.window, search);
        }
        if let Some(skip) = skip {
            self.code.land(skip);
            self.meet(before);
        }
        self.check_next(rest, item.window, search);
        self.note(self.at, Known(0), false);
    }

    /// Runs items that only change cells at known distances, unless the cell at
    /// `tested` is 0. If they're a loop, it does that until it's 0.
    fn stay(&mut self, items: &Items, uses: &Uses, tested: i32, looped: bool, runs: bool) {
        let base = self.at;
        let own = uses.get(tested - base).copied();
        let ends = looped || own.is_some_and(|cell| cell.end == Some(0));
        // Some loops always end after one round.
        let looped = looped && own.is_none_or(|cell| cell.end != Some(0));
        let zero = if runs {
            Some(false)
        } else {
            self.is_zero(tested)
        };
        if zero == Some(true) {
            return;
        }
        // Whatever moves has to do so before the test, so that everything is in
        // the same place whether the items run or not.
        if zero.is_none() {
            self.value(tested, &[]);
        }
        for cell in uses.cells.iter().filter(|cell| cell.writes > 0) {
            if self
                .known(base + cell.at)
                .is_none_or(|n| cell.end != Some(n))
            {
                self.own(base + cell.at);
            }
        }
        let new = if looped {
            self.choose(uses, base)
        } else {
            Vec::new()
        };
        let skip = if zero.is_none() {
            self.test(tested, true)
        } else {
            None
        };
        let skipped = self.facts;
        for &at in &new {
            self.value(at, &[]);
        }

        let mut head = self.cells.clone();
        for (cell, kept) in self.cells.iter_mut().zip(&mut head) {
            cell.fixed = true;
            if uses.writes(cell.at - base) {
                (cell.dirty, kept.dirty) = (true, true);
                if let Held(register, _) = cell.value
                    && looped
                    && cell.at != tested
                {
                    self.facts[register.index()] = Facts::default();
                }
            }
        }
        let register = self.find(tested).and_then(|i| match self.cells[i].value {
            Held(register, 0) => Some(register),
            _ => None,
        });
        if let Some(register) = register {
            let facts = &mut self.facts[register.index()];
            if looped && own.is_some_and(|cell| cell.counted) {
                if !facts.trimmed {
                    self.code.trim(register, register);
                    facts.trimmed = true;
                }
            } else if looped && own.is_some_and(|cell| cell.writes > 0) {
                facts.trimmed = false;
            }
            facts.nonzero = true;
        }
        if ends && !looped {
            // It's 0 then, whether the items run or not.
            for kept in head.iter_mut().filter(|kept| kept.at == tested) {
                kept.value = Known(0);
            }
        }
        let facts = self.facts;
        let start = self.code.position();
        self.items(items);
        self.at = base;
        self.restore(&head, &facts);
        if looped {
            let known = self.find(tested).is_some();
            if let Some(jump) = self.test(tested, false) {
                self.code.land_at(jump, start);
            }
            if !known && let Some(i) = self.find(tested) {
                self.drop(i);
            }
        }
        for &at in &new {
            if let Some(i) = self.find(at) {
                self.save(i);
                self.drop(i);
            }
        }
        if let Some(register) = register {
            self.facts[register.index()].nonzero = false;
        }
        if let Some(skip) = skip {
            self.code.land(skip);
            for (facts, before) in self.facts.iter_mut().zip(skipped) {
                facts.trimmed &= before.trimmed;
                facts.nonzero &= before.nonzero;
            }
        }
        if ends {
            let dirty = self.find(tested).is_some_and(|i| self.cells[i].dirty);
            self.note(tested, Known(0), dirty);
        }
    }

    /// Chooses the cells that a loop should have in registers although they
    /// aren't yet, and makes room for them.
    fn choose(&mut self, uses: &Uses, base: i32) -> Vec<i32> {
        let cells = uses.cells.iter().map(|cell| (cell.weight, base + cell.at));
        let mut new: Vec<_> = cells.filter(|&(_, at)| self.find(at).is_none()).collect();
        new.sort_unstable_by_key(|&(weight, at)| (Reverse(weight), at));
        while let Some(&(last, _)) = new.last() {
            let free = self.users.iter().filter(|&&users| users == 0).count();
            if free >= new.len() + SPARE {
                break;
            }
            let least = (0..self.cells.len())
                .filter(|&i| !self.cells[i].fixed && matches!(self.cells[i].value, Held(..)))
                .map(|i| {
                    let cell = &self.cells[i];
                    let weight = uses.get(cell.at - base).map_or(0, |cell| cell.weight);
                    (weight, cell.used, i)
                })
                .min();
            match least {
                Some((weight, _, i)) if weight < last => {
                    self.save(i);
                    self.drop(i);
                }
                _ => {
                    new.pop();
                }
            }
        }
        new.into_iter().map(|(_, at)| at).collect()
    }

    /// Runs a loop that can end somewhere else. The pointer's register is at its
    /// cell, which isn't 0, and the tape is up to date. That's also so afterwards.
    fn wander(&mut self, info: &Info) {
        let mut again = None;
        if let Some((Kind::Resume, _)) = info.items.first()
            && let Some(began) = self.place()
        {
            if let Some(ended) = self.place() {
                // No way can begin at address 0.
                self.code.set(began, 0);
                again = Some((began, ended));
            } else {
                self.users[began.index()] = 0;
            }
        }
        let outer = (self.again, self.shift);
        (self.again, self.shift) = (again, info.shift);
        self.rounds(info);
        (self.again, self.shift) = outer;
        if let Some((began, ended)) = again {
            self.users[began.index()] = 0;
            self.users[ended.index()] = 0;
        }
    }

    fn rounds(&mut self, info: &Info) {
        let items = &info.items[..];
        let cells = self.reach(items, info.window);
        let exit = Exit::at(info.window.step);
        self.check(cells, exit);

        // What a round leaves in registers and the next one needs again stays
        // there.
        let (first, ..) = self.survey(items);
        let last = (0..items.len()).rev().find(|&i| self.wanders(items[i]));
        let (mut last, _, end) = self.survey(&items[last.map_or(0, |i| i + 1)..]);
        let end = end + info.shift;
        last.read(end);
        let shared = first
            .cells
            .iter()
            .filter(|cell| last.get(cell.at + end).is_some());
        let mut kept: Vec<_> = shared.map(|cell| (Reverse(cell.weight), cell.at)).collect();
        kept.sort_unstable();
        kept.truncate(Register::COUNT - SPARE);
        let is_kept = |at: i32| kept.iter().any(|&(_, kept)| kept == at);
        let mut i = 0;
        while i < self.cells.len() {
            if is_kept(self.cells[i].at) {
                i += 1;
            } else {
                self.drop(i);
            }
        }
        for &(_, at) in &kept {
            self.value(at, &[]);
            self.own(at);
        }
        for i in 0..self.cells.len() {
            let cell = &mut self.cells[i];
            let Held(register, _) = cell.value else {
                continue;
            };
            let facts = &mut self.facts[register.index()];
            cell.dirty = last.writes(cell.at + end);
            facts.trimmed &= !cell.dirty;
            facts.nonzero = cell.at == 0;
        }

        self.bounds = cells;
        let (head, facts) = (self.cells.clone(), self.facts);
        let start = self.code.position();
        if let Some(lap) = info.lap
            && let Some(began) = self.place()
        {
            self.code.mark(began, 0);
            self.trace = Some(Trace {
                lap,
                began,
                changes: Vec::new(),
            });
        }
        self.items(items);
        self.rebase(self.at + info.shift);
        self.at = 0;
        let lap = self.end_trace();
        if self.is_zero(0) == Some(true) {
            // There's never another round.
            self.flush();
            return;
        }
        let last = self.leftover(&head);
        self.restore(&head, &facts);
        let (left, right) = self.unsure(cells);
        let near = left.is_none() && right.is_none();
        let jump = if let Some((register, plus, trimmed)) = last {
            Some(self.code.test(register, plus, trimmed, !near))
        } else {
            let known = self.find(0).is_some();
            let jump = self.test(0, !near);
            if !known && let Some(i) = self.find(0) {
                self.drop(i);
            }
            jump
        };
        if near {
            if let Some(jump) = jump {
                self.code.land_at(jump, start);
            }
            self.flush();
            self.end_lap(lap);
            return;
        }
        let done = jump;
        if let Some(jump) = self.code.check(left, right, false) {
            self.code.land_at(jump, start);
        }
        let jump = self.code.jump();
        self.leave(jump, exit);
        if let Some(done) = done {
            self.code.land(done);
        }
        self.flush();
        self.end_lap(lap);
    }

    /// Notes where an addition of the loop goes.
    fn trace(&mut self, item: usize, at: i32, plus: u32) {
        let Some(mut trace) = self.trace.take() else {
            return;
        };
        if trace.lap.own >> item & 1 == 0 {
            let Some(place) = self.place() else {
                self.drop_trace(&trace);
                return;
            };
            self.code.mark(place, at);
            trace.changes.push(Change {
                place,
                plus,
                maybe: trace.lap.maybe >> item & 1 == 1,
            });
        }
        self.trace = Some(trace);
    }

    fn drop_trace(&mut self, trace: &Trace) {
        for place in trace.changes.iter().map(|change| change.place) {
            self.users[place.index()] -= 1;
        }
        self.users[trace.began.index()] -= 1;
    }

    /// Does all other rounds at once if the last one has ended where it began.
    fn end_trace(&mut self) -> bool {
        let Some(trace) = self.trace.take() else {
            return false;
        };
        let jump = self.code.is_at(trace.began);
        self.laps.push(Lap {
            jump,
            before: self.state(),
            step: trace.lap.step,
            changes: trace.changes.clone(),
            back: 0,
            next: self.code.position(),
        });
        self.drop_trace(&trace);
        true
    }

    /// The code goes on here after a [`Lap`].
    fn end_lap(&mut self, lap: bool) {
        if lap && let Some(lap) = self.laps.last_mut() {
            lap.back = self.code.position();
        }
    }

    fn run_lap(&mut self, lap: Lap) {
        self.code.land(lap.jump);
        self.set_state(lap.before);
        for change in lap.changes.iter().filter(|change| change.maybe) {
            let jump = self.code.is_at(change.place);
            self.code.land_at(jump, lap.next);
        }
        self.value(0, &[]);
        self.own(0);
        self.flush();
        // The number of rounds that are left is a multiple of the cell's value.
        let mut inverse = 1_u32;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2_u32.wrapping_sub(lap.step.wrapping_mul(inverse)));
        }
        let times = |plus: u32| plus.wrapping_mul(inverse).wrapping_neg();
        let Held(value, _) = self.value(0, &[]) else {
            unreachable!("it has a register of its own")
        };
        for Change { place, plus, .. } in lap.changes {
            self.code.change_place(place, value, times(plus));
        }
        self.code.store_number(0, 0);
        let jump = self.code.jump();
        self.code.land_at(jump, lap.back);
    }

    /// The register that still has the value of the loop's cell after everything
    /// is as it was at the head, what to add to it, and whether it's trimmed.
    /// That's only of use if the cell isn't in a register there.
    fn leftover(&mut self, head: &[Cached]) -> Option<(Register, u32, bool)> {
        if head.iter().any(|kept| kept.at == 0) {
            return None;
        }
        let i = self.find(0)?;
        self.save(i);
        let Held(register, plus) = self.cells[i].value else {
            return None;
        };
        let taken = |kept: &Cached| matches!(kept.value, Held(home, _) if home == register);
        let trimmed = self.facts[register.index()].trimmed;
        (!head.iter().any(taken)).then_some((register, plus, trimmed))
    }

    /// Moves along the tape until a cell is 0.
    fn seek(&mut self, kind: Kind, item: Item, rest: &Items) {
        let by = item.from;
        let plus = if kind == Kind::SeekAdd { item.plus } else { 0 };
        self.flush();
        self.at += item.to;
        if let Some(place) = self.began.take() {
            self.users[place.index()] -= 1;
            if kind == Kind::Return {
                // None of the cells up to there is 0.
                self.rebase(self.at);
                self.forget();
                self.code.go_beyond(place, by < 0);
                self.lose(by);
            }
        }
        let again = self.again.filter(|_| kind == Kind::Resume);
        if let Some((began, ended)) = again {
            self.rebase(self.at);
            self.forget();
            self.code.go_on(began, ended);
            self.lose(by);
            self.users[began.index()] += 1;
            self.began = Some(began);
        } else if goes_back(rest) {
            self.mark();
        }
        if self.is_zero(self.at) == Some(true) {
            return self.check_next(rest, item.window, None);
        }
        if kind == Kind::Slide {
            self.rebase(self.at);
            if self.slide(item, rest) {
                return;
            }
        }
        let skip = self.test(self.at, true);
        if plus != 0 {
            self.add(self.at, plus);
            self.flush();
        }
        self.forget();
        // The pointer moves once, and right to where it's needed next.
        let ahead = self.ahead(rest);
        let (start, to) = (self.at, self.at + ahead);
        self.moved(to);
        let before = self.bounds;
        // If the first cell is the one, the pointer may have to move as well.
        let mut skip = skip;
        let first = skip.take_if(|_| to != 0);
        self.search(by, plus, (start, ahead), first);
        self.lose(by);
        if first.is_some() {
            self.meet(before);
        }
        let search = Search {
            by,
            plus,
            back: item.times as i32,
            step: item.index,
        };
        self.join(skip, before, item, rest, Some(search));
        if let Some((began, ended)) = again {
            let cells = ahead + item.plus as i32 * by;
            self.code.go_back(ended, began, cells, by < 0);
        }
    }

    /// Searches, and on the way does what the loop after it would do on its way
    /// back. That leaves the pointer where the search began. Returns whether it's
    /// possible.
    fn slide(&mut self, item: Item, rest: &Items) -> bool {
        let Some(&(Kind::Loop, next)) = rest.first() else {
            return false;
        };
        let nest = &self.program.nests[next.index as usize];
        let (by, from) = (item.from, nest.items[0].from);
        // Even the last cell it writes to has to be in the margin.
        if (by.unsigned_abs() + from.unsigned_abs()) as usize > MARGIN {
            return false;
        }
        let exit = Exit {
            back: item.times as i32,
            ..Exit::at(item.index)
        };
        let (first, last) = (bounds(nest.window), bounds(item.window));
        // The cells that it can change.
        let moves = |at: i32| (at - from) % by == 0 && (at - from) / by >= 0;
        let mut i = 0;
        while i < self.cells.len() {
            if moves(self.cells[i].at) {
                self.drop(i);
            } else {
                i += 1;
            }
        }
        let before = self.bounds;
        let skip = self.test(0, true);
        self.check(first, exit);
        let start = self.register(&[]);
        let held = self.register(&[start]);
        let spare = self.register(&[start, held]);
        self.code.mark(start, 0);
        self.code.set(held, 0);
        let top = self.code.position();
        let (mut odd, mut even) = (Vec::new(), Vec::new());
        for _ in 0..NEAR / 2 {
            for (now, next, found) in [(held, spare, &mut odd), (spare, held, &mut even)] {
                self.code.load(next, from);
                self.code.store(now, from);
                found.push(self.code.step(by));
            }
        }
        let jump = self.code.jump();
        self.code.land_at(jump, top);
        for jump in odd {
            self.code.land(jump);
        }
        self.code.copy(held, spare);
        for jump in even {
            self.code.land(jump);
        }
        self.lose(by);
        let (left, right) = self.unsure((first.0.min(last.0), first.1.max(last.1)));
        if let Some(jump) = self.code.check(left, right, true) {
            self.leaving.push(Leaving {
                jump,
                exit,
                cells: Vec::new(),
                slide: Some(Slide {
                    by,
                    from,
                    start,
                    held,
                    spare,
                }),
            });
        }
        self.code.load(spare, from);
        self.code.add_times(spare, spare, held, 1);
        self.code.store(spare, from);
        self.code.go_to(start);
        // The steps would go on with that loop, which has come this far.
        let cells = self.reach(rest, item.window);
        self.bounds = before;
        self.reached(first);
        self.check(
            cells,
            Exit {
                back: next.times as i32 - next.to,
                ..Exit::at(nest.start as u32)
            },
        );
        if let Some(skip) = skip {
            // Or right after the search, which ended at its first cell.
            self.bounds = before;
            let sure = self.unsure(cells) == (None, None);
            let done = (!sure).then(|| self.code.jump());
            self.code.land(skip);
            self.check(cells, Exit::at(item.window.step));
            if let Some(done) = done {
                self.code.land(done);
            }
        }
        true
    }

    /// Puts everything back that a search has moved along, and moves the pointer
    /// to where it began.
    fn slide_back(&mut self, slide: Slide) {
        let Slide {
            by,
            from,
            start,
            held,
            spare,
        } = slide;
        let top = self.code.position();
        let done = self.code.is_at(start);
        self.code.travel(-by);
        self.code.load(spare, from);
        self.code.store(held, from);
        self.code.copy(held, spare);
        let jump = self.code.jump();
        self.code.land_at(jump, top);
        self.code.land(done);
    }

    /// Goes on with a search after its first cell, which is at `start`. It ends
    /// with the pointer some cells ahead of the one that was found. The jump is
    /// taken if that's the first one.
    fn search(&mut self, by: i32, plus: u32, (start, ahead): (i32, i32), first: Option<Jump>) {
        let near = by.unsigned_abs() as usize <= MARGIN;
        let (steps, top) = (if near { NEAR } else { 0 }, self.code.position());
        let far = start + steps as i32 * by;
        let mut found: Vec<_> = first.map(|jump| (jump, start)).into_iter().collect();
        for at in (1..=steps as i32).map(|step| start + step * by) {
            found.push((self.code.look(at), at));
            if plus != 0 {
                self.code.change(plus, at);
            }
        }
        if plus == 0 {
            let jump = self.code.jump();
            self.far.push(Far {
                jump,
                by,
                before: far,
                after: ahead,
                back: 0,
            });
        } else {
            self.code.failed |= !near;
            self.code.travel(far - start);
            let jump = self.code.jump();
            self.code.land_at(jump, top);
        }
        self.end_search(found, ahead);
        if plus == 0
            && let Some(far) = self.far.last_mut()
        {
            far.back = self.code.position();
        }
    }

    /// Moves the pointer some cells ahead of the one that a search has found.
    fn end_search(&mut self, mut found: Vec<(Jump, i32)>, ahead: i32) {
        // The shortest ways are the most common ones, so they need the fewest
        // jumps.
        let mut done = Vec::new();
        while let Some((jump, at)) = found.pop() {
            self.code.land(jump);
            self.code.travel(at + ahead);
            if !found.is_empty() {
                done.push(self.code.jump());
            }
        }
        for jump in done {
            self.code.land(jump);
        }
    }
}
