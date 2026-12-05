//! Stand-in for `win32/media_smtc.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use once_cell::sync::OnceCell;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    TogglePlayPause,
    Pause,
    Play,
    Next,
    Previous,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaState {
    pub available: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// "Playing" | "Paused" | "Stopped" | "Closed" | "Opened" | "Changing" | "Unknown"
    pub status: String,
    pub source_app: String,
    /// The source is the Liner desktop player (drives the badge and artwork click).
    pub is_liner: bool,
    pub thumbnail: Option<String>,
    pub can_next: bool,
    pub can_previous: bool,
    /// Seek bar: track length and position at `position_at` (Unix ms); 0 when the player reports no timeline.
    pub duration_ms: i64,
    pub position_ms: i64,
    pub position_at: i64,
    pub can_seek: bool,
}

pub fn latest() -> MediaState { Default::default() }

/// Seek bar click: move the presented session to `position_ms`.
pub fn seek(position_ms: i64) -> Result<(), String> { Err(unsupported()) }

pub fn send(command: MediaCommand) -> Result<(), String> { Err(unsupported()) }

pub fn start(app: AppHandle) {}

