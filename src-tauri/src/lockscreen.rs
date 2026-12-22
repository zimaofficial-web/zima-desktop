//! The Windows lock screen in Zima's design. Windows keeps the lock screen itself (the clock, the sign-in, the PIN or
//! password check): no app may draw on it, and Zima doesn't try. What Windows lets an app choose is the picture, and
//! whether Windows adds its own tips and « fun facts » over it. So:
//! - `set_lock_screen`: a picture drawn by the interface (a Zima wallpaper design in the theme's colours, with the Zima
//!   mark) becomes the lock screen picture, through Windows' own API (`LockScreen.SetImageFileAsync`, which also shows
//!   it on the sign-in screen);
//! - `set_lock_screen_clean`: Windows' tips and fun facts off (the user's own values are kept and put back).
//! The user's own picture is copied aside the first time, and `restore_lock_screen` (Settings, or the uninstaller
//! through `zima --restore-taskbar`) puts it back. Other systems: nothing (the interface doesn't offer it there).

use std::path::PathBuf;

fn folder() -> PathBuf {
    crate::storage::db::data_dir().join("lockscreen")
}

/// Makes the JPEG in the request body the lock screen picture (raw bytes, like `set_wallpaper`).
#[tauri::command]
pub async fn set_lock_screen(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("expected the picture's bytes".into()) };
    if bytes.len() < 4 || bytes[..3] != [0xFF, 0xD8, 0xFF] {
        return Err("not a JPEG picture".into());
    }
    let bytes = bytes.clone();
    tauri::async_runtime::spawn_blocking(move || save_and_apply(&bytes)).await.map_err(|e| e.to_string())?
}

/// The lock screen picture back to the user's own (the one before Zima's). False when there was none to put back.
#[tauri::command]
pub async fn restore_lock_screen() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(restore).await.map_err(|e| e.to_string())?
}

/// Windows' tips, fun facts and Spotlight text over the lock screen: off (`on` = clean), or back as they were.
#[tauri::command]
pub async fn set_lock_screen_clean(on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || clean::set(on)).await.map_err(|e| e.to_string())?
}

/// One restore or change at a time (the picker and the settings sync can both ask for a restore).
static CHANGE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

fn save_and_apply(bytes: &[u8]) -> Result<(), String> {
    let _one = CHANGE.lock();
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    remember_original(&dir);
    // A new name each time, like the wallpaper: Windows may keep a cached picture for an unchanged path.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let path = dir.join(format!("zima-lock-{stamp}.jpg"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let result = winrt::set_image(&path);
    // Windows keeps its own copy: ours are not needed once it has it (and the previous ones never are).
    if let Ok(read) = std::fs::read_dir(&dir) {
        for item in read.flatten() {
            let p = item.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if name.starts_with("zima-lock-") && (p != path || result.is_ok()) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    result
}

/// The user's own picture, copied once (never one of Zima's: those are recognisable by the marker file).
fn remember_original(dir: &std::path::Path) {
    let marker = dir.join("original.txt");
    if marker.exists() {
        return;
    }
    let saved = winrt::current_image().and_then(|current| {
        let ext = current.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_ascii_lowercase();
        let copy = dir.join(format!("original.{ext}"));
        std::fs::copy(&current, &copy).ok().map(|_| copy)
    });
    // An empty marker: Zima looked, and there was no picture to keep (Windows Spotlight, or a fresh account).
    let _ = std::fs::write(marker, saved.map(|p| p.to_string_lossy().to_string()).unwrap_or_default());
}

/// The user's own picture back, or Windows' standard one when there was none to keep (Spotlight, or Zima's picture
/// left by an earlier install). Without it, « Your own » did nothing and Zima's picture stayed.
fn restore() -> Result<bool, String> {
    let _one = CHANGE.lock();
    let dir = folder();
    let marker = dir.join("original.txt");
    let saved = match std::fs::read_to_string(&marker) {
        Ok(saved) => saved,
        // No marker (an earlier version already dropped it): only act when Windows still names a picture of Zima's.
        Err(_) if winrt::shown_path().is_some_and(|p| p.starts_with(&dir)) => String::new(),
        Err(_) => return Ok(false),
    };
    let path = PathBuf::from(saved.trim());
    let restored = if path.is_file() {
        winrt::set_image(&path)?;
        true
    } else if let Some(standard) = standard_picture() {
        winrt::set_image(&standard)?;
        true
    } else {
        false
    };
    let _ = std::fs::remove_file(&marker);
    if path.is_file() {
        let _ = std::fs::remove_file(&path);
    }
    Ok(restored)
}

/// The lock screen picture Windows itself starts with.
fn standard_picture() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("SystemRoot")?).join("Web").join("Screen").join("img100.jpg");
    p.is_file().then_some(p)
}

/// Uninstall (`zima --restore-taskbar`): the user's picture and Windows' tips back, nothing of Zima left behind.
pub fn restore_after_zima() {
    let _ = restore();
    let _ = clean::set(false);
}

#[cfg(windows)]
mod winrt {
    use std::path::{Path, PathBuf};
    use windows::Storage::StorageFile;
    use windows::System::UserProfile::LockScreen;
    use windows::core::HSTRING;

    /// WinRT needs an initialised thread; the blocking pool's threads are not.
    fn on_mta<T>(work: impl FnOnce() -> T) -> T {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        let ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let out = work();
        if ok {
            unsafe { CoUninitialize() };
        }
        out
    }

    pub fn set_image(path: &Path) -> Result<(), String> {
        on_mta(|| {
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))
                .and_then(|op| op.join())
                .map_err(|e| format!("Windows couldn't open the picture: {e}"))?;
            LockScreen::SetImageFileAsync(&file)
                .and_then(|op| op.join())
                .map_err(|e| format!("Windows didn't accept the lock screen picture: {e}"))
        })
    }

    /// The path Windows names for the picture, even when that file is gone.
    pub fn shown_path() -> Option<PathBuf> {
        on_mta(|| {
            let uri = LockScreen::OriginalImageFile().ok()?;
            let raw = uri.RawUri().ok()?.to_string();
            super::uri_to_path(&raw)
        })
    }

    /// The picture Windows shows now, when it is a file (none for Spotlight's rotating pictures it can't name).
    pub fn current_image() -> Option<PathBuf> {
        shown_path().filter(|p| p.is_file())
    }
}

/// `file:///C:/Users/Me/Lock%20Screen.jpg` -> `C:\Users\Me\Lock Screen.jpg`. Only local files (no web or app URIs).
fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file:///")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(if bytes[i] == b'/' { std::path::MAIN_SEPARATOR as u8 } else { bytes[i] });
            i += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

#[cfg(not(windows))]
mod winrt {
    use std::path::{Path, PathBuf};
    pub fn set_image(_: &Path) -> Result<(), String> {
        Err("not available on this system".to_string())
    }
    pub fn shown_path() -> Option<PathBuf> {
        None
    }
    pub fn current_image() -> Option<PathBuf> {
        None
    }
}

/// HKCU\…\ContentDeliveryManager: the switches behind « Get fun facts, tips, tricks and more on your lock screen ».
mod clean {
    use std::path::PathBuf;

    pub const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
    pub const VALUES: [&str; 3] = ["RotatingLockScreenOverlayEnabled", "SubscribedContent-338387Enabled", "LockScreenToastEnabled"];

    fn saved_file() -> PathBuf {
        super::folder().join("tips.json")
    }

    pub fn set(on: bool) -> Result<(), String> {
        let file = saved_file();
        if on {
            // The user's own values, once, so turning it off (or uninstalling) puts exactly them back.
            if !file.exists() {
                let before: Vec<(String, Option<u32>)> = VALUES.iter().map(|v| (v.to_string(), reg::get(KEY, v))).collect();
                std::fs::create_dir_all(super::folder()).map_err(|e| e.to_string())?;
                std::fs::write(&file, serde_json::to_string(&before).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            }
            for v in VALUES.iter().take(2) {
                reg::set(KEY, v, Some(0))?;
            }
            Ok(())
        } else {
            let Ok(text) = std::fs::read_to_string(&file) else { return Ok(()) };
            let before: Vec<(String, Option<u32>)> = serde_json::from_str(&text).unwrap_or_default();
            for (name, value) in before {
                reg::set(KEY, &name, value)?;
            }
            let _ = std::fs::remove_file(file);
            Ok(())
        }
    }

    #[cfg(windows)]
    mod reg {
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
        use windows::core::HSTRING;

        pub fn get(key: &str, name: &str) -> Option<u32> {
            let mut value = 0u32;
            let mut size = 4u32;
            unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut value as *mut u32 as *mut _), Some(&mut size)) }
                .ok()
                .ok()
                .map(|_| value)
        }

        /// None removes the value (it wasn't there before Zima).
        pub fn set(key: &str, name: &str, value: Option<u32>) -> Result<(), String> {
            let (k, n) = (HSTRING::from(key), HSTRING::from(name));
            match value {
                Some(v) => unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &k, &n, REG_DWORD.0, Some(&v as *const u32 as *const _), 4) }.ok().map_err(|e| e.to_string()),
                None => {
                    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &k, &n) };
                    Ok(())
                }
            }
        }
    }

    #[cfg(not(windows))]
    mod reg {
        pub fn get(_: &str, _: &str) -> Option<u32> {
            None
        }
        pub fn set(_: &str, _: &str, _: Option<u32>) -> Result<(), String> {
            Err("not available on this system".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_file_uri_becomes_a_path() {
        let sep = std::path::MAIN_SEPARATOR;
        let p = super::uri_to_path("file:///C:/Users/Me/Lock%20Screen%C3%A9.jpg").unwrap();
        assert_eq!(p.to_string_lossy(), format!("C:{sep}Users{sep}Me{sep}Lock Screené.jpg"));
        assert!(super::uri_to_path("https://example.com/a.jpg").is_none());
        assert!(super::uri_to_path("file:///C:/bad%2").is_none());
    }

    #[test]
    fn only_the_tips_switches_are_touched() {
        assert_eq!(super::clean::KEY, r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager");
        assert!(super::clean::VALUES.iter().all(|v| v.contains("LockScreen") || v.starts_with("SubscribedContent-")));
    }
}
