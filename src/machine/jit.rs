//! Machine code for loops that go around often.
//!
//! Such a loop is compiled together with the loops in it, except for those that
//! have never run. When the code gets to one of these or near an end of the
//! tape, it leaves, and the original steps go on from there. If it often leaves
//! for a loop that's new, it's compiled again with that one.

#[path = "jit/arm64.rs"]
mod arch;
mod compiler;
mod memory;

use compiler::{Compiler, Exit, Functions};
use memory::Memory;

use super::nest::{LEFT, Routines, Shared};
use super::{Cell, Room};
pub use compiler::Way;

/// Whether loops can be compiled for this computer.
pub const SUPPORTED: bool = true;

/// How many cells have to be there before the first one of the tape and after
/// the last. All of them are 0, so a search always ends, and only looks whether
/// it's still on the tape after that.
pub const MARGIN: usize = 4096;

/// All machine code of a program.
#[derive(Default)]
pub struct Jit {
    memory: Option<Memory>,
    /// Where the steps go on, by number, and which loop's code that belongs to.
    exits: Vec<(Exit, usize)>,
}

/// What compiled code gets: the addresses of the current cell, the first one and
/// the one after the last, what's shared, and the room for output. It returns the
/// address of the cell where it ended, or nothing if the steps have to take over.
type Code<C> =
    unsafe extern "C" fn(*mut C, *mut C, *mut C, *mut Shared<C>, &'static Room) -> *mut C;

/// Compiles a loop and returns the address of its code.
pub fn compile<C: Cell>(shared: &mut Shared<C>, all: &[Routines<C>], nest: usize) -> Option<usize> {
    let functions = Functions {
        far: far::<C> as *const () as usize,
        leave: leave::<C> as *const () as usize,
        run: run::<C> as *const () as usize,
        print: print::<C> as *const () as usize,
        read: read::<C> as *const () as usize,
    };
    let way = |nest: usize, outer: Option<usize>| match outer {
        Some(outer) => all[nest].way(&all[outer]),
        None => Way::Compile,
    };
    let scale = size_of::<C>().trailing_zeros();
    let compiler = Compiler::new(shared.program, &way, functions, scale);
    let jit = &mut shared.learned.jit;
    let (code, exits) = compiler.compile(nest, jit.exits.len())?;
    if jit.memory.is_none() {
        jit.memory = Some(Memory::new()?);
    }
    let address = jit.memory.as_mut()?.add(code.code())?;
    jit.exits.extend(exits.into_iter().map(|exit| (exit, nest)));
    Some(address)
}

/// Runs a compiled loop, which begins with a cell that isn't 0.
///
/// # Safety
///
/// The code has to be from [`compile`], and `pointer` less than `len`.
pub unsafe fn enter<C: Cell>(
    code: usize,
    all: &[Routines<C>],
    cells: *mut C,
    len: usize,
    pointer: usize,
    shared: &mut Shared<C>,
) -> usize {
    shared.tape = (cells, len);
    shared.all = all;
    // SAFETY: the code keeps to the tape and its margins.
    unsafe {
        let code = std::mem::transmute::<usize, Code<C>>(code);
        let room = shared.io.room;
        let end = code(cells.add(pointer), cells, cells.add(len), shared, room);
        if end.is_null() {
            LEFT
        } else {
            place(end, cells) as usize
        }
    }
}

/// How many cells from the first one this is.
fn place<C>(cell: *mut C, cells: *mut C) -> isize {
    cell.addr().wrapping_sub(cells.addr()) as isize / size_of::<C>() as isize
}

/// Goes on with a search from a cell that isn't 0, and returns where it ends:
/// at a 0, or at the first cell beyond the tape.
unsafe extern "C" fn far<C: Cell>(at: *mut C, by: i32, first: *mut C, end: *mut C) -> *mut C {
    let by = by as isize;
    let len = place(end, first) as usize;
    let next = place(at, first).wrapping_add(by);
    let beyond = |at: isize| first.wrapping_offset(at);
    if next as usize >= len {
        return beyond(next);
    }
    // SAFETY: the next cell is on the tape.
    unsafe {
        let found = C::far(first, len, next as usize, by, C::default());
        if *first.add(found) == C::default() {
            first.add(found)
        } else {
            beyond(found as isize + by)
        }
    }
}

/// Runs a loop that isn't part of the code.
unsafe extern "C" fn run<C: Cell>(shared: *mut Shared<C>, pointer: *mut C, nest: u32) -> *mut C {
    // SAFETY: `enter` has set all of this, and it's still there.
    unsafe {
        let shared = &mut *shared;
        let (all, (cells, len)) = (&*shared.all, shared.tape);
        let at = all[nest as usize].enter(all, cells, len, place(pointer, cells) as usize, shared);
        if at == LEFT {
            std::ptr::null_mut()
        } else {
            cells.add(at)
        }
    }
}

/// Prints a byte that there's no room for. Returns nothing if the program has to
/// stop, and otherwise anything.
unsafe extern "C" fn print<C: Cell>(shared: *mut Shared<C>, value: u32) -> u64 {
    // SAFETY: as for `run`.
    let io = unsafe { &mut *(*shared).io };
    match io.print(value as u8) {
        Ok(()) => 1,
        Err(stop) => {
            io.stop = Some(stop);
            0
        }
    }
}

/// Reads a byte into a cell that has this value. Returns one more than its next
/// value, or nothing if the program has to stop.
unsafe extern "C" fn read<C: Cell>(shared: *mut Shared<C>, value: u32) -> u64 {
    // SAFETY: as for `run`.
    let io = unsafe { &mut *(*shared).io };
    let mut cell = C::default().plus(value);
    match io.read(&mut cell) {
        Ok(()) => u64::from(cell.times(1)) + 1,
        Err(stop) => {
            io.stop = Some(stop);
            0
        }
    }
}

/// Notes where the steps go on.
unsafe extern "C" fn leave<C: Cell>(shared: *mut Shared<C>, pointer: *mut C, exit: u32) -> *mut C {
    // SAFETY: as for `run`.
    unsafe {
        let shared = &mut *shared;
        let (all, (cells, len)) = (&*shared.all, shared.tape);
        let (exit, nest) = shared.learned.jit.exits[exit as usize];
        let mut at = place(pointer, cells) - exit.back as isize;
        let mut step = exit.step;
        if let Some(search) = exit.search
            && at as usize >= len
        {
            // The steps have to see for themselves that it ends here.
            at -= search.by as isize;
            let last = cells.offset(at);
            *last = (*last).plus(search.plus.wrapping_neg());
            at -= search.back as isize;
            step = search.step;
        }
        shared.pointer = at as usize;
        shared.step = step as usize;
        if let Some(new) = exit.new {
            all[nest].found_new(&all[new as usize], all, shared);
        }
    }
    std::ptr::null_mut()
}
