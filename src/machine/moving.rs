//! Fast paths for loops that advance along the tape.

use super::{Cell, Stop, Tape};
use crate::program::{Change, Effect, Lookup, Motion, Search, Sweep, Transfer, Travel, Walk};

impl<C: Cell> Tape<C> {
    #[inline(always)]
    fn motion(&self, at: usize, motion: Motion) -> Result<usize, Stop> {
        self.shift(at, motion.by).map_err(|e| e.stop(motion.offset))
    }

    #[inline(always)]
    fn change(&mut self, at: usize, Change(motion, n): Change) -> Result<usize, Stop> {
        let at = self.motion(at, motion)?;
        self.cells[at] = self.cells[at].plus(n);
        Ok(at)
    }

    #[inline(always)]
    fn search(&mut self, at: usize, Search(motion, stride, change): Search) -> Result<usize, Stop> {
        let mut at = self.motion(at, motion)?;
        while self.cells[at] != C::default() {
            if change != 0 {
                self.cells[at] = self.cells[at].plus(change);
            }
            at = self.motion(at, stride)?;
        }
        Ok(at)
    }

    #[inline(always)]
    pub(super) fn walk(&mut self, mut at: usize, walk: &Walk) -> Result<usize, Stop> {
        while self.cells[at] != C::default() {
            match walk.body {
                Travel::Before(a, b) => {
                    at = self.change(at, a)?;
                    at = self.search(at, b)?;
                }
                Travel::Around(a, b, c) => {
                    at = self.change(at, a)?;
                    at = self.search(at, b)?;
                    at = self.change(at, c)?;
                }
                Travel::Pair(a, b, c, d) => {
                    at = self.search(at, a)?;
                    at = self.search(at, b)?;
                    at = self.change(at, c)?;
                    at = self.change(at, d)?;
                }
            }
            at = self.motion(at, walk.back)?;
        }
        Ok(at)
    }

    pub(super) fn lookup(&mut self, pointer: &mut usize, table: &Lookup) -> bool {
        let [a, b] = table.to;
        let mut at = *pointer;
        while self.cells[at] != C::default() {
            let src = at.wrapping_add_signed(table.from);
            let x = at.wrapping_add_signed(a);
            let y = at.wrapping_add_signed(b);
            let next = at.wrapping_add_signed(table.stride);
            if src >= self.cells.len()
                || x >= self.cells.len()
                || y >= self.cells.len()
                || next >= self.cells.len()
            {
                *pointer = at;
                return false;
            }
            let value = std::mem::take(&mut self.cells[src]).low_byte();
            let [dx, dy] = table.deltas[value as usize];
            self.cells[x] = self.cells[x].plus(dx as u32);
            self.cells[y] = self.cells[y].plus(dy as u32);
            at = next;
        }
        *pointer = at;
        true
    }

    #[inline(always)]
    fn effect(&mut self, at: usize, effect: Effect, transfers: &[Transfer]) {
        use Effect::*;
        let index = |by| at.wrapping_add_signed(by);
        match effect {
            Add(by, v) => self.cells[index(by)] = self.cells[index(by)].plus(v),
            Set(by, v) => self.cells[index(by)] = C::default().plus(v),
            Move(from, to, k) => {
                let x = std::mem::take(&mut self.cells[index(from)]);
                self.cells[index(to)] = self.cells[index(to)].plus(x.times(k));
            }
            Transfer(by, n) => {
                let from = index(by);
                if self.cells[from] != C::default() {
                    self.apply_transfer(from, &transfers[n]);
                }
            }
            Split(from, a, k, b, l) => {
                let x = std::mem::take(&mut self.cells[index(from)]);
                self.cells[index(a)] = self.cells[index(a)].plus(x.times(k));
                self.cells[index(b)] = self.cells[index(b)].plus(x.times(l));
            }
        }
    }

    /// A whole pass must fit. At an edge, the original steps resume from
    /// the first unexecuted pass to preserve wrapping and source offsets.
    #[inline(always)]
    fn passes(
        &mut self,
        pointer: &mut usize,
        sweep: &Sweep,
        body: impl Fn(&mut Self, usize),
    ) -> bool {
        let mut at = *pointer;
        while self.cells[at] != C::default() {
            if !self.fits(at, sweep) {
                *pointer = at;
                return false;
            }
            body(self, at);
            at = at.wrapping_add_signed(sweep.stride);
        }
        *pointer = at;
        true
    }

    pub(super) fn sweep(
        &mut self,
        pointer: &mut usize,
        sweep: &Sweep,
        transfers: &[Transfer],
    ) -> bool {
        use Effect::*;
        // Passes that carry a counter and (optionally) other cells along
        // disjoint tracks need only read and clear each source once.
        let stride = sweep.stride;
        match *sweep.body.as_slice() {
            [] => self.passes(pointer, sweep, |_, _| {}),
            [Add(0, u32::MAX), Move(0, x, 1)] if x == stride => self.carry(pointer, sweep, []),
            [Add(0, u32::MAX), Move(0, x, 1), Move(a, b, 1)]
            | [Add(0, u32::MAX), Move(a, b, 1), Move(0, x, 1)]
                if x == stride && b - a == stride && a % stride != 0 =>
            {
                self.carry(pointer, sweep, [a])
            }
            [
                Add(0, u32::MAX),
                Move(0, x, 1),
                Move(a, b, 1),
                Move(c, d, 1),
            ] if x == stride
                && b - a == stride
                && d - c == stride
                && a % stride != 0
                && c % stride != 0
                && (a - c) % stride != 0 =>
            {
                self.carry(pointer, sweep, [a, c])
            }
            _ => {
                // Dispatch once per loop for common sequences of effects.
                // Other sequences use the same operations in a plain loop.
                macro_rules! select {
                    ($([$($name:ident:$op:ident),*]),*) => {
                        match *sweep.body.as_slice() {
                            $([$($name @ $op(..)),*] => self.passes(pointer, sweep, |t, at| {
                                $(t.effect(at, $name, transfers);)*
                            }),)*
                            _ => self.passes(pointer, sweep, |t, at| {
                                for &op in &sweep.body {
                                    t.effect(at, op, transfers);
                                }
                            }),
                        }
                    }
                }
                select! {
                    [a:Add], [a:Set], [a:Move], [a:Split], [a:Transfer],
                    [a:Add,b:Move], [a:Move,b:Move], [a:Move,b:Split],
                    [a:Add,b:Add], [a:Set,b:Set], [a:Set,b:Set,c:Set],
                    [a:Add,b:Move,c:Move], [a:Add,b:Move,c:Move,d:Move],
                    [a:Add,b:Move,c:Split,d:Add], [a:Move,b:Move,c:Move,d:Add,e:Add],
                    [a:Add,b:Move,c:Move,d:Add,e:Move]
                }
            }
        }
    }

    #[inline]
    fn fits(&self, at: usize, sweep: &Sweep) -> bool {
        at.wrapping_add_signed(sweep.left) < self.cells.len()
            && at.wrapping_add_signed(sweep.right) < self.cells.len()
    }

    /// Each track feeds its next cell. Hold the totals in registers until
    /// the counter runs out or the next pass would cross a tape boundary.
    fn carry<const N: usize>(
        &mut self,
        pointer: &mut usize,
        sweep: &Sweep,
        other: [isize; N],
    ) -> bool {
        let mut at = *pointer;
        let mut counter = self.cells[at];
        let mut values = [C::default(); N];
        while counter != C::default() {
            if !self.fits(at, sweep) {
                break;
            }
            self.cells[at] = C::default();
            for (j, &offset) in other.iter().enumerate() {
                let x = std::mem::take(&mut self.cells[at.wrapping_add_signed(offset)]);
                values[j] = values[j].plus(x.times(1));
            }
            at = at.wrapping_add_signed(sweep.stride);
            counter = counter.plus(self.cells[at].times(1).wrapping_sub(1));
        }
        if at != *pointer {
            self.cells[at] = counter;
            for (j, &offset) in other.iter().enumerate() {
                let x = &mut self.cells[at.wrapping_add_signed(offset)];
                *x = x.plus(values[j].times(1));
            }
            *pointer = at;
        }
        counter == C::default()
    }
}
