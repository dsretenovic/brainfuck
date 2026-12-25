//! The parts of the `turbofuck` command, split up for its tests. Only the command has
//! promises to keep: these modules can change in any release.

pub mod cli;
pub mod console;
pub mod machine;
pub mod program;
pub mod update;
