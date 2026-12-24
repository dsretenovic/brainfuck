//! The program's input and output.
//!
//! Both are raw bytes. Only a person at a terminal gets anything else: output
//! as soon as the program prints it and, on Windows, the two conversions its
//! console needs.

use std::io::{self, IsTerminal, Read, Write};

/// Standard input, as the program reads it.
pub fn input() -> Box<dyn Read> {
    let stdin = io::stdin().lock();
    if cfg!(windows) && stdin.is_terminal() {
        Box::new(LineFeeds(stdin))
    } else {
        Box::new(stdin)
    }
}

/// Standard output, as the program writes it. Files and pipes get it a line at
/// a time: a larger buffer would hold back a slow program's output for hours.
pub fn output() -> Box<dyn Write> {
    let stdout = io::stdout().lock();
    if !stdout.is_terminal() {
        Box::new(stdout)
    } else if cfg!(windows) {
        Box::new(Text::new(Immediate(stdout)))
    } else {
        Box::new(Immediate(stdout))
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
