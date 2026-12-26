//! The built `turbofuck`, used the way people and scripts use it.

mod common;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::{command, turbofuck};

const FIXTURE: &str = "tests/fixtures/2020-post.bf";
const DESCRIPTION: &str = "The fastest Brainfuck interpreter, written in Rust.";

/// A folder for the files of one test.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// What a command that succeeds without a complaint prints.
fn output(args: &[&str], input: &[u8]) -> Vec<u8> {
    let output = turbofuck(args, input);
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{args:?}: {output:?}"
    );
    output.stdout
}

/// The message of a command that fails with this code.
fn message(output: Output, code: i32) -> String {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn the_2020_post_prints_exactly_its_recorded_output() {
    let recorded = include_bytes!("fixtures/2020-post.stdout");
    assert_eq!(recorded.len(), 15, "the recording has no line break");
    assert_eq!(output(&[FIXTURE], b""), recorded);
}

#[test]
fn a_bare_run_prints_help_and_what_is_missing() {
    let shown = String::from_utf8(output(&[], b"")).unwrap();
    assert!(shown.starts_with(DESCRIPTION));
    assert!(shown.ends_with("\nTo run a program, name its file: turbofuck program.bf\n"));
    assert!(!shown.contains('\x1b'), "no colors outside a terminal");
}

#[test]
fn every_form_of_help_prints_the_same() {
    let main = output(&["--help"], b"");
    let update = output(&["update", "--help"], b"");
    assert!(main.starts_with(DESCRIPTION.as_bytes()));
    assert!(update.starts_with(b"Update turbofuck to the latest release\n"));
    for (expected, forms) in [
        (
            main,
            &[
                &["-h"][..],
                &["help"],
                &["--no-color", "--help"],
                &["help", "--no-color"],
                &["--wrap", "--help"],
                &[FIXTURE, "--help"],
            ][..],
        ),
        (
            update,
            &[
                &["update", "-h"],
                &["help", "update"],
                &["help", "--no-color", "update"],
                &["upgrade", "--help"],
            ],
        ),
    ] {
        assert!(!expected.contains(&b'\x1b'), "no colors outside a terminal");
        for form in forms {
            assert_eq!(output(form, b""), expected, "{form:?}");
        }
    }
}

#[test]
fn every_form_of_version_prints_the_name_and_version() {
    let expected = format!("turbofuck {}\n", env!("CARGO_PKG_VERSION"));
    for form in [
        &["--version"][..],
        &["-V"],
        &["version"],
        &["version", "--no-color"],
    ] {
        assert_eq!(output(form, b""), expected.as_bytes(), "{form:?}");
    }
}

#[test]
fn mistakes_in_the_command_exit_with_2() {
    for (args, complaint) in [
        (&["--nope"][..], "'--nope'"),
        (&["--nope", FIXTURE], "'--nope'"),
        (
            &["--eof", "1", FIXTURE],
            "[possible values: 0, -1, unchanged]",
        ),
        (
            &["--cell-bits", "7", FIXTURE],
            "[possible values: 8, 16, 32]",
        ),
        (
            &["--tape", "0", FIXTURE],
            "a tape has 1 to 1000000000 cells",
        ),
        (
            &["--tape", "1000000001", FIXTURE],
            "a tape has 1 to 1000000000 cells",
        ),
        (
            &["--tape", "many", FIXTURE],
            "a tape has 1 to 1000000000 cells",
        ),
        (&["--tape", "-5", FIXTURE], "'-5'"),
        (&["--wrap"], "<FILE>"),
        (&[FIXTURE, "input.txt"], "unexpected argument 'input.txt'"),
        (&[FIXTURE, "update"], "unexpected argument 'update'"),
        (&["update", "now"], "unexpected argument 'now'"),
        (&["help", "nope"], "'nope'"),
    ] {
        let output = turbofuck(args, b"");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        let message = message(output, 2);
        assert!(message.contains(complaint), "{args:?}: {message}");
        assert!(!message.contains('\x1b'), "no colors outside a terminal");
    }
}

#[test]
fn a_program_can_come_from_any_file_or_from_standard_input() {
    let folder = folder("any-file");
    // The last one has the name of a command, which a path reaches past.
    for name in ["program.bf", "program.b", "program.txt", "program", "help"] {
        fs::write(folder.join(name), "+++++++[>+++++++++<-]>.").unwrap();
        let output = command(&[&format!("./{name}")])
            .current_dir(&folder)
            .output()
            .unwrap();
        assert_eq!(output.stdout, b"?", "{name}: {output:?}");
    }
    assert_eq!(output(&["-"], b"+++++++[>+++++++++<-]>."), b"?");
    // The program was all there was to read, so its own input has ended.
    assert_eq!(output(&["-", "--eof=unchanged"], b"+++,."), [3]);
}

#[test]
fn a_program_that_cannot_be_read_is_named() {
    let missing = message(turbofuck(&["no-such-program.bf"], b""), 1);
    assert!(
        missing.starts_with("turbofuck: can't read no-such-program.bf: "),
        "{missing}"
    );
    let folder = message(turbofuck(&["tests"], b""), 1);
    assert!(
        folder.starts_with("turbofuck: can't read tests: "),
        "{folder}"
    );
}

#[test]
fn unmatched_brackets_are_reported_before_anything_runs() {
    let folder = folder("unmatched");
    let path = folder.join("broken.bf");
    fs::write(&path, "+.\nprints [ nothing\n  +]] čćž ]\n[").unwrap();
    let name = path.to_str().unwrap();
    let output = turbofuck(&[name], b"");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(
        message(output, 1),
        format!(
            "turbofuck: {name}:3:5: unmatched ]\nturbofuck: {name}:3:11: unmatched ]\nturbofuck: {name}:4:1: unmatched [\n"
        )
    );

    let many = message(turbofuck(&["-"], &[b'['; 12]), 1);
    assert_eq!(many.lines().count(), 11);
    assert!(many.starts_with("turbofuck: <stdin>:1:1: unmatched [\n"));
    assert!(many.ends_with("turbofuck: and 2 more unmatched brackets\n"));
}

#[test]
fn leaving_the_tape_is_reported_where_it_happens() {
    let left = turbofuck(&["-"], b"+.\n > << +.");
    assert_eq!(left.stdout, [1], "what it printed before still counts");
    assert_eq!(
        message(left, 1),
        "turbofuck: <stdin>:2:5: the pointer moved left of the first cell \
         (--wrap joins the ends of the tape)\n"
    );
    let right = turbofuck(&["--tape", "2", "-"], b"+>+>+");
    assert_eq!(
        message(right, 1),
        "turbofuck: <stdin>:1:4: the pointer moved right of the last cell, number 2 \
         (--tape sets how many there are)\n"
    );
}

#[test]
fn options_change_how_a_program_runs() {
    // Wherever they stand, and with a space or an equals sign.
    let folder = folder("options");
    let path = folder.join("program.bf");
    let program = path.to_str().unwrap();

    fs::write(&path, "+++++,.").unwrap();
    assert_eq!(output(&[program], b""), [0]);
    assert_eq!(output(&["--eof", "0", program], b""), [0]);
    assert_eq!(output(&["--eof", "-1", program], b""), [255]);
    assert_eq!(output(&["--eof=-1", program], b""), [255]);
    assert_eq!(output(&[program, "--eof", "unchanged"], b""), [5]);

    // Prints 1 if 256 fits in a cell.
    fs::write(&path, "++++++++[>++++++++<-]>[<++++>-]<[[-]>+<]>.").unwrap();
    assert_eq!(output(&[program], b""), [0]);
    assert_eq!(output(&["--cell-bits", "16", program], b""), [1]);
    assert_eq!(output(&[program, "--cell-bits=32"], b""), [1]);

    fs::write(&path, "<+++.>.<.").unwrap();
    assert_eq!(output(&["--wrap", program], b""), [3, 0, 3]);
    assert_eq!(output(&["--wrap", "--tape", "1", program], b""), [3; 3]);
    assert_eq!(output(&["--no-color", "--wrap", program], b""), [3, 0, 3]);
}

#[test]
fn every_byte_passes_through_pipes_unchanged() {
    let bytes: Vec<u8> = (0..=255).collect();
    // In 16-bit cells, the end of input differs from every byte.
    let args = ["--cell-bits", "16", "--eof", "-1", "tests/fixtures/copy.bf"];
    assert_eq!(output(&args, &bytes), bytes);
}

#[test]
fn a_reader_that_has_seen_enough_ends_the_program_quietly() {
    // One program prints as much as it can, the other computes before each line:
    // for a while with larger cells, and else only for a moment.
    let slow = folder("a_reader_that_has_seen_enough").join("slow.bf");
    let (feed, letter) = ("+".repeat(10), "+".repeat(121));
    // It changes a cell on its way and changes it back, 255 or 65,535 times.
    let work = "-[>[>]<+[<]>[>]<-[<]>-]";
    let line = format!("[.<.<<<<<{work}>>>>>>]");
    fs::write(&slow, format!(">>+>+>+>>{feed}>{letter}{line}")).unwrap();
    let slow = slow.to_str().unwrap();
    for (program, bits) in [
        ("tests/fixtures/endless.bf", "8"),
        (slow, "8"),
        (slow, "16"),
    ] {
        let mut child = command(&["--cell-bits", bits, program])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = [0; 10];
        let mut stdout = child.stdout.take().unwrap();
        stdout.read_exact(&mut lines).unwrap();
        assert_eq!(&lines, b"y\ny\ny\ny\ny\n");
        drop(stdout);
        let left = Instant::now();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{output:?}"
        );
        assert!(left.elapsed() < Duration::from_secs(20), "{program} {bits}");
    }
}

/// A copy of turbofuck outside a build folder updates with the installer. A
/// stand-in for curl plays GitHub and hands out an installer that only notes
/// what it was asked to do.
///
/// This process writes neither of the two programs. Linux doesn't start a file
/// that's still open for writing, and it would be open for a moment in whatever
/// another test starts meanwhile.
#[cfg(unix)]
#[test]
fn an_update_runs_the_installer_for_the_latest_version() {
    use std::process::Command;

    let folder = fs::canonicalize(folder("update")).unwrap();
    let copy = folder.join("turbofuck");
    let built = env!("CARGO_BIN_EXE_turbofuck");
    let copied = Command::new("cp").arg(built).arg(&copy).status().unwrap();
    assert!(copied.success());
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let update = |latest: &str, installer: &str| {
        Command::new(&copy)
            .arg("update")
            .env("PATH", format!("{fixtures}:/usr/bin:/bin"))
            .env("LATEST", latest)
            .env("INSTALLER", installer)
            .env("HOME", &folder)
            .env_remove("CARGO_HOME")
            .output()
            .unwrap()
    };
    let release = |version: &str| {
        format!("printf '302 https://github.com/dsretenovic/turbofuck/releases/tag/v{version}'")
    };
    let note = "echo \"$TURBOFUCK_VERSION\" > \"$TURBOFUCK_INSTALL_DIR/ran\"";

    let current = update(&release(env!("CARGO_PKG_VERSION")), note);
    let shown = String::from_utf8(current.stdout).unwrap();
    assert!(shown.ends_with("is the latest version.\n"), "{shown}");
    assert!(!folder.join("ran").exists());

    let newer = update(&release("999.0.0"), note);
    let shown = String::from_utf8(newer.stdout).unwrap();
    assert!(
        shown.ends_with("to 999.0.0 with the installer.\n"),
        "{shown}"
    );
    assert_eq!(newer.status.code(), Some(0));
    assert_eq!(fs::read_to_string(folder.join("ran")).unwrap(), "999.0.0\n");

    let failed = message(update(&release("999.0.0"), "exit 3"), 1);
    assert!(failed.contains("didn't finish the update"), "{failed}");
    let offline = message(update("echo no network >&2; exit 6", note), 1);
    assert_eq!(
        offline,
        "turbofuck: can't check the latest release: no network\n"
    );
}

/// `turbofuck program.bf >&-` in a shell.
#[cfg(unix)]
#[test]
fn closed_input_and_output_are_empty_and_ignored() {
    let run = |redirection: &str| {
        let script = format!("\"$0\" --cell-bits 16 --eof -1 tests/fixtures/copy.bf {redirection}");
        let output = std::process::Command::new("sh")
            .args(["-c", &script, env!("CARGO_BIN_EXE_turbofuck")])
            .output()
            .unwrap();
        assert!(output.status.success(), "{redirection}: {output:?}");
        assert!(output.stderr.is_empty(), "{redirection}: {output:?}");
        output.stdout
    };
    assert_eq!(run("<&-"), b"");
    assert_eq!(run("<tests/fixtures/copy.bf >&-"), b"");
}

/// A program can compute for hours after it has printed something. This one
/// prints more lines than go out one by one, and then it never ends.
#[test]
fn what_a_program_prints_arrives_while_it_goes_on() {
    let program = folder("what_a_program_prints_arrives_while_it_goes_on").join("program.bf");
    let (feed, letter, lines) = ("+".repeat(10), "+".repeat(121), ">.<.".repeat(40));
    // Whole lines, and only a part of one.
    for (print, expected) in [(&*lines, "y\n".repeat(40)), (">.<", "y".into())] {
        fs::write(&program, format!("{feed}>{letter}<{print}[]")).unwrap();
        for option in ["--no-color", "--no-jit"] {
            let mut child = command(&[option, program.to_str().unwrap()])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut stdout = child.stdout.take().unwrap();
            let mut bytes = vec![0; expected.len()];
            let (sender, arrived) = mpsc::channel();
            std::thread::spawn(move || {
                let read = stdout.read_exact(&mut bytes);
                sender.send(read.map(|()| bytes))
            });
            let bytes = arrived.recv_timeout(Duration::from_secs(20));
            child.kill().unwrap();
            child.wait().unwrap();
            assert_eq!(bytes.unwrap().unwrap(), expected.as_bytes(), "{option}");
        }
    }
}

/// More lines than go out one by one, and a last one without an end.
#[test]
fn many_short_lines_arrive_in_order() {
    let bytes: Vec<u8> = (0..5000)
        .flat_map(|line| format!("{line}\n").into_bytes())
        .chain(*b"end")
        .collect();
    let args = ["--cell-bits", "16", "--eof", "-1", "tests/fixtures/copy.bf"];
    assert_eq!(output(&args, &bytes), bytes);
}
