//! Output in blocks, and a timer for blocks that don't fill up.
//!
//! How large a block gets depends on how fast the program prints. One that prints
//! a lot fills whole blocks, and one that takes a while for each byte has every
//! byte written at once.
//!
//! A program may also stop printing and compute for hours, so even part of a block
//! has to reach the reader promptly. A thread could see to that, but starting one
//! takes longer than many programs run. Even the timer only starts once a program
//! has run for a moment.

use std::cell::UnsafeCell;
use std::ffi::{c_int, c_void};
use std::io::{self, Write};
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::Standard;
use crate::machine::{Output, Room};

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

/// The bytes of a block, which the program fills by itself.
struct Bytes(UnsafeCell<[u8; SIZE]>);

// SAFETY: each byte is only read after it has been written, and only written
// again after `Block::clear`.
unsafe impl Sync for Bytes {}

static BYTES: Bytes = Bytes(UnsafeCell::new([0; SIZE]));
static ROOM: Room = Room::none();

/// What's known about the block.
struct Block {
    /// Where the bytes that still have to be written start.
    start: usize,
    /// Whether the program has only just begun. What it prints can wait then,
    /// even without the timer.
    early: bool,
    /// Whether the timer is running.
    timed: bool,
    /// How many bytes to collect before they're written.
    size: usize,
    /// Nothing until the first block is full or the timer has gone off: many
    /// programs end before that.
    pace: Option<Pace>,
}

/// How fast the program prints.
struct Pace {
    /// When it was measured first, and last.
    began: Instant,
    last: Instant,
}

impl Pace {
    fn new() -> Self {
        let began = Instant::now();
        Self { began, last: began }
    }

    /// How long the program should print into a block. Writing one takes about a
    /// microsecond, so this is less for a program that hasn't run for long. Its
    /// output is never late by more than a small part of the time it took, and
    /// writing it costs even less.
    fn goal(&self, now: Instant) -> Duration {
        const LEAST: Duration = Duration::from_micros(100);
        const MOST: Duration = Duration::from_millis(5);
        ((now - self.began) / 128).clamp(LEAST, MOST)
    }

    /// Measures again, after this many bytes. Returns how many to collect next, if
    /// it was this many the last time.
    fn measure(&mut self, count: usize, size: usize) -> usize {
        let now = Instant::now();
        let (goal, taken) = (self.goal(now), now - self.last);
        self.last = now;
        if taken < goal {
            // Not much more at once, because it may take a break soon.
            (2 * size).min(SIZE)
        } else {
            let count = count as u128 * goal.as_nanos() / taken.as_nanos();
            (count as usize).max(1)
        }
    }
}

/// The timer can interrupt the program at any point, also while it changes the
/// block. So whoever uses the block locks it, and the timer comes back later if
/// it's locked. Only a program that adds bytes by itself doesn't do that: the
/// timer never changes where the next one goes.
struct Shared {
    locked: AtomicBool,
    block: UnsafeCell<Block>,
}

// SAFETY: whoever uses the block has locked it.
unsafe impl Sync for Shared {}

static SHARED: Shared = Shared {
    locked: AtomicBool::new(false),
    block: UnsafeCell::new(Block {
        start: 0,
        early: true,
        timed: false,
        size: SIZE,
        pace: None,
    }),
};

impl Block {
    /// The bytes that still have to be written.
    fn waiting(&self) -> &'static [u8] {
        let start = BYTES.0.get().cast::<u8>();
        let end = ROOM.next().addr() - start.addr();
        // SAFETY: the program has added all bytes up to the end.
        unsafe { slice::from_raw_parts(start.add(self.start), end - self.start) }
    }

    /// Goes on with an empty block. The byte that fills it goes through
    /// [`Blocks`] again.
    fn clear(&mut self) {
        self.start = 0;
        self.timed = self.timed || self.size > 1 && !self.early && start();
        // Later nothing can wait without the timer.
        let room = if self.timed || self.early {
            self.size - 1
        } else {
            0
        };
        let first = BYTES.0.get().cast::<u8>();
        // SAFETY: only the program writes to the bytes from now on.
        unsafe { ROOM.open(first, first.add(room)) };
    }
}

impl Shared {
    fn with<T>(&self, work: impl FnOnce(&mut Block) -> T) -> T {
        self.try_with(work)
            .expect("the timer is done before the program goes on")
    }

    fn try_with<T>(&self, work: impl FnOnce(&mut Block) -> T) -> Option<T> {
        if self.locked.swap(true, Ordering::Acquire) {
            return None;
        }
        // SAFETY: it's locked now.
        let result = work(unsafe { &mut *self.block.get() });
        self.locked.store(false, Ordering::Release);
        Some(result)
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
        let waiting = block.waiting();
        block.timed = !waiting.is_empty();
        // The next byte goes straight out, and shows how fast the program is.
        ROOM.close();
        if block.pace.is_none() {
            block.size = 1;
        }
        if block.timed {
            // SAFETY: these bytes are there.
            let count = unsafe { write(1, waiting.as_ptr().cast(), waiting.len()) };
            // After an error they stay here. The next byte meets the same error,
            // and the program can deal with it then.
            block.start += usize::try_from(count).unwrap_or(0);
        }
        block.timed
    });
    if timed != Some(false) {
        start();
    }
}

/// Standard output in blocks.
pub(super) struct Blocks {
    output: Standard,
}

impl Blocks {
    pub fn new(output: Standard) -> Self {
        SHARED.with(Block::clear);
        Self { output }
    }

    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn write_out(&mut self, block: &mut Block) -> io::Result<()> {
        let waiting = block.waiting();
        // Nothing can be added before this is done.
        block.clear();
        self.output.write_all(waiting)
    }
}

impl Write for Blocks {
    /// The program only calls this when there's no room: for the byte that fills a
    /// block, and for the next one after the timer has gone off.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let Some(&byte) = bytes.first() else {
            return Ok(0);
        };
        SHARED.with(|block| {
            let next = ROOM.next();
            // SAFETY: the room always ends before the last byte of a block.
            unsafe {
                next.write(byte);
                ROOM.open(next.add(1), ptr::null_mut());
            }
            let count = next.addr() + 1 - BYTES.0.get().addr();
            let pace = block.pace.get_or_insert_with(Pace::new);
            block.size = pace.measure(count, block.size);
            self.write_out(block)
        })?;
        Ok(1)
    }

    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn flush(&mut self) -> io::Result<()> {
        SHARED.with(|block| self.write_out(block))
    }
}

impl Output for Blocks {
    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn room(&self) -> &'static Room {
        &ROOM
    }

    #[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
    fn be_prompt(&mut self) -> io::Result<()> {
        SHARED.with(|block| {
            if !block.early {
                return Ok(());
            }
            if cfg!(apple_silicon) {
                // This Mac looks a function up when it's first called, as
                // `start.rs` says, and `late` isn't allowed to do that.
                // SAFETY: it's 0 bytes, and there's no file -1.
                unsafe { write(-1, ptr::null(), 0) };
            }
            block.early = false;
            block.timed = start();
            if !block.timed {
                return self.write_out(block);
            }
            if block.pace.is_none() {
                // So much has taken as long as a block may take at first. The
                // timer would only notice much later that no more is coming.
                let count = block.waiting().len();
                block.size = count.max(1);
                let next = ROOM.next();
                // SAFETY: both ends are in the block, and only the program writes
                // to the bytes between them.
                unsafe { ROOM.open(next, next.add(block.size.min(SIZE - count) - 1)) };
            }
            Ok(())
        })
    }
}
