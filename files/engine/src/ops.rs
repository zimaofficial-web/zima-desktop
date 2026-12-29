//! Copy, move, delete, create, rename. All work relative to open folders and never follow a link that appears on the way.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use crate::error::{Error, Kind, Result};
use crate::job::{AskKind, Choice, Ctl, Outcome, Problem, Question, Side, with_retry};
use crate::sys::{self, DataCopier, Dir, Errno, FileKind, Meta};
use crate::undo::Undo;
use crate::{guard, paths};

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
    data: DataCopier<'a>,
}

struct Item<'a> {
    dir: &'a Dir,
    name: &'a OsStr,
    path: &'a Path,
}

/// Counts files and bytes first, so progress means something. Unreadable parts are reported later, by the work itself.
fn measure(ctl: &Ctl, dir: &Dir, name: &OsStr) -> Result<()> {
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
    let real = paths::real(dir).map_err(|e| Error::from(e).at(dir))?;
    real.ancestors().map(|p| sys::stat(p).map(|m| (m.dev, m.ino))).collect()
}

fn side(m: &Meta) -> Option<Side> {
    Some(Side { size: m.size, modified: m.mtime })
}

/// A free name like `photo (2).jpg`.
fn free_name(dir: &Dir, name: &OsStr) -> Result<OsString> {
    for n in 2..100_000 {
        let c = paths::numbered(name, n);
        if !sys::exists_at(dir, &c)? {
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

    fn copy_folder(&mut self, src: &Item, m: &Meta, dir: &Dir, name: &OsStr, to: &Path, merge: bool) -> Result<Whole> {
        let ctl = self.ctl;
        let mut out = std::mem::take(&mut self.out);
        let opened = with_retry(ctl, src.path, &mut out, |_| {
            let from = sys::open_dir_at(src.dir, src.name).map_err(e_at(src.path))?;
            let names = sys::names(&from).map_err(e_at(src.path))?;
            if !merge {
                // Private until its content and permissions are in place.
                sys::mkdir(dir, name, true).map_err(e_at(to))?;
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
            sys::finish_folder(&from, &into, m);
        }
        ctl.add_item();
        Ok(whole)
    }

    /// A file, link or pipe.
    fn copy_leaf(&mut self, src: &Item, m: &Meta, dir: &Dir, name: &OsStr, to: &Path, replace: bool) -> Result<()> {
        let place = |tmp: &OsStr| -> Result<()> {
            let r = if replace { sys::rename_over(dir, tmp, dir, name) } else { sys::rename_new(dir, tmp, dir, name) };
            r.map_err(|e| {
                let _ = sys::unlink(dir, tmp);
                Error::from(e).at(to)
            })
        };
        match m.kind {
            FileKind::Link => {
                let tmp = sys::part_name();
                self.data.link((src.dir, src.name, src.path), dir, &tmp, to)?;
                place(&tmp)
            }
            FileKind::Pipe => {
                let tmp = sys::part_name();
                self.data.pipe(m, dir, &tmp, to)?;
                place(&tmp)
            }
            FileKind::File => {
                if m.links > 1 {
                    if let Some(first) = self.linked.get(&(m.dev, m.ino)) {
                        let tmp = sys::part_name();
                        if sys::hard_link_path(first, dir, &tmp).is_ok() {
                            self.ctl.add_bytes(m.size);
                            return place(&tmp);
                        }
                    }
                }
                let tmp = sys::part_name();
                let r = self.data.file((src.dir, src.name, src.path), dir, &tmp, to);
                if r.is_err() {
                    let _ = sys::unlink(dir, &tmp);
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
}

fn copier<'a>(ctl: &'a Ctl, dest: &Path) -> Result<Copier<'a>> {
    Ok(Copier { ctl, out: Outcome::default(), linked: HashMap::new(), above: ancestors(dest)?, data: DataCopier::new(ctl) })
}

/// Early "not enough room" beats failing after an hour. Only when nothing can be shared with the source drive.
fn check_room(ctl: &Ctl, dest: &Dir, dest_path: &Path) -> Result<()> {
    let need = ctl.bytes_total.load(Relaxed);
    match sys::free_space(dest) {
        Some(free) if free < need => Err(Error::new(Kind::NoSpace, format!("Not enough room: {} needed, {} free", crate::query::human(need), crate::query::human(free))).at(dest_path)),
        _ => Ok(()),
    }
}

/// For drives that may be pulled out: "done" must mean written.
fn settle(ctl: &Ctl, dest: &Dir, dest_path: &Path) -> Result<()> {
    if ctl.bytes.load(Relaxed) > 0 {
        ctl.now(Path::new("Finishing writing…"));
        sys::sync(dest).map_err(e_at(dest_path))?;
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
    if sys::lstat_at(dst.dir, dst.name).is_ok_and(|t| t.same_file(&m)) && sys::meta_of(src.dir)?.same_file(&sys::meta_of(dst.dir)?) {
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
            drop((from, into));
            let gone = sys::rmdir(src.dir, src.name).is_ok();
            ctl.add_item();
            return Ok(gone.then(|| (dst.name.into(), false)));
        }
    };
    let ctl = c.ctl;
    let to = dst.path.with_file_name(&name);
    let mut out = std::mem::take(&mut c.out);
    let step = with_retry(ctl, src.path, &mut out, |_| {
        let r = if replace { sys::rename_over(src.dir, src.name, dst.dir, &name) } else { sys::rename_new(src.dir, src.name, dst.dir, &name) };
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
pub(crate) fn delete_tree(ctl: &Ctl, dir: &Dir, name: &OsStr, path: &Path, dev: u64, out: &mut Outcome) -> Result<Whole> {
    ctl.check()?;
    ctl.now(path);
    let Some(m) = with_retry(ctl, path, out, |_| sys::lstat_at(dir, name).map_err(e_at(path)))? else { return Ok(false) };
    if !m.is_dir() {
        let r = with_retry(ctl, path, out, |_| sys::unlink(dir, name).map_err(e_at(path)))?;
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
        whole = with_retry(ctl, path, out, |_| sys::rmdir(dir, name).map_err(e_at(path)))?.is_some();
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
                sys::rename_over(&d, &old, &d, name).map_err(e_at(path))?;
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
    let make = |n: &OsStr| -> sys::SysResult<()> {
        match (what, target) {
            (New::Folder, _) => sys::mkdir(&fd, n, false),
            (New::File, _) => sys::create_file(&fd, n, false).map(drop),
            (New::SymbolicLink, Some(t)) => sys::make_link(t, &fd, n),
            // Not following: a hard link to a link would surprise.
            (New::HardLink, Some(t)) => sys::hard_link_path(t, &fd, n),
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
