//! Zima's lock screen (Windows): a full-screen page Zima draws and fully controls (`?window=cover`): a big clock
//! (digital or analog), the date, a greeting, over the user's wallpaper.
//!
//! No app may draw on Windows' own lock screen or check the PIN. So with « Use as my lock screen » on, « Lock » (Zima
//! menu, search) or being away puts this page over every screen first, and Windows is locked for real (its PIN page)
//! as soon as anyone does anything: a key, a click, another window coming to the front, the page going away. `guard`
//! enforces that from here, whatever the page does, and when in doubt it locks. Win+L goes straight to Windows.
//!
//! `cover_screen(true)` is only the preview from Settings: it locks nothing and closes on a click.
//!
//! Not offered on macOS and Linux yet (built on the same Windows window machinery as the dock overlay).

use tauri::AppHandle;
#[cfg(windows)]
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

#[cfg(windows)]
const PREVIEW: &str = "cover";

/// Show (on) or leave (off) the page. Returns whether it is now up. Leaving the lock screen locks Windows.
///
/// Async on purpose: creating a window from a synchronous IPC command deadlocks WebView2 on Windows.
#[tauri::command]
pub async fn cover_screen(app: AppHandle, on: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        if !on {
            if locking::leave() {
                return Ok(true);
            }
            if let Some(w) = app.get_webview_window(PREVIEW) {
                let _ = w.destroy();
            }
            return Ok(false);
        }
        if let Some(w) = app.get_webview_window(PREVIEW) {
            let _ = w.set_focus();
            return Ok(true);
        }
        let h = app.clone();
        app.run_on_main_thread(move || {
            if let Some(monitor) = h.primary_monitor().ok().flatten() {
                build(&h, PREVIEW, &monitor, false);
            }
        })
        .map_err(|e| e.to_string())?;
        Ok(true)
    }
    #[cfg(not(windows))]
    {
        let _ = (app, on);
        Ok(false)
    }
}

#[cfg(windows)]
pub use locking::{lock, start_idle_watch};

#[cfg(windows)]
fn build(app: &AppHandle, label: &str, monitor: &tauri::Monitor, lock: bool) {
    // The whole monitor (not just the work area), so the page hides the taskbar while it is up.
    // The builder takes logical pixels: raw physical ones made the window 125-150 % of a scaled screen, so the
    // clock sat off to the lower right.
    let scale = monitor.scale_factor();
    let size = monitor.size().to_logical::<f64>(scale);
    let pos = monitor.position().to_logical::<f64>(scale);
    let page = if lock { "index.html?window=cover&lock=1" } else { "index.html?window=cover" };
    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title("Zima")
        .inner_size(size.width, size.height)
        .position(pos.x, pos.y)
        .decorations(false)
        // The lock screen hides the desktop from its first frame, before the page has drawn anything.
        .transparent(!lock)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .focused(true)
        .visible(true);
    if lock {
        builder = builder.background_color(tauri::window::Color(8, 12, 20, 255));
    }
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

#[cfg(windows)]
mod locking {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use tauri::{AppHandle, Manager, WebviewWindow};
    use windows::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState};
    use windows::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use windows::core::PWSTR;

    use crate::AppState;
    use crate::win32::power::{self, PowerAction};

    const LABEL: &str = "cover-lock-";
    /// Time for the windows to be created and take the focus.
    const SETTLE: Duration = Duration::from_millis(2000);
    const TICK: Duration = Duration::from_millis(100);

    static UP: AtomicBool = AtomicBool::new(false);
    static LEAVE: AtomicBool = AtomicBool::new(false);

    fn pages(app: &AppHandle) -> Vec<WebviewWindow> {
        let mut found: Vec<_> = app.webview_windows().into_iter().filter(|(label, _)| label.starts_with(LABEL)).collect();
        // In the order they were made: the primary monitor is last.
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found.into_iter().map(|(_, w)| w).collect()
    }

    /// The page was touched: lock Windows. False when it is not up.
    pub fn leave() -> bool {
        let up = UP.load(Ordering::SeqCst);
        if up {
            LEAVE.store(true, Ordering::SeqCst);
        }
        up
    }

    /// Zima's lock screen over every monitor, guarded until Windows is locked.
    pub fn lock(app: &AppHandle) -> Result<(), String> {
        if UP.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        LEAVE.store(false, Ordering::SeqCst);
        let h = app.clone();
        let asked = app.run_on_main_thread(move || {
            let primary = h.primary_monitor().ok().flatten();
            let first = primary.as_ref().map(|m| *m.position());
            // The primary one last: it keeps the keyboard.
            let others = h.available_monitors().unwrap_or_default().into_iter().filter(|m| Some(*m.position()) != first);
            for (i, monitor) in others.chain(primary).enumerate() {
                super::build(&h, &format!("{LABEL}{i}"), &monitor, true);
            }
        });
        if asked.is_err() {
            UP.store(false, Ordering::SeqCst);
            return power::run(PowerAction::Lock);
        }
        let h = app.clone();
        let guarded = std::thread::Builder::new().name("zima-lock-guard".into()).spawn(move || guard(&h));
        if guarded.is_err() {
            pages(app).iter().for_each(|w| drop(w.destroy()));
            UP.store(false, Ordering::SeqCst);
            return power::run(PowerAction::Lock);
        }
        Ok(())
    }

    fn guard(app: &AppHandle) {
        let start = Instant::now();
        let mut away = 0;
        let mut most = 0;
        loop {
            std::thread::sleep(TICK);
            // Locked another way (Win+L, the PC woke from sleep): the page has nothing left to do.
            if LEAVE.load(Ordering::SeqCst) || session_locked() {
                break;
            }
            let pages = pages(app);
            // SAFETY: no arguments; a null window is handled.
            let front = unsafe { GetForegroundWindow() };
            let ours = pages.iter().any(|w| w.hwnd().is_ok_and(|h| h.0 == front.0));
            most = most.max(pages.len());
            if start.elapsed() < SETTLE {
                if !ours && start.elapsed() > Duration::from_millis(600) {
                    if let Some(w) = pages.last() {
                        let _ = w.set_focus();
                    }
                }
                continue;
            }
            // Something else has the keyboard (Alt+Tab, the Windows key, the page never got it), or a page closed.
            away = if ours && pages.len() >= most { 0 } else { away + 1 };
            if away >= 3 {
                break;
            }
        }
        if !session_locked() {
            if let Err(err) = power::run(PowerAction::Lock) {
                crate::win32::exit_log(&format!("lock screen: Windows did not lock: {err}"));
            }
            // Keep the desktop hidden until Windows has taken over.
            let asked = Instant::now();
            while !session_locked() && asked.elapsed() < Duration::from_millis(2500) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        for w in pages(app) {
            let _ = w.destroy();
        }
        UP.store(false, Ordering::SeqCst);
    }

    /// Is Windows' own lock screen (or PIN page) up?
    pub fn session_locked() -> bool {
        const LOCKED: i32 = 0; // WTS_SESSIONSTATE_LOCK
        let mut data = PWSTR::null();
        let mut len = 0u32;
        // SAFETY: Windows allocates the buffer; it is read only when big enough for the struct, then freed.
        unsafe {
            if WTSQuerySessionInformationW(Some(WTS_CURRENT_SERVER_HANDLE), WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut data, &mut len).is_err() || data.is_null() {
                return false;
            }
            let locked = len as usize >= std::mem::size_of::<WTSINFOEXW>() && {
                let info = &*(data.0 as *const WTSINFOEXW);
                info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags == LOCKED
            };
            WTSFreeMemory(data.0.cast());
            locked
        }
    }

    /// A film, a call or a presentation keeps the screen awake: nobody touches the PC, but somebody is watching.
    fn screen_in_use() -> bool {
        const DISPLAY_REQUIRED: u32 = 2; // ES_DISPLAY_REQUIRED
        let mut state = 0u32;
        // SAFETY: the output buffer is a u32 and its size is passed with it.
        let asked = unsafe { CallNtPowerInformation(SystemExecutionState, None, 0, Some((&mut state as *mut u32).cast()), 4) };
        (asked.is_ok() && state & DISPLAY_REQUIRED != 0) || crate::win32::window_manager::d3d_fullscreen()
    }

    /// « When I'm away »: the lock screen after the chosen minutes without mouse or keyboard.
    pub fn start_idle_watch(app: AppHandle) {
        let _ = crate::resilient::spawn_supervised("zima-idle-lock", move || {
            // Once per absence: armed again when somebody is back.
            let mut armed = true;
            loop {
                std::thread::sleep(Duration::from_secs(3));
                let (minutes, wallpaper) = {
                    let state = app.state::<AppState>();
                    let s = state.settings.read();
                    (if s.cover_lock { s.cover_idle } else { 0 }, s.cover_lock && s.cover_background == "wallpaper")
                };
                if wallpaper {
                    crate::wallpaper::prepare_picture();
                }
                let idle = crate::win32::screen_time::idle_ms();
                if minutes == 0 || idle < minutes.saturating_mul(60_000) {
                    armed = true;
                } else if armed && !UP.load(Ordering::SeqCst) && !session_locked() && !screen_in_use() {
                    armed = false;
                    let _ = lock(&app);
                }
            }
        });
    }
}
