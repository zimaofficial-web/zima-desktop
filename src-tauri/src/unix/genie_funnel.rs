//! Stand-in for `win32/genie_funnel.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;
use super::genie::Rf;

use std::sync::Arc;
use std::time::{Duration, Instant};
use once_cell::sync::Lazy;
use parking_lot::Mutex;

/// Settings › « Aperçu du génie »: a stand-in window over `area` goes into `icon` and comes back in the
/// current style, at the current speed. Nothing real is minimized. One preview at a time.
pub fn preview(area: Rf, icon: Rf) {}

