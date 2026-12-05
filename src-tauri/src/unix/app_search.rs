//! Stand-in for `win32/app_search.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// Launch target / icon key prefix of packaged apps: `shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude`.
pub const APPS_FOLDER_PREFIX: &str = "shell:AppsFolder\\";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppHit {
    pub name: String,
    /// Launch target (.lnk / .url / .exe / `shell:AppsFolder\<AUMID>`), also the icon key.
    pub path: String,
    pub kind: AppKind,
    /// Start Menu sub-folder ("Riot Games"), if any.
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PathHit {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    /// The typed path itself (not a completion).
    pub exact: bool,
}

/// The folder itself when it exists, then children of the folder being typed whose names start
/// with the last segment (folders first).
pub fn complete_path(query: &str) -> Vec<PathHit> { Default::default() }

/// True when `path` is something the index produced (the launcher only launches those).
pub fn is_indexed(path: &str) -> bool { Default::default() }

/// A local absolute path (`C:\…`, `C:`), never a network share: listing `\\server\…` could hang
/// the launcher on an unreachable host.
pub fn is_local_path(expanded: &str) -> bool { Default::default() }

/// Folder -> Explorer at that folder; file -> Explorer with the file selected (never executed).
pub fn open_path(path: &str) -> Result<(), String> { Err(unsupported()) }

pub fn search(query: &str) -> Vec<AppHit> { Default::default() }

/// Seed the index from the last snapshot (the first search is instant), reconcile it against disk
/// in the background, then keep it live: shell notifications on both Start Menu `Programs` folders
/// (interrupt level, ReadDirectoryChangesW underneath) and on the AppsFolder (Store / winget MSIX
/// installs and removals), debounced 800 ms. `on_change` gets the new list only when it changed.
pub fn start(snapshot: Vec<AppHit>, on_change: impl Fn(&[AppHit]) + Send + Sync + 'static) {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppKind {
    Shortcut,
    /// MSIX / Store app from the shell AppsFolder.
    Packaged,
    App,
}

