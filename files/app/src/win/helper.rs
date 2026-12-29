//! One hidden window with a thread of its own. Windows' shell wants such a place for its menus and property pages, and
//! it is where news about drives and requests from a second copy of Zima Files arrive.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::mpsc;
use std::time::Duration;

use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Shell::{IContextMenu2, IContextMenu3};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostMessageW, RegisterClassW, SetWindowTextW, TranslateMessage, WM_APP, WM_COPYDATA, WM_DEVICECHANGE, WM_DRAWITEM, WM_INITMENUPOPUP,
    WM_MEASUREITEM, WM_MENUCHAR, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{Interface, PCWSTR, w};
use zima_files_engine::error::{Error, Kind, Result};

pub const CLASS: PCWSTR = w!("ZimaFilesHelper");
/// The window's name once this copy takes requests from others.
pub const SERVING: PCWSTR = w!("org.zima.Files");
const RUN: u32 = WM_APP + 1;

type Work = Box<dyn FnOnce(HWND) + Send>;
static HELPER: OnceLock<isize> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();
thread_local! {
    /// The Windows menu on screen: its submenus are drawn by whoever provides them.
    pub static MENU: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) };
}

pub fn start(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("shell".into())
        .spawn(move || unsafe {
            let _ = OleInitialize(None);
            let me = HINSTANCE(GetModuleHandleW(None).map(|m| m.0).unwrap_or_default());
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me, lpszClassName: CLASS, ..Default::default() });
            // Not a message-only window: those don't hear about drives.
            let w = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, PCWSTR::null(), WS_POPUP, 0, 0, 0, 0, None, None, Some(me), None);
            let _ = tx.send(w.as_ref().map(|w| w.0 as isize).unwrap_or(0));
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        })
        .expect("a thread");
    let _ = HELPER.set(rx.recv().unwrap_or(0));
}

pub fn window() -> HWND {
    HWND(HELPER.get().copied().unwrap_or(0) as *mut _)
}
pub fn serve() {
    unsafe {
        let _ = SetWindowTextW(window(), SERVING);
    }
}

/// Runs `f` on the helper's thread without waiting.
pub fn post(f: impl FnOnce(HWND) + Send + 'static) -> bool {
    let b: *mut Work = Box::into_raw(Box::new(Box::new(f)));
    let sent = !window().is_invalid() && unsafe { PostMessageW(Some(window()), RUN, WPARAM(0), LPARAM(b as isize)) }.is_ok();
    if !sent {
        drop(unsafe { Box::from_raw(b) });
    }
    sent
}

/// Runs `f` on a new thread fit for the shell, and waits for the answer.
pub fn sta<T: Send + 'static>(wait: Duration, f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        let _ = tx.send(f());
        if ready.is_ok() {
            unsafe { CoUninitialize() };
        }
    });
    rx.recv_timeout(wait).map_err(|_| Error::new(Kind::Other, "Windows didn't answer"))?
}

unsafe extern "system" fn proc(w: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            RUN => {
                let f = Box::from_raw(l.0 as *mut Work);
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(w)));
                LRESULT(0)
            }
            WM_COPYDATA => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                if c.dwData != super::bus::OPEN || c.cbData > 1 << 20 || c.lpData.is_null() {
                    return LRESULT(0);
                }
                let list: Vec<String> = serde_json::from_slice(std::slice::from_raw_parts(c.lpData.cast::<u8>(), c.cbData as usize)).unwrap_or_default();
                let Some(app) = APP.get() else { return LRESULT(0) };
                // Any program may send this: open a few windows, not a thousand.
                for u in list.into_iter().take(10) {
                    crate::open_window(app, crate::cmd::Start::from_uri(&u, false).unwrap_or_default());
                }
                LRESULT(1)
            }
            WM_DEVICECHANGE => {
                // Something arrived or left; asked again a little later, once Windows has given it a letter.
                if matches!(a.0, 0x8000 | 0x8004)
                    && let Some(app) = APP.get().cloned()
                {
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(400));
                        let _ = app.emit("places", ());
                    });
                }
                LRESULT(1)
            }
            WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR => {
                if let Some(menu) = MENU.with(|c| c.borrow().clone()) {
                    if let Ok(m3) = menu.cast::<IContextMenu3>() {
                        let mut r = LRESULT(0);
                        if m3.HandleMenuMsg2(m, a, l, Some(&mut r)).is_ok() {
                            return r;
                        }
                    } else if menu.HandleMenuMsg(m, a, l).is_ok() {
                        return LRESULT(0);
                    }
                }
                DefWindowProcW(w, m, a, l)
            }
            _ => DefWindowProcW(w, m, a, l),
        }
    }
}
