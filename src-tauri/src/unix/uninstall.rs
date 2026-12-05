//! Stand-in for `win32/uninstall.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;


/// What happened, for the UI's message.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The app's own uninstaller is running (it asks its own questions).
    Started,
    /// The packaged app was removed.
    Removed,
    /// No uninstaller found: Windows' installed-apps page is open.
    Settings,
}

/// Uninstall the launcher entry `target` (an indexed `.lnk`, `.exe` or `shell:AppsFolder\<AUMID>`) named `name`.
pub fn uninstall(target: &str, name: &str) -> Result<Outcome, String> { Err(unsupported()) }

