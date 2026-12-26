//! A faster start on Macs with Apple silicon.
//!
//! macOS looks up every system function a program links to before it starts,
//! and each takes about 2 microseconds. Turbofuck links to about 110 of them,
//! and running a Brainfuck program calls about 8. So each gets a stand-in
//! here, which looks the real one up the first time it's called. That takes
//! only half as long.
//!
//! Memory comes from [`Memory`], which most of the time needs none of them.
//!
//! The standard library's own preparations are skipped too. Running a program
//! needs only one of them: writing to a closed pipe has to be an error instead
//! of the end of the process.

use std::arch::global_asm;
use std::ffi::{OsString, c_char, c_int};
use std::os::unix::ffi::OsStringExt;

use crate::memory::Memory;

unsafe extern "C" {
    safe fn signal(signal: c_int, handler: usize) -> usize;
}

const SIGPIPE: c_int = 13;
const SIG_IGN: usize = 1;

/// Where the system starts turbofuck.
#[unsafe(no_mangle)]
#[cfg_attr(apple_silicon, unsafe(link_section = "__TEXT,__start,regular,pure_instructions"))]
extern "C" fn main(count: c_int, arguments: *const *const c_char) -> c_int {
    signal(SIGPIPE, SIG_IGN);
    let count = usize::try_from(count).unwrap_or(0);
    let arguments = (1..count).map(|index| {
        let mut argument = Vec::with_capacity(128);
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

#[global_allocator]
static MEMORY: Memory = Memory::new();

/// Defines stand-ins for system functions.
///
/// A stand-in jumps to the function whose address its slot holds. The first
/// time that's `find`, below. It changes only x16 and x17, which any call may
/// change, so it works for every function, whatever its parameters are.
macro_rules! look_up_when_called {
    ($($name:literal)*) => {$(
        look_up_when_called!($name as "_");
    )*};
    ($name:literal as $prefix:literal) => {
        global_asm!(
            concat!(".globl ", $prefix, $name),
            concat!(".zerofill __DATA,__common,l_slot_", $name, ",8,3"),
            ".section __TEXT,__start,regular,pure_instructions",
            concat!("l_name_", $name, ": .asciz \"", $name, "\""),
            ".p2align 2",
            concat!($prefix, $name, ":"),
            concat!("adrp x17, l_slot_", $name, "@PAGE"),
            concat!("add x17, x17, l_slot_", $name, "@PAGEOFF"),
            "ldr x16, [x17]",
            "cbz x16, 1f",
            "br x16",
            concat!("1: adrp x16, l_name_", $name, "@PAGE"),
            concat!("add x16, x16, l_name_", $name, "@PAGEOFF"),
            "b l_find",
        );
    };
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
    "_dyld_image_count" "_exit" "_tlv_atexit" "abort" "calloc" "chdir"
    "chroot" "clock_gettime" "close" "closedir" "dirfd" "dispatch_release"
    "dispatch_semaphore_create" "dispatch_semaphore_signal"
    "dispatch_semaphore_wait" "dispatch_time" "dup" "dup2" "execvp" "fcntl" "fork"
    "free" "fstat" "getcwd" "getenv" "ioctl" "isatty" "malloc" "memcmp"
    "mmap" "mprotect" "munmap" "nanosleep" "open" "opendir"
    "pause" "pipe" "poll" "posix_memalign" "posix_spawn_file_actions_adddup2"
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

// For more bytes than `bytes` copies or sets by itself.
look_up_when_called!("memmove" as "_system_");
look_up_when_called!("memset" as "_system_");

// `find` gets the function's name in x16 and its slot in x17. It keeps every
// register that can hold an argument, asks the system for the function's
// address, puts that in the slot and goes there. -1 is RTLD_NEXT: look past
// this program, which has a stand-in under the same name.
global_asm!(
    ".section __TEXT,__start,regular,pure_instructions",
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
