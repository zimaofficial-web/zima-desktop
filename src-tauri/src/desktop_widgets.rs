//! Desktop widgets (Windows): a summon-over-the-screen board of draggable cards (clock, now playing,
//! weather) drawn by the interface (`?window=desk`). It reuses the dock's proven overlay machinery —
//! a transparent, click-through window that the page makes interactive only over each card
//! (`set_hit_regions`) — so clicks on the empty desktop always fall through. Topmost while shown, like
//! the dock and the mini player; turned on and off from Settings and the Zima menu. Off by default.
//!
//! Not offered on macOS and Linux (the overlay click-through layer is Windows-only).

use tauri::AppHandle;
#[cfg(windows)]
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "desk";

/// Show or hide the desktop-widgets board. Returns whether it is now on.
///
/// Async on purpose: creating a window from a synchronous IPC command deadlocks WebView2 on Windows.
#[tauri::command]
pub async fn desktop_widgets(app: AppHandle, on: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        if !on {
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.destroy();
            }
            return Ok(false);
        }
        if app.get_webview_window(LABEL).is_some() {
            return Ok(true);
        }
        let h = app.clone();
        app.run_on_main_thread(move || build(&h)).map_err(|e| e.to_string())?;
        Ok(true)
    }
    #[cfg(not(windows))]
    {
        let _ = (app, on);
        Ok(false)
    }
}

#[cfg(windows)]
fn build(app: &AppHandle) {
    let Some(monitor) = app.primary_monitor().ok().flatten() else {
        return;
    };
    // The board covers the monitor's work area (above the taskbar); the page places cards inside it.
    let work = monitor.work_area();
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?window=desk".into()))
        .title("Zima Widgets")
        .inner_size(work.size.width as f64, work.size.height as f64)
        .position(work.position.x as f64, work.position.y as f64)
        .decorations(false)
        .transparent(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(false)
        .visible(false);
    if let Some(args) = crate::win32::window_manager::shared_browser_args(app) {
        builder = builder.additional_browser_args(&args);
    }
    let window = match builder.build() {
        Ok(w) => w,
        Err(err) => return eprintln!("[zima] could not create the desktop-widgets window: {err}"),
    };
    crate::app_icon::apply_to(&window);
    // Click-through until the page reports its card rects; shown once the webview has painted
    // (mark_overlay_ready), so a cold WebView2 never flashes an opaque rectangle over the desktop.
    crate::win32::window_manager::prepare_overlay(&window);
}
