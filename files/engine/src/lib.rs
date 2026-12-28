//! Zima Files, the engine: everything that touches the filesystem. It knows nothing about windows or web pages, so it
//! is tested and measured on its own (`cargo test -p zima-files-engine`, `cargo run --release --example bench`).
//!
//! Rules every module keeps:
//! * The kernel decides. Nothing here raises privileges, and a refusal is reported, never worked around.
//! * Operations work on open folders (`openat`-style calls, never following links), so a link swapped in while a job
//!   runs cannot redirect it somewhere else.
//! * New data is written under a temporary name and moved into place, never over an existing file by surprise.
//! * Nothing is ever executed.

#[cfg(not(target_os = "linux"))]
compile_error!("Zima Files' engine is written for Linux");

pub mod archive;
pub mod checksum;
pub mod duplicates;
pub mod error;
pub mod guard;
pub mod index;
pub mod job;
pub mod kinds;
pub mod listing;
pub mod meta;
pub mod mounts;
pub mod ops;
pub mod paths;
pub mod preview;
pub mod query;
pub mod search;
pub mod sys;
pub mod tidy;
pub mod trash;
pub mod undo;
pub mod usage;
pub mod watch;

pub use error::{Error, Kind, Result};
