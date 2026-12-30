//! The click on the wallpaper on Linux under X11: the same turn as `win32/aside.rs`, drawn by `tilt.rs`.
//!
//! The windows are minimized behind pictures of themselves. The desktop's icons are never switched off: a window with
//! the bare wallpaper on it covers them, and goes by itself if Zima ends. Everything drawn here needs the desktop's effects (a
//! compositor), which these desktops have on. Wayland lets no program see or minimize the windows of others: there,
//! nothing happens.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::time::{Duration, Instant};

use once_cell::sync::{Lazy, OnceCell};
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter};
use x11rb::COPY_DEPTH_FROM_PARENT;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::composite::ConnectionExt as _;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::tilt::{Area, Canvas, Picture, Pose, lift, lift_clear, stand};

const FADED: f32 = 0.7;
const POINTED_AT: f32 = 0.95;
const TURN: Duration = Duration::from_millis(460);

type Fail = Box<dyn std::error::Error>;

static APP: OnceCell<AppHandle> = OnceCell::new();

pub fn attach(app: AppHandle) {
    let _ = APP.set(app);
}

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _GTK_FRAME_EXTENTS,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_CLIENT_LIST_STACKING,
        _NET_CURRENT_DESKTOP,
        _NET_FRAME_EXTENTS,
        _NET_WM_ACTION_MINIMIZE,
        _NET_WM_ALLOWED_ACTIONS,
        _NET_WM_DESKTOP,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DIALOG,
        _NET_WM_WINDOW_TYPE_DND,
        _NET_WM_WINDOW_TYPE_DROPDOWN_MENU,
        _NET_WM_WINDOW_TYPE_MENU,
        _NET_WM_WINDOW_TYPE_NORMAL,
        _NET_WM_WINDOW_TYPE_POPUP_MENU,
        _NET_WORKAREA,
        _XROOTPMAP_ID,
        WM_CHANGE_STATE,
    }
}

struct X {
    conn: RustConnection,
    root: Window,
    depth: u8,
    atoms: Atoms,
    /// The visual with transparency, and its colours.
    argb: (Visualid, Colormap),
    compositor: Atom,
}

/// Whether a click on the wallpaper, and the cards on the desktop, can work in this session.
pub fn available() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none() && X::open().is_ok_and(|x| x.composited())
}

impl X {
    fn open() -> Result<X, Fail> {
        let (conn, n) = x11rb::connect(None)?;
        let screen = &conn.setup().roots[n];
        let (root, depth) = (screen.root, screen.root_depth);
        let visual = screen.allowed_depths.iter().filter(|d| d.depth == 32).flat_map(|d| &d.visuals).find(|v| v.class == VisualClass::TRUE_COLOR).ok_or("no transparency")?.visual_id;
        let atoms = Atoms::new(&conn)?.reply()?;
        let compositor = conn.intern_atom(false, format!("_NET_WM_CM_S{n}").as_bytes())?.reply()?.atom;
        let colours = conn.generate_id()?;
        conn.create_colormap(ColormapAlloc::NONE, colours, root, visual)?;
        conn.composite_query_version(0, 4)?.reply()?;
        conn.shape_query_version()?.reply()?;
        Ok(X { conn, root, depth, atoms, argb: (visual, colours), compositor })
    }

    fn composited(&self) -> bool {
        self.conn.get_selection_owner(self.compositor).ok().and_then(|c| c.reply().ok()).is_some_and(|o| o.owner != 0)
    }

    fn list(&self, window: Window, property: Atom) -> Vec<u32> {
        let reply = self.conn.get_property(false, window, property, AtomEnum::ANY, 0, 4096).ok().and_then(|c| c.reply().ok());
        reply.and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
    }

    fn one(&self, window: Window, property: Atom) -> u32 {
        self.list(window, property).first().copied().unwrap_or(0)
    }

    fn is(&self, window: Window, kinds: &[Atom]) -> bool {
        self.list(window, self.atoms._NET_WM_WINDOW_TYPE).first().is_some_and(|k| kinds.contains(k))
    }

    fn hidden(&self, window: Window) -> bool {
        self.list(window, self.atoms._NET_WM_STATE).contains(&self.atoms._NET_WM_STATE_HIDDEN)
    }

    fn exists(&self, window: Window) -> bool {
        self.conn.get_window_attributes(window).ok().is_some_and(|c| c.reply().is_ok())
    }

    fn shown(&self, window: Window) -> bool {
        self.conn.get_window_attributes(window).ok().and_then(|c| c.reply().ok()).is_some_and(|a| a.map_state == MapState::VIEWABLE)
    }

    fn ask(&self, window: Window, kind: Atom, data: [u32; 5]) -> Result<(), Fail> {
        self.conn.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ClientMessageEvent::new(32, window, kind, data))?;
        Ok(self.conn.flush()?)
    }

    /// The window the window manager put around this one, or itself.
    fn outer(&self, mut window: Window) -> Result<Window, Fail> {
        loop {
            let parent = self.conn.query_tree(window)?.reply()?.parent;
            if parent == self.root || parent == 0 {
                return Ok(window);
            }
            window = parent;
        }
    }

    /// Where a window is on the screen.
    fn place(&self, window: Window) -> Result<(i32, i32, i32, i32, u8), Fail> {
        let g = self.conn.get_geometry(window)?.reply()?;
        let at = self.conn.translate_coordinates(window, self.root, 0, 0)?.reply()?;
        Ok((at.dst_x as i32, at.dst_y as i32, g.width as i32, g.height as i32, g.depth))
    }

    fn image(&self, of: Drawable, x: i32, y: i32, w: i32, h: i32, opaque: bool) -> Result<Vec<u32>, Fail> {
        let data = self.conn.get_image(ImageFormat::Z_PIXMAP, of, x as i16, y as i16, w as u16, h as u16, !0)?.reply()?.data;
        if data.len() != (w * h * 4) as usize {
            return Err("unexpected picture".into());
        }
        let alpha = if opaque { 0xFF00_0000 } else { 0 };
        Ok(data.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]]) | alpha).collect())
    }

    /// What a window shows, whatever is in front of it: the part at (x, y) of it.
    fn picture(&self, outer: Window, depth: u8, (x, y, w, h): (i32, i32, i32, i32)) -> Result<Vec<u32>, Fail> {
        let pixmap = self.conn.generate_id()?;
        self.conn.composite_name_window_pixmap(outer, pixmap)?.check()?;
        let px = self.image(pixmap, x, y, w, h, depth != 32);
        self.conn.free_pixmap(pixmap)?;
        px
    }

    fn put(&self, into: Drawable, gc: Gcontext, depth: u8, px: &[u32], stride: usize, part: (usize, usize, usize, usize)) -> Result<(), Fail> {
        let (l, t, r, b) = part;
        if l >= r || t >= b {
            return Ok(());
        }
        let rows = ((self.conn.maximum_request_bytes() - 64) / ((r - l) * 4)).max(1);
        for from in (t..b).step_by(rows) {
            let to = (from + rows).min(b);
            let data: Vec<u8> = (from..to).flat_map(|y| &px[y * stride + l..y * stride + r]).flat_map(|p| p.to_le_bytes()).collect();
            self.conn.put_image(ImageFormat::Z_PIXMAP, into, gc, (r - l) as u16, (to - from) as u16, l as i16, from as i16, 0, depth, &data)?;
        }
        Ok(())
    }

    /// The monitor at a point.
    fn monitor(&self, x: i32, y: i32) -> Option<Area> {
        let all = self.conn.randr_get_monitors(self.root, true).ok()?.reply().ok()?.monitors;
        let of = |m: &x11rb::protocol::randr::MonitorInfo| Area { l: m.x as f32, t: m.y as f32, r: (m.x as i32 + m.width as i32) as f32, b: (m.y as i32 + m.height as i32) as f32 };
        all.iter().map(of).find(|m| inside(*m, x, y))
    }

    /// The part of it no panel keeps.
    fn free(&self, m: Area) -> Area {
        let all = self.list(self.root, self.atoms._NET_WORKAREA);
        let i = self.one(self.root, self.atoms._NET_CURRENT_DESKTOP) as usize * 4;
        let Some(&[x, y, w, h]) = all.get(i..i + 4).or(all.get(..4)).and_then(|a| a.first_chunk::<4>()) else { return m };
        let free = Area { l: m.l.max(x as f32), t: m.t.max(y as f32), r: m.r.min((x + w) as f32), b: m.b.min((y + h) as f32) };
        if free.w() > 100.0 && free.h() > 100.0 { free } else { m }
    }

    fn scale(&self) -> f32 {
        let text = self.conn.get_property(false, self.root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 16).ok().and_then(|c| c.reply().ok()).map(|r| r.value).unwrap_or_default();
        let dpi = String::from_utf8_lossy(&text).lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f32>().ok());
        (dpi.unwrap_or(96.0) / 96.0).clamp(1.0, 4.0)
    }

    /// The window that draws the desktop, inside and with what the window manager put around it.
    fn desktop(&self) -> Option<(Window, Window)> {
        let kind = [self.atoms._NET_WM_WINDOW_TYPE_DESKTOP];
        let children = |w| self.conn.query_tree(w).ok().and_then(|c| c.reply().ok()).map(|t| t.children).unwrap_or_default();
        let ours = std::process::id();
        for outer in children(self.root) {
            for w in std::iter::once(outer).chain(children(outer)) {
                if self.is(w, &kind) && self.one(w, self.atoms._NET_WM_PID) != ours && self.shown(w) {
                    return Some((w, outer));
                }
            }
        }
        None
    }

    /// Zima's cards are on this monitor: only then do the icons leave it to them.
    fn cards_on(&self, monitor: Area) -> bool {
        self.list(self.root, self.atoms._NET_CLIENT_LIST).into_iter().any(|w| {
            let name = || self.conn.get_property(false, w, self.atoms._NET_WM_NAME, AtomEnum::ANY, 0, 64).ok().and_then(|c| c.reply().ok()).map(|r| r.value).unwrap_or_default();
            self.one(w, self.atoms._NET_WM_PID) == std::process::id() && name() == b"Zima Widgets" && self.shown(w) && self.place(w).is_ok_and(|(x, y, w, h, _)| inside(monitor, x + w / 2, y + h / 2))
        })
    }

    /// The open windows of this monitor and workspace, front to back.
    fn windows(&self, monitor: Area) -> Vec<Found> {
        let a = &self.atoms;
        let workspace = self.one(self.root, a._NET_CURRENT_DESKTOP);
        let mut all = self.list(self.root, a._NET_CLIENT_LIST_STACKING);
        all.reverse();
        all.into_iter()
            .filter(|&w| {
                let on = self.list(w, a._NET_WM_DESKTOP).first().copied().unwrap_or(workspace);
                let kinds = self.list(w, a._NET_WM_WINDOW_TYPE);
                let can = self.list(w, a._NET_WM_ALLOWED_ACTIONS);
                let state = self.list(w, a._NET_WM_STATE);
                (on == workspace || on == u32::MAX)
                    && (kinds.is_empty() || kinds.contains(&a._NET_WM_WINDOW_TYPE_NORMAL))
                    && (can.is_empty() || can.contains(&a._NET_WM_ACTION_MINIMIZE))
                    && !state.contains(&a._NET_WM_STATE_HIDDEN)
                    && !state.contains(&a._NET_WM_STATE_SKIP_TASKBAR)
                    && self.one(w, a._NET_WM_PID) != std::process::id()
            })
            .filter_map(|id| self.found(id).ok())
            .filter(|f| inside(monitor, ((f.at.l + f.at.r) / 2.0) as i32, ((f.at.t + f.at.b) / 2.0) as i32))
            .collect()
    }

    fn found(&self, id: Window) -> Result<Found, Fail> {
        let outer = self.outer(id)?;
        let (x, y, w, h, depth) = self.place(outer)?;
        // Neither the shadow an app draws around itself nor the invisible border it is resized by is the window.
        let (cx, cy, cw, ch, _) = self.place(id)?;
        let around = |p| <[u32; 4]>::try_from(self.list(id, p)).ok().map(|e| e.map(|v| v as i32));
        let (l, t, r, b) = match (around(self.atoms._GTK_FRAME_EXTENTS), around(self.atoms._NET_FRAME_EXTENTS)) {
            (Some([l, r, t, b]), _) => (cx - x + l, cy - y + t, x + w - cx - cw + r, y + h - cy - ch + b),
            (None, Some([l, r, t, b])) => (cx - x - l, cy - y - t, x + w - cx - cw - r, y + h - cy - ch - b),
            _ => (0, 0, 0, 0),
        };
        let (l, t, r, b) = (l.max(0), t.max(0), r.max(0), b.max(0));
        let (w, h) = (w - l - r, h - t - b);
        if w < 8 || h < 8 {
            return Err("too small".into());
        }
        let at = Area { l: (x + l) as f32, t: (y + t) as f32, r: (x + l + w) as f32, b: (y + t + h) as f32 };
        Ok(Found { id, at, px: self.picture(outer, depth, (l, t, w, h)).unwrap_or_else(|_| vec![0xFF2A_2A31; (w * h) as usize]), size: (w as usize, h as usize) })
    }

    /// The desktop with its icons on this part of the screen, and, where they can't be told apart, the bare wallpaper.
    fn icons(&self, free: Area) -> Result<Icons, Fail> {
        let (desktop, outer) = self.desktop().ok_or("no desktop window")?;
        let (x, y, w, h, depth) = self.place(outer)?;
        let part = (free.l as i32, free.t as i32, free.w() as i32, free.h() as i32);
        if part.0 < x || part.1 < y || part.0 + part.2 > x + w || part.1 + part.3 > y + h {
            return Err("the desktop is not all here".into());
        }
        let with = self.picture(outer, depth, (part.0 - x, part.1 - y, part.2, part.3))?;
        let bare = if clear_glass(depth, &with) { None } else { Some(self.wallpaper(part)?) };
        Ok(Icons { desktop, with, bare, part })
    }

    /// The wallpaper as the desktop itself shares it with others.
    fn wallpaper(&self, (x, y, w, h): (i32, i32, i32, i32)) -> Result<Vec<u32>, Fail> {
        let pixmap = self.one(self.root, self.atoms._XROOTPMAP_ID);
        // XFCE before 4.18 names the screen itself: all that is on it, windows and icons included.
        if pixmap == 0 || pixmap == self.root {
            return Err("the desktop shares no wallpaper".into());
        }
        let g = self.conn.get_geometry(pixmap)?.reply()?;
        if x + w > g.width as i32 || y + h > g.height as i32 {
            return Err("another size".into());
        }
        self.image(pixmap, x, y, w, h, true)
    }
}

fn inside(a: Area, x: i32, y: i32) -> bool {
    x as f32 >= a.l && (x as f32) < a.r && y as f32 >= a.t && (y as f32) < a.b
}

/// A desktop window with nothing but icons on it: the wallpaper is drawn behind it.
fn clear_glass(depth: u8, px: &[u32]) -> bool {
    depth == 32 && px.iter().filter(|p| **p >> 24 == 0).count() * 2 > px.len()
}

struct Found {
    id: Window,
    at: Area,
    px: Vec<u32>,
    size: (usize, usize),
}

struct Icons {
    desktop: Window,
    with: Vec<u32>,
    bare: Option<Vec<u32>>,
    part: (i32, i32, i32, i32),
}

/// The desktop's icons, out of sight until this is dropped: a window of ours inside the desktop's own one covers them,
/// with the bare wallpaper on it, or see-through where the desktop is.
struct Hidden<'a> {
    x: &'a X,
    cover: Window,
}

/// That window, 0 without one.
static COVER: AtomicU32 = AtomicU32::new(0);

impl<'a> Hidden<'a> {
    fn new(x: &'a X, icons: &Icons) -> Result<Self, Fail> {
        let (l, t, w, h) = icons.part;
        let (dx, dy, _, _, depth) = x.place(icons.desktop)?;
        let cover = x.conn.generate_id()?;
        let mut how = CreateWindowAux::new().override_redirect(1).background_pixel(0);
        let mut picture = None;
        if let Some(bare) = &icons.bare {
            let (pixmap, gc) = (x.conn.generate_id()?, x.conn.generate_id()?);
            x.conn.create_pixmap(depth, pixmap, icons.desktop, w as u16, h as u16)?;
            x.conn.create_gc(gc, pixmap, &CreateGCAux::new())?;
            x.put(pixmap, gc, depth, bare, w as usize, (0, 0, w as usize, h as usize))?;
            how = CreateWindowAux::new().override_redirect(1).background_pixmap(pixmap);
            picture = Some((pixmap, gc));
        }
        x.conn.create_window(COPY_DEPTH_FROM_PARENT, cover, icons.desktop, (l - dx) as i16, (t - dy) as i16, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, 0, &how)?.check()?;
        COVER.store(cover, Ordering::SeqCst);
        let hidden = Hidden { x, cover };
        x.conn.map_window(cover)?;
        if let Some((pixmap, gc)) = picture {
            x.conn.free_gc(gc)?;
            x.conn.free_pixmap(pixmap)?;
        }
        x.conn.sync()?;
        Ok(hidden)
    }
}

impl Drop for Hidden<'_> {
    fn drop(&mut self) {
        COVER.store(0, Ordering::SeqCst);
        let _ = self.x.conn.destroy_window(self.cover);
        let _ = self.x.conn.sync();
    }
}

/// One of our windows, drawn px by px.
struct Layer<'a> {
    x: &'a X,
    window: Window,
    gc: Gcontext,
    px: Vec<u32>,
    at: (i32, i32),
    size: (usize, usize),
}

impl<'a> Layer<'a> {
    fn new(x: &'a X, r: Area, clickable: bool) -> Result<Self, Fail> {
        let at = (r.l.floor() as i32, r.t.floor() as i32);
        let size = ((r.r.ceil() as i32 - at.0).max(1) as usize, (r.b.ceil() as i32 - at.1).max(1) as usize);
        let (window, gc) = (x.conn.generate_id()?, x.conn.generate_id()?);
        let mut how = CreateWindowAux::new().override_redirect(1).background_pixel(0).border_pixel(0).colormap(x.argb.1);
        if clickable {
            how = how.event_mask(EventMask::BUTTON_RELEASE | EventMask::BUTTON_PRESS | EventMask::ENTER_WINDOW | EventMask::LEAVE_WINDOW);
        }
        x.conn.create_window(32, window, x.root, at.0 as i16, at.1 as i16, size.0 as u16, size.1 as u16, 0, WindowClass::INPUT_OUTPUT, x.argb.0, &how)?.check()?;
        x.conn.create_gc(gc, window, &CreateGCAux::new())?;
        // The kind compositors give no shadow.
        x.conn.change_property32(PropMode::REPLACE, window, x.atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[x.atoms._NET_WM_WINDOW_TYPE_DND])?;
        if !clickable {
            x.conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, window, 0, 0, &[])?;
        }
        Ok(Layer { x, window, gc, px: vec![0; size.0 * size.1], at, size })
    }

    fn canvas(&mut self) -> Canvas<'_> {
        Canvas { px: &mut self.px, w: self.size.0, at: (self.at.0 as f32, self.at.1 as f32) }
    }

    fn all(&self) -> (usize, usize, usize, usize) {
        (0, 0, self.size.0, self.size.1)
    }

    /// Waits for the X server: frames never pile up behind a slow one.
    fn present(&self, part: (usize, usize, usize, usize)) -> Result<(), Fail> {
        self.x.put(self.window, self.gc, 32, &self.px, self.size.0, part)?;
        Ok(self.x.conn.sync()?)
    }

    fn show(&self) -> Result<(), Fail> {
        self.x.conn.map_window(self.window)?;
        self.present(self.all())
    }

    fn raise(&self) {
        let _ = self.x.conn.configure_window(self.window, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
    }
}

impl Drop for Layer<'_> {
    fn drop(&mut self) {
        let _ = self.x.conn.free_gc(self.gc);
        let _ = self.x.conn.destroy_window(self.window);
        let _ = self.x.conn.sync();
    }
}

struct Member {
    /// None: the icons.
    window: Option<Window>,
    home: Pose,
    aside: Pose,
    picture: Picture,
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
}

/// Every picture over the free area, while they turn.
struct Stage<'a> {
    layer: Layer<'a>,
    drawn: (usize, usize, usize, usize),
}

impl<'a> Stage<'a> {
    fn new(x: &'a X, free: Area) -> Result<Self, Fail> {
        let layer = Layer::new(x, free, false)?;
        Ok(Stage { drawn: layer.all(), layer })
    }

    fn frame(&mut self, members: &[Member], p: f32, opacity: f32) -> Result<(), Fail> {
        let old = self.drawn;
        let mut canvas = self.layer.canvas();
        canvas.clear(old);
        let mut new = (usize::MAX, usize::MAX, 0, 0);
        for m in members.iter().rev() {
            m.draw(&mut canvas, p, (1.0 + (FADED - 1.0) * p) * opacity);
            let part = canvas.part(m.home.between(m.aside, p).bounds());
            new = (new.0.min(part.0), new.1.min(part.1), new.2.max(part.2), new.3.max(part.3));
        }
        self.drawn = new;
        self.layer.present((old.0.min(new.0), old.1.min(new.1), old.2.max(new.2), old.3.max(new.3)))
    }

    /// Turns away (`to_side`) or back.
    fn play(&mut self, members: &[Member], to_side: bool) -> Result<(), Fail> {
        let start = Instant::now();
        loop {
            let began = Instant::now();
            let t = (start.elapsed().as_secs_f32() / TURN.as_secs_f32()).min(1.0);
            let k = 1.0 - (1.0 - t).powi(3);
            self.frame(members, if to_side { k } else { 1.0 - k }, 1.0)?;
            if t >= 1.0 {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(16).saturating_sub(began.elapsed()));
        }
    }
}

struct Edge<'a> {
    layer: Layer<'a>,
    of: Option<Window>,
    /// Where its member stands.
    pose: Pose,
    lit: bool,
}

/// What is at the sides now: the windows front to back, then the icons.
struct Away<'a> {
    x: &'a X,
    members: Vec<Member>,
    edges: Vec<Edge<'a>>,
    hidden: Option<Hidden<'a>>,
    monitor: Area,
    free: Area,
    front: Window,
    /// Every window there was.
    known: Vec<Window>,
    checked: Instant,
}

fn wait(most: u64, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() && start.elapsed() < Duration::from_millis(most) {
        std::thread::sleep(Duration::from_millis(8));
    }
}

impl<'a> Away<'a> {
    fn go(x: &'a X, at: (i32, i32)) -> Result<Option<Self>, Fail> {
        if !x.composited() {
            return Ok(None);
        }
        let Some(monitor) = x.monitor(at.0, at.1) else { return Ok(None) };
        let (free, scale) = (x.free(monitor), x.scale());
        let found = x.windows(monitor);
        let icons = if x.cards_on(monitor) { x.icons(free).inspect_err(|e| eprintln!("desktop icons stay: {e}")).ok() } else { None };
        if found.is_empty() && icons.is_none() {
            return Ok(None);
        }
        // The screen as it is, in front: nobody sees what is changed under it.
        let mut stage = Stage::new(x, free)?;
        let (w, h) = stage.layer.size;
        stage.layer.px = x.image(x.root, free.l as i32, free.t as i32, w as i32, h as i32, true)?;
        stage.layer.show()?;
        for f in &found {
            x.ask(f.id, x.atoms.WM_CHANGE_STATE, [3, 0, 0, 0, 0])?; // ICCCM IconicState
        }
        wait(500, || found.iter().all(|f| x.hidden(f.id) || !x.exists(f.id)));
        let lifted = icons.and_then(|i| {
            let (w, h, room) = (i.part.2 as usize, i.part.3 as usize, (12.0 * scale) as usize);
            let groups = match &i.bare {
                Some(bare) => lift(&i.with, bare, w, h, room),
                None => lift_clear(&i.with, w, h, room),
            };
            let of = |(px, (l, t, w, h)): crate::tilt::Lifted| {
                let at = Area { l: free.l + l as f32, t: free.t + t as f32, r: free.l + (l + w) as f32, b: free.t + (t + h) as f32 };
                Some((Picture::new(w, h, px)?, Picture::glass(w, h, 20.0 * scale, 1.5 * scale)?, at))
            };
            if groups.is_empty() {
                eprintln!("desktop icons stay: none told apart from the wallpaper");
            }
            let groups = groups.into_iter().map(of).collect::<Option<Vec<_>>>().filter(|g| !g.is_empty())?;
            Some((Hidden::new(x, &i).ok()?, groups))
        });
        let (hidden, groups) = lifted.map_or((None, Vec::new()), |(h, g)| (Some(h), g));
        let places: Vec<Area> = groups.iter().map(|g| g.2).collect();
        let homes: Vec<Area> = found.iter().map(|f| f.at).collect();
        let (poses, turned) = stand(&homes, &places, free, scale);
        let mut members: Vec<Member> = found
            .into_iter()
            .zip(poses)
            .filter_map(|(f, (home, aside))| Some(Member { window: Some(f.id), home, aside, picture: Picture::of_window(f.size.0, f.size.1, f.px, 8.0 * scale)?, glass: None }))
            .collect();
        members.extend(groups.into_iter().zip(turned).map(|((picture, glass, _), (home, aside))| Member { window: None, home, aside, picture, glass: Some(glass) }));
        let mut away = Away { x, members, edges: Vec::new(), hidden, monitor, free, front: 0, known: Vec::new(), checked: Instant::now() };
        if away.members.is_empty() {
            return Ok(None);
        }
        away.tell_cards();
        stage.play(&away.members, true)?;
        // Back to front, so the window that was in front has its picture in front.
        for m in away.members.iter().rev() {
            let mut layer = Layer::new(x, m.aside.bounds(), true)?;
            m.draw(&mut layer.canvas(), 1.0, FADED);
            layer.show()?;
            away.edges.push(Edge { layer, of: m.window, pose: m.aside, lit: false });
        }
        std::thread::sleep(Duration::from_millis(34)); // the edges are on the screen before the stage goes
        drop(stage);
        away.front = x.one(x.root, x.atoms._NET_ACTIVE_WINDOW);
        away.known = x.list(x.root, x.atoms._NET_CLIENT_LIST);
        Ok(Some(away))
    }

    /// The cards keep clear of what stands at the sides of their screen (screen px, 0 when nothing does).
    fn tell_cards(&self) {
        let Some(app) = APP.get().filter(|_| self.x.cards_on(self.monitor)) else { return };
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for m in &self.members {
            let b = m.aside.bounds();
            if m.aside.left { left = left.max(b.r - self.free.l) } else { right = right.max(self.free.r - b.l) }
        }
        let _ = app.emit_to(crate::desktop_widgets::LABEL, "desk:aside", serde_json::json!({ "left": left, "right": right, "away": !self.members.is_empty() }));
    }

    /// The one under the pointer is brighter.
    fn light(&mut self, window: Window, lit: bool) {
        let Some(e) = self.edges.iter_mut().find(|e| e.layer.window == window && e.lit != lit) else { return };
        let Some(m) = self.members.iter().find(|m| m.aside == e.pose) else { return };
        e.lit = lit;
        let all = e.layer.all();
        let mut canvas = e.layer.canvas();
        canvas.clear(all);
        m.draw(&mut canvas, 1.0, if lit { POINTED_AT } else { FADED });
        let _ = e.layer.present(all);
    }

    /// Windows closed, or brought back another way (dock, Alt+Tab), leave the group.
    fn drop_returned(&mut self) {
        let (x, before) = (self.x, self.members.len());
        self.members.retain(|m| m.window.is_none_or(|w| x.exists(w) && x.hidden(w)));
        if self.members.len() != before {
            let members = &self.members;
            self.edges.retain(|e| members.iter().any(|m| m.window == e.of));
            self.tell_cards();
        }
    }

    /// Another window has come to the front (opened from the desktop, the dock, Alt+Tab…), or was opened: some window
    /// managers leave the keyboard where it was.
    fn new_in_front(&mut self) -> Option<Window> {
        let (x, a) = (self.x, &self.x.atoms);
        let front = x.one(x.root, a._NET_ACTIVE_WINDOW);
        let all = x.list(x.root, a._NET_CLIENT_LIST);
        let opened = all.iter().copied().filter(|w| !self.known.contains(w)).chain((front != self.front).then_some(front));
        let app = opened.filter(|w| *w != 0).find(|&w| {
            let kinds = x.list(w, a._NET_WM_WINDOW_TYPE);
            let app = kinds.is_empty() || kinds.contains(&a._NET_WM_WINDOW_TYPE_NORMAL) || kinds.contains(&a._NET_WM_WINDOW_TYPE_DIALOG);
            app && x.one(w, a._NET_WM_PID) != std::process::id() && x.shown(w)
        });
        self.front = front;
        self.known = all;
        app
    }

    /// Only the icons turn back, so they can be used.
    fn icons_back(&mut self) -> Result<(), Fail> {
        let (icons, windows): (Vec<_>, Vec<_>) = std::mem::take(&mut self.members).into_iter().partition(|m| m.window.is_none());
        self.members = windows;
        self.tell_cards();
        let mut stage = Stage::new(self.x, self.free)?;
        stage.frame(&icons, 1.0, 1.0)?;
        stage.layer.show()?;
        self.edges.retain(|e| e.of.is_some());
        stage.play(&icons, false)?;
        self.hidden = None;
        std::thread::sleep(Duration::from_millis(50));
        Ok(())
    }

    /// Everything back in its place. `turning`: shown turning; otherwise at once, `front` staying in front of them.
    fn back(mut self, turning: bool, front: Option<Window>) -> Result<(), Fail> {
        self.drop_returned();
        let members = std::mem::take(&mut self.members);
        self.tell_cards();
        let mut stage = if turning { Stage::new(self.x, self.free).ok() } else { None };
        if let Some(stage) = &mut stage {
            stage.frame(&members, 1.0, 1.0)?;
            stage.layer.show()?;
        }
        self.edges.clear();
        if let Some(stage) = &mut stage {
            // Whatever goes wrong with the pictures, the windows still come back.
            let _ = stage.play(&members, false);
        }
        self.hidden = None;
        let x = self.x;
        for w in members.iter().rev().filter_map(|m| m.window).chain(front) {
            x.ask(w, x.atoms._NET_ACTIVE_WINDOW, [2, x11rb::CURRENT_TIME, 0, 0, 0])?;
        }
        if let Some(stage) = &mut stage {
            wait(600, || members.iter().filter_map(|m| m.window).all(|w| !x.hidden(w)));
            stage.layer.raise();
            std::thread::sleep(Duration::from_millis(120)); // each app draws itself again
            for step in 1..=6 {
                stage.frame(&members, 0.0, 1.0 - step as f32 / 6.0)?;
                std::thread::sleep(Duration::from_millis(16));
            }
        }
        Ok(())
    }
}

enum Ask {
    /// A click on the empty wallpaper.
    Click((i32, i32)),
    /// Everything back at once (setting off, Zima quits), then an answer.
    Finish(SyncSender<()>),
}

static WORKER: Lazy<Mutex<Option<Sender<Ask>>>> = Lazy::new(|| Mutex::new(None));
static ENABLED: AtomicBool = AtomicBool::new(false);

fn run(asks: Receiver<Ask>) {
    // A lost connection to the X server takes its windows away; the next one starts afresh.
    while let Ok(x) = X::open() {
        match serve(&x, &asks) {
            Ok(()) => return,
            Err(err) => eprintln!("[zima] the turn to the side stopped: {err}"),
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    *WORKER.lock() = None;
}

fn serve(x: &X, asks: &Receiver<Ask>) -> Result<(), Fail> {
    let mut away: Option<Away> = None;
    let mut done = Instant::now() - Duration::from_secs(1);
    loop {
        let ask = if away.is_some() {
            match asks.recv_timeout(Duration::from_millis(30)) {
                Ok(ask) => Some(ask),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        } else {
            match asks.recv() {
                Ok(ask) => Some(ask),
                Err(_) => return Ok(()),
            }
        };
        match ask {
            // The second half of a double click changes nothing.
            Some(Ask::Click(at)) if done.elapsed() > Duration::from_millis(350) => {
                match away.take() {
                    Some(now) => now.back(true, None)?,
                    None if !super::window_manager::dock_in_use() => away = Away::go(x, at)?,
                    None => {}
                }
                done = Instant::now();
            }
            Some(Ask::Click(_)) | None => {}
            Some(Ask::Finish(answer)) => {
                if let Some(now) = away.take() {
                    now.back(false, None)?;
                }
                let _ = answer.send(());
            }
        }
        let mut clicked = None;
        while let Some(event) = x.conn.poll_for_event()? {
            match (event, &mut away) {
                (Event::ButtonRelease(e), _) if e.detail == 1 => clicked = Some(e.event),
                (Event::EnterNotify(e), Some(now)) => now.light(e.event, true),
                (Event::LeaveNotify(e), Some(now)) => now.light(e.event, false),
                _ => {}
            }
        }
        let Some(mut now) = away.take() else { continue };
        match clicked.and_then(|c| now.edges.iter().find(|e| e.layer.window == c)).map(|e| e.of) {
            Some(None) => {
                now.icons_back()?;
                done = Instant::now();
            }
            Some(of) => {
                // The clicked window comes back in front of the others.
                if let Some(i) = now.members.iter().position(|m| m.window == of) {
                    let m = now.members.remove(i);
                    now.members.insert(0, m);
                }
                now.back(true, None)?;
                done = Instant::now();
                continue;
            }
            None => {}
        }
        if let Some(front) = now.new_in_front() {
            now.back(false, Some(front))?;
            done = Instant::now();
            continue;
        }
        if now.checked.elapsed() > Duration::from_millis(240) {
            now.checked = Instant::now();
            let here = x.monitor(now.monitor.l as i32, now.monitor.t as i32).map(|m| x.free(m));
            if here != Some(now.free) || !x.composited() {
                now.back(false, None)?; // another resolution, or no more effects
                continue;
            }
            now.drop_returned();
        }
        away = (!now.members.is_empty()).then_some(now);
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

/// Settings › « Click the wallpaper to see the desktop ».
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::SeqCst);
    if !on {
        return finish();
    }
    let mut slot = WORKER.lock();
    if slot.is_some() || !available() {
        return;
    }
    let (tx, rx) = channel();
    *slot = Some(tx.clone());
    drop(slot);
    let _ = std::thread::Builder::new().name("zima-aside".into()).spawn(move || run(rx));
    let _ = std::thread::Builder::new().name("zima-wallpaper-click".into()).spawn(move || {
        if let Err(err) = listen(&tx) {
            eprintln!("[zima] clicks on the wallpaper are not seen any more: {err}");
        }
    });
}

/// Reads every click of the main button, and passes on the ones on the empty wallpaper. Nothing is held back from anyone.
fn listen(tx: &Sender<Ask>) -> Result<(), Fail> {
    let x = X::open()?;
    x.conn.xinput_xi_query_version(2, 2)?.reply()?;
    let mask = xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![xinput::XIEventMask::RAW_BUTTON_PRESS | xinput::XIEventMask::RAW_BUTTON_RELEASE] };
    x.conn.xinput_xi_select_events(x.root, &[mask])?.check()?;
    let mut press: Option<((i32, i32), Instant)> = None;
    loop {
        match x.conn.wait_for_event()? {
            Event::XinputRawButtonPress(e) if e.detail == 1 => press = if ENABLED.load(Ordering::SeqCst) { on_empty_wallpaper(&x).map(|at| (at, Instant::now())) } else { None },
            Event::XinputRawButtonRelease(e) if e.detail == 1 => {
                let Some((from, when)) = press.take() else { continue };
                let p = x.conn.query_pointer(x.root)?.reply()?;
                // Pressed and released on the spot; a longer way draws a selection box.
                if (p.root_x as i32 - from.0).abs() <= 4 && (p.root_y as i32 - from.1).abs() <= 4 && when.elapsed() < Duration::from_millis(600) && tx.send(Ask::Click(from)).is_err() {
                    return Ok(());
                }
            }
            _ => {}
        }
    }
}

/// The pointer, when it is on the wallpaper with no icon there, no key held and no menu open that this click only closes.
fn on_empty_wallpaper(x: &X) -> Option<(i32, i32)> {
    let p = x.conn.query_pointer(x.root).ok()?.reply().ok()?;
    let at = (p.root_x as i32, p.root_y as i32);
    if p.mask.intersects(KeyButMask::SHIFT | KeyButMask::CONTROL | KeyButMask::MOD1) {
        return None;
    }
    let a = &x.atoms;
    let menus = [a._NET_WM_WINDOW_TYPE_MENU, a._NET_WM_WINDOW_TYPE_POPUP_MENU, a._NET_WM_WINDOW_TYPE_DROPDOWN_MENU];
    if x.conn.query_tree(x.root).ok()?.reply().ok()?.children.into_iter().any(|w| x.is(w, &menus) && x.shown(w)) {
        return None;
    }
    let Some((_, outer)) = x.desktop() else { return (p.child == 0).then_some(at) };
    if p.child != outer {
        return None;
    }
    if COVER.load(Ordering::SeqCst) != 0 {
        return Some(at); // its icons are at the side
    }
    // Icons, and their names, are what differs from the bare wallpaper around the pointer. A desktop that shares no
    // wallpaper (KDE, XFCE before 4.18) can't be told: there, a click opens nothing aside.
    const AROUND: i32 = 12;
    let (l, t, w, h, depth) = x.place(outer).ok()?;
    let (from, to) = (((at.0 - AROUND).max(l), (at.1 - AROUND).max(t)), ((at.0 + AROUND).min(l + w), (at.1 + AROUND).min(t + h)));
    let part = (from.0, from.1, to.0 - from.0, to.1 - from.1);
    let px = x.picture(outer, depth, (part.0 - l, part.1 - t, part.2, part.3)).ok()?;
    if depth == 32 && px.iter().all(|p| *p >> 24 == 0) {
        return Some(at);
    }
    let bare = x.wallpaper(part).ok()?;
    same(&px, &bare).then_some(at)
}

/// The same picture, but for a few px.
fn same(a: &[u32], b: &[u32]) -> bool {
    let far = |a: u32, b: u32| (0..3).any(|c| ((a >> (c * 8)) & 0xFF).abs_diff((b >> (c * 8)) & 0xFF) > 12);
    a.iter().zip(b).filter(|(a, b)| far(**a, **b)).count() * 50 < a.len()
}
