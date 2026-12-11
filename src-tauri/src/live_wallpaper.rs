//! The moving Zima wallpaper (Windows): a borderless window drawn by the interface (`?window=wallpaper`), placed in
//! the desktop's own layer, behind the icons, the way wallpaper apps do it. Explorer is asked to split its desktop
//! (message 0x052C to Progman); the window then becomes a child of that layer:
//! - Windows 11 24H2 and later: the icons (SHELLDLL_DefView) and the wallpaper layer (WorkerW) live inside Progman;
//!   ours goes inside Progman too, just below the icons;
//! - before: a top-level WorkerW follows the window that holds the icons; ours goes inside it.
//!
//! Off by default (Settings › Appearance). If Explorer restarts, the layer is gone: the window is put back on the
//! next start of Zima or the next time the setting is turned on. Not offered on macOS and Linux.

use tauri::AppHandle;
#[cfg(windows)]
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "wallpaper";

/// Starts or stops the moving wallpaper. Returns whether it is running.
#[tauri::command]
pub fn live_wallpaper(app: AppHandle, on: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        if !on {
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.destroy();
                // Explorer does not repaint the layer the window was drawn in by itself.
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    crate::wallpaper::repaint_desktop();
                });
            }
            return Ok(false);
        }
        if app.get_webview_window(LABEL).is_some() {
            return Ok(true);
        }
        let h = app.clone();
        // Creating a window from the IPC thread deadlocks on Windows: always from the main thread.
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
    let Some(monitor) = app.primary_monitor().ok().flatten() else { return };
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?window=wallpaper".into()))
        .title("Zima wallpaper")
        .decorations(false)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(false)
        .visible(false);
    let window = match builder.build() {
        Ok(w) => w,
        Err(err) => return eprintln!("[zima] could not create the wallpaper window: {err}"),
    };
    let Ok(hwnd) = window.hwnd() else { return };
    let (pos, size) = (monitor.position(), monitor.size());
    // The picture never takes the mouse (see `desktop::attach`).
    let _ = window.set_ignore_cursor_events(true);
    if desktop::attach(hwnd, pos.x, pos.y, size.width as i32, size.height as i32) {
        let _ = window.show();
    } else {
        let _ = window.destroy();
        let _ = app.emit("wallpaper:live-failed", ());
    }
}

#[cfg(windows)]
mod desktop {
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, FindWindowW, GWL_EXSTYLE, GWL_STYLE, GetSystemMetrics, GetWindowLongPtrW, LWA_ALPHA, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, SMTO_NORMAL, SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageTimeoutW, SetLayeredWindowAttributes, SetParent, SetWindowLongPtrW,
        SetWindowPos, WS_CAPTION, WS_CHILD, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
    };
    use windows::core::{BOOL, w};

    /// Puts `hwnd` behind the desktop icons, over the monitor at `x, y` (screen px). False when Explorer's desktop
    /// layer can't be found (Explorer not running, or a shell Zima doesn't know).
    pub fn attach(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) -> bool {
        unsafe {
            let Ok(progman) = FindWindowW(w!("Progman"), None) else { return false };
            // Ask Explorer for the layer between the picture and the icons (what wallpaper apps rely on).
            let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
            // A child window, never focused or listed.
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let style = (style & !(WS_POPUP.0 | WS_CAPTION.0 | WS_THICKFRAME.0)) | WS_CHILD.0;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
            // Click-through and disabled: every click, right-click, drag-select and double-click on the empty desktop
            // must reach Explorer's icon layer, never the picture (24H2's icon layer lets clicks on its transparent
            // parts fall through to whatever lies beneath, and that was us: the desktop stopped answering).
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0;
            let _ = EnableWindow(hwnd, false);
            // Child coordinates start at the virtual screen's corner (a monitor left of the main one is negative).
            let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (cx, cy) = (x - vx, y - vy);

            // Pick the method by the real Windows build, not by probing where SHELLDLL_DefView sits: on
            // Windows 10 the icons can still hang off Progman, and taking the 24H2 branch there dropped a
            // layered window *over* the desktop that ate every click — the user was locked out of their own
            // desktop. 24H2 is build 26100; only there does the icon layer live inside Progman.
            if crate::win32::os::version().build >= 26100 {
                if let Ok(icons) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) {
                    // Windows 11 24H2+: inside Progman, right below the icons; layered, so the desktop composes it.
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as isize);
                    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                    if SetParent(hwnd, Some(progman)).is_err() {
                        return false;
                    }
                    return SetWindowPos(hwnd, Some(icons), cx, cy, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW).is_ok();
                }
            }

            // Windows 10 and Windows 11 before 24H2: the top-level WorkerW that follows the window holding the
            // icons. Our window goes inside it, behind the icon layer, so clicks always reach the desktop. If no
            // such WorkerW is found we return false and the caller tears the window down — the picture simply does
            // not turn on, rather than ever blocking the desktop.
            unsafe extern "system" fn find(top: HWND, lparam: LPARAM) -> BOOL {
                unsafe {
                    if FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None).is_ok() {
                        if let Ok(worker) = FindWindowExW(None, Some(top), w!("WorkerW"), None) {
                            *(lparam.0 as *mut Option<HWND>) = Some(worker);
                            return BOOL(0);
                        }
                    }
                }
                BOOL(1)
            }
            let mut worker: Option<HWND> = None;
            let _ = EnumWindows(Some(find), LPARAM(&mut worker as *mut Option<HWND> as isize));
            let Some(worker) = worker else { return false };
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
            if SetParent(hwnd, Some(worker)).is_err() {
                return false;
            }
            SetWindowPos(hwnd, None, cx, cy, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW).is_ok()
        }
    }
}
