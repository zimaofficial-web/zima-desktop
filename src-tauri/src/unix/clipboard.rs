//! Stand-in for `win32/clipboard.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::io::Cursor;
use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use once_cell::sync::{Lazy, OnceCell};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

/// What the dock sees of an item.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipView {
    pub id: u64,
    /// "text" | "image"
    pub kind: &'static str,
    /// First `PREVIEW_CHARS` characters (text items).
    pub text: String,
    /// Full character count (text items).
    pub chars: usize,
    /// PNG data URL, at most `THUMB_PX` px (image items).
    pub thumb: Option<String>,
    pub width: u32,
    pub height: u32,
    pub pinned: bool,
    pub at: i64,
}

/// Forget the recent items; pinned ones stay.
pub fn clear() -> Vec<ClipView> { Default::default() }

/// File shelf « Copier »: the files as CF_HDROP, so Explorer or any app pastes them (Ctrl+V).
pub fn copy_files(paths: &[String]) -> Result<(), String> { Err(unsupported()) }

pub fn delete(id: u64) -> Vec<ClipView> { Default::default() }

/// Start the listener once (blocks until its window exists). Loads the pinned items first.
pub fn ensure_started(app: &AppHandle) -> Result<(), String> { Err(unsupported()) }

pub fn list() -> Vec<ClipView> { Default::default() }

/// Put the item back on the clipboard and paste it into the app that had focus.
/// Returns "pasted", or "copied" when there was no window to paste into.
pub fn paste(id: u64) -> Result<&'static str, String> { Err(unsupported()) }

pub fn set_pinned(id: u64, pinned: bool) -> Vec<ClipView> { Default::default() }

