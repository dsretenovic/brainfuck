//! For computers that turbofuck can't write machine code for.

use super::Cell;
use super::nest::{Routines, Shared};

pub const SUPPORTED: bool = false;
pub const MARGIN: usize = 0;

#[derive(Default)]
pub struct Jit;

/// How to run a loop inside one that's compiled.
pub enum Way {
    Leave,
    Call,
    Compile,
    Aside,
}

pub fn compile<C: Cell>(_: &mut Shared<C>, _: &[Routines<C>], _: usize) -> Option<usize> {
    None
}

pub unsafe fn enter<C: Cell>(
    _: usize,
    _: &[Routines<C>],
    _: *mut C,
    _: usize,
    _: usize,
    _: &mut Shared<C>,
) -> usize {
    unreachable!("nothing is compiled")
}
