//! Stand-in for `win32/liner.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenOutcome {
    Focused,
    Launched,
}

/// Bring the running player to the foreground, or start it.
///
/// A player that is running but hidden to the tray has no visible window to restore; re-running
/// the executable hands off to the existing instance, which then shows itself.
pub fn focus_or_launch() -> Result<OpenOutcome, String> { Err(unsupported()) }

