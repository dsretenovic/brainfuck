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

const SIZE: usize = 8192;

/// A block that's being filled.
struct Block {
    bytes: [u8; SIZE],
    /// Where the bytes that still have to be written start and end.
    start: usize,
    end: usize,
    /// Whether the timer is running.
    timed: bool,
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
        if block.timed {
            // SAFETY: these bytes are there.
            let count = unsafe { write(1, waiting.as_ptr().cast(), waiting.len()) };
            match usize::try_from(count) {
                Ok(count) => block.start += count,
                // The program's next write meets the same error and can deal
                // with it.
                Err(_) => block.timed = false,
            }
        }
        block.timed
    });
    if timed != Some(false) {
        start();
    }
}

/// Writes the first lines one by one. Later ones go out in blocks if they come
/// quickly one after the other.
pub(super) struct Blocks {
    output: Standard,
    /// How many more lines go out one by one.
    direct: u32,
}

impl Blocks {
    /// Starting the timer for the first time takes as long as writing about
    /// this many lines, and many programs don't print more.
    ///
    /// The first one also makes sure that `write` has been called before the
    /// timer does it. A Mac with Apple silicon looks functions up when they're
    /// first called, as `start.rs` says, and that isn't allowed at any point.
    const DIRECT: u32 = 2;

    pub fn new(output: Standard) -> Self {
        Self {
            output,
            direct: Self::DIRECT,
        }
    }

    fn write_out(&mut self, block: &mut Block) -> io::Result<()> {
        let waiting = block.start..block.end;
        (block.start, block.end) = (0, 0);
        self.output.write_all(&block.bytes[waiting])
    }
}

impl Write for Blocks {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.direct > 0 {
            self.direct -= 1;
            return self.output.write(bytes);
        }
        SHARED.with(|block| {
            // Nothing has come for a while, so there's no reason to wait for more.
            if !block.timed {
                self.write_out(block)?;
                block.timed = start();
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
