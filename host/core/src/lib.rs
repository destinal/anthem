//! Anthem's library: macOS virtual machines on QEMU and KVM - their settings, their QEMU command
//! line, starting and stopping them, and talking to them while they run.

pub mod detach;
pub mod glob;
pub mod jsonfmt;
pub mod machine;
pub mod paths;
pub mod qemu;
pub mod qmp;
pub mod rfb;
pub mod runner;
pub mod settings;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
