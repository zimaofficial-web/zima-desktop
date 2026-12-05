//! Stand-in for `win32/appbar.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use once_cell::sync::Lazy;
use parking_lot::Mutex;

/// Explorer restarted: it forgot every appbar. Register them again.
pub fn explorer_restarted() {}

/// Guardian / next launch: remove the appbars a killed Zima left behind.
pub fn repair_from_persisted() {}

