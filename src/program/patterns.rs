//! Identify loops and sequences of loops whose effects can be described
//! directly. Retain the original steps so an edge can always be handled
//! by the interpreter.

use super::{Action, Program, Step};

/// A scan like `[>+>>[<<<<+>>>>-]>]`. It advances four cells at a
/// time, incrementing a neighbor and moving another cell along with it.
/// Offsets are relative to the cell tested at the start of each round.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sweep {
    pub end: usize,
    pub stride: isize,
    pub left: isize,
    pub right: isize,
    pub body: Vec<Effect>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    /// Add to a cell at an offset from the loop test.
    Add(isize, u32),
    /// Overwrite the cell, even if the previous value was zero.
    Set(isize, u32),
    /// Source, destination and multiplier. The source is cleared.
    Move(isize, isize, u32),
    /// Source followed by two destination and multiplier pairs.
    Split(isize, isize, u32, isize, u32),
    /// A transfer with conditional sets or more than two destinations.
    Transfer(isize, usize),
}

impl Sweep {
    pub(super) fn of(program: &Program, start: usize, end: usize) -> Option<Self> {
        use Effect::*;
        let steps = &program.steps;
        let (mut at, mut left, mut right) = (0, 0, 0);
        let mut body = Vec::new();
        let mut i = start + 1;
        while i <= end {
            if body.len() > 6 {
                return None;
            }
            at += steps[i].by;
            left = left.min(at);
            right = right.max(at);
            match steps[i].action {
                Action::Stay | Action::Close(_) | Action::Repeat(_) => {}
                Action::Add(v) => body.push(Add(at, v)),
                Action::Set(v) => body.push(Set(at, v)),
                Action::Move { end: close, to } => {
                    let to = at + to as isize;
                    left = left.min(to);
                    right = right.max(to);
                    body.push(Move(at, to, 1));
                    i = close;
                }
                Action::Split {
                    end: close,
                    first,
                    second,
                } => {
                    let a = at + first as isize;
                    let b = at + second as isize;
                    left = left.min(a.min(b));
                    right = right.max(a.max(b));
                    body.push(Split(at, a, 1, b, 1));
                    i = close;
                }
                Action::Transfer(n) => {
                    let t = &program.transfers[n];
                    left = left.min(at + t.left);
                    right = right.max(at + t.right);
                    match *t.adds.as_slice() {
                        _ if !t.sets.is_empty() => body.push(Transfer(at, n)),
                        [] => body.push(Set(at, 0)),
                        [(a, k)] => body.push(Move(at, at + a, k)),
                        [(a, k), (b, l)] => body.push(Split(at, at + a, k, at + b, l)),
                        _ => body.push(Transfer(at, n)),
                    }
                    i = t.end;
                }
                _ => return None,
            }
            i += 1;
        }
        if at == 0 {
            return None;
        }
        Some(Self {
            end,
            stride: at,
            left,
            right,
            body,
        })
    }
}

/// Nested tests of one byte with additions to two other cells.
/// All non-skipped paths end by moving the remaining byte to a target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lookup {
    pub end: usize,
    pub from: isize,
    pub to: [isize; 2],
    pub stride: isize,
    pub deltas: [[u8; 2]; 256],
}

impl Lookup {
    pub(super) fn of(steps: &[Step], start: usize, end: usize) -> Option<Self> {
        let first = steps.get(start + 1)?;
        let Action::Open(mut last) = first.action else {
            return None;
        };
        if last + 1 != end || last < start + 8 || last - start > 128 {
            return None;
        }
        let from = first.by;
        let stride = from + steps[end].by;
        if stride == 0 {
            return None;
        }
        let mut at = from;
        let mut to = [from; 2];
        let mut deltas = [[0u8; 2]; 256];
        // A failed test skips every remaining addition, including the
        // final move. Track which original values still reach each step.
        let mut active = [true; 256];
        active[0] = false;
        let mut change = 0u8;
        let mut i = start + 2;
        while i < last {
            let step = steps[i];
            at += step.by;
            match step.action {
                Action::Open(next) if at == from && next + 1 == last && steps[last].by == 0 => {
                    active[change.wrapping_neg() as usize] = false;
                    last = next;
                }
                Action::Add(amount) if at == from => change = change.wrapping_add(amount as u8),
                Action::Add(amount) => {
                    let dest = to.iter().position(|&x| x == at || x == from)?;
                    to[dest] = at;
                    for (delta, &live) in deltas.iter_mut().zip(&active) {
                        if live {
                            delta[dest] = delta[dest].wrapping_add(amount as u8);
                        }
                    }
                }
                Action::Move {
                    end: close,
                    to: offset,
                } if at == from && close + 1 == last && steps[last].by == 0 => {
                    let target = from + offset as isize;
                    let dest = to.iter().position(|&x| x == target || x == from)?;
                    to[dest] = target;
                    for (value, delta) in deltas.iter_mut().enumerate() {
                        if active[value] {
                            delta[dest] =
                                delta[dest].wrapping_add((value as u8).wrapping_add(change));
                        }
                    }
                    if to.contains(&from) {
                        return None;
                    }
                    return Some(Self {
                        end,
                        from,
                        to,
                        stride,
                        deltas,
                    });
                }
                _ => return None,
            }
            i += 1;
        }
        None
    }
}

/// Split a cell and move one copy back through a cleared temporary.
/// Clearing the destination first turns the addition into assignment.
/// If the copy is itself consumed by a conditional clear, just test
/// the original cell and clear the destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CopyCell {
    pub end: usize,
    pub from: isize,
    pub to: isize,
    pub temp: isize,
    pub replace: bool,
    pub clear: Option<isize>,
}

impl CopyCell {
    pub(super) fn of(steps: &[Step], i: usize) -> Option<Self> {
        let set = *steps.get(i + 1)?;
        let replace = set.action == Action::Set(0) && set.by != 0;
        let step = if replace { *steps.get(i + 2)? } else { set };
        let Action::Split { end, first, second } = step.action else {
            return None;
        };
        let from = if replace { set.by + step.by } else { step.by };
        let a = from + first as isize;
        let b = from + second as isize;
        if replace && !((a == 0 && b == set.by) || (b == 0 && a == set.by)) {
            return None;
        }
        let restore = *steps.get(end + 1)?;
        let temp = from + restore.by;
        let to = if temp == a {
            b
        } else if temp == b {
            a
        } else {
            return None;
        };
        let Action::Move { end, to: dest } = restore.action else {
            return None;
        };
        if temp + dest as isize != from {
            return None;
        }
        if !replace && temp != 0 {
            return None;
        }
        let (end, clear) = match steps.get(end + 1) {
            Some(&Step {
                by,
                action:
                    Action::IfClear {
                        end: finish,
                        to: offset,
                    },
            }) if replace && temp + by == to => (finish, Some(to + offset as isize)),
            _ => (end, None),
        };
        Some(Self {
            from,
            to,
            temp,
            end,
            replace,
            clear,
        })
    }
}

/// A short sequence of scans and additions. Each motion preserves the
/// source offset needed to report an error at either edge of the tape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Walk {
    pub end: usize,
    pub back: Motion,
    pub body: Travel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Motion {
    pub by: isize,
    pub offset: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Change(pub Motion, pub u32);

/// Move to the first test, then change the cell and stride until zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Search(pub Motion, pub Motion, pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Travel {
    Before(Change, Search),
    Around(Change, Search, Change),
    Pair(Search, Search, Change, Change),
}

impl Walk {
    pub(super) fn of(program: &Program, start: usize, end: usize) -> Option<Self> {
        let motion = |i: usize| Motion {
            by: program.steps[i].by,
            offset: program.offset(i),
        };
        let change = |i: usize| {
            let Action::Add(n) = program.steps[i].action else {
                return None;
            };
            Some(Change(motion(i), n))
        };
        let scan = |i: usize| {
            let Action::Scan { end, change } = program.steps[i].action else {
                return None;
            };
            Some((Search(motion(i), motion(end), change), end + 1))
        };
        let body = if let Some(first) = change(start + 1) {
            let (search, i) = scan(start + 2)?;
            if i == end {
                Travel::Before(first, search)
            } else if i + 1 == end {
                Travel::Around(first, search, change(i)?)
            } else {
                return None;
            }
        } else {
            let (a, i) = scan(start + 1)?;
            let (b, j) = scan(i)?;
            if j + 2 != end {
                return None;
            }
            Travel::Pair(a, b, change(j)?, change(j + 1)?)
        };
        Some(Self {
            end,
            back: motion(end),
            body,
        })
    }
}
