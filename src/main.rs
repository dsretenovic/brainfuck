#![cfg_attr(all(target_os = "macos", target_arch = "aarch64", not(test)), no_main)]

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::mem::ManuallyDrop;
use std::path::Path;

use turbofuck::cli::{self, CliCommand};
use turbofuck::console;
use turbofuck::machine::{self, Settings, Stop};
use turbofuck::program::{Location, Program, Unmatched};
use turbofuck::update;

/// How many unmatched brackets are worth listing one by one.
const LISTED_BRACKETS: usize = 10;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod bytes;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod memory;
#[cfg(all(target_os = "macos", target_arch = "aarch64", not(test)))]
mod start;

#[cfg(not(all(target_os = "macos", target_arch = "aarch64", not(test))))]
fn main() -> std::process::ExitCode {
    start(std::env::args_os().skip(1).collect()).into()
}

/// Does what the arguments ask for and returns the exit code.
fn start(arguments: Vec<OsString>) -> u8 {
    let no_color = cli::no_color_requested(&arguments);
    let result = if arguments.is_empty() {
        print_help_without_program()
    } else {
        match cli::parse_args(arguments) {
            Ok(CliCommand::Run(file, settings)) => run_file(&file, &settings),
            Ok(CliCommand::Update) => update::run(),
            Ok(CliCommand::Version) => print(&format!("{}\n", cli::version_text())),
            Err(stop) => return cli::report(&stop, no_color),
        }
    };
    match result {
        Ok(()) => 0,
        Err(message) => {
            for line in message.lines() {
                eprintln!("turbofuck: {line}");
            }
            1
        }
    }
}

/// A bare `turbofuck` has no program to run, so it shows how to name one. WinGet's
/// validation starts every new version this way and expects it to succeed.
fn print_help_without_program() -> Result<(), String> {
    cli::write_styled(io::stdout(), &cli::help(), false).map_err(|error| error.to_string())?;
    print("\nTo run a program, name its file: turbofuck program.bf\n")
}

fn print(text: &str) -> Result<(), String> {
    match io::stdout().write_all(text.as_bytes()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.to_string()),
        _ => Ok(()),
    }
}

#[cfg(not(unix))]
fn open(file: &Path) -> io::Result<File> {
    File::open(file)
}

/// Opens a file like [`File::open`], which loads more code for that than a short
/// program needs altogether.
#[cfg(unix)]
fn open(file: &Path) -> io::Result<File> {
    use std::ffi::{c_char, c_int};
    use std::os::fd::FromRawFd;
    use std::os::unix::ffi::OsStrExt;

    unsafe extern "C" {
        fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    }
    const READ_ONLY: c_int = 0;

    let name = file.as_os_str().as_bytes();
    if name.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut path = Vec::with_capacity(name.len() + 1);
    path.extend_from_slice(name);
    path.push(0);
    loop {
        // SAFETY: the path ends with its only 0, and nobody else has the file.
        unsafe {
            let descriptor = open(path.as_ptr().cast(), READ_ONLY);
            if descriptor >= 0 {
                return Ok(File::from_raw_fd(descriptor));
            }
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Reads a file like [`std::fs::read`], but doesn't ask for its length first or
/// close it afterwards. Most programs fit in one read.
fn read(file: &Path) -> io::Result<Vec<u8>> {
    let mut file = ManuallyDrop::new(open(file)?);
    let mut source = vec![0; 1 << 16];
    let mut length = 0;
    loop {
        match file.read(&mut source[length..]) {
            Ok(0) => break,
            Ok(count) => length += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
        if length == source.len() {
            source.resize(2 * length, 0);
        }
    }
    source.truncate(length);
    Ok(source)
}

/// Runs the program in a file, or says why it couldn't or stopped.
fn run_file(file: &Path, settings: &Settings) -> Result<(), String> {
    let standard_input = file.as_os_str() == "-";
    let source = if standard_input {
        let mut source = Vec::new();
        io::stdin().read_to_end(&mut source).map(|_| source)
    } else {
        read(file)
    };
    // Only messages need it, and most runs have none.
    let name = || match standard_input {
        true => "<stdin>".into(),
        false => file.to_string_lossy(),
    };
    let source = source.map_err(|error| format!("can't read {}: {error}", name()))?;
    let at = |offset| format!("{}:{}", name(), Location::of(&source, offset));

    let program = Program::parse(&source).map_err(|brackets| unmatched(&brackets, at))?;
    // The process is about to end, which frees a large program much faster than
    // going through all its parts.
    let mut program = ManuallyDrop::new(program);
    let stopped = machine::run(
        &mut program,
        settings,
        &mut console::input(),
        &mut *console::output(),
    );
    match stopped {
        Ok(()) => Ok(()),
        Err(Stop::BeforeTape(offset)) => Err(format!(
            "{}: the pointer moved left of the first cell (--wrap joins the ends of the tape)",
            at(offset)
        )),
        Err(Stop::AfterTape(offset)) => Err(format!(
            "{}: the pointer moved right of the last cell, number {} (--tape sets how many there are)",
            at(offset),
            settings.tape
        )),
        // Whoever was reading has seen enough, as `head` has after ten lines.
        Err(Stop::Output(error)) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(Stop::Output(error)) => Err(format!("can't write the program's output: {error}")),
        Err(Stop::Input(error)) => Err(format!("can't read the program's input: {error}")),
    }
}

/// A line for each unmatched bracket, unless there are too many to be useful.
fn unmatched(brackets: &[Unmatched], at: impl Fn(usize) -> String) -> String {
    let mut lines: Vec<String> = brackets
        .iter()
        .take(LISTED_BRACKETS)
        .map(|unmatched| format!("{}: unmatched {}", at(unmatched.offset), unmatched.bracket))
        .collect();
    if brackets.len() > LISTED_BRACKETS {
        lines.push(format!(
            "and {} more unmatched brackets",
            brackets.len() - LISTED_BRACKETS
        ));
    }
    lines.join("\n")
}
