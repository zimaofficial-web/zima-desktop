//! The desktop wallpaper, for the « Your wallpaper » theme and glass tint: where the system keeps the picture, and a
//! 32 × 32 RGBA thumbnail of it that the interface reads its colours from (src/lib/wallpaper.ts). The picture is
//! decoded once per change of file (path, size, modified time), so asking again is cheap.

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
fn file_path(uri: &str) -> PathBuf {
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
    #[test]
    fn file_uris_decode() {
        assert_eq!(super::file_path("file:///home/me/My%20Pictures/a.jpg").to_str(), Some("/home/me/My Pictures/a.jpg"));
        assert_eq!(super::file_path("/plain/path.png").to_str(), Some("/plain/path.png"));
        assert_eq!(super::file_path("file:///odd%2").to_str(), Some("/odd%2"));
    }
}
