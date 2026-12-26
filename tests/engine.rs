//! The engine without the command around it: programs, input and output are
//! all in memory.

use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::num::NonZeroUsize;

use turbofuck::machine::{self, CellSize, Eof, Output, Settings, Stop};
use turbofuck::program::{Patience, Program};

const SIZES: [CellSize; 3] = [CellSize::Bits8, CellSize::Bits16, CellSize::Bits32];

fn parse(source: &str) -> Program<'_> {
    Program::parse(source.as_bytes()).expect("the brackets match")
}

/// A program as it usually runs, and one that becomes machine code before its
/// first step.
fn both(source: &str) -> [Program<'_>; 2] {
    let mut compiled = parse(source);
    compiled.patience = Patience {
        draft: 0,
        worth: 0,
        first: 0,
        rounds: 0,
        ..Patience::default()
    };
    [parse(source), compiled]
}

/// What a program printed and how it ended.
fn run(source: &str, input: &[u8], settings: &Settings) -> (Vec<u8>, Result<(), Stop>) {
    let [usual, compiled] = both(source).map(|mut program| {
        let mut output = Vec::new();
        let result = machine::run(&mut program, settings, &mut &input[..], &mut output);
        (output, result)
    });
    assert_eq!(format!("{usual:?}"), format!("{compiled:?}"), "{source}");
    usual
}

/// What a program prints when nothing stops it.
fn output(source: &str, input: &[u8], settings: &Settings) -> Vec<u8> {
    let (output, result) = run(source, input, settings);
    assert!(result.is_ok(), "{source}: {result:?}");
    output
}

/// What a program without input prints with turbofuck's defaults.
fn prints(source: &str) -> Vec<u8> {
    output(source, b"", &Settings::default())
}

fn tape(cells: usize) -> Settings {
    Settings {
        tape: NonZeroUsize::new(cells).unwrap(),
        ..Settings::default()
    }
}

fn wrapping_tape(cells: usize) -> Settings {
    Settings {
        wrap: true,
        ..tape(cells)
    }
}

#[test]
fn every_command_does_its_job() {
    assert_eq!(prints("+++."), [3]);
    assert_eq!(prints("+++--."), [1]);
    assert_eq!(prints("+>++>+++.<.<."), [3, 2, 1]);
    assert_eq!(output(",.,.", b"hi", &Settings::default()), b"hi");
    assert_eq!(prints("+++[>++++<-]>."), [12]);
}

#[test]
fn loops_nest() {
    assert_eq!(prints("++[>+++[>++++[>+<-]<-]<-]>>>."), [2 * 3 * 4]);
    // The inner loop prints as well, so nothing here can be worked out at once.
    assert_eq!(prints("+++[>++[>+.<-]<-]"), [1, 2, 3, 4, 5, 6]);
}

#[test]
fn a_loop_is_skipped_when_its_cell_is_0() {
    assert_eq!(prints("[.+[.]-.[[]]]+."), [1]);
    assert_eq!(prints("+[>[.<]<-.]."), [0, 0]);
}

#[test]
fn a_cell_wraps_around_at_both_ends() {
    assert_eq!(prints("-.+."), [255, 0]);
    // A cell doubled this often is 0 in cells of so many bits and no more.
    for (doublings, fits) in [
        (7, [true, true, true]),
        (8, [false, true, true]),
        (15, [false, true, true]),
        (16, [false, false, true]),
        (31, [false, false, true]),
        (32, [false, false, false]),
    ] {
        let source = format!("+{}[[-]>+<]>.", "[->++<]>".repeat(doublings));
        for (cell_size, fits) in SIZES.into_iter().zip(fits) {
            let settings = Settings {
                cell_size,
                ..Settings::default()
            };
            let shown = output(&source, b"", &settings);
            assert_eq!(shown, [u8::from(fits)], "2^{doublings} in {cell_size:?}");
        }
    }
    // One more than the largest value is 0, whatever the size.
    for cell_size in SIZES {
        let settings = Settings {
            cell_size,
            ..Settings::default()
        };
        assert_eq!(output("-+[[-]>+<]>.", b"", &settings), [0]);
        assert_eq!(output("-[[-]>+<]>.", b"", &settings), [1]);
    }
}

#[test]
fn output_is_the_low_byte_of_a_larger_cell() {
    // 256 + 65: too large for one byte, which is an A.
    let source = format!("{}{}.", "+".repeat(256), "+".repeat(65));
    for cell_size in SIZES {
        let settings = Settings {
            cell_size,
            ..Settings::default()
        };
        assert_eq!(output(&source, b"", &settings), b"A");
    }
}

#[test]
fn other_characters_are_ignored() {
    let comments: Vec<u8> = (0..=255)
        .filter(|byte| !b"+-<>.,[]".contains(byte))
        .collect();
    assert_eq!(comments.len(), 248);
    let mut source = Vec::new();
    for command in b"++[>+++<-]>." {
        source.extend_from_slice(&comments);
        source.push(*command);
    }
    let mut program = Program::parse(&source).unwrap();
    let mut shown = Vec::new();
    machine::run(
        &mut program,
        &Settings::default(),
        &mut io::empty(),
        &mut shown,
    )
    .unwrap();
    assert_eq!(shown, [6]);
    assert_eq!(prints(""), []);
    assert_eq!(prints("no commands here"), []);
}

#[test]
fn every_byte_can_be_read_and_written() {
    let bytes: Vec<u8> = (0..=255).collect();
    for cell_size in SIZES {
        let settings = Settings {
            cell_size,
            ..Settings::default()
        };
        assert_eq!(output(&",.".repeat(256), &bytes, &settings), bytes);
    }
}

#[test]
fn the_end_of_input_follows_the_chosen_convention() {
    for cell_size in SIZES {
        for (eof, value) in [(Eof::Zero, 0), (Eof::MinusOne, 255), (Eof::Unchanged, 7)] {
            let settings = Settings {
                cell_size,
                eof,
                ..Settings::default()
            };
            assert_eq!(output("+++++++,.,.", b"", &settings), [value; 2], "{eof:?}");
            assert_eq!(output(",.,,,.", b"x", &settings)[0], b'x');
        }
        // -1 fills the whole cell, so adding 1 makes 0.
        let settings = Settings {
            cell_size,
            eof: Eof::MinusOne,
            ..Settings::default()
        };
        assert_eq!(output(",+[[-]>+<]>.", b"", &settings), [0]);
    }
}

#[test]
fn the_common_ways_to_copy_input_work_with_their_convention() {
    let text = b"Any text.\nTwo lines of it.\n";
    for (source, conventions) in [
        (",[.,]", &[Eof::Zero][..]),
        (",[.[-],]", &[Eof::Zero, Eof::Unchanged]),
        (",+[-.,+]", &[Eof::MinusOne]),
        (",+[-.[-]-,+]", &[Eof::MinusOne, Eof::Unchanged]),
    ] {
        for &eof in conventions {
            let settings = Settings {
                eof,
                ..Settings::default()
            };
            assert_eq!(output(source, text, &settings), text, "{source} {eof:?}");
        }
    }
}

#[test]
fn moving_off_the_tape_stops_at_the_exact_command() {
    let before = |source, settings: &Settings| match run(source, b"", settings).1 {
        Err(Stop::BeforeTape(offset)) => offset,
        result => panic!("{source}: {result:?}"),
    };
    assert_eq!(before("<", &tape(5)), 0);
    assert_eq!(before(">><<<+", &tape(5)), 4);
    assert_eq!(before(">> then << and <<", &tape(5)), 15);
    assert_eq!(before("+[<]", &tape(5)), 2, "a loop that only moves");
    assert_eq!(before("+[-<+>]", &tape(5)), 3, "a loop that only adds");

    let after = |source, settings: &Settings| match run(source, b"", settings).1 {
        Err(Stop::AfterTape(offset)) => offset,
        result => panic!("{source}: {result:?}"),
    };
    assert_eq!(after(">", &tape(1)), 0);
    assert_eq!(after(">>>>>>>", &tape(5)), 4);
    assert_eq!(after(">> and\n>>", &tape(4)), 8, "the last of joined moves");
    assert_eq!(after("+[>+]", &tape(5)), 2);
    assert_eq!(after("+[->>+<<]>", &tape(2)), 4);
    assert_eq!(after("+[->>+<<]>", &tape(1)), 3);

    // Standing on the last cell is fine.
    assert_eq!(output(">>>>+.<<<<.", b"", &tape(5)), [1, 0]);
}

#[test]
fn output_from_before_a_stop_is_kept() {
    let (output, result) = run("+.+.<", b"", &Settings::default());
    assert_eq!(output, [1, 2]);
    assert!(matches!(result, Err(Stop::BeforeTape(4))), "{result:?}");
}

#[test]
fn a_program_can_use_every_cell_of_the_tape() {
    for cells in [1, 2, 3, 30_000, 100_000] {
        let (output, result) = run("+[>+.]", b"", &tape(cells));
        assert_eq!(output.len(), cells - 1);
        assert!(matches!(result, Err(Stop::AfterTape(2))), "{result:?}");
    }
}

#[test]
fn a_wrapping_tape_joins_its_ends() {
    assert_eq!(output("<+++.>.<.", b"", &wrapping_tape(5)), [3, 0, 3]);
    assert_eq!(output("+++>>>>>.", b"", &wrapping_tape(5)), [3]);
    assert_eq!(output("+++<<<<<<<<<<.", b"", &wrapping_tape(5)), [3]);
    assert_eq!(output("+++>.", b"", &wrapping_tape(1)), [3]);
    // Loops that reach across the ends, by searching and by adding.
    assert_eq!(output(">>+<<+[<]>.", b"", &wrapping_tape(5)), [1]);
    assert_eq!(output("+++[-<++>]<.", b"", &wrapping_tape(5)), [6]);
    assert_eq!(output("+++[->>>>+<<<<]<.", b"", &wrapping_tape(5)), [3]);
}

#[test]
fn loops_that_only_add_leave_what_going_around_them_would() {
    assert_eq!(prints("+++++[-]."), [0]);
    assert_eq!(prints("+++++[+]."), [0]);
    assert_eq!(prints("+++[->++>+++<<]>.>."), [6, 9]);
    assert_eq!(prints(">+++[-<++>]<."), [6]);
    assert_eq!(prints("+++[>-<-]>."), [253]);
    // Counting up goes around until the cell wraps to 0, here 253 times.
    assert_eq!(prints("+++[+>+<]>."), [253]);
}

#[test]
fn large_numbers_are_exact() {
    // 250 to the power of 4, first from a number that's read and then without
    // one. The difference is only 0 if the program reads 250.
    let settings = Settings {
        cell_size: CellSize::Bits32,
        ..Settings::default()
    };
    let (more, less) = ("+".repeat(250), "-".repeat(250));
    let read = format!(",[->{more}<]>[->{more}<]>[->{more}<]<<");
    let known = format!("{more}[->{more}<]>[->{more}<]>[->{less}<]<<");
    let source = format!(",[>{read}{known}>>>[[-]+.[-]]<<<<,]");
    let equal = [1, 250, 1, 250, 1, 250];
    assert_eq!(output(&source, &equal, &settings), b"");
    let not_equal = [1, 249, 1, 250, 1, 251, 1, 250];
    assert_eq!(output(&source, &not_equal, &settings), [1, 1]);
}

/// Records what happens to the program's input and output, in order.
struct Recorder<'a>(&'a RefCell<Vec<&'static str>>);

impl Read for Recorder<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.borrow_mut().push("read");
        buffer[0] = b'y';
        Ok(1)
    }
}

impl Output for Recorder<'_> {}

impl Write for Recorder<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().push("write");
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.borrow_mut().push("flush");
        Ok(())
    }
}

#[test]
fn a_question_is_shown_before_the_program_waits_for_its_answer() {
    for mut program in both("+.,.") {
        let events = RefCell::new(Vec::new());
        machine::run(
            &mut program,
            &Settings::default(),
            &mut Recorder(&events),
            &mut Recorder(&events),
        )
        .unwrap();
        assert_eq!(
            events.into_inner(),
            ["write", "flush", "read", "write", "flush"]
        );
    }
}

/// Input that behaves differently each time it's read.
struct Script(Vec<io::Result<&'static [u8]>>);

impl Read for Script {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let bytes = self.0.remove(0)?;
        buffer[..bytes.len()].copy_from_slice(bytes);
        Ok(bytes.len())
    }
}

#[test]
fn input_that_ended_is_not_asked_again() {
    // On a terminal, typing can go on after Ctrl-D. Nothing is left to read
    // the second time here, so asking again would panic.
    for mut program in both(",.,.,.,.") {
        let mut input = Script(vec![Ok(b"x"), Ok(b"")]);
        let mut output = Vec::new();
        let settings = Settings::default();
        machine::run(&mut program, &settings, &mut input, &mut output).unwrap();
        assert_eq!(output, b"x\0\0\0");
    }
}

#[test]
fn an_interrupted_read_is_tried_again() {
    let interrupted = || Err(io::ErrorKind::Interrupted.into());
    for mut program in both(",.") {
        let mut input = Script(vec![interrupted(), interrupted(), Ok(b"x")]);
        let mut output = Vec::new();
        let settings = Settings::default();
        machine::run(&mut program, &settings, &mut input, &mut output).unwrap();
        assert_eq!(output, b"x");
    }
}

/// Output that nobody can write to.
struct Closed;

impl Write for Closed {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Output for Closed {}

#[test]
fn failing_input_and_output_stop_the_program() {
    let settings = Settings::default();
    // None of these loops ends by itself.
    for source in [",.", "+[>,<]", "+[>[-],[-]<]"] {
        for mut program in both(source) {
            let denied = || Err(io::ErrorKind::PermissionDenied.into());
            let mut input = Script(vec![Ok(b"x"), Ok(b"y"), denied()]);
            if source == ",." {
                input.0.drain(..2);
            }
            match machine::run(&mut program, &settings, &mut input, &mut Vec::new()) {
                Err(Stop::Input(error)) => {
                    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
                }
                result => panic!("{source}: {result:?}"),
            }
        }
    }
    for source in ["+.", "+[.]", "+[>+.<]"] {
        for mut program in both(source) {
            match machine::run(&mut program, &settings, &mut io::empty(), &mut Closed) {
                Err(Stop::Output(error)) => assert_eq!(error.kind(), io::ErrorKind::BrokenPipe),
                result => panic!("{source}: {result:?}"),
            }
        }
    }
}

#[test]
fn a_reset_in_a_loop_matters_only_if_the_loop_runs() {
    for cell_size in SIZES {
        let settings = Settings {
            cell_size,
            ..tape(4)
        };
        let source = ",>++++<[- >++[-]+++ >++ <<]>.>.";
        assert_eq!(output(source, &[0], &settings), [4, 0]);
        assert_eq!(output(source, &[5], &settings), [3, 10]);
        // The inner transfer can be dropped only if its result is overwritten.
        assert_eq!(output("+++[->+[->++<]>[-]<<]>.>.", &[], &settings), [0, 0]);
        assert_eq!(output("+++[->+[->++<]>+<<]>.>.", &[], &settings), [0, 9]);
    }
}

#[test]
fn shortcuts_preserve_the_first_bad_move() {
    for (source, cells, bad) in [
        ("+[->>+<<]", 2, 4),
        ("+[->+>+<<]", 2, 5),
        ("+[- >>[-] <<]", 2, 5),
        ("+[->>><<+<]", 3, 5),
        ("+[->>]", 2, 4),
        ("+>+<[>+>]", 2, 7),
    ] {
        let (_, stopped) = run(source, &[], &tape(cells));
        assert!(
            matches!(stopped, Err(Stop::AfterTape(i)) if i == bad),
            "{source}: {stopped:?}"
        );
    }
    // A skipped inner loop may point out of range. The outer one still runs.
    assert_eq!(output("+[>[->+<]<-].", &[], &tape(2)), [0]);
    assert_eq!(output("++[->+>+<<]>.>.", &[], &wrapping_tape(3)), [2, 2]);
}

#[test]
fn a_sweep_can_fall_back_part_way_through() {
    // The last pass tries to move beyond the end of the tape.
    let source = "+>>+<<[>+>]";
    let (_, result) = run(source, &[], &tape(4));
    assert!(matches!(result, Err(Stop::AfterTape(9))));
    assert_eq!(output("+>>+<<[->>><].>>.", &[], &wrapping_tape(4)), [0, 0]);
    // Wrapping a stride onto itself still changes the cell on every pass.
    assert_eq!(output("+++[->>].", &[], &wrapping_tape(2)), [0]);
}
