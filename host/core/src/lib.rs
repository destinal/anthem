//! Anthem's library: macOS virtual machines on QEMU and KVM - their settings, their QEMU command
//! line, starting and stopping them, and talking to them while they run.

pub mod adb;
pub mod adbfiles;
pub mod adblink;
#[cfg(unix)]
pub mod dbusdisplay;
pub mod detach;
pub mod doctor;
pub mod engine;
pub mod glob;
#[cfg(target_os = "linux")]
pub mod glread;
#[cfg(target_os = "linux")]
pub mod gpuprio;
pub mod graphics;
pub mod guest;
pub mod hostdev;
pub mod identity;
pub mod jsonfmt;
pub mod laptop;
pub mod machine;
mod macid;
pub mod passthrough;
pub mod paths;
pub mod priority;
pub mod qemu;
pub mod qmp;
pub mod release;
pub mod resources;
pub mod rfb;
pub mod runner;
pub mod settings;
pub mod setup;
pub mod suspend;
pub mod term;
pub mod tweak;
pub mod vdisk;
pub mod versions;
#[cfg(unix)]
pub mod vncserve;
pub mod vulkan;
#[cfg(target_os = "linux")]
pub mod zerocopy;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
