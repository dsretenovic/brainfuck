use std::io::Write;
use std::process::{Command, Output, Stdio};

/// Runs the built `bfi` with this input until it's done.
pub fn bfi(args: &[&str], input: &[u8]) -> Output {
    let mut bfi = command(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // It fails when bfi has finished without reading everything, which it may.
    let _ = bfi.stdin.take().unwrap().write_all(input);
    bfi.wait_with_output().unwrap()
}

/// The built `bfi`, where everything asks for colors except that no output is
/// a terminal.
pub fn command(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bfi"));
    command
        .args(args)
        .env_remove("NO_COLOR")
        .env("TERM", "xterm-256color")
        .env("FORCE_COLOR", "1")
        .env("CLICOLOR_FORCE", "1");
    command
}
