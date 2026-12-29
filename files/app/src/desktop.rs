//! The Linux desktop: default apps, clipboard, recent files, bookmarks, drives and network folders (GIO, GTK, gvfs).
//! GTK and GIO's drive list belong to the main thread, so work is sent there and the answer waited for elsewhere.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use gio::prelude::*;
use parking_lot::Mutex;
use gtk::prelude::*;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use zima_files_engine::error::{Error, Kind, Result};
use zima_files_engine::paths;

/// Runs `f` on the main thread and waits for what it sends. Never call it from the main thread.
fn on_main<T: Send + 'static>(app: &AppHandle, wait: Duration, f: impl FnOnce(mpsc::Sender<T>) + Send + 'static) -> Result<T> {
    let (tx, rx) = mpsc::channel();
    app.run_on_main_thread(move || f(tx)).map_err(|e| Error::new(Kind::Other, e.to_string()))?;
    rx.recv_timeout(wait).map_err(|_| Error::new(Kind::Other, "The desktop didn't answer"))
}
const SOON: Duration = Duration::from_secs(10);
/// Someone may be typing a password.
const LONG: Duration = Duration::from_secs(600);

fn fail(e: glib::Error) -> Error {
    let cancelled = e.matches(gio::IOErrorEnum::Cancelled) || e.matches(gio::IOErrorEnum::FailedHandled);
    if cancelled {
        return Error::cancelled();
    }
    if e.matches(gio::IOErrorEnum::NotSupported) {
        return Error::new(Kind::Unsupported, "This computer can't open that kind of location. Installing “gvfs-backends” may help");
    }
    Error::new(Kind::Other, e.message().to_string())
}

// ------------------------------------------------------------------------------------------------- applications

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenApp {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub default: bool,
}

fn content_type(path: &Path) -> String {
    gio::File::for_path(path)
        .query_info("standard::content-type", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE)
        .ok()
        .and_then(|i| i.content_type())
        .map_or_else(|| "application/octet-stream".into(), |t| t.to_string())
}

pub fn type_name(path: &Path) -> String {
    gio::content_type_get_description(&content_type(path)).to_string()
}

fn icon(a: &gio::AppInfo) -> Option<String> {
    let i = a.icon()?;
    let f = gtk::IconTheme::default()?.lookup_by_gicon(&i, 48, gtk::IconLookupFlags::FORCE_SIZE)?.filename()?;
    let mime = match f.extension()?.to_str()? {
        "png" => "image/png",
        "svg" => "image/svg+xml",
        _ => return None,
    };
    let b = std::fs::read(&f).ok().filter(|b| b.len() < 200 << 10)?;
    Some(format!("data:{mime};base64,{}", glib::base64_encode(&b)))
}

fn ours(a: &gio::AppInfo) -> bool {
    a.id().is_some_and(|i| i.to_lowercase().contains("zima-files") || i.contains("Zima Files"))
}

pub fn apps_for(app: &AppHandle, path: PathBuf) -> Result<Vec<OpenApp>> {
    let t = content_type(&path);
    on_main(app, SOON, move |tx| {
        let default = gio::AppInfo::default_for_type(&t, false).and_then(|a| a.id());
        let mut v: Vec<OpenApp> = Vec::new();
        for a in gio::AppInfo::recommended_for_type(&t).into_iter().chain(gio::AppInfo::fallback_for_type(&t)).chain(gio::AppInfo::all().into_iter().filter(|a| a.should_show() && (a.supports_uris() || a.supports_files()))) {
            let Some(id) = a.id() else { continue };
            if ours(&a) || v.iter().any(|x| x.id == id) {
                continue;
            }
            v.push(OpenApp { default: Some(&id) == default.as_ref(), id: id.into(), name: a.display_name().into(), icon: icon(&a) });
        }
        let _ = tx.send(v);
    })
}

/// Things that are programs. Opening one would run it, which Zima Files never does.
fn runs(t: &str) -> bool {
    ["application/x-executable", "application/x-pie-executable", "application/x-sharedlib", "application/x-desktop", "application/vnd.appimage", "application/x-iso9660-appimage", "application/x-ms-dos-executable", "application/vnd.microsoft.portable-executable", "application/x-java-archive"].contains(&t)
}

fn launch(a: &gio::AppInfo, files: &[PathBuf]) -> Result<()> {
    let ctx = gtk::gdk::Display::default().and_then(|d| d.app_launch_context());
    let uris: Vec<String> = files.iter().map(|f| gio::File::for_path(f).uri().to_string()).collect();
    let uris: Vec<&str> = uris.iter().map(String::as_str).collect();
    a.launch_uris(&uris, ctx.as_ref()).map_err(fail)?;
    remember(files);
    Ok(())
}

/// The answer is a folder to show here instead: only Windows' shortcuts lead to one.
pub fn open(app: &AppHandle, files: Vec<PathBuf>, _: bool) -> Result<Option<PathBuf>> {
    let typed: Vec<(PathBuf, String)> = files.into_iter().map(|f| (f.clone(), content_type(&f))).collect();
    if let Some((f, _)) = typed.iter().find(|(_, t)| runs(t)) {
        return Err(Error::new(Kind::Unsupported, "This is a program. For your safety Zima Files doesn't start programs from a folder; use “Open with” or the terminal if you trust it").at(f));
    }
    on_main(app, SOON, move |tx| {
        let mut groups: Vec<(gio::AppInfo, Vec<PathBuf>)> = Vec::new();
        for (f, t) in typed {
            let Some(a) = gio::AppInfo::default_for_type(&t, false).filter(|a| !ours(a)) else {
                let _ = tx.send(Err(Error::new(Kind::Unsupported, "No app is set to open this. Choose one with “Open with”").at(&f)));
                return;
            };
            match groups.iter_mut().find(|(g, _)| g.equal(&a)) {
                Some(g) => g.1.push(f),
                None => groups.push((a, vec![f])),
            }
        }
        let _ = tx.send(groups.iter().try_for_each(|(a, f)| launch(a, f)));
    })?
    .map(|_| None)
}

pub fn open_with(app: &AppHandle, files: Vec<PathBuf>, id: String, always: bool) -> Result<()> {
    let t = files.first().map(|f| content_type(f)).unwrap_or_default();
    on_main(app, SOON, move |tx| {
        let r = (|| {
            let a = gio::AppInfo::all().into_iter().find(|a| a.id().is_some_and(|i| i == id)).ok_or_else(|| Error::new(Kind::NotFound, "That app isn't installed any more"))?;
            launch(&a, &files)?;
            if always {
                a.set_as_default_for_type(&t).map_err(fail)?;
            }
            Ok(())
        })();
        let _ = tx.send(r);
    })?
}

// -------------------------------------------------------------------------------------------- recent and bookmarks

fn remember(files: &[PathBuf]) {
    if let Some(m) = gtk::RecentManager::default() {
        for f in files.iter().take(20) {
            m.add_item(&gio::File::for_path(f).uri());
        }
    }
}

pub fn recent(app: &AppHandle) -> Result<Vec<PathBuf>> {
    on_main(app, SOON, |tx| {
        let mut v: Vec<(i64, PathBuf)> = gtk::RecentManager::default().map(|m| m.items()).unwrap_or_default().into_iter().filter(|i| !i.is_private_hint()).filter_map(|i| Some((i.modified() as i64, paths::from_uri(&i.uri()?)?))).collect();
        v.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
        v.truncate(300);
        let _ = tx.send(v.into_iter().map(|(_, p)| p).collect());
    })
}

/// The bookmarks every GTK app shows in its file dialogs.
fn bookmark_file() -> PathBuf {
    paths::config_home().join("gtk-3.0/bookmarks")
}
pub fn bookmarks() -> Vec<(PathBuf, Option<String>)> {
    let text = std::fs::read_to_string(bookmark_file()).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let (uri, name) = l.split_once(' ').map_or((l, None), |(u, n)| (u, Some(n.to_string())));
            Some((paths::from_uri(uri)?, name))
        })
        .collect()
}
pub fn set_bookmark(path: &Path, on: bool) -> Result<()> {
    let f = bookmark_file();
    let text = std::fs::read_to_string(&f).unwrap_or_default();
    // Every other line stays exactly as it was.
    let mut lines: Vec<&str> = text.lines().filter(|l| paths::from_uri(l.split(' ').next().unwrap_or(l)).as_deref() != Some(path)).collect();
    let new = paths::file_uri(path);
    if on {
        lines.push(&new);
    }
    let dir = f.parent().expect("has a folder");
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(zima_files_engine::sys::part_name());
    std::fs::write(&tmp, lines.iter().map(|l| format!("{l}\n")).collect::<String>())?;
    std::fs::rename(&tmp, &f)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------- clipboard

/// Files on the clipboard, in the forms GNOME, KDE, Xfce and plain text editors read.
pub fn clip_set(app: &AppHandle, files: Vec<PathBuf>, cut: bool) -> Result<()> {
    on_main(app, SOON, move |tx| {
        let c = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
        let uris: Vec<String> = files.iter().map(|f| paths::file_uri(f)).collect();
        let names: Vec<String> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
        let e = |t: &str, i| gtk::TargetEntry::new(t, gtk::TargetFlags::empty(), i);
        let ok = c.set_with_data(&[e("x-special/gnome-copied-files", 0), e("text/uri-list", 1), e("UTF8_STRING", 2), e("text/plain;charset=utf-8", 2), e("application/x-kde-cutselection", 3)], move |_, s, info| {
            let data = match info {
                0 => format!("{}\n{}", if cut { "cut" } else { "copy" }, uris.join("\n")),
                1 => uris.iter().map(|u| format!("{u}\r\n")).collect(),
                2 => names.join("\n"),
                _ => if cut { "1" } else { "0" }.into(),
            };
            s.set(&s.target(), 8, data.as_bytes());
        });
        let _ = tx.send(ok);
    })?
    .then_some(())
    .ok_or_else(|| Error::new(Kind::Other, "The clipboard couldn't be used"))
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub paths: Vec<String>,
    pub cut: bool,
}

pub fn clip_get(app: &AppHandle) -> Result<Clip> {
    let ask = |target: &'static str| {
        on_main(app, SOON, move |tx| {
            gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).request_contents(&gtk::gdk::Atom::intern(target), move |_, s| {
                let _ = tx.send(String::from_utf8_lossy(&s.data()).into_owned());
            });
        })
    };
    let own = ask("x-special/gnome-copied-files")?;
    let (cut, list) = match own.split_once('\n') {
        Some((how, rest)) => (how.trim() == "cut", rest.to_string()),
        None => (ask("application/x-kde-cutselection")?.starts_with('1'), ask("text/uri-list")?),
    };
    Ok(Clip { paths: list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(paths::from_uri).map(|p| paths::encode(&p)).collect(), cut })
}

// ------------------------------------------------------------------------------------------- drives and network

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    /// The device (`/dev/sdb1`), or the address of a network place.
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub can_eject: bool,
    pub can_unmount: bool,
    pub network: bool,
}

thread_local! {
    static MONITOR: RefCell<Option<gio::VolumeMonitor>> = const { RefCell::new(None) };
    static LOGINS: RefCell<HashMap<u64, gio::MountOperation>> = RefCell::default();
}

pub fn init(app: &AppHandle) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let m = gio::VolumeMonitor::get();
        let tell = move || {
            let _ = app.emit("places", ());
        };
        let t = tell.clone();
        m.connect_mount_added(move |_, _| t());
        let t = tell.clone();
        m.connect_mount_removed(move |_, _| t());
        let t = tell.clone();
        m.connect_volume_added(move |_, _| t());
        m.connect_volume_removed(move |_, _| tell());
        MONITOR.with(|c| *c.borrow_mut() = Some(m));
    });
}

fn mount_id(m: &gio::Mount) -> String {
    m.volume().and_then(|v| v.identifier("unix-device")).unwrap_or_else(|| m.root().uri()).to_string()
}

pub fn volumes(app: &AppHandle) -> Result<Vec<Volume>> {
    on_main(app, SOON, |tx| {
        let m = gio::VolumeMonitor::get();
        let mut v: Vec<Volume> = m.mounts().iter().filter(|m| !m.is_shadowed()).map(|m| Volume { id: mount_id(m), name: m.name().into(), path: m.root().path().map(|p| paths::encode(&p)), can_eject: m.can_eject(), can_unmount: m.can_unmount(), network: !m.root().has_uri_scheme("file") }).collect();
        v.extend(m.volumes().iter().filter(|v| v.get_mount().is_none() && v.can_mount()).map(|v| Volume { id: v.identifier("unix-device").or_else(|| v.uuid()).unwrap_or_default().into(), name: v.name().into(), path: None, can_eject: v.can_eject(), can_unmount: false, network: false }));
        let _ = tx.send(v);
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    id: u64,
    message: String,
    user: String,
    domain: String,
    need_user: bool,
    need_domain: bool,
    need_password: bool,
    can_be_guest: bool,
    can_save: bool,
    /// For a yes/no question, such as an unknown server's identity.
    choices: Vec<String>,
}

/// Asks the person in our window whenever the server or drive wants a password or a decision.
fn operation(app: &AppHandle) -> gio::MountOperation {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let op = gio::MountOperation::new();
    LOGINS.with(|l| l.borrow_mut().insert(id, op.clone()));
    let a = app.clone();
    // GIO's own handler runs next and answers "not handled" by itself: the emission is stopped so the person's answer counts.
    op.connect_ask_password(move |op, message, user, domain, f| {
        op.stop_signal_emission_by_name("ask-password");
        use gio::AskPasswordFlags as F;
        let _ = a.emit("login", Login { id, message: message.into(), user: user.into(), domain: domain.into(), need_user: f.contains(F::NEED_USERNAME), need_domain: f.contains(F::NEED_DOMAIN), need_password: f.contains(F::NEED_PASSWORD), can_be_guest: f.contains(F::ANONYMOUS_SUPPORTED), can_save: f.contains(F::SAVING_SUPPORTED), choices: vec![] });
    });
    let a = app.clone();
    op.connect_local("ask-question", false, move |v| {
        if let Some(op) = v.first().and_then(|v| v.get::<gio::MountOperation>().ok()) {
            op.stop_signal_emission_by_name("ask-question");
        }
        let message = v.get(1).and_then(|v| v.get::<String>().ok()).unwrap_or_default();
        let choices = v.get(2).and_then(|v| v.get::<Vec<String>>().ok()).unwrap_or_default();
        let _ = a.emit("login", Login { id, message, user: String::new(), domain: String::new(), need_user: false, need_domain: false, need_password: false, can_be_guest: false, can_save: false, choices });
        None
    });
    let a = app.clone();
    op.connect_aborted(move |_| {
        let _ = a.emit("login-end", id);
    });
    op
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub id: u64,
    pub cancel: bool,
    pub guest: bool,
    pub user: Option<String>,
    pub domain: Option<String>,
    /// Goes to gvfs and nowhere else: never logged, never stored by Zima Files.
    pub password: Option<String>,
    /// Keep it in the desktop's own keyring.
    pub save: bool,
    pub choice: Option<i32>,
}

pub fn answer(app: &AppHandle, a: Answer) -> Result<()> {
    on_main(app, SOON, move |tx| {
        let op = LOGINS.with(|l| l.borrow().get(&a.id).cloned());
        if let Some(op) = op {
            if a.cancel {
                op.reply(gio::MountOperationResult::Aborted);
            } else {
                op.set_anonymous(a.guest);
                if let Some(u) = &a.user {
                    op.set_username(Some(u));
                }
                if let Some(d) = &a.domain {
                    op.set_domain(Some(d));
                }
                if let Some(p) = &a.password {
                    op.set_password(Some(p));
                }
                op.set_password_save(if a.save { gio::PasswordSave::Permanently } else { gio::PasswordSave::Never });
                if let Some(c) = a.choice {
                    op.set_choice(c);
                }
                op.reply(gio::MountOperationResult::Handled);
            }
        }
        let _ = tx.send(());
    })
}

/// Mounts a drive; the answer is its folder.
pub fn mount(app: &AppHandle, id: String) -> Result<PathBuf> {
    let a = app.clone();
    on_main(app, LONG, move |tx| {
        let Some(v) = gio::VolumeMonitor::get().volumes().into_iter().find(|v| v.identifier("unix-device").or_else(|| v.uuid()).is_some_and(|i| i == id)) else {
            let _ = tx.send(Err(Error::new(Kind::NotFound, "That drive isn't connected any more")));
            return;
        };
        let op = operation(&a);
        let v2 = v.clone();
        v.mount(gio::MountMountFlags::NONE, Some(&op), gio::Cancellable::NONE, move |r| {
            let _ = tx.send(r.map_err(fail).and_then(|_| v2.get_mount().and_then(|m| m.root().path()).ok_or_else(|| Error::new(Kind::Other, "The drive opened but has no folder"))));
        });
    })?
}

pub fn unmount(app: &AppHandle, id: String) -> Result<()> {
    let a = app.clone();
    on_main(app, LONG, move |tx| {
        let Some(m) = gio::VolumeMonitor::get().mounts().into_iter().find(|m| mount_id(m) == id) else {
            let _ = tx.send(Err(Error::new(Kind::NotFound, "That drive isn't connected any more")));
            return;
        };
        let op = operation(&a);
        let done = move |r: std::result::Result<(), glib::Error>| {
            let _ = tx.send(r.map_err(|e| if e.matches(gio::IOErrorEnum::Busy) { Error::new(Kind::Busy, "Something is still using this drive. Close it and try again; don't unplug it yet") } else { fail(e) }));
        };
        // Never forced: that could lose what is still being written.
        if m.can_eject() {
            m.eject_with_operation(gio::MountUnmountFlags::NONE, Some(&op), gio::Cancellable::NONE, done);
        } else {
            m.unmount_with_operation(gio::MountUnmountFlags::NONE, Some(&op), gio::Cancellable::NONE, done);
        }
    })?
}

pub const SCHEMES: &[&str] = &["sftp", "ssh", "smb", "ftp", "ftps", "dav", "davs", "nfs"];

/// Opens `sftp://…`, `smb://…` and the like; the answer is a folder gvfs offers to every program.
pub fn connect(app: &AppHandle, uri: String) -> Result<PathBuf> {
    let (scheme, rest) = uri.split_once("://").ok_or_else(|| Error::invalid("Type an address such as sftp://name@server/folder"))?;
    let scheme = scheme.to_lowercase();
    if !SCHEMES.contains(&scheme.as_str()) || rest.is_empty() || rest.starts_with('/') {
        return Err(Error::invalid(format!("Type an address starting with {}", SCHEMES.map_list())));
    }
    if rest.split('/').next().is_some_and(|h| h.split('@').next().is_some_and(|u| h.contains('@') && u.contains(':'))) {
        return Err(Error::invalid("Leave the password out of the address; you'll be asked for it"));
    }
    let uri = if scheme == "ssh" { format!("sftp://{rest}") } else { format!("{scheme}://{rest}") };
    let a = app.clone();
    on_main(app, LONG, move |tx| {
        let f = gio::File::for_uri(&uri);
        let op = operation(&a);
        let f2 = f.clone();
        f.mount_enclosing_volume(gio::MountMountFlags::NONE, Some(&op), gio::Cancellable::NONE, move |r| {
            let r = match r {
                Err(e) if !e.matches(gio::IOErrorEnum::AlreadyMounted) => Err(fail(e)),
                _ => f2.path().ok_or_else(|| Error::new(Kind::Unsupported, "Connected, but the folder isn't available to programs. Installing “gvfs-fuse” should fix it")),
            };
            let _ = tx.send(r);
        });
    })?
}
trait MapList {
    fn map_list(&self) -> String;
}
impl MapList for &[&str] {
    fn map_list(&self) -> String {
        self.iter().filter(|s| **s != "ssh").map(|s| format!("{s}://")).collect::<Vec<_>>().join(", ")
    }
}

/// Files carried by the drag over each window, noted as the desktop hands them over.
static DRAGS: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

pub fn note_drags(w: &tauri::WebviewWindow) {
    let label = w.label().to_string();
    let _ = w.with_webview(move |v| {
        v.inner().connect_drag_data_received(move |_, _, _, _, data, _, _| {
            let list: Vec<String> = data.uris().iter().filter_map(|u| gio::File::for_uri(u).path()).map(|p| paths::encode(&p)).collect();
            if !list.is_empty() {
                let mut d = DRAGS.lock();
                d.retain(|(l, _)| *l != label);
                d.push((label.clone(), list));
            }
        });
    });
}

pub fn take_drag(label: &str) -> Vec<String> {
    let mut d = DRAGS.lock();
    d.iter().position(|(l, _)| l == label).map(|i| d.remove(i).1).unwrap_or_default()
}
