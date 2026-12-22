//! Open windows on Linux under X11 (Linux Mint, XFCE, Cinnamon, MATE, KDE and Ubuntu's « Xorg » sessions), read and
//! driven the way any taskbar does it: the EWMH properties the window manager keeps on the root window.
//!
//! On a Wayland session only the apps still running through XWayland are listed: Wayland lets no ordinary program see
//! the others. Without an X server every call returns nothing or an error.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt, EventMask, Window};
use x11rb::rust_connection::RustConnection;

use super::app_search;
use super::apps_enum::{AppEntry, AppWindow, Pin};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_CLIENT_LIST,
        _NET_ACTIVE_WINDOW,
        _NET_CLOSE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_ICON,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WM_WINDOW_TYPE_TOOLBAR,
        _NET_WM_WINDOW_TYPE_MENU,
        _NET_WM_WINDOW_TYPE_SPLASH,
        _NET_WM_WINDOW_TYPE_NOTIFICATION,
        UTF8_STRING,
        WM_CHANGE_STATE,
    }
}

struct X {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}

impl X {
    fn open() -> Option<X> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
        Some(X { conn, root, atoms })
    }

    fn list(&self, window: Window, property: u32) -> Vec<u32> {
        let reply = self.conn.get_property(false, window, property, AtomEnum::ANY, 0, 4096).ok().and_then(|c| c.reply().ok());
        reply.and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
    }

    fn text(&self, window: Window, property: u32) -> Option<String> {
        let reply = self.conn.get_property(false, window, property, AtomEnum::ANY, 0, 1024).ok()?.reply().ok()?;
        (!reply.value.is_empty()).then(|| String::from_utf8_lossy(&reply.value).into_owned())
    }

    fn active(&self) -> Window {
        self.list(self.root, self.atoms._NET_ACTIVE_WINDOW).first().copied().unwrap_or(0)
    }

    fn pid(&self, window: Window) -> u32 {
        self.list(window, self.atoms._NET_WM_PID).first().copied().unwrap_or(0)
    }

    /// The windows a taskbar shows, oldest first: no panels, menus or splash screens, and none of Zima's own.
    fn windows(&self) -> Vec<Found> {
        let a = &self.atoms;
        let hidden_types = [a._NET_WM_WINDOW_TYPE_DESKTOP, a._NET_WM_WINDOW_TYPE_DOCK, a._NET_WM_WINDOW_TYPE_TOOLBAR, a._NET_WM_WINDOW_TYPE_MENU, a._NET_WM_WINDOW_TYPE_SPLASH, a._NET_WM_WINDOW_TYPE_NOTIFICATION];
        self.list(self.root, a._NET_CLIENT_LIST)
            .into_iter()
            .filter_map(|id| {
                let state = self.list(id, a._NET_WM_STATE);
                let pid = self.pid(id);
                if pid == std::process::id() || state.contains(&a._NET_WM_STATE_SKIP_TASKBAR) || self.list(id, a._NET_WM_WINDOW_TYPE).iter().any(|t| hidden_types.contains(t)) {
                    return None;
                }
                let class = self.text(id, AtomEnum::WM_CLASS.into()).unwrap_or_default();
                let mut parts = class.split('\0');
                let instance = parts.next().unwrap_or_default().to_string();
                let class = parts.next().filter(|c| !c.is_empty()).unwrap_or(&instance).to_string();
                let title = self.text(id, a._NET_WM_NAME).or_else(|| self.text(id, AtomEnum::WM_NAME.into())).unwrap_or_default();
                Some(Found { id, title, instance, class, pid, minimized: state.contains(&a._NET_WM_STATE_HIDDEN) })
            })
            .collect()
    }

    /// Asks the window manager, as a taskbar (source indication 2: a direct user action).
    fn ask(&self, window: Window, kind: u32, data: [u32; 5]) -> Result<(), String> {
        let event = ClientMessageEvent::new(32, window, kind, data);
        self.conn.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, event).map_err(|e| e.to_string())?;
        self.conn.flush().map_err(|e| e.to_string())
    }

    /// The window's own icon, for an app without a launcher entry: the smallest one of at least 64 px, else the largest.
    fn icon_png(&self, window: Window) -> Option<Vec<u8>> {
        // Up to 4 MB: apps list every size up to 512 px, in any order.
        let reply = self.conn.get_property(false, window, self.atoms._NET_WM_ICON, AtomEnum::CARDINAL, 0, 1 << 20).ok()?.reply().ok()?;
        let data: Vec<u32> = reply.value32()?.collect();
        let (w, h, px) = pick_icon(&data)?;
        let rgba = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
        let mut png = Vec::new();
        image::RgbaImage::from_raw(w, h, rgba)?.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
        Some(png)
    }
}

struct Found {
    id: Window,
    title: String,
    instance: String,
    class: String,
    pid: u32,
    minimized: bool,
}

/// `_NET_WM_ICON`: any number of (width, height, width × height ARGB pixels).
fn pick_icon(data: &[u32]) -> Option<(u32, u32, &[u32])> {
    let mut best: Option<(u32, u32, &[u32])> = None;
    let mut rest = data;
    while let [w, h, tail @ ..] = rest {
        let len = (*w as usize).checked_mul(*h as usize)?;
        if len == 0 || *w > 1024 || *h > 1024 || tail.len() < len {
            break;
        }
        let better = match best {
            None => true,
            Some((bw, ..)) if bw >= 64 => *w >= 64 && *w < bw,
            Some((bw, ..)) => *w > bw,
        };
        if better {
            best = Some((*w, *h, &tail[..len]));
        }
        rest = &tail[len..];
    }
    best
}

static X11: Lazy<Mutex<Option<X>>> = Lazy::new(|| Mutex::new(None));

/// One shared connection, opened on first use and again after the X server dropped it.
fn with<T>(f: impl FnOnce(&X) -> T) -> Option<T> {
    let mut slot = X11.lock();
    // A dead connection fails every request: ask something cheap before trusting it.
    let alive = slot.as_ref().is_some_and(|x| x.conn.get_input_focus().ok().is_some_and(|c| c.reply().is_ok()));
    if !alive {
        *slot = X::open();
    }
    slot.as_ref().map(f)
}

/// The last window in front that isn't Zima's: clicking the dock may bring the dock itself in front.
static LAST_ACTIVE: AtomicU32 = AtomicU32::new(0);

fn active_app_window(x: &X) -> Window {
    let now = x.active();
    if now != 0 && x.pid(now) == std::process::id() { LAST_ACTIVE.load(Ordering::SeqCst) } else { now }
}

// ---------------------------------------------------------------------------------------------
// Which app a window belongs to
// ---------------------------------------------------------------------------------------------

struct Launcher {
    path: String,
    name: String,
    /// `StartupWMClass`, the file name (« org.gnome.Nautilus »), its last part, and the program: best match first.
    keys: [String; 4],
}

fn launcher(path: &str, name: &str, entry: &HashMap<String, String>) -> Launcher {
    let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let last = stem.rsplit('.').next().unwrap_or_default().to_string();
    let program = entry.get("Exec").and_then(|e| program_of(e)).unwrap_or_default();
    Launcher { path: path.into(), name: name.into(), keys: [entry.get("StartupWMClass").map(|c| c.to_lowercase()).unwrap_or_default(), stem, last, program] }
}

/// The program an `Exec` line runs. None for the ones that only start another (`env`, `sh`, `flatpak run`…): their
/// name would match every app they start.
fn program_of(exec: &str) -> Option<String> {
    let first = exec.split_whitespace().next()?.trim_matches('"');
    let name = Path::new(first).file_name()?.to_string_lossy().to_lowercase();
    let runner = ["env", "sh", "bash", "flatpak", "snap", "gapplication", "python3", "python", "java", "wine", "pkexec", "sudo"].contains(&name.as_str());
    (!runner).then_some(name)
}

fn launcher_for<'a>(launchers: &'a [Launcher], w: &Found) -> Option<&'a Launcher> {
    let exe = std::fs::read_link(format!("/proc/{}/exe", w.pid)).ok().and_then(|p| program_of(&p.to_string_lossy()));
    let names = [w.class.to_lowercase(), w.instance.to_lowercase()];
    (0..4).find_map(|k| {
        launchers.iter().find(|l| {
            let key = &l.keys[k];
            !key.is_empty() && (names.contains(key) || (k == 3 && exe.as_ref() == Some(key)))
        })
    })
}

/// The launcher index with its matching keys, re-read at most every 30 s (as often as the index itself).
fn with_launchers<T>(f: impl FnOnce(&[Launcher]) -> T) -> T {
    static CACHE: Lazy<Mutex<Option<(Instant, Vec<Launcher>)>>> = Lazy::new(|| Mutex::new(None));
    let mut cache = CACHE.lock();
    if cache.as_ref().is_none_or(|(at, list)| at.elapsed() > Duration::from_secs(if list.is_empty() { 1 } else { 30 })) {
        let list = app_search::indexed().into_iter().filter_map(|(path, name)| app_search::desktop_entry(Path::new(&path)).map(|e| launcher(&path, &name, &e))).collect();
        *cache = Some((Instant::now(), list));
    }
    f(&cache.as_ref().expect("just filled").1)
}

/// Icon keys of apps without a launcher entry: `x11:<class>`.
const ICON_PREFIX: &str = "x11:";

/// The pins in dock order, each with its open windows, then the other running apps in the order they were opened.
pub fn merge(pins: Vec<Pin>) -> Vec<AppEntry> {
    let mut apps: Vec<AppEntry> = pins
        .into_iter()
        .map(|p| AppEntry { id: p.target.clone(), name: p.name, exe_path: p.exe, icon_key: p.icon_key, pinned_path: Some(p.target.clone()), launch_path: Some(p.target), windows: Vec::new(), is_active: false })
        .collect();
    let Some((windows, active)) = with(|x| (x.windows(), active_app_window(x))) else { return apps };
    with_launchers(|launchers| {
        for w in windows {
            let found = launcher_for(launchers, &w);
            let id = found.map(|l| l.path.clone()).unwrap_or_else(|| format!("{ICON_PREFIX}{}", w.class.to_lowercase()));
            let at = apps.iter().position(|a| a.id == id).unwrap_or_else(|| {
                let name = found.map(|l| l.name.clone()).unwrap_or_else(|| if w.class.is_empty() { w.title.clone() } else { w.class.clone() });
                apps.push(AppEntry { icon_key: id.clone(), id, name, exe_path: None, pinned_path: None, launch_path: found.map(|l| l.path.clone()), windows: Vec::new(), is_active: false });
                apps.len() - 1
            });
            let is_active = w.id == active && !w.minimized;
            apps[at].is_active |= is_active;
            apps[at].windows.push(AppWindow { hwnd: w.id as i64, title: w.title, is_minimized: w.minimized, is_active });
        }
    });
    apps
}

pub fn icon_png(key: &str) -> Option<Vec<u8>> {
    let class = key.strip_prefix(ICON_PREFIX)?;
    with(|x| x.windows().into_iter().filter(|w| w.class.to_lowercase() == class).find_map(|w| x.icon_png(w.id)))?
}

// ---------------------------------------------------------------------------------------------
// Acting on a window
// ---------------------------------------------------------------------------------------------

/// Runs `f` on a window the dock lists, and on no other: ids come from the page.
fn on_window(hwnd: i64, f: impl FnOnce(&X, &Found) -> Result<(), String>) -> Result<(), String> {
    with(|x| match x.windows().iter().find(|w| w.id as i64 == hwnd) {
        Some(w) => f(x, w),
        None => Err("this window is closed".into()),
    })
    .unwrap_or_else(|| Err(super::unsupported()))
}

fn bring(x: &X, w: &Found) -> Result<(), String> {
    x.ask(w.id, x.atoms._NET_ACTIVE_WINDOW, [2, x11rb::CURRENT_TIME, 0, 0, 0])
}

/// In front -> minimize; minimized or behind -> to the front.
pub fn activate(hwnd: i64) -> Result<(), String> {
    // ICCCM IconicState.
    const ICONIC: u32 = 3;
    on_window(hwnd, |x, w| if !w.minimized && active_app_window(x) == w.id { x.ask(w.id, x.atoms.WM_CHANGE_STATE, [ICONIC, 0, 0, 0, 0]) } else { bring(x, w) })
}

pub fn focus(hwnd: i64) -> Result<(), String> {
    on_window(hwnd, bring)
}

/// The app may still ask to save.
pub fn close(hwnd: i64) -> Result<(), String> {
    on_window(hwnd, |x, w| x.ask(w.id, x.atoms._NET_CLOSE_WINDOW, [x11rb::CURRENT_TIME, 2, 0, 0, 0]))
}

/// Calls `on_change` with the window in front whenever that changes, or when a window opens or closes. Runs for as long
/// as Zima does; without an X server it looks again every 30 s.
pub fn watch(on_change: impl Fn(isize) + Send + 'static) {
    let _ = std::thread::Builder::new().name("zima-x11-windows".into()).spawn(move || {
        loop {
            if let Some(x) = X::open() {
                let _ = follow(&x, &on_change);
            }
            std::thread::sleep(Duration::from_secs(30));
        }
    });
}

fn follow(x: &X, on_change: &impl Fn(isize)) -> Result<(), Box<dyn std::error::Error>> {
    x.conn.change_window_attributes(x.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?.check()?;
    let note = |x: &X| {
        let now = x.active();
        if now != 0 && x.pid(now) != std::process::id() {
            LAST_ACTIVE.store(now, Ordering::SeqCst);
        }
        now
    };
    note(x);
    loop {
        if let Event::PropertyNotify(e) = x.conn.wait_for_event()? {
            if e.atom == x.atoms._NET_ACTIVE_WINDOW || e.atom == x.atoms._NET_CLIENT_LIST {
                on_change(note(x) as isize);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(instance: &str, class: &str) -> Found {
        Found { id: 1, title: String::new(), instance: instance.into(), class: class.into(), pid: 0, minimized: false }
    }

    fn entry(path: &str, keys: &[(&str, &str)]) -> Launcher {
        launcher(path, path, &keys.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    #[test]
    fn windows_find_their_launcher() {
        let all = [
            entry("/a/code.desktop", &[("Exec", "/usr/share/code/code %F"), ("StartupWMClass", "Code")]),
            entry("/a/org.gnome.Nautilus.desktop", &[("Exec", "nautilus --new-window %U")]),
            entry("/a/web-mail.desktop", &[("Exec", "env X=1 google-chrome --app=mail"), ("StartupWMClass", "crx_mail")]),
            entry("/a/google-chrome.desktop", &[("Exec", "/usr/bin/google-chrome-stable %U")]),
            entry("/a/org.gimp.GIMP.desktop", &[("Exec", "gimp-2.10 %U")]),
        ];
        let path = |i, c| launcher_for(&all, &found(i, c)).map(|l| l.path.as_str());
        assert_eq!(path("code", "Code"), Some("/a/code.desktop"));
        assert_eq!(path("org.gnome.Nautilus", "org.gnome.Nautilus"), Some("/a/org.gnome.Nautilus.desktop"));
        assert_eq!(path("nautilus", "Nautilus"), Some("/a/org.gnome.Nautilus.desktop"));
        assert_eq!(path("google-chrome", "Google-chrome"), Some("/a/google-chrome.desktop"));
        assert_eq!(path("crx_mail", "Google-chrome"), Some("/a/web-mail.desktop"));
        assert_eq!(path("gimp-2.10", "Gimp-2.10"), Some("/a/org.gimp.GIMP.desktop"));
        assert_eq!(path("xterm", "XTerm"), None);
        assert_eq!(path("env", "env"), None);
        assert_eq!(path("", ""), None);
    }

    /// On a real X11 desktop: `xvfb-run -a sh -c 'openbox & sleep 1; cargo test --lib real_windows -- --ignored'`.
    #[test]
    #[ignore = "needs an X server, a window manager and xterm"]
    fn real_windows_are_listed_minimized_brought_back_and_closed() {
        let wait = |what: &str, ok: &dyn Fn(&Option<AppWindow>) -> bool| -> Option<AppWindow> {
            for _ in 0..100 {
                let w = merge(Vec::new()).into_iter().flat_map(|a| a.windows).find(|w| w.title == "Zima test window");
                if ok(&w) {
                    return w;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("the window was never {what}");
        };
        let mut term = std::process::Command::new("xterm").args(["-T", "Zima test window", "-e", "sleep", "60"]).spawn().expect("xterm");
        let id = wait("listed in front", &|w| w.as_ref().is_some_and(|w| w.is_active)).unwrap().hwnd;
        activate(id).unwrap();
        wait("minimized", &|w| w.as_ref().is_some_and(|w| w.is_minimized && !w.is_active));
        activate(id).unwrap();
        wait("brought back", &|w| w.as_ref().is_some_and(|w| !w.is_minimized && w.is_active));
        close(id).unwrap();
        wait("closed", &|w| w.is_none());
        assert!(focus(id).is_err());
        let _ = term.wait();
    }

    #[test]
    fn icons_pick_the_smallest_sharp_one() {
        let icon = |s: u32| [vec![s, s], vec![s; (s * s) as usize]].concat();
        let all = [icon(16), icon(256), icon(64), icon(128)].concat();
        assert_eq!(pick_icon(&all).map(|i| i.0), Some(64));
        assert_eq!(pick_icon(&[icon(16), icon(48)].concat()).map(|i| i.0), Some(48));
        // Cut short, or nonsense: what was whole is kept, nothing panics.
        assert_eq!(pick_icon(&[icon(16), vec![64, 64, 0]].concat()).map(|i| i.0), Some(16));
        assert!(pick_icon(&[u32::MAX, u32::MAX, 1]).is_none());
        assert!(pick_icon(&[]).is_none());
    }
}
