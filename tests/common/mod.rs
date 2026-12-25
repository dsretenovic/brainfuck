use std::io::Write;
use std::process::{Command, Output, Stdio};

/// Runs the built `turbofuck` with this input until it's done.
pub fn turbofuck(args: &[&str], input: &[u8]) -> Output {
    let mut turbofuck = command(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // It fails when turbofuck has finished without reading everything, which it may.
    let _ = turbofuck.stdin.take().unwrap().write_all(input);
    turbofuck.wait_with_output().unwrap()
}

/// The built `turbofuck`, where everything asks for colors except that no output is
/// a terminal.
pub fn command(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_turbofuck"));
    command
        .args(args)
        .env_remove("NO_COLOR")
        .env("TERM", "xterm-256color")
        .env("FORCE_COLOR", "1")
        .env("CLICOLOR_FORCE", "1");
    command
}
