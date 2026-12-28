//! Copy, move, delete, create, rename. All work relative to open folders and never follow a link that appears on the way.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use rustix::fs::{self as rfs, AtFlags, CWD, FileType, Mode, OFlags, SeekFrom, Timespec, Timestamps, XattrFlags};
use rustix::io::Errno;

use crate::error::{Error, Kind, Result};
use crate::job::{AskKind, Choice, Ctl, Outcome, Problem, Question, Side, with_retry};
use crate::sys::{self, FileKind, Meta};
use crate::undo::Undo;
use crate::{guard, paths};

const CHUNK: usize = 8 << 20;
const NEW_FILE: OFlags = OFlags::WRONLY.union(OFlags::CREATE).union(OFlags::EXCL).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

fn e_at(path: &Path) -> impl Fn(Errno) -> Error + '_ {
    move |e| Error::from(e).at(path)
}

/// Did the whole thing arrive? `false`: something inside was skipped, so a move must keep the original.
type Whole = bool;

struct Copier<'a> {
    ctl: &'a Ctl,
    out: Outcome,
    /// Files with several names inside the copied tree stay one file: (drive, inode) -> first copy.
    linked: HashMap<(u64, u64), PathBuf>,
    /// The folder being copied into, and everything above it: none of them can be a source.
    above: Vec<(u64, u64)>,
    /// Cloning (same data, no copying) worked or not on this pair of drives.
    clone_ok: bool,
    range_ok: bool,
}

struct Item<'a> {
    dir: &'a OwnedFd,
    name: &'a OsStr,
    path: &'a Path,
}

/// Counts files and bytes first, so progress means something. Unreadable parts are reported later, by the work itself.
fn measure(ctl: &Ctl, dir: &OwnedFd, name: &OsStr) -> Result<()> {
    ctl.check()?;
    let Ok(m) = sys::lstat_at(dir, name) else { return Ok(()) };
    ctl.items_total.fetch_add(1, Relaxed);
    if m.kind == FileKind::File {
        ctl.bytes_total.fetch_add(m.size, Relaxed);
    }
    if m.is_dir() {
        if let Ok(fd) = sys::open_dir_at(dir, name) {
            for (n, _) in sys::names(&fd).unwrap_or_default() {
                measure(ctl, &fd, &n)?;
            }
        }
    }
    Ok(())
}

fn ancestors(dir: &Path) -> Result<Vec<(u64, u64)>> {
    let real = dir.canonicalize().map_err(|e| Error::from(e).at(dir))?;
    real.ancestors().map(|p| sys::stat(p).map(|m| (m.dev, m.ino))).collect()
}

fn side(m: &Meta) -> Option<Side> {
    Some(Side { size: m.size, modified: m.mtime })
}

/// A free name like `photo (2).jpg`.
fn free_name(dir: impl AsFd, name: &OsStr) -> Result<OsString> {
    for n in 2..100_000 {
        let c = paths::numbered(name, n);
        if !sys::exists_at(&dir, &c)? {
            return Ok(c);
        }
    }
    Err(Error::new(Kind::Exists, "Too many copies with this name"))
}

enum Target {
    /// Use this name; `replace`: over what is there.
    Name { name: OsString, replace: bool },
    MergeInto,
    Skip,
}

impl Copier<'_> {
    /// Looks at what is already at the destination and asks when needed.
    fn target(&mut self, src: &Meta, dst: &Item) -> Result<Target> {
        let there = match sys::lstat_at(dst.dir, dst.name) {
            Err(Errno::NOENT) => return Ok(Target::Name { name: dst.name.into(), replace: false }),
            r => r.map_err(e_at(dst.path))?,
        };
        if there.same_file(src) {
            // Copied onto itself: a second copy beside it.
            return Ok(Target::Name { name: free_name(dst.dir, dst.name)?, replace: false });
        }
        let (kind, message, choices) = match (src.is_dir(), there.is_dir()) {
            (true, true) => (AskKind::FolderExists, "A folder with this name is already there", vec![Choice::Merge, Choice::KeepBoth, Choice::Skip, Choice::Stop]),
            (false, false) => (AskKind::FileExists, "A file with this name is already there", vec![Choice::Replace, Choice::KeepBoth, Choice::Skip, Choice::Stop]),
            _ => (AskKind::DifferentType, "Something of a different type has this name", vec![Choice::KeepBoth, Choice::Skip, Choice::Stop]),
        };
        let q = Question {
            kind,
            path: paths::display(dst.path),
            name: paths::display_os(dst.name),
            message: message.into(),
            error: None,
            incoming: side(src),
            existing: side(&there),
            choices,
        };
        Ok(match self.ctl.ask(q)? {
            Choice::Replace => Target::Name { name: dst.name.into(), replace: true },
            Choice::Merge => Target::MergeInto,
            Choice::KeepBoth => Target::Name { name: free_name(dst.dir, dst.name)?, replace: false },
            _ => {
                self.out.skipped += 1;
                Target::Skip
            }
        })
    }

    /// Copies one item (with everything inside). Returns the name it got.
    fn copy(&mut self, src: Item, dst: Item) -> Result<(Whole, Option<OsString>)> {
        self.ctl.check()?;
        self.ctl.now(src.path);
        let ctl = self.ctl;
        let mut out = std::mem::take(&mut self.out);
        let looked = with_retry(ctl, src.path, &mut out, |_| {
            let m = sys::lstat_at(src.dir, src.name).map_err(e_at(src.path))?;
            if m.is_dir() && self.above.contains(&(m.dev, m.ino)) {
                return Err(Error::invalid("A folder can't be copied or moved into itself").at(src.path));
            }
            Ok(m)
        });
        self.out = out;
        let Some(m) = looked? else { return Ok((false, None)) };
        let (name, replace, merge) = match self.target(&m, &dst)? {
            Target::Skip => return Ok((false, None)),
            Target::MergeInto => (dst.name.to_os_string(), false, true),
            Target::Name { name, replace } => (name, replace, false),
        };
        let to = dst.path.with_file_name(&name);
        if m.is_dir() {
            let whole = self.copy_folder(&src, &m, dst.dir, &name, &to, merge)?;
            return Ok((whole, whole.then_some(name)));
        }
        let mut out = std::mem::take(&mut self.out);
        let done = with_retry(ctl, src.path, &mut out, |_| {
            let before = ctl.bytes.load(Relaxed);
            let r = self.copy_leaf(&src, &m, dst.dir, &name, &to, replace);
            if r.is_err() {
                ctl.take_back(ctl.bytes.load(Relaxed) - before);
            }
            r
        });
        self.out = out;
        if done?.is_none() {
            return Ok((false, None));
        }
        ctl.add_item();
        Ok((true, Some(name)))
    }

    fn copy_folder(&mut self, src: &Item, m: &Meta, dir: &OwnedFd, name: &OsStr, to: &Path, merge: bool) -> Result<Whole> {
        let ctl = self.ctl;
        let mut out = std::mem::take(&mut self.out);
        let opened = with_retry(ctl, src.path, &mut out, |_| {
            let from = sys::open_dir_at(src.dir, src.name).map_err(e_at(src.path))?;
            let names = sys::names(&from).map_err(e_at(src.path))?;
            if !merge {
                // Private until its content and permissions are in place.
                rfs::mkdirat(dir, name, Mode::RWXU).map_err(e_at(to))?;
            }
            let into = sys::open_dir_at(dir, name).map_err(e_at(to))?;
            Ok((from, names, into))
        });
        self.out = out;
        let Some((from, names, into)) = opened? else { return Ok(false) };
        let mut whole = true;
        for (n, _) in names {
            let (sp, dp) = (src.path.join(&n), to.join(&n));
            whole &= self.copy(Item { dir: &from, name: &n, path: &sp }, Item { dir: &into, name: &n, path: &dp })?.0;
        }
        if !merge {
            // Best effort from here: some drives (FAT, network) keep neither permissions nor times.
            copy_attributes(&from, &into);
            let _ = rfs::fchmod(&into, Mode::from_raw_mode(m.mode & 0o1777));
            let _ = rfs::futimens(&into, &times(m));
        }
        ctl.add_item();
        Ok(whole)
    }

    /// A file, link or pipe.
    fn copy_leaf(&mut self, src: &Item, m: &Meta, dir: &OwnedFd, name: &OsStr, to: &Path, replace: bool) -> Result<()> {
        let place = |tmp: &OsStr| -> Result<()> {
            let r = if replace { rfs::renameat(dir, tmp, dir, name) } else { sys::rename_new(dir, tmp, dir, name) };
            r.map_err(|e| {
                let _ = rfs::unlinkat(dir, tmp, AtFlags::empty());
                Error::from(e).at(to)
            })
        };
        match m.kind {
            FileKind::Link => {
                let target = sys::readlink_at(src.dir, src.name).map_err(e_at(src.path))?;
                let tmp = sys::part_name();
                rfs::symlinkat(&target, dir, &tmp).map_err(|e| match e {
                    Errno::PERM | Errno::NOTSUP | Errno::NOSYS => Error::new(Kind::Unsupported, "This drive can't hold links").at(to),
                    e => Error::from(e).at(to),
                })?;
                place(&tmp)
            }
            FileKind::Pipe => {
                let tmp = sys::part_name();
                rfs::mknodat(dir, &tmp, FileType::Fifo, Mode::from_raw_mode(m.mode & 0o777), 0).map_err(e_at(to))?;
                place(&tmp)
            }
            FileKind::File => {
                if m.links > 1 {
                    if let Some(first) = self.linked.get(&(m.dev, m.ino)) {
                        let tmp = sys::part_name();
                        if rfs::linkat(CWD, first, dir, &tmp, AtFlags::empty()).is_ok() {
                            self.ctl.add_bytes(m.size);
                            return place(&tmp);
                        }
                    }
                }
                let tmp = sys::part_name();
                let r = self.copy_data(src, dir, &tmp, to);
                if r.is_err() {
                    let _ = rfs::unlinkat(dir, &tmp, AtFlags::empty());
                }
                r?;
                place(&tmp)?;
                if m.links > 1 {
                    self.linked.insert((m.dev, m.ino), to.to_path_buf());
                }
                Ok(())
            }
            _ => Err(Error::new(Kind::Unsupported, "This is a device or a program's connection point, not a file that can be copied").at(src.path)),
        }
    }

    fn copy_data(&mut self, src: &Item, dir: &OwnedFd, tmp: &OsStr, to: &Path) -> Result<()> {
        // NONBLOCK: if the file was swapped for a pipe, opening must not hang.
        let from = rfs::openat(src.dir, src.name, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK, Mode::empty()).map_err(e_at(src.path))?;
        let now = Meta::from(rfs::fstat(&from).map_err(e_at(src.path))?);
        if now.kind != FileKind::File {
            return Err(Error::invalid("It changed while it was being copied").at(src.path));
        }
        let into = rfs::openat(dir, tmp, NEW_FILE, Mode::RUSR | Mode::WUSR).map_err(e_at(to))?;
        if self.clone_ok && now.size > 0 {
            match rfs::ioctl_ficlone(&into, &from) {
                Ok(()) => {
                    self.ctl.add_bytes(now.size);
                    return finish(&from, &into, &now);
                }
                Err(_) => self.clone_ok = false,
            }
        }
        let _ = rfs::fadvise(&from, 0, None, rfs::Advice::Sequential);
        let sparse = now.disk < now.size && now.size > 1 << 20;
        if sparse {
            // Holes stay holes: a 100 GB virtual disk using 5 GB copies as 5 GB.
            rfs::ftruncate(&into, now.size).map_err(e_at(to))?;
            let mut pos = 0;
            while pos < now.size {
                let start = match rfs::seek(&from, SeekFrom::Data(pos)) {
                    Ok(s) => s,
                    Err(Errno::NXIO) => now.size,
                    Err(_) => pos,
                };
                let end = if start < now.size { rfs::seek(&from, SeekFrom::Hole(start)).unwrap_or(now.size).clamp(start, now.size) } else { now.size };
                self.ctl.add_bytes(start.min(now.size) - pos);
                self.copy_range(&from, &into, start, Some(end), src.path, to)?;
                pos = end.max(start).max(pos + 1);
            }
        } else {
            // To the real end, not the size seen before: a growing file is copied as far as it goes.
            self.copy_range(&from, &into, 0, None, src.path, to)?;
        }
        finish(&from, &into, &now)
    }

    fn copy_range(&mut self, from: &OwnedFd, into: &OwnedFd, start: u64, end: Option<u64>, sp: &Path, dp: &Path) -> Result<()> {
        let mut pos = start;
        let left = |pos: u64| end.map_or(CHUNK, |e| (e.saturating_sub(pos)).min(CHUNK as u64) as usize);
        while self.range_ok && left(pos) > 0 {
            self.ctl.check()?;
            let (mut a, mut b) = (pos, pos);
            match rfs::copy_file_range(from, Some(&mut a), into, Some(&mut b), left(pos)) {
                // Some file systems (/proc) say "nothing" for files that do have content: let plain reading decide.
                Ok(0) => break,
                Ok(n) => {
                    pos += n as u64;
                    self.ctl.add_bytes(n as u64);
                }
                Err(Errno::INTR) => {}
                Err(e @ (Errno::NOSPC | Errno::DQUOT | Errno::FBIG)) => return Err(Error::from(e).at(dp)),
                Err(_) => self.range_ok = false,
            }
        }
        let mut buf = Vec::new();
        while left(pos) > 0 {
            self.ctl.check()?;
            if buf.is_empty() {
                buf = vec![0u8; 1 << 20];
            }
            let want = left(pos).min(buf.len());
            let n = match rustix::io::pread(from, &mut buf[..want], pos) {
                Err(Errno::INTR) => continue,
                r => r.map_err(e_at(sp))?,
            };
            if n == 0 {
                break;
            }
            let mut done = 0;
            while done < n {
                match rustix::io::pwrite(into, &buf[done..n], pos + done as u64) {
                    Err(Errno::INTR) => continue,
                    r => done += r.map_err(e_at(dp))?,
                }
            }
            pos += n as u64;
            self.ctl.add_bytes(n as u64);
        }
        Ok(())
    }
}

fn times(m: &Meta) -> Timestamps {
    let t = |s: i64, ns: i64| Timespec { tv_sec: s, tv_nsec: ns as _ };
    Timestamps { last_access: t(m.atime, m.atime_ns), last_modification: t(m.mtime, m.mtime_ns) }
}

/// Permissions (never the set-user-ID bits: those must not travel with a copy), notes and times.
fn finish(from: &OwnedFd, into: &OwnedFd, m: &Meta) -> Result<()> {
    copy_attributes(from, into);
    let _ = rfs::fchmod(into, Mode::from_raw_mode(m.mode & 0o777));
    let _ = rfs::futimens(into, &times(m));
    Ok(())
}

/// Extended attributes (tags, comments, where a download came from) and access lists.
fn copy_attributes(from: &OwnedFd, into: &OwnedFd) {
    let mut list = vec![0u8; 64 << 10];
    let Ok(n) = rfs::flistxattr(from, &mut list) else { return };
    let mut value = vec![0u8; 64 << 10];
    for name in list[..n].split(|b| *b == 0).filter(|n| n.starts_with(b"user.") || *n == b"system.posix_acl_access" || *n == b"system.posix_acl_default") {
        let name = OsStr::new(std::str::from_utf8(name).unwrap_or(""));
        if let Ok(len) = rfs::fgetxattr(from, name, &mut value) {
            let _ = rfs::fsetxattr(into, name, &value[..len], XattrFlags::empty());
        }
    }
}

fn copier<'a>(ctl: &'a Ctl, dest: &Path) -> Result<Copier<'a>> {
    Ok(Copier { ctl, out: Outcome::default(), linked: HashMap::new(), above: ancestors(dest)?, clone_ok: true, range_ok: true })
}

/// Early "not enough room" beats failing after an hour. Only when nothing can be shared with the source drive.
fn check_room(ctl: &Ctl, dest: &OwnedFd, dest_path: &Path) -> Result<()> {
    let need = ctl.bytes_total.load(Relaxed);
    match sys::free_space(dest) {
        Some(free) if free < need => Err(Error::new(Kind::NoSpace, format!("Not enough room: {} needed, {} free", crate::query::human(need), crate::query::human(free))).at(dest_path)),
        _ => Ok(()),
    }
}

/// For drives that may be pulled out: "done" must mean written.
fn settle(ctl: &Ctl, dest: &OwnedFd, dest_path: &Path) -> Result<()> {
    if ctl.bytes.load(Relaxed) > 0 {
        ctl.now(Path::new("Finishing writing…"));
        rfs::syncfs(dest).map_err(e_at(dest_path))?;
    }
    Ok(())
}

pub fn copy(ctl: &Ctl, sources: &[PathBuf], dest: &Path) -> Result<Outcome> {
    let into = sys::open_dir(dest)?;
    let here = sys::stat(dest)?;
    let mut other_drive = false;
    for s in sources {
        let (d, n) = sys::parent_of(s)?;
        measure(ctl, &d, &n)?;
        other_drive |= sys::lstat_at(&d, &n).is_ok_and(|m| m.dev != here.dev);
    }
    if other_drive {
        check_room(ctl, &into, dest)?;
    }
    let mut c = copier(ctl, dest)?;
    let mut made = Vec::new();
    for s in sources {
        let (d, n) = sys::parent_of(s)?;
        let to = dest.join(&n);
        let fresh = !sys::exists_at(&into, &n)?;
        let (_, name) = c.copy(Item { dir: &d, name: &n, path: s }, Item { dir: &into, name: &n, path: &to })?;
        if let Some(name) = name {
            // Only what is new can be undone: a merged folder or replaced file held something before.
            if fresh || name != n {
                made.push(dest.join(&name));
            }
            c.out.created.push(paths::encode_os(&name));
        }
    }
    if other_drive {
        settle(ctl, &into, dest)?;
    }
    let mut out = c.out;
    out.touched.push(paths::encode(dest));
    out.undo = (!made.is_empty()).then(|| Undo::Created(made));
    Ok(out)
}

pub fn mv(ctl: &Ctl, sources: &[PathBuf], dest: &Path, confirmed: bool) -> Result<Outcome> {
    guard::check_all(sources, confirmed)?;
    let into = sys::open_dir(dest)?;
    let here = sys::stat(dest)?;
    // What stays on this drive only changes place; the rest is copied, then removed.
    let mut far = Vec::new();
    for s in sources {
        let (d, n) = sys::parent_of(s)?;
        let m = sys::lstat_at(&d, &n).map_err(e_at(s))?;
        if m.dev == here.dev {
            ctl.items_total.fetch_add(1, Relaxed);
        } else {
            measure(ctl, &d, &n)?;
            far.push(s);
        }
    }
    if !far.is_empty() {
        check_room(ctl, &into, dest)?;
    }
    let mut c = copier(ctl, dest)?;
    let mut moved = Vec::new();
    for s in sources {
        let (d, n) = sys::parent_of(s)?;
        let to = dest.join(&n);
        if let Some((name, clean)) = move_one(&mut c, Item { dir: &d, name: &n, path: s }, Item { dir: &into, name: &n, path: &to })? {
            c.out.created.push(paths::encode_os(&name));
            if clean {
                moved.push((s.clone(), dest.join(&name)));
            }
        }
        let from = paths::encode(s.parent().unwrap_or(s));
        if !c.out.touched.contains(&from) {
            c.out.touched.push(from);
        }
    }
    let mut out = c.out;
    out.touched.push(paths::encode(dest));
    out.undo = (!moved.is_empty()).then(|| Undo::Moved(moved));
    Ok(out)
}

/// Some((new name, can be undone)) when the item left its old place.
fn move_one(c: &mut Copier, src: Item, dst: Item) -> Result<Option<(OsString, bool)>> {
    c.ctl.check()?;
    c.ctl.now(src.path);
    let m = sys::lstat_at(src.dir, src.name).map_err(e_at(src.path))?;
    if m.is_dir() && c.above.contains(&(m.dev, m.ino)) {
        return Err(Error::invalid("A folder can't be copied or moved into itself").at(src.path));
    }
    if sys::lstat_at(dst.dir, dst.name).is_ok_and(|t| t.same_file(&m)) && rfs::fstat(src.dir).map(Meta::from)?.same_file(&rfs::fstat(dst.dir).map(Meta::from)?) {
        // Dropped where it already is.
        c.ctl.add_item();
        return Ok(None);
    }
    let (name, replace) = match c.target(&m, &dst)? {
        Target::Skip => return Ok(None),
        Target::Name { name, replace } => (name, replace),
        Target::MergeInto => {
            let ctl = c.ctl;
            let from = sys::open_dir_at(src.dir, src.name).map_err(e_at(src.path))?;
            let into = sys::open_dir_at(dst.dir, dst.name).map_err(e_at(dst.path))?;
            let names = sys::names(&from).map_err(e_at(src.path))?;
            ctl.items_total.fetch_add(names.len() as u64, Relaxed);
            for (n, _) in &names {
                let (sp, dp) = (src.path.join(n), dst.path.join(n));
                move_one(c, Item { dir: &from, name: n, path: &sp }, Item { dir: &into, name: n, path: &dp })?;
            }
            // Only if everything left; a skipped file keeps its folder.
            let gone = rfs::unlinkat(src.dir, src.name, AtFlags::REMOVEDIR).is_ok();
            ctl.add_item();
            return Ok(gone.then(|| (dst.name.into(), false)));
        }
    };
    let ctl = c.ctl;
    let to = dst.path.with_file_name(&name);
    let mut out = std::mem::take(&mut c.out);
    let step = with_retry(ctl, src.path, &mut out, |_| {
        let r = if replace { rfs::renameat(src.dir, src.name, dst.dir, &name) } else { sys::rename_new(src.dir, src.name, dst.dir, &name) };
        match r {
            Ok(()) => Ok(true),
            Err(Errno::XDEV) => Ok(false),
            Err(e) => Err(Error::from(e).at(src.path)),
        }
    });
    c.out = out;
    match step? {
        None => Ok(None),
        Some(true) => {
            ctl.add_item();
            Ok(Some((name, !replace)))
        }
        Some(false) => {
            // Another drive: copy everything, make sure it is written, and only then remove the original.
            let whole = if m.is_dir() {
                c.copy_folder(&src, &m, dst.dir, &name, &to, false)?
            } else {
                let mut out = std::mem::take(&mut c.out);
                let r = with_retry(ctl, src.path, &mut out, |_| c.copy_leaf(&src, &m, dst.dir, &name, &to, replace));
                c.out = out;
                ctl.add_item();
                r?.is_some()
            };
            if !whole {
                return Ok(None);
            }
            settle(ctl, dst.dir, dst.path)?;
            let mut out = std::mem::take(&mut c.out);
            let r = delete_tree(ctl, src.dir, src.name, src.path, m.dev, &mut out);
            c.out = out;
            r?;
            Ok(Some((name, !replace)))
        }
    }
}

/// Deletes an item and everything inside, staying on its own drive and never through a link.
pub(crate) fn delete_tree(ctl: &Ctl, dir: &OwnedFd, name: &OsStr, path: &Path, dev: u64, out: &mut Outcome) -> Result<Whole> {
    ctl.check()?;
    ctl.now(path);
    let Some(m) = with_retry(ctl, path, out, |_| sys::lstat_at(dir, name).map_err(e_at(path)))? else { return Ok(false) };
    if !m.is_dir() {
        let r = with_retry(ctl, path, out, |_| rfs::unlinkat(dir, name, AtFlags::empty()).map_err(e_at(path)))?;
        ctl.add_item();
        return Ok(r.is_some());
    }
    if m.dev != dev {
        out.problems.push(Problem { path: paths::display(path), message: "Another drive is connected here, so it was left alone".into() });
        return Ok(false);
    }
    let inside = with_retry(ctl, path, out, |_| {
        let fd = sys::open_dir_at(dir, name).map_err(e_at(path))?;
        let n = sys::names(&fd).map_err(e_at(path))?;
        Ok((fd, n))
    })?;
    let Some((fd, names)) = inside else { return Ok(false) };
    let mut whole = true;
    for (n, _) in names {
        whole &= delete_tree(ctl, &fd, &n, &path.join(&n), dev, out)?;
    }
    drop(fd);
    if whole {
        whole = with_retry(ctl, path, out, |_| rfs::unlinkat(dir, name, AtFlags::REMOVEDIR).map_err(e_at(path)))?.is_some();
    }
    ctl.add_item();
    Ok(whole)
}

/// Permanent: the interface has asked first.
pub fn delete(ctl: &Ctl, list: &[PathBuf], confirmed: bool) -> Result<Outcome> {
    guard::check_all(list, confirmed)?;
    let mut out = Outcome::default();
    for p in list {
        let (d, n) = sys::parent_of(p)?;
        measure(ctl, &d, &n)?;
    }
    ctl.bytes_total.store(0, Relaxed);
    for p in list {
        let (d, n) = sys::parent_of(p)?;
        let dev = sys::lstat_at(&d, &n).map_err(e_at(p))?.dev;
        delete_tree(ctl, &d, &n, p, dev, &mut out)?;
        let from = paths::encode(p.parent().unwrap_or(p));
        if !out.touched.contains(&from) {
            out.touched.push(from);
        }
    }
    Ok(out)
}

/// Returns the new path.
pub fn rename(path: &Path, name: &OsStr, confirmed: bool) -> Result<PathBuf> {
    paths::valid_name(name)?;
    guard::check(path, confirmed)?;
    let (d, old) = sys::parent_of(path)?;
    if old == name {
        return Ok(path.to_path_buf());
    }
    let to = path.with_file_name(name);
    match sys::rename_new(&d, &old, &d, name) {
        // `Photo.jpg` -> `photo.jpg` on a drive that ignores case (USB sticks): it "exists" because it is the same file.
        Err(Errno::EXIST) => {
            let (a, b) = (sys::lstat_at(&d, &old).map_err(e_at(path))?, sys::lstat_at(&d, name).map_err(e_at(&to))?);
            let same_text = old.to_string_lossy().to_lowercase() == name.to_string_lossy().to_lowercase();
            if a.same_file(&b) && same_text && !sys::names(&d)?.iter().any(|(n, _)| n == name) {
                rfs::renameat(&d, &old, &d, name).map_err(e_at(path))?;
            } else {
                return Err(Error::from(Errno::EXIST).at(&to));
            }
        }
        r => r.map_err(e_at(path))?,
    }
    Ok(to)
}

/// Many files at once: `photo {n}` -> `photo 1.jpg`, `photo 2.jpg`… All names are checked before anything changes.
pub fn rename_plan(list: &[PathBuf], pattern: &str, find: &str, replace: &str) -> Result<Vec<(PathBuf, OsString)>> {
    let width = list.len().to_string().len();
    let mut seen = std::collections::HashSet::new();
    let mut plan = Vec::new();
    for (i, p) in list.iter().enumerate() {
        let old = p.file_name().ok_or_else(|| Error::invalid("This can't be renamed"))?;
        let (stem, ext) = paths::split_ext(old);
        let new = if !find.is_empty() {
            // Names that aren't text can't be searched as text: they stay as they are.
            match old.to_str() {
                Some(t) => OsString::from(t.replace(find, replace)),
                None => old.to_os_string(),
            }
        } else {
            if !pattern.contains("{n}") && !pattern.contains("{name}") {
                return Err(Error::invalid("Use {n} for the number or {name} for the old name, so each file gets its own name"));
            }
            let mut n = OsString::from(pattern.replace("{n}", &format!("{:0width$}", i + 1)).replace("{name}", &stem.to_string_lossy()));
            n.push(ext);
            n
        };
        paths::valid_name(&new).map_err(|e| e.at(p))?;
        if !seen.insert((p.parent().map(Path::to_path_buf), new.clone())) {
            return Err(Error::new(Kind::Exists, format!("Two files would be called “{}”", paths::display_os(&new))));
        }
        plan.push((p.clone(), new));
    }
    for (p, new) in &plan {
        let to = p.with_file_name(new);
        if &to != p && sys::lstat(&to).is_ok() && !list.contains(&to) {
            return Err(Error::new(Kind::Exists, format!("“{}” is already there", paths::display_os(new))));
        }
    }
    Ok(plan)
}

pub fn rename_many(ctl: &Ctl, list: &[PathBuf], pattern: &str, find: &str, replace: &str) -> Result<Outcome> {
    guard::check_all(list, false)?;
    let plan = rename_plan(list, pattern, find, replace)?;
    ctl.items_total.store(plan.len() as u64, Relaxed);
    // Two steps, so `1 -> 2, 2 -> 3` can't collide with itself. If anything fails, everything goes back.
    let mut parked: Vec<(PathBuf, PathBuf, OsString)> = Vec::new();
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let r = (|| {
        for (p, new) in plan.iter().filter(|(p, n)| p.file_name() != Some(n)) {
            ctl.check()?;
            parked.push((p.clone(), rename(p, &OsString::from(format!(".zima-renaming-{}", sys::random_tag())), false)?, new.clone()));
        }
        while let Some((old, tmp, new)) = parked.last().cloned() {
            let to = rename(&tmp, &new, false).map_err(|e| Error { path: None, ..e }.at(&old))?;
            parked.pop();
            done.push((old, to));
            ctl.add_item();
        }
        Ok(())
    })();
    if let Err(e) = r {
        for (old, to) in done.iter().rev() {
            // Back through a free name: the original may be waiting under another file's old name.
            let _ = rename(to, &OsString::from(format!(".zima-renaming-{}", sys::random_tag())), false).map(|t| parked.push((old.clone(), t, OsString::new())));
        }
        for (old, tmp, _) in parked {
            let _ = old.file_name().map(|n| rename(&tmp, n, false));
        }
        return Err(e);
    }
    let mut out = Outcome { created: done.iter().filter_map(|(_, t)| t.file_name().map(paths::encode_os)).collect(), ..Default::default() };
    out.touched = list.iter().filter_map(|p| p.parent()).map(paths::encode).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    out.undo = (!done.is_empty()).then_some(Undo::Moved(done));
    Ok(out)
}

/// Moves one item into `dir` on the same drive, numbering its name when it is taken. Never replaces, never asks.
pub fn move_new(from: &Path, dir: &Path, name: &OsStr) -> Result<PathBuf> {
    guard::check(from, false)?;
    let (d, n) = sys::parent_of(from)?;
    let to = sys::open_dir(dir)?;
    let mut new = name.to_os_string();
    for i in 2..100_000 {
        match sys::rename_new(&d, &n, &to, &new) {
            Err(Errno::EXIST) => new = paths::numbered(name, i),
            r => return r.map(|_| dir.join(&new)).map_err(|e| Error::from(e).at(from)),
        }
    }
    Err(Error::from(Errno::EXIST).at(from))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum New {
    Folder,
    File,
    SymbolicLink,
    HardLink,
}

/// Creates an item called `name` in `dir` (numbered when `name` is taken and `number` is set). Links need `target`.
pub fn create(dir: &Path, name: &OsStr, what: New, target: Option<&Path>, number: bool) -> Result<PathBuf> {
    paths::valid_name(name)?;
    let fd = sys::open_dir(dir)?;
    let make = |n: &OsStr| -> rustix::io::Result<()> {
        match (what, target) {
            (New::Folder, _) => rfs::mkdirat(&fd, n, Mode::from_raw_mode(0o777)),
            (New::File, _) => rfs::openat(&fd, n, NEW_FILE, Mode::from_raw_mode(0o666)).map(drop),
            (New::SymbolicLink, Some(t)) => rfs::symlinkat(t, &fd, n),
            // Not following: a hard link to a link would surprise.
            (New::HardLink, Some(t)) => rfs::linkat(CWD, t, &fd, n, AtFlags::empty()),
            _ => Err(Errno::INVAL),
        }
    };
    let mut name = name.to_os_string();
    let first = name.clone();
    for i in 2.. {
        match make(&name) {
            Ok(()) => return Ok(dir.join(name)),
            Err(Errno::EXIST) if number && i < 10_000 => name = paths::numbered(&first, i),
            Err(Errno::XDEV) => return Err(Error::invalid("A hard link must be on the same drive as the file. Use a symbolic link instead")),
            Err(Errno::PERM) if what == New::HardLink => return Err(Error::new(Kind::Unsupported, "This can't have a hard link: folders can't, and some drives don't support them")),
            Err(e) => return Err(Error::from(e).at(&dir.join(&name))),
        }
    }
    unreachable!()
}
