//! The program's input and output.
//!
//! Both are raw bytes. Only a Windows console gets anything else: the two
//! conversions it needs.

use std::io::{self, IsTerminal, Read, Write};

// Setting a timer takes numbers and a layout that depend on the system, so
// systems that turbofuck isn't released for get the thread too.
#[cfg(all(
    any(target_os = "linux", target_os = "macos"),
    any(target_arch = "aarch64", target_arch = "x86_64")
))]
#[path = "console/timer.rs"]
mod blocks;
#[cfg(not(all(
    any(target_os = "linux", target_os = "macos"),
    any(target_arch = "aarch64", target_arch = "x86_64")
)))]
#[path = "console/worker.rs"]
mod blocks;
/// The version for other systems, so its tests run on these as well.
#[cfg(all(test, unix))]
mod worker;

use blocks::Blocks;

/// Standard input, as the program reads it.
pub fn input() -> Box<dyn Read> {
    let stdin = stdin();
    if cfg!(windows) && stdin.is_terminal() {
        Box::new(LineFeeds(stdin))
    } else {
        Box::new(stdin)
    }
}

/// Groups what the program prints into blocks, which still go out before
/// input, on exit and on errors. Only a terminal gets unfinished lines too.
pub fn output() -> Box<dyn Write> {
    let stdout = stdout();
    if !stdout.is_terminal() {
        Box::new(Lines::new(Blocks::new(stdout)))
    } else if cfg!(windows) {
        Box::new(Text::new(Immediate(stdout)))
    } else {
        Box::new(Blocks::new(stdout))
    }
}

#[cfg(not(unix))]
use std::io::{stdin, stdout};

#[cfg(unix)]
fn stdin() -> Standard {
    Standard::new(0)
}

#[cfg(unix)]
fn stdout() -> Standard {
    Standard::new(1)
}

/// Standard input or output without the lock and the buffer that the standard
/// library adds. A program has its own buffers, and setting up a lock takes a
/// noticeable part of a short run.
#[cfg(unix)]
struct Standard(std::mem::ManuallyDrop<std::fs::File>);

#[cfg(unix)]
impl Standard {
    fn new(descriptor: std::os::fd::RawFd) -> Self {
        use std::os::fd::FromRawFd;
        // SAFETY: standard input and output stay open until the process ends,
        // and `ManuallyDrop` keeps this from closing them.
        Self(std::mem::ManuallyDrop::new(unsafe {
            std::fs::File::from_raw_fd(descriptor)
        }))
    }

    fn is_terminal(&self) -> bool {
        self.0.is_terminal()
    }

    /// Whoever started turbofuck may have closed it. The standard library then
    /// reads nothing and drops what's written, and so does this.
    fn unless_closed(result: io::Result<usize>, count: usize) -> io::Result<usize> {
        const CLOSED: i32 = 9;
        match result {
            Err(error) if error.raw_os_error() == Some(CLOSED) => Ok(count),
            result => result,
        }
    }
}

#[cfg(unix)]
impl Read for Standard {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        Self::unless_closed(self.0.read(buffer), 0)
    }
}

#[cfg(unix)]
impl Write for Standard {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Self::unless_closed(self.0.write(bytes), bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Collects lines, like a `LineWriter`. Programs print a byte at a time, and
/// for that this is a few times as fast.
struct Lines<W> {
    line: Vec<u8>,
    output: W,
}

impl<W: Write> Lines<W> {
    /// Longer lines go out in pieces.
    const LONGEST: usize = 1024;

    fn new(output: W) -> Self {
        let line = Vec::with_capacity(Self::LONGEST);
        Self { line, output }
    }

    fn pass_on(&mut self) -> io::Result<()> {
        let written = self.output.write_all(&self.line);
        self.line.clear();
        written
    }
}

impl<W: Write> Write for Lines<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.write_all(bytes).map(|()| bytes.len())
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        if let &[byte] = bytes {
            self.line.push(byte);
            if byte == b'\n' || self.line.len() >= Self::LONGEST {
                self.pass_on()?;
            }
            return Ok(());
        }
        // Several lines go out together.
        let end = bytes.iter().rposition(|&byte| byte == b'\n');
        let (lines, rest) = bytes.split_at(end.map_or(0, |end| end + 1));
        if !lines.is_empty() {
            self.line.extend_from_slice(lines);
            self.pass_on()?;
        }
        self.line.extend_from_slice(rest);
        if self.line.len() >= Self::LONGEST {
            self.pass_on()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.pass_on()?;
        self.output.flush()
    }
}

/// Shows every write at once. Some programs take minutes over a line.
struct Immediate<W>(W);

impl<W: Write> Write for Immediate<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.0.write(bytes)?;
        self.0.flush()?;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Keyboard input from a Windows console, where Enter sends CR and LF. It
/// sends only LF everywhere else, and that's what programs expect.
struct LineFeeds<R>(R);

impl<R: Read> Read for LineFeeds<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            let count = self.0.read(buffer)?;
            let mut kept = 0;
            for at in 0..count {
                if buffer[at] != b'\r' {
                    buffer[kept] = buffer[at];
                    kept += 1;
                }
            }
            // Nothing read means the end of input; nothing kept doesn't.
            if kept > 0 || count == 0 {
                return Ok(kept);
            }
        }
    }
}

/// Text for a Windows console, which refuses anything but UTF-8. Other bytes
/// show as U+FFFD, so they can't stop the program.
struct Text<W> {
    console: W,
    /// The start of a character whose last bytes haven't been written yet.
    partial: Vec<u8>,
}

impl<W> Text<W> {
    fn new(console: W) -> Self {
        let partial = Vec::new();
        Self { console, partial }
    }
}

impl<W: Write> Write for Text<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut rest = std::mem::take(&mut self.partial);
        rest.extend_from_slice(bytes);
        let mut text = String::new();
        while let Err(error) = str::from_utf8(&rest) {
            let valid = error.valid_up_to();
            text.push_str(&String::from_utf8_lossy(&rest[..valid]));
            let Some(invalid) = error.error_len() else {
                self.partial = rest.split_off(valid);
                rest.clear();
                break;
            };
            text.push(char::REPLACEMENT_CHARACTER);
            rest.drain(..valid + invalid);
        }
        text.push_str(&String::from_utf8_lossy(&rest));
        self.console.write_all(text.as_bytes())?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.console.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a console shows for these writes, one after the other.
    fn shown(writes: &[&[u8]]) -> String {
        let mut text = Text::new(Vec::new());
        for bytes in writes {
            text.write_all(bytes).unwrap();
        }
        String::from_utf8(text.console).unwrap()
    }

    #[test]
    fn characters_can_arrive_one_byte_at_a_time() {
        for word in ["plain", "žvrk", "日本", "🧠"] {
            let bytes: Vec<&[u8]> = word.as_bytes().chunks(1).collect();
            assert_eq!(shown(&bytes), word);
            assert_eq!(shown(&[word.as_bytes()]), word);
        }
    }

    #[test]
    fn bytes_that_are_not_text_show_as_replacements() {
        assert_eq!(shown(&[b"a\xffb"]), "a\u{fffd}b");
        assert_eq!(shown(&[b"\x80", b"\xfe", b"!"]), "\u{fffd}\u{fffd}!");
        // A character cut short by the next one loses only itself.
        assert_eq!(shown(&[b"\xc5", b"A"]), "\u{fffd}A");
        assert_eq!(shown(&[b"\xf0\x9f", b"\xc5\xbe"]), "\u{fffd}ž");
    }

    #[test]
    fn enter_reaches_the_program_as_a_line_feed() {
        let mut read = String::new();
        LineFeeds(&b"one\r\ntwo\r\n"[..])
            .read_to_string(&mut read)
            .unwrap();
        assert_eq!(read, "one\ntwo\n");
    }

    #[test]
    fn a_lone_carriage_return_does_not_end_the_input() {
        let mut keys = LineFeeds((&b"\r"[..]).chain(&b"\nmore"[..]));
        let mut buffer = [0; 8];
        assert_eq!(keys.read(&mut buffer).unwrap(), 5);
        assert_eq!(&buffer[..5], b"\nmore");
        assert_eq!(keys.read(&mut buffer).unwrap(), 0);
    }
}
