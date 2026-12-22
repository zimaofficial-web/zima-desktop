//! Zima's own volume pop-up (Windows, `volumePopup`): the volume keys change the volume through Zima and show a small
//! glass pill (`?window=volume`) instead of Windows' grey one, which only appears when Windows handles the key.
//!
//! The keys are plain global shortcuts (`win32::sentinel`), so they go back to Windows by themselves whenever Zima is
//! closed, crashes, or the setting is off. Volume changed without a key (some Bluetooth headphones) and the laptop's
//! brightness keys never reach an app: Windows still shows its own pop-up for those.
//!
//! The window costs a WebView2 renderer: made by the first key press, kept while it is used, closed after a while.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindow,
};

use crate::win32::audio;
use crate::win32::window_manager;

pub const LABEL: &str = "volume";
/// What Windows moves per key press.
const STEP: i32 = 2;
const SHOWN: Duration = Duration::from_millis(1800);
/// The page's fade (VolumePopup.tsx).
const FADE: Duration = Duration::from_millis(220);
/// A page that hasn't answered by now is broken: closed, and made again by the next key press.
const LOADING: Duration = Duration::from_secs(15);
const IDLE: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Mute,
}

enum Message {
    Key(Key),
    /// The page listens.
    Ready,
}

#[derive(Clone, serde::Serialize)]
struct Level {
    volume: u32,
    muted: bool,
}

static TX: OnceCell<Mutex<Sender<Message>>> = OnceCell::new();

fn tell(message: Message) {
    if let Some(tx) = TX.get() {
        let _ = tx.lock().send(message);
    }
}

/// Never blocks: called from the thread that owns the shortcuts.
pub fn key(key: Key) {
    tell(Message::Key(key));
}

/// The page registered its listeners.
#[tauri::command]
pub fn volume_popup_ready() {
    tell(Message::Ready);
}

pub fn start(app: AppHandle) {
    let (tx, rx) = mpsc::channel();
    if TX.set(Mutex::new(tx)).is_err() {
        return;
    }
    let _ = crate::resilient::spawn_supervised("zima-volume-popup", move || {
        #[derive(PartialEq)]
        enum Phase {
            Closed,
            Loading,
            Shown,
            Fading,
            Hidden,
        }
        let mut phase = Phase::Closed;
        let mut level = Level { volume: 0, muted: false };
        loop {
            let wait = match phase {
                Phase::Closed => Duration::from_secs(3600),
                Phase::Loading => LOADING,
                Phase::Shown => SHOWN,
                Phase::Fading => FADE,
                Phase::Hidden => IDLE,
            };
            match rx.recv_timeout(wait) {
                Ok(Message::Key(key)) => {
                    let Some(now) = change(key) else { continue };
                    level = now;
                    // Closed some other way: made again.
                    let Some(window) = app.get_webview_window(LABEL).filter(|_| phase != Phase::Closed) else {
                        phase = Phase::Loading;
                        let h = app.clone();
                        // Creating a window from another thread deadlocks on Windows: always from the main thread.
                        let _ = app.run_on_main_thread(move || build(&h));
                        continue;
                    };
                    if phase != Phase::Loading {
                        show(&app, &window, &level);
                        phase = Phase::Shown;
                    }
                }
                Ok(Message::Ready) => {
                    if let Some(window) = app.get_webview_window(LABEL) {
                        show(&app, &window, &level);
                        phase = Phase::Shown;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    let window = app.get_webview_window(LABEL);
                    phase = match phase {
                        Phase::Shown => {
                            let _ = app.emit_to(LABEL, "volume:hide", ());
                            Phase::Fading
                        }
                        Phase::Fading => {
                            window.iter().for_each(hide);
                            Phase::Hidden
                        }
                        _ => {
                            if let Some(w) = window {
                                let _ = w.destroy();
                            }
                            Phase::Closed
                        }
                    };
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

fn change(key: Key) -> Option<Level> {
    let changed = match key {
        Key::Up => audio::step(STEP),
        Key::Down => audio::step(-STEP),
        Key::Mute => audio::set_mute(None),
    };
    match changed {
        Ok(state) => Some(Level { volume: state.volume, muted: state.muted }),
        // The test machine has no sound card.
        #[cfg(debug_assertions)]
        Err(_) if std::env::var_os("ZIMA_PROBE_VOLUME").is_some() => Some(Level { volume: 60, muted: key == Key::Mute }),
        Err(err) => {
            eprintln!("[zima] volume key: {err}");
            None
        }
    }
}

fn build(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some() {
        return;
    }
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html?window=volume".into()))
        .title("Zima volume")
        .inner_size(window_manager::VOLUME_WIDTH, window_manager::VOLUME_HEIGHT)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focusable(false)
        .focused(false)
        .visible(false);
    if let Some(args) = window_manager::shared_browser_args(app) {
        builder = builder.additional_browser_args(&args);
    }
    match builder.build() {
        // Only something to look at: clicks go through to what is under it.
        Ok(window) => drop(window.set_ignore_cursor_events(true)),
        Err(err) => eprintln!("[zima] could not create the volume window: {err}"),
    }
}

fn show(app: &AppHandle, window: &WebviewWindow, level: &Level) {
    window_manager::place_volume(app, window);
    if let Ok(raw) = window.hwnd() {
        let hwnd = HWND(raw.0 as *mut core::ffi::c_void);
        // SAFETY: a window of this process; never activated, the user's app keeps the keyboard.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
    let _ = app.emit_to(LABEL, "volume:show", level);
}

fn hide(window: &WebviewWindow) {
    if let Ok(raw) = window.hwnd() {
        // SAFETY: a window of this process.
        unsafe {
            let _ = ShowWindow(HWND(raw.0 as *mut core::ffi::c_void), SW_HIDE);
        }
    }
}
