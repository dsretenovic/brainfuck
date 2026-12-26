//! What's special about Macs with Apple silicon, where turbofuck starts in its
//! own way.
//!
//! Before a program starts, macOS maps its file and adjusts the addresses in it.
//! It loads the rest in pages of 16 KB when they're first used. For a short
//! program, all of that takes longer than to run it.

use std::env;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(apple_silicon)");
    let target = |name| env::var(format!("CARGO_CFG_TARGET_{name}")).unwrap_or_default();
    if target("OS") != "macos" || target("ARCH") != "aarch64" {
        return;
    }
    // Functions that nearly every program needs go in a section of their own
    // there, `__start`, so they share a few pages.
    println!("cargo::rustc-cfg=apple_silicon");
    // Constants with addresses would get a part of the memory that nothing can
    // change once macOS has adjusted them. To set that up takes 25 microseconds.
    println!("cargo::rustc-link-arg-bins=-Wl,-no_data_const");
    // Turbofuck links to a single function, and always needs it. So macOS can
    // look it up right away instead of getting ready to do so later.
    println!("cargo::rustc-link-arg-bins=-Wl,-bind_at_load");
}
