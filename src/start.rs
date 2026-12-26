//! A faster start on Macs with Apple silicon.
//!
//! macOS looks up every system function a program links to before it starts,
//! and each takes about 2 microseconds. Turbofuck links to about 110 of them,
//! and running a Brainfuck program calls about 8. So each gets a stand-in
//! here, which looks the real one up the first time it's called. That takes
//! only half as long.
//!
//! Memory comes from a block that's part of turbofuck. Most programs need no
//! more than that, so the system's functions for it aren't looked up either.
//!
//! The standard library's own preparations are skipped too. Running a program
//! needs only one of them: writing to a closed pipe has to be an error instead
//! of the end of the process.

use std::alloc::{GlobalAlloc, Layout, System};
use std::arch::global_asm;
use std::cell::UnsafeCell;
use std::ffi::{OsString, c_char, c_int};
use std::os::unix::ffi::OsStringExt;
use std::sync::atomic::{AtomicUsize, Ordering};

unsafe extern "C" {
    safe fn signal(signal: c_int, handler: usize) -> usize;
}

const SIGPIPE: c_int = 13;
const SIG_IGN: usize = 1;

/// Where the system starts turbofuck.
#[unsafe(no_mangle)]
extern "C" fn main(count: c_int, arguments: *const *const c_char) -> c_int {
    signal(SIGPIPE, SIG_IGN);
    let count = usize::try_from(count).unwrap_or(0);
    let arguments = (1..count).map(|index| {
        let mut argument = Vec::new();
        // SAFETY: the system passes `count` pointers to text that ends in a 0
        // and stays there until the process ends.
        unsafe {
            let mut next = (*arguments.add(index)).cast::<u8>();
            // Looking for the end first would need one more system function.
            while *next != 0 {
                argument.push(*next);
                next = next.add(1);
            }
        }
        OsString::from_vec(argument)
    });
    crate::start(arguments.collect()).into()
}

/// Hands out one block of memory from start to end. Nothing is used twice, and
/// what doesn't fit any more comes from the system.
#[repr(C)]
struct Memory {
    used: AtomicUsize,
    block: UnsafeCell<[u8; Memory::SIZE]>,
}

#[global_allocator]
static MEMORY: Memory = Memory {
    used: AtomicUsize::new(0),
    block: UnsafeCell::new([0; Memory::SIZE]),
};

// SAFETY: `used` only grows, so no two threads get the same part of the block.
unsafe impl Sync for Memory {}

impl Memory {
    /// The default tape fits, and so does everything else most programs need.
    /// With twice as much, turbofuck starts later.
    const SIZE: usize = 12 << 20;

    /// A part of the block that nobody has used, so it's still full of zeros.
    fn take(&self, layout: Layout) -> Option<*mut u8> {
        // Aligning it can move its start by almost as much as its alignment.
        let size = layout.size() + layout.align() - 1;
        let fits = |used| size <= Self::SIZE.saturating_sub(used);
        if !fits(self.used.load(Ordering::Relaxed)) {
            return None;
        }
        // Another thread may have been faster.
        let used = self.used.fetch_add(size, Ordering::Relaxed);
        // SAFETY: the part ends inside of the block.
        fits(used).then(|| unsafe {
            let part = self.block.get().cast::<u8>().add(used);
            part.add(part.align_offset(layout.align()))
        })
    }

    fn holds(&self, part: *mut u8) -> bool {
        let start = self.block.get().addr();
        (start..start + Self::SIZE).contains(&part.addr())
    }
}

// SAFETY: a part of the block is as large and as aligned as it has to be, and
// nobody else gets it. The system answers for the rest.
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.take(layout)
            .unwrap_or_else(|| unsafe { System.alloc(layout) })
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.take(layout)
            .unwrap_or_else(|| unsafe { System.alloc_zeroed(layout) })
    }

    unsafe fn dealloc(&self, part: *mut u8, layout: Layout) {
        if !self.holds(part) {
            unsafe { System.dealloc(part, layout) }
        }
    }

    unsafe fn realloc(&self, part: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        unsafe {
            if !self.holds(part) {
                return System.realloc(part, layout, size);
            }
            if size <= layout.size() {
                return part;
            }
            let larger = self.alloc(Layout::from_size_align_unchecked(size, layout.align()));
            if !larger.is_null() {
                larger.copy_from_nonoverlapping(part, layout.size());
            }
            larger
        }
    }
}

/// Defines stand-ins for system functions.
///
/// A stand-in jumps to the function whose address its slot holds. The first
/// time that's `find`, below. It changes only x16 and x17, which any call may
/// change, so it works for every function, whatever its parameters are.
macro_rules! look_up_when_called {
    ($($name:literal)*) => {$(
        global_asm!(
            concat!(".zerofill __DATA,__bss,l_slot_", $name, ",8,3"),
            ".section __TEXT,__cstring,cstring_literals",
            concat!("l_name_", $name, ": .asciz \"", $name, "\""),
            ".text",
            concat!(".globl _", $name),
            ".p2align 2",
            concat!("_", $name, ":"),
            concat!("adrp x17, l_slot_", $name, "@PAGE"),
            concat!("add x17, x17, l_slot_", $name, "@PAGEOFF"),
            "ldr x16, [x17]",
            "cbz x16, 1f",
            "br x16",
            concat!("1: adrp x16, l_name_", $name, "@PAGE"),
            concat!("add x16, x16, l_name_", $name, "@PAGEOFF"),
            "b l_find",
        );
    )*};
}

// A name that nothing calls any more does no harm, and a function missing here
// only takes its 2 microseconds.
look_up_when_called! {
    "_NSGetArgc" "_NSGetArgv" "_NSGetEnviron" "_NSGetExecutablePath"
    "_Unwind_Backtrace" "_Unwind_DeleteException" "_Unwind_GetDataRelBase"
    "_Unwind_GetIP" "_Unwind_GetIPInfo" "_Unwind_GetLanguageSpecificData"
    "_Unwind_GetRegionStart" "_Unwind_GetTextRelBase" "_Unwind_RaiseException"
    "_Unwind_Resume" "_Unwind_SetGR" "_Unwind_SetIP" "__error"
    "_dyld_get_image_header" "_dyld_get_image_name" "_dyld_get_image_vmaddr_slide"
    "_dyld_image_count" "_exit" "_tlv_atexit" "abort" "bzero" "calloc" "chdir"
    "chroot" "clock_gettime" "close" "closedir" "dirfd" "dispatch_release"
    "dispatch_semaphore_create" "dispatch_semaphore_signal"
    "dispatch_semaphore_wait" "dispatch_time" "dup" "dup2" "execvp" "fcntl" "fork"
    "free" "fstat" "getcwd" "getenv" "ioctl" "isatty" "malloc" "memcmp" "memcpy"
    "memmove" "mmap" "mprotect" "munmap" "nanosleep" "open" "opendir" "pause" "pipe"
    "poll" "posix_memalign" "posix_spawn_file_actions_adddup2"
    "posix_spawn_file_actions_destroy" "posix_spawn_file_actions_init"
    "posix_spawnattr_destroy" "posix_spawnattr_init" "posix_spawnattr_setflags"
    "posix_spawnattr_setpgroup" "posix_spawnattr_setsigdefault" "posix_spawnp"
    "pthread_attr_destroy" "pthread_attr_init" "pthread_attr_setstacksize"
    "pthread_create" "pthread_detach" "pthread_get_stackaddr_np"
    "pthread_get_stacksize_np" "pthread_jit_write_protect_np"
    "pthread_mutex_destroy" "pthread_mutex_init"
    "pthread_mutex_lock" "pthread_mutex_trylock" "pthread_mutex_unlock"
    "pthread_mutexattr_destroy" "pthread_mutexattr_init" "pthread_mutexattr_settype"
    "pthread_self" "pthread_setname_np" "pthread_threadid_np" "read" "readdir"
    "readv" "realloc" "realpath$DARWIN_EXTSN" "sched_yield" "setgid" "setgroups"
    "setitimer" "setpgid" "setsid" "setuid" "sigaction" "sigaddset" "sigaltstack"
    "sigemptyset" "signal" "strerror_r" "strlen" "sys_icache_invalidate"
    "sysconf" "waitpid" "write" "writev"
}

// `find` gets the function's name in x16 and its slot in x17. It keeps every
// register that can hold an argument, asks the system for the function's
// address, puts that in the slot and goes there. -1 is RTLD_NEXT: look past
// this program, which has a stand-in under the same name.
global_asm!(
    ".text",
    ".p2align 2",
    "l_find:",
    "stp x29, x30, [sp, #-16]!",
    "mov x29, sp",
    "stp x0, x1, [sp, #-16]!",
    "stp x2, x3, [sp, #-16]!",
    "stp x4, x5, [sp, #-16]!",
    "stp x6, x7, [sp, #-16]!",
    "stp x8, x17, [sp, #-16]!",
    "stp q0, q1, [sp, #-32]!",
    "stp q2, q3, [sp, #-32]!",
    "stp q4, q5, [sp, #-32]!",
    "stp q6, q7, [sp, #-32]!",
    "mov x0, #-1",
    "mov x1, x16",
    "bl _dlsym",
    "cbz x0, 1f",
    "mov x16, x0",
    "ldp q6, q7, [sp], #32",
    "ldp q4, q5, [sp], #32",
    "ldp q2, q3, [sp], #32",
    "ldp q0, q1, [sp], #32",
    "ldp x8, x17, [sp], #16",
    "str x16, [x17]",
    "ldp x6, x7, [sp], #16",
    "ldp x4, x5, [sp], #16",
    "ldp x2, x3, [sp], #16",
    "ldp x0, x1, [sp], #16",
    "ldp x29, x30, [sp], #16",
    "br x16",
    "1: brk #1",
);
