//! The engine takes shortcuts, so its results are compared with those of an
//! interpreter that takes none, on thousands of random programs. They're the
//! same ones every time.

use std::io::{self, Write};
use std::num::NonZeroUsize;

use turbofuck::machine::{self, CellSize, Eof, Output, Room, Settings, Stop};
use turbofuck::program::{Patience, Program};

const PROGRAMS: usize = 20_000;
/// Many random programs never end. This is how many commands each may run.
const PATIENCE: usize = 2_000;

#[derive(Debug, Eq, PartialEq)]
enum Ending {
    Finished,
    BeforeTape(usize),
    AfterTape(usize),
}

/// Runs a program one command at a time. Returns what it printed and how it
/// ended, or nothing if it ran out of patience.
fn run_plainly(
    source: &[u8],
    input: &[u8],
    settings: &Settings,
    patience: usize,
) -> Option<(Vec<u8>, Ending)> {
    let largest: u64 = match settings.cell_size {
        CellSize::Bits8 => 0xff,
        CellSize::Bits16 => 0xffff,
        CellSize::Bits32 => 0xffff_ffff,
    };
    let last = settings.tape.get() - 1;
    let mut cells = vec![0; settings.tape.get()];
    let mut input = input.iter();
    let mut output = Vec::new();
    let (mut at, mut pointer) = (0, 0);
    for _ in 0..patience {
        let Some(command) = source.get(at) else {
            return Some((output, Ending::Finished));
        };
        let cell = cells[pointer];
        match command {
            b'>' if pointer < last => pointer += 1,
            b'>' if settings.wrap => pointer = 0,
            b'>' => return Some((output, Ending::AfterTape(at))),
            b'<' if pointer > 0 => pointer -= 1,
            b'<' if settings.wrap => pointer = last,
            b'<' => return Some((output, Ending::BeforeTape(at))),
            b'+' if cell == largest => cells[pointer] = 0,
            b'+' => cells[pointer] = cell + 1,
            b'-' if cell == 0 => cells[pointer] = largest,
            b'-' => cells[pointer] = cell - 1,
            b'.' => output.push((cell % 256) as u8),
            b',' => match (input.next(), settings.eof) {
                (Some(&byte), _) => cells[pointer] = u64::from(byte),
                (None, Eof::Zero) => cells[pointer] = 0,
                (None, Eof::MinusOne) => cells[pointer] = largest,
                (None, Eof::Unchanged) => {}
            },
            b'[' if cell == 0 => {
                let mut depth = 1;
                while depth > 0 {
                    at += 1;
                    depth += i32::from(source[at] == b'[') - i32::from(source[at] == b']');
                }
            }
            b']' if cell != 0 => {
                let mut depth = 1;
                while depth > 0 {
                    at -= 1;
                    depth += i32::from(source[at] == b']') - i32::from(source[at] == b'[');
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// Output with room for up to three bytes, sometimes none, that the engine fills
/// by itself.
struct Printed {
    room: &'static Room,
    bytes: *mut u8,
    all: Vec<u8>,
}

impl Printed {
    fn new() -> Self {
        thread_local! {
            // One program after the other uses it.
            static ROOM: (&'static Room, *mut u8) =
                (Box::leak(Box::new(Room::none())), Box::leak(Box::new([0; 3])).as_mut_ptr());
        }
        let (room, bytes) = ROOM.with(|&place| place);
        let mut printed = Self {
            room,
            bytes,
            all: Vec::new(),
        };
        printed.clear();
        printed
    }

    fn clear(&mut self) {
        let end = self.bytes.wrapping_add(self.all.len() % 4);
        // SAFETY: that's at most all of them, and nothing else uses them.
        unsafe { self.room.open(self.bytes, end) };
    }

    fn take(&mut self) {
        let count = self.room.next().addr() - self.bytes.addr();
        // SAFETY: the engine has filled these.
        let bytes = unsafe { std::slice::from_raw_parts(self.bytes, count) };
        self.all.extend_from_slice(bytes);
        self.clear();
    }
}

impl Write for Printed {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.take();
        self.all.extend_from_slice(bytes);
        self.clear();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.take();
        Ok(())
    }
}

impl Output for Printed {
    fn room(&self) -> &'static Room {
        self.room
    }
}

fn compare(source: &[u8], input: &[u8], settings: &Settings, patience: usize) -> Option<Ending> {
    let expected = run_plainly(source, input, settings, patience)?;
    // Work the loops out before the first step, or on the way with a stop at
    // every jump or now and then. With more steps that never run, the program
    // goes on for longer with only some of its loops worked out.
    let longer = [source, b"[-][", &b".>".repeat(30), b"]"].concat();
    let at_once = Patience {
        steps: 0,
        times: 0,
        extra: 0,
        draft: 0,
        worth: 0,
        first: 0,
        rounds: 0,
    };
    let every_jump = Patience {
        steps: 1,
        times: 1,
        ..at_once
    };
    let on_the_way = Patience {
        steps: 1 + ((7 * source.len() + input.len()) % 61) as u32,
        times: (source.len() % 3) as u32,
        ..at_once
    };
    // Compile loops right after their first round, when little is known about the
    // loops in them, or once they've run for a while.
    let later = Patience {
        draft: 1 + (source.len() % 7) as u32,
        worth: [2, 16, 64, 200][(source.len() + input.len()) % 4],
        first: [0, 0, 100, 1000][source.len() % 4],
        rounds: (source.len() % 3) as u32,
        ..at_once
    };
    // Or never.
    let only_a_draft = Patience {
        worth: 1 << 30,
        ..at_once
    };
    for (source, patience, jit) in [
        (source, at_once, false),
        (&longer, every_jump, false),
        (source, on_the_way, false),
        (source, at_once, true),
        (source, later, true),
        (source, only_a_draft, true),
    ] {
        let settings = &Settings { jit, ..*settings };
        let mut program = Program::parse(source).unwrap();
        program.patience = patience;
        let mut output = Printed::new();
        let ending = match machine::run(&mut program, settings, &mut &input[..], &mut output) {
            Ok(()) => Ending::Finished,
            Err(Stop::BeforeTape(offset)) => Ending::BeforeTape(offset),
            Err(Stop::AfterTape(offset)) => Ending::AfterTape(offset),
            Err(stop) => panic!("{stop:?}"),
        };
        assert_eq!(
            (output.all, ending),
            expected,
            "{} with {input:?}, {settings:?} and {patience:?}",
            String::from_utf8_lossy(source)
        );
    }
    Some(expected.1)
}

/// This loop moves left by one cell per round. After thousands of rounds it has
/// its own routine, and that has to stop where a round begins with a move right
/// and a search that runs off the tape.
#[test]
fn a_routine_can_hand_over_to_a_block_at_the_edge_of_the_tape() {
    let source = [&[b'>'; 12_000][..], b"+>+<[>[<]+>+>+<<]"].concat();
    let ending = compare(&source, b"", &Settings::default(), 10_000_000);
    assert_eq!(ending, Some(Ending::BeforeTape(12_007)));
}

/// The engine looks at only so many commands at once.
#[test]
fn a_long_way_without_loops_ends_where_the_tape_does() {
    for size in [10, 1_023, 1_024, 1_025, 5_000] {
        let settings = &Settings {
            tape: NonZeroUsize::new(size).unwrap(),
            ..Settings::default()
        };
        let there = [&b",>".repeat(4_000)[..], &b"<.".repeat(4_000)].concat();
        let ending = compare(&there, b"input", settings, 100_000);
        let expected = if size > 4_000 {
            Ending::Finished
        } else {
            Ending::AfterTape(2 * size - 1)
        };
        assert_eq!(ending, Some(expected));
    }
}

/// Loops around this many commands take jumps that are too long for one
/// instruction.
#[test]
fn large_programs_do_the_same_as_their_commands() {
    let (mut random, _) = start(0x6c61_7267_6521_2121);
    for _ in 0..3 {
        let mut source = b">".repeat(10);
        random.large(1, &mut source);
        let ending = compare(&source, b"", &Settings::default(), 100_000_000);
        assert_eq!(ending, Some(Ending::Finished));
    }
}

/// The usual ways to divide, and a few loops that are almost the same.
const DIVISIONS: [&[u8]; 12] = [
    b"[->-[>+>>]>[+[-<+>]>+>>]<<<<<]",
    b"[->-[>+>>]>[[-<+>]+>+>>]<<<<<]",
    b"[->>+<-[>>>]>[[<+>-]>+>>]<<<<<]",
    b"[->+>-[>+>>]>[+[-<+>]>+>>]<<<<<<]",
    b"[->-[>+>>]>[+[-<+>]>+>>]<<<<<]",
    b"[->-[>+>>]>[[-<+>]+>+>>]<<<<<]",
    b"[->>+<-[>>>]>[[<+>-]>+>>]<<<<<]",
    b"[->+>-[>+>>]>[+[-<+>]>+>>]<<<<<<]",
    b"[- > -[>+>>] > [+[-<+>] >+>>] <<<<<]",
    b"[->-[>+>>]>[+[-<+>]>++>>]<<<<<]",
    b"[->-[>>>]>[+[-<+>]>+>>]<<<<<]",
    b"[->+>-[>+>>]>[[-<+>]>+>>]<<<<<<]",
];

/// A small random number generator (xorshift64*), so runs can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as usize) % limit
    }

    fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.below(choices.len())]
    }

    /// One command, up to three times.
    fn repeat(&mut self, commands: &[u8], source: &mut Vec<u8>) {
        let command = self.pick(commands);
        source.extend(std::iter::repeat_n(command, 1 + self.below(3)));
    }

    /// A loop that adds to cells around it, such as `[->++<]`. Now and then it
    /// doesn't come back to its cell, or counts by more than 1.
    fn adding_loop(&mut self, source: &mut Vec<u8>) {
        let count = self.pick(b"---+");
        source.extend([b'[', count]);
        if self.below(4) == 0 {
            source.push(count);
        }
        let mut distance = 0_isize;
        for _ in 0..self.below(4) {
            let by = self.pick(&[-3, -2, -1, 1, 1, 2, 3]);
            distance += by;
            let command = if by < 0 { b'<' } else { b'>' };
            source.extend(std::iter::repeat_n(command, by.unsigned_abs()));
            self.repeat(b"+-", source);
        }
        if self.below(8) > 0 {
            let command = if distance > 0 { b'<' } else { b'>' };
            source.extend(std::iter::repeat_n(command, distance.unsigned_abs()));
        }
        source.push(b']');
    }

    /// A loop that hands a value on until a cell takes it back, like `[-<+]`. Now
    /// and then it takes back another one.
    fn hunt(&mut self, source: &mut Vec<u8>) {
        let (give, take) = self.pick(&[(b'-', b'+'), (b'+', b'-')]);
        let count = 1 + self.below(3);
        let by = match self.below(16) {
            // Only a few of these stay within the cells after the tape.
            0 => self.pick(&[-1025, -1024, -500, 500, 1024, 1025]),
            _ => self.pick(&[-9, -4, -3, -2, -1, -1, 1, 1, 2, 3, 4, 9]),
        };
        source.push(b'[');
        source.extend(std::iter::repeat_n(give, count));
        self.shift(by, source);
        let other = usize::from(self.below(16) == 0);
        source.extend(std::iter::repeat_n(take, count + other));
        source.push(b']');
    }

    /// Moves by a distance and returns it.
    fn shift(&mut self, by: isize, source: &mut Vec<u8>) -> isize {
        let command = if by < 0 { b'<' } else { b'>' };
        source.extend(std::iter::repeat_n(command, by.unsigned_abs()));
        by
    }

    /// A loop out of the pieces the engine runs in one go: additions, clears,
    /// moves, copies, conditions, searches and smaller loops of this kind.
    fn small_loop(&mut self, depth: usize, source: &mut Vec<u8>) {
        source.push(b'[');
        if self.below(3) > 0 {
            source.push(b'-');
        }
        let stride = self.pick(&[0, 0, 0, -9, -3, -2, -1, 1, 2, 3, 4, 9]);
        let mut distance = 0;
        for _ in 0..self.below(5) {
            let by = self.pick(&[-3, -2, -1, 0, 1, 2, 3]);
            distance += self.shift(by, source);
            match self.below(10) {
                0 | 1 => self.repeat(b"+-", source),
                2 => source.extend(b"[-]"),
                // Moves along the way of the loop, or to any cell nearby.
                3..=5 => {
                    let near = self.pick(&[-2, -1, 1, 2, 3]);
                    let to = self.pick(&[stride, -stride, near]);
                    let to = if to == 0 { near } else { to };
                    source.extend(b"[-");
                    self.shift(to, source);
                    self.repeat(b"++-", source);
                    self.shift(-to, source);
                    source.push(b']');
                }
                6 => source.extend(self.pick(&[
                    &b"[->+>+<<]>>[-<<+>>]<<"[..],
                    b"[[-]>+<]",
                    b"[->>[-]<<]",
                    b"[>[-]<[-]]",
                    b"[+>-]",
                    b"[-<<+]",
                ])),
                7 => {
                    let far = self.pick(&[-70, 70, 300]);
                    let by = self.pick(&[-9, -4, -3, -2, -1, 1, 2, 3, 4, 5, 9, far]);
                    source.push(b'[');
                    if self.below(4) == 0 {
                        source.push(self.pick(b"+-"));
                    }
                    self.shift(by, source);
                    if self.below(8) == 0 {
                        source.push(b' ');
                        self.shift(by.signum(), source);
                    }
                    source.push(b']');
                }
                _ if depth > 0 => self.small_loop(depth - 1, source),
                _ => {}
            }
        }
        if self.below(8) > 0 {
            self.shift(stride - distance, source);
        }
        source.push(b']');
    }

    /// A loop that changes more cells than a processor has registers.
    fn wide_loop(&mut self, depth: usize, source: &mut Vec<u8>) {
        source.extend_from_slice(b"[-");
        let (most, cells) = self.pick(&[(8, 30), (30, 30), (90, 30), (90, 70)]);
        let mut at = 0;
        for _ in 0..1 + self.below(most) {
            let to = 1 + self.below(cells) as isize;
            self.shift(to - at, source);
            at = to;
            match self.below(9) {
                0..=3 => self.repeat(b"+-", source),
                4 => source.extend_from_slice(b"[-]"),
                5 => source.extend_from_slice(b"[-]+"),
                6 if self.below(4) == 0 => source.push(b'.'),
                7 if depth > 0 && self.below(8) == 0 => self.wide_loop(depth - 1, source),
                _ => {
                    let other = 1 + self.below(cells) as isize - at;
                    if other != 0 {
                        source.extend_from_slice(b"[-");
                        self.shift(other, source);
                        self.repeat(b"++-", source);
                        self.shift(-other, source);
                        source.push(b']');
                    }
                }
            }
        }
        self.shift(-at, source);
        source.push(b']');
    }

    /// A loop that counts its cell down to 0 and changes the next four of a row.
    fn counted_loop(&mut self, spread: isize, source: &mut Vec<u8>) {
        source.extend_from_slice(b"[-");
        for _ in 0..1 + self.below(5) {
            let at = 1 + self.below(4) as isize;
            self.shift(at * spread, source);
            match self.below(6) {
                0 => self.repeat(b"+-", source),
                1 => source.extend_from_slice(b"[-]"),
                // Loops that stay within the row.
                2 if at == 1 && spread == 1 => source.extend_from_slice(self.pick(&[
                    &b"[->+>++<<]"[..],
                    b"[->[->+>+<<]>>[-<<+>>]<<<]",
                    b"[>[->+<]<-]",
                ])),
                _ => {
                    let to = (1 + self.below(4) as isize - at) * spread;
                    if to != 0 {
                        source.extend_from_slice(b"[-");
                        self.shift(to, source);
                        self.repeat(b"++-", source);
                        self.shift(-to, source);
                        source.push(b']');
                    }
                }
            }
            self.shift(-at * spread, source);
        }
        source.push(b']');
    }

    /// Changes to a few cells, some of them on the way of the searches around
    /// them. Leaves the pointer where it was.
    fn changes(&mut self, stride: isize, source: &mut Vec<u8>) {
        for _ in 0..self.below(4) {
            let near = self.pick(&[-2, -1, 1, 2]);
            let by = self.pick(&[0, 0, stride, -stride, -2 * stride, near, stride + near]);
            self.shift(by, source);
            source.extend_from_slice(self.pick(&[
                &b"+"[..],
                b"+",
                b"-",
                b"++",
                b"[-]",
                b"[-]+",
                b"[->+<]",
                b"[-<<+>>]",
            ]));
            self.shift(-by, source);
        }
    }

    /// A loop that divides, or one that looks a lot like it. Most of the time its
    /// cells hold what it needs.
    fn division(&mut self, source: &mut Vec<u8>) {
        let numbers: [&[u8]; 8] = [b"+", b"++", b"+++", b"++++++", b"+++++++", b"-", b"--", b""];
        // The number, the divisor, the remainder, the quotient, and zeros. Some may
        // be beyond the end of the tape.
        let cells = self.pick(&[7, 7, 7, 7, 2, 3, 4, 5]);
        for cell in 0..cells {
            if self.below(12) > 0 {
                source.extend_from_slice(b"[-]");
                let choices = [8, 6, 3, 8, 1, 1, 1][cell];
                if choices > 1 {
                    source.extend_from_slice(numbers[self.below(choices)]);
                }
            }
            source.push(b'>');
        }
        source.extend(b"<".repeat(cells));
        if self.below(4) == 0 {
            // A large number.
            source.extend_from_slice(b"<[-]++++++[->+++++++<]>");
        }
        if self.below(4) == 0 {
            // More cells than there are registers.
            let count = 10 + self.below(20);
            source.extend(b"<+".repeat(count));
            source.extend(b">".repeat(count));
        }
        let division = self.pick(&DIVISIONS);
        if self.below(2) == 0 {
            source.extend_from_slice(b"<[-]++[->");
            source.extend_from_slice(division);
            source.extend_from_slice(b"<]>");
        } else {
            source.extend_from_slice(division);
            self.changes(1, source);
        }
    }

    /// Changes to some cells, by their distance from the pointer and from each
    /// other. Some are in conditions or loops. Leaves the pointer where it was.
    fn distant(&mut self, cells: &[isize], depth: usize, source: &mut Vec<u8>) {
        let mut at = 0;
        for _ in 0..2 + self.below(5) {
            let to = self.pick(cells);
            self.shift(to - at, source);
            at = to;
            match self.below(if depth > 0 { 9 } else { 6 }) {
                0 => source.extend_from_slice(b"[-]"),
                1 => {
                    source.extend_from_slice(b"[-]");
                    self.repeat(b"+-", source);
                }
                2 => self.repeat(b"+-", source),
                3 => source.push(self.pick(b"..,")),
                4 | 5 => {
                    source.extend_from_slice(b"[-");
                    for _ in 0..1 + self.below(2) {
                        // To itself is no use.
                        let by = match self.pick(cells) {
                            0 => 1,
                            by => by,
                        };
                        self.shift(by, source);
                        if self.below(4) == 0 {
                            source.extend_from_slice(b"[-]");
                        }
                        self.repeat(b"+", source);
                        self.shift(-by, source);
                    }
                    source.push(b']');
                }
                6 => {
                    source.extend_from_slice(b"[-");
                    self.distant(cells, depth - 1, source);
                    source.push(b']');
                }
                _ => {
                    source.push(b'[');
                    self.distant(cells, depth - 1, source);
                    source.extend_from_slice(b"[-]]");
                }
            }
        }
        self.shift(-at, source);
    }

    /// Searches back and forth along a row of cells, with changes in between,
    /// often in a loop that ends where it began.
    fn row(&mut self, source: &mut Vec<u8>) {
        let far = self.pick(&[-70, 70]);
        let stride = self.pick(&[-9, -3, -2, -1, 1, 2, 3, 4, 9, far]);
        let looped = self.below(3) > 0;
        if looped {
            source.push(b'[');
        }
        for _ in 0..1 + self.below(2) {
            let start = self.pick(&[0, 0, stride, 1]);
            self.shift(start, source);
            source.push(b'[');
            match self.below(4) {
                // A loop that fills the cells it passes.
                0 => source.extend_from_slice(b"[-]+"),
                1 => {
                    self.shift(1, source);
                    source.push(b'+');
                    self.shift(-1, source);
                }
                _ => {}
            }
            self.shift(stride, source);
            source.push(b']');
            if self.below(2) == 0 {
                self.changes(stride, source);
            }
            let back = self.pick(&[0, -stride, -stride, -2 * stride, -3 * stride]);
            self.shift(back, source);
            source.push(b'[');
            if self.below(3) == 0 {
                // Move a value from each stop to the one before.
                let cell = self.pick(&[1, 1, 2, -1]);
                self.shift(cell, source);
                source.extend(b"[-");
                self.shift(stride, source);
                source.push(b'+');
                self.shift(-stride, source);
                source.push(b']');
                self.shift(-cell, source);
            }
            self.shift(-stride, source);
            source.push(b']');
            self.changes(stride, source);
        }
        if looped {
            let shift = self.pick(&[stride, stride, stride, 0, 1]);
            self.shift(shift, source);
            source.extend_from_slice(self.pick(&[&b"-"[..], b"-", b"-", b"+", b""]));
            source.push(b']');
        }
    }

    /// Now and then adds to a cell nearby, or to one that a search may look at.
    fn additions(&mut self, stride: isize, source: &mut Vec<u8>) {
        while self.below(3) == 0 {
            let near = self.pick(&[-2, -1, 1, 2]);
            let by = self.pick(&[near, near, near, 0, stride, -stride, stride + near]);
            self.shift(by, source);
            self.repeat(b"+-", source);
            self.shift(-by, source);
        }
    }

    /// A loop that searches its way out along a few rows of cells and back, and
    /// adds to cells on the way. Most rounds end where they began.
    fn lap(&mut self, source: &mut Vec<u8>) {
        let way = self.pick(&[-1, 1]);
        let stride = way * self.pick(&[1, 2, 3, 3, 8]);
        // From the end of each search to where the next one begins.
        let gaps: Vec<_> = (0..1 + self.below(3))
            .map(|_| way * self.pick(&[1, 2, 2, 4, 4, 5, -1]))
            .collect();
        // Clear the cells before the rows, where the ways back end.
        for &gap in &gaps {
            self.shift(gap - stride, source);
            if self.below(8) > 0 {
                source.extend(b"[-]");
            }
            self.shift(stride, source);
            source.push(b'[');
            self.shift(stride, source);
            source.push(b']');
        }
        for looped in [false, true] {
            let count = self.pick(&[&b"-"[..], b"-", b"-", b"+", b"---", b"+++++", b"--"]);
            let first = looped && self.below(2) == 0;
            if looped {
                if self.below(4) == 0 {
                    // It's clear how many rounds there are.
                    source.extend_from_slice(b"[-]");
                    source.extend(std::iter::repeat_n(b'+', 1 + self.below(4)));
                }
                source.push(b'[');
                if first {
                    source.extend(count);
                }
                for &gap in &gaps {
                    self.additions(stride, source);
                    self.shift(gap, source);
                    source.push(b'[');
                    self.shift(stride, source);
                    source.push(b']');
                }
            }
            for &gap in gaps.iter().rev() {
                if looped {
                    self.additions(stride, source);
                }
                self.shift(-stride, source);
                source.push(b'[');
                self.shift(-stride, source);
                source.push(b']');
                self.shift(stride - gap, source);
            }
            if looped {
                if !first {
                    source.extend(count);
                }
                source.push(b']');
            }
        }
    }

    /// Loops around thousands of changes, with up to two rounds each.
    fn large(&mut self, depth: usize, source: &mut Vec<u8>) {
        // The changes don't reach the cells that count the rounds.
        let counter = 10 * (depth as isize + 1);
        for _ in 0..3 {
            self.shift(counter, source);
            source.extend(b"[-]");
            source.extend(std::iter::repeat_n(b'+', self.below(3)));
            source.push(b'[');
            self.shift(-counter, source);
            for _ in 0..if depth > 0 { 1 } else { 9_000 } {
                match self.below(8) {
                    _ if depth > 0 => self.large(depth - 1, source),
                    0 => source.extend_from_slice(self.pick(&[&b"."[..], b"[-]++[>.<-]"])),
                    1 => {
                        source.push(b'[');
                        self.changes(1, source);
                        source.extend_from_slice(b"[-]]");
                    }
                    _ => self.changes(1, source),
                }
            }
            self.shift(counter, source);
            source.extend_from_slice(b"-]");
            self.shift(-counter, source);
        }
    }

    fn commands(&mut self, depth: usize, source: &mut Vec<u8>) {
        for _ in 0..1 + self.below(8) {
            match self.below(12) {
                0..=2 => self.repeat(b"+-", source),
                3..=5 => self.repeat(b">><", source),
                6 => source.push(b'.'),
                7 => source.push(b','),
                8 => source.push(b' '),
                9 => self.adding_loop(source),
                10 => {
                    source.push(b'[');
                    self.repeat(b"><", source);
                    source.push(b']');
                }
                _ if depth > 0 => {
                    source.push(b'[');
                    self.commands(depth - 1, source);
                    source.push(b']');
                }
                _ => {}
            }
        }
    }
}

#[test]
fn shortcuts_change_nothing_about_random_programs() {
    let (mut random, programs) = start(0x6272_6169_6e66_7563);
    let (mut compared, mut stopped) = (0, 0);
    for _ in 0..programs {
        let settings = Settings {
            cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
            eof: random.pick(&[Eof::Zero, Eof::MinusOne, Eof::Unchanged]),
            tape: NonZeroUsize::new(random.pick(&[1, 2, 3, 5, 10, 100])).unwrap(),
            wrap: random.pick(&[true, false]),
            ..Settings::default()
        };
        let mut source = Vec::new();
        random.commands(3, &mut source);
        // Print a few cells, so a wrong one shows.
        source.extend_from_slice(b".>.>.>.<<<<.<.");
        let input: Vec<u8> = (0..random.below(6))
            .map(|_| random.below(256) as u8)
            .collect();

        let Some(ending) = compare(&source, &input, &settings, PATIENCE) else {
            continue;
        };
        compared += 1;
        stopped += usize::from(ending != Ending::Finished);
    }
    // Otherwise the comparison would say little.
    assert!(compared > programs / 2, "only {compared} programs ended");
    assert!(stopped > programs / 20, "only {stopped} left the tape");
    assert!(compared - stopped > programs / 5, "{stopped} left the tape");
    println!("{compared} programs ended, {stopped} of them by leaving the tape");
}

/// The random numbers to begin with and how many programs to run. For a longer
/// search than the usual one, set `SEED` and `PROGRAMS`.
fn start(seed: u64) -> (Random, usize) {
    let number = |name| std::env::var(name).ok().map(|n| n.parse::<u64>().unwrap());
    let random = Random(seed + number("SEED").unwrap_or(0));
    let programs = number("PROGRAMS").map_or(PROGRAMS, |n| n as usize);
    (random, programs)
}

/// Runs random pieces of a program somewhere on a filled tape and prints what's
/// around the pointer when they end.
fn compare_pieces(seed: u64, piece: impl Fn(&mut Random, &mut Vec<u8>)) {
    let (mut random, programs) = start(seed);
    let (mut compared, mut stopped) = (0, 0);
    for _ in 0..programs {
        let size = random.pick(&[4, 12, 40, 40, 150, 150, 400]);
        let settings = Settings {
            cell_size: random.pick(&[
                CellSize::Bits8,
                CellSize::Bits8,
                CellSize::Bits16,
                CellSize::Bits32,
            ]),
            tape: NonZeroUsize::new(size).unwrap(),
            wrap: random.below(4) == 0,
            ..Settings::default()
        };
        // Fill the tape, then start somewhere on it. How many cells hold 0
        // decides whether searches are short or long.
        let mut source = b",>".repeat(size - 1);
        // Machine code leaves the last cells of a tape to the engine, so those
        // deserve a closer look.
        let far = random.pick(&[size - 1, size - 1, size.div_ceil(8)]);
        source.extend(b"<".repeat(1 + random.below(far)));
        // A loop on its own is watched for a while before it runs in one go,
        // but not one inside another. This one goes around while there's input.
        let inside = random.below(4) > 0;
        if inside {
            source.extend_from_slice(b"[-]+[,");
        }
        for _ in 0..1 + random.below(2) {
            piece(&mut random, &mut source);
        }
        if inside {
            source.extend_from_slice(b",]");
        }
        source.extend_from_slice(b"+.->.>.>.>.<<<<<.<.<.<.");
        let zeros = random.pick(&[0, 2, 5, 30]);
        let more = random.pick(&[0, 1, 4]);
        let input: Vec<u8> = (0..size + more)
            .map(|_| match random.below(zeros + 1) {
                0 if zeros > 0 => 0,
                _ => random.pick(&[1, 1, 1, 2, 3, 255]),
            })
            .collect();
        let Some(ending) = compare(&source, &input, &settings, 8_000) else {
            continue;
        };
        compared += 1;
        stopped += usize::from(ending != Ending::Finished);
    }
    assert!(compared > programs / 3, "only {compared} programs ended");
    assert!(compared - stopped > programs / 8, "{stopped} left the tape");
    println!("{compared} programs ended, {stopped} of them by leaving the tape");
}

#[test]
fn small_loops_run_in_one_go_like_their_commands() {
    compare_pieces(0x736d_616c_6c6c_6f70, |random, source| {
        random.small_loop(2, source)
    });
}

#[test]
fn loops_over_many_cells_change_all_of_them() {
    compare_pieces(0x7769_6465_6c6f_6f70, |random, source| {
        random.wide_loop(1, source);
    });
}

#[test]
fn searches_along_a_row_find_the_same_cells_with_every_shortcut() {
    compare_pieces(0x726f_7773_6f66_6365, |random, source| random.row(source));
}

#[test]
fn ways_out_and_back_do_the_same_all_at_once() {
    compare_pieces(0x6c61_7073_6c61_7073, |random, source| random.lap(source));
}

#[test]
fn values_are_handed_on_to_the_same_cells_as_by_the_commands() {
    compare_pieces(0x6861_6e64_6564_6f6e, |random, source| {
        random.changes(1, source);
        random.hunt(source);
    });
}

#[test]
fn cells_that_share_a_register_keep_their_own_values() {
    compare_pieces(0x7368_6172_6564_2121, |random, source| {
        // Simple machine code has only one register for cells that are 8 apart.
        random.distant(&[0, 0, 8, 8, -8, 16, 1, 9], 2, source);
    });
}

#[test]
fn loops_near_the_end_of_a_tape_stop_at_the_same_command() {
    compare_pieces(0x6e65_6172_656e_6421, |random, source| {
        // How many cells machine code leaves to the engine on a tape of 40, 150
        // and 400.
        let last = random.pick(&[2, 9, 9, 25]);
        let cells = [0, 0, 1, -1, last, last - 1, -last, last / 2];
        random.distant(&cells, 2, source);
    });
}

/// Machine code can rely on a check before a loop in all of its rounds. That has
/// to be true for a round that begins somewhere in the middle, too.
#[test]
fn loops_entered_in_the_middle_still_stop_at_the_end_of_the_tape() {
    // The last 9 cells of this one are up to the engine.
    let settings = Settings {
        tape: NonZeroUsize::new(150).unwrap(),
        ..Settings::default()
    };
    for start in 134..148 {
        for far in 1..12 {
            let source = [
                &b">".repeat(start)[..],
                b"<<<+>>>++++>+[-><<",
                // Four rounds, and only the third one goes far to the right.
                b"[-<[->",
                &b">".repeat(far),
                b"+<",
                &b"<".repeat(far),
                b"]<[->+<]<[->+<]>>>",
                // Each of them ends with another loop, six cells further back. The
                // engine can try the machine code there.
                b"<<<<<<[-]-[->[->+<]<]>>>>>>]",
                b">]",
            ]
            .concat();
            let ending = compare(&source, &[], &settings, 100_000);
            let stops = matches!(ending, Some(Ending::AfterTape(_)));
            assert_eq!(stops, start + far >= 150);
        }
    }
}

/// Two cells that are 8 apart share a register, too. What's known about their
/// values after a condition has to be true whether that has run or not.
#[test]
fn conditions_leave_the_same_values_whether_they_run_or_not() {
    // All of these begin and end at the first of the two cells.
    let steps: [&[u8]; 9] = [
        b"",
        b"+",
        b"-",
        b".",
        b"[-]+++",
        b">>>>>>>>+<<<<<<<<",
        b">>>>>>>>.<<<<<<<<",
        b"[->>>>>>>>+<<<<<<<<]",
        b">>>>>>>>[-<<<<<<<<+>>>>>>>>]<<<<<<<<",
    ];
    let ends: [&[u8]; 3] = [b".", b"[>>>>>>>>+++<<<<<<<<[-]]", b"[->>>>>>>>++<<<<<<<<]"];
    let settings = Settings {
        tape: NonZeroUsize::new(9).unwrap(),
        ..Settings::default()
    };
    // In each round, this reads both cells and one for the condition.
    let mut input = Vec::new();
    for first in [0, 1, 254, 255] {
        for second in [0, 1, 255] {
            input.extend([1, first, 0, second, 1, first, 1, second]);
        }
    }
    for i in 0..steps.len().pow(3) * ends.len() {
        let step = |nth: u32| steps[i / 9_usize.pow(nth) % 9];
        let source = [
            &b">>,[<<,>,>>>>>>>,<<<<<<<<"[..],
            step(0),
            b">[<",
            step(1),
            step(2),
            b">[-]]<",
            ends[i / 9_usize.pow(3)],
            b".>>>>>>>>.<<<<<<<<>>,]",
        ]
        .concat();
        let ending = compare(&source, &input, &settings, 1_000_000);
        assert_eq!(ending, Some(Ending::Finished));
    }
}

#[test]
fn random_divisions_end_with_the_same_cells() {
    compare_pieces(0x6469_7669_6465_7321, |random, source| {
        random.division(source);
    });
}

#[test]
fn divisions_do_the_same_at_once_whatever_their_cells_hold() {
    let settings = Settings {
        tape: NonZeroUsize::new(8).unwrap(),
        ..Settings::default()
    };
    for text in &DIVISIONS[..4] {
        let copies = text.starts_with(b"[->+>-");
        let cells = 6 + usize::from(copies);
        // A loop around it, so that it can be compiled, then print all cells.
        let source = [
            &b",[[-]"[..],
            &b",>".repeat(cells),
            &b"<".repeat(cells),
            text,
            &b".>".repeat(cells),
            &b"<".repeat(cells),
            b",]",
        ]
        .concat();
        for number in [0, 1, 2, 5, 6, 7, 12, 255] {
            for divisor in [0, 1, 2, 3, 6, 250, 255] {
                for remainder in [0, 1, 2, 5, 255] {
                    for zeros in [[0, 0], [1, 0], [0, 1]] {
                        let mut input = vec![1, number];
                        input.extend(copies.then_some(7));
                        input.extend([divisor, remainder, 254]);
                        input.extend(zeros);
                        input.push(1);
                        input.extend_from_within(1..=cells);
                        compare(&source, &input, &settings, 8_000);
                    }
                }
            }
        }
    }
}

/// Each of these needs a check that is easy to forget: a move beyond the cells
/// that a loop changes, or a search whose way has changed since.
#[test]
fn loops_with_a_catch_run_like_their_commands() {
    let loops: &[&[u8]] = &[
        // More moves than the change itself needs.
        b"[-<+<>]",
        b"[->+>><<]",
        b"[[>>]>><<]",
        b"[[<]<>]",
        // Ways back over cells that have changed.
        b"[<]+>-<[>]",
        b"[>]+<-<-[<]",
        b"[[>]+[<]>-]",
        b"[->[>]+[<]>]",
        b"[->>[>]<+<[<]]",
        b"[->[>]<+<[<]>]",
        b"[->[>]>+<<[<]>]",
        b"[[>]+[<]>->[-]<]",
        b"[[>]<[-]>+<<[<]>-]",
        // Two ways out and two ways back.
        b"[-[>]>[>]<[-]+[<]<[<]>]",
        b"[-[>]>[>]+[<]<+[<]>]",
        b"[-[>]>>[>]+[<]<[<]>]",
        // Values that move along the way of a search.
        b"[>]<[>[-<+>]<<]",
        b"[<<<]<<<>>>>>>[>[-<<<+>>>]>>]",
        b"[>>>]>>><<<<<<[<[->>>+<<<]<<]",
        b"[>]<<>[>[->+<]<<]",
        b"[<<]<<>>>>[<[-<<+>>]>>>]",
        // Rounds that end where they began, but don't all do the same.
        b"[+>>>[>>]<<<<[<]<+>>]",
        b"[>>+<<>>>[>>>]<<<<[<]<-><]",
        b"[->[<<<]>>>>[>]+<<]",
        b"[+>>>>[<<<]<[>>]<<->>>]",
        b"[<[<<]->>[>]>>-<<>>]",
        b"[->>[>>>]>>>[<<]>+<>>]",
        // An addition that may be to the loop's own cell.
        b"[+>[>>]<<<+>>><<<<[>>]<+><]",
        b"[+<[>>]>>[<<]<<<->>>>>[<<]>+<>]",
        b"[+>[<]<+>[<<]>>[<]>>-<<<<<]",
        b"[<[<]<+>>>>>[<]<+>[<<<]<+><]",
        // Digits, counted level by level.
        b"[->+<[->+<[->+<[-]>>+<<]]]",
        b"+[->+<[->+<[->+<[-]>>+<<]]]",
        b"[-]+++++[->+<[->+<[->+<[-]>>+<<]]]",
        b"[-]++[->+<[->+<[->+<[-]>>+<<]]]",
        b"[->+<[->+<[->+<[>[>]+[<]>[-]<]]]]",
        b"[->+>-<<[->+>-<<[->+>-<<[[-]>>[>]<[-]<[<]]]]]",
    ];
    compare_pieces(0x6361_7463_6865_7321, |random, source| {
        source.extend_from_slice(random.pick(loops));
    });
}

/// Some shortcuts only begin once a loop has run many times, and then depend on
/// what it did before. So these loops run again and again with other values.
#[test]
fn loops_that_run_often_are_remembered_correctly() {
    let (mut random, programs) = start(0x6d65_6d6f_7279_2121);
    // Each of these runs its loop a hundred times or more.
    let programs = programs / 50;
    let mut compared = 0;
    for _ in 0..programs {
        // The cells are next to each other or further apart.
        let spread = random.pick(&[1, 1, 3]);
        let settings = Settings {
            cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
            tape: NonZeroUsize::new(random.pick(&[8, 17, 18, 20, 40])).unwrap(),
            ..Settings::default()
        };
        // Each round reads the values of five cells, runs the loop on them and
        // prints what it leaves. Doubling a value before that gives larger
        // cells some that differ only in their higher bits.
        let (next, back) = (">".repeat(spread), "<".repeat(5 * spread));
        let mut source = b",[".to_vec();
        source.extend(format!("{next}[-],").repeat(5).bytes());
        source.extend_from_slice(random.pick(&[&b""[..], b">[-]<[->++<]>[-<+>]<"]));
        source.extend(format!("{back}{next}").bytes());
        random.counted_loop(spread as isize, &mut source);
        source.extend(format!(".{next}").repeat(4).bytes());
        // The last cell also shows whether there's anything in its higher bits.
        source.extend(format!(".[[-]+.-]{back},]").bytes());
        // Few different values, so they come together again, or so many that they
        // hardly ever do. Sometimes that changes on the way.
        let rounds = random.pick(&[100, 200, 400, 2_000]);
        let values: Vec<[u8; 2]> = (0..5)
            .map(|_| random.pick(&[[0, 1], [0, 128], [3, 3], [7, 7], [2, 7], [9, 200]]))
            .collect();
        let few = random.pick(&[0, rounds / 4, rounds / 2, rounds, rounds]);
        let mut input = Vec::new();
        for round in 0..rounds {
            input.push(1);
            input.extend(values.iter().map(|choices| match round < few {
                true => random.pick(choices),
                false => random.below(60) as u8,
            }));
        }
        compared += usize::from(compare(&source, &input, &settings, 2_000_000).is_some());
    }
    assert!(compared > programs / 3, "only {compared} programs ended");
}

#[test]
fn loops_with_resets_and_transfers_on_short_tapes() {
    let mut random = Random(0x6c6f_6f70_7362_6669);
    let bodies: &[&[u8]] = &[
        b"[-]++",
        b"[+]--",
        b"[->+<]",
        b"[->+>+<<]",
        b"[->[-]++<]",
        b"[->+[->+++<]>[-]<<]",
        b"[->+[->+++<]>+<<]",
        b"[->>]",
        b"[+<<]",
        b"[>+>]",
        b"[>[->+<]>>]",
        b"[->>[-<+>]>]",
        b"[-[->+<]>[->+<]>>]",
    ];
    let mut compared = 0;
    for _ in 0..5000 {
        let settings = Settings {
            cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
            tape: NonZeroUsize::new(1 + random.below(12)).unwrap(),
            wrap: random.pick(&[true, false]),
            ..Settings::default()
        };
        let mut source = b",>,>,>,<<<".to_vec();
        source.extend_from_slice(random.pick(bodies));
        source.extend_from_slice(b".>.>.>.>.>.>.>.>.>.>.>.");
        let input: [u8; 4] = std::array::from_fn(|_| random.below(6) as u8);
        compared += usize::from(compare(&source, &input, &settings, PATIENCE).is_some());
    }
    assert!(compared > 3500);
}

#[test]
fn scans_stop_at_the_first_zero_on_their_stride() {
    let mut random = Random(0x7363_616e_6e69_6e67);
    for _ in 0..500 {
        let stride = random.pick(&[1, 2, 3, 4, 7, 10]);
        let length = 12 + random.below(60);
        let (step, back) = random.pick(&[(">", "<"), ("<", ">")]);
        let step = step.repeat(stride);
        let back = back.repeat(stride);
        let start = if step.starts_with('<') {
            back.repeat(length + 1)
        } else {
            String::new()
        };
        // A marker follows the first zero. Cells between strides stay zero.
        let fill = format!("+{step}").repeat(length);
        let rewind = back.repeat(length + 1);
        let source = format!("{start}{fill}{step}+++{rewind}[{step}].{step}.");
        let settings = Settings {
            cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
            tape: NonZeroUsize::new(stride * (length + 1) + 1).unwrap(),
            ..Settings::default()
        };
        assert_eq!(
            compare(source.as_bytes(), &[], &settings, 5_000),
            Some(Ending::Finished)
        );
    }
}

#[test]
fn repeated_loops_match_after_thousands_of_back_jumps() {
    let mut random = Random(0x7265_7065_6174_6564);
    for _ in 0..32 {
        let settings = Settings {
            cell_size: random.pick(&[CellSize::Bits16, CellSize::Bits32]),
            tape: NonZeroUsize::new(random.pick(&[7, 27, 28, 29, 64])).unwrap(),
            wrap: random.pick(&[true, false]),
            ..Settings::default()
        };
        // Count down by two so the inner loop runs long enough to record.
        // Repeat from the same state, with output between runs. Some loops
        // reach beyond the recorded cells or cross a real tape boundary.
        let amount = "+".repeat(2 * (8200 + random.below(700)));
        let distance: usize = random.pick(&[1, 5, 27, 28, 29]);
        // Keep the destination distinct from both loop counters.
        let size = settings.tape.get();
        let distance = if settings.wrap
            && (distance.is_multiple_of(size) || (distance + 1).is_multiple_of(size))
        {
            size + 1
        } else {
            distance
        };
        let right = ">".repeat(distance);
        let left = "<".repeat(right.len());
        let source = format!("++[>{amount}[--{right}++{left}]{right}.[-]{left}<-]");
        assert!(compare(source.as_bytes(), &[], &settings, 2_000_000).is_some());
    }
}

/// Whether many of its rounds take the same way decides how such a loop runs,
/// and that can change after a thousand times.
#[test]
fn searches_that_run_often_end_at_the_same_cells() {
    let mut random = Random(0x7365_6172_6368_6573);
    for most in [1, 2, 3, 9] {
        let input: Vec<u8> = (0..1_500)
            .flat_map(|_| [1, random.below(most + 1) as u8])
            .collect();
        for source in [
            &b">>>>+>+>+<<<<<<,[>>,[->>[>]<+<[<]<]>>>>.<<<<<<,]"[..],
            b">>>>+>+>+<<<<<<,[>>,[->>[>]<+<<+<[<]<]>>.>.>.<<<<<<,]",
        ] {
            let settings = Settings {
                cell_size: random.pick(&[CellSize::Bits16, CellSize::Bits32]),
                ..Settings::default()
            };
            let ending = compare(source, &input, &settings, 1_000_000);
            assert_eq!(ending, Some(Ending::Finished));
        }
    }
}

/// This loop counts one cell down again and again, and another one each time that
/// one is at 0. So the cells it works with are often the same as before.
#[test]
fn rounds_that_come_again_are_skipped_correctly() {
    let mut random = Random(0x726f_756e_6473_2121);
    for _ in 0..16 {
        let settings = Settings {
            cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
            tape: NonZeroUsize::new(random.pick(&[8, 34, 100])).unwrap(),
            ..Settings::default()
        };
        let (often, seldom) = random.pick(&[(255, 40), (200, 60), (50, 200), (9, 1_200)]);
        let seldom = seldom + random.below(9);
        let seldom = match settings.cell_size {
            CellSize::Bits8 => seldom.min(255),
            _ => seldom,
        };
        let (more, most) = ("+".repeat(often), "+".repeat(seldom));
        // From the left: a 0, a 1, the two counters with a 1 in between, which
        // ends the loop, and a cell that says whether the first counter is at 0.
        let source = format!(
            ">+>{most}>+>{more}<\
             [>->[-]+>[-]<<[>-]>[>]<[-<{more}<<-[<-]<[<]>[->>-<<]+>>>>]<<]\
             <<<.>.>.>.>.>."
        );
        let ending = compare(source.as_bytes(), &[], &settings, 3_000_000);
        assert_eq!(ending, Some(Ending::Finished));
    }
}

/// The engine only looks at the end of the tape after a few steps of a search,
/// so there's a limit to how long those can be.
#[test]
fn searches_can_take_very_long_steps() {
    let mut random = Random(0x6c6f_6e67_7374_6570);
    for step in [4_095, 4_096, 4_097, 7_000] {
        for change in ["", "+", "-"] {
            let settings = Settings {
                cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
                tape: NonZeroUsize::new(30_000).unwrap(),
                ..Settings::default()
            };
            let (right, left) = (">".repeat(step), "<".repeat(step));
            // As many cells as there are, except for the first one, whose
            // neighbor counts how often to go there and back.
            let count = (settings.tape.get() - 1) / step;
            let row = format!("{right}{}", "+".repeat(50)).repeat(count);
            let source = format!(
                ">+++++<{row}[{left}]\
                 >[<{right}[{change}{right}<{right}>{left}]{left}.[{left}]>-]"
            );
            // The search to the right only ends beyond the tape.
            let ending = compare(source.as_bytes(), &[], &settings, 1_000_000);
            assert!(matches!(ending, Some(Ending::AfterTape(_))), "{ending:?}");
            // This time, the last cell is 0.
            let source = source.replace(&format!("[{left}]>["), &format!("[-]{left}[{left}]>["));
            let source = source.replace(&format!("<{right}>{left}"), "");
            let ending = compare(source.as_bytes(), &[], &settings, 1_000_000);
            assert_eq!(ending, Some(Ending::Finished));
            // Values that move along the way of a search, one after the other.
            let source = format!(
                ">+++++<{}[{left}]>[<{right}[{right}]{left}[>[-{right}+{left}]<{left}]>-]",
                format!("{right}+>++++<").repeat(count - 1)
            );
            assert!(compare(source.as_bytes(), &[], &settings, 3_000_000).is_some());
        }
    }
}

#[test]
fn moving_loops_and_copies_preserve_the_tape_and_error_locations() {
    let mut random = Random(0x6d6f_7669_6e67_6266);
    let bodies = [
        // Variants with a counter and zero, one or two independent tracks.
        "[-[->>+<<]>>]",
        "[->[-<<<<+>>>>]<[-<<<<+>>>>]<<<<]",
        "[-[->>>>+<<<<]>[->>>>+<<<<]>[->>>>+<<<<]>>]",
        // Overlapping transfers must run in order. Include non-unit factors.
        "[-[->+<]>[->+<]>>]",
        "[>[-]++>[->++>+++<<]<[->+<]>>]",
        "[>[<+++>->[-]>[-]<<]<<]",
        "[>[->+>+>+<<<]>>]",
        "[>[-<+>>+<]>[-]<<+>+>]",
        // Move to the next guard by scanning in either direction.
        "[<+>[<<<<]]",
        "[>>]+[<<]",
        "[<]---[>]",
        "[>>>]++[<<<]+[>>>]",
        "[-]>[+[->>]>+<]",
        "[>[<]>[->]<->+]",
        "[>[->+<[->>+<<[->+<]]]>>]",
        // Assignment, addition and conditional clearing through a copy.
        ">[-]>[-]<<[->+>+<<]>>[-<<+>>]",
        ">>[-]<<[->+>+<<]>>[-<<+>>]",
        ">[-]>[-]<<[->+>+<<]>>[-<<+>>]<[->>[-]<<]",
        "[[-]>++<]",
        "[->>[-]<<]",
        "[.->+<]",
    ];
    for body in bodies {
        let mut compared = 0;
        for _ in 0..300 {
            let size = 1 + random.below(24);
            let settings = Settings {
                cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
                tape: NonZeroUsize::new(size).unwrap(),
                wrap: random.pick(&[true, false]),
                ..Settings::default()
            };
            // Start anywhere on the tape, including at either end. Print
            // back towards a random edge to expose the changed cells.
            let fill = ">,".repeat(size - 1);
            let back = "<".repeat(random.below(size));
            let dump = random.pick(&["<.", ">."]).repeat(size);
            let source = format!(",{fill}{back}{body}.{dump}");
            let input: Vec<_> = (0..size)
                .map(|_| random.pick(&[0, 0, 0, 1, 2, 3, 4, 255]))
                .collect();
            compared +=
                usize::from(compare(source.as_bytes(), &input, &settings, 10_000).is_some());
        }
        assert!(compared > 100, "{body} ended only {compared} times");
    }
}

#[test]
fn nested_byte_tests_cover_every_table_entry_and_wider_cells() {
    let mut random = Random(0x6e65_7374_6564_6266);
    for cell_size in [CellSize::Bits8, CellSize::Bits16, CellSize::Bits32] {
        let settings = Settings {
            cell_size,
            tape: NonZeroUsize::new(8).unwrap(),
            ..Settings::default()
        };
        for byte in 0..=255 {
            let input = [byte, random.below(256) as u8];
            // Read back both destinations, the source and the guard.
            let source = b"+>,>,<<[>[->+<[->>+<<[->+<]]]>>>].<.<.<.<.";
            assert_eq!(
                compare(source, &input, &settings, 5000),
                Some(Ending::Finished)
            );
        }
    }
}

#[test]
fn repeated_local_loops_replay_only_matching_inputs() {
    let mut random = Random(0x6c6f_6361_6c73_6266);
    for _ in 0..100 {
        let settings = Settings {
            cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
            tape: NonZeroUsize::new(random.pick(&[4, 8, 9, 16])).unwrap(),
            ..Settings::default()
        };
        let mut input = vec![30];
        for _ in 0..30 {
            input.extend_from_slice(&[
                1 + random.below(2) as u8,
                random.below(3) as u8,
                random.below(2) as u8,
            ]);
        }
        let source = b",[>,>,>,<<[->[->+<]<]>>.<.<.<-]";
        assert_eq!(
            compare(source, &input, &settings, 10_000),
            Some(Ending::Finished)
        );
    }
}

#[test]
fn returning_scans_stop_at_the_turn_if_the_addition_wraps_to_zero() {
    let mut random = Random(0x7265_7475_726e_6266);
    for _ in 0..100 {
        let settings = Settings {
            cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
            tape: NonZeroUsize::new(64).unwrap(),
            wrap: random.pick(&[true, false]),
            ..Settings::default()
        };
        let fill = "+>".repeat(1 + random.below(48));
        let rewind = "<".repeat(fill.len() / 2);
        let add = "+".repeat(256);
        let source = format!(">{fill}{rewind}[>]{add}[<].<.");
        assert!(compare(source.as_bytes(), &[], &settings, 5000).is_some());
    }
}
