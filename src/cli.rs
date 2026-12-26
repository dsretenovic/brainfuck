//! Command-line parsing with clap, and help in the playbook's colors.
//!
//! clap parses everything, including `-h`, `--help`, `help [<command>]` and
//! `-V`/`--version`. The one exception is a file name on its own, which needs no
//! parsing. `--no-color` is read first so it works anywhere, even
//! alongside help. The help is drawn from clap's definitions: the playbook
//! copies Python 3.14 argparse's palette, which colors short and long options
//! differently.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::io::{self, Write};
use std::num::NonZeroUsize;
use std::path::PathBuf;

use anstream::stream::{AsLockedWrite, RawStream};
use anstream::{AutoStream, ColorChoice};
use clap::builder::styling::{AnsiColor, Style, Styles};
use clap::builder::{PossibleValue, StyledStr};
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, Command, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};

use crate::machine::{CellSize, DEFAULT_TAPE, Eof, Settings};

/// The repo's GitHub description as a sentence: turbofuck's help and its repo
/// describe it in the same words.
pub const DESCRIPTION: &str = concat!(env!("CARGO_PKG_DESCRIPTION"), ".");

/// Far more than any program needs, and still little enough for one computer.
const LONGEST_TAPE: usize = 1_000_000_000;

/// The names of all commands, which can't be files unless `--` or `./` says so.
const COMMANDS: [&str; 4] = ["help", "update", "upgrade", "version"];

const EXAMPLES: [(&str, &str); 3] = [
    ("turbofuck program.bf", "Run a program"),
    (
        "turbofuck program.bf < input.txt",
        "Give it a file as input",
    ),
    ("turbofuck --eof -1 program.bf", "Follow another convention"),
];

// Python 3.14 argparse's palette. Inside the usage line, values lose the bold.
const HEADING: Style = AnsiColor::Blue.on_default().bold();
const PROGRAM: Style = AnsiColor::Magenta.on_default().bold();
const COMMAND: Style = AnsiColor::Green.on_default().bold();
const SHORT: Style = AnsiColor::Green.on_default().bold();
const LONG: Style = AnsiColor::Cyan.on_default().bold();
const VALUE: Style = AnsiColor::Yellow.on_default().bold();
const USAGE_VALUE: Style = AnsiColor::Yellow.on_default();

/// What the command line asks turbofuck to do.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CliCommand {
    /// Run the program in this file, where `-` is standard input.
    Run(PathBuf, Settings),
    Update,
    Version,
}

#[derive(Debug, Parser)]
#[command(
    name = "turbofuck",
    version,
    about = DESCRIPTION,
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true,
    styles = clap_styles(),
)]
struct Arguments {
    /// Program to run, or - to read it from standard input
    #[arg(value_name = "FILE", required = true)]
    file: Option<PathBuf>,
    /// Cell value at the end of input: 0, -1 or unchanged
    #[arg(long, value_name = "VALUE", value_enum, default_value_t, allow_hyphen_values = true)]
    eof: Eof,
    /// Cell size in bits: 8, 16 or 32
    #[arg(long, value_name = "BITS", value_enum, default_value_t)]
    cell_bits: CellSize,
    /// Number of cells on the tape
    #[arg(long, value_name = "CELLS", value_parser = parse_tape, default_value_t = DEFAULT_TAPE)]
    tape: NonZeroUsize,
    /// Join the ends of the tape instead of stopping there
    #[arg(long, overrides_with = "wrap")]
    wrap: bool,
    /// Interpret all of the program instead of compiling parts of it
    #[arg(long, overrides_with = "no_jit")]
    no_jit: bool,
    /// Disable colored output
    #[arg(long, global = true, overrides_with = "no_color")]
    no_color: bool,
    #[command(subcommand)]
    command: Option<Subcommands>,
}

#[derive(Debug, Subcommand)]
enum Subcommands {
    /// Update turbofuck to the latest release
    #[command(alias = "upgrade")]
    Update,
    /// Print the version
    Version,
}

impl ValueEnum for Eof {
    fn value_variants<'a>() -> &'a [Self] {
        &[Self::Zero, Self::MinusOne, Self::Unchanged]
    }

    fn to_possible_value(&self) -> Option<PossibleValue> {
        Some(PossibleValue::new(match self {
            Self::Zero => "0",
            Self::MinusOne => "-1",
            Self::Unchanged => "unchanged",
        }))
    }
}

impl ValueEnum for CellSize {
    fn value_variants<'a>() -> &'a [Self] {
        &[Self::Bits8, Self::Bits16, Self::Bits32]
    }

    fn to_possible_value(&self) -> Option<PossibleValue> {
        Some(PossibleValue::new(match self {
            Self::Bits8 => "8",
            Self::Bits16 => "16",
            Self::Bits32 => "32",
        }))
    }
}

fn parse_tape(text: &str) -> Result<NonZeroUsize, String> {
    text.parse()
        .ok()
        .filter(|cells: &NonZeroUsize| cells.get() <= LONGEST_TAPE)
        .ok_or_else(|| format!("a tape has 1 to {LONGEST_TAPE} cells"))
}

/// clap's own styles, which reach the usage line and its error messages.
fn clap_styles() -> Styles {
    Styles::styled()
        .header(HEADING)
        .usage(HEADING)
        .literal(PROGRAM)
        .placeholder(USAGE_VALUE)
}

/// turbofuck's command line, with every command's help drawn by [`render_help`].
fn command() -> Command {
    let mut command = Arguments::command();
    // Building adds clap's `-h`/`--help`, `-V`/`--version` and `help` command,
    // so the help drawn below lists them too.
    command.build();
    let subcommands: Vec<String> = command
        .get_subcommands()
        .map(|subcommand| subcommand.get_name().to_owned())
        .collect();
    let help = render_help(&command, true);
    let mut command = command.help_template("{before-help}").before_help(help);
    for name in subcommands {
        command = command.mut_subcommand(name, |subcommand| {
            let help = render_help(&subcommand, false);
            subcommand.help_template("{before-help}").before_help(help)
        });
    }
    command
}

/// turbofuck's help, as `turbofuck --help` prints it.
pub fn help() -> StyledStr {
    command().render_help()
}

/// Whether an argument that's alone on the command line names a file. Most
/// programs start that way, and clap would take a noticeable part of a short run.
///
/// This is the only thing turbofuck reads without clap. Don't add to it:
/// whatever isn't plainly a file goes to clap, the names of commands included.
fn is_only_a_file(argument: &OsStr) -> bool {
    let is_option = argument.as_encoded_bytes().starts_with(b"-") && argument != "-";
    let is_command = COMMANDS.iter().any(|&command| argument == command);
    !argument.is_empty() && !is_option && !is_command
}

/// Parses command-line arguments, without the executable's name.
#[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
pub fn parse_args(args: Vec<OsString>) -> Result<CliCommand, clap::Error> {
    match <[OsString; 1]>::try_from(args) {
        Ok([argument]) if is_only_a_file(&argument) => {
            Ok(CliCommand::Run(argument.into(), Settings::default()))
        }
        Ok(argument) => parse_with_clap(argument.into()),
        Err(args) => parse_with_clap(args),
    }
}

fn parse_with_clap(args: Vec<OsString>) -> Result<CliCommand, clap::Error> {
    // Take `--no-color` out before parsing: clap lets a root option stand
    // beside a command only when it's global, and its built-in `help` treats
    // everything after it as a command name. After `--` it's a file name.
    let mut options = true;
    let args = args.into_iter().filter(|argument| {
        options &= argument != "--";
        !(options && argument == "--no-color")
    });
    let args: Vec<OsString> = std::iter::once("turbofuck".into()).chain(args).collect();
    // Drawing the help takes longer than running a short program, so that only
    // happens when clap has something to say.
    let mut matches = Arguments::command()
        .try_get_matches_from(&args)
        .or_else(|_| command().try_get_matches_from(&args))
        .map_err(name_extra_argument)?;
    let arguments = Arguments::from_arg_matches_mut(&mut matches)?;
    Ok(match (arguments.command, arguments.file) {
        (Some(Subcommands::Update), _) => CliCommand::Update,
        (Some(Subcommands::Version), _) => CliCommand::Version,
        (None, file) => CliCommand::Run(
            file.expect("clap requires a file without a command"),
            Settings {
                cell_size: arguments.cell_bits,
                eof: arguments.eof,
                tape: arguments.tape,
                wrap: arguments.wrap,
                jit: !arguments.no_jit,
            },
        ),
    })
}

/// clap calls anything after the file a subcommand that can't be there, even
/// what is plainly a second file.
fn name_extra_argument(error: clap::Error) -> clap::Error {
    match error.get(ContextKind::InvalidSubcommand) {
        Some(ContextValue::String(extra)) if error.kind() == ErrorKind::ArgumentConflict => {
            let message = format!("unexpected argument '{extra}' found");
            command().error(ErrorKind::UnknownArgument, message)
        }
        _ => error,
    }
}

/// Whether `--no-color` appears anywhere, read before clap so it also governs
/// the help clap prints the moment it reaches `-h`.
pub fn no_color_requested<S: AsRef<OsStr>>(args: &[S]) -> bool {
    args.iter()
        .any(|argument| argument.as_ref() == "--no-color")
}

/// Colors only reach a terminal, and `--no-color`, `NO_COLOR` or `TERM=dumb`
/// turn them off.
fn colors(terminal: bool, no_color: bool) -> ColorChoice {
    let refused = no_color
        || env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty())
        || env::var_os("TERM").is_some_and(|term| term == "dumb");
    if terminal && !refused {
        ColorChoice::Always
    } else {
        ColorChoice::Never
    }
}

/// Prints what clap stopped at: help or the version to stdout with exit 0, or
/// a mistake to stderr with exit 2.
pub fn report(error: &clap::Error, no_color: bool) -> u8 {
    let text = error.render();
    let shown = match error.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            write_styled(io::stdout(), &text, no_color)
        }
        _ => write_styled(io::stderr(), &text, no_color),
    };
    match shown {
        Ok(()) => error.exit_code().clamp(0, 255) as u8,
        Err(_) => 1,
    }
}

/// Writes styled text, keeping its colors only where [`colors`] says.
pub fn write_styled(
    output: impl RawStream + AsLockedWrite,
    text: &StyledStr,
    no_color: bool,
) -> io::Result<()> {
    let choice = colors(output.is_terminal(), no_color);
    let mut output = AutoStream::new(output, choice);
    match write!(output, "{}", text.ansi()).and_then(|()| output.flush()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

/// The line `turbofuck version` prints, as `turbofuck --version` does.
pub fn version_text() -> &'static str {
    concat!("turbofuck ", env!("CARGO_PKG_VERSION"))
}

/// Draws a command's help in clap's layout and argparse's colors.
fn render_help(command: &Command, examples: bool) -> StyledStr {
    let mut help = StyledStr::new();
    if let Some(about) = command.get_about() {
        let _ = write!(help, "{about}\n\n");
    }
    let _ = write!(help, "{}", command.clone().render_usage().ansi());

    let commands: Vec<Row> = command
        .get_subcommands()
        .map(|subcommand| {
            let name = subcommand.get_name();
            let about = subcommand
                .get_about()
                .map(ToString::to_string)
                .unwrap_or_default();
            Row::new(format!("{COMMAND}{name}{COMMAND:#}"), name.len(), about)
        })
        .collect();
    write_section(&mut help, "Commands", &commands);

    let arguments: Vec<Row> = command
        .get_positionals()
        .map(|arg| {
            let (open, close) = if arg.is_required_set() {
                ('<', '>')
            } else {
                ('[', ']')
            };
            let name = format!("{open}{}{close}", value_names(arg).join(" "));
            let spec = format!("{COMMAND}{name}{COMMAND:#}");
            Row::new(spec, name.len(), help_text(arg))
        })
        .collect();
    write_section(&mut help, "Arguments", &arguments);

    // In the order clap keeps them: turbofuck's own options, then help and version.
    let options: Vec<Row> = command
        .get_arguments()
        .filter(|arg| !arg.is_positional())
        .map(option_row)
        .collect();
    write_section(&mut help, "Options", &options);

    if examples {
        let rows: Vec<Row> = EXAMPLES
            .iter()
            .map(|(line, about)| Row::new((*line).to_owned(), line.len(), (*about).to_owned()))
            .collect();
        write_section(&mut help, "Examples", &rows);
    }
    help
}

/// One line of a help section: a styled name, its width on screen, and its help.
struct Row {
    spec: String,
    width: usize,
    text: String,
}

impl Row {
    fn new(spec: String, width: usize, text: String) -> Self {
        Self { spec, width, text }
    }
}

fn option_row(arg: &Arg) -> Row {
    let mut spec = String::new();
    let mut width = 4;
    match arg.get_short() {
        Some(short) => {
            let _ = write!(spec, "{SHORT}-{short}{SHORT:#}, ");
        }
        None => spec.push_str("    "),
    }
    if let Some(long) = arg.get_long() {
        let _ = write!(spec, "{LONG}--{long}{LONG:#}");
        width += 2 + long.len();
    }
    if arg.get_action().takes_values() {
        for name in value_names(arg) {
            let _ = write!(spec, " {VALUE}<{name}>{VALUE:#}");
            width += 3 + name.len();
        }
    }
    let mut text = help_text(arg);
    if let [default] = arg.get_default_values()
        && arg.get_action().takes_values()
    {
        let _ = write!(text, " [default: {}]", default.to_string_lossy());
    }
    Row::new(spec, width, text)
}

fn value_names(arg: &Arg) -> Vec<String> {
    arg.get_value_names()
        .unwrap_or_default()
        .iter()
        .map(ToString::to_string)
        .collect()
}

fn help_text(arg: &Arg) -> String {
    arg.get_help().map(ToString::to_string).unwrap_or_default()
}

fn write_section(help: &mut StyledStr, heading: &str, rows: &[Row]) {
    if rows.is_empty() {
        return;
    }
    let width = rows.iter().map(|row| row.width).max().unwrap_or(0);
    let _ = write!(help, "\n\n{HEADING}{heading}:{HEADING:#}");
    for row in rows {
        let padding = " ".repeat(width - row.width);
        let _ = write!(help, "\n  {}{padding}  {}", row.spec, row.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> CliCommand {
        parse_args(args.iter().map(Into::into).collect()).unwrap()
    }

    fn settings(args: &[&str]) -> Settings {
        match parse(args) {
            CliCommand::Run(file, settings) => {
                assert_eq!(file, PathBuf::from("program.bf"));
                settings
            }
            command => panic!("{command:?}"),
        }
    }

    #[test]
    fn a_file_alone_runs_with_the_defaults() {
        assert_eq!(settings(&["program.bf"]), Settings::default());
    }

    #[test]
    fn options_can_stand_on_either_side_of_the_file() {
        let expected = Settings {
            cell_size: CellSize::Bits16,
            eof: Eof::MinusOne,
            tape: NonZeroUsize::new(30_000).unwrap(),
            wrap: true,
            jit: false,
        };
        let options = [
            "--eof",
            "-1",
            "--cell-bits=16",
            "--tape",
            "30000",
            "--wrap",
            "--no-jit",
            "--no-color",
        ];
        assert_eq!(
            settings(&[&options[..], &["program.bf"]].concat()),
            expected
        );
        assert_eq!(
            settings(&[&["program.bf"], &options[..]].concat()),
            expected
        );
    }

    #[test]
    fn after_two_dashes_everything_is_a_file() {
        for name in ["--no-color", "--wrap", "update"] {
            let expected = CliCommand::Run(name.into(), Settings::default());
            assert_eq!(parse(&["--", name]), expected);
        }
    }

    #[test]
    fn commands_and_the_upgrade_alias() {
        for (name, command) in [
            ("update", CliCommand::Update),
            ("upgrade", CliCommand::Update),
            ("version", CliCommand::Version),
        ] {
            for args in [
                vec![name],
                vec!["--no-color", name],
                vec![name, "--no-color"],
            ] {
                assert_eq!(parse(&args), command, "{args:?}");
            }
        }
    }

    #[test]
    fn a_file_alone_is_the_same_with_and_without_clap() {
        for file in ["program.bf", "-", "a b", "updat", "žvrk", "help.b"] {
            let full = Arguments::try_parse_from(["turbofuck", file]).unwrap();
            assert_eq!(full.file, Some(file.into()), "{file}");
            assert!(
                full.command.is_none() && is_only_a_file(file.as_ref()),
                "{file}"
            );
        }
        for other in [
            "-h",
            "--help",
            "-V",
            "--version",
            "--wrap",
            "--eof",
            "--",
            "",
            "-x",
        ] {
            assert!(!is_only_a_file(other.as_ref()), "{other}");
        }
        let mut names: Vec<String> = Vec::new();
        for command in command().get_subcommands() {
            names.push(command.get_name().into());
            names.extend(command.get_all_aliases().map(Into::into));
        }
        names.sort();
        assert_eq!(names, COMMANDS);
        for name in COMMANDS {
            assert!(!is_only_a_file(name.as_ref()), "{name}");
        }
    }

    #[test]
    fn help_lists_everything_once() {
        let help = help().to_string();
        assert!(help.starts_with(&format!(
            "{DESCRIPTION}\n\nUsage: turbofuck [OPTIONS] <FILE>\n       turbofuck <COMMAND>\n"
        )));
        for line in [
            "  update   Update turbofuck to the latest release",
            "  version  Print the version",
            "  <FILE>  Program to run, or - to read it from standard input",
            "      --eof <VALUE>       Cell value at the end of input: 0, -1 or unchanged [default: 0]",
            "      --cell-bits <BITS>  Cell size in bits: 8, 16 or 32 [default: 8]",
            "      --tape <CELLS>      Number of cells on the tape [default: 10000000]",
            "      --wrap              Join the ends of the tape instead of stopping there",
            "      --no-color          Disable colored output",
            "  -h, --help              Print help",
            "  -V, --version           Print version",
        ] {
            let count = help.lines().filter(|shown| *shown == line).count();
            assert_eq!(count, 1, "{line:?} in\n{help}");
        }
        assert!(!help.contains("upgrade"), "the alias stays out of the help");
    }

    #[test]
    fn help_uses_argparse_colors() {
        let help = help().ansi().to_string();
        for (style, text) in [
            (HEADING, "Usage:"),
            (PROGRAM, "turbofuck"),
            (USAGE_VALUE, "[OPTIONS]"),
            (HEADING, "Commands:"),
            (COMMAND, "update"),
            (HEADING, "Options:"),
            (SHORT, "-h"),
            (LONG, "--help"),
            (VALUE, "<BITS>"),
        ] {
            let piece = format!("{style}{text}{style:#}");
            assert!(help.contains(&piece), "{piece:?} missing from\n{help:?}");
        }
    }

    #[test]
    fn colors_need_a_terminal_and_no_objection() {
        assert_eq!(colors(false, false), ColorChoice::Never);
        assert_eq!(colors(true, true), ColorChoice::Never);
        assert!(no_color_requested(&["program.bf", "--no-color"]));
        assert!(!no_color_requested(&["program.bf"]));
    }
}
