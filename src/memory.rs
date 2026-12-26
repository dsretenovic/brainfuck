//! Turbofuck's memory on Macs with Apple silicon.
//!
//! It comes from a block that's part of turbofuck. Most programs need no more
//! than that, so the system's functions for memory aren't even looked up. The
//! first use of every 16 KB of the block takes about a microsecond, so memory
//! that's free again goes first.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

/// The default tape fits, and so does everything else most programs need. With
/// twice as much, turbofuck starts later.
const SIZE: usize = 12 << 20;
/// Every part of the block is at least this large, and aligned to it.
const SMALLEST: usize = 16;
/// Larger parts aren't used again.
const LARGEST: usize = 1 << 20;
/// One for each power of two.
const LISTS: usize = LARGEST.ilog2() as usize + 1;

/// Hands out parts of one block of memory. What doesn't fit any more comes from
/// the system.
#[repr(C)]
pub struct Memory {
    /// How much of the block has ever been used.
    used: AtomicUsize,
    /// The parts that are free again, by size. Each begins with the address of
    /// the next one.
    free: [AtomicPtr<u8>; LISTS],
    block: Block,
}

#[repr(align(16))]
struct Block(UnsafeCell<[u8; SIZE]>);

// SAFETY: `used` only grows, and only one thread at a time has a list, so no two
// of them get the same part of the block.
unsafe impl Sync for Memory {}

/// How much of the block something gets. That's a power of two, so whatever
/// needs about as much can have it next.
fn size(layout: Layout) -> usize {
    let size = layout.size().max(SMALLEST);
    if size > LARGEST {
        size.next_multiple_of(SMALLEST)
    } else {
        size.next_power_of_two()
    }
}

impl Memory {
    pub const fn new() -> Self {
        Self {
            used: AtomicUsize::new(0),
            free: [const { AtomicPtr::new(ptr::null_mut()) }; LISTS],
            block: Block(UnsafeCell::new([0; SIZE])),
        }
    }

    /// A part of the block that nobody has used, so it's still full of zeros.
    fn take(&self, layout: Layout) -> Option<*mut u8> {
        // Aligning it can move its start by almost as much as its alignment.
        let further = Some(layout.align()).filter(|align| *align > SMALLEST);
        let size = size(layout) + further.unwrap_or(0);
        let fits = |used| size <= SIZE.saturating_sub(used);
        if !fits(self.used.load(Ordering::Relaxed)) {
            return None;
        }
        // Another thread may have been faster.
        let used = self.used.fetch_add(size, Ordering::Relaxed);
        // SAFETY: the part ends inside of the block.
        fits(used).then(|| unsafe {
            let part = self.block.0.get().cast::<u8>().add(used);
            part.add(part.align_offset(layout.align()))
        })
    }

    fn list(&self, size: usize) -> Option<&AtomicPtr<u8>> {
        (size <= LARGEST).then(|| &self.free[size.ilog2() as usize])
    }

    /// A part that's free again. Its whole list is away for a moment, so another
    /// thread can't take the same part.
    fn reuse(&self, layout: Layout) -> Option<*mut u8> {
        let list = self.list(size(layout))?;
        if layout.align() > SMALLEST || list.load(Ordering::Relaxed).is_null() {
            return None;
        }
        let part = list.swap(ptr::null_mut(), Ordering::Acquire);
        if part.is_null() {
            return None;
        }
        // SAFETY: that's what `put_back` has written there, and now this thread
        // is the only one that knows of the part.
        let next = unsafe { part.cast::<*mut u8>().read() };
        // If another thread has begun a new list, nobody uses this one's rest.
        let _ = list.compare_exchange(ptr::null_mut(), next, Ordering::Release, Ordering::Relaxed);
        Some(part)
    }

    /// # Safety
    ///
    /// The part has to be one of the block, and nobody may use it any more.
    unsafe fn put_back(&self, part: *mut u8, layout: Layout) {
        let Some(list) = self.list(size(layout)) else {
            return;
        };
        let mut next = list.load(Ordering::Relaxed);
        loop {
            // SAFETY: every part has room for an address and is aligned for it.
            unsafe { part.cast::<*mut u8>().write(next) };
            match list.compare_exchange_weak(next, part, Ordering::Release, Ordering::Relaxed) {
                Ok(_) => return,
                Err(now) => next = now,
            }
        }
    }

    fn holds(&self, part: *mut u8) -> bool {
        let start = self.block.0.get().addr();
        (start..start + SIZE).contains(&part.addr())
    }
}

// SAFETY: a part of the block is as large and as aligned as it has to be, and
// nobody else gets it until it's free. The system answers for the rest.
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.reuse(layout)
            .or_else(|| self.take(layout))
            .unwrap_or_else(|| unsafe { System.alloc(layout) })
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.take(layout)
            .unwrap_or_else(|| unsafe { System.alloc_zeroed(layout) })
    }

    unsafe fn dealloc(&self, part: *mut u8, layout: Layout) {
        unsafe {
            if self.holds(part) {
                self.put_back(part, layout);
            } else {
                System.dealloc(part, layout);
            }
        }
    }

    unsafe fn realloc(&self, part: *mut u8, layout: Layout, new: usize) -> *mut u8 {
        unsafe {
            if !self.holds(part) {
                return System.realloc(part, layout, new);
            }
            let after = Layout::from_size_align_unchecked(new, layout.align());
            if size(after) == size(layout) {
                return part;
            }
            let other = self.alloc(after);
            if !other.is_null() {
                other.copy_from_nonoverlapping(part, new.min(layout.size()));
                self.put_back(part, layout);
            }
            other
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(size: usize, align: usize) -> Layout {
        Layout::from_size_align(size, align).unwrap()
    }

    #[test]
    fn memory_that_is_free_again_goes_first() {
        static MEMORY: Memory = Memory::new();
        unsafe {
            let first = MEMORY.alloc(layout(100, 8));
            let second = MEMORY.alloc(layout(100, 8));
            assert_ne!(first, second);
            MEMORY.dealloc(first, layout(100, 8));
            MEMORY.dealloc(second, layout(100, 8));
            assert_eq!(MEMORY.alloc(layout(65, 1)), second);
            assert_eq!(MEMORY.alloc(layout(128, 16)), first);
            // It's no longer full of zeros, or not aligned enough.
            MEMORY.dealloc(first, layout(128, 16));
            assert_ne!(MEMORY.alloc_zeroed(layout(128, 8)), first);
            assert_eq!(MEMORY.alloc(layout(128, 4096)).align_offset(4096), 0);
            assert_eq!(MEMORY.alloc(layout(128, 8)), first);
        }
        let used = MEMORY.used.load(Ordering::Relaxed);
        for _ in 0..100 {
            unsafe {
                let part = MEMORY.alloc(layout(LARGEST, 8));
                assert!(MEMORY.holds(part));
                MEMORY.dealloc(part, layout(LARGEST, 8));
            }
        }
        assert_eq!(MEMORY.used.load(Ordering::Relaxed), used + LARGEST);
    }

    #[test]
    fn what_does_not_fit_comes_from_the_system() {
        static MEMORY: Memory = Memory::new();
        unsafe {
            let all = layout(SIZE - SMALLEST, 8);
            let part = MEMORY.alloc_zeroed(all);
            assert!(MEMORY.holds(part));
            let small = MEMORY.alloc(layout(1, 1));
            assert!(MEMORY.holds(small));
            let other = MEMORY.realloc(small, layout(1, 1), 1000);
            assert!(!MEMORY.holds(other));
            MEMORY.dealloc(other, layout(1000, 1));
            let zeros = MEMORY.alloc_zeroed(all);
            assert!(!MEMORY.holds(zeros));
            MEMORY.dealloc(zeros, all);
        }
    }

    /// Several threads fill their parts with numbers of their own, and find them
    /// again later.
    #[test]
    fn no_two_have_the_same_memory() {
        static MEMORY: Memory = Memory::new();
        let work = |thread: u32| {
            let mut random = thread + 1;
            let mut next = |below: u32| {
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (random >> 8) % below
            };
            let mut parts: Vec<(*mut u8, Layout, u8)> = Vec::new();
            let holds = |(part, layout, value): (*mut u8, Layout, u8), size: usize| {
                assert_eq!(part.align_offset(layout.align()), 0);
                (0..size).all(|at| unsafe { *part.add(at) } == value)
            };
            for round in 0..200_000_u32 {
                let most = 2 << next(12);
                let size = 1 + next(most) as usize;
                let value = (round % 63 * 4 + thread) as u8;
                if parts.len() < 100 && next(2) == 0 {
                    let layout = layout(size, 1 << next(7));
                    let part = if next(4) == 0 {
                        let part = unsafe { MEMORY.alloc_zeroed(layout) };
                        assert!(holds((part, layout, 0), size));
                        part
                    } else {
                        unsafe { MEMORY.alloc(layout) }
                    };
                    unsafe { part.write_bytes(value, size) };
                    parts.push((part, layout, value));
                } else if !parts.is_empty() {
                    let at = next(parts.len() as u32) as usize;
                    let (part, old, before) = parts.swap_remove(at);
                    assert!(holds((part, old, before), old.size()));
                    if next(3) == 0 {
                        let new = layout(size, old.align());
                        let part = unsafe { MEMORY.realloc(part, old, size) };
                        assert!(holds((part, new, before), size.min(old.size())));
                        unsafe { part.write_bytes(value, size) };
                        parts.push((part, new, value));
                    } else {
                        unsafe { MEMORY.dealloc(part, old) };
                    }
                }
            }
        };
        std::thread::scope(|scope| {
            for thread in 0..4 {
                scope.spawn(move || work(thread));
            }
        });
    }
}
