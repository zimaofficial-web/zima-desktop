//! Zima cover screen (Windows): a full-screen screen Zima draws and fully controls (`?window=cover`) —
//! a big clock (digital or analog), the date, a greeting, over the theme's glass. It is a cover / standby
//! screen the user summons (search "lock", the Zima menu), NOT the Windows secure lock: Windows keeps its
//! own lock (Win+L, the PIN) underneath, which no app may draw on. Opaque, top-most and focused while up;
//! the page dismisses it (click / Esc) by calling `cover_screen(false)`.
//!
//! Not offered on macOS and Linux yet (built on the same Windows window machinery as the dock overlay).

use tauri::AppHandle;
#[cfg(windows)]
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "cover";

/// Show (on) or hide (off) the cover screen. Returns whether it is now up.
///
/// Async on purpose: creating a window from a synchronous IPC command deadlocks WebView2 on Windows.
#[tauri::command]
pub async fn cover_screen(app: AppHandle, on: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        if !on {
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.destroy();
            }
            return Ok(false);
        }
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.set_focus();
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
    // The whole monitor (not just the work area), so the cover hides the taskbar while it is up.
    // The builder takes logical pixels: raw physical ones made the window 125-150 % of a scaled screen, so the
    // clock sat off to the lower right.
    let scale = monitor.scale_factor();
    let size = monitor.size().to_logical::<f64>(scale);
    let pos = monitor.position().to_logical::<f64>(scale);
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?window=cover".into()))
        .title("Zima")
        .inner_size(size.width, size.height)
        .position(pos.x, pos.y)
        .decorations(false)
        .transparent(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .focused(true)
        .visible(true);
    if let Some(args) = crate::win32::window_manager::shared_browser_args(app) {
        builder = builder.additional_browser_args(&args);
    }
    let window = match builder.build() {
        Ok(w) => w,
        Err(err) => return eprintln!("[zima] could not create the cover window: {err}"),
    };
    crate::app_icon::apply_to(&window);
    let _ = window.set_focus();
}
