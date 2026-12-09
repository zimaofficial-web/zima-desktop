//! Silent self-update from GitHub Releases (`latest.json`, signed with the Tauri updater key).
//!
//! Installing is only on demand, from the button in Settings (`check_for_update`): a newer release is downloaded,
//! the native taskbar is restored (invariant 2), then the passive NSIS installer replaces the exe and relaunches
//! zima. A dev / cargo build (`debug_assertions`) never installs.
//!
//! Looking is automatic (`start_auto_check`): 3 minutes after start, then every 6 hours. A newer version is only
//! announced (a notification, the `update:available` event and Settings' version badge), never installed on its
//! own: Zima does not restart under someone's work.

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
        loop {
            if !BUSY.swap(true, Ordering::SeqCst) {
                let found = match app.updater() {
                    Ok(updater) => updater.check().await.ok().flatten().map(|u| u.version),
                    Err(_) => None,
                };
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

/// `None`: this is the latest version. `Some(version)`: that release is downloading and installs on its own.
pub async fn check(app: &AppHandle) -> Result<Option<String>, String> {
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
