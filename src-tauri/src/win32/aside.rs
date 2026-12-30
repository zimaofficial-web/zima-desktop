//! A click on the empty wallpaper turns the open windows to the side of that screen, like doors half open, and with
//! Zima's cards on the desktop its icons too: the cards have the desktop for themselves. A click on a window that stands
//! there, or on the wallpaper again, turns everything back; a click on the icons turns only them back.
//!
//! No window is moved: each is minimized behind a picture of itself, and the picture turns (`tilt.rs`). If Zima ends in
//! between, the windows are where minimized windows always are, on the taskbar, and the guardian shows the icons again.

use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::time::{Duration, Instant};

use once_cell::sync::{Lazy, OnceCell};
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use super::genie::{self, Rf, Style};
use super::genie_funnel::{Dib, pixels, present, printed, screen};
use crate::tilt::{Area, Canvas, Picture, Pose, lift, stand};

/// How faded they are at the side, and under the pointer.
const FADED: f32 = 0.7;
const POINTED_AT: f32 = 0.95;
const TURN_MS: u64 = 460;

/// To tell the cards (`desk:aside`) how much of the screen's sides is taken.
static APP: OnceCell<AppHandle> = OnceCell::new();

pub fn attach(app: AppHandle) {
    let _ = APP.set(app);
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Window(HWND),
    /// The desktop's icon view.
    Icons(HWND),
}

/// Something that went to the side.
struct Member {
    what: What,
    home: Pose,
    aside: Pose,
    picture: Picture,
    /// The icons stand on a pane of glass.
    glass: Option<Picture>,
}

impl Member {
    fn draw(&self, canvas: &mut Canvas, p: f32, opacity: f32) {
        let pose = self.home.between(self.aside, p);
        if let Some(glass) = &self.glass {
            canvas.draw(glass, pose, p * opacity);
        }
        canvas.draw(&self.picture, pose, opacity);
    }

    fn window(&self) -> Option<HWND> {
        match self.what {
            What::Window(h) => Some(h),
            What::Icons(_) => None,
        }
    }
}

fn area(r: Rf) -> Area {
    Area { l: r.l, t: r.t, r: r.r, b: r.b }
}

/// One of our windows, drawn px by px.
struct Layer {
    hwnd: HWND,
    dib: Dib,
    at: POINT,
    size: (i32, i32),
}

impl Layer {
    fn new(class: PCWSTR, on_top: bool, r: Area) -> Option<Self> {
        let mut ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
        if on_top {
            ex |= WS_EX_TOPMOST | WS_EX_TRANSPARENT;
        }
        let at = POINT { x: r.l.floor() as i32, y: r.t.floor() as i32 };
        let size = (r.r.ceil() as i32 - at.x, r.b.ceil() as i32 - at.y);
        if size.0 <= 0 || size.1 <= 0 {
            return None;
        }
        let dib = Dib::new(size.0, size.1)?;
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            CreateWindowExW(ex, class, w!(""), WS_POPUP, at.x, at.y, size.0, size.1, None, None, Some(instance.into()), None).ok()?
        };
        Some(Layer { hwnd, dib, at, size })
    }

    fn canvas(&self) -> Canvas<'_> {
        // SAFETY: the bitmap lives as long as `self`, and only the worker thread draws into it.
        let px = unsafe { std::slice::from_raw_parts_mut(self.dib.bits(), (self.size.0 * self.size.1) as usize) };
        Canvas { px, w: self.size.0 as usize, at: (self.at.x as f32, self.at.y as f32) }
    }

    fn present(&self, opacity: f32, dirty: Option<RECT>) {
        present(self.hwnd, &self.dib, self.at, self.size, (opacity * 255.0).round() as u8, dirty);
    }

    fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// Every picture over the whole free area, while they turn.
struct Stage {
    layer: Layer,
    /// What the last frame drew.
    drawn: Cell<(usize, usize, usize, usize)>,
}

impl Stage {
    fn new(free: Rf) -> Option<Self> {
        if !genie::register_class() {
            return None;
        }
        let layer = Layer::new(w!("ZimaGenie"), true, area(free))?;
        let drawn = Cell::new((0, 0, layer.size.0 as usize, layer.size.1 as usize));
        Some(Stage { layer, drawn })
    }

    /// The screen as it is: nobody sees what is changed under it.
    fn as_it_is(&self) {
        screen(&self.layer.dib, self.layer.at, self.layer.size);
        self.layer.canvas().px.iter_mut().for_each(|p| *p |= 0xFF00_0000);
        self.layer.present(1.0, None);
    }

    fn frame(&self, members: &[Member], p: f32) {
        let mut canvas = self.layer.canvas();
        let old = self.drawn.get();
        canvas.clear(old);
        let mut new = (usize::MAX, usize::MAX, 0, 0);
        for m in members.iter().rev() {
            m.draw(&mut canvas, p, 1.0 + (FADED - 1.0) * p);
            let part = canvas.part(m.home.between(m.aside, p).bounds());
            new = (new.0.min(part.0), new.1.min(part.1), new.2.max(part.2), new.3.max(part.3));
        }
        self.drawn.set(new);
        let dirty = RECT { left: old.0.min(new.0) as i32, top: old.1.min(new.1) as i32, right: old.2.max(new.2) as i32, bottom: old.3.max(new.3) as i32 };
        if dirty.left < dirty.right && dirty.top < dirty.bottom {
            self.layer.present(1.0, Some(dirty));
        }
    }

    fn show(&self) {
        self.layer.show();
        composed();
    }

    /// The landed pictures stay until each app has drawn itself again, then fade.
    fn hold_and_fade(&self, hold: Duration, fade: Duration) {
        let (start, one) = (Instant::now(), Some(RECT { left: 0, top: 0, right: 1, bottom: 1 }));
        while start.elapsed() < hold + fade {
            let k = (start.elapsed().saturating_sub(hold).as_secs_f32() / fade.as_secs_f32()).min(1.0);
            self.layer.present(1.0 - k * k * (3.0 - 2.0 * k), one);
            if unsafe { DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_millis(16));
            }
        }
    }
}

/// Waits until what was just shown is on the screen.
fn composed() {
    unsafe {
        let _ = DwmFlush();
        let _ = DwmFlush();
    }
}

/// What stands at the side, waiting for a click.
struct Edge {
    layer: Layer,
    of: What,
    lit: bool,
}

/// The one clicked last.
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

// The desktop icons. Their view is only hidden, never Windows' own « Show desktop icons »: that one is remembered.

/// Present while they are turned: whoever finds it after a crash shows them again.
fn icons_note() -> std::path::PathBuf {
    crate::storage::db::data_dir().join("desktop_turned")
}

/// The icons are shown again if Zima ended while they were turned.
pub fn repair_icons() {
    if icons_note().exists() {
        if let Some(list) = crate::desktop_icons::desktop_listview() {
            show_icons(list);
        }
        let _ = std::fs::remove_file(icons_note());
    }
}

fn hide_icons(list: HWND) {
    let _ = std::fs::write(icons_note(), "");
    let _ = unsafe { ShowWindow(list, SW_HIDE) };
}

fn show_icons(list: HWND) {
    let _ = unsafe { ShowWindow(list, SW_SHOWNA) };
    let _ = std::fs::remove_file(icons_note());
}

/// Zima's cards are on this screen: only then do the icons leave it to them.
fn cards_on(monitor: HMONITOR) -> bool {
    let Ok(board) = (unsafe { FindWindowW(None, w!("Zima Widgets")) }) else { return false };
    super::apps_enum::window_pid(board) == std::process::id() && unsafe { IsWindowVisible(board).as_bool() && MonitorFromWindow(board, MONITOR_DEFAULTTONEAREST) == monitor }
}

/// The desktop with its icons on this part of the screen, pictured before they go.
struct Before {
    list: HWND,
    view: HWND,
    px: Vec<u32>,
    free: Rf,
}

impl Before {
    fn new(monitor: HMONITOR, free: Rf) -> Option<Self> {
        let list = crate::desktop_icons::desktop_listview().filter(|l| unsafe { IsWindowVisible(*l).as_bool() })?;
        if !cards_on(monitor) || unsafe { IsHungAppWindow(list) }.as_bool() {
            return None;
        }
        let view = unsafe { GetParent(list) }.ok()?;
        Some(Before { px: printed(view, free)?, list, view, free })
    }

    /// Hides the icons, and gives each group of them alone: its picture, its pane of glass, and where it was.
    fn take(self) -> Option<(HWND, Vec<(Picture, Picture, Area)>)> {
        hide_icons(self.list);
        let (w, h) = (self.free.r as i32 - self.free.l as i32, self.free.b as i32 - self.free.t as i32);
        let scale = super::os::dpi_for_window(self.list).max(96) as f32 / 96.0;
        let found = printed(self.view, self.free).and_then(|bare| {
            let of = |(px, (l, t, w, h)): crate::tilt::Lifted| {
                let at = Area { l: self.free.l + l as f32, t: self.free.t + t as f32, r: self.free.l + (l + w) as f32, b: self.free.t + (t + h) as f32 };
                Some((Picture::new(w, h, px)?, Picture::glass(w, h, 20.0 * scale, 1.5 * scale)?, at))
            };
            let groups = lift(&self.px, &bare, w as usize, h as usize, (12.0 * scale) as usize).into_iter().map(of).collect::<Option<Vec<_>>>()?;
            (!groups.is_empty()).then_some((self.list, groups))
        });
        if found.is_none() {
            show_icons(self.list);
        }
        found
    }
}

/// What is at the sides now: the windows front to back, then the icons.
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

fn turn_ms() -> u64 {
    // « None (Instant) » also counts here: nothing turns, everything is at the side at once.
    if genie::style() == Style::Instant { 1 } else { genie::at_speed(TURN_MS) }
}

/// Every window's picture, taken at the same time: one takes 20 to 50 ms. An app that gives none gets a plain card.
fn pictures(of: &[(HWND, Rf)], radius: f32) -> Vec<Option<Picture>> {
    std::thread::scope(|s| {
        let jobs: Vec<_> = of
            .iter()
            .map(|&(h, at)| {
                let h = h.0 as isize;
                s.spawn(move || {
                    let (w, tall, px) = pixels(HWND(h as *mut core::ffi::c_void), at).unwrap_or_else(|| {
                        let (w, tall) = ((at.r - at.l) as usize, (at.b - at.t) as usize);
                        (w, tall, vec![0xFF2A_2A31; w * tall])
                    });
                    Picture::of_window(w, tall, px, radius)
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    })
}

impl Away {
    /// The windows of the screen under `at` turn aside, and its icons. None when there is nothing to turn.
    fn go(at: POINT) -> Option<Self> {
        let monitor = unsafe { MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) };
        let free = free_area(monitor)?;
        let found: Vec<(HWND, Rf)> = super::apps_enum::enumerate_windows()
            .into_iter()
            .map(|w| w.hwnd)
            .filter(|&h| unsafe {
                // A window with no minimize button (a dialog) stays; one that hangs would keep everyone waiting.
                GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_MINIMIZEBOX.0 != 0 && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == monitor && !IsHungAppWindow(h).as_bool()
            })
            .filter_map(|h| Some((h, genie::visible_bounds(h)?)))
            .collect();
        let before = Before::new(monitor, free);
        if found.is_empty() && before.is_none() {
            return None;
        }
        let scale = super::os::dpi_for_window(found.first().map(|f| f.0).or(before.as_ref().map(|b| b.list))?).max(96) as f32 / 96.0;
        let shots = pictures(&found, 8.0 * scale);
        for (h, _) in &found {
            genie::set_transitions(*h, false);
        }
        let stage = Stage::new(free);
        if let Some(stage) = &stage {
            stage.as_it_is();
            stage.show();
        }
        for (h, _) in &found {
            unsafe {
                // Not `SW_MINIMIZE`: that one brings the next window to the front each time.
                let _ = ShowWindow(*h, SW_SHOWMINNOACTIVE);
                if !IsIconic(*h).as_bool() {
                    genie::minimize_window(*h);
                }
            }
        }
        let icons = before.and_then(Before::take);
        let homes: Vec<Area> = found.iter().map(|f| area(f.1)).collect();
        let places: Vec<Area> = icons.iter().flat_map(|i| &i.1).map(|g| g.2).collect();
        let (windows, turned) = stand(&homes, &places, area(free), scale);
        let mut members: Vec<Member> = found
            .iter()
            .zip(shots)
            .zip(windows)
            .filter_map(|((f, picture), (home, aside))| Some(Member { what: What::Window(f.0), home, aside, picture: picture?, glass: None }))
            .collect();
        if let Some((list, groups)) = icons {
            members.extend(groups.into_iter().zip(turned).map(|((picture, glass, _), (home, aside))| Member { what: What::Icons(list), home, aside, picture, glass: Some(glass) }));
        }
        let mut away = Away { edges: Vec::new(), monitor, area: free, foreground: 0, members };
        away.tell_cards();
        if let Some(stage) = &stage {
            genie::run_frames(turn_ms(), false, Some(genie::RESTORE_EASE), |p| stage.frame(&away.members, p));
        }
        away.edges = away.edges();
        let _ = unsafe { DwmFlush() };
        drop(stage);
        for (h, _) in &found {
            genie::set_transitions(*h, true);
        }
        CLICKED.store(0, Ordering::SeqCst);
        away.foreground = unsafe { GetForegroundWindow() }.0 as isize;
        (!away.members.is_empty()).then_some(away)
    }

    fn edges(&self) -> Vec<Edge> {
        let class = edge_class();
        // Back to front, so the window that was in front has its picture in front.
        self.members
            .iter()
            .rev()
            .filter_map(|m| {
                let layer = Layer::new(class, false, m.aside.bounds())?;
                m.draw(&mut layer.canvas(), 1.0, 1.0);
                layer.present(FADED, None);
                layer.show();
                Some(Edge { layer, of: m.what, lit: false })
            })
            .collect()
    }

    /// The cards keep clear of what stands at the sides of their screen (screen px, 0 when nothing does).
    fn tell_cards(&self) {
        let Some(app) = APP.get().filter(|_| cards_on(self.monitor)) else { return };
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for m in &self.members {
            let b = m.aside.bounds();
            if m.aside.left { left = left.max(b.r - self.area.l) } else { right = right.max(self.area.r - b.l) }
        }
        let _ = app.emit_to(crate::desktop_widgets::LABEL, "desk:aside", serde_json::json!({ "left": left, "right": right, "away": !self.members.is_empty() }));
    }

    /// The one under the pointer is brighter.
    fn light(&mut self) {
        let mut at = POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        let over = unsafe { WindowFromPoint(at) };
        for e in &mut self.edges {
            let lit = e.layer.hwnd == over;
            if lit != e.lit {
                e.lit = lit;
                e.layer.present(if lit { POINTED_AT } else { FADED }, Some(RECT { left: 0, top: 0, right: 1, bottom: 1 }));
            }
        }
    }

    /// Windows closed, or brought back another way (dock, Alt+Tab), leave the group; so do icons shown again.
    fn drop_returned(&mut self) {
        let before = self.members.len();
        self.members.retain(|m| unsafe {
            match m.what {
                What::Window(h) => IsWindow(Some(h)).as_bool() && IsIconic(h).as_bool(),
                What::Icons(list) => IsWindow(Some(list)).as_bool() && !IsWindowVisible(list).as_bool(),
            }
        });
        if self.members.len() != before {
            let members = &self.members;
            self.edges.retain(|e| members.iter().any(|m| m.what == e.of));
            if !members.iter().any(|m| m.glass.is_some()) {
                let _ = std::fs::remove_file(icons_note());
            }
            self.tell_cards();
        }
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

    /// Only the icons turn back, so they can be used; the windows stay at the side.
    fn icons_back(&mut self) {
        let (icons, windows): (Vec<_>, Vec<_>) = std::mem::take(&mut self.members).into_iter().partition(|m| m.glass.is_some());
        self.members = windows;
        self.tell_cards();
        let edges = std::mem::take(&mut self.edges);
        let (gone, stay): (Vec<_>, Vec<_>) = edges.into_iter().partition(|e| matches!(e.of, What::Icons(_)));
        self.edges = stay;
        turn_back(&icons, self.area, true, None, || drop(gone));
    }

    /// Everything back in its place. `turning`: shown turning; otherwise at once, `front` staying in front of them.
    fn back(mut self, turning: bool, front: Option<HWND>) {
        self.drop_returned();
        let members = std::mem::take(&mut self.members);
        self.tell_cards();
        let edges = std::mem::take(&mut self.edges);
        turn_back(&members, self.area, turning, front, || drop(edges));
        if let Some(first) = front.or(members.iter().find_map(Member::window)) {
            super::apps_enum::focus(first);
        }
    }
}

/// `clear` takes away what stands at the side, once the turning pictures cover it.
fn turn_back(members: &[Member], free: Rf, turning: bool, front: Option<HWND>, clear: impl FnOnce()) {
    let windows = || members.iter().filter_map(Member::window);
    windows().for_each(|h| {
        genie::set_transitions(h, false);
    });
    let stage = if turning { Stage::new(free) } else { None };
    if let Some(stage) = &stage {
        stage.frame(members, 1.0);
        stage.show();
    }
    clear();
    if let Some(stage) = &stage {
        genie::run_frames(turn_ms(), true, Some(genie::RESTORE_EASE), |p| stage.frame(members, p));
    }
    for m in members.iter().rev() {
        match m.what {
            What::Icons(list) => show_icons(list),
            What::Window(h) => unsafe {
                if IsHungAppWindow(h).as_bool() {
                    let _ = ShowWindowAsync(h, SW_RESTORE);
                } else {
                    genie::restore_window(h);
                }
                if let Some(front) = front {
                    let _ = SetWindowPos(h, Some(front), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                }
            },
        }
    }
    if let Some(stage) = &stage {
        stage.hold_and_fade(Duration::from_millis(110), Duration::from_millis(130));
    }
    std::thread::sleep(Duration::from_millis(60));
    windows().for_each(|h| {
        genie::set_transitions(h, true);
    });
}

enum Ask {
    /// A click that began on the desktop, what was in front then, and what had the keyboard.
    Click { at: POINT, list: Option<isize>, front: isize, menu: bool },
    /// Everything back at once (setting off, Zima quits), then an answer.
    Finish(SyncSender<()>),
}

static WORKER: Lazy<Mutex<Option<Sender<Ask>>>> = Lazy::new(|| Mutex::new(None));

fn worker() -> Option<Sender<Ask>> {
    let mut slot = WORKER.lock();
    if slot.is_none() {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("zima-aside".into()).spawn(move || run(rx)).ok()?;
        *slot = Some(tx);
    }
    slot.clone()
}

/// A click on nothing: no icon got selected, and it closed no menu, neither Windows' nor one of Zima's.
fn on_empty_wallpaper(list: Option<isize>, front: isize, menu: bool) -> bool {
    const LVM_GETSELECTEDCOUNT: u32 = 0x1000 + 50;
    let front = HWND(front as *mut core::ffi::c_void);
    if menu || class_of(front) == "Windows.UI.Core.CoreWindow" {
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
            let clicked = now.edges.iter().find(|e| clicked != 0 && e.layer.hwnd.0 as isize == clicked).map(|e| e.of);
            if let Some(What::Icons(_)) = clicked {
                now.icons_back();
                done = Instant::now();
                away = (!now.members.is_empty()).then_some(now);
            } else if let Some(of) = clicked {
                // The clicked window comes back in front of the others.
                if let Some(i) = now.members.iter().position(|m| m.what == of) {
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
    }
}

/// Puts everything back, if anything is aside, and waits for it (2 s at most).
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
    // A menu open, Zima's own too, or an icon being renamed: this click only ends that.
    let menu = super::window_manager::held_open() || gui.flags.0 & (GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0 | GUI_SYSTEMMENUMODE.0) != 0 || (!gui.hwndFocus.is_invalid() && list.is_some() && class_of(gui.hwndFocus) == "Edit" && desktop_owns(gui.hwndFocus));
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
    repair_icons();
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
