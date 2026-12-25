//! Searches that look at many bytes at once.

use super::{far, near};

/// How many bytes are compared at once.
const WIDTH: usize = 16;

/// A group of bytes in one register of the processor.
#[derive(Clone, Copy)]
struct Group(arch::Bytes);

#[cfg(target_arch = "aarch64")]
mod arch {
    use std::arch::aarch64::*;

    pub type Bytes = uint8x16_t;

    // SAFETY: every 64-bit ARM processor has these instructions, and `load`
    // passes its own condition on.
    impl super::Group {
        #[inline(always)]
        pub unsafe fn load(from: *const u8) -> Self {
            Self(unsafe { vld1q_u8(from) })
        }

        #[inline(always)]
        pub fn and(self, other: Self) -> Self {
            Self(unsafe { vandq_u8(self.0, other.0) })
        }

        #[inline(always)]
        pub fn or(self, other: Self) -> Self {
            Self(unsafe { vorrq_u8(self.0, other.0) })
        }

        /// All bits of the bytes that are the wanted one, and none of others.
        #[inline(always)]
        pub fn same(self, wanted: u8) -> Self {
            Self(unsafe { vceqq_u8(self.0, vdupq_n_u8(wanted)) })
        }

        /// Whether any bit is set.
        #[inline(always)]
        pub fn any(self) -> bool {
            unsafe { vmaxvq_u8(self.0) != 0 }
        }

        /// The lowest of the numbers at places where this has the wanted byte,
        /// or 255.
        #[inline(always)]
        pub fn lowest_where(self, wanted: u8, numbers: Self) -> u8 {
            unsafe {
                let found = vceqq_u8(self.0, vdupq_n_u8(wanted));
                vminvq_u8(vornq_u8(numbers.0, found))
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod arch {
    use std::arch::x86_64::*;

    pub type Bytes = __m128i;

    // SAFETY: every 64-bit x86 processor has these instructions, and `load`
    // passes its own condition on.
    impl super::Group {
        #[inline(always)]
        pub unsafe fn load(from: *const u8) -> Self {
            Self(unsafe { _mm_loadu_si128(from.cast()) })
        }

        #[inline(always)]
        pub fn and(self, other: Self) -> Self {
            Self(unsafe { _mm_and_si128(self.0, other.0) })
        }

        #[inline(always)]
        pub fn or(self, other: Self) -> Self {
            Self(unsafe { _mm_or_si128(self.0, other.0) })
        }

        /// All bits of the bytes that are the wanted one, and none of others.
        #[inline(always)]
        pub fn same(self, wanted: u8) -> Self {
            Self(unsafe { _mm_cmpeq_epi8(self.0, _mm_set1_epi8(wanted as i8)) })
        }

        /// Whether any bit is set.
        #[inline(always)]
        pub fn any(self) -> bool {
            unsafe {
                let zeros = _mm_cmpeq_epi8(self.0, _mm_setzero_si128());
                _mm_movemask_epi8(zeros) != 0xffff
            }
        }

        /// The lowest of the numbers at places where this has the wanted byte,
        /// or 255.
        #[inline(always)]
        pub fn lowest_where(self, wanted: u8, numbers: Self) -> u8 {
            unsafe {
                let found = _mm_cmpeq_epi8(self.0, _mm_set1_epi8(wanted as i8));
                let others = _mm_andnot_si128(found, _mm_set1_epi8(-1));
                let low = _mm_or_si128(numbers.0, others);
                let low = _mm_min_epu8(low, _mm_srli_si128::<8>(low));
                let low = _mm_min_epu8(low, _mm_srli_si128::<4>(low));
                let low = _mm_min_epu8(low, _mm_srli_si128::<2>(low));
                let low = _mm_min_epu8(low, _mm_srli_si128::<1>(low));
                _mm_cvtsi128_si32(low) as u8
            }
        }
    }
}

/// Plain bytes for other processors.
#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
mod arch {
    use super::WIDTH;

    pub type Bytes = [u8; WIDTH];

    impl super::Group {
        pub unsafe fn load(from: *const u8) -> Self {
            Self(unsafe { *from.cast() })
        }

        pub fn and(self, other: Self) -> Self {
            Self(std::array::from_fn(|i| self.0[i] & other.0[i]))
        }

        pub fn or(self, other: Self) -> Self {
            Self(std::array::from_fn(|i| self.0[i] | other.0[i]))
        }

        /// All bits of the bytes that are the wanted one, and none of others.
        pub fn same(self, wanted: u8) -> Self {
            Self(self.0.map(|byte| if byte == wanted { 0xff } else { 0 }))
        }

        /// Whether any bit is set.
        pub fn any(self) -> bool {
            self.0 != [0; WIDTH]
        }

        /// The lowest of the numbers at places where this has the wanted byte,
        /// or 255.
        pub fn lowest_where(self, wanted: u8, numbers: Self) -> u8 {
            let found = self
                .0
                .iter()
                .zip(numbers.0)
                .filter(|&(&byte, _)| byte == wanted);
            found.map(|(_, number)| number).min().unwrap_or(0xff)
        }
    }
}

impl Group {
    #[inline(always)]
    fn new(bytes: &[u8; WIDTH]) -> Self {
        // SAFETY: that's as many bytes as `load` reads.
        unsafe { Self::load(bytes.as_ptr()) }
    }
}

/// How to look at every `STRIDE`-th byte with whole groups of `WIDTH` bytes.
/// After a few groups the pattern repeats. Until then, each place in a group
/// is needed at most once, so all of the bytes fit into one group.
struct Pattern<const STRIDE: usize>;

impl<const STRIDE: usize> Pattern<STRIDE> {
    /// How many bytes to look at, and in how many groups they are.
    const LOOKS: usize = {
        let mut looks = 1;
        while !(looks * STRIDE).is_multiple_of(WIDTH) {
            looks += 1;
        }
        looks
    };
    const GROUPS: usize = Self::LOOKS * STRIDE / WIDTH;
    /// Which bytes of each group to look at.
    const MASKS: [[u8; WIDTH]; WIDTH] = {
        let mut masks = [[0; WIDTH]; WIDTH];
        let mut look = 0;
        while look < Self::LOOKS {
            masks[look * STRIDE / WIDTH][look * STRIDE % WIDTH] = 0xff;
            look += 1;
        }
        masks
    };
    /// Which look each place in a group belongs to, going right and left.
    const ORDER: [[u8; WIDTH]; 2] = {
        let mut order = [[0xff; WIDTH]; 2];
        let mut look = 0;
        while look < Self::LOOKS {
            order[0][look * STRIDE % WIDTH] = look as u8;
            order[1][look * STRIDE % WIDTH] = (Self::LOOKS - 1 - look) as u8;
            look += 1;
        }
        order
    };

    #[inline(never)]
    unsafe fn find<const LEFTWARD: bool>(
        cells: *const u8,
        len: usize,
        mut at: usize,
        wanted: u8,
    ) -> usize {
        let before = if LEFTWARD {
            (Self::LOOKS - 1) * STRIDE
        } else {
            0
        };
        let by = if LEFTWARD {
            -(STRIDE as isize)
        } else {
            STRIDE as isize
        };
        let order = &Self::ORDER[LEFTWARD as usize];
        loop {
            // Leave room for the first cell after the groups as well.
            let first = at.wrapping_sub(before + if LEFTWARD { STRIDE } else { 0 });
            if first >= len || len - first <= Self::GROUPS * WIDTH + STRIDE {
                // SAFETY: `at` is still on the tape.
                return unsafe { near(cells, len, at, by, wanted) };
            }
            let first = at - before;
            // SAFETY: all the groups are on the tape, as just checked.
            let mut bytes = unsafe { Group::load(cells.add(first)) };
            if Self::GROUPS > 1 || Self::LOOKS < WIDTH {
                bytes = bytes.and(Group::new(&Self::MASKS[0]));
            }
            for group in 1..Self::GROUPS {
                // SAFETY: the same.
                let next = unsafe { Group::load(cells.add(first + group * WIDTH)) };
                bytes = bytes.or(next.and(Group::new(&Self::MASKS[group])));
            }
            let nearest = bytes.lowest_where(wanted, Group::new(order));
            if nearest != 0xff {
                return at.wrapping_add_signed(nearest as isize * by);
            }
            at = at.wrapping_add_signed(Self::LOOKS as isize * by);
            if Self::GROUPS == 1 {
                // This search is a long one, so take bigger steps.
                at = unsafe { Self::skip::<LEFTWARD>(cells, len, at, wanted) };
            }
        }
    }

    /// Goes on by several groups at a time while none of them has the wanted
    /// byte.
    #[inline(always)]
    unsafe fn skip<const LEFTWARD: bool>(
        cells: *const u8,
        len: usize,
        mut at: usize,
        wanted: u8,
    ) -> usize {
        const SKIP: usize = 4 * WIDTH;
        // The place of the first look in a group.
        let place = if LEFTWARD { WIDTH - STRIDE } else { 0 };
        let mask = Group::new(&Self::MASKS[0]);
        loop {
            let first = at.wrapping_sub(place + if LEFTWARD { SKIP - WIDTH } else { 0 });
            // Stay away from both ends, as the search itself does.
            if first < STRIDE || first >= len || len - first <= SKIP + STRIDE {
                return at;
            }
            let found = |group: usize| {
                // SAFETY: all four groups are on the tape, as just checked.
                let bytes = unsafe { Group::load(cells.add(first + group * WIDTH)) };
                bytes.same(wanted)
            };
            let found = found(0).or(found(1)).or(found(2).or(found(3)));
            if found.and(mask).any() {
                return at;
            }
            at = if LEFTWARD { at - SKIP } else { at + SKIP };
        }
    }
}

/// Looks at many bytes at a time, if the stride isn't too long.
#[inline]
pub(crate) unsafe fn far_bytes(
    cells: *const u8,
    len: usize,
    at: usize,
    by: isize,
    wanted: u8,
) -> usize {
    macro_rules! patterns {
        ($($stride:literal)*) => {
            match (by.unsigned_abs(), by < 0) {
                $(($stride, false) => Pattern::<$stride>::find::<false>(cells, len, at, wanted),)*
                $(($stride, true) => Pattern::<$stride>::find::<true>(cells, len, at, wanted),)*
                _ => far(cells, len, at, by, wanted),
            }
        };
    }
    unsafe { patterns!(1 2 3 4 5 6 7 9) }
}
