//! Output in blocks, and a thread for blocks that don't fill up.
//!
//! A program may spend hours on its next line, so even part of a block has to
//! reach the reader promptly.

use std::io::{self, BufWriter, Write};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use crate::machine::Output;

/// Collects lines, like a `LineWriter`. Programs print a byte at a time, and
/// for that this is a few times as fast.
pub(super) struct Blocks<W: Write> {
    line: Vec<u8>,
    output: Writer<W>,
}

impl<W: Write + Send + 'static> Blocks<W> {
    /// Longer lines go out in pieces.
    const LONGEST: usize = 1024;

    pub fn new(output: W) -> Self {
        Self {
            line: Vec::with_capacity(Self::LONGEST),
            output: Writer::new(output),
        }
    }

    fn pass_on(&mut self) -> io::Result<()> {
        let written = self.output.write_all(&self.line);
        self.line.clear();
        written
    }
}

impl<W: Write + Send + 'static> Output for Blocks<W> {}

impl<W: Write + Send + 'static> Write for Blocks<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.write_all(bytes).map(|()| bytes.len())
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        for &byte in bytes {
            self.line.push(byte);
            if byte == b'\n' || self.line.len() >= Self::LONGEST {
                self.pass_on()?;
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.pass_on()?;
        self.output.flush()
    }
}

/// Writes the first lines one by one and later ones in blocks.
struct Writer<W: Write> {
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

impl<W: Write> Writer<W> {
    /// Starting the worker takes as long as writing about this many lines, and
    /// many programs print fewer.
    const DIRECT: u32 = 32;

    pub fn new(output: W) -> Self {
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

impl<W: Write + Send + 'static> Write for Writer<W> {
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
        let mut output = Blocks::new(Pipe(sender));
        // The first lines go out one by one, later ones when the worker wakes.
        for _ in 0..Writer::<Pipe>::DIRECT {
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
        for lines in [0, Writer::<Pipe>::DIRECT] {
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
}
