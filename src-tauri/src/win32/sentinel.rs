//! Hidden top-level "sentinel" window running its own message loop.
//!
//! It owns everything that must react even when the webviews are wedged:
//! * global emergency hotkey Ctrl+Alt+Shift+R (RegisterHotKey)
//! * WM_QUERYENDSESSION / WM_ENDSESSION (logoff / shutdown) -> restore taskbar
//! * "TaskbarCreated" broadcast (Explorer restart) -> re-apply taskbar mode
//! * EVENT_SYSTEM_FOREGROUND WinEvent hook -> last external foreground window
//! * opt-in Alt+Space search hotkey (`searchHotkey`), registered and released on this thread
//! * Ctrl+Alt+L, Zima's lock screen (`coverLock`)
//! * the work-area appbars of « Réserver l'espace » (appbar.rs), which need a thread that pumps messages

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU32, Ordering};

use once_cell::sync::OnceCell;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayoutList, HKL, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, ToUnicodeEx, UnregisterHotKey, VK_SPACE,
    HOT_KEY_MODIFIERS, VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, GetClassNameW, GetMessageW,
    MSG, RegisterClassW, RegisterWindowMessageW, TranslateMessage, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_ENDSESSION, WM_HOTKEY, WM_QUERYENDSESSION, WNDCLASSW,
    WM_CLOSE, WS_EX_TOOLWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT, WS_POPUP, LWA_ALPHA,
    SetLayeredWindowAttributes, ShowWindow, SW_SHOWNOACTIVATE, DestroyWindow, PostThreadMessageW, WM_QUIT, WM_DEVICECHANGE,
    DEVICE_NOTIFY_WINDOW_HANDLE, PBT_POWERSETTINGCHANGE, WM_POWERBROADCAST, PostMessageW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_APP,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification, UnregisterPowerSettingNotification};

use super::brightness;

/// `dbt.h`: a device (here a volume, broadcast to every top-level window) arrived / was removed.
const DBT_DEVICEARRIVAL: u32 = 0x8000;
const DBT_DEVICEREMOVECOMPLETE: u32 = 0x8004;
use windows::core::w;

use super::taskbar;

pub const HOTKEY_RESTORE_ID: i32 = 0x4C42; // "LB"
pub const HOTKEY_SEARCH_ID: i32 = 0x4C53; // "LS"
pub const HOTKEY_REPORT_ID: i32 = 0x4C52; // "LR"
/// Apply the wanted appbars (`appbar::sync`) on this thread.
const WM_APP_APPBARS: u32 = WM_APP + 0x30;
/// Register (wParam 1) or release (0) Alt+Space on this thread: a hotkey belongs to the thread of its window.
const WM_APP_SEARCH_HOTKEY: u32 = WM_APP + 0x32;
/// The same for the volume keys.
const WM_APP_VOLUME_KEYS: u32 = WM_APP + 0x34;
/// The same for Ctrl+Alt+L.
const WM_APP_LOCK_HOTKEY: u32 = WM_APP + 0x35;
const HOTKEY_LOCK_ID: i32 = 0x4C4B; // "LK"
const HOTKEY_VOLUME_UP_ID: i32 = 0x4C56; // "LV"
const HOTKEY_VOLUME_DOWN_ID: i32 = 0x4C57;
const HOTKEY_MUTE_ID: i32 = 0x4C58;

#[derive(Debug, Clone, Copy)]
pub enum SentinelEvent {
    EmergencyRestore,
    SessionEnding,
    /// WM_CLOSE (e.g. a graceful `taskkill`): restore and quit the whole app.
    CloseRequested,
    TaskbarRecreated,
    /// A volume arrived or left (WM_DEVICECHANGE): the USB widget re-lists its drives.
    DevicesChanged,
    /// The laptop panel's brightness changed outside Zima (Fn keys, Windows' slider), in percent.
    BrightnessChanged(u32),
    ForegroundChanged(isize),
    /// Alt+Space (`searchHotkey`): open Zima search.
    SearchHotkey,
    /// Ctrl+Alt+L (`coverLock`): Zima's lock screen.
    LockHotkey,
    /// Ctrl+Alt+Shift+B: snapshot Zima's state, then open the bug report.
    BugReportHotkey,
}

type Callback = Box<dyn Fn(SentinelEvent) + Send + Sync>;

static CALLBACK: OnceCell<Callback> = OnceCell::new();
static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
static LAST_EXTERNAL_FOREGROUND: AtomicIsize = AtomicIsize::new(0);
/// Sentinel thread id (0 = not running), for `stop`.
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// The sentinel window (0 = not running yet), for messages from other threads.
static HWND_SENTINEL: AtomicIsize = AtomicIsize::new(0);
/// `searchHotkey` as last set, applied by the sentinel once it runs.
static SEARCH_WANTED: AtomicBool = AtomicBool::new(false);
/// `volumePopup`: the volume keys are wanted.
static VOLUME_WANTED: AtomicBool = AtomicBool::new(false);
/// 0 off, 1 registered, 2 another program holds Alt+Space (PowerToys Run, a launcher).
static SEARCH_STATE: AtomicU8 = AtomicU8::new(0);

/// `coverLock`: Ctrl+Alt+L is wanted, and its state (as `SEARCH_STATE`; 2 also when a keyboard types a letter with it).
static LOCK_WANTED: AtomicBool = AtomicBool::new(false);
static LOCK_STATE: AtomicU8 = AtomicU8::new(0);

/// Let the sentinel thread apply the wanted appbars (no-op until it runs; it syncs once at start).
pub fn post_appbar_sync() {
    let hwnd = HWND_SENTINEL.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut core::ffi::c_void)), WM_APP_APPBARS, WPARAM(0), LPARAM(0));
        }
    }
}

/// Register or release Alt+Space now (waits up to a second for the sentinel thread). See `search_hotkey_status`.
pub fn set_search_hotkey(on: bool) {
    SEARCH_WANTED.store(on, Ordering::SeqCst);
    let hwnd = HWND_SENTINEL.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            let _ = SendMessageTimeoutW(HWND(hwnd as *mut core::ffi::c_void), WM_APP_SEARCH_HOTKEY, WPARAM(on as usize), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
        }
    }
}

/// Register or release Ctrl+Alt+L now (waits up to a second for the sentinel thread). See `lock_hotkey_status`.
pub fn set_lock_hotkey(on: bool) {
    LOCK_WANTED.store(on, Ordering::SeqCst);
    let hwnd = HWND_SENTINEL.load(Ordering::SeqCst);
    if hwnd != 0 {
        // SAFETY: sent to our own window; a stale handle only makes the call fail.
        unsafe {
            let _ = SendMessageTimeoutW(HWND(hwnd as *mut core::ffi::c_void), WM_APP_LOCK_HOTKEY, WPARAM(on as usize), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
        }
    }
}

/// Take the volume keys (`volumePopup`), or hand them back to Windows.
pub fn set_volume_keys(on: bool) {
    VOLUME_WANTED.store(on, Ordering::SeqCst);
    let hwnd = HWND_SENTINEL.load(Ordering::SeqCst);
    if hwnd != 0 {
        // SAFETY: posted to our own window; a stale handle only makes the call fail.
        let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut core::ffi::c_void)), WM_APP_VOLUME_KEYS, WPARAM(on as usize), LPARAM(0)) };
    }
}

/// Sentinel thread. All three or none: with one held by another program, Windows' pop-up would mix with Zima's. Holding a
/// key repeats, as in Windows, except for mute.
fn apply_volume_keys(hwnd: HWND, on: bool) {
    let keys = [
        (HOTKEY_VOLUME_UP_ID, HOT_KEY_MODIFIERS(0), VK_VOLUME_UP),
        (HOTKEY_VOLUME_DOWN_ID, HOT_KEY_MODIFIERS(0), VK_VOLUME_DOWN),
        (HOTKEY_MUTE_ID, MOD_NOREPEAT, VK_VOLUME_MUTE),
    ];
    let release = || {
        for (id, _, _) in keys {
            // SAFETY: our own window; fails harmlessly when not registered.
            let _ = unsafe { UnregisterHotKey(Some(hwnd), id) };
        }
    };
    release();
    // SAFETY: as above.
    if on && !keys.iter().all(|&(id, mods, key)| unsafe { RegisterHotKey(Some(hwnd), id, mods, key.0 as u32) }.is_ok()) {
        eprintln!("[zima] another program holds the volume keys: Windows keeps its volume pop-up");
        release();
    }
}

fn status(state: &AtomicU8) -> &'static str {
    match state.load(Ordering::SeqCst) {
        1 => "on",
        2 => "taken",
        _ => "off",
    }
}

/// "off" | "on" | "taken" (another program registered Alt+Space first).
pub fn search_hotkey_status() -> &'static str {
    status(&SEARCH_STATE)
}

/// "off" | "on" | "taken" (another program holds Ctrl+Alt+L, or one of the user's keyboards types a letter with it).
pub fn lock_hotkey_status() -> &'static str {
    status(&LOCK_STATE)
}

/// Ctrl+Alt is AltGr: on a Polish keyboard AltGr+L types « ł », and a shortcut there would take the letter away.
fn altgr_l_types_a_letter() -> bool {
    let mut layouts = [HKL::default(); 32];
    // SAFETY: Windows writes at most the slice's length and returns how many.
    let n = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) }.clamp(0, 32) as usize;
    let mut keys = [0u8; 256];
    for key in [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU] {
        keys[key.0 as usize] = 0x80;
    }
    layouts[..n].iter().any(|&layout| {
        let mut out = [0u16; 8];
        // SAFETY: both buffers outlive the call. Flag 4: leave this thread's keyboard state alone.
        let len = unsafe { ToUnicodeEx(u32::from(b'L'), 0, &keys, &mut out, 4, Some(layout)) };
        len < 0 || (len > 0 && out[0] >= 0x20)
    })
}

/// Sentinel thread: (re-)register Ctrl+Alt+L, or release it.
fn apply_lock_hotkey(hwnd: HWND, on: bool) {
    // SAFETY: our own window; fails harmlessly when not registered.
    let _ = unsafe { UnregisterHotKey(Some(hwnd), HOTKEY_LOCK_ID) };
    let state = if !on {
        0
    } else if altgr_l_types_a_letter() {
        super::exit_log("lock screen: Ctrl+Alt+L is left alone, a keyboard layout here types a letter with it");
        2
    // SAFETY: as above.
    } else if let Err(err) = unsafe { RegisterHotKey(Some(hwnd), HOTKEY_LOCK_ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, u32::from(b'L')) } {
        super::exit_log(&format!("lock screen: Ctrl+Alt+L is not available: {err}"));
        2
    } else {
        1
    };
    LOCK_STATE.store(state, Ordering::SeqCst);
}

/// Sentinel thread: (re-)register Alt+Space, or release it. NOREPEAT: holding the keys opens search once.
fn apply_search_hotkey(hwnd: HWND, on: bool) {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SEARCH_ID);
    }
    let state = match on {
        false => 0,
        true if unsafe { RegisterHotKey(Some(hwnd), HOTKEY_SEARCH_ID, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32) }.is_ok() => 1,
        true => 2,
    };
    SEARCH_STATE.store(state, Ordering::SeqCst);
}

/// Last foreground window that does not belong to zima.
pub fn last_external_foreground() -> isize {
    LAST_EXTERNAL_FOREGROUND.load(Ordering::SeqCst)
}

fn dispatch(event: SentinelEvent) {
    if let Some(cb) = CALLBACK.get() {
        cb(event);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_RESTORE_ID => {
            taskbar::restore();
            dispatch(SentinelEvent::EmergencyRestore);
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_REPORT_ID => {
            dispatch(SentinelEvent::BugReportHotkey);
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_SEARCH_ID => {
            dispatch(SentinelEvent::SearchHotkey);
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_LOCK_ID => {
            dispatch(SentinelEvent::LockHotkey);
            LRESULT(0)
        }
        WM_APP_LOCK_HOTKEY => {
            apply_lock_hotkey(hwnd, wparam.0 != 0);
            LRESULT(0)
        }
        WM_APP_APPBARS => {
            super::appbar::sync();
            LRESULT(0)
        }
        WM_HOTKEY if matches!(wparam.0 as i32, HOTKEY_VOLUME_UP_ID | HOTKEY_VOLUME_DOWN_ID | HOTKEY_MUTE_ID) => {
            use crate::volume_popup::{Key, key};
            key(match wparam.0 as i32 {
                HOTKEY_VOLUME_UP_ID => Key::Up,
                HOTKEY_VOLUME_DOWN_ID => Key::Down,
                _ => Key::Mute,
            });
            LRESULT(0)
        }
        WM_APP_VOLUME_KEYS => {
            apply_volume_keys(hwnd, wparam.0 != 0);
            LRESULT(0)
        }
        WM_APP_SEARCH_HOTKEY => {
            apply_search_hotkey(hwnd, wparam.0 != 0);
            LRESULT(0)
        }
        WM_QUERYENDSESSION => {
            taskbar::restore();
            dispatch(SentinelEvent::SessionEnding);
            LRESULT(1)
        }
        WM_ENDSESSION => {
            taskbar::restore();
            LRESULT(0)
        }
        WM_DEVICECHANGE if matches!(wparam.0 as u32, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE) => {
            dispatch(SentinelEvent::DevicesChanged);
            LRESULT(1)
        }
        WM_POWERBROADCAST if wparam.0 as u32 == PBT_POWERSETTINGCHANGE && lparam.0 != 0 => {
            let setting = unsafe { &*(lparam.0 as *const POWERBROADCAST_SETTING) };
            if setting.PowerSetting == brightness::VIDEO_CURRENT_BRIGHTNESS && setting.DataLength >= 4 {
                let value = unsafe { std::ptr::read_unaligned(setting.Data.as_ptr() as *const u32) };
                dispatch(SentinelEvent::BrightnessChanged(value.min(100)));
            }
            LRESULT(1)
        }
        WM_CLOSE => {
            taskbar::restore();
            dispatch(SentinelEvent::CloseRequested);
            LRESULT(0)
        }
        _ => {
            let created = TASKBAR_CREATED_MSG.load(Ordering::SeqCst);
            if created != 0 && msg == created {
                dispatch(SentinelEvent::TaskbarRecreated);
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

unsafe extern "system" fn foreground_hook(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    // OBJID_WINDOW == 0; WINEVENT_SKIPOWNPROCESS already filters zima's own windows.
    if id_object == 0 && !hwnd.is_invalid() {
        LAST_EXTERNAL_FOREGROUND.store(hwnd.0 as isize, Ordering::SeqCst);
        dispatch(SentinelEvent::ForegroundChanged(hwnd.0 as isize));
    }
}

/// Explorer showed a window: when it is a taskbar and Zima keeps them hidden (« Hidden »), hide it again at once.
/// Windows re-shows the taskbar on the Windows key (Win + Shift + S, Win + Tab…), on Start and on notifications; the
/// 500 ms housekeeping pass caught it too, but only after it had been seen over the dock.
unsafe extern "system" fn taskbar_shown_hook(_hook: HWINEVENTHOOK, _event: u32, hwnd: HWND, id_object: i32, _id_child: i32, _thread: u32, _time: u32) {
    if id_object != 0 || hwnd.is_invalid() {
        return;
    }
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    let name = String::from_utf16_lossy(&class[..len.min(class.len())]);
    if name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd" {
        taskbar::enforce_hidden();
    }
}

/// End the sentinel's message loop (app exit). Restoration never depends on it: every exit path
/// restores the taskbar itself.
pub fn stop() {
    let tid = THREAD_ID.swap(0, Ordering::SeqCst);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Spawn the sentinel thread. If the hotkey is already owned by another program the failure is
/// logged and the rest of the sentinel (session-end + Explorer restart handling) still runs.
pub fn start(callback: Callback) {
    let _ = CALLBACK.set(callback);
    std::thread::Builder::new()
        .name("zima-sentinel".into())
        .spawn(|| unsafe {
            let instance = GetModuleHandleW(None).unwrap_or_default();
            let class_name = w!("ZimaSentinelWindow");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: instance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);
            TASKBAR_CREATED_MSG.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::SeqCst);

            // A real top-level window: HWND_MESSAGE windows do not receive WM_QUERYENDSESSION or
            // broadcast messages such as TaskbarCreated. It is *visible* (1x1, fully transparent,
            // off-screen, click-through, never activated) so a graceful `taskkill` still has a
            // window to send WM_CLOSE to while the dock and toast are hidden behind a fullscreen app.
            let hwnd = match CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                class_name,
                w!("zima sentinel"),
                WS_POPUP,
                -32000,
                -32000,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            ) {
                Ok(h) => h,
                Err(err) => {
                    eprintln!("[zima] sentinel window creation failed: {err}");
                    return;
                }
            };

            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

            if let Err(err) = RegisterHotKey(
                Some(hwnd),
                HOTKEY_RESTORE_ID,
                MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                u32::from(b'R'),
            ) {
                eprintln!("[zima] could not register Ctrl+Alt+Shift+R: {err}");
            }
            // Bug report: snapshot taken on the press, before anything opens (a glitch is still on screen).
            if let Err(err) = RegisterHotKey(Some(hwnd), HOTKEY_REPORT_ID, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, u32::from(b'B')) {
                eprintln!("[zima] could not register Ctrl+Alt+Shift+B: {err}");
            }

            // Out of context: Windows posts the event to this thread's queue, nothing is loaded
            // into other processes.
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_hook),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            // Every window Explorer shows, filtered to its taskbars in the callback (a class-name check, nothing more).
            let shown_hook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(taskbar_shown_hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);
            HWND_SENTINEL.store(hwnd.0 as isize, Ordering::SeqCst);
            // Whatever was asked before this thread ran: Alt+Space, Ctrl+Alt+L, the volume keys and the reserved bands.
            apply_search_hotkey(hwnd, SEARCH_WANTED.load(Ordering::SeqCst));
            apply_lock_hotkey(hwnd, LOCK_WANTED.load(Ordering::SeqCst));
            apply_volume_keys(hwnd, VOLUME_WANTED.load(Ordering::SeqCst));
            super::appbar::sync();
            // Laptop panel brightness pushed by Windows (Fn keys): no polling. Desktops never send it.
            let brightness_note = RegisterPowerSettingNotification(HANDLE(hwnd.0), &brightness::VIDEO_CURRENT_BRIGHTNESS, DEVICE_NOTIFY_WINDOW_HANDLE).ok();

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            // `stop` (app exit): the hook, the hotkey and the window are released on this thread.
            if let Some(note) = brightness_note {
                let _ = UnregisterPowerSettingNotification(note);
            }
            if !hook.is_invalid() {
                let _ = UnhookWinEvent(hook);
            }
            if !shown_hook.is_invalid() {
                let _ = UnhookWinEvent(shown_hook);
            }
            HWND_SENTINEL.store(0, Ordering::SeqCst);
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_RESTORE_ID);
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SEARCH_ID);
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_REPORT_ID);
            apply_volume_keys(hwnd, false);
            let _ = DestroyWindow(hwnd);
        })
        .expect("spawn sentinel thread");
}
