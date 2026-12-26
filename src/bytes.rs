//! Copying and setting bytes on Macs with Apple silicon.
//!
//! Finding the system's functions for that takes about a microsecond each, see
//! `start`. Until then, a few bytes are long done. So these only leave it to the
//! system if there are many.

use std::arch::global_asm;

#[cfg(not(test))]
macro_rules! name {
    ($name:literal) => {
        concat!("_", $name)
    };
}
/// Tests have the system's functions too.
#[cfg(test)]
macro_rules! name {
    ($name:literal) => {
        concat!("_own_", $name)
    };
}

/// Up to how many bytes these functions take care of.
const MOST: usize = 1 << 15;

// The last bytes may overlap with the others, which saves counting them. They're
// read before anything is written, so all of this also works for `memmove`,
// unless it moves bytes to the right by less than there are.
global_asm!(
    ".section __TEXT,__start,regular,pure_instructions",
    ".p2align 2",
    concat!(".globl ", name!("memcpy")),
    concat!(".globl ", name!("memmove")),
    concat!(".alt_entry ", name!("memmove")),
    concat!(name!("memcpy"), ":"),
    concat!(name!("memmove"), ":"),
    "sub x3, x0, x1",
    "cmp x3, x2",
    "b.lo 8f",
    "cmp x2, {most}",
    "b.hi 8f",
    "add x4, x1, x2",
    "add x5, x0, x2",
    "cmp x2, #32",
    "b.lo 2f",
    "mov x3, x0",
    "ldp q2, q3, [x4, #-32]",
    "1:",
    "ldp q0, q1, [x1], #32",
    "stp q0, q1, [x3], #32",
    "sub x2, x2, #32",
    "cmp x2, #32",
    "b.hi 1b",
    "stp q2, q3, [x5, #-32]",
    "ret",
    "2:",
    "tbz x2, #4, 3f",
    "ldr q0, [x1]",
    "ldr q1, [x4, #-16]",
    "str q0, [x0]",
    "str q1, [x5, #-16]",
    "ret",
    "3:",
    "tbz x2, #3, 4f",
    "ldr d0, [x1]",
    "ldr d1, [x4, #-8]",
    "str d0, [x0]",
    "str d1, [x5, #-8]",
    "ret",
    "4:",
    "tbz x2, #2, 5f",
    "ldr s0, [x1]",
    "ldr s1, [x4, #-4]",
    "str s0, [x0]",
    "str s1, [x5, #-4]",
    "ret",
    "5:",
    "cbz x2, 7f",
    "ldr b0, [x1]",
    "tbz x2, #1, 6f",
    "ldr h1, [x4, #-2]",
    "str h1, [x5, #-2]",
    "6:",
    "str b0, [x0]",
    "7:",
    "ret",
    "8:",
    "b _system_memmove",
    most = const MOST,
);

// The linker takes each name for the start of something that it can move or leave
// out on its own, except for another entry of what's before it.
global_asm!(
    ".section __TEXT,__start,regular,pure_instructions",
    ".p2align 2",
    concat!(".globl ", name!("bzero")),
    concat!(".globl ", name!("memset")),
    concat!(".alt_entry ", name!("memset")),
    concat!(name!("bzero"), ":"),
    "mov x2, x1",
    "mov w1, #0",
    concat!(name!("memset"), ":"),
    "cmp x2, {most}",
    "b.hi 8f",
    "dup v0.16b, w1",
    "add x5, x0, x2",
    "cmp x2, #32",
    "b.lo 2f",
    "mov x3, x0",
    "1:",
    "stp q0, q0, [x3], #32",
    "sub x2, x2, #32",
    "cmp x2, #32",
    "b.hi 1b",
    "stp q0, q0, [x5, #-32]",
    "ret",
    "2:",
    "tbz x2, #4, 3f",
    "str q0, [x0]",
    "str q0, [x5, #-16]",
    "ret",
    "3:",
    "tbz x2, #3, 4f",
    "str d0, [x0]",
    "str d0, [x5, #-8]",
    "ret",
    "4:",
    "tbz x2, #2, 5f",
    "str s0, [x0]",
    "str s0, [x5, #-4]",
    "ret",
    "5:",
    "cbz x2, 7f",
    "tbz x2, #1, 6f",
    "str h0, [x5, #-2]",
    "6:",
    "str b0, [x0]",
    "7:",
    "ret",
    "8:",
    "b _system_memset",
    most = const MOST,
);

#[cfg(test)]
mod tests {
    use super::*;

    global_asm!(
        ".text",
        ".p2align 2",
        ".globl _system_memmove",
        "_system_memmove: b _memmove",
        ".globl _system_memset",
        "_system_memset: b _memset",
    );

    unsafe extern "C" {
        fn own_memcpy(to: *mut u8, from: *const u8, count: usize) -> *mut u8;
        fn own_memmove(to: *mut u8, from: *const u8, count: usize) -> *mut u8;
        fn own_memset(at: *mut u8, value: i32, count: usize) -> *mut u8;
        fn own_bzero(at: *mut u8, count: usize);
    }

    /// Every number of bytes that's special, and a few around it.
    fn counts() -> impl Iterator<Item = usize> {
        (0..200).chain(MOST - 40..MOST + 40).chain([3 * MOST])
    }

    fn some_bytes(count: usize) -> Vec<u8> {
        (0..count).map(|i| (i * 7 + i / 251) as u8 | 1).collect()
    }

    #[test]
    fn exactly_these_bytes_are_copied() {
        for count in counts() {
            for (to, from) in [(0, 0), (1, 0), (0, 1), (5, 11), (15, 16)] {
                let source = some_bytes(count + 32);
                let mut copy = vec![0; count + 32];
                let mut expected = copy.clone();
                expected[to..][..count].copy_from_slice(&source[from..][..count]);
                let at = copy[to..].as_mut_ptr();
                let result = unsafe { own_memcpy(at, source[from..].as_ptr(), count) };
                assert_eq!(result, at);
                assert!(copy == expected, "{count} bytes from {from} to {to}");
            }
        }
    }

    #[test]
    fn bytes_can_move_by_less_than_there_are() {
        for count in counts() {
            for by in [0, 1, 2, 3, 7, 8, 15, 16, 31, 32, 33, 64, 100] {
                for (to, from) in [(0, by), (by, 0)] {
                    let mut bytes = some_bytes(count + 100);
                    let mut expected = bytes.clone();
                    expected.copy_within(from..from + count, to);
                    let start = bytes.as_mut_ptr();
                    unsafe { own_memmove(start.add(to), start.add(from), count) };
                    assert!(bytes == expected, "{count} bytes from {from} to {to}");
                }
            }
        }
    }

    #[test]
    fn exactly_these_bytes_are_set() {
        for count in counts() {
            for start in [0, 1, 8, 15] {
                for value in [0, 0x5a, 0xff] {
                    let mut bytes = some_bytes(count + 32);
                    let mut expected = bytes.clone();
                    expected[start..][..count].fill(value);
                    let at = bytes[start..].as_mut_ptr();
                    if value == 0 {
                        unsafe { own_bzero(at, count) };
                    } else {
                        // Only the lowest 8 bits count.
                        let value = i32::from(value) | 0x1200;
                        assert_eq!(unsafe { own_memset(at, value, count) }, at);
                    }
                    assert!(bytes == expected, "{count} times {value} from {start} on");
                }
            }
        }
    }
}
