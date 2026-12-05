//! Stand-in for `win32/apps_enum.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;
use super::{HANDLE, HWND, RECT, SHOW_WINDOW_CMD};

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use crate::lru::LruCache;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    /// Stable id: pinned shortcut path, or lowercase exe path for unpinned running apps.
    pub id: String,
    pub name: String,
    pub exe_path: Option<String>,
    pub icon_key: String,
    pub pinned_path: Option<String>,
    /// What Open / New window / Pin launch: the pin, the exe, or `shell:AppsFolder\<AUMID>` for a web app. None when
    /// nothing can start it again (a web app with no Start entry).
    pub launch_path: Option<String>,
    pub windows: Vec<AppWindow>,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BrowserProfile {
    /// Folder under the browser's « User Data » (`Default`, `Profile 1`…), passed as `--profile-directory`.
    pub dir: String,
    pub name: String,
}

/// One Zima pin, in dock order. Persisted as JSON in `kv.pinned_apps`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    /// Launch target (.lnk / .exe / `shell:AppsFolder\<AUMID>`); also the dock id.
    pub target: String,
    pub name: String,
    pub icon_key: String,
    /// Executable matched against open windows. None for packaged AUMIDs: their windows stay unpinned entries.
    pub exe: Option<String>,
}

/// Taskbar semantics: focused -> minimize, minimized -> restore + focus, background -> focus.
/// With `icon` (the dock icon's screen rect), minimize / restore run the genie animation.
pub fn activate_window(hwnd_raw: i64, icon: Option<[i32; 4]>) -> Result<(), String> { Err(unsupported()) }

/// The profiles of the browser behind `target` (empty for any other app). `target` is validated by the caller.
pub fn browser_profiles(target: &str) -> Vec<BrowserProfile> { Default::default() }

/// Pointer down on a dock icon: when the click will minimize (the window is the foreground one),
/// the genie snapshot starts now instead of on release.
pub fn genie_prepare(hwnd_raw: i64) {}

/// Data URL for an icon key (file path, or `hwnd:<n>`), served from the bounded LRU cache.
pub fn icon_data_url(key: &str) -> Option<String> { Default::default() }

/// Launcher / pinned-app click. Order: an existing window of the same executable is restored and
/// focused (single-instance apps: Task Manager, Discord, Steam…); a packaged app is activated by
/// AUMID; anything else goes through `ShellExecuteExW`, which runs `.lnk` targets and shows the UAC
/// prompt for elevated binaries (`taskmgr.exe`) instead of failing with ERROR_ELEVATION_REQUIRED.
/// `target` must already be validated by the caller (`commands::launch_app`).
pub fn launch(target: &str) -> Result<(), String> { Err(unsupported()) }

/// Opens a window of the browser behind `target` in one of its profiles, or in a new profile when `profile` is None
/// (the browser then asks which account to sign in with). `target` is validated by the caller.
pub fn launch_browser_profile(target: &str, profile: Option<String>) -> Result<(), String> { Err(unsupported()) }

/// « Exécuter en tant qu'administrateur »: the `runas` verb (Windows shows its UAC prompt). `.exe` / `.lnk` targets,
/// and Start entries of desktop apps (run through their executable); Store apps and web apps cannot be elevated.
/// `target` is validated by the caller.
pub fn launch_elevated(target: &str) -> Result<(), String> { Err(unsupported()) }

/// « Nouvelle fenêtre » on a running app: never surfaces the open window (`launch` does). A browser gets its new-window
/// switch, after the arguments of its pinned shortcut (the profile it opens); any other app is started again, and a
/// single-instance one shows its own window through its usual hand-off. `target` is validated by the caller.
pub fn launch_new_window(target: &str) -> Result<(), String> { Err(unsupported()) }

pub fn list_apps() -> Vec<AppEntry> { Default::default() }

/// Files dropped on a dock icon: open them with that app (macOS dock semantics). `target` and
/// `files` must already be validated by the caller (`commands::open_files_with`). Never surfaces an
/// existing window instead: single-instance apps get the paths through their own relaunch hand-off.
pub fn open_files_with(target: &str, files: Vec<String>) -> Result<(), String> { Err(unsupported()) }

pub fn pins() -> Vec<Pin> { Default::default() }

pub fn set_pins(pins: Vec<Pin>) {}

/// Win+X style launch on its own STA thread (same reasons as `launch`): `verb` is "open" or
/// "runas" (UAC prompt), `show` is SW_HIDE for console tools such as shutdown.exe.
pub fn shell_exec_sta(verb: &'static str, target: &'static str, args: Option<&'static str>, show: SHOW_WINDOW_CMD) -> Result<(), String> { Err(unsupported()) }

pub fn shell_open(target: &str, args: Option<&str>) -> Result<(), String> { Err(unsupported()) }

/// Executable behind a launch target, for matching its windows.
pub fn target_exe(target: &str) -> Option<String> { Default::default() }

/// A web app id (`own_app_id`) that Start lists: launchable as `shell:AppsFolder\<id>` although the launcher index
/// lists its Start shortcut under the same name instead.
pub fn web_app_in_start(aumid: &str) -> bool { Default::default() }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppWindow {
    pub hwnd: i64,
    pub title: String,
    pub is_minimized: bool,
    pub is_active: bool,
}

