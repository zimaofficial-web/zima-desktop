//! Self-update from the download page (`latest.json` in zima-downloads, written by scripts/update-file.mjs). An installer
//! must be signed with the Tauri updater key for the very version announced (`requireSignedVersion`): an old installer
//! cannot be passed off as a new one.
//!
//! Installing is only on demand, from the button in Settings (`check_for_update`): a newer release is downloaded,
//! the native taskbar is restored (invariant 2), then the passive NSIS installer replaces the exe and relaunches
//! zima. A dev / cargo build (`debug_assertions`) never installs.
//!
//! Looking is automatic (`start_auto_check`): 3 minutes after start, then every 6 hours. A newer version is only
//! announced (a notification, the `update:available` event and Settings' version badge), never installed on its
//! own: Zima does not restart under someone's work.
//!
//! Only Windows replaces itself. On Linux and macOS a newer version is announced the same way, and the button opens
//! the download page (`newer_on_page`).

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::AppState;
use crate::win32::taskbar::{self, TaskbarMode};
use crate::win32::window_manager;

/// One check (and install) at a time: the loop and the Settings button share it.
static BUSY: AtomicBool = AtomicBool::new(false);

/// The newer version the automatic check found, for Settings' badge.
static AVAILABLE: parking_lot::Mutex<Option<String>> = parking_lot::Mutex::new(None);

const FIRST_LOOK: std::time::Duration = std::time::Duration::from_secs(180);
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

pub fn available() -> Option<String> {
    AVAILABLE.lock().clone()
}

/// Look for a newer release now and then; announce it once per version. Release builds only.
pub fn start_auto_check(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_LOOK).await;
        let mut failed: Option<String> = None;
        loop {
            if !BUSY.swap(true, Ordering::SeqCst) {
                let found = if cfg!(windows) {
                    match app.updater() {
                        Ok(updater) => updater.check().await.map(|u| u.map(|u| u.version)).map_err(|e| e.to_string()),
                        Err(err) => Err(err.to_string()),
                    }
                } else {
                    newer_on_page(&app).await
                };
                // A failed look is written down (once in a row): silent, a missing update file went unnoticed.
                let found = found.unwrap_or_else(|err| {
                    if failed.as_deref() != Some(err.as_str()) {
                        crate::win32::exit_log(&format!("update: could not look for a new version: {err}"));
                    }
                    failed = Some(err);
                    None
                });
                BUSY.store(false, Ordering::SeqCst);
                if let Some(version) = found {
                    let new = AVAILABLE.lock().replace(version.clone()).as_deref() != Some(version.as_str());
                    if new {
                        use tauri::Emitter;
                        let _ = app.emit("update:available", version.clone());
                        let lang = crate::i18n::Lang::parse(&app.state::<AppState>().settings.read().language);
                        let (title, body) = crate::i18n::update_available(lang, &version);
                        use tauri_plugin_notification::NotificationExt;
                        let _ = app.notification().builder().title(title).body(body).show();
                    }
                }
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
    });
}

/// The version on the download page, when it is newer than this one.
async fn newer_on_page(app: &AppHandle) -> Result<Option<String>, String> {
    #[derive(serde::Deserialize)]
    struct Latest {
        version: String,
    }
    let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).map_err(|e| e.to_string())?;
    let url = conf["plugins"]["updater"]["endpoints"][0].as_str().ok_or("no update address")?;
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
    let answer = client.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url().to_string())?;
    let latest: Latest = answer.json().await.map_err(|e| e.without_url().to_string())?;
    Ok(is_newer(&latest.version, &app.package_info().version.to_string()).then_some(latest.version))
}

/// « 1.1.14 » against « 1.1.13 », number by number. Anything that is not a plain version is never newer.
fn is_newer(offered: &str, current: &str) -> bool {
    let parts = |v: &str| -> Option<Vec<u64>> { v.trim().trim_start_matches('v').split('.').map(|n| n.parse().ok()).collect() };
    matches!((parts(offered), parts(current)), (Some(a), Some(b)) if a.len() == 3 && b.len() == 3 && a > b)
}

/// `None`: this is the latest version. `Some(version)`: on Windows, that release is downloading and installs on its own;
/// elsewhere, it is out and the page opens the download page.
pub async fn check(app: &AppHandle) -> Result<Option<String>, String> {
    if cfg!(not(windows)) {
        return newer_on_page(app).await;
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("an update check is already running".into());
    }
    let found = match app.updater() {
        Ok(updater) => updater.check().await.map_err(|e| e.to_string()),
        Err(err) => Err(err.to_string()),
    };
    let update = match found {
        Ok(Some(update)) if !cfg!(debug_assertions) => update,
        other => {
            BUSY.store(false, Ordering::SeqCst);
            return other.map(|u| u.map(|u| u.version));
        }
    };
    let version = update.version.clone();
    crate::win32::exit_log(&format!("update: installing {version}"));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = install(&app, update).await {
            crate::win32::exit_log(&format!("update install failed: {err}"));
        }
        BUSY.store(false, Ordering::SeqCst);
    });
    Ok(Some(version))
}

async fn install(app: &AppHandle, update: Update) -> tauri_plugin_updater::Result<()> {
    let result = update.download_and_install(|_, _| {}, || crate::win32::taskbar::restore_for_exit()).await;
    if result.is_err() && taskbar::quitting() {
        // The installer never took over (an antivirus blocked it, the download was refused...) and Zima keeps
        // running: hand the taskbar back to the user's mode instead of leaving Windows' bar out next to the dock,
        // unable to hide it again until the next start (#13).
        taskbar::cancel_quit();
        let mode = app.state::<AppState>().settings.read().taskbar_mode.clone();
        taskbar::apply(TaskbarMode::parse(&mode));
        window_manager::layout_windows(app);
    }
    result
}

/// The real updater against a local update server, with files made by scripts/update-file.mjs's rules.
#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::process::Command;

    use tauri_plugin_updater::UpdaterExt;

    /// Answers `/latest.json` and `/setup.exe` until the test ends.
    fn serve(json: String, installer: Vec<u8>, listener: std::net::TcpListener) {
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let body = if buf[..n].starts_with(b"GET /latest.json") { json.as_bytes() } else { &installer[..] };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(body);
            }
        });
    }

    fn signer(args: &[&str]) {
        let cli = concat!(env!("CARGO_MANIFEST_DIR"), "/../node_modules/@tauri-apps/cli/tauri.js");
        let out = Command::new("node").arg(cli).arg("signer").args(args).output().expect("node");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    /// What an installed Zima 1.1.13 does with this offer: `Ok(None)` nothing newer, `Ok(Some(version))` downloaded and
    /// its signature accepted, `Err` refused.
    fn offer(announced: &str, signed_as: Option<&str>, tamper: bool, platforms: bool) -> Result<Option<String>, String> {
        let dir = std::env::temp_dir().join(format!("zima-updater-{}-{announced}-{signed_as:?}-{tamper}-{platforms}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let (key, setup) = (path("key"), path("setup.exe"));
        signer(&["generate", "--ci", "-f", "-p", "pw", "-w", &key]);
        let mut installer = b"a new Zima".to_vec();
        std::fs::write(&setup, &installer).unwrap();
        let mut args = vec!["sign", "-f", &key, "-p", "pw"];
        if let Some(v) = signed_as {
            args.extend(["--app-version", v]);
        }
        args.push(&setup);
        signer(&args);
        let signature = std::fs::read_to_string(path("setup.exe.sig")).unwrap();
        let pubkey = std::fs::read_to_string(path("key.pub")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        if tamper {
            installer.push(b'!');
        }

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let offers = if platforms {
            serde_json::json!({ "windows-x86_64": { "signature": signature.trim(), "url": format!("{base}/setup.exe") } })
        } else {
            serde_json::json!({})
        };
        serve(serde_json::json!({ "version": announced, "notes": "", "platforms": offers }).to_string(), installer, listener);

        // Zima's own updater settings, with only the key and the address swapped for the test's.
        let real: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let mut updater = real["plugins"]["updater"].clone();
        updater["pubkey"] = pubkey.trim().into();
        updater["endpoints"] = serde_json::json!([format!("{base}/latest.json")]);
        updater["dangerousInsecureTransportProtocol"] = true.into();
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().plugins.0.insert("updater".into(), updater);
        context.package_info_mut().version = "1.1.13".parse().unwrap();
        let app = tauri::test::mock_builder().plugin(tauri_plugin_updater::Builder::new().build()).build(context).unwrap();
        tauri::async_runtime::block_on(async {
            let updater = app.updater_builder().target("windows-x86_64").no_proxy().build().map_err(|e| e.to_string())?;
            let Some(update) = updater.check().await.map_err(|e| e.to_string())? else { return Ok(None) };
            update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
            Ok(Some(update.version))
        })
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(super::is_newer("1.1.14", "1.1.9"));
        assert!(super::is_newer("v2.0.0", "1.9.9"));
        assert!(!super::is_newer("1.1.14", "1.1.14"));
        assert!(!super::is_newer("1.1.13", "1.1.14"));
        assert!(!super::is_newer("soon", "1.1.14"));
        assert!(!super::is_newer("1.2", "1.1.14"));
    }

    #[test]
    fn a_signed_newer_version_is_accepted() {
        assert_eq!(offer("1.1.14", Some("1.1.14"), false, true), Ok(Some("1.1.14".into())));
    }

    #[test]
    fn the_same_or_an_older_version_is_not_an_update() {
        assert_eq!(offer("1.1.13", None, false, false), Ok(None));
        assert_eq!(offer("1.1.12", Some("1.1.12"), false, true), Ok(None));
    }

    #[test]
    fn a_wrong_file_is_refused() {
        // An old installer announced as a new version, one signed without a version, one changed after signing.
        assert!(offer("1.1.14", Some("1.1.2"), false, true).unwrap_err().contains("1.1.2"));
        assert!(offer("1.1.14", None, false, true).is_err());
        assert!(offer("1.1.14", Some("1.1.14"), true, true).is_err());
    }
}
