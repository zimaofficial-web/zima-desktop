//! macOS and Linux counterpart of `win32/window_manager.rs`. The placement maths, modal windows and toasts are
//! the Windows code unchanged; showing the overlays and click-through use Tauri's own cross-platform calls, and
//! hit testing polls the cursor instead of a Win32 window procedure. Not yet here: auto-hide, hiding behind
//! fullscreen apps, reserving screen space and one dock per monitor.
#![allow(unused_variables, dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::AppState;
use crate::i18n::{Lang, Text, tr};

/// Logical px reserved above (bottom dock) or below (top dock) the pill for popovers & menus.
pub const POPOVER_SPACE: f64 = 470.0;


pub const EDGE_MARGIN: f64 = 10.0;


pub const TOAST_GAP: f64 = 12.0;


pub const TOAST_WIDTH: f64 = 440.0;


pub const TOAST_HEIGHT: f64 = 380.0;


pub const MAX_WIDTH_RATIO: f64 = 0.96;


/// Widest vertical dock column (large size: as thick as the 70 px bar) plus room for the hover lift, logical px.
pub const VERTICAL_THICKNESS: f64 = 80.0;


#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockEdge {
    Bottom,
    Top,
    Left,
    Right,
}

impl DockEdge {
    pub fn parse(s: &str) -> DockEdge {
        match s {
            "top" => DockEdge::Top,
            "left" => DockEdge::Left,
            "right" => DockEdge::Right,
            _ => DockEdge::Bottom,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            DockEdge::Bottom => "bottom",
            DockEdge::Top => "top",
            DockEdge::Left => "left",
            DockEdge::Right => "right",
        }
    }
    /// Left / right: the dock is a vertical column, like a taskbar docked to a side.
    pub fn vertical(self) -> bool {
        matches!(self, DockEdge::Left | DockEdge::Right)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockLayout {
    pub position: &'static str,
    pub dock_height: f64,
    pub popover_space: f64,
    pub edge_margin: f64,
    pub scale_factor: f64,
    pub monitor_name: Option<String>,
}

/// Physical-pixel rectangle (monitor bounds or a window placement).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Dock window placement: centered, 96% of the work-area width, flush with the chosen edge and
/// tall enough for the pill plus its popover space. `margin` is the pill's distance from the edge (logical px).
pub fn dock_geometry(monitor: MonitorRect, work_width: u32, scale: f64, dock_height: f64, margin: f64, edge: DockEdge) -> MonitorRect {
    if edge.vertical() {
        // A column 96 % of the monitor height, flush with its side; flyouts open toward the centre.
        let width = ((POPOVER_SPACE + VERTICAL_THICKNESS + margin) * scale).round();
        let height = (monitor.height as f64 * MAX_WIDTH_RATIO).round();
        let x = match edge {
            DockEdge::Left => monitor.x as f64,
            _ => monitor.x as f64 + monitor.width as f64 - width,
        };
        let y = monitor.y as f64 + (monitor.height as f64 - height) / 2.0;
        return MonitorRect { x: x.round() as i32, y: y.round() as i32, width: width as u32, height: height as u32 };
    }
    let width = (work_width as f64 * MAX_WIDTH_RATIO).round();
    let height = ((POPOVER_SPACE + dock_height + margin) * scale).round();
    let x = monitor.x as f64 + (monitor.width as f64 - width) / 2.0;
    let y = match edge {
        DockEdge::Top => monitor.y as f64,
        _ => monitor.y as f64 + monitor.height as f64 - height,
    };
    MonitorRect { x: x.round() as i32, y: y.round() as i32, width: width as u32, height: height as u32 }
}

/// « Pleine largeur »: a top / bottom dock window spans the whole monitor width so its bar reaches both sides.
pub fn full_span(g: MonitorRect, monitor: MonitorRect, full: bool) -> MonitorRect {
    if full { MonitorRect { x: monitor.x, width: monitor.width, ..g } } else { g }
}

/// Toast window placement:`TOAST_GAP` above a bottom dock (toasts stack upward) or below a top
/// dock (toasts stack downward). `margin` is the dock's distance from its edge.
pub fn toast_geometry(monitor: MonitorRect, scale: f64, dock_height: f64, margin: f64, edge: DockEdge) -> MonitorRect {
    let width = (TOAST_WIDTH * scale).round();
    let height = (TOAST_HEIGHT * scale).round();
    let pill_extent = (margin + dock_height + TOAST_GAP) * scale;
    if edge.vertical() {
        // Bottom corner beside the column (toasts stack upward).
        let beside = (margin + VERTICAL_THICKNESS + TOAST_GAP) * scale;
        let x = match edge {
            DockEdge::Left => monitor.x as f64 + beside,
            _ => monitor.x as f64 + monitor.width as f64 - beside - width,
        };
        let y = monitor.y as f64 + monitor.height as f64 - EDGE_MARGIN * scale - height;
        return MonitorRect { x: x.round() as i32, y: y.round() as i32, width: width as u32, height: height as u32 };
    }
    let x = monitor.x as f64 + (monitor.width as f64 - width) / 2.0;
    let y = match edge {
        DockEdge::Top => monitor.y as f64 + pill_extent,
        _ => monitor.y as f64 + monitor.height as f64 - pill_extent - height,
    };
    MonitorRect { x: x.round() as i32, y: y.round() as i32, width: width as u32, height: height as u32 }
}

/// Edge a vertical drag snaps to: the half of the monitor the cursor is released in.
pub fn edge_for_cursor(cursor_y: f64, monitor: MonitorRect) -> DockEdge {
    if cursor_y < monitor.y as f64 + monitor.height as f64 / 2.0 { DockEdge::Top } else { DockEdge::Bottom }
}

fn pick_monitor(app: &AppHandle, preferred: Option<&str>) -> Option<Monitor> {
    let monitors = app.available_monitors().unwrap_or_default();
    if let Some(name) = preferred {
        if let Some(m) = monitors.iter().find(|m| m.name().map(|n| n == name).unwrap_or(false)) {
            return Some(m.clone());
        }
    }
    app.primary_monitor().ok().flatten().or_else(|| monitors.into_iter().next())
}

/// The main dock is "dock"; « Dock sur tous les écrans » adds "dock-1", "dock-2"… one per other monitor.
pub fn is_dock_label(label: &str) -> bool {
    label == "dock" || label.starts_with("dock-")
}

/// The extra docks that exist right now.
pub fn extra_docks(app: &AppHandle) -> Vec<WebviewWindow> {
    app.webview_windows().into_iter().filter(|(l, _)| l.starts_with("dock-")).map(|(_, w)| w).collect()
}

/// Send an event to every dock (main + extra).
pub fn emit_to_docks<S: serde::Serialize + Clone>(app: &AppHandle, event: &str, payload: S) {
    for label in app.webview_windows().into_keys().filter(|l| is_dock_label(l)) {
        let _ = app.emit_to(label.as_str(), event, payload.clone());
    }
}

/// Physical px within which an overlay keeps its place: a relayout (toast built, overlay ready, settings saved) often
/// asks for the rect the window already has, and tao re-sizes and invalidates the window on every call, a visible
/// blink of the transparent dock.
const LAYOUT_DEADBAND: i32 = 2;


/// Is `target` within `LAYOUT_DEADBAND` of where the window is (position and size)?
fn same_place(current: MonitorRect, target: MonitorRect) -> bool {
    let close = |a: i64, b: i64| (a - b).abs() < LAYOUT_DEADBAND as i64;
    close(current.x.into(), target.x.into())
        && close(current.y.into(), target.y.into())
        && close(current.width.into(), target.width.into())
        && close(current.height.into(), target.height.into())
}

/// Move / resize an overlay, unless it already sits there (`LAYOUT_DEADBAND`).
/// Set for the layout pass of `on_overlay_configured`: tao already reports the size asked for, while GTK kept the
/// window at its mapped size, so the « already there » shortcut would keep it wrong.
static FORCE_PLACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn place(window: &WebviewWindow, g: MonitorRect) {
    let forced = FORCE_PLACE.load(std::sync::atomic::Ordering::Relaxed);
    if let (false, Ok(pos), Ok(size)) = (forced, window.outer_position(), window.outer_size()) {
        if same_place(MonitorRect { x: pos.x, y: pos.y, width: size.width, height: size.height }, g) {
            return;
        }
    }
    // GTK pins a non-resizable window's min and max size to its first size, so a dock moved to a side stayed 1200 px
    // wide and ran off the right edge. Our windows have no frame, so « resizable » only lets us resize them.
    #[cfg(target_os = "linux")]
    if !window.is_resizable().unwrap_or(true) {
        let _ = window.set_resizable(true);
    }
    // Move first: landing on a monitor with another scale makes tao rescale the window (WM_DPICHANGED), so a size
    // set before the move came out 1.25x / 0.8x on mixed-DPI setups. The second move corrects the suggested rect.
    let _ = window.set_position(PhysicalPosition::new(g.x, g.y));
    let _ = window.set_size(PhysicalSize::new(g.width, g.height));
    let _ = window.set_position(PhysicalPosition::new(g.x, g.y));
}

/// Re-layout and broadcast `dock:position-changed` + `dock:layout`.
pub fn relayout_and_broadcast(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    crate::desktop_widgets::fit_linux(app);
    if let Some(layout) = layout_windows(app) {
        let _ = app.emit("dock:position-changed", layout.position);
        let _ = app.emit("dock:layout", &layout);
    }
}

/// Called when a vertical dock drag ends: pick the monitor under the cursor and the nearest edge.
pub fn snap_to_cursor(app: &AppHandle) -> Option<DockEdge> {
    let cursor = app.cursor_position().ok()?;
    let monitor = app.monitor_from_point(cursor.x, cursor.y).ok().flatten()?;
    let rect = MonitorRect { x: monitor.position().x, y: monitor.position().y, width: monitor.size().width, height: monitor.size().height };
    let edge = edge_for_cursor(cursor.y, rect);
    {
        let state = app.state::<AppState>();
        let mut settings = state.settings.write();
        settings.position = edge.as_str().to_string();
        settings.monitor = monitor.name().cloned();
        let _ = settings.save(&state.db);
    }
    relayout_and_broadcast(app);
    Some(edge)
}

/// Logical size and localized title of a lazily created modal window.
pub fn modal_spec(label: &str, lang: Lang) -> Option<(f64, f64, &'static str)> {
    match label {
        "picker" => Some((920.0, 640.0, tr(lang, Text::PickerTitle))),
        "settings" => Some((1000.0, 680.0, tr(lang, Text::SettingsTitle))),
        // The Setup Wizard's copy is English by design (it previews the language picked on slide 1).
        "setup" => Some((760.0, 640.0, "Zima Setup")),
        // Music tile detached from the dock (« Détacher »): dragged anywhere, position kept by the page.
        "mini-player" => Some((330.0, 60.0, "Zima Music")),
        _ => None,
    }
}

/// App URL of a modal window; `tab` (settings only) is restricted to a plain identifier.
pub fn modal_url(label: &str, tab: Option<&str>) -> String {
    let mut url = format!("index.html?window={label}");
    if let Some(tab) = tab.filter(|t| !t.is_empty() && t.len() <= 32 && t.chars().all(|c| c.is_ascii_alphanumeric())) {
        url.push_str("&tab=");
        url.push_str(tab);
    }
    url
}

/// WebView2 refuses to create a webview whose browser arguments differ from the ones its
/// user-data folder was first opened with, so runtime-created windows reuse the dock's verbatim.
pub fn shared_browser_args(app: &AppHandle) -> Option<String> {
    app.config().app.windows.iter().find_map(|w| w.additional_browser_args.clone())
}

fn center_and_show(app: &AppHandle, window: &WebviewWindow) {
    // GTK reports a 0×0 size until the window is shown, so show first, then centre on the chosen screen.
    let _ = window.show();
    let _ = window.unminimize();
    let preferred = app.state::<AppState>().settings.read().monitor.clone();
    if let Some(monitor) = pick_monitor(app, preferred.as_deref()) {
        if let Ok(size) = window.outer_size().and_then(|s| if s.width == 0 { window.inner_size() } else { Ok(s) }) {
            let work = monitor.work_area();
            let x = work.position.x as f64 + (work.size.width as f64 - size.width as f64).max(0.0) / 2.0;
            let y = work.position.y as f64 + (work.size.height as f64 - size.height as f64).max(0.0) / 2.0;
            let _ = window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
        }
    }
    let _ = window.set_focus();
}

/// Show the picker / settings window, creating it on demand. Neither window exists while closed:
/// each WebView2 instance costs tens of MB, so they are destroyed on close (`close_modal`) and
/// only `dock` + `toast` stay resident.
///
/// Must not be called from a synchronous command: creating a window from the IPC thread
/// deadlocks on Windows. Async commands and the main thread (tray menu) are fine.
pub fn open_modal(app: &AppHandle, label: &str, tab: Option<&str>) -> Result<(), String> {
    let lang = Lang::parse(&app.state::<AppState>().settings.read().language);
    let (width, height, title) = modal_spec(label, lang).ok_or_else(|| format!("window '{label}' cannot be opened"))?;
    if let Some(window) = app.get_webview_window(label) {
        if let Some(tab) = tab {
            let _ = app.emit_to(label, "settings:navigate", tab);
        }
        center_and_show(app, &window);
        return Ok(());
    }
    // Two calls racing here (a dock reload re-opening the mini player while a click opens it) both saw
    // no window and built one each: the second became an orphan stuck on screen. One build per label.
    static BUILDING: Lazy<Mutex<Vec<String>>> = Lazy::new(|| Mutex::new(Vec::new()));
    {
        let mut building = BUILDING.lock();
        if building.iter().any(|l| l == label) {
            return Ok(());
        }
        building.push(label.to_string());
    }
    let result = build_modal(app, label, tab, width, height, title);
    BUILDING.lock().retain(|l| l != label);
    result
}

fn build_modal(app: &AppHandle, label: &str, tab: Option<&str>, width: f64, height: f64, title: &str) -> Result<(), String> {
    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(modal_url(label, tab).into()))
        .title(title)
        .inner_size(width, height)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .visible(false);
    if let Some(args) = shared_browser_args(app) {
        builder = builder.additional_browser_args(&args);
    }
    let window = builder.build().map_err(|e| format!("could not create the {label} window: {e}"))?;
    crate::app_icon::apply_to(&window);
    if label == "settings" {
        track_panel(&window.as_ref().window());
    }
    center_and_show(app, &window);
    Ok(())
}

/// Destroy a modal window (its webview and renderer go with it).
pub fn close_modal(app: &AppHandle, label: &str) -> Result<(), String> {
    if modal_spec(label, Lang::Fr).is_none() {
        return Err(format!("window '{label}' cannot be closed"));
    }
    match app.get_webview_window(label) {
        Some(window) => window.destroy().map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

struct ToastSlot {
    pending: Vec<serde_json::Value>,
    /// The page listens for `toast:push`: emit directly.
    live: bool,
}

static TOAST: Lazy<Mutex<ToastSlot>> = Lazy::new(|| Mutex::new(ToastSlot { pending: Vec::new(), live: false }));


/// Overlays are hidden behind a fullscreen app: a toast window created now stays hidden too.
static OVERLAYS_HIDDEN: AtomicBool = AtomicBool::new(false);


/// Show a toast (any thread). Creates the toast window when there is none.
/// The dock is hidden behind a fullscreen app (not just slid away by auto-hide).
pub fn overlays_hidden() -> bool {
    OVERLAYS_HIDDEN.load(Ordering::SeqCst)
}

pub fn push_toast(app: &AppHandle, spec: serde_json::Value) {
    {
        let mut slot = TOAST.lock();
        if slot.live {
            let _ = app.emit("toast:push", spec);
            return;
        }
        slot.pending.push(spec);
    }
    let h = app.clone();
    // Creating a window from the IPC thread deadlocks on Windows: always from the main thread.
    let _ = app.run_on_main_thread(move || build_toast_window(&h));
}

fn build_toast_window(app: &AppHandle) {
    // Still there (closing): `on_toast_destroyed` rebuilds it for the pending toasts.
    if app.get_webview_window("toast").is_some() {
        return;
    }
    let mut builder = WebviewWindowBuilder::new(app, "toast", WebviewUrl::App("index.html?window=toast".into()))
        .title("Zima notifications")
        .inner_size(440.0, 380.0)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(false)
        .visible(false);
    if let Some(args) = shared_browser_args(app) {
        builder = builder.additional_browser_args(&args);
    }
    match builder.build() {
        Ok(window) => {
            layout_windows(app);
            prepare_overlay(&window);
        }
        Err(err) => eprintln!("[zima] could not create the toast window: {err}"),
    }
}

/// The toast page registered its `toast:push` listener: hand it what arrived meanwhile.
pub fn toast_take_pending() -> Vec<serde_json::Value> {
    let mut slot = TOAST.lock();
    slot.live = true;
    std::mem::take(&mut slot.pending)
}

/// The last toast faded: destroy the window, unless a toast is waiting for it.
pub fn toast_idle(app: &AppHandle) {
    {
        let mut slot = TOAST.lock();
        if !slot.pending.is_empty() {
            return;
        }
        slot.live = false;
    }
    if let Some(window) = app.get_webview_window("toast") {
        let _ = window.destroy();
    }
}

/// The main dock's page reported once (`overlay_ready`): the taskbar mode is applied from then on.
static DOCK_REPORTED: AtomicBool = AtomicBool::new(false);


/// True on the main dock page's first report only.
pub fn first_dock_report() -> bool {
    !DOCK_REPORTED.swap(true, Ordering::SeqCst)
}

pub fn dock_reported() -> bool {
    DOCK_REPORTED.load(Ordering::SeqCst)
}

/// Overlays whose webview has painted its first frame (see `mark_overlay_ready`).
static OVERLAY_READY: Lazy<Mutex<Vec<String>>> = Lazy::new(|| Mutex::new(Vec::new()));


/// Rect in CSS px relative to the webview's top-left: [x, y, w, h].
pub type HitRect = [f64; 4];


/// Position dock + toast windows for the current settings. Returns the layout sent to webviews.
pub fn layout_windows(app: &AppHandle) -> Option<DockLayout> {
    let state = app.state::<AppState>();
    let settings = state.settings.read().clone();
    let monitor = pick_monitor(app, settings.monitor.as_deref())?;
    let scale = monitor.scale_factor();
    let work = monitor.work_area();
    let mon_pos = monitor.position();
    let mon_size = monitor.size();
    let edge = DockEdge::parse(&settings.position);
    let dock_h = settings.dock_height();
    let margin = settings.edge_offset();
    let monitor_rect = MonitorRect { x: mon_pos.x, y: mon_pos.y, width: mon_size.width, height: mon_size.height };
    if let Some(dock) = app.get_webview_window("dock") {
        place(&dock, full_span(dock_geometry(monitor_rect, work.size.width, scale, dock_h, margin, edge), monitor_rect, settings.full_bar()));
    }
    if let Some(toast) = app.get_webview_window("toast") {
        place(&toast, toast_geometry(monitor_rect, scale, dock_h, margin, edge));
    }
    Some(DockLayout {
        position: edge.as_str(),
        dock_height: dock_h,
        popover_space: POPOVER_SPACE,
        edge_margin: margin,
        scale_factor: scale,
        monitor_name: monitor.name().cloned(),
    })
}

/// One-time setup before an overlay window is first shown. Nothing here: GTK cannot make a window that was never
/// shown click-through (tao unwraps its missing GDK window), so `show_no_activate` does it right after showing.
pub fn prepare_overlay(window: &WebviewWindow) {}

/// Called once the webview painted: the overlay is placed, then shown.
pub fn mark_overlay_ready(app: &AppHandle, label: &str) {
    #[cfg(target_os = "linux")]
    if label == crate::desktop_widgets::LABEL {
        return crate::desktop_widgets::show_linux(app);
    }
    if !is_dock_label(label) && label != "toast" {
        return;
    }
    {
        let mut ready = OVERLAY_READY.lock();
        if ready.iter().any(|l| l == label) {
            return;
        }
        ready.push(label.to_string());
    }
    layout_windows(app);
    if let Some(window) = app.get_webview_window(label) {
        show_no_activate(&window);
    }
    #[cfg(target_os = "linux")]
    AWAIT_CONFIGURE.lock().push(label.to_string());
}

/// Overlays shown but not yet configured by the X server / compositor (see `on_overlay_configured`).
#[cfg(target_os = "linux")]
static AWAIT_CONFIGURE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// First Moved / Resized of an overlay after it was shown. On its first configure event tao makes the window
/// non-resizable again, which pins GTK's size to what it was mapped at (the 1200 px of tauri.conf.json): a dock saved
/// on a side came up too wide, off the right edge. Place it once more, for real, now that nothing will undo it.
#[cfg(target_os = "linux")]
pub fn on_overlay_configured(window: &tauri::Window) {
    {
        let mut waiting = AWAIT_CONFIGURE.lock();
        let Some(i) = waiting.iter().position(|l| l == window.label()) else { return };
        waiting.remove(i);
    }
    FORCE_PLACE.store(true, std::sync::atomic::Ordering::Relaxed);
    layout_windows(window.app_handle());
    FORCE_PLACE.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Show an overlay above other windows. No-op for an overlay whose webview has not painted yet.
pub fn show_no_activate(window: &WebviewWindow) {
    if !OVERLAY_READY.lock().iter().any(|l| l == window.label()) {
        return;
    }
    let _ = window.show();
    let _ = window.set_always_on_top(true);
    // Click-through until the hit-test thread finds the cursor over content.
    let _ = window.set_ignore_cursor_events(true);
    if let Some(entry) = HIT_REGIONS.lock().get_mut(window.label()) {
        entry.interactive = Some(false);
    }
}

/// The toast window is gone: forget its state, rebuild it for toasts pushed meanwhile.
pub fn on_toast_destroyed(app: &AppHandle) {
    OVERLAY_READY.lock().retain(|l| l != "toast");
    HIT_REGIONS.lock().remove("toast");
    let again = {
        let mut slot = TOAST.lock();
        slot.live = false;
        !slot.pending.is_empty()
    };
    if again {
        build_toast_window(app);
    }
}

pub fn on_modal_destroyed(label: &str) {
    HIT_REGIONS.lock().remove(label);
    super::telemetry::set_demand(label, false);
}

// ---------------------------------------------------------------------------------------------
// Click-through hit testing: the overlays take the mouse only where the page drew something.
// ---------------------------------------------------------------------------------------------

struct HitEntry {
    window: WebviewWindow,
    rects: Vec<HitRect>,
    capture_all: bool,
    css_width: f64,
    hold: bool,
    /// Last state applied with `set_ignore_cursor_events` (`Some(true)` = takes the mouse).
    interactive: Option<bool>,
}

static HIT_REGIONS: Lazy<Mutex<HashMap<String, HitEntry>>> = Lazy::new(|| Mutex::new(HashMap::new()));
static HIT_THREAD_STARTED: AtomicBool = AtomicBool::new(false);
const HIT_TEST_EVERY: Duration = Duration::from_millis(33);

/// The pointer is on a Zima window's interactive area, or one holds a flyout / menu / text field open.
pub fn dock_in_use() -> bool {
    HIT_REGIONS.lock().values().any(|e| e.hold || e.interactive == Some(true))
}

pub fn set_hit_regions(window: WebviewWindow, rects: Vec<HitRect>, capture_all: bool, hold: bool, css_width: f64) {
    let label = window.label().to_string();
    let mut map = HIT_REGIONS.lock();
    let entry = map.entry(label).or_insert(HitEntry { window: window.clone(), rects: Vec::new(), capture_all: false, css_width, hold: false, interactive: None });
    entry.rects = rects;
    entry.capture_all = capture_all;
    entry.css_width = css_width;
    entry.hold = hold;
    let shown = OVERLAY_READY.lock().iter().any(|l| l == window.label()) || !(is_dock_label(window.label()) || window.label() == "toast");
    if shown && capture_all && entry.interactive != Some(true) {
        let _ = entry.window.set_ignore_cursor_events(false);
        entry.interactive = Some(true);
    }
}

fn hit_test_tick(app: &AppHandle) {
    let Ok(cursor) = app.cursor_position() else { return };
    let ready = OVERLAY_READY.lock().clone();
    // Copy what is needed and let go of the lock: window positions are answered by the main thread, which may
    // itself be waiting for HIT_REGIONS in `set_hit_regions` (holding it here froze the whole app).
    let entries: Vec<(String, WebviewWindow, Vec<HitRect>, bool, f64)> = HIT_REGIONS
        .lock()
        .iter()
        // Overlays not shown yet (see `prepare_overlay`) are left alone; modal windows always take the mouse.
        .filter(|(label, _)| !((is_dock_label(label) || label.as_str() == "toast") && !ready.contains(label)))
        .map(|(label, e)| (label.clone(), e.window.clone(), e.rects.clone(), e.capture_all, e.css_width))
        .collect();
    for (label, window, rects, capture_all, css_width) in entries {
        let inside = capture_all || {
            match (window.inner_position(), window.inner_size()) {
                (Ok(pos), Ok(size)) => {
                    let scale = if css_width > 0.0 { size.width as f64 / css_width } else { 1.0 };
                    let (x, y) = (cursor.x - pos.x as f64, cursor.y - pos.y as f64);
                    rects.iter().any(|r| x >= r[0] * scale && y >= r[1] * scale && x < (r[0] + r[2]) * scale && y < (r[1] + r[3]) * scale)
                }
                _ => false,
            }
        };
        let changed = match HIT_REGIONS.lock().get_mut(&label) {
            Some(entry) if entry.interactive != Some(inside) => {
                entry.interactive = Some(inside);
                true
            }
            _ => false,
        };
        if changed {
            let _ = window.set_ignore_cursor_events(!inside);
        }
    }
}

static HIT_APP: Lazy<Mutex<Option<AppHandle>>> = Lazy::new(|| Mutex::new(None));

/// Called from setup with the app handle stored by `start_fullscreen_watch` (both run once at startup).
pub fn start_hit_testing() {
    if HIT_THREAD_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("zima-hittest".into()).spawn(|| loop {
        if let Some(app) = HIT_APP.lock().clone() {
            hit_test_tick(&app);
        }
        std::thread::sleep(HIT_TEST_EVERY);
    });
}

/// No fullscreen detection yet on macOS / Linux: this only hands the app to the hit-test thread.
pub fn start_fullscreen_watch(app: AppHandle) {
    *HIT_APP.lock() = Some(app);
}

pub fn notify_foreground_changed() {}

/// Alt+Space / the search hotkey: open search in the main dock.
pub fn summon_search(app: &AppHandle) {
    if let Some(dock) = app.get_webview_window("dock") {
        let _ = dock.set_focus();
    }
    let _ = app.emit("search:summon", "dock".to_string());
}

/// No glass capture behind the Start menu or Settings yet.
pub fn set_menu_backdrop(app: &AppHandle, rect: Option<[f64; 4]>, css_width: f64) {}

pub fn track_panel(window: &tauri::Window) {}

pub fn diagnostics(app: &AppHandle) -> serde_json::Value {
    let hits = HIT_REGIONS.lock();
    let windows: Vec<serde_json::Value> = app
        .webview_windows()
        .into_iter()
        .map(|(label, w)| {
            let pos = w.outer_position().ok().map(|p| [p.x, p.y]);
            let size = w.outer_size().ok().map(|s| [s.width, s.height]);
            let hit = hits.get(&label).map(|e| serde_json::json!({ "rects": e.rects.len(), "captureAll": e.capture_all, "interactive": e.interactive }));
            serde_json::json!({ "label": label, "visible": w.is_visible().unwrap_or(false), "position": pos, "size": size, "hit": hit })
        })
        .collect();
    serde_json::json!({ "windows": windows })
}
