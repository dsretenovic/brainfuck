//! Reading source code.
//!
//! Which command comes next is hard to foresee, and a wrong guess takes the
//! processor longer than anything it does with the command. So this finds the
//! places where the source changes, 64 bytes at a time, and goes from one to the
//! next. Moves and additions become part of a step in the same way, whatever
//! came before them. Only brackets and I/O need a decision.

use super::{Action, Division, Program, Step, Transfer, Unmatched, index};

/// How many bytes to look at together.
const CHUNK: usize = 64;

/// A step that more commands can become part of.
#[derive(Clone, Copy)]
struct Last {
    by: i32,
    kind: Kind,
    /// What it adds, or sets its cell to. That's 0 for all others.
    amount: u32,
}

/// What such a step does, if there's one.
#[derive(Clone, Copy, Eq, PartialEq, PartialOrd)]
enum Kind {
    Nothing,
    Move,
    Add,
    Set,
}

impl Last {
    const NOTHING: Self = Self {
        by: 0,
        kind: Kind::Nothing,
        amount: 0,
    };

    fn step(self) -> Step {
        let action = match self.kind {
            Kind::Nothing | Kind::Move => Action::Stay,
            Kind::Add => Action::Add(self.amount),
            Kind::Set => Action::Set(self.amount),
        };
        Step {
            by: self.by,
            action,
        }
    }
}

/// An opening bracket whose partner hasn't come yet.
struct Open {
    step: usize,
    offset: usize,
    /// How far the moves before it lead.
    moved: i64,
}

/// Reads source code. With `OFFSETS` it also notes where each step starts there.
pub(super) struct Parser<'a, const OFFSETS: bool> {
    program: Program<'a>,
    open: Vec<Open>,
    /// How far the moves lead so far, without those in loops that have ended.
    moved: i64,
    /// The ends of the last loops that can end to the left and to the right of the
    /// cell where they began.
    moving: (usize, usize),
    unmatched: Vec<Unmatched>,
    transfer: Transfer,
    offsets: Vec<usize>,
    /// Where the last step starts.
    offset: usize,
}

impl<'a, const OFFSETS: bool> Parser<'a, OFFSETS> {
    pub fn new(source: &'a [u8]) -> Self {
        Self {
            program: Program {
                source,
                // Room for a large program only takes memory once it's used.
                steps: Vec::with_capacity(source.len().min(1 << 22)),
                ..Program::default()
            },
            // Most programs never need more, and to grow takes code from
            // somewhere else.
            open: Vec::with_capacity(64),
            moved: 0,
            moving: (0, 0),
            unmatched: Vec::new(),
            transfer: Transfer {
                adds: Vec::with_capacity(16),
                sets: Vec::with_capacity(16),
                ..Transfer::default()
            },
            offsets: Vec::new(),
            offset: 0,
        }
    }

    /// Returns the program, or every bracket that has no partner, and where the
    /// steps start.
    pub fn read(mut self) -> (Result<Program<'a>, Vec<Unmatched>>, Vec<usize>) {
        let (chunks, rest) = self.program.source.as_chunks();
        let mut last = Last::NOTHING;
        for (i, chunk) in chunks.iter().enumerate() {
            last = self.chunk(chunk, i * CHUNK, last);
        }
        let rest = std::array::from_fn(|i| rest.get(i).copied().unwrap_or(0));
        last = self.chunk(&rest, chunks.len() * CHUNK, last);
        if last.kind > Kind::Nothing {
            self.push(last.step(), self.offset);
        }
        let Self {
            program,
            open,
            mut unmatched,
            offsets,
            ..
        } = self;
        for Open { offset, .. } in open {
            unmatched.push(Unmatched {
                bracket: '[',
                offset,
            });
        }
        if unmatched.is_empty() {
            (Ok(program), offsets)
        } else {
            unmatched.sort_by_key(|bracket| bracket.offset);
            (Err(unmatched), offsets)
        }
    }

    fn push(&mut self, step: Step, offset: usize) {
        self.program.steps.push(step);
        if OFFSETS {
            self.offsets.push(offset);
        }
    }

    /// Adds the last step to the others, if `keep` says so.
    #[inline(always)]
    fn push_if(&mut self, keep: bool, last: Last) {
        // That's a lot faster than a branch.
        let steps = &mut self.program.steps;
        let count = steps.len() + usize::from(keep);
        steps.push(last.step());
        steps.truncate(count);
        if OFFSETS && keep {
            self.offsets.push(self.offset);
        }
    }

    #[inline(always)]
    fn chunk(&mut self, chunk: &[u8; CHUNK], start: usize, mut last: Last) -> Last {
        let (commands, changes) = look_at(chunk);
        let mut left = commands & changes;
        while left != 0 {
            let at = left.trailing_zeros();
            left &= left - 1;
            let count = (changes >> at >> 1).trailing_zeros().min(63 - at) as i32 + 1;
            let byte = chunk[at as usize % CHUNK];
            let offset = start + at as usize;
            if byte >= b'[' || byte | 2 == b'.' {
                last = self.act(byte, offset, last);
                continue;
            }
            let moves = byte >= b'<';
            let one = if moves {
                i32::from(byte) - i32::from(b'=')
            } else {
                i32::from(b',') - i32::from(byte)
            };
            let amount = one * count;
            self.moved += i64::from(if moves { amount } else { 0 });
            // Moves are joined only in the same direction, because the first of two
            // others can leave the tape. The sum has to fit, too.
            let sum = last.by.wrapping_add(amount);
            let joins = last.kind == Kind::Nothing
                || last.kind == Kind::Move && (last.by ^ amount) | (last.by ^ sum) >= 0;
            let begins = moves & !joins;
            self.push_if(begins, last);
            if OFFSETS && (begins || last.kind == Kind::Nothing) {
                self.offset = offset;
            }
            last = Last {
                by: match moves {
                    true if begins => amount,
                    true => sum,
                    false => last.by,
                },
                kind: match last.kind {
                    _ if moves => Kind::Move,
                    Kind::Set => Kind::Set,
                    _ => Kind::Add,
                },
                amount: if moves {
                    0
                } else {
                    last.amount.wrapping_add(amount as u32)
                },
            };
        }
        last
    }

    /// Adds a step for a bracket or I/O. A move right before it becomes part of
    /// that.
    #[inline(always)]
    fn act(&mut self, byte: u8, offset: usize, last: Last) -> Last {
        let done = last.kind > Kind::Move;
        self.push_if(done, last);
        let by = if done { 0 } else { last.by };
        let offset_of_step = if last.kind == Kind::Move {
            self.offset
        } else {
            offset
        };
        let action = match byte {
            b'[' => {
                self.open.push(Open {
                    step: self.program.steps.len(),
                    offset,
                    moved: self.moved,
                });
                Action::Open {
                    end: 0,
                    left: false,
                    right: false,
                }
            }
            b']' => {
                let Some(open) = self.open.pop() else {
                    self.unmatched.push(Unmatched {
                        bracket: ']',
                        offset,
                    });
                    return Last::NOTHING;
                };
                return self.close(open, by, offset_of_step);
            }
            b'.' => Action::Output,
            _ => Action::Input,
        };
        self.push(Step { by, action }, offset_of_step);
        Last::NOTHING
    }

    /// Ends a loop, and finds a shortcut for it.
    #[inline(never)]
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn close(&mut self, open: Open, stride: i32, offset: usize) -> Last {
        let start = open.step;
        let steps = &mut self.program.steps;
        let end = steps.len();
        let change = match steps[start + 1..] {
            [] => Some(0),
            [
                Step {
                    by: 0,
                    action: Action::Add(amount),
                },
            ] => Some(amount),
            _ => None,
        };
        if stride == 0 && matches!(change, Some(1 | u32::MAX)) {
            let by = steps[start].by;
            steps.truncate(start);
            if OFFSETS {
                self.offset = self.offsets[start];
                self.offsets.truncate(start);
            }
            return Last {
                by,
                kind: Kind::Set,
                amount: 0,
            };
        }
        let action = Action::Close(index(start));
        self.push(Step { by: stride, action }, offset);
        let program = &mut self.program;
        let left = self.moved < open.moved || self.moving.0 > start;
        let right = self.moved > open.moved || self.moving.1 > start;
        if left {
            self.moving.0 = end;
        }
        if right {
            self.moving.1 = end;
        }
        // It can go around any number of times, or not at all.
        self.moved = open.moved;
        if let Some(change) = change
            && stride != 0
        {
            let end = index(end);
            program.steps[start].action = Action::Scan { end, change };
            program.join_scans(start, stride);
        } else if let Some(to) = program.moves_to(start, end) {
            let end = index(end);
            program.steps[start].action = Action::Move { end, to };
        } else if self.transfer.work_out(program, start, end).is_some() {
            program.steps[start].action = self.transfer.as_action().unwrap_or_else(|| {
                program.transfers.push(self.transfer.clone());
                Action::Transfer(index(program.transfers.len() - 1))
            });
        } else {
            program.end_loop(start, end, (left, right));
            if let -6..=-5 = stride
                && let Some(division) = Division::of(&program.source[open.offset..])
            {
                let end = index(end);
                program.steps[start].action = Action::Divide { end, division };
            }
        }
        Last::NOTHING
    }
}

/// Which bytes are commands, and which ones differ from the one before them, with
/// a bit for each. The first byte always does, and so do all brackets and I/O.
#[inline]
#[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
fn look_at(bytes: &[u8; CHUNK]) -> (u64, u64) {
    let is = |yes: bool| u8::from(yes);
    // [ and ], or , and .
    let single = |byte: u8| is(byte & !2 == b',') | is(byte.wrapping_sub(b'[') & !2 == 0);
    let mut commands = [0; CHUNK];
    let mut changes = [1; CHUNK];
    for i in 0..CHUNK {
        let byte = bytes[i];
        commands[i] = is(byte | 2 == b'>') | is(byte.wrapping_sub(b'+') & !2 == 0) | single(byte);
    }
    for i in 1..CHUNK {
        changes[i] = is(bytes[i - 1] != bytes[i]) | single(bytes[i]);
    }
    (bits(&commands), bits(&changes))
}

/// The lowest bit of each byte.
#[inline]
fn bits(bytes: &[u8; CHUNK]) -> u64 {
    let (parts, _) = bytes.as_chunks();
    parts.iter().rev().fold(0, |bits, &part| {
        // This moves all 8 of them to the top byte.
        let part = u64::from_le_bytes(part).wrapping_mul(0x0102_0408_1020_4080);
        bits << 8 | part >> 56
    })
}
