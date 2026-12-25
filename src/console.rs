//! The program's input and output.
//!
//! Both are raw bytes. Only a person at a terminal gets anything else: output
//! as soon as the program prints it and, on Windows, the two conversions its
//! console needs.

use std::io::{self, BufWriter, IsTerminal, Read, Write};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// Standard input, as the program reads it.
pub fn input() -> Box<dyn Read> {
    let stdin = stdin();
    if cfg!(windows) && stdin.is_terminal() {
        Box::new(LineFeeds(stdin))
    } else {
        Box::new(stdin)
    }
}

/// A terminal sees each byte immediately. On a pipe or file, group short
/// lines into blocks, still flushing before input, on exit and on errors.
pub fn output() -> Box<dyn Write> {
    let stdout = stdout();
    if !stdout.is_terminal() {
        Box::new(Lines::new(Blocks::new(stdout)))
    } else if cfg!(windows) {
        Box::new(Text::new(Immediate(stdout)))
    } else {
        Box::new(Immediate(stdout))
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

/// `Lines` delivers whole lines here. A program may spend hours on
/// its next line, so even a partial block has to reach the reader promptly.
struct Blocks<W: Write> {
    /// Where the first lines go, one by one.
    direct: Option<W>,
    /// How many more of them there can be.
    left: u32,
    shared: Option<Shared<W>>,
}

/// A block that a worker writes when the program doesn't fill it soon.
struct Shared<W: Write> {
    state: Arc<Mutex<io::Result<BufWriter<W>>>>,
    /// Tells the worker that there's something to write.
    ready: Option<mpsc::SyncSender<()>>,
}

impl<W: Write> Blocks<W> {
    /// Starting the worker takes as long as writing about this many lines, and
    /// many programs print fewer.
    const DIRECT: u32 = 32;

    fn new(output: W) -> Self {
        Self {
            direct: Some(output),
            left: Self::DIRECT,
            shared: None,
        }
    }
}

impl<W: Write + Send + 'static> Shared<W> {
    fn new(output: W) -> Self {
        let state = Arc::new(Mutex::new(Ok(BufWriter::new(output))));
        let shared = Arc::clone(&state);
        // Sleep only when there is output. Dropping the sender ends the
        // worker. The final flush in machine::run is synchronous.
        let (ready, timer) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new().spawn(move || {
            while timer.recv().is_ok() {
                std::thread::sleep(Duration::from_millis(10));
                let mut state = shared.lock().unwrap();
                let Ok(buffer) = &mut *state else { break };
                if !buffer.buffer().is_empty()
                    && let Err(error) = buffer.flush()
                {
                    *state = Err(error);
                    break;
                }
            }
        });
        let ready = worker.is_ok().then_some(ready);
        Self { state, ready }
    }
}

impl<W: Write> Shared<W> {
    fn with_buffer<T>(&self, f: impl FnOnce(&mut BufWriter<W>) -> io::Result<T>) -> io::Result<T> {
        let mut state = self.state.lock().unwrap();
        match &mut *state {
            Ok(buffer) => f(buffer),
            Err(error) => {
                let kind = error.kind();
                Err(std::mem::replace(error, io::Error::from(kind)))
            }
        }
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        self.with_buffer(|buffer| {
            let empty = buffer.buffer().is_empty();
            let count = buffer.write(bytes)?;
            match &self.ready {
                // An outstanding notification covers the new bytes too.
                Some(ready) if empty && !buffer.buffer().is_empty() => drop(ready.try_send(())),
                Some(_) => {}
                None => buffer.flush()?,
            }
            Ok(count)
        })
    }
}

impl<W: Write + Send + 'static> Write for Blocks<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.left == 0
            && let Some(output) = self.direct.take()
        {
            self.shared = Some(Shared::new(output));
        }
        match (&mut self.direct, &self.shared) {
            (Some(output), _) => {
                self.left -= 1;
                output.write(bytes)
            }
            (None, Some(shared)) => shared.write(bytes),
            (None, None) => unreachable!("the output is in one of them"),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match (&mut self.direct, &self.shared) {
            (Some(output), _) => output.flush(),
            (None, Some(shared)) => shared.with_buffer(Write::flush),
            (None, None) => unreachable!("the output is in one of them"),
        }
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

    struct Pipe(mpsc::Sender<Vec<u8>>);

    impl Write for Pipe {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0
                .send(bytes.to_vec())
                .map_err(|_| io::ErrorKind::BrokenPipe)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn complete_lines_reach_the_reader_even_if_the_program_pauses() {
        let (sender, reader) = mpsc::channel();
        let next = || reader.recv_timeout(Duration::from_secs(5)).unwrap();
        let mut output = Lines::new(Blocks::new(Pipe(sender)));
        // The first lines go out one by one, later ones when the worker wakes.
        for _ in 0..Blocks::<Pipe>::DIRECT {
            output.write_all(b"ready\nmo").unwrap();
            assert_eq!(next(), b"ready\n");
            output.write_all(b"re\n").unwrap();
            assert_eq!(next(), b"more\n");
        }
        output.write_all(b"unfinished").unwrap();
        output.flush().unwrap();
        assert_eq!(next(), b"unfinished");
    }

    #[test]
    fn a_reader_that_left_is_noticed_with_and_without_the_worker() {
        for lines in [0, Blocks::<Pipe>::DIRECT] {
            let (sender, reader) = mpsc::channel();
            let mut output = Blocks::new(Pipe(sender));
            for _ in 0..lines {
                output.write_all(b"line\n").unwrap();
            }
            drop(reader);
            let stopped = output.write_all(b"closed\n").and_then(|()| output.flush());
            assert_eq!(stopped.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
        }
    }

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
