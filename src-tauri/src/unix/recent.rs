//! Stand-in for `win32/recent.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecentItem {
    pub path: String,
    /// File or folder name.
    pub name: String,
    pub is_dir: bool,
    /// Last opened (shortcut write time), Unix ms.
    pub opened_at: i64,
}

/// Newest first; one entry per target.
pub fn list(limit: usize) -> Vec<RecentItem> { Default::default() }

/// Open an item of the current list (see the module doc for what "open" means per kind).
pub fn open(path: &str) -> Result<(), String> { Err(unsupported()) }

/// Extensions never launched from the dock (they run code); they are revealed in Explorer instead.
pub(crate) fn runs_code(path: &str) -> bool { Default::default() }

