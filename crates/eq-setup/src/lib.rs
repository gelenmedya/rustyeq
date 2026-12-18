//! Putting the rustyeq engine on output devices and taking it off. See `layout` for where everything is.
//!
//! The decisions (which slot, what is chained, what is put back) live in `install` and only talk to the machine through the
//! `System` trait, so tests run them against an in-memory fake; `win` is the one real implementation.

pub mod install;
pub mod layout;
pub mod status_file;
pub mod system;
pub mod win;

#[cfg(test)]
mod fake;

pub use install::{
    DeviceStatus, EngineStatus, InstallOptions, InstallReport, install, install_with, status, status_with, uninstall,
    uninstall_with,
};
pub use system::{RegValue, SetupError, System};
pub use win::is_elevated;
