//! macOS and Linux counterpart of `win32/`: the same module tree and API, so the rest of the backend
//! compiles unchanged (`lib.rs` mounts this folder as `win32` on those systems). Each module starts as a
//! stand-in that does nothing; real macOS / Linux code replaces them one by one.
#![allow(dead_code)]

pub mod app_search;
pub mod appbar;
pub mod apps_enum;
#[cfg(target_os = "linux")]
pub mod aside;
pub mod audio;
pub mod bluetooth;
pub mod brightness;
pub mod clipboard;
pub mod desktops;
pub mod dpapi;
pub mod genie;
pub mod genie_funnel;
pub mod guardian;
pub mod linux_proc;
pub mod liner;
pub mod media_smtc;
pub mod memory;
pub mod microphone;
pub mod os;
pub mod power;
pub mod recent;
pub mod screen_time;
pub mod sentinel;
pub mod taskbar;
pub mod tasks;
pub mod telemetry;
pub mod tray_icons;
pub mod uninstall;
pub mod usb;
pub mod wifi;
pub mod win_key;
pub mod window_manager;
pub mod window_previews;
#[cfg(target_os = "linux")]
pub mod x11_windows;

use std::path::PathBuf;

/// The error every not-yet-available feature returns.
pub fn unsupported<E: From<&'static str>>() -> E {
    E::from("not available on this system yet")
}

/// Screen rectangle in physical pixels, laid out like the Win32 `RECT`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Zima's data folder: `~/Library/Application Support/zima` on macOS, `$XDG_DATA_HOME/zima`
/// (else `~/.local/share/zima`) on Linux.
pub fn data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    if cfg!(target_os = "macos") {
        return home.join("Library/Application Support/zima");
    }
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("zima")
}

/// Holds the lock file for the lifetime of the process.
pub struct SingleInstanceGuard(#[allow(dead_code)] std::fs::File);

/// One Zima per user: an exclusive lock on `<data dir>/instance.lock`. `None` when another instance holds it.
pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("instance.lock")).ok()?;
    match file.try_lock() {
        Ok(()) => Some(SingleInstanceGuard(file)),
        Err(_) => None,
    }
}

/// Why Zima is exiting, appended to `<data dir>/exit.log` (local only, capped at 64 KB).
pub fn exit_log(reason: &str) {
    use std::io::Write;
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("exit.log");
    if std::fs::metadata(&path).map(|m| m.len() > 64 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} pid={} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), std::process::id(), reason.replace(|c: char| c.is_control(), " "));
    }
}

pub fn install_crash_guards() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        exit_log(&format!("panic on thread {}: {info}", thread.name().unwrap_or("?")));
        previous(info);
    }));
}

static EXIT_WATCHDOG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// If the webview teardown stalls on quit, end the process after 3 s.
pub fn arm_exit_watchdog() {
    use std::sync::atomic::Ordering;
    if EXIT_WATCHDOG.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("zima-exit-watchdog".into()).spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(3));
        std::process::exit(0);
    });
}

/// Start Zima at login: a LaunchAgent on macOS, an XDG autostart entry on Linux.
pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("no home folder")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (path, content) = if cfg!(target_os = "macos") {
        (
            home.join("Library/LaunchAgents/com.zima.desktop.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n  <key>Label</key><string>com.zima.desktop</string>\n  <key>ProgramArguments</key><array><string>{}</string></array>\n  <key>RunAtLoad</key><true/>\n</dict></plist>\n",
                exe.display()
            ),
        )
    } else {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
        (
            config.join("autostart/zima.desktop"),
            format!("[Desktop Entry]\nType=Application\nName=Zima\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n", exe.display()),
        )
    };
    if enabled {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, content).map_err(|e| e.to_string())
    } else {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

/// UTF-16, NUL-terminated.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Decode a NUL-terminated (or full) UTF-16 buffer.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Stand-ins for the Win32 handle types that appear in the shared API.
#[allow(clippy::upper_case_acronyms)]
pub type HWND = isize;
#[allow(clippy::upper_case_acronyms)]
pub type HANDLE = isize;
#[allow(non_camel_case_types)]
pub type SHOW_WINDOW_CMD = i32;

/// The user's full name ("Ayoub A") when the system has one, else the login name.
pub fn user_display_name() -> String {
    let login = std::env::var("USER").unwrap_or_default();
    let full = if cfg!(target_os = "macos") {
        std::process::Command::new("id").arg("-F").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    } else {
        // GECOS field of /etc/passwd: "Full Name,room,phone,...".
        std::fs::read_to_string("/etc/passwd").ok().and_then(|p| {
            p.lines()
                .find(|l| l.split(':').next() == Some(login.as_str()))
                .and_then(|l| l.split(':').nth(4))
                .map(|g| g.split(',').next().unwrap_or("").trim().to_string())
        })
    };
    full.filter(|f| !f.is_empty()).unwrap_or(login)
}
