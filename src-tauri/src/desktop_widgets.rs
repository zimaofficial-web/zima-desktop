//! Desktop widgets (Windows, and Linux under X11): a board of draggable cards (clock, calendar, photos, music, weather…)
//! drawn by the interface (`?window=desk`). It reuses the dock's proven overlay machinery —
//! a transparent, click-through window that the page makes interactive only over each card
//! (`set_hit_regions`) — so clicks on the empty desktop always fall through. It lies on the desktop,
//! behind the windows, or above them all when `desk_on_top` is set; turned on and off from Settings and the Zima menu. Off by default.
//!
//! Not offered on macOS, nor on Wayland.

use tauri::AppHandle;
#[cfg(any(windows, target_os = "linux"))]
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "desk";

/// `desk_on_top`, read when the board is shown.
#[cfg(windows)]
static ON_TOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Puts the board where it belongs among the windows: above them all, or right above the desktop. `HWND_BOTTOM` would
/// put it under the desktop's own window, where nobody sees it. « Show desktop » raises that window over the board and
/// lowers it again, so the watcher calls this whenever another window comes to the front.
#[cfg(windows)]
pub fn place(board: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SetWindowPos, WS_EX_TOPMOST,
    };
    let topmost = |w| unsafe { GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 };
    let after = if ON_TOP.load(std::sync::atomic::Ordering::SeqCst) {
        HWND_TOPMOST
    } else if topmost(board) {
        HWND_NOTOPMOST // it was above them all until now; the next reminder brings it down to the desktop
    } else {
        let Some(desktop) = crate::desktop_icons::desktop_window() else { return };
        match unsafe { GetWindow(desktop, GW_HWNDPREV) } {
            Ok(above) if above == board => return,
            // Behind a window that is always on top, the board would become one too.
            Ok(above) if !topmost(above) => above,
            _ => HWND_TOP,
        }
    };
    let _ = unsafe { SetWindowPos(board, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
}

/// The watcher's reminder: the board over the whole free part of the main screen, and, when it lies on the desktop, back
/// right above it.
#[cfg(windows)]
pub fn keep_on_desktop(app: &AppHandle) {
    let Some(Ok(raw)) = app.get_webview_window(LABEL).filter(|w| w.is_visible().unwrap_or(false)).map(|w| w.hwnd()) else { return };
    let board = windows::Win32::Foundation::HWND(raw.0);
    fit(app, board);
    if !ON_TOP.load(std::sync::atomic::Ordering::SeqCst) {
        place(board);
    }
}

/// Another resolution, scale or main screen, or a bar that now keeps space for itself: the board takes the new size, and
/// its page brings every card back inside. It kept its first size before, with cards off the screen or under a bar.
#[cfg(windows)]
fn fit(app: &AppHandle, board: windows::Win32::Foundation::HWND) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};
    let Some(monitor) = app.primary_monitor().ok().flatten() else { return };
    let work = monitor.work_area();
    let want = (work.position.x, work.position.y, work.size.width as i32, work.size.height as i32);
    let mut now = RECT::default();
    let read = unsafe { GetWindowRect(board, &mut now) }.is_ok();
    if !read || want.2 <= 0 || want.3 <= 0 || (now.left, now.top, now.right - now.left, now.bottom - now.top) == want {
        return;
    }
    let _ = unsafe { SetWindowPos(board, None, want.0, want.1, want.2, want.3, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
}

/// Show or hide the desktop-widgets board, above the windows (`top`) or behind them. Returns whether it is now on.
///
/// Async on purpose: creating a window from a synchronous IPC command deadlocks WebView2 on Windows.
#[tauri::command]
pub async fn desktop_widgets(app: AppHandle, on: bool, top: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        ON_TOP.store(top, std::sync::atomic::Ordering::SeqCst);
        if !on {
            // The page is destroyed, not closed: it can't say itself that its sound bars are gone.
            crate::spectrum::music_spectrum(app.clone(), false);
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.destroy();
            }
            // No cards any more: the desktop icons that made room for them go back.
            let _ = tauri::async_runtime::spawn_blocking(crate::desktop_room::all_back).await;
            return Ok(false);
        }
        crate::desktop_room::board_shown();
        if let Some(w) = app.get_webview_window(LABEL) {
            app.run_on_main_thread(move || crate::win32::window_manager::show_no_activate(&w)).map_err(|e| e.to_string())?;
            return Ok(true);
        }
        let h = app.clone();
        app.run_on_main_thread(move || build(&h)).map_err(|e| e.to_string())?;
        Ok(true)
    }
    #[cfg(target_os = "linux")]
    {
        let on = on && crate::win32::aside::available();
        let h = app.clone();
        app.run_on_main_thread(move || match h.get_webview_window(LABEL) {
            Some(w) if !on => {
                crate::spectrum::music_spectrum(h.clone(), false);
                let _ = w.destroy();
            }
            Some(w) => stack(&w, top),
            None if on => build_linux(&h, top),
            None => {}
        })
        .map_err(|e| e.to_string())?;
        Ok(on)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (app, on, top);
        Ok(false)
    }
}

/// Whether this system can have cards on its desktop, and turn the windows aside on a click on the wallpaper. On Linux
/// that takes an X11 session with the desktop's effects on: Wayland lets no program place itself among the windows.
#[tauri::command]
pub async fn desk_available() -> bool {
    #[cfg(target_os = "linux")]
    return crate::win32::aside::available();
    #[cfg(not(target_os = "linux"))]
    cfg!(windows)
}

/// Above every window, or on the desktop behind them all.
#[cfg(target_os = "linux")]
fn stack(board: &tauri::WebviewWindow, top: bool) {
    let _ = board.set_always_on_bottom(!top);
    let _ = board.set_always_on_top(top);
}

#[cfg(target_os = "linux")]
fn build_linux(app: &AppHandle, top: bool) {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?window=desk".into()))
        .title("Zima Widgets")
        .decorations(false)
        .transparent(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .shadow(false)
        .focused(false)
        .visible(false)
        .build();
    match window {
        Ok(w) => {
            crate::app_icon::apply_to(&w);
            stack(&w, top);
        }
        Err(err) => eprintln!("[zima] could not create the desktop-widgets window: {err}"),
    }
}

/// The page has painted: shown over the free part of the main screen, click-through but for its cards.
#[cfg(target_os = "linux")]
pub fn show_linux(app: &AppHandle) {
    let Some(board) = app.get_webview_window(LABEL) else { return };
    fit_linux(app);
    let _ = board.show();
    let _ = board.set_ignore_cursor_events(true);
    fit_linux(app);
}

/// Another resolution or main screen, or a panel that now keeps space: the board takes the new size.
#[cfg(target_os = "linux")]
pub fn fit_linux(app: &AppHandle) {
    let (Some(board), Some(monitor)) = (app.get_webview_window(LABEL), app.primary_monitor().ok().flatten()) else { return };
    let work = monitor.work_area();
    if board.outer_position().ok() != Some(work.position) || board.outer_size().ok() != Some(work.size) {
        let _ = board.set_size(work.size);
        let _ = board.set_position(work.position);
    }
}

#[cfg(windows)]
fn build(app: &AppHandle) {
    let Some(monitor) = app.primary_monitor().ok().flatten() else {
        return;
    };
    // The board covers the monitor's work area (above the taskbar); the page places cards inside it.
    // Logical pixels, as the builder expects: physical ones made the board larger than a scaled screen, and the cards
    // on its right landed off the visible part.
    let work = monitor.work_area();
    let scale = monitor.scale_factor();
    let size = work.size.to_logical::<f64>(scale);
    let pos = work.position.to_logical::<f64>(scale);
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?window=desk".into()))
        .title("Zima Widgets")
        .inner_size(size.width, size.height)
        .position(pos.x, pos.y)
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
