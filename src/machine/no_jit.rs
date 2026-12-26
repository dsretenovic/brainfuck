//! For computers that turbofuck can't write machine code for.

use std::ops::Range;

use super::nest::{Routines, Shared};
use super::{Cell, Place, Stop};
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
    pub fn new<C: Cell>(_: &mut Shared<C>) -> Option<Self> {
        None
    }

    pub fn seen(&self, _: Range<usize>) -> Vec<Seen> {
        Vec::new()
    }

    pub fn choose(&mut self, _: usize, _: usize, _: &Program) -> Option<Chosen> {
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

pub struct Chosen {
    pub start: usize,
    pub end: usize,
    pub loops: Range<usize>,
    pub repeats: bool,
}

pub struct Seen {
    pub start: usize,
    pub outer: Option<usize>,
    pub rounds: u64,
    pub runs: u64,
    pub steps: u64,
}

/// What a draft needs before it can go on.
pub enum Ran {
    Done,
    Steps(Place),
    Over(Place),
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
