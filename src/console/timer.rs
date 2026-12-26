//! Output in blocks, and a timer for blocks that don't fill up.
//!
//! A program may spend hours on its next line, so even part of a block has to
//! reach the reader promptly. A thread could see to that, but starting one
//! takes longer than many programs run.

use std::cell::UnsafeCell;
use std::ffi::{c_int, c_void};
use std::io::{self, Write};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use super::Standard;

unsafe extern "C" {
    fn setitimer(which: c_int, value: &[i64; 4], old: *mut [i64; 4]) -> c_int;
    fn signal(signal: c_int, handler: extern "C" fn(c_int)) -> usize;
    fn write(descriptor: c_int, bytes: *const c_void, count: usize) -> isize;
}

/// Counts only the time the program computes. Waiting for input isn't part of
/// it, but by then there's nothing left to write.
const ITIMER_VIRTUAL: c_int = 1;
const SIGVTALRM: c_int = 26;

/// How long a block waits: no time between repetitions, because there are none,
/// and then 0 seconds and this many microseconds. A Mac only looks at the timer
/// every 10 milliseconds, so it can take twice as long.
const WAIT: [i64; 4] = [0, 0, 0, 5000];

/// How many lines go straight out each time the timer has gone off, before more
/// of them are collected. So a program that prints a line now and then never has
/// to wait, and writing this few takes next to no time.
const DIRECT: u32 = 8;

const SIZE: usize = 8192;

/// A block that's being filled.
struct Block {
    bytes: [u8; SIZE],
    /// Where the bytes that still have to be written start and end.
    start: usize,
    end: usize,
    /// Whether the timer is running.
    timed: bool,
    /// How many more lines go straight out.
    direct: u32,
}

/// The timer can interrupt the program at any point, also while it changes the
/// block. So whoever uses the block locks it, and the timer comes back later if
/// it's locked.
struct Shared {
    locked: AtomicBool,
    block: UnsafeCell<Block>,
}

// SAFETY: whoever uses the block has locked it.
unsafe impl Sync for Shared {}

static SHARED: Shared = Shared {
    locked: AtomicBool::new(false),
    block: UnsafeCell::new(Block {
        bytes: [0; SIZE],
        start: 0,
        end: 0,
        timed: false,
        direct: 0,
    }),
};

impl Shared {
    /// Waits for the block. That can only take time if the timer runs on
    /// another thread, because on this one it's done before anything goes on.
    fn with<T>(&self, work: impl FnOnce(&mut Block) -> T) -> T {
        while self.locked.swap(true, Ordering::Acquire) {
            std::hint::spin_loop();
        }
        self.unlock_after(work)
    }

    fn try_with<T>(&self, work: impl FnOnce(&mut Block) -> T) -> Option<T> {
        let free = !self.locked.swap(true, Ordering::Acquire);
        free.then(|| self.unlock_after(work))
    }

    fn unlock_after<T>(&self, work: impl FnOnce(&mut Block) -> T) -> T {
        // SAFETY: the caller has just locked it.
        let result = work(unsafe { &mut *self.block.get() });
        self.locked.store(false, Ordering::Release);
        result
    }
}

/// Starts the timer, or says that it can't.
fn start() -> bool {
    // SAFETY: `late` does only what's allowed at any point of a program.
    unsafe {
        signal(SIGVTALRM, late);
        setitimer(ITIMER_VIRTUAL, &WAIT, ptr::null_mut()) == 0
    }
}

/// Writes what has waited for too long, until nothing new comes. The system
/// calls this in the middle of anything the program does, so it can't use much
/// of the standard library.
extern "C" fn late(_: c_int) {
    let timed = SHARED.try_with(|block| {
        let waiting = &block.bytes[block.start..block.end];
        block.timed = !waiting.is_empty();
        block.direct = DIRECT;
        if block.timed {
            // SAFETY: these bytes are there.
            let count = unsafe { write(1, waiting.as_ptr().cast(), waiting.len()) };
            // After an error they stay here. The program's next line goes straight
            // out, so that meets the same error and can deal with it.
            block.start += usize::try_from(count).unwrap_or(0);
        }
        block.timed
    });
    if timed != Some(false) {
        start();
    }
}

/// Collects lines that come quickly one after the other, and all of them until
/// the timer has gone off once: many programs end before that.
pub(super) struct Blocks {
    output: Standard,
}

impl Blocks {
    pub fn new(output: Standard) -> Self {
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            // This Mac looks a function up when it's first called, as `start.rs`
            // says, and `late` isn't allowed to do that.
            // SAFETY: it's 0 bytes, and there's no file -1.
            unsafe { write(-1, ptr::null(), 0) };
        }
        SHARED.with(|block| block.timed = start());
        Self { output }
    }

    fn write_out(&mut self, block: &mut Block) -> io::Result<()> {
        let waiting = block.start..block.end;
        (block.start, block.end) = (0, 0);
        self.output.write_all(&block.bytes[waiting])
    }
}

impl Write for Blocks {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        SHARED.with(|block| {
            if !block.timed {
                block.timed = start();
            }
            if block.direct > 0 || !block.timed {
                block.direct = block.direct.saturating_sub(1);
                self.write_out(block)?;
                return self.output.write(bytes);
            }
            if bytes.len() > SIZE - block.end {
                self.write_out(block)?;
            }
            if bytes.len() > SIZE {
                return self.output.write(bytes);
            }
            let end = block.end + bytes.len();
            block.bytes[block.end..end].copy_from_slice(bytes);
            block.end = end;
            Ok(bytes.len())
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        SHARED.with(|block| self.write_out(block))
    }
}
