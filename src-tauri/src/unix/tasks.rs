//! Stand-in for `win32/tasks.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;
use super::recent::RecentItem;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HungApp {
    pub pid: u32,
    pub name: String,
    pub title: String,
    pub icon_key: String,
}

/// « Fin de tâche » on a dock icon (#33, confirmed in the UI): ends the processes that own `hwnds`, like Windows 11's
/// taskbar. Every window must be one the dock lists; the shell and Zima itself are refused.
pub fn end_app(hwnds: &[i64]) -> Result<(), String> { Err(unsupported()) }

/// End a process the UI listed as not responding and the user confirmed. Re-checked here: it must still
/// own a hung dock window (a pid is never trusted on its own).
pub fn end_task(pid: u32) -> Result<(), String> { Err(unsupported()) }

/// Dock apps with a window Windows reports as not responding (IsHungAppWindow: no message pumped for 5 s).
pub fn hung_apps() -> Vec<HungApp> { Default::default() }

/// Recent files (newest first, at most `limit`) whose type opens with `exe` by default.
pub fn recent_for_app(exe: &str, limit: usize) -> Vec<RecentItem> { Default::default() }

/// "minimize" | "maximize" (toggles back to restored when already maximized). WM_SYSCOMMAND passes UIPI,
/// so elevated windows (Task Manager) obey too.
pub fn window_command(hwnd: i64, action: &str) -> Result<(), String> { Err(unsupported()) }

