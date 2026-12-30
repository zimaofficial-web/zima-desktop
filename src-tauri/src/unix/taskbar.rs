//! Stand-in for `win32/taskbar.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarMode {
    /// Leave the Windows taskbar untouched.
    Native,
    /// Force ABS_AUTOHIDE so the native taskbar collapses off-screen.
    AutoHide,
    /// ABS_AUTOHIDE (reclaims the work area) + SW_HIDE on every tray window.
    CompletelyHidden,
}
impl TaskbarMode {
    pub fn parse(value: &str) -> TaskbarMode {
        match value {
            "native" => TaskbarMode::Native,
            "completely_hidden" => TaskbarMode::CompletelyHidden,
            _ => TaskbarMode::AutoHide,
        }
    }
}

pub fn apply(mode: TaskbarMode) {}

/// The exit was called off (an update whose installer never started): `apply` works again.
pub fn cancel_quit() {}

/// Must run before any modification. If a previous session crashed without restoring,
/// repair the taskbar using the persisted original and keep that as the true original.
pub fn init() {}

/// Zima is exiting: nothing may hide the taskbar or reserve screen space again.
pub fn quitting() -> bool { Default::default() }

/// Re-apply the current mode (Explorer restarted, or the shell re-showed a hidden tray).
pub fn reapply() {}

/// Unconditional, idempotent restoration of the native taskbar (and of the full work area: « Réserver l'espace »).
/// Nothing to repair: Zima never hides a taskbar on macOS / Linux.
pub fn repair_standalone() {}

pub fn restore() {}

/// Restore for good: the process is exiting.
pub fn restore_for_exit() {
    #[cfg(target_os = "linux")]
    super::aside::finish();
}

