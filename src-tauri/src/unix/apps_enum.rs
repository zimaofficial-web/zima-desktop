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
pub fn activate_window(hwnd_raw: i64, icon: Option<[i32; 4]>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return super::x11_windows::activate(hwnd_raw);
    #[cfg(not(target_os = "linux"))]
    Err(unsupported())
}

/// The profiles of the browser behind `target` (empty for any other app). `target` is validated by the caller.
pub fn browser_profiles(target: &str) -> Vec<BrowserProfile> { Default::default() }

/// Pointer down on a dock icon: when the click will minimize (the window is the foreground one),
/// the genie snapshot starts now instead of on release.
pub fn genie_prepare(hwnd_raw: i64) {}

/// The icon of a launcher entry as a `data:` URL: the `Icon=` of a `.desktop` entry (an absolute path, else looked up
/// in the hicolor theme and pixmaps), or the `.icns` of an `.app` bundle converted to PNG with `sips`.
pub fn icon_data_url(key: &str) -> Option<String> {
    use base64::Engine;
    #[cfg(target_os = "linux")]
    if let Some(png) = super::x11_windows::icon_png(key) {
        return Some(format!("data:image/png;base64,{}", STANDARD.encode(png)));
    }
    let path = icon_file(key)?;
    let bytes = std::fs::read(&path).ok()?;
    let mime = if path.extension().and_then(|e| e.to_str()) == Some("svg") { "image/svg+xml" } else { "image/png" };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn icon_file(key: &str) -> Option<std::path::PathBuf> {
    use std::path::{Path, PathBuf};
    if key.ends_with(".app") {
        let plist = std::fs::read_to_string(Path::new(key).join("Contents/Info.plist")).ok()?;
        let after = plist.split("<key>CFBundleIconFile</key>").nth(1)?;
        let name = after.split("<string>").nth(1)?.split("</string>").next()?.trim().to_string();
        let name = if name.ends_with(".icns") { name } else { format!("{name}.icns") };
        let icns = Path::new(key).join("Contents/Resources").join(name);
        let out = std::env::temp_dir().join(format!("zima-icon-{:x}.png", fxhash(key)));
        if !out.exists() {
            std::process::Command::new("sips").args(["-s", "format", "png", "-Z", "128"]).arg(&icns).arg("--out").arg(&out).output().ok()?;
        }
        return out.exists().then_some(out);
    }
    if !key.ends_with(".desktop") {
        return None;
    }
    let icon = super::app_search::desktop_entry(Path::new(key))?.get("Icon")?.clone();
    if icon.starts_with('/') {
        return Path::new(&icon).exists().then(|| PathBuf::from(icon));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let mut bases: Vec<PathBuf> = vec![home.join(".local/share/icons"), home.join(".icons")];
    bases.extend(data_dirs.split(':').filter(|d| !d.is_empty()).map(|d| Path::new(d).join("icons")));
    bases.push(PathBuf::from("/var/lib/flatpak/exports/share/icons"));
    for size in ["256x256", "128x128", "96x96", "64x64", "48x48", "scalable"] {
        for base in &bases {
            for ext in ["png", "svg"] {
                let p = base.join("hicolor").join(size).join("apps").join(format!("{icon}.{ext}"));
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    ["png", "svg"].iter().map(|ext| PathBuf::from(format!("/usr/share/pixmaps/{icon}.{ext}"))).find(|p| p.exists())
}

fn fxhash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Starts an app from the launcher index: a `.desktop` entry on Linux (through `gio launch`, else its `Exec`
/// line), an `.app` bundle on macOS (`open`). `target` is validated by the caller.
pub fn launch(target: &str) -> Result<(), String> {
    use std::process::Command;
    if cfg!(target_os = "macos") {
        return Command::new("open").arg(target).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    if target.ends_with(".desktop") {
        if Command::new("gio").arg("launch").arg(target).spawn().is_ok() {
            return Ok(());
        }
        let keys = super::app_search::desktop_entry(std::path::Path::new(target)).ok_or("unreadable .desktop file")?;
        let exec = keys.get("Exec").ok_or("this entry has no Exec line")?;
        // Field codes (%f, %U, %i…) take files and URLs the launcher never passes.
        let line: Vec<&str> = exec.split_whitespace().filter(|a| !(a.len() == 2 && a.starts_with('%'))).collect();
        let (program, args) = line.split_first().ok_or("empty Exec line")?;
        return Command::new(program.trim_matches('"')).args(args).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    Command::new("xdg-open").arg(target).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Opens a window of the browser behind `target` in one of its profiles, or in a new profile when `profile` is None
/// (the browser then asks which account to sign in with). `target` is validated by the caller.
pub fn launch_browser_profile(target: &str, profile: Option<String>) -> Result<(), String> { Err(unsupported()) }

/// « Exécuter en tant qu'administrateur »: the `runas` verb (Windows shows its UAC prompt). `.exe` / `.lnk` targets,
/// and Start entries of desktop apps (run through their executable); Store apps and web apps cannot be elevated.
/// `target` is validated by the caller.
pub fn launch_elevated(target: &str) -> Result<(), String> { Err(unsupported()) }

pub fn launch_new_window(target: &str) -> Result<(), String> {
    launch(target)
}

/// The dock's apps: the pins, in dock order, then on Linux the other running apps. Open windows are not listed yet on
/// macOS.
pub fn list_apps() -> Vec<AppEntry> {
    #[cfg(target_os = "linux")]
    return super::x11_windows::merge(pins());
    #[cfg(not(target_os = "linux"))]
    PINS.lock()
        .iter()
        .map(|p| AppEntry {
            id: p.target.clone(),
            name: p.name.clone(),
            exe_path: p.exe.clone(),
            icon_key: p.icon_key.clone(),
            pinned_path: Some(p.target.clone()),
            launch_path: Some(p.target.clone()),
            windows: Vec::new(),
            is_active: false,
        })
        .collect()
}

static PINS: once_cell::sync::Lazy<parking_lot::Mutex<Vec<Pin>>> = once_cell::sync::Lazy::new(|| parking_lot::Mutex::new(Vec::new()));

pub fn open_files_with(target: &str, files: Vec<String>) -> Result<(), String> {
    use std::process::Command;
    if cfg!(target_os = "macos") {
        return Command::new("open").arg("-a").arg(target).args(&files).spawn().map(|_| ()).map_err(|e| e.to_string());
    }
    Command::new("gio").arg("launch").arg(target).args(&files).spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn pins() -> Vec<Pin> {
    PINS.lock().clone()
}

pub fn set_pins(pins: Vec<Pin>) {
    *PINS.lock() = pins;
}

/// Win+X style launch on its own STA thread (same reasons as `launch`): `verb` is "open" or
/// "runas" (UAC prompt), `show` is SW_HIDE for console tools such as shutdown.exe.
pub fn shell_exec_sta(verb: &'static str, target: &'static str, args: Option<&'static str>, show: SHOW_WINDOW_CMD) -> Result<(), String> { Err(unsupported()) }

/// Opens a URL, folder or file with the system's default handler (`open` / `xdg-open`). `args` is Windows-only.
pub fn shell_open(target: &str, args: Option<&str>) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(opener).arg(target).spawn().map(|_| ()).map_err(|e| e.to_string())
}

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

