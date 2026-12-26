//! Memory for machine code, which can be written or run, but not both at the
//! same time.

use std::ffi::{c_int, c_void};
use std::sync::atomic::AtomicPtr;
use std::sync::atomic::Ordering::{Acquire, Release};
use std::{ptr, slice};

unsafe extern "C" {
    fn mmap(
        at: *mut c_void,
        size: usize,
        protection: c_int,
        flags: c_int,
        file: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(at: *mut c_void, size: usize) -> c_int;
}

const READ: c_int = 1;
const WRITE: c_int = 2;
const RUN: c_int = 4;
const PRIVATE: c_int = 2;

/// The block of a program that has ended, for the next one. To give it back takes
/// the system longer than many programs run, and most often it's the last one.
static LEFT: AtomicPtr<u8> = AtomicPtr::new(ptr::null_mut());

/// One block that fills up from start to end.
pub struct Memory {
    start: *mut u8,
    used: usize,
}

impl Memory {
    /// The system only provides the part that's used.
    const SIZE: usize = 32 << 20;

    pub fn new() -> Option<Self> {
        let start = LEFT.swap(ptr::null_mut(), Acquire);
        if !start.is_null() {
            return Some(Self { start, used: 0 });
        }
        // SAFETY: this asks for new memory and changes no other.
        let start = unsafe {
            mmap(
                ptr::null_mut(),
                Self::SIZE,
                system::PROTECTION,
                PRIVATE | system::FLAGS,
                -1,
                0,
            )
        };
        (start.addr() != usize::MAX).then_some(Self {
            start: start.cast(),
            used: 0,
        })
    }

    /// Where the next code will be.
    pub fn next(&self) -> usize {
        self.start.addr() + self.used
    }

    /// Replaces an instruction of some code that has been added.
    pub fn replace(&mut self, address: usize, instruction: u32) {
        let place = self.start.with_addr(address);
        // SAFETY: as for `add`.
        unsafe {
            system::allow(self.start, WRITE);
            place.cast::<u32>().write(instruction);
            system::allow(self.start, RUN);
            system::renew(place, size_of::<u32>());
        }
    }

    /// Adds code and returns where it is. The function writes it into the room
    /// that's left, and returns how many instructions there are, or nothing if
    /// there's no code after all.
    pub fn add<T>(
        &mut self,
        write: impl FnOnce(&mut [u32]) -> Option<(usize, T)>,
    ) -> Option<(usize, T)> {
        let room = (Self::SIZE - self.used) / size_of::<u32>();
        // SAFETY: nobody else knows of this room, and no code runs while there's
        // more written: whoever calls this is part of the engine.
        unsafe {
            let place = self.start.add(self.used);
            system::allow(self.start, WRITE);
            let written = write(slice::from_raw_parts_mut(place.cast(), room));
            system::allow(self.start, RUN);
            let (count, result) = written?;
            let size = count * size_of::<u32>();
            system::renew(place, size);
            // Each piece begins with a new line of the processor's cache.
            self.used = (self.used + size).next_multiple_of(64).min(Self::SIZE);
            Some((place.addr(), result))
        }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // Nothing runs in it any more.
        let other = LEFT.swap(self.start, Release);
        if !other.is_null() {
            // SAFETY: that was the only pointer to it.
            unsafe { munmap(other.cast(), Self::SIZE) };
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::{READ, RUN, WRITE, c_int, c_void};

    unsafe extern "C" {
        fn pthread_jit_write_protect_np(protected: c_int);
        fn sys_icache_invalidate(start: *mut c_void, size: usize);
    }

    pub const PROTECTION: c_int = READ | WRITE | RUN;
    /// `MAP_ANON` and `MAP_JIT`.
    pub const FLAGS: c_int = 0x1000 | 0x800;

    /// Lets this thread either write the code or run it.
    pub unsafe fn allow(_: *mut u8, what: c_int) {
        unsafe { pthread_jit_write_protect_np(c_int::from(what == RUN)) }
    }

    /// Makes the processor read this code again.
    pub unsafe fn renew(start: *mut u8, size: usize) {
        unsafe { sys_icache_invalidate(start.cast(), size) }
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::arch::asm;

    use super::{Memory, READ, WRITE, c_int, c_void};

    unsafe extern "C" {
        fn mprotect(at: *mut c_void, size: usize, protection: c_int) -> c_int;
    }

    pub const PROTECTION: c_int = READ | WRITE;
    /// `MAP_ANONYMOUS`
    pub const FLAGS: c_int = 0x20;

    /// Lets the process either write the code or run it.
    pub unsafe fn allow(start: *mut u8, what: c_int) {
        let done = unsafe { mprotect(start.cast(), Memory::SIZE, READ | what) };
        assert_eq!(done, 0, "the system doesn't allow machine code");
    }

    /// Makes the processor read this code again.
    pub unsafe fn renew(start: *mut u8, size: usize) {
        // SAFETY: these instructions only write what's in the caches back to
        // memory and forget it.
        unsafe {
            let sizes: usize;
            asm!("mrs {}, ctr_el0", out(reg) sizes);
            let end = start.addr() + size;
            let line = 4 << (sizes >> 16 & 15);
            for at in (start.addr() & !(line - 1)..end).step_by(line) {
                asm!("dc cvau, {}", in(reg) at);
            }
            asm!("dsb ish");
            let line = 4 << (sizes & 15);
            for at in (start.addr() & !(line - 1)..end).step_by(line) {
                asm!("ic ivau, {}", in(reg) at);
            }
            asm!("dsb ish", "isb");
        }
    }
}
