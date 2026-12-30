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

/// What identifies the wallpaper's current picture: path, size, modified time.
fn stamp_of(path: &std::path::Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
    Some(format!("{}|{}|{}", path.display(), meta.len(), modified))
}

/// The wallpaper's pixels: the user's file, or the copy Windows itself shows when that one can't be read (a format Zima
/// doesn't know, like HEIC, or a file too big). By content, not extension: Windows' copy has none.
fn decode(path: &std::path::Path) -> Option<image::DynamicImage> {
    let read = |p: &std::path::Path| {
        if std::fs::metadata(p).ok()?.len() > MAX_BYTES {
            return None;
        }
        image::load_from_memory(&std::fs::read(p).ok()?).ok()
    };
    read(path).or_else(|| system_copy().filter(|copy| copy != path).and_then(|copy| read(&copy)))
}

#[cfg(windows)]
fn system_copy() -> Option<PathBuf> {
    let copy = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    copy.is_file().then_some(copy)
}

#[cfg(not(windows))]
fn system_copy() -> Option<PathBuf> {
    None
}

fn sample() -> Option<WallpaperSample> {
    let path = current_path()?;
    let stamp = stamp_of(&path)?;
    // Held while decoding: the dock, the lock screen and the watch all ask at the start, once is enough.
    let mut kept = CACHE.lock();
    if let Some(hit) = kept.as_ref().filter(|c| c.stamp == stamp) {
        return Some(hit.clone());
    }
    let picture = decode(&path)?;
    let rgba = picture.thumbnail_exact(SIDE, SIDE).into_rgba8().into_raw();
    let out = WallpaperSample { stamp, side: SIDE, rgba };
    *kept = Some(out.clone());
    Some(out)
}

/// The current wallpaper as a JPEG no larger than the lock screen needs, or no bytes when it can't be read.
#[tauri::command]
pub async fn wallpaper_picture() -> tauri::ipc::Response {
    let bytes = tauri::async_runtime::spawn_blocking(picture).await.ok().flatten().unwrap_or_default();
    tauri::ipc::Response::new(bytes)
}

/// The last picture made, kept: a 4K wallpaper takes too long to prepare once the lock screen is already up.
static PICTURE: Mutex<Option<(String, Vec<u8>)>> = Mutex::new(None);

/// Has the lock screen's picture ready before it is needed. Cheap when the wallpaper hasn't changed.
pub fn prepare_picture() {
    let _ = sample();
    let _ = picture();
}

fn picture() -> Option<Vec<u8>> {
    const MAX_SIDE: u32 = 2560;
    let path = current_path()?;
    let stamp = stamp_of(&path)?;
    // Held while preparing: a lock screen that opens meanwhile waits for this one instead of making a second.
    let mut kept = PICTURE.lock();
    if let Some((_, bytes)) = kept.as_ref().filter(|(s, _)| *s == stamp) {
        return Some(bytes.clone());
    }
    let mut picture = decode(&path)?;
    if picture.width().max(picture.height()) > MAX_SIDE {
        picture = picture.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle);
    }
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88);
    picture.to_rgb8().write_with_encoder(encoder).ok()?;
    *kept = Some((stamp, out.clone()));
    Some(out)
}

fn folder() -> PathBuf {
    crate::storage::db::data_dir().join("wallpapers")
}

/// Where the user's own picture was before Zima's (one line, the path). Its bytes are copied to `own_copy`.
fn previous_file() -> PathBuf {
    folder().join("previous.txt")
}

/// A copy of the user's own picture. Needed because Windows' `TranscodedWallpaper` (what a slideshow or Spotlight
/// shows) is overwritten by the next wallpaper, Zima's included: its path alone would « restore » Zima's picture.
fn own_copy() -> PathBuf {
    folder().join("own-wallpaper")
}

/// One restore or change at a time (the picker and the settings sync can both ask for a restore).
static CHANGE: Mutex<()> = Mutex::new(());

/// One of Zima's pictures: in its data folder, or the copy an earlier version's uninstall left in Pictures\Zima. Only by path, so it
/// also answers for a file that is already gone.
fn is_ours(p: &std::path::Path) -> bool {
    let kept = p.file_name().and_then(|n| n.to_str()).is_some_and(is_kept_name) && p.parent().and_then(|d| d.file_name()).is_some_and(|d| d == "Zima");
    p.starts_with(folder()) || kept
}

/// A saved path that can still be the user's own picture (older versions could note one of Zima's, or Windows' cache).
fn is_usable_previous(p: &std::path::Path) -> bool {
    !is_ours(p) && p.file_name().is_none_or(|n| n != "TranscodedWallpaper") && p.is_file()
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

pub(crate) fn save_and_apply(bytes: &[u8]) -> Result<(), String> {
    let _one = CHANGE.lock();
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Remember the user's own picture (never one of ours): only while theirs is the one on screen.
    if !shown_path().is_some_and(|p| is_ours(&p)) {
        if let Some(own) = current_path().filter(|p| !is_ours(p)) {
            let _ = std::fs::copy(&own, own_copy());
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

/// Puts the user's own picture back (the one before the first Zima wallpaper), or Windows' standard one when theirs is
/// gone. False when the desktop isn't showing a Zima picture: there is nothing to undo.
#[tauri::command]
pub async fn restore_wallpaper() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(restore).await.map_err(|e| e.to_string())?
}

fn restore() -> Result<bool, String> {
    let _one = CHANGE.lock();
    let forget = || {
        let _ = std::fs::remove_file(previous_file());
        let _ = std::fs::remove_file(own_copy());
    };
    if !shown_path().is_some_and(|p| is_ours(&p)) {
        forget();
        return Ok(false);
    }
    let previous = std::fs::read_to_string(previous_file()).ok().map(|p| PathBuf::from(p.trim())).filter(|p| is_usable_previous(p));
    let target = match previous {
        Some(p) => p,
        None if own_copy().is_file() => {
            // Out of Zima's folder (which goes with the app), and under a new name so Windows doesn't show a cached one.
            let stamp = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let dir = restored_dir().ok_or("no folder for the restored picture")?;
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let path = dir.join(format!("Restored wallpaper {stamp}.jpg"));
            std::fs::copy(own_copy(), &path).map_err(|e| e.to_string())?;
            path
        }
        None => standard_picture().ok_or("your earlier wallpaper is no longer on this computer")?,
    };
    apply(&target)?;
    forget();
    Ok(true)
}

#[cfg(windows)]
fn restored_dir() -> Option<PathBuf> {
    pictures_dir().map(|p| p.join("Zima"))
}

#[cfg(not(windows))]
fn restored_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Pictures").join("Zima"))
}

/// The picture Windows itself starts with.
#[cfg(windows)]
fn standard_picture() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("SystemRoot")?).join(r"Web\Wallpaper\Windows\img0.jpg");
    p.is_file().then_some(p)
}

#[cfg(not(windows))]
fn standard_picture() -> Option<PathBuf> {
    None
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

/// Uninstall: the user's own picture is back, and the copies of Zima's that earlier versions left in Pictures\Zima go.
pub fn restore_after_zima() {
    if !matches!(restore(), Ok(true)) {
        // Theirs is already on screen: applied again, so Explorer repaints what a moving wallpaper was drawn over.
        repaint_desktop();
    }
    #[cfg(windows)]
    if let Some(dir) = pictures_dir().map(|p| p.join("Zima")) {
        let shown = shown_path();
        for item in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = item.path();
            if shown.as_ref() != Some(&p) && p.file_name().and_then(|n| n.to_str()).is_some_and(is_kept_name) {
                let _ = std::fs::remove_file(p);
            }
        }
        // Only when empty (a restored wallpaper lives there too).
        let _ = std::fs::remove_dir(dir);
    }
}

/// The moving wallpaper's window is gone: repaint the desktop with the picture it already has.
pub fn repaint_desktop() {
    #[cfg(windows)]
    if let Some(current) = current_path() {
        let _ = apply(&current);
    }
}

#[cfg(test)]
fn kept_name(stamp: u128) -> String {
    format!("Zima wallpaper {stamp}.jpg")
}

/// `Zima wallpaper 1765000000000.jpg`: what earlier versions called the copy they left behind.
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

/// The path the system names for the wallpaper, even when that file is gone.
#[cfg(windows)]
fn shown_path() -> Option<PathBuf> {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut buf = [0u16; 1024];
    // SAFETY: the buffer outlives the call and its length (in characters) is passed with it.
    let asked = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr().cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    asked.ok()?;
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    (n > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

#[cfg(not(windows))]
fn shown_path() -> Option<PathBuf> {
    current_path()
}

#[cfg(windows)]
fn current_path() -> Option<PathBuf> {
    if let Some(p) = shown_path().filter(|p| p.is_file()) {
        return Some(p);
    }
    // Slideshow, Spotlight or a deleted original: Windows keeps the picture on screen here (a JPEG, no extension).
    system_copy()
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
    // The desktops that keep it elsewhere.
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_uppercase();
    let own = if desktop.contains("XFCE") {
        xfce_picture()
    } else if desktop.contains("CINNAMON") {
        get("org.cinnamon.desktop.background", "picture-uri").map(|uri| file_path(&uri))
    } else if desktop.contains("MATE") {
        get("org.mate.background", "picture-filename").map(PathBuf::from)
    } else {
        None
    };
    if let Some(p) = own.filter(|p| p.is_file()) {
        return Some(p);
    }
    let dark = get("org.gnome.desktop.interface", "color-scheme").is_some_and(|s| s == "prefer-dark");
    let keys: &[&str] = if dark { &["picture-uri-dark", "picture-uri"] } else { &["picture-uri"] };
    keys.iter().filter_map(|k| get("org.gnome.desktop.background", k)).map(|uri| file_path(&uri)).find(|p| p.is_file())
}

/// XFCE keeps one for each screen and workspace, also for screens it only knew by number long ago (`monitor0`): those last.
#[cfg(all(unix, not(target_os = "macos")))]
fn xfce_picture() -> Option<PathBuf> {
    let out = std::process::Command::new("xfconf-query").args(["-c", "xfce4-desktop", "-l", "-v"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut all: Vec<(bool, &str)> = text
        .lines()
        .filter_map(|l| l.split_once(char::is_whitespace))
        .filter(|(key, _)| key.ends_with("/workspace0/last-image"))
        .map(|(key, path)| (key.contains("/monitorscreen/") || key.split('/').any(|p| p.strip_prefix("monitor").is_some_and(|n| n.parse::<u8>().is_ok())), path.trim()))
        .collect();
    all.sort_by_key(|(old, _)| *old);
    all.into_iter().map(|(_, p)| PathBuf::from(p)).find(|p| p.is_file())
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
    use super::{folder, is_kept_name, is_ours, is_usable_previous, kept_name};
    use std::path::Path;

    #[test]
    fn zima_pictures_are_never_taken_for_the_users_own() {
        assert!(is_ours(&folder().join("zima-1765000000000.jpg")));
        assert!(is_ours(&Path::new("/home/me/Pictures/Zima").join(kept_name(1765000000000))));
        assert!(!is_ours(Path::new("/home/me/Pictures/Zima/Restored wallpaper 1765000000000.jpg")));
        assert!(!is_ours(Path::new("/home/me/Pictures/holiday.jpg")));
        let dir = std::env::temp_dir().join(format!("zima-wall-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, usable) in [("holiday.jpg", true), ("TranscodedWallpaper", false)] {
            let p = dir.join(name);
            std::fs::write(&p, b"x").unwrap();
            assert_eq!(is_usable_previous(&p), usable, "{name}");
        }
        assert!(!is_usable_previous(&dir.join("gone.jpg")));
        let _ = std::fs::remove_dir_all(dir);
    }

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
