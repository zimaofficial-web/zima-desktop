//! Stand-in for `win32/memory.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use once_cell::sync::OnceCell;
use parking_lot::Mutex;

/// Start the trimmer: once after startup settles, on request, and every five minutes.
pub fn start() {}

/// « Libérer la RAM »: trim every process this user may open, except the foreground app (a game
/// would stutter while its pages fault back). Pages go to the standby list, so nothing is lost.
/// Returns the physical memory freed in bytes.
pub fn trim_all_working_sets() -> u64 { Default::default() }

