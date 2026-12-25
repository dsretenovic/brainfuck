//! The engine takes shortcuts, so its results are compared with those of an
//! interpreter that takes none, on thousands of random programs. They're the
//! same ones every time.

use std::num::NonZeroUsize;

use turbofuck::machine::{self, CellSize, Eof, Settings, Stop};
use turbofuck::program::Program;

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

fn compare(source: &[u8], input: &[u8], settings: &Settings, patience: usize) -> Option<Ending> {
    let expected = run_plainly(source, input, settings, patience)?;
    let program = Program::parse(source).unwrap();
    let mut output = Vec::new();
    let ending = match machine::run(&program, settings, &mut &input[..], &mut output) {
        Ok(()) => Ending::Finished,
        Err(Stop::BeforeTape(offset)) => Ending::BeforeTape(offset),
        Err(Stop::AfterTape(offset)) => Ending::AfterTape(offset),
        Err(stop) => panic!("{stop:?}"),
    };
    assert_eq!(
        (output, ending),
        expected,
        "{} with {input:?} and {settings:?}",
        String::from_utf8_lossy(source)
    );
    Some(expected.1)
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

        let Some(ending) = compare(&source, &input, &settings, PATIENCE) else {
            continue;
        };
        compared += 1;
        stopped += usize::from(ending != Ending::Finished);
    }
    // Otherwise the comparison would say little.
    assert!(compared > PROGRAMS / 2, "only {compared} programs ended");
    assert!(stopped > PROGRAMS / 20, "only {stopped} left the tape");
    assert!(compared - stopped > PROGRAMS / 5, "{stopped} left the tape");
    println!("{compared} programs ended, {stopped} of them by leaving the tape");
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
