//! Zima Files, the engine: everything that touches the filesystem. It knows nothing about windows or web pages, so it
//! is tested and measured on its own (`cargo test -p zima-files-engine`, `cargo run --release --example bench`).
//!
//! Rules every module keeps:
//! * The kernel decides. Nothing here raises privileges, and a refusal is reported, never worked around.
//! * Operations work on open folders (see `sys`) and never follow links on the way, so a link swapped in while a job
//!   runs cannot redirect it somewhere else.
//! * New data is written under a temporary name and moved into place, never over an existing file by surprise.
//! * Nothing is ever executed.

#[cfg(not(any(target_os = "linux", windows)))]
compile_error!("Zima Files' engine is written for Linux and Windows");

pub mod archive;
pub mod checksum;
pub mod duplicates;
pub mod error;
#[cfg_attr(windows, path = "win/guard.rs")]
pub mod guard;
pub mod index;
pub mod job;
pub mod kinds;
pub mod listing;
#[cfg_attr(windows, path = "win/meta.rs")]
pub mod meta;
#[cfg_attr(windows, path = "win/mounts.rs")]
pub mod mounts;
pub mod ops;
pub mod paths;
pub mod preview;
pub mod query;
pub mod search;
pub mod sys;
pub mod tidy;
#[cfg_attr(windows, path = "win/trash.rs")]
pub mod trash;
pub mod undo;
pub mod usage;
#[cfg_attr(windows, path = "win/watch.rs")]
pub mod watch;

pub use error::{Error, Kind, Result};

/// What the system calls the place deleted things wait in.
pub const BIN: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
