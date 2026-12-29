//! The desktop's shared Trash (freedesktop.org Trash specification 1.0), so files deleted here show up in every other
//! file manager and the other way round. Each drive keeps its own, and moving there is instant.

use std::ffi::{OsStr, OsString};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};

use rustix::fs::{self as rfs, AtFlags, CWD, Mode, OFlags};
use rustix::io::Errno;
use serde::Serialize;

use crate::error::{Error, Kind, Result};
use crate::job::{Ctl, Outcome, with_retry};
use crate::sys::{self, FileKind};
use crate::undo::Undo;
use crate::{guard, kinds, mounts, ops, paths};

#[derive(Debug, Clone)]
pub struct Trashed {
    /// The Trash folder holding it.
    pub can: PathBuf,
    pub name: OsString,
    pub original: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Where it lies now: `…/Trash/files/name`.
    pub path: String,
    pub name: String,
    pub original: String,
    pub original_folder: String,
    /// `2026-12-29T10:00:00`, local time, as the specification stores it.
    pub deleted: String,
    pub size: u64,
    pub folder: bool,
    pub family: kinds::Family,
}

fn home_can() -> PathBuf {
    paths::data_home().join("Trash")
}

/// The top folder of the drive holding `path`.
fn top_of(path: &Path) -> Option<PathBuf> {
    mounts::holding(path.parent()?).map(|m| m.point)
}

fn make_can(can: &Path) -> Result<()> {
    for d in [can.to_path_buf(), can.join("files"), can.join("info")] {
        match rfs::mkdirat(CWD, &d, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(Errno::NOENT) => {
                std::fs::create_dir_all(d.parent().unwrap_or(&d)).map_err(|e| Error::from(e).at(&d))?;
                rfs::mkdirat(CWD, &d, Mode::RWXU).map_err(|e| Error::from(e).at(&d))?;
            }
            Err(e) => return Err(Error::from(e).at(&d)),
        }
        // Someone else's folder, or a link leading elsewhere, isn't a safe place for this person's files.
        let m = sys::lstat(&d)?;
        if !m.is_dir() || m.uid != sys::euid() {
            return Err(Error::new(Kind::PermissionDenied, "The Trash on this drive belongs to someone else").at(&d));
        }
    }
    Ok(())
}

/// The Trash for items on the drive `dev` whose top folder is `top`.
fn can_for(path: &Path, dev: u64) -> Result<PathBuf> {
    let home = home_can();
    let near_home = home.ancestors().find_map(|p| sys::stat(p).ok());
    if near_home.is_some_and(|m| m.dev == dev) {
        make_can(&home)?;
        return Ok(home);
    }
    let no = || Error::new(Kind::Unsupported, "This drive has no Trash, so it can only be deleted for good").at(path);
    let top = top_of(path).ok_or_else(no)?;
    // Network folders share one mount between many places, and system areas aren't for this.
    let uid = sys::uid();
    let shared = top.join(".Trash");
    if sys::lstat(&shared).is_ok_and(|m| m.is_dir() && m.mode & 0o1000 != 0) {
        let mine = shared.join(uid.to_string());
        if make_can(&mine).is_ok() {
            return Ok(mine);
        }
    }
    let mine = top.join(format!(".Trash-{uid}"));
    make_can(&mine).map_err(|_| no())?;
    Ok(mine)
}

fn now_text() -> String {
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

fn put_one(dir: &OwnedFd, name: &OsStr, path: &Path) -> Result<Trashed> {
    let m = sys::lstat_at(dir, name).map_err(|e| Error::from(e).at(path))?;
    let can = can_for(path, m.dev)?;
    if sys::resolve_parent(path).starts_with(&can) {
        return Err(Error::invalid("It's already in the Trash").at(path));
    }
    let (files, info) = (sys::open_dir(&can.join("files"))?, sys::open_dir(&can.join("info"))?);
    let original = sys::resolve_parent(path);
    // On another drive the address is relative to that drive, so it still works when connected elsewhere.
    let stored = match can == home_can() {
        true => original.clone(),
        false => {
            let top = if can.file_name() == Some(OsStr::new(&sys::uid().to_string())) { can.parent().and_then(Path::parent) } else { can.parent() };
            top.and_then(|t| original.strip_prefix(t).ok()).map(Path::to_path_buf).unwrap_or_else(|| original.clone())
        }
    };
    let text = format!("[Trash Info]\nPath={}\nDeletionDate={}\n", paths::percent_encode(&stored), now_text());
    let mut as_name = name.to_os_string();
    for n in 2..100_000 {
        let mut note = as_name.clone();
        note.push(".trashinfo");
        if note.len() > 255 {
            // No room for the ending: a short name of our own; the real one is in the note.
            as_name = OsString::from(format!("trashed-{}", sys::random_tag()));
            continue;
        }
        // The note first, exclusively: it claims the name (as the specification asks).
        let fd = match rfs::openat(&info, &note, OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::RUSR | Mode::WUSR) {
            Err(Errno::EXIST) => {
                as_name = paths::numbered(name, n);
                continue;
            }
            r => r.map_err(|e| Error::from(e).at(&can))?,
        };
        use std::io::Write;
        let r = std::fs::File::from(fd).write_all(text.as_bytes()).map_err(Error::from).and_then(|_| sys::rename_new(dir, name, &files, &as_name).map_err(Error::from));
        match r {
            Ok(()) => return Ok(Trashed { can, name: as_name, original }),
            Err(e) => {
                let _ = rfs::unlinkat(&info, &note, AtFlags::empty());
                if e.kind == Kind::Exists {
                    as_name = paths::numbered(name, n);
                    continue;
                }
                return Err(e.at(path));
            }
        }
    }
    Err(Error::new(Kind::Exists, "Too many items with this name are in the Trash").at(path))
}

pub fn put(ctl: &Ctl, list: &[PathBuf], confirmed: bool) -> Result<Outcome> {
    guard::check_all(list, confirmed)?;
    ctl.items_total.store(list.len() as u64, std::sync::atomic::Ordering::Relaxed);
    // No Trash on that drive at all: said once, before anything moves, instead of once per item.
    if let Some(p) = list.first()
        && let Ok(m) = sys::lstat(p)
        && let Err(e) = can_for(p, m.dev)
        && e.kind == Kind::Unsupported
    {
        return Err(e);
    }
    let mut out = Outcome::default();
    let mut done = Vec::new();
    for p in list {
        ctl.check()?;
        ctl.now(p);
        let r = with_retry(ctl, p, &mut out, |_| {
            let (d, n) = sys::parent_of(p)?;
            put_one(&d, &n, p)
        });
        match r {
            Ok(t) => done.extend(t),
            // Stopped halfway: what already went can still be undone.
            Err(e) if e.is_cancelled() && !done.is_empty() => break,
            Err(e) => return Err(e),
        }
        ctl.add_item();
        let from = paths::encode(p.parent().unwrap_or(p));
        if !out.touched.contains(&from) {
            out.touched.push(from);
        }
    }
    out.undo = (!done.is_empty()).then_some(Undo::Trashed(done));
    Ok(out)
}

/// Every Trash this person has: the home one and one per connected drive. (trash folder, the drive's top)
fn cans() -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut v = vec![(home_can(), None)];
    let uid = sys::uid();
    for m in mounts::all().into_iter().filter(|m| m.point == Path::new("/") || !mounts::is_pseudo(&m.fs)) {
        for c in [m.point.join(".Trash").join(uid.to_string()), m.point.join(format!(".Trash-{uid}"))] {
            if sys::lstat(&c).is_ok_and(|s| s.is_dir() && s.uid == sys::euid()) && !v.iter().any(|(p, _)| *p == c) {
                v.push((c, Some(m.point.clone())));
            }
        }
    }
    v
}

fn read_note(can: &Path, top: Option<&Path>, note: &OsStr) -> Option<(Trashed, String)> {
    let name = paths::bytes(note).strip_suffix(b".trashinfo").map(paths::name_from)?;
    let text = std::fs::read(can.join("info").join(note)).ok().filter(|t| t.len() < 64 << 10)?;
    let text = String::from_utf8_lossy(&text).into_owned();
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(str::trim);
    let p = paths::percent_decode(get("Path=")?);
    let original = match top {
        Some(t) if p.is_relative() => t.join(p),
        _ => p,
    };
    // A crafted note on a borrowed USB stick must not restore a file outside that stick, nor through `..`.
    let sane = original.is_absolute() && original.components().all(|c| !matches!(c, std::path::Component::ParentDir)) && top.is_none_or(|t| original.starts_with(t));
    sane.then(|| (Trashed { can: can.to_path_buf(), name, original }, get("DeletionDate=").unwrap_or("").to_string()))
}

pub fn list() -> Vec<Item> {
    let mut v = Vec::new();
    for (can, top) in cans() {
        let Ok(info) = sys::open_dir(&can.join("info")) else { continue };
        let Ok(files) = sys::open_dir(&can.join("files")) else { continue };
        for (note, _) in sys::names(&info).unwrap_or_default() {
            let Some((t, deleted)) = read_note(&can, top.as_deref(), &note) else { continue };
            let Ok(m) = sys::lstat_at(&files, &t.name) else { continue };
            let shown = t.original.file_name().unwrap_or(&t.name);
            v.push(Item {
                path: paths::encode(&can.join("files").join(&t.name)),
                name: paths::display_os(shown),
                original: paths::display(&t.original),
                original_folder: t.original.parent().map(paths::display).unwrap_or_default(),
                deleted,
                size: if m.is_dir() { 0 } else { m.size },
                folder: m.is_dir(),
                family: if m.is_dir() { kinds::Family::Folder } else { kinds::family(paths::bytes(shown)) },
            });
        }
    }
    v.sort_by(|a, b| b.deleted.cmp(&a.deleted));
    v
}

/// Turns the interface's `…/Trash/files/name` back into an entry, accepting only real Trash folders.
fn find(path: &Path) -> Result<Trashed> {
    let bad = || Error::new(Kind::NotFound, "It isn't in the Trash any more").at(path);
    let (files, name) = (path.parent().ok_or_else(bad)?, path.file_name().ok_or_else(bad)?);
    let can = files.parent().filter(|_| files.file_name() == Some(OsStr::new("files"))).ok_or_else(bad)?;
    let (can, top) = cans().into_iter().find(|(c, _)| c == can).ok_or_else(bad)?;
    let mut note = name.to_os_string();
    note.push(".trashinfo");
    read_note(&can, top.as_deref(), &note).map(|(t, _)| t).ok_or_else(bad)
}

pub fn restore(t: &Trashed) -> Result<()> {
    let files = sys::open_dir(&t.can.join("files"))?;
    let parent = t.original.parent().unwrap_or(Path::new("/"));
    if !parent.is_dir() {
        std::fs::create_dir_all(parent).map_err(|e| Error::from(e).at(parent))?;
    }
    let to = sys::open_dir(parent)?;
    let name = t.original.file_name().ok_or_else(|| Error::invalid("Its old place isn't known"))?;
    sys::rename_new(&files, &t.name, &to, name).map_err(|e| match e {
        Errno::EXIST => Error::new(Kind::Exists, "Something with this name is in its old place. Move that first, then restore").at(&t.original),
        e => Error::from(e).at(&t.original),
    })?;
    let mut note = t.name.clone();
    note.push(".trashinfo");
    let _ = sys::open_dir(&t.can.join("info")).map(|i| rfs::unlinkat(&i, &note, AtFlags::empty()));
    Ok(())
}

pub fn restore_all(ctl: &Ctl, list: &[PathBuf]) -> Result<Outcome> {
    let mut out = Outcome::default();
    ctl.items_total.store(list.len() as u64, std::sync::atomic::Ordering::Relaxed);
    for p in list {
        ctl.check()?;
        if let Some(t) = with_retry(ctl, p, &mut out, |_| {
            let t = find(p)?;
            restore(&t)?;
            Ok(t)
        })? {
            out.touched.push(paths::encode(t.original.parent().unwrap_or(&t.original)));
        }
        ctl.add_item();
    }
    Ok(out)
}

/// Deletes for good: these items, or everything when `list` is None.
pub fn erase(ctl: &Ctl, list: Option<&[PathBuf]>) -> Result<Outcome> {
    let mut out = Outcome::default();
    let mut todo: Vec<(PathBuf, OsString)> = Vec::new();
    match list {
        Some(l) => {
            for p in l {
                let t = find(p)?;
                todo.push((t.can, t.name));
            }
        }
        None => {
            for (can, _) in cans() {
                if let Ok(fd) = sys::open_dir(&can.join("files")) {
                    todo.extend(sys::names(&fd).unwrap_or_default().into_iter().map(|(n, _)| (can.clone(), n)));
                }
            }
        }
    }
    ctl.items_total.store(todo.len() as u64, std::sync::atomic::Ordering::Relaxed);
    for (can, name) in todo {
        let (files, info) = (sys::open_dir(&can.join("files"))?, sys::open_dir(&can.join("info"))?);
        let path = can.join("files").join(&name);
        let Ok(m) = sys::lstat_at(&files, &name) else { continue };
        if ops::delete_tree(ctl, &files, &name, &path, m.dev, &mut out)? {
            let mut note = name.clone();
            note.push(".trashinfo");
            let _ = rfs::unlinkat(&info, &note, AtFlags::empty());
        }
    }
    if list.is_none() {
        // Notes left without a file, and the size cache other file managers keep.
        for (can, _) in cans() {
            if let (Ok(files), Ok(info)) = (sys::open_dir(&can.join("files")), sys::open_dir(&can.join("info"))) {
                for (n, k) in sys::names(&info).unwrap_or_default() {
                    let gone = paths::bytes(&n).strip_suffix(b".trashinfo").is_some_and(|b| !sys::exists_at(&files, &paths::name_from(b)).unwrap_or(true));
                    if gone && k != FileKind::Folder {
                        let _ = rfs::unlinkat(&info, &n, AtFlags::empty());
                    }
                }
            }
            let _ = std::fs::remove_file(can.join("directorysizes"));
        }
    }
    Ok(out)
}
