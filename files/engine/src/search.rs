//! Live search inside a folder: walks it on several threads and hands over matches as they are found. Always up to
//! date and able to look inside files; the index (index.rs) answers for the whole computer at once.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use memchr::memmem;
use parking_lot::Mutex;

use crate::error::Result;
use crate::job::{Ctl, Outcome};
use crate::listing::Row;
use crate::query::{Query, fold};
use crate::sys::{self, FileKind};
use crate::{listing, mounts};

/// More would not be read by anyone, and would only fill memory.
pub const MAX_HITS: usize = 10_000;
/// `contents:` skips anything bigger, and anything that isn't text.
const MAX_TEXT: u64 = 20_000_000;

pub struct Options {
    pub hidden: bool,
    /// Stay on the folder's own drive.
    pub one_drive: bool,
}

struct Walk<'a> {
    ctl: &'a Ctl,
    q: &'a Query,
    opt: &'a Options,
    dev: u64,
    hits: AtomicUsize,
    unreadable: AtomicU64,
    batch: Mutex<Vec<Row>>,
    emit: &'a (dyn Fn(Vec<Row>) + Sync),
}

pub fn run(ctl: &Ctl, dir: &Path, q: &Query, opt: &Options, emit: &(dyn Fn(Vec<Row>) + Sync)) -> Result<Outcome> {
    let dev = sys::stat(dir)?.dev;
    let w = Walk { ctl, q, opt, dev, hits: AtomicUsize::new(0), unreadable: AtomicU64::new(0), batch: Mutex::default(), emit };
    // Its own threads: the shared pool keeps sorting and drawing folders meanwhile.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).stack_size(8 << 20).build().map_err(|e| crate::Error::new(crate::Kind::Other, e.to_string()))?;
    pool.scope(|s| w.folder(s, dir.to_path_buf()));
    ctl.check()?;
    let rest = std::mem::take(&mut *w.batch.lock());
    if !rest.is_empty() {
        emit(rest);
    }
    let hits = w.hits.load(Relaxed);
    Ok(Outcome { result: serde_json::json!({ "hits": hits.min(MAX_HITS), "more": hits >= MAX_HITS, "unreadable": w.unreadable.load(Relaxed) }), ..Default::default() })
}

impl<'a> Walk<'a> {
    fn folder<'s>(&'s self, s: &rayon::Scope<'s>, dir: PathBuf) {
        if self.ctl.check().is_err() || self.hits.load(Relaxed) >= MAX_HITS {
            return;
        }
        self.ctl.now(&dir);
        let Ok(fd) = sys::open_dir(&dir) else {
            self.unreadable.fetch_add(1, Relaxed);
            return;
        };
        let mut count = 0;
        let r = sys::read_names(&fd, |name, kind| {
            count += 1;
            if (!self.opt.hidden && name.first() == Some(&b'.')) || sys::is_part_name(name) {
                return true;
            }
            let os = crate::paths::name_from(name);
            let kind = if kind == FileKind::Unknown { sys::lstat_at(&fd, &os).map_or(kind, |m| m.kind) } else { kind };
            let folder = kind == FileKind::Folder;
            if self.q.matches_name(name, folder) {
                self.hit(&fd, &dir, &os, folder);
            }
            // Links to folders are listed, not entered: no loops, nothing counted twice.
            if folder {
                let sub = dir.join(&os);
                if !self.opt.one_drive || sys::lstat_at(&fd, &os).is_ok_and(|m| m.dev == self.dev) {
                    s.spawn(move |s| self.folder(s, sub));
                }
            }
            self.hits.load(Relaxed) < MAX_HITS && !self.ctl.stopped()
        });
        if r.is_err() {
            self.unreadable.fetch_add(1, Relaxed);
        }
        self.ctl.items.fetch_add(count, Relaxed);
    }

    fn hit(&self, fd: &std::os::fd::OwnedFd, dir: &Path, name: &std::ffi::OsStr, folder: bool) {
        if self.q.needs_meta() || self.q.contents.is_some() {
            let Ok(m) = sys::stat_at(fd, name) else { return };
            if !self.q.matches_meta(m.size, m.mtime, folder) {
                return;
            }
            if let Some(text) = &self.q.contents {
                if m.kind != FileKind::File || m.size == 0 || m.size > MAX_TEXT || !contains(fd, name, text) {
                    return;
                }
            }
        }
        let Some(row) = listing::row_for(&dir.join(name)) else { return };
        if self.hits.fetch_add(1, Relaxed) >= MAX_HITS {
            return;
        }
        let full = {
            let mut b = self.batch.lock();
            b.push(row);
            // The first matches at once, later ones in groups.
            (b.len() >= 100 || self.hits.load(Relaxed) < 20).then(|| std::mem::take(&mut *b))
        };
        if let Some(b) = full {
            (self.emit)(b);
        }
    }
}

fn contains(fd: &std::os::fd::OwnedFd, name: &std::ffi::OsStr, text: &str) -> bool {
    use rustix::fs::{Mode, OFlags, openat};
    use std::io::Read;
    let Ok(f) = openat(fd, name, OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK, Mode::empty()) else { return false };
    let mut b = Vec::new();
    if std::fs::File::from(f).take(MAX_TEXT).read_to_end(&mut b).is_err() || memchr::memchr(0, &b[..b.len().min(8192)]).is_some() {
        return false;
    }
    let want = fold(text);
    memmem::find(fold(&String::from_utf8_lossy(&b)).as_bytes(), want.as_bytes()).is_some()
}

/// Whether walking here is cheap enough to do unasked.
pub fn is_local(dir: &Path) -> bool {
    !mounts::holding(dir).is_some_and(|m| mounts::is_network(&m.fs))
}
