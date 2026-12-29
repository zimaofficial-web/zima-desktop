//! A click on the empty wallpaper slides the open windows to the sides of that screen, as macOS does: a thin, faded edge
//! of each stays in view. A click on an edge, or on the wallpaper again, slides them back.
//!
//! No window is moved: each is minimized behind a live picture of itself (DWM thumbnail), and the picture slides. If Zima
//! ends in between, the windows are where minimized windows always are, on the taskbar.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmFlush,
    DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

use super::genie::{self, Rf, Style};

/// How much of a window stays in view, at 100 %, and how faded it is there.
const PEEK: f32 = 22.0;
const FADED: f32 = 140.0;
const POINTED_AT: f32 = 225.0;
const SLIDE_MS: u64 = 420;

/// Which windows go left: those whose middle is on the left half; the ones in the middle (maximized) take turns.
fn goes_left(windows: &[Rf], area: Rf) -> Vec<bool> {
    let (middle, slack) = ((area.l + area.r) / 2.0, (area.r - area.l) * 0.02);
    let mut next = true;
    windows
        .iter()
        .map(|w| {
            let off = (w.l + w.r) / 2.0 - middle;
            if off.abs() > slack {
                return off < 0.0;
            }
            next = !next;
            !next
        })
        .collect()
}

/// Where a window ends up: past the side of the free area, all but `peek` px of it.
fn put_aside(w: Rf, area: Rf, left: bool, peek: f32) -> Rf {
    let width = w.r - w.l;
    let l = if left { area.l + peek - width } else { area.r - peek };
    Rf { l, r: l + width, ..w }
}

fn meet(a: Rf, b: Rf) -> Option<Rf> {
    let r = Rf { l: a.l.max(b.l), t: a.t.max(b.t), r: a.r.min(b.r), b: a.b.min(b.b) };
    (r.r - r.l >= 1.0 && r.b - r.t >= 1.0).then_some(r)
}

fn between(a: Rf, b: Rf, p: f32) -> Rf {
    let mix = |x: f32, y: f32| x + (y - x) * p;
    Rf { l: mix(a.l, b.l), t: mix(a.t, b.t), r: mix(a.r, b.r), b: mix(a.b, b.b) }
}

/// One window that went aside.
struct Member {
    hwnd: HWND,
    home: Rf,
    aside: Rf,
    /// Its visible frame inside its thumbnail (the window's rect has invisible borders).
    inset: (f32, f32),
}

/// A live picture of a window, in one of ours.
struct Picture(isize);

impl Picture {
    fn new(on: HWND, of: HWND) -> Option<Self> {
        unsafe { DwmRegisterThumbnail(on, of) }.ok().map(Picture)
    }

    /// Draws the `part` of the window (screen px) that a window whose corner is at `origin` shows, the window being at `at`.
    fn draw(&self, inset: (f32, f32), at: Rf, part: Rf, origin: (f32, f32), opacity: f32) {
        let (w, h) = ((part.r - part.l).round() as i32, (part.b - part.t).round() as i32);
        let (x, y) = ((part.l - origin.0).round() as i32, (part.t - origin.1).round() as i32);
        let (sx, sy) = ((inset.0 + part.l - at.l).round() as i32, (inset.1 + part.t - at.t).round() as i32);
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT { left: x, top: y, right: x + w, bottom: y + h },
            rcSource: RECT { left: sx, top: sy, right: sx + w, bottom: sy + h },
            opacity: opacity.round() as u8,
            fVisible: BOOL::from(true),
            fSourceClientAreaOnly: BOOL::from(false),
        };
        let _ = unsafe { DwmUpdateThumbnailProperties(self.0, &props) };
    }

    fn hide(&self) {
        let props = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE, fVisible: BOOL::from(false), ..Default::default() };
        let _ = unsafe { DwmUpdateThumbnailProperties(self.0, &props) };
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.0) };
    }
}

struct Host(HWND);

impl Host {
    fn new(class: PCWSTR, on_top: bool, r: Rf) -> Option<Self> {
        let mut ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
        if on_top {
            ex |= WS_EX_TOPMOST | WS_EX_TRANSPARENT;
        }
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let (x, y) = (r.l.round() as i32, r.t.round() as i32);
            let (w, h) = (r.r.round() as i32 - x, r.b.round() as i32 - y);
            CreateWindowExW(ex, class, w!(""), WS_POPUP, x, y, w, h, None, None, Some(instance.into()), None).ok().map(Host)
        }
    }

    fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.0, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.0, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Every window's picture over the whole free area, while they slide.
struct Stage {
    pictures: Vec<Option<Picture>>, // before the host: they go first
    host: Host,
    area: Rf,
}

impl Stage {
    fn new(members: &[Member], area: Rf) -> Option<Self> {
        if !genie::register_class() {
            return None;
        }
        let host = Host::new(w!("ZimaGenie"), true, area)?;
        // The last one registered is drawn on top; `members` starts with the window in front.
        let mut pictures: Vec<_> = members.iter().rev().map(|m| Picture::new(host.0, m.hwnd)).collect();
        pictures.reverse();
        Some(Stage { pictures, host, area })
    }

    fn frame(&self, members: &[Member], p: f32) {
        for (m, picture) in members.iter().zip(&self.pictures) {
            let Some(picture) = picture else { continue };
            let at = between(m.home, m.aside, p);
            match meet(at, self.area) {
                Some(part) => picture.draw(m.inset, at, part, (self.area.l, self.area.t), 255.0 + (FADED - 255.0) * p),
                None => picture.hide(),
            }
        }
    }

    fn show(&self) {
        self.host.show();
        // Composed before anything changes under it.
        unsafe {
            let _ = DwmFlush();
            let _ = DwmFlush();
        }
    }
}

/// The edge of one window, left in view and waiting for a click.
struct Edge {
    picture: Picture,
    host: Host,
    of: isize,
    part: Rf,
    lit: bool,
}

/// The edge clicked last (its host).
static CLICKED: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn edge_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            CLICKED.store(hwnd.0 as isize, Ordering::SeqCst);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn edge_class() -> PCWSTR {
    static CLASS: Lazy<()> = Lazy::new(|| unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(edge_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
            lpszClassName: w!("ZimaAside"),
            ..Default::default()
        };
        RegisterClassW(&class);
    });
    Lazy::force(&CLASS);
    w!("ZimaAside")
}

/// The windows that are aside now.
struct Away {
    members: Vec<Member>,
    edges: Vec<Edge>,
    monitor: HMONITOR,
    area: Rf,
    foreground: isize,
}

fn free_area(monitor: HMONITOR) -> Option<Rf> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then(|| Rf::from_rect(info.rcWork))
}

fn slide_ms() -> u64 {
    // « None (Instant) » also counts here: nothing slides, the edges are there at once.
    if genie::style() == Style::Instant { 1 } else { genie::at_speed(SLIDE_MS) }
}

impl Away {
    /// The windows of the screen under `at` go aside. None when there is none.
    fn go(at: POINT) -> Option<Self> {
        let monitor = unsafe { MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) };
        let area = free_area(monitor)?;
        let found: Vec<(HWND, Rf, (f32, f32))> = super::apps_enum::enumerate_windows()
            .into_iter()
            .map(|w| w.hwnd)
            .filter(|&h| unsafe {
                // A window with no minimize button (a dialog) stays; one that hangs would keep everyone waiting.
                GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_MINIMIZEBOX.0 != 0 && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == monitor && !IsHungAppWindow(h).as_bool()
            })
            .filter_map(|h| Some((h, genie::visible_bounds(h)?, genie::source_frame(h).map(|f| (f.0, f.1))?)))
            .collect();
        if found.is_empty() {
            return None;
        }
        let peek = PEEK * super::os::dpi_for_window(found[0].0).max(96) as f32 / 96.0;
        let left = goes_left(&found.iter().map(|f| f.1).collect::<Vec<_>>(), area);
        let members: Vec<Member> =
            found.into_iter().zip(left).map(|((hwnd, home, inset), left)| Member { hwnd, home, inset, aside: put_aside(home, area, left, peek) }).collect();
        for m in &members {
            genie::set_transitions(m.hwnd, false);
        }
        let stage = Stage::new(&members, area);
        if let Some(stage) = &stage {
            stage.frame(&members, 0.0);
            stage.show();
        }
        for m in &members {
            unsafe {
                // Not `SW_MINIMIZE`: that one brings the next window to the front each time.
                let _ = ShowWindow(m.hwnd, SW_SHOWMINNOACTIVE);
                if !IsIconic(m.hwnd).as_bool() {
                    genie::minimize_window(m.hwnd);
                }
            }
        }
        if let Some(stage) = &stage {
            genie::run_frames(slide_ms(), false, Some(genie::RESTORE_EASE), |p| stage.frame(&members, p));
        }
        let mut away = Away { edges: Vec::new(), monitor, area, foreground: 0, members };
        away.edges = away.edges();
        let _ = unsafe { DwmFlush() };
        drop(stage);
        for m in &away.members {
            genie::set_transitions(m.hwnd, true);
        }
        CLICKED.store(0, Ordering::SeqCst);
        away.foreground = unsafe { GetForegroundWindow() }.0 as isize;
        Some(away)
    }

    fn edges(&self) -> Vec<Edge> {
        let class = edge_class();
        // Back to front, so the window that was in front has its edge in front.
        self.members
            .iter()
            .rev()
            .filter_map(|m| {
                let part = meet(m.aside, self.area)?;
                let host = Host::new(class, false, part)?;
                let picture = Picture::new(host.0, m.hwnd)?;
                picture.draw(m.inset, m.aside, part, (part.l, part.t), FADED);
                host.show();
                Some(Edge { picture, host, of: m.hwnd.0 as isize, part, lit: false })
            })
            .collect()
    }

    /// The edge under the pointer is brighter.
    fn light(&mut self) {
        let mut at = POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        let over = unsafe { WindowFromPoint(at) };
        for e in &mut self.edges {
            let lit = e.host.0 == over;
            if lit != e.lit {
                e.lit = lit;
                if let Some(m) = self.members.iter().find(|m| m.hwnd.0 as isize == e.of) {
                    e.picture.draw(m.inset, m.aside, e.part, (e.part.l, e.part.t), if lit { POINTED_AT } else { FADED });
                }
            }
        }
    }

    /// Windows closed, or brought back another way (dock, Alt+Tab), leave the group.
    fn drop_returned(&mut self) {
        self.members.retain(|m| unsafe { IsWindow(Some(m.hwnd)).as_bool() && IsIconic(m.hwnd).as_bool() });
        let members = &self.members;
        self.edges.retain(|e| members.iter().any(|m| m.hwnd.0 as isize == e.of));
    }

    /// Another app's window has come to the front (opened from the desktop, the dock, Alt+Tab…).
    fn new_in_front(&mut self) -> Option<HWND> {
        let front = unsafe { GetForegroundWindow() };
        if front.0 as isize == self.foreground {
            return None;
        }
        self.foreground = front.0 as isize;
        super::apps_enum::enumerate_windows().into_iter().any(|w| w.hwnd == front).then_some(front)
    }

    /// Everything back in its place. `slide`: shown sliding; otherwise at once, `front` staying in front of them.
    fn back(mut self, slide: bool, front: Option<HWND>) {
        self.drop_returned();
        for m in &self.members {
            genie::set_transitions(m.hwnd, false);
        }
        let mut still = None;
        if slide {
            if let Some(stage) = Stage::new(&self.members, self.area) {
                stage.frame(&self.members, 1.0);
                stage.show();
                self.edges.clear();
                genie::run_frames(slide_ms(), true, Some(genie::RESTORE_EASE), |p| stage.frame(&self.members, p));
                // A still picture of the landed windows covers them until each app has drawn itself again.
                still = genie::Freeze::capture(&self.area);
            }
        }
        for m in self.members.iter().rev() {
            unsafe {
                if IsHungAppWindow(m.hwnd).as_bool() {
                    let _ = ShowWindowAsync(m.hwnd, SW_RESTORE);
                } else {
                    genie::restore_window(m.hwnd);
                }
                if let Some(front) = front {
                    let _ = SetWindowPos(m.hwnd, Some(front), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                }
            }
        }
        self.edges.clear();
        if let Some(first) = front.or(self.members.first().map(|m| m.hwnd)) {
            super::apps_enum::focus(first);
        }
        if let Some(still) = still {
            still.hold_and_fade(Duration::from_millis(100), Duration::from_millis(120));
        }
        std::thread::sleep(Duration::from_millis(60));
        for m in &self.members {
            genie::set_transitions(m.hwnd, true);
        }
    }
}

enum Ask {
    /// A click that began on the desktop, what was in front then, and what had the keyboard.
    Click { at: POINT, list: Option<isize>, front: isize, menu: bool },
    /// Everything back at once (setting off, Zima quits), then an answer.
    Finish(SyncSender<()>),
}

static WORKER: Lazy<Mutex<Option<Sender<Ask>>>> = Lazy::new(|| Mutex::new(None));
static ACTIVE: AtomicBool = AtomicBool::new(false);

fn worker() -> Option<Sender<Ask>> {
    let mut slot = WORKER.lock();
    if slot.is_none() {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("zima-aside".into()).spawn(move || run(rx)).ok()?;
        *slot = Some(tx);
    }
    slot.clone()
}

/// A click on nothing: no icon got selected, no menu was closed by it, and it did not end the use of one of Zima's own windows.
fn on_empty_wallpaper(list: Option<isize>, front: isize, menu: bool) -> bool {
    const LVM_GETSELECTEDCOUNT: u32 = 0x1000 + 50;
    let front = HWND(front as *mut core::ffi::c_void);
    if menu || super::apps_enum::window_pid(front) == std::process::id() || class_of(front) == "Windows.UI.Core.CoreWindow" {
        return false;
    }
    let Some(list) = list else { return true };
    std::thread::sleep(Duration::from_millis(30)); // the desktop hears of the click after the hook
    let mut selected = 0usize;
    let sent = unsafe { SendMessageTimeoutW(HWND(list as *mut core::ffi::c_void), LVM_GETSELECTEDCOUNT, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 300, Some(&mut selected)) };
    sent.0 != 0 && selected == 0
}

fn run(asks: Receiver<Ask>) {
    let mut away: Option<Away> = None;
    let mut done = Instant::now() - Duration::from_secs(1);
    loop {
        let ask = if away.is_some() {
            match asks.recv_timeout(Duration::from_millis(30)) {
                Ok(ask) => Some(ask),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match asks.recv() {
                Ok(ask) => Some(ask),
                Err(_) => return,
            }
        };
        match ask {
            // The second half of a double click changes nothing.
            Some(Ask::Click { at, list, front, menu }) if done.elapsed() > Duration::from_millis(350) && on_empty_wallpaper(list, front, menu) => {
                match away.take() {
                    Some(now) => now.back(true, None),
                    None if !super::window_manager::overlays_hidden() => away = Away::go(at),
                    None => {}
                }
                done = Instant::now();
            }
            Some(Ask::Click { .. }) => {}
            Some(Ask::Finish(answer)) => {
                if let Some(now) = away.take() {
                    now.back(false, None);
                }
                let _ = answer.send(());
            }
            None => {}
        }
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if let Some(mut now) = away.take() {
            let clicked = CLICKED.swap(0, Ordering::SeqCst);
            if let Some(of) = now.edges.iter().find(|e| clicked != 0 && e.host.0.0 as isize == clicked).map(|e| e.of) {
                // The clicked window comes back in front of the others.
                if let Some(i) = now.members.iter().position(|m| m.hwnd.0 as isize == of) {
                    let m = now.members.remove(i);
                    now.members.insert(0, m);
                }
                now.back(true, None);
                done = Instant::now();
            } else if let Some(front) = now.new_in_front() {
                now.back(false, Some(front));
                done = Instant::now();
            } else if free_area(now.monitor) != Some(now.area) {
                now.back(false, None); // another resolution, or the screen is gone
            } else {
                now.drop_returned();
                now.light();
                away = (!now.members.is_empty()).then_some(now);
            }
        }
        ACTIVE.store(away.is_some(), Ordering::SeqCst);
    }
}

/// Bug report: whether windows are aside now.
pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Puts the windows back, if any is aside, and waits for it (2 s at most).
pub fn finish() {
    let Some(tx) = WORKER.lock().clone() else { return };
    let (answer, answered) = sync_channel(1);
    if tx.send(Ask::Finish(answer)).is_ok() {
        let _ = answered.recv_timeout(Duration::from_secs(2));
    }
}

// The mouse: a click on the desktop, seen from a hook that only reads and passes everything on.

static HOOK: AtomicU32 = AtomicU32::new(0);
const STARTING: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Press {
    at: (i32, i32),
    when: Instant,
    list: Option<isize>,
    front: isize,
    menu: bool,
}

static PRESS: Lazy<Mutex<Option<Press>>> = Lazy::new(|| Mutex::new(None));

fn class_of(hwnd: HWND) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut name) };
    String::from_utf16_lossy(&name[..n.max(0) as usize])
}

/// The desktop under `pt`: `Some(Some(icons))` over its icon view, `Some(None)` while the icons are hidden.
fn desktop_at(pt: POINT) -> Option<Option<isize>> {
    let under = unsafe { WindowFromPoint(pt) };
    let class = class_of(under);
    if !matches!(class.as_str(), "SysListView32" | "SHELLDLL_DefView" | "WorkerW" | "Progman") {
        return None;
    }
    let root = class_of(unsafe { GetAncestor(under, GA_ROOT) });
    matches!(root.as_str(), "WorkerW" | "Progman").then(|| (class == "SysListView32").then_some(under.0 as isize))
}

fn press_at(pt: POINT) -> Option<Press> {
    let list = desktop_at(pt)?;
    if [VK_CONTROL, VK_SHIFT, VK_MENU].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0) {
        return None;
    }
    let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetGUIThreadInfo(0, &mut gui) };
    // A menu open, or an icon being renamed: this click only ends that.
    let menu = gui.flags.0 & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0 | GUI_SYSTEMMENUMODE.0) != 0 || (!gui.hwndFocus.is_invalid() && list.is_some() && class_of(gui.hwndFocus) == "Edit" && desktop_owns(gui.hwndFocus));
    Some(Press { at: (pt.x, pt.y), when: Instant::now(), list, front: unsafe { GetForegroundWindow() }.0 as isize, menu })
}

fn desktop_owns(h: HWND) -> bool {
    matches!(class_of(unsafe { GetAncestor(h, GA_ROOT) }).as_str(), "WorkerW" | "Progman")
}

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let msg = wp.0 as u32;
    if code == HC_ACTION as i32 && (msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP) {
        let pt = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) }.pt;
        if msg == WM_LBUTTONDOWN {
            *PRESS.lock() = press_at(pt);
        } else if let Some(p) = PRESS.lock().take() {
            // Pressed and released on the spot; a longer way draws a selection box.
            if (pt.x - p.at.0).abs() <= 4 && (pt.y - p.at.1).abs() <= 4 && p.when.elapsed() < Duration::from_millis(600) {
                if let Some(tx) = WORKER.try_lock().and_then(|w| w.clone()) {
                    let _ = tx.send(Ask::Click { at: pt, list: p.list, front: p.front, menu: p.menu });
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// Settings › « Click the wallpaper to see the desktop ». The hook exists only while it is on.
pub fn set_enabled(on: bool) {
    if !on {
        let tid = HOOK.swap(0, Ordering::SeqCst);
        if tid != 0 && tid != STARTING {
            let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
        return finish();
    }
    if worker().is_none() || HOOK.compare_exchange(0, STARTING, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return;
    }
    let spawned = std::thread::Builder::new().name("zima-wallpaper-click".into()).spawn(|| unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE); // a queue, for WM_QUIT
        let tid = windows::Win32::System::Threading::GetCurrentThreadId();
        if HOOK.compare_exchange(STARTING, tid, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return; // turned off before it started
        }
        let instance = GetModuleHandleW(None).unwrap_or_default();
        if let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(instance.into()), 0) {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = UnhookWindowsHookEx(hook);
        }
        let _ = HOOK.compare_exchange(tid, 0, Ordering::SeqCst, Ordering::SeqCst);
    });
    if spawned.is_err() {
        HOOK.store(0, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rf = Rf { l: 0.0, t: 0.0, r: 1920.0, b: 1040.0 };

    #[test]
    fn each_window_goes_to_its_own_side_and_maximized_ones_take_turns() {
        let (a, b) = (Rf { l: 100.0, t: 50.0, r: 900.0, b: 700.0 }, Rf { l: 1000.0, t: 50.0, r: 1800.0, b: 700.0 });
        assert_eq!(goes_left(&[a, AREA, b, AREA, AREA], AREA), [true, true, false, false, true]);
    }

    #[test]
    fn a_thin_edge_stays_in_view_on_either_side() {
        let w = Rf { l: 300.0, t: 100.0, r: 1100.0, b: 700.0 };
        let left = put_aside(w, AREA, true, 22.0);
        assert_eq!(meet(left, AREA), Some(Rf { l: 0.0, t: 100.0, r: 22.0, b: 700.0 }));
        let right = put_aside(w, AREA, false, 22.0);
        assert_eq!(meet(right, AREA), Some(Rf { l: 1898.0, t: 100.0, r: 1920.0, b: 700.0 }));
        assert_eq!((right.r - right.l, right.t), (800.0, 100.0), "same size, same height");
        assert_eq!((between(w, left, 0.0), between(w, left, 1.0)), (w, left));
    }

    #[test]
    fn a_window_wholly_off_the_free_area_has_no_edge() {
        assert_eq!(meet(Rf { l: 0.0, t: 1050.0, r: 400.0, b: 1100.0 }, AREA), None);
    }
}
