use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use turbofuck::cli::{self, CliCommand};
use turbofuck::console;
use turbofuck::machine::{self, Settings, Stop};
use turbofuck::program::{Location, Program, Unmatched};
use turbofuck::update;

/// How many unmatched brackets are worth listing one by one.
const LISTED_BRACKETS: usize = 10;

fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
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
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            for line in message.lines() {
                eprintln!("turbofuck: {line}");
            }
            ExitCode::FAILURE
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

/// Runs the program in a file, or says why it couldn't or stopped.
fn run_file(file: &Path, settings: &Settings) -> Result<(), String> {
    let (name, source) = if file == Path::new("-") {
        let mut source = Vec::new();
        let read = io::stdin().read_to_end(&mut source);
        ("<stdin>".into(), read.map(|_| source))
    } else {
        (file.to_string_lossy(), fs::read(file))
    };
    let source = source.map_err(|error| format!("can't read {name}: {error}"))?;
    let at = |offset| format!("{name}:{}", Location::of(&source, offset));

    let program = Program::parse(&source).map_err(|brackets| unmatched(&brackets, at))?;
    let stopped = machine::run(
        &program,
        settings,
        &mut console::input(),
        &mut console::output(),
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
