//! Zima's lock screen (Windows): a full-screen page Zima draws and fully controls (`?window=cover`): a big clock
//! (digital or analog), the date, a greeting, over the user's wallpaper.
//!
//! No app may draw on Windows' own lock screen or check the PIN. So with « Use as my lock screen » on, « Lock » (Zima
//! menu, search, Ctrl+Alt+L) or being away puts this page over every screen first, and Windows is locked for real (its PIN page)
//! as soon as anyone does anything: a key, a click, another window coming to the front, the page going away. `guard`
//! enforces that from here, whatever the page does, and when in doubt it locks. It reads the keys and buttons itself
//! and never waits for the page or the main thread: a page that loads slowly, or not at all, must not trap anyone.
//! Win+L goes straight to Windows.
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
            if locking::leave(&app) {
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
        locking::close_preview_on_touch(app);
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
fn build(app: &AppHandle, label: &str, monitor: &tauri::Monitor, lock: bool) -> Option<isize> {
    // The whole monitor (not just the work area), so the page hides the taskbar while it is up.
    // The builder takes logical pixels: raw physical ones made the window 125-150 % of a scaled screen, so the
    // clock sat off to the lower right.
    let scale = monitor.scale_factor();
    let size = monitor.size().to_logical::<f64>(scale);
    let pos = monitor.position().to_logical::<f64>(scale);
    let page = if lock { "index.html?window=cover&lock=1" } else { "index.html?window=cover" };
    // The smoke test's « dead » lock screen: a plain picture, with no code to notice a key.
    #[cfg(debug_assertions)]
    let page = if lock && std::env::var("ZIMA_PROBE_LOCK").is_ok_and(|v| v == "dead") { "wallpapers/01-silk-sapphire.webp" } else { page };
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
        Err(err) => {
            eprintln!("[zima] could not create the cover window: {err}");
            return None;
        }
    };
    crate::app_icon::apply_to(&window);
    let _ = window.set_focus();
    window.hwnd().ok().map(|h| h.0 as isize)
}

#[cfg(windows)]
mod locking {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use parking_lot::Mutex;
    use tauri::{AppHandle, Manager, WebviewWindow};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState};
    use windows::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow};
    use windows::core::PWSTR;

    use crate::AppState;
    use crate::win32::power::{self, PowerAction};

    const LABEL: &str = "cover-lock-";
    /// How long the pages may take to open. A slow PC needs seconds; after this Windows is locked without them.
    const OPEN: Duration = Duration::from_secs(8);
    /// Time for the open pages to take the focus.
    const SETTLE: Duration = Duration::from_millis(2000);
    const TICK: Duration = Duration::from_millis(100);

    static UP: AtomicBool = AtomicBool::new(false);
    static LEAVE: AtomicBool = AtomicBool::new(false);
    /// The lock pages' windows. Kept here because asking Tauri for a handle waits for the main thread.
    static WINDOWS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

    /// Which lock this is, and whether its pages are all open. A page that opens after its lock is over must go at once:
    /// it would sit on the desktop with nobody left to close it.
    static ROUND: AtomicU64 = AtomicU64::new(0);
    static READY: AtomicBool = AtomicBool::new(false);

    fn is_current(round: u64) -> bool {
        UP.load(Ordering::SeqCst) && ROUND.load(Ordering::SeqCst) == round
    }

    /// The key or click that opened the page (« Lock » in the menu, Enter in the search) is not somebody coming back.
    const OPENING: Duration = Duration::from_millis(700);

    /// Notices a key or mouse button going down, whichever window has the keyboard and whatever state it is in.
    struct Touch {
        down: [bool; 256],
        since: Instant,
    }

    impl Touch {
        fn new() -> Self {
            Touch { down: [false; 256], since: Instant::now() }
        }

        /// True once something new was pressed. A key held since before (or released late) doesn't count.
        fn pressed(&mut self) -> bool {
            let mut new = false;
            for key in 1..=254usize {
                // SAFETY: any virtual key code is accepted. High bit: down now. Low bit: pressed since the last call.
                let state = unsafe { GetAsyncKeyState(key as i32) } as u16;
                let down = state & 0x8000 != 0;
                new |= !self.down[key] && (down || state & 1 != 0);
                self.down[key] = down;
            }
            new && self.since.elapsed() > OPENING
        }
    }

    /// The preview closes by itself on a click; this is for a page that doesn't answer.
    pub fn close_preview_on_touch(app: AppHandle) {
        let _ = std::thread::Builder::new().name("zima-cover-preview".into()).spawn(move || {
            let mut touch = Touch::new();
            loop {
                std::thread::sleep(TICK);
                let touched = touch.pressed();
                let open = app.get_webview_window(super::PREVIEW);
                if open.is_none() && touch.since.elapsed() > OPEN {
                    return;
                }
                if let (true, Some(w)) = (touched, open) {
                    // Time for its own fade.
                    std::thread::sleep(Duration::from_millis(400));
                    let _ = w.destroy();
                    return;
                }
            }
        });
    }

    fn pages(app: &AppHandle) -> Vec<WebviewWindow> {
        let mut found: Vec<_> = app.webview_windows().into_iter().filter(|(label, _)| label.starts_with(LABEL)).collect();
        // In the order they were made: the primary monitor is last.
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found.into_iter().map(|(_, w)| w).collect()
    }

    /// The page was touched: lock Windows. False when no lock is on; a page left over from one is closed.
    pub fn leave(app: &AppHandle) -> bool {
        let up = UP.load(Ordering::SeqCst);
        if up {
            LEAVE.store(true, Ordering::SeqCst);
        } else {
            close_pages(app);
        }
        up
    }

    fn close_pages(app: &AppHandle) {
        for w in pages(app) {
            let _ = w.destroy();
        }
    }

    /// Zima's lock screen over every monitor, guarded until Windows is locked.
    pub fn lock(app: &AppHandle) -> Result<(), String> {
        if UP.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        LEAVE.store(false, Ordering::SeqCst);
        READY.store(false, Ordering::SeqCst);
        WINDOWS.lock().clear();
        let round = ROUND.fetch_add(1, Ordering::SeqCst) + 1;
        let h = app.clone();
        let asked = app.run_on_main_thread(move || {
            // The smoke test's slow PC: the pages open long after Windows had to be locked without them.
            #[cfg(debug_assertions)]
            if std::env::var("ZIMA_PROBE_LOCK").is_ok_and(|v| v == "slow") {
                std::thread::sleep(OPEN + Duration::from_secs(6));
            }
            let primary = h.primary_monitor().ok().flatten();
            let first = primary.as_ref().map(|m| *m.position());
            // The primary one last: it keeps the keyboard.
            let others = h.available_monitors().unwrap_or_default().into_iter().filter(|m| Some(*m.position()) != first);
            for (i, monitor) in others.chain(primary).enumerate() {
                if !is_current(round) {
                    return;
                }
                let label = format!("{LABEL}{i}");
                let built = super::build(&h, &label, &monitor, true);
                if !is_current(round) {
                    if let (Some(_), Some(w)) = (built, h.get_webview_window(&label)) {
                        let _ = w.destroy();
                    }
                    return;
                }
                WINDOWS.lock().extend(built);
            }
            READY.store(true, Ordering::SeqCst);
        });
        if asked.is_err() {
            UP.store(false, Ordering::SeqCst);
            return power::run(PowerAction::Lock);
        }
        let h = app.clone();
        let guarded = std::thread::Builder::new().name("zima-lock-guard".into()).spawn(move || guard(&h));
        if guarded.is_err() {
            UP.store(false, Ordering::SeqCst);
            close_pages(app);
            return power::run(PowerAction::Lock);
        }
        Ok(())
    }

    fn guard(app: &AppHandle) {
        let asked = Instant::now();
        let mut opened: Option<Instant> = None;
        let mut away = 0;
        let mut touch = Touch::new();
        loop {
            std::thread::sleep(TICK);
            // Touched, or locked another way (Win+L, the PC woke from sleep): the page has nothing left to do.
            if touch.pressed() || LEAVE.load(Ordering::SeqCst) || session_locked() {
                break;
            }
            if opened.is_none() && READY.load(Ordering::SeqCst) {
                opened = Some(Instant::now());
            }
            let Some(start) = opened else {
                if asked.elapsed() > OPEN {
                    break;
                }
                continue;
            };
            let windows = WINDOWS.lock().clone();
            // SAFETY: no arguments; a null window is handled.
            let front = unsafe { GetForegroundWindow() };
            let ours = windows.contains(&(front.0 as isize));
            // SAFETY: only asks whether the handle is still a window.
            let whole = windows.iter().all(|w| unsafe { IsWindow(Some(HWND(*w as *mut _))) }.as_bool());
            if start.elapsed() < SETTLE {
                if !ours && start.elapsed() > Duration::from_millis(600) {
                    if let Some(w) = pages(app).last() {
                        let _ = w.set_focus();
                    }
                }
                continue;
            }
            // Something else has the keyboard (Alt+Tab, the Windows key, the page never got it), or a page closed.
            away = if ours && whole { 0 } else { away + 1 };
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
        // First over, then closed: a page still opening sees that it is too late and closes itself.
        UP.store(false, Ordering::SeqCst);
        close_pages(app);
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
