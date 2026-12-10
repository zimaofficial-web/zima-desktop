//! The desktop wallpaper, for the « Your wallpaper » theme and glass tint: where the system keeps the picture, and a
//! 32 × 32 RGBA thumbnail of it that the interface reads its colours from (src/lib/wallpaper.ts). The picture is
//! decoded once per change of file (path, size, modified time), so asking again is cheap.
//!
//! Zima wallpapers (src/lib/zimaWallpapers.ts) are drawn by the interface and handed over as JPEG bytes:
//! `set_wallpaper` saves them in Zima's data folder and makes them the system wallpaper, remembering the user's own
//! picture the first time so `restore_wallpaper` can put it back.

use parking_lot::Mutex;
use serde::Serialize;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

const SIDE: u32 = 32;
/// Bigger files are not wallpapers worth decoding (and would hold the thread too long).
const MAX_BYTES: u64 = 80 * 1024 * 1024;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WallpaperSample {
    /// Changes when the wallpaper changes: the interface re-reads its colours only then.
    pub stamp: String,
    pub side: u32,
    pub rgba: Vec<u8>,
}

static CACHE: Mutex<Option<WallpaperSample>> = Mutex::new(None);

/// The current wallpaper's thumbnail, or none (solid colour, an unreadable file, or a desktop Zima can't ask).
#[tauri::command]
pub async fn wallpaper_sample() -> Option<WallpaperSample> {
    tauri::async_runtime::spawn_blocking(sample).await.ok().flatten()
}

fn sample() -> Option<WallpaperSample> {
    let path = current_path()?;
    let meta = std::fs::metadata(&path).ok()?;
    let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
    let stamp = format!("{}|{}|{}", path.display(), meta.len(), modified);
    if let Some(hit) = CACHE.lock().as_ref().filter(|c| c.stamp == stamp) {
        return Some(hit.clone());
    }
    if meta.len() > MAX_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    // By content, not extension: Windows' slideshow copy has none.
    let picture = image::load_from_memory(&bytes).ok()?;
    let rgba = picture.thumbnail_exact(SIDE, SIDE).into_rgba8().into_raw();
    let out = WallpaperSample { stamp, side: SIDE, rgba };
    *CACHE.lock() = Some(out.clone());
    Some(out)
}

fn folder() -> PathBuf {
    crate::storage::db::data_dir().join("wallpapers")
}

/// The user's own picture before Zima's, kept in this file (one line, the path).
fn previous_file() -> PathBuf {
    folder().join("previous.txt")
}

/// Makes the JPEG in the request body the desktop wallpaper (raw bytes, so a 4K picture never goes through JSON).
#[tauri::command]
pub async fn set_wallpaper(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("expected the picture's bytes".into()) };
    if bytes.len() < 4 || bytes[..3] != [0xFF, 0xD8, 0xFF] {
        return Err("not a JPEG picture".into());
    }
    let bytes = bytes.clone();
    tauri::async_runtime::spawn_blocking(move || save_and_apply(&bytes)).await.map_err(|e| e.to_string())?
}

fn save_and_apply(bytes: &[u8]) -> Result<(), String> {
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Remember the user's own picture once (never one of ours).
    if !previous_file().exists() {
        if let Some(own) = current_path().filter(|p| !p.starts_with(&dir)) {
            let _ = std::fs::write(previous_file(), own.to_string_lossy().as_bytes());
        }
    }
    // A new name each time: Windows and GNOME keep showing a cached picture when the path doesn't change.
    let stamp = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("zima-{stamp}.jpg"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    apply(&path)?;
    // The older ones are no longer on screen.
    if let Ok(read) = std::fs::read_dir(&dir) {
        for item in read.flatten() {
            let p = item.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if p != path && name.starts_with("zima-") && name.ends_with(".jpg") {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    Ok(())
}

/// Puts the user's own picture back (the one before the first Zima wallpaper).
#[tauri::command]
pub async fn restore_wallpaper() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let Ok(previous) = std::fs::read_to_string(previous_file()) else { return Ok(false) };
        let path = PathBuf::from(previous.trim());
        if !path.is_file() {
            let _ = std::fs::remove_file(previous_file());
            return Ok(false);
        }
        apply(&path)?;
        let _ = std::fs::remove_file(previous_file());
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
fn apply(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER};
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: a NUL-terminated path that outlives the call.
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(wide.as_mut_ptr().cast()), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) }.map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn apply(path: &std::path::Path) -> Result<(), String> {
    // Every screen, through AppKit (no "System Events" control, so no permission prompt). The path is an argument,
    // never part of the script.
    let script = "function run(argv) { ObjC.import('AppKit'); const ws = $.NSWorkspace.sharedWorkspace; const url = $.NSURL.fileURLWithPath(argv[0]); \
        const screens = $.NSScreen.screens; for (let i = 0; i < screens.count; i++) ws.setDesktopImageURLForScreenOptionsError(url, screens.objectAtIndex(i), $({}), null); return 'ok'; }";
    let out = std::process::Command::new("osascript").args(["-l", "JavaScript", "-e", script]).arg(path).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn apply(path: &std::path::Path) -> Result<(), String> {
    let uri = file_uri(path);
    for (key, value) in [("picture-uri", uri.as_str()), ("picture-uri-dark", uri.as_str()), ("picture-options", "zoom")] {
        let ok = std::process::Command::new("gsettings").args(["set", "org.gnome.desktop.background", key, value]).status().map(|s| s.success()).unwrap_or(false);
        // Older GNOME has no dark-mode picture: that one may fail.
        if !ok && key != "picture-uri-dark" {
            return Err("this desktop doesn't let Zima change the wallpaper (GNOME settings only)".into());
        }
    }
    Ok(())
}

/// `/home/me/My Pictures/a.jpg` -> `file:///home/me/My%20Pictures/a.jpg`.
#[cfg(all(unix, not(target_os = "macos")))]
fn file_uri(path: &std::path::Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Zima is leaving (uninstaller, `zima --restore-taskbar`, the crash guardian) or its moving wallpaper stopped: the
/// desktop keeps its picture. A Zima picture lives in Zima's data folder, which can go with the app, so it is copied to
/// Pictures\Zima first and applied from there. Applying (even the same picture) also makes Explorer repaint the
/// desktop layer the moving wallpaper was drawn in: killed with Zima, it left a black or frozen desktop.
pub fn keep_after_zima() {
    #[cfg(windows)]
    {
        let Some(current) = current_path() else { return };
        let target = if current.starts_with(folder()) {
            let Some(pictures) = pictures_dir() else { return };
            let dir = pictures.join("Zima");
            if std::fs::create_dir_all(&dir).is_err() {
                return;
            }
            let stamp = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let kept = dir.join(kept_name(stamp));
            if std::fs::copy(&current, &kept).is_err() {
                return;
            }
            // Earlier copies are no longer on screen.
            if let Ok(read) = std::fs::read_dir(&dir) {
                for item in read.flatten() {
                    let p = item.path();
                    if p != kept && p.file_name().and_then(|n| n.to_str()).is_some_and(is_kept_name) {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
            kept
        } else {
            current
        };
        let _ = apply(&target);
    }
}

/// The moving wallpaper's window is gone: repaint the desktop with the picture it already has.
pub fn repaint_desktop() {
    #[cfg(windows)]
    if let Some(current) = current_path() {
        let _ = apply(&current);
    }
}

/// A new name each time (Windows shows a cached picture for a path it already knows).
#[cfg_attr(not(windows), allow(dead_code))]
fn kept_name(stamp: u128) -> String {
    format!("Zima wallpaper {stamp}.jpg")
}

#[cfg_attr(not(windows), allow(dead_code))]
fn is_kept_name(name: &str) -> bool {
    name.strip_prefix("Zima wallpaper ").and_then(|r| r.strip_suffix(".jpg")).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(windows)]
fn pictures_dir() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the returned string is freed once copied.
    let known = unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok();
        p.and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
            s
        })
    };
    known.map(PathBuf::from).or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Pictures"))).filter(|p| p.is_dir())
}

#[cfg(windows)]
fn current_path() -> Option<PathBuf> {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut buf = [0u16; 1024];
    // SAFETY: the buffer outlives the call and its length (in characters) is passed with it.
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr().cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.is_ok();
    if ok {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
        if !p.as_os_str().is_empty() && p.is_file() {
            return Some(p);
        }
    }
    // Slideshow, Spotlight or a deleted original: Windows keeps the picture on screen here (a JPEG, no extension).
    let copy = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    copy.is_file().then_some(copy)
}

#[cfg(target_os = "macos")]
fn current_path() -> Option<PathBuf> {
    // AppKit straight from JavaScript for Automation: no "System Events" control, so no permission prompt.
    let script = "ObjC.import('AppKit'); $.NSWorkspace.sharedWorkspace.desktopImageURLForScreen($.NSScreen.mainScreen).path.js";
    let out = std::process::Command::new("osascript").args(["-l", "JavaScript", "-e", script]).output().ok()?;
    let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    p.is_file().then_some(p)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn current_path() -> Option<PathBuf> {
    // GNOME (and desktops that share its settings): the dark-mode picture when dark mode is on.
    let get = |schema: &str, key: &str| -> Option<String> {
        let out = std::process::Command::new("gsettings").args(["get", schema, key]).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string())
    };
    let dark = get("org.gnome.desktop.interface", "color-scheme").is_some_and(|s| s == "prefer-dark");
    let keys: &[&str] = if dark { &["picture-uri-dark", "picture-uri"] } else { &["picture-uri"] };
    keys.iter().filter_map(|k| get("org.gnome.desktop.background", k)).map(|uri| file_path(&uri)).find(|p| p.is_file())
}

/// `file:///home/me/My%20Pictures/a.jpg` -> `/home/me/My Pictures/a.jpg`.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn file_path(uri: &str) -> PathBuf {
    let raw = uri.strip_prefix("file://").unwrap_or(uri).as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let (Some(h), Some(l)) = (hex(raw[i + 1]), hex(raw[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(raw[i]);
        i += 1;
    }
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(&out))
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    use super::{is_kept_name, kept_name};

    #[test]
    fn kept_copies_are_recognised_and_nothing_else() {
        assert!(is_kept_name(&kept_name(1765000000000)));
        assert!(!is_kept_name("Zima wallpaper .jpg"));
        assert!(!is_kept_name("Zima wallpaper holiday.jpg"));
        assert!(!is_kept_name("my photo.jpg"));
    }

    #[test]
    fn file_uris_decode() {
        assert_eq!(super::file_path("file:///home/me/My%20Pictures/a.jpg").to_str(), Some("/home/me/My Pictures/a.jpg"));
        assert_eq!(super::file_path("/plain/path.png").to_str(), Some("/plain/path.png"));
        assert_eq!(super::file_path("file:///odd%2").to_str(), Some("/odd%2"));
        let p = std::path::Path::new("/home/me/My Pictures/été.jpg");
        assert_eq!(super::file_path(&super::file_uri(p)), p);
    }
}
