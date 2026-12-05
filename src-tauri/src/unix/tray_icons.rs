//! Stand-in for `win32/tray_icons.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Open,
    /// The app's main window to the front (zima's own Settings are opened by the dock).
    Settings,
    Quit,
}
impl Action {
    pub fn parse(s: &str) -> Option<Action> {
        match s {
            "open" => Some(Action::Open),
            "settings" => Some(Action::Settings),
            "quit" => Some(Action::Quit),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// A main window was restored / focused.
    Focused,
    /// The tray item itself was invoked (silent UIA Invoke).
    Invoked,
    /// The executable was started again (single-instance apps surface their window).
    Launched,
    /// The app's hidden main window was shown.
    Shown,
    /// Every process exited after WM_CLOSE.
    Closed,
    /// Windows were closed, the background process was terminated.
    Terminated,
    /// A window is still visible after WM_CLOSE (e.g. a "save changes?" prompt): left to the user.
    StillOpen,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrayIcon {
    /// NotifyIconSettings sub-key (stable across restarts), or `is:<exe>` from IconStreams (Windows 10).
    pub id: String,
    pub name: String,
    pub exe: String,
    /// PNG data URL; None = the dock draws its fallback glyph.
    pub icon_png: Option<String>,
    /// Lives in the "hidden icons" overflow rather than on the taskbar.
    pub is_hidden_overflow: bool,
    /// zima's own tray entry (the dock handles Open / Settings / Quit itself).
    pub is_self: bool,
}

/// Open / Settings / Quit for a tray app. zima's own entry is refused (the dock opens its
/// Settings modal or runs the restore-and-quit path itself).
pub fn act(id: &str, action: Action) -> Result<Outcome, String> { Err(unsupported()) }

pub fn list() -> Vec<TrayIcon> { Default::default() }

