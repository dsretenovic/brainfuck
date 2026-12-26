//! For computers that turbofuck can't write machine code for.

use std::ops::Range;

use super::nest::{Routines, Seen, Shared};
use super::{Cell, Chosen, Place, Ran, Stop, Tape};
use crate::program::Program;
use crate::program::nest::Nest;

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

pub fn exits(_: &Nest, _: &Program) -> u32 {
    0
}

pub struct Draft;

impl Draft {
    pub fn new<C: Cell>(_: &mut Shared<C>, _: &Tape<C>, _: Range<usize>) -> Option<Self> {
        None
    }

    pub fn has(&self, _: usize) -> bool {
        false
    }

    pub fn seen(&self, _: Range<usize>) -> Vec<Seen> {
        Vec::new()
    }

    pub fn choose(&mut self, _: usize, _: usize, _: &Program, _: &Jit) -> Option<Chosen> {
        None
    }

    pub fn link<C: Cell>(&mut self, _: &Nest, _: &mut Jit) {}

    pub fn run<C: Cell>(
        &mut self,
        _: &[Routines<C>],
        _: &mut [C],
        place: Place,
        _: &mut Shared<C>,
    ) -> Result<Ran, Stop> {
        Ok(Ran::Steps(place))
    }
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
