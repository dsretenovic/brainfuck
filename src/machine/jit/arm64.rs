//! Machine code for 64-bit ARM processors.
//!
//! The compiler works with the names below and leaves the choice of
//! instructions to this file. A register holds a cell's value in its low bits.
//! The bits above the size of a cell can be anything, unless it's trimmed.

use std::ops::Range;

/// A register for the value of a cell, or for a place on the tape.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Register(u8);

impl Register {
    /// How many there are.
    pub const COUNT: usize = 19;
    /// Those from here on keep what they hold when a function is called.
    pub const KEPT: usize = 14;
    /// One more, for exchanging two of the others.
    pub const SPARE: Self = Self(17);
    /// Takes a value to a function.
    pub const PASSED: Self = Self(1);

    pub const fn new(index: usize) -> Self {
        // x0 and x1 are for calls, x16 and x17 for short-lived values. x18
        // belongs to the system and x19 to x23 are taken, see below.
        Self(if index < Self::KEPT {
            index as u8 + 2
        } else {
            (index - Self::KEPT) as u8 + 24
        })
    }

    pub const fn index(self) -> usize {
        if self.0 < 16 {
            self.0 as usize - 2
        } else {
            self.0 as usize - 24 + Self::KEPT
        }
    }
}

/// The address of the current cell.
const POINTER: u32 = 19;
/// Where the tape begins, and where it has ended.
const FIRST: u32 = 20;
const END: u32 = 21;
/// What the compiled code shares with the rest of the engine.
const SHARED: u32 = 22;
/// The room for output.
const ROOM: u32 = 23;
/// Where the counters are, where to go on after a function, and the counter of
/// the innermost loop.
const COUNTERS: u32 = 24;
const RETURN: u32 = 25;
const COUNTER: u32 = 26;
/// Takes a value to a function, or back.
const VALUE: u32 = 1;
/// For values that are only needed for an instruction or two.
const A: u32 = 16;
/// Holds 0 when read. As the first number of an addition it's the stack instead.
const ZERO: u32 = 31;

/// The conditions of conditional jumps.
const EQUAL: u32 = 0;
const DIFFERENT: u32 = 1;
const AT_LEAST: u32 = 2;
const LESS: u32 = 3;
const POSITIVE: u32 = 12;

/// How much of the stack the code needs, for the registers that belong to its
/// caller.
const FRAME: i32 = 96;

/// How many instructions away a jump with a condition can lead.
pub const REACH: usize = 1 << 18;

/// A jump to a place that isn't known yet.
#[derive(Clone, Copy, Debug)]
pub struct Jump(usize);

pub struct Assembler<'a> {
    /// Room for the code.
    code: &'a mut [u32],
    /// How many instructions there are.
    count: usize,
    /// The position of the first instruction, if there's other code before it.
    start: usize,
    /// The size of a cell in bytes, as a power of 2.
    scale: u32,
    /// Whether there was no room left, or a jump was too far for its instruction.
    pub failed: bool,
}

/// Where each round of a loop begins and with which instruction, and where the
/// code goes on after the loop.
pub struct Round {
    pub start: usize,
    pub first: u32,
    pub after: usize,
}

/// The parts of a number that one instruction can add: 12 bits, and the 12
/// bits above.
const PART: u32 = 0xfff;

impl<'a> Assembler<'a> {
    pub fn new(scale: u32, room: &'a mut [u32]) -> Self {
        Self::after(scale, 0, room)
    }

    /// For code that comes this many instructions after some other code. All
    /// positions count from the start of that.
    pub fn after(scale: u32, start: usize, room: &'a mut [u32]) -> Self {
        Self {
            code: room,
            count: 0,
            start,
            scale,
            failed: false,
        }
    }

    /// How many instructions there are, unless something went wrong.
    pub fn count(&self) -> Option<usize> {
        (!self.failed).then_some(self.count)
    }

    /// Where the next instruction goes.
    pub fn position(&self) -> usize {
        self.start + self.count
    }

    /// Lets the next instruction begin a block of 16 bytes. The processor reads
    /// code in such blocks, so a loop is faster if each round begins with one.
    pub fn align(&mut self) {
        while !self.position().is_multiple_of(4) && !self.failed {
            // nop
            self.emit(0xd503_201f);
        }
    }

    /// Forgets the instructions from here on. No jump may lead to one of them.
    pub fn go_back_to(&mut self, position: usize) {
        self.count = position - self.start;
    }

    fn emit(&mut self, instruction: u32) {
        if let Some(place) = self.code.get_mut(self.count) {
            *place = instruction;
            self.count += 1;
        } else {
            self.failed = true;
        }
    }

    /// An instruction with up to three registers.
    fn with(&mut self, instruction: u32, to: u32, a: u32, b: u32) {
        self.emit(instruction | b << 16 | a << 5 | to);
    }

    /// The number as a cell sees it, between minus and plus half its range.
    fn signed(&self, number: u32) -> i32 {
        let unused = 32 - (8 << self.scale);
        ((number << unused) as i32) >> unused
    }

    /// The number without the bits that a cell doesn't have.
    pub fn trimmed(&self, number: u32) -> u32 {
        number & (u32::MAX >> (32 - (8 << self.scale)))
    }

    fn number(&mut self, to: u32, number: u32) {
        let (low, high) = (number & 0xffff, number >> 16);
        if high == 0xffff {
            self.emit(0x1280_0000 | (!low & 0xffff) << 5 | to);
        } else if low == 0 && high != 0 {
            self.emit(0x52a0_0000 | high << 5 | to);
        } else {
            self.emit(0x5280_0000 | low << 5 | to);
            if high != 0 {
                self.emit(0x72a0_0000 | high << 5 | to);
            }
        }
    }

    fn address(&mut self, to: u32, address: usize) {
        self.emit(0xd280_0000 | (address as u32 & 0xffff) << 5 | to);
        for part in 1..4 {
            let bits = (address as u64 >> (16 * part)) as u32 & 0xffff;
            if bits != 0 {
                self.emit(0xf280_0000 | part << 21 | bits << 5 | to);
            }
        }
    }

    /// `to = from + plus`, for places on the tape.
    fn move_by(&mut self, to: u32, from: u32, plus: i64) {
        let (instruction, size) = if plus < 0 {
            (0xd100_0000, plus.unsigned_abs())
        } else {
            (0x9100_0000, plus as u64)
        };
        if size >= 1 << 24 {
            // The compiler doesn't go that far.
            self.failed = true;
            return;
        }
        let (low, high) = (size as u32 & PART, size as u32 >> 12);
        let mut from = from;
        if high != 0 {
            self.emit(instruction | 1 << 22 | high << 10 | from << 5 | to);
            from = to;
        }
        if low != 0 || from != to {
            self.emit(instruction | low << 10 | from << 5 | to);
        }
    }

    fn bytes(&self, cells: i32) -> i64 {
        i64::from(cells) << self.scale
    }

    /// A load or store of the cell at this distance. Both numbers say which:
    /// they're the instructions for distances to the right and to the left.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn access(&mut self, right: u32, left: u32, value: u32, at: i32) {
        let size = self.scale << 30;
        let bytes = self.bytes(at);
        if (0..=i64::from(PART)).contains(&i64::from(at)) {
            self.emit(right | size | (at as u32) << 10 | POINTER << 5 | value);
        } else if (-256..256).contains(&bytes) {
            self.emit(left | size | (bytes as u32 & 0x1ff) << 12 | POINTER << 5 | value);
        } else {
            // Stores can have their value in A.
            let place = Register::SPARE.0.into();
            self.move_by(place, POINTER, bytes);
            self.emit(right | size | place << 5 | value);
        }
    }

    pub fn load(&mut self, to: Register, at: i32) {
        self.access(0x3940_0000, 0x3840_0000, to.0.into(), at);
    }

    pub fn store(&mut self, from: Register, at: i32) {
        self.access(0x3900_0000, 0x3800_0000, from.0.into(), at);
    }

    /// Stores the sum of a register and a number.
    pub fn store_sum(&mut self, from: Register, plus: u32, at: i32) {
        self.sum(A, from.0.into(), plus);
        self.access(0x3900_0000, 0x3800_0000, A, at);
    }

    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    pub fn store_number(&mut self, number: u32, at: i32) {
        let value = if number == 0 { ZERO } else { A };
        if number != 0 {
            self.number(A, number);
        }
        self.access(0x3900_0000, 0x3800_0000, value, at);
    }

    pub fn set(&mut self, to: Register, number: u32) {
        self.number(to.0.into(), number);
    }

    pub fn copy(&mut self, to: Register, from: Register) {
        self.with(0x2a00_03e0, to.0.into(), 0, from.0.into());
    }

    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn sum(&mut self, to: u32, from: u32, plus: u32) {
        let plus = self.signed(plus);
        let (instruction, size) = if plus < 0 {
            (0x5100_0000, plus.unsigned_abs())
        } else {
            (0x1100_0000, plus as u32)
        };
        if size >= 1 << 24 {
            let number = if to == A || from == A {
                Register::SPARE.0.into()
            } else {
                A
            };
            self.number(number, plus as u32);
            self.with(0x0b00_0000, to, from, number);
            return;
        }
        let (low, high) = (size & PART, size >> 12);
        let mut from = from;
        if high != 0 {
            self.emit(instruction | 1 << 22 | high << 10 | from << 5 | to);
            from = to;
        }
        if low != 0 || from != to {
            self.emit(instruction | low << 10 | from << 5 | to);
        }
    }

    /// `to = from + plus`
    pub fn add(&mut self, to: Register, from: Register, plus: u32) {
        self.sum(to.0.into(), from.0.into(), plus);
    }

    /// `to = sum + from * times`
    pub fn add_times(&mut self, to: Register, sum: Register, from: Register, times: u32) {
        self.product(to, sum.0.into(), from, times);
    }

    /// `to = from * times`
    pub fn times(&mut self, to: Register, from: Register, times: u32) {
        self.product(to, ZERO, from, times);
    }

    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn product(&mut self, to: Register, sum: u32, from: Register, times: u32) {
        let times = self.signed(times);
        let (to, from, size) = (to.0.into(), from.0.into(), times.unsigned_abs());
        let instruction = if times < 0 { 0x4b00_0000 } else { 0x0b00_0000 };
        if size.is_power_of_two() {
            let shift = size.trailing_zeros();
            self.with(instruction | shift << 10, to, sum, from);
        } else if size > 1 && (size - 1).is_power_of_two() {
            // Such as 9 times: 8 times and once more.
            let shift = (size - 1).trailing_zeros();
            self.with(0x0b00_0000 | shift << 10, A, from, from);
            self.with(instruction, to, sum, A);
        } else {
            self.number(A, times as u32);
            self.emit(0x1b00_0000 | A << 16 | sum << 10 | from << 5 | to);
        }
    }

    /// `to = a + b`, also if that's more than fits in a cell. Both are trimmed.
    pub fn sum_up(&mut self, to: Register, a: Register, b: Register) {
        self.with(0x8b00_0000, to.0.into(), a.0.into(), b.0.into());
    }

    /// `to = a - b`, which are both trimmed and not less than 0.
    pub fn subtract(&mut self, to: Register, a: Register, b: Register) {
        self.with(0xcb00_0000, to.0.into(), a.0.into(), b.0.into());
    }

    /// Divides `a + b - minus`. All of them are trimmed, and so is what's left.
    pub fn divide(
        &mut self,
        [result, left]: [Register; 2],
        [a, b]: [Register; 2],
        minus: u32,
        by: Register,
    ) {
        let [result, left, a, b, by] = [result, left, a, b, by].map(|r| u32::from(r.0));
        self.with(0x8b00_0000, A, a, b);
        if minus != 0 {
            self.move_by(A, A, -i64::from(minus));
            self.move_by(by, by, -i64::from(minus));
        }
        // udiv and msub
        self.with(0x9ac0_0800, result, A, by);
        self.with(0x9b00_8000 | A << 10, left, result, by);
    }

    /// Clears the bits above the size of a cell.
    pub fn trim(&mut self, to: Register, from: Register) {
        match self.scale {
            0 => self.with(0x5300_1c00, to.0.into(), from.0.into(), 0),
            1 => self.with(0x5300_3c00, to.0.into(), from.0.into(), 0),
            _ if to != from => self.copy(to, from),
            _ => {}
        }
    }

    /// `to` is the smaller of a trimmed value and a number.
    pub fn smaller(&mut self, to: Register, from: Register, number: u32) {
        self.number(A, number);
        self.with(0x6b00_0000, ZERO, from.0.into(), A);
        self.with(0x1a80_0000 | LESS << 12, to.0.into(), from.0.into(), A);
    }

    /// `to = from - number`, or 0 if that's less. `from` is trimmed, and so is
    /// the result.
    pub fn reduce(&mut self, to: Register, from: Register, number: u32) {
        self.number(A, number);
        self.with(0x6b00_0000, A, from.0.into(), A);
        self.with(0x1a80_0000 | LESS << 12, to.0.into(), ZERO, A);
    }
}

impl Assembler<'_> {
    fn conditional(&mut self, condition: u32) -> Jump {
        self.emit(0x5400_0000 | condition);
        Jump(self.position() - 1)
    }

    /// Jumps if the sum of a register and a number is 0 for a cell, or if it
    /// isn't.
    pub fn test(&mut self, value: Register, plus: u32, trimmed: bool, zero: bool) -> Jump {
        let mut value = u32::from(value.0);
        let mut trimmed = trimmed || self.scale == 2;
        let wanted = self.trimmed(plus.wrapping_neg());
        if wanted != 0 {
            if trimmed && wanted <= PART {
                // cmp
                self.emit(0x7100_001f | wanted << 10 | value << 5);
                return self.conditional(if zero { EQUAL } else { DIFFERENT });
            }
            self.sum(A, value, plus);
            value = A;
            trimmed = self.scale == 2;
        }
        if trimmed {
            // cbz or cbnz
            self.emit(if zero { 0x3400_0000 } else { 0x3500_0000 } | value);
            return Jump(self.position() - 1);
        }
        // tst
        let mask = if self.scale == 0 {
            0x7200_1c1f
        } else {
            0x7200_3c1f
        };
        self.emit(mask | value << 5);
        self.conditional(if zero { EQUAL } else { DIFFERENT })
    }

    /// Jumps if a sum is more than fits in a cell.
    pub fn exceeds(&mut self, sum: Register) -> Jump {
        // lsr and cbnz
        let bits = 8 << self.scale;
        self.with(0xd340_fc00 | bits << 16, A, sum.0.into(), 0);
        self.emit(0xb500_0000 | A);
        Jump(self.position() - 1)
    }

    /// Jumps if a trimmed value is less than a number.
    pub fn is_below(&mut self, value: Register, number: u32) -> Jump {
        debug_assert!(number <= PART);
        self.emit(0x7100_001f | number << 10 | u32::from(value.0) << 5);
        self.conditional(LESS)
    }

    pub fn jump(&mut self) -> Jump {
        self.emit(0x1400_0000);
        Jump(self.position() - 1)
    }

    /// Lets a jump lead to the next instruction.
    pub fn land(&mut self, jump: Jump) {
        self.land_at(jump, self.position());
    }

    /// Whether a jump can go further than [`REACH`].
    fn goes_far(&self, jump: Jump) -> bool {
        // Only those without a condition do.
        matches!(self.code[jump.0 - self.start] >> 26, 0x5 | 0x25)
    }

    /// Lets a jump that has to go far lead to another one here, if it can't.
    pub fn extend(&mut self, jump: Jump) -> Jump {
        if self.goes_far(jump) {
            return jump;
        }
        self.land(jump);
        self.jump()
    }

    pub fn land_at(&mut self, jump: Jump, position: usize) {
        let distance = position as i64 - jump.0 as i64;
        let (bits, shift) = if self.goes_far(jump) {
            (26, 0)
        } else {
            (19, 5)
        };
        let instruction = &mut self.code[jump.0 - self.start];
        if distance.abs() >= 1 << (bits - 1) {
            self.failed = true;
        }
        *instruction |= (distance as u32 & ((1 << bits) - 1)) << shift;
    }
}

/// What a search along the tape needs.
impl Assembler<'_> {
    /// Moves the pointer.
    pub fn travel(&mut self, by: i32) {
        self.move_by(POINTER, POINTER, self.bytes(by));
    }

    /// Moves the pointer and looks at the cell there. The jump is taken if it's 0.
    pub fn step(&mut self, by: i32) -> Jump {
        let bytes = self.bytes(by);
        if (-256..256).contains(&bytes) {
            let size = self.scale << 30;
            self.emit(0x3840_0c00 | size | (bytes as u32 & 0x1ff) << 12 | POINTER << 5 | A);
        } else {
            self.travel(by);
            self.access(0x3940_0000, 0x3840_0000, A, 0);
        }
        self.emit(0x3400_0000 | A);
        Jump(self.position() - 1)
    }

    /// Looks at a cell. The jump is taken if it's 0.
    pub fn look(&mut self, at: i32) -> Jump {
        self.access(0x3940_0000, 0x3840_0000, A, at);
        self.emit(0x3400_0000 | A);
        Jump(self.position() - 1)
    }

    /// Looks at a cell. The jump is taken if it has this value.
    pub fn look_for(&mut self, value: u32, at: i32) -> Jump {
        self.access(0x3940_0000, 0x3840_0000, A, at);
        if value <= PART {
            self.emit(0x7100_001f | value << 10 | A << 5);
        } else {
            let wanted = Register::SPARE.0.into();
            self.number(wanted, value);
            self.with(0x6b00_0000, ZERO, A, wanted);
        }
        self.conditional(EQUAL)
    }

    /// Adds to the cell that [`Assembler::look`] has just looked at.
    pub fn change(&mut self, plus: u32, at: i32) {
        self.sum(A, A, plus);
        self.access(0x3900_0000, 0x3800_0000, A, at);
    }

    /// Jumps if a cell at one of these distances isn't on the tape, or the other
    /// way round only if both are. Nothing instead of a distance means that it
    /// surely is.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    pub fn check(&mut self, left: Option<i32>, right: Option<i32>, outside: bool) -> Option<Jump> {
        let mut place = |distance: i32, spare: u32| {
            if distance == 0 {
                return POINTER;
            }
            self.move_by(spare, POINTER, self.bytes(distance));
            spare
        };
        let condition = match (left, right) {
            (None, None) => return None,
            (None, Some(right)) => {
                let right = place(right, A);
                self.with(0xeb00_0000, ZERO, right, END);
                AT_LEAST
            }
            (Some(left), None) => {
                let left = place(left, A);
                self.with(0xeb00_0000, ZERO, left, FIRST);
                LESS
            }
            (Some(left), Some(right)) => {
                let left = place(left, A);
                let right = place(right, Register::SPARE.0.into());
                self.with(0xeb00_0000, ZERO, left, FIRST);
                // If that's fine, compare the other one. Otherwise act as if it
                // was at the end.
                self.with(0xfa40_0000 | AT_LEAST << 12 | 0x2, 0, right, END);
                AT_LEAST
            }
        };
        // Conditions come in pairs that mean the opposite of each other.
        Some(self.conditional(if outside { condition } else { condition ^ 1 }))
    }

    /// Remembers the place that's this far from the pointer.
    pub fn mark(&mut self, to: Register, at: i32) {
        self.move_by(to.0.into(), POINTER, self.bytes(at));
    }

    /// Adds a register times a number to the cell at a place.
    pub fn change_place(&mut self, place: Register, value: Register, times: u32) {
        let size = self.scale << 30;
        let place = u32::from(place.0) << 5;
        self.emit(0x3940_0000 | size | place | u32::from(Register::SPARE.0));
        self.add_times(Register::SPARE, Register::SPARE, value, times);
        self.emit(0x3900_0000 | size | place | u32::from(Register::SPARE.0));
    }

    /// Moves the pointer to a place where it was before.
    pub fn go_to(&mut self, place: Register) {
        self.with(0xaa00_03e0, POINTER, 0, place.0.into());
    }

    /// Moves the pointer to `ended` if it's at `began`, and notes there where it
    /// was.
    pub fn go_on(&mut self, began: Register, ended: Register) {
        let (began, ended) = (began.0.into(), ended.0.into());
        self.with(0xeb00_0000, ZERO, POINTER, began);
        self.with(0xaa00_03e0, began, 0, POINTER);
        self.with(0x9a80_0000 | EQUAL << 12, POINTER, ended, POINTER);
    }

    /// Notes a place that's some cells before the pointer, but not before
    /// `began`. The way there leads to the left or right.
    pub fn go_back(&mut self, to: Register, began: Register, cells: i32, left: bool) {
        self.move_by(to.0.into(), POINTER, -self.bytes(cells));
        if cells != 0 {
            let (to, began) = (to.0.into(), began.0.into());
            self.with(0xeb00_0000, ZERO, to, began);
            let condition = if left { LESS } else { AT_LEAST };
            self.with(0x9a80_0000 | condition << 12, to, to, began);
        }
    }

    /// The jump is taken if the pointer is at this place.
    pub fn is_at(&mut self, place: Register) -> Jump {
        self.with(0xeb00_0000, ZERO, POINTER, place.0.into());
        self.conditional(EQUAL)
    }

    /// Moves the pointer to a place, if that's further to the left or right.
    pub fn go_beyond(&mut self, place: Register, left: bool) {
        let place = place.0.into();
        self.with(0xeb00_0000, ZERO, place, POINTER);
        let condition = if left { LESS } else { AT_LEAST };
        self.with(0x9a80_0000 | condition << 12, POINTER, place, POINTER);
    }
}

/// Going from the engine to compiled code, and back.
impl Assembler<'_> {
    /// The first instructions. The function gets the addresses of the current
    /// cell, the first one, the one after the last, what's shared and the room
    /// for output.
    pub fn enter(&mut self) {
        // stp x29, x30, [sp, #-FRAME]! and mov x29, sp
        self.emit(0xa980_7bfd | ((-FRAME / 8) as u32 % 128) << 15);
        self.emit(0x9100_03fd);
        for pair in 0..5 {
            let (a, b) = (19 + 2 * pair, 20 + 2 * pair);
            self.emit(0xa900_03e0 | (2 + 2 * pair) << 15 | b << 10 | a);
        }
        let arguments = [POINTER, FIRST, END, SHARED, ROOM];
        for (argument, to) in arguments.into_iter().enumerate() {
            self.with(0xaa00_03e0, to, 0, argument as u32);
        }
    }

    /// Returns where the pointer is.
    pub fn finish(&mut self) {
        self.with(0xaa00_03e0, 0, 0, POINTER);
        self.exit();
    }

    /// Returns what the last function returned.
    pub fn exit(&mut self) {
        for pair in 0..5 {
            let (a, b) = (19 + 2 * pair, 20 + 2 * pair);
            self.emit(0xa940_03e0 | (2 + 2 * pair) << 15 | b << 10 | a);
        }
        // ldp x29, x30, [sp], #FRAME and ret
        self.emit(0xa8c0_7bfd | ((FRAME / 8) as u32 % 128) << 15);
        self.emit(0xd65f_03c0);
    }

    /// Like [`Assembler::enter`], and the function also gets the addresses of all
    /// counters, of the place to go on from and of the counter that's needed there.
    /// The value of the current cell is in all of these registers then.
    pub fn enter_somewhere(&mut self, registers: Range<usize>) {
        self.enter();
        self.with(0xaa00_03e0, COUNTERS, 0, 5);
        // ldr COUNTER, [x7]
        self.emit(0xb940_0000 | 7 << 5 | COUNTER);
        // The arguments are in some of these registers.
        self.with(0xaa00_03e0, A, 0, 6);
        self.load_all(registers);
        // br A
        self.emit(0xd61f_0000 | A << 5);
    }

    /// Loads the value of the current cell into some registers.
    fn load_all(&mut self, registers: Range<usize>) {
        let first = Register::new(registers.start);
        self.load(first, 0);
        for register in registers.skip(1) {
            self.copy(Register::new(register), first);
        }
    }

    /// Goes to a place that ends with [`Assembler::finish`], so the engine also
    /// gets this number.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    pub fn leave_with(&mut self, number: u32, place: usize) {
        self.number(1, number);
        let jump = self.jump();
        self.land_at(jump, place);
    }

    /// A load or store of a counter. Both numbers say which: they're the
    /// instructions for its number and for a register with that.
    fn access_counter(&mut self, number: u32, register: u32, value: u32, counter: usize) {
        let counter = counter as u32;
        if counter <= PART {
            self.emit(number | counter << 10 | COUNTERS << 5 | value);
        } else {
            let place = Register::SPARE.0.into();
            self.number(place, counter);
            self.emit(register | place << 16 | COUNTERS << 5 | value);
        }
    }

    fn load_counter(&mut self, to: u32, counter: usize) {
        self.access_counter(0xb940_0000, 0xb860_7800, to, counter);
    }

    fn store_counter(&mut self, from: u32, counter: usize) {
        self.access_counter(0xb900_0000, 0xb820_7800, from, counter);
    }

    /// Lets a loop's counter stay in a register from here on.
    pub fn hold_counter(&mut self, counter: usize) {
        self.load_counter(COUNTER, counter);
    }

    /// Puts it back.
    pub fn drop_counter(&mut self, counter: usize) {
        self.store_counter(COUNTER, counter);
    }

    /// Takes 1 from a counter, or from the one in the register.
    pub fn count_down(&mut self, counter: Option<usize>) {
        let register = if counter.is_some() { A } else { COUNTER };
        if let Some(counter) = counter {
            self.load_counter(register, counter);
        }
        // subs
        self.emit(0x7100_0400 | register << 5 | register);
        if let Some(counter) = counter {
            self.store_counter(register, counter);
        }
    }

    /// Goes on with the next round of a loop, unless the value of its cell is 0 or
    /// the counter that has just been changed is. The value is trimmed.
    pub fn next_round(&mut self, value: Register, round: usize) {
        // Compare the value with 0 if there's something left. Otherwise act as if
        // it was 0.
        let value = u32::from(value.0);
        self.emit(0x7a40_0800 | POSITIVE << 12 | value << 5 | 0x4);
        if self.position() - round < REACH / 2 {
            let again = self.conditional(DIFFERENT);
            self.land_at(again, round);
        } else {
            let done = self.conditional(EQUAL);
            let again = self.jump();
            self.land_at(again, round);
            self.land(done);
        }
    }

    /// Calls a part of the code that returns.
    pub fn call_part(&mut self, place: usize) {
        self.emit(0x9400_0000);
        self.land_at(Jump(self.position() - 1), place);
    }

    /// Lets a function run what's left of a loop, whose number has been passed,
    /// and returns. If the function returns 1, the instruction after the next one
    /// comes first, because the loop has to go on by itself, and the value of the
    /// current cell is in all of these registers. The jump is taken if it returns
    /// 0.
    pub fn call_for_round(&mut self, function: usize, registers: Range<usize>) -> Jump {
        self.with(0xaa00_03e0, RETURN, 0, 30);
        self.call_with_number(function);
        let stop = self.jump_if_nothing();
        // cmp x0, #1
        self.emit(0xf100_041f);
        let by_itself = self.conditional(EQUAL);
        self.with(0xaa00_03e0, POINTER, 0, 0);
        self.emit(0xd65f_0000 | RETURN << 5);
        self.land(by_itself);
        self.load_all(registers);
        // add x25, x25, #4
        self.emit(0x9100_1000 | RETURN << 5 | RETURN);
        self.emit(0xd65f_0000 | RETURN << 5);
        stop
    }

    /// Lets each round of a loop begin with a call: writes where the code has to
    /// go for that, instead of the first instruction, and returns the jump
    /// there.
    pub fn call_at_round(&mut self, nest: u32, call: usize, round: Round) -> u32 {
        let start = self.position();
        self.pass_number(nest);
        self.call_part(call);
        let jump = self.jump();
        self.land_at(jump, round.after);
        self.emit(round.first);
        let jump = self.jump();
        self.land_at(jump, round.start + 1);
        0x1400_0000 | (start - round.start) as u32
    }

    fn call(&mut self, function: usize) {
        self.address(A, function);
        self.emit(0xd63f_0000 | A << 5);
    }

    pub fn pass_number(&mut self, number: u32) {
        self.number(2, number);
    }

    /// Calls a function with what's shared, the pointer and the number that has
    /// just been passed.
    pub fn call_with_number(&mut self, function: usize) {
        self.with(0xaa00_03e0, 0, 0, SHARED);
        self.with(0xaa00_03e0, 1, 0, POINTER);
        self.call(function);
    }

    fn jump_if_nothing(&mut self) -> Jump {
        // cbz x0
        self.emit(0xb400_0000);
        Jump(self.position() - 1)
    }

    /// Lets a function move the pointer. It gets the place, how far to go at
    /// once, in cells, both ends of the tape and the value to look for. The code
    /// itself may leave out that many of the last cells.
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    pub fn call_to_travel(&mut self, function: usize, by: i32, wanted: u32, last: i32) {
        self.with(0xaa00_03e0, 0, 0, POINTER);
        self.number(1, by as u32);
        self.with(0xaa00_03e0, 2, 0, FIRST);
        self.move_by(3, END, self.bytes(last));
        self.number(4, wanted);
        self.call(function);
        self.with(0xaa00_03e0, POINTER, 0, 0);
    }

    /// Calls a function with the pointer and some numbers. The jump is taken if it
    /// returns 0.
    pub fn call_with_numbers(&mut self, function: usize, numbers: [u32; 3]) -> Jump {
        self.with(0xaa00_03e0, 0, 0, POINTER);
        for (register, number) in (1..).zip(numbers) {
            self.number(register, number);
        }
        self.call(function);
        self.jump_if_nothing()
    }

    /// Takes the pointer from the last function. The jump is taken if that's 0.
    pub fn arrive(&mut self) -> Jump {
        self.with(0xaa00_03e0, POINTER, 0, 0);
        self.jump_if_nothing()
    }
}

/// Input and output. Neither changes a register that holds a cell.
impl Assembler<'_> {
    /// Passes the sum of a register and a number to one of these.
    pub fn pass_sum(&mut self, from: Register, plus: u32) {
        if plus == 0 {
            self.with(0x2a00_03e0, VALUE, 0, from.0.into());
        } else {
            self.sum(VALUE, from.0.into(), plus);
        }
    }

    pub fn pass_known(&mut self, number: u32) {
        self.number(VALUE, number);
    }

    /// Prints the value that has just been passed. If there's no room for it,
    /// the jump is taken instead.
    pub fn print(&mut self) -> Jump {
        let (next, end) = (A, u32::from(Register::SPARE.0));
        // ldp next, end, [ROOM]
        self.emit(0xa940_0000 | end << 10 | ROOM << 5 | next);
        self.with(0xeb00_0000, ZERO, next, end);
        let full = self.conditional(AT_LEAST);
        // strb value, [next], #1 and str next, [ROOM]
        self.emit(0x3800_1400 | next << 5 | VALUE);
        self.emit(0xf900_0000 | ROOM << 5 | next);
        full
    }

    /// Prints the value that has just been passed, which stays where it is. This
    /// part of the code does it if there's no room.
    pub fn print_or_call(&mut self, part: usize) {
        let full = self.print();
        let printed = self.jump();
        self.land(full);
        self.call_part(part);
        self.land(printed);
    }

    /// Calls a function with what's shared and the value that has been passed,
    /// and returns. The part `keep` is from [`Assembler::keep_registers`]. The jump
    /// is taken if the function returns 0.
    pub fn call_to_print(&mut self, function: usize, keep: usize) -> Jump {
        self.with(0xaa00_03e0, RETURN, 0, 30);
        let (call, stop) = self.call_with_value(function);
        self.land_at(call, keep);
        self.emit(0xd65f_0000 | RETURN << 5);
        stop
    }

    /// Takes the next byte that's waiting to be read, or calls a function with
    /// what's shared and the value that has been passed, and returns with the new
    /// one. The jump is taken if the function returns 0.
    pub fn call_to_read(&mut self, function: usize, input: [usize; 2], keep: usize) -> Jump {
        let empty = self.take(Register::PASSED, input);
        // ret
        self.emit(0xd65f_03c0);
        self.land(empty);
        self.with(0xaa00_03e0, RETURN, 0, 30);
        let (call, stop) = self.call_with_value(function);
        self.land_at(call, keep);
        self.receive(Register::PASSED);
        self.emit(0xd65f_0000 | RETURN << 5);
        stop
    }

    /// Takes the next byte that's waiting to be read. If there's none, the jump is
    /// taken instead. The first number is where what's shared has an address, and
    /// the second one where the next byte's address is from there. The end comes
    /// right after that.
    pub fn take(&mut self, to: Register, [io, next]: [usize; 2]) -> Jump {
        let (io, next) = (io as u32 / 8, next as u32 / 8);
        self.failed |= io > PART || next >= 64;
        // ldr x0, [SHARED, io] and ldp A, end, [x0, next]
        let end = u32::from(Register::SPARE.0);
        self.emit(0xf940_0000 | io << 10 | SHARED << 5);
        self.emit(0xa940_0000 | next << 15 | end << 10 | A);
        self.with(0xeb00_0000, ZERO, A, end);
        let empty = self.conditional(EQUAL);
        // ldrb to, [A], #1 and str A, [x0, next]
        self.emit(0x3840_1400 | A << 5 | u32::from(to.0));
        self.emit(0xf900_0000 | next << 10 | A);
        empty
    }

    /// Calls a function with what's shared and the value that has just been
    /// passed. The first jump has to lead to [`Assembler::keep_registers`], and
    /// the second one is taken if the function returns 0.
    pub fn call_with_value(&mut self, function: usize) -> (Jump, Jump) {
        self.address(A, function);
        self.emit(0x9400_0000);
        (Jump(self.position() - 1), self.jump_if_nothing())
    }

    /// The last function returned one more than this value.
    pub fn receive(&mut self, to: Register) {
        self.emit(0x5100_0400 | u32::from(to.0));
    }

    /// Runs a function and then restores the registers that it can change.
    pub fn keep_registers(&mut self) {
        // stp x29, x30, [sp, #-128]!, and then x2 to x15.
        self.emit(0xa9b8_7bfd);
        for pair in 1..8 {
            let (a, b) = (2 * pair, 2 * pair + 1);
            self.emit(0xa900_03e0 | (2 * pair) << 15 | b << 10 | a);
        }
        self.with(0xaa00_03e0, 0, 0, SHARED);
        self.emit(0xd63f_0000 | A << 5);
        for pair in 1..8 {
            let (a, b) = (2 * pair, 2 * pair + 1);
            self.emit(0xa940_03e0 | (2 * pair) << 15 | b << 10 | a);
        }
        // ldp x29, x30, [sp], #128 and ret
        self.emit(0xa8c8_7bfd);
        self.emit(0xd65f_03c0);
    }
}
