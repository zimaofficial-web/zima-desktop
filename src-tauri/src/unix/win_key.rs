//! Stand-in for `win32/win_key.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;
use super::{HANDLE, HWND, RECT, SHOW_WINDOW_CMD};

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use once_cell::sync::OnceCell;
use tauri::{AppHandle, Emitter};

/// Command-line flag of the helper process: `--zima-winkey <dock process thread id> <dock hwnd> <dock pid>`.
pub const WINKEY_FLAG: &str = "--zima-winkey";

pub fn answered(press: u64) {}

/// The dock page handled press `press` (`winkey_ack`).
/// Bug report: helper started, lone Win presses handed to the dock page and the last one it answered. The key state
/// itself (`WIN_DOWN` / `WIN_CHORD`) lives in the helper process.
pub fn diagnostics() -> serde_json::Value { Default::default() }

/// Helper process entry point (`args` = what follows `WINKEY_FLAG`). Hooks the keyboard until Zima exits.
pub fn run_helper(args: &[String]) {}

/// Start (`Some(dock)`) or stop (`None`) the helper process. Idempotent; the helper is killed by the thread
/// that started it, and exits on its own when Zima does.
pub fn set_enabled(app: &AppHandle, dock: Option<HWND>) {}

