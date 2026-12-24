//! The engine takes shortcuts, so its results are compared with those of an
//! interpreter that takes none, on thousands of random programs. They're the
//! same ones every time.

use std::num::NonZeroUsize;

use bfi::machine::{self, CellSize, Eof, Settings, Stop};
use bfi::program::Program;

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
fn run_plainly(source: &[u8], input: &[u8], settings: &Settings) -> Option<(Vec<u8>, Ending)> {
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
    for _ in 0..PATIENCE {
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
    let mut random = Random(0x6272_6169_6e66_7563);
    let (mut compared, mut stopped) = (0, 0);
    for _ in 0..PROGRAMS {
        let settings = Settings {
            cell_size: random.pick(&[CellSize::Bits8, CellSize::Bits16, CellSize::Bits32]),
            eof: random.pick(&[Eof::Zero, Eof::MinusOne, Eof::Unchanged]),
            tape: NonZeroUsize::new(random.pick(&[1, 2, 3, 5, 10, 100])).unwrap(),
            wrap: random.pick(&[true, false]),
        };
        let mut source = Vec::new();
        random.commands(3, &mut source);
        // Print a few cells, so a wrong one shows.
        source.extend_from_slice(b".>.>.>.<<<<.<.");
        let input: Vec<u8> = (0..random.below(6))
            .map(|_| random.below(256) as u8)
            .collect();

        let Some(expected) = run_plainly(&source, &input, &settings) else {
            continue;
        };
        let program = Program::parse(&source).unwrap();
        let mut output = Vec::new();
        let ending = match machine::run(&program, &settings, &mut &input[..], &mut output) {
            Ok(()) => Ending::Finished,
            Err(Stop::BeforeTape(offset)) => Ending::BeforeTape(offset),
            Err(Stop::AfterTape(offset)) => Ending::AfterTape(offset),
            Err(stop) => panic!("{stop:?}"),
        };
        let source = String::from_utf8(source).unwrap();
        assert_eq!(
            (output, ending),
            expected,
            "{source} with {input:?} and {settings:?}"
        );
        compared += 1;
        stopped += usize::from(expected.1 != Ending::Finished);
    }
    // Otherwise the comparison would say little.
    assert!(compared > PROGRAMS / 2, "only {compared} programs ended");
    assert!(stopped > PROGRAMS / 20, "only {stopped} left the tape");
    assert!(compared - stopped > PROGRAMS / 5, "{stopped} left the tape");
    println!("{compared} programs ended, {stopped} of them by leaving the tape");
}
