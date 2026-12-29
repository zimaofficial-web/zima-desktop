//! An open folder. The whole list lives here, packed; the interface only ever asks for the rows on screen, so a folder
//! with a million files opens and scrolls like one with ten.
//!
//! Names come first (one pass over the folder, shown while still reading). Sizes and dates cost one call per file, so
//! they are read only for the rows on screen, or for every file when sorting by them.

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::kinds::{self, Family};
use crate::query::Query;
use crate::sys::{self, FileKind, Meta};
use crate::{meta, paths};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum SortBy {
    #[default]
    Name,
    Size,
    Modified,
    Type,
}

#[derive(Debug, Clone, Default)]
pub struct View {
    pub sort: SortBy,
    pub descending: bool,
    pub hidden: bool,
    pub filter: Query,
}

/// One row, ready to draw.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// Position in the current view.
    pub i: usize,
    /// The exact name, for sending back.
    pub id: String,
    /// The name to show.
    pub name: String,
    pub folder: bool,
    pub kind: FileKind,
    pub family: Family,
    pub ext: String,
    pub link: bool,
    /// A link whose target is gone.
    pub broken: bool,
    pub hidden: bool,
    pub size: u64,
    pub modified: i64,
    pub mode: String,
    pub executable: bool,
    pub owner: String,
    /// False when the details couldn't be read.
    pub known: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rows {
    pub version: u64,
    pub total: usize,
    /// Everything in the folder, before hidden files and the filter are taken out.
    pub all: usize,
    pub hidden: usize,
    pub loading: bool,
    pub error: Option<Error>,
    pub writable: bool,
    pub rows: Vec<Row>,
}

/// Size, time and mode of one file, packed (32 bytes; a million files = 32 MB).
#[derive(Clone, Copy)]
struct Stat {
    size: u64,
    mtime: i64,
    uid: u32,
    mode: u16,
    /// Kind of the target for a link, of the file otherwise.
    kind: FileKind,
    state: u8,
}
const UNREAD: u8 = 0;
const READ: u8 = 1;
const GONE: u8 = 2;
const BROKEN: u8 = 3;
const BLANK: Stat = Stat { size: 0, mtime: 0, uid: 0, mode: 0, kind: FileKind::Unknown, state: UNREAD };

/// The folder's content at one moment.
#[derive(Default)]
struct Data {
    arena: Vec<u8>,
    ends: Vec<u32>,
    kinds: Vec<FileKind>,
    hidden: Vec<bool>,
}

impl Data {
    fn len(&self) -> usize {
        self.kinds.len()
    }
    fn name(&self, i: u32) -> &[u8] {
        let i = i as usize;
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.arena[start..self.ends[i] as usize]
    }
    fn push(&mut self, name: &[u8], kind: FileKind, hidden: bool) {
        self.arena.extend_from_slice(name);
        self.ends.push(self.arena.len() as u32);
        self.kinds.push(kind);
        self.hidden.push(hidden);
    }
}

struct Shown {
    data: Arc<Data>,
    stats: Arc<RwLock<Vec<Stat>>>,
    order: Vec<u32>,
    hidden: usize,
}

pub struct Listing {
    pub id: u64,
    pub dir: PathBuf,
    shown: RwLock<Shown>,
    view: Mutex<View>,
    version: AtomicU64,
    loading: AtomicBool,
    error: Mutex<Option<Error>>,
    writable: AtomicBool,
    closed: AtomicBool,
    /// One load or re-sort at a time; a newer request makes the older one give up.
    turn: Mutex<()>,
    wanted: AtomicU64,
    notify: Box<dyn Fn(u64) + Send + Sync>,
}

/// Numbers inside names compare as numbers ("img9" before "img10"), letter case is ignored.
pub fn natural(a: &[u8], b: &[u8]) -> Ordering {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (x, y) = (a[i], b[j]);
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let run = |s: &[u8], from: usize| {
                let mut k = from;
                while k < s.len() && s[k] == b'0' {
                    k += 1;
                }
                let z = k;
                while k < s.len() && s[k].is_ascii_digit() {
                    k += 1;
                }
                (z, k)
            };
            let ((si, ei), (sj, ej)) = (run(a, i), run(b, j));
            let o = (ei - si).cmp(&(ej - sj)).then_with(|| a[si..ei].cmp(&b[sj..ej]));
            if o != Ordering::Equal {
                return o;
            }
            (i, j) = (ei, ej);
        } else if x < 0x80 && y < 0x80 {
            let o = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
            if o != Ordering::Equal {
                return o;
            }
            i += 1;
            j += 1;
        } else {
            // From the first accented or non-Latin letter on, compare the text itself without accents.
            let f = |s: &[u8]| crate::query::fold(&String::from_utf8_lossy(s));
            return f(&a[i..]).cmp(&f(&b[j..])).then_with(|| a.cmp(b));
        }
    }
    (a.len() - i).cmp(&(b.len() - j)).then_with(|| a.cmp(b))
}

fn pack(m: &Meta, state: u8) -> Stat {
    Stat { size: m.size, mtime: m.mtime, uid: m.uid, mode: m.mode as u16, kind: m.kind, state }
}

fn read_stat(dir: &sys::Dir, name: &[u8], kind: FileKind) -> Stat {
    let n = paths::name_from(name);
    match sys::lstat_at(dir, &n) {
        Err(_) => Stat { state: GONE, kind, ..BLANK },
        Ok(m) => {
            if m.kind != FileKind::Link {
                return pack(&m, READ);
            }
            match sys::stat_at(dir, &n) {
                Ok(t) => pack(&t, READ),
                Err(_) => pack(&m, BROKEN),
            }
        }
    }
}

impl Listing {
    /// Returns at once; reading happens on its own thread. `notify(version)` follows each visible change.
    pub fn open(id: u64, dir: PathBuf, view: View, notify: impl Fn(u64) + Send + Sync + 'static) -> Arc<Listing> {
        let l = Arc::new(Listing {
            id,
            dir,
            shown: RwLock::new(Shown { data: Arc::default(), stats: Arc::default(), order: Vec::new(), hidden: 0 }),
            view: Mutex::new(view),
            version: AtomicU64::new(0),
            loading: AtomicBool::new(true),
            error: Mutex::new(None),
            writable: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            turn: Mutex::new(()),
            wanted: AtomicU64::new(0),
            notify: Box::new(notify),
        });
        l.refresh();
        l
    }

    pub fn close(&self) {
        self.closed.store(true, Relaxed);
        self.wanted.fetch_add(1, Relaxed);
    }

    /// Reads the folder again. The rows on screen stay until the new ones are ready.
    pub fn refresh(self: &Arc<Self>) {
        self.loading.store(true, Relaxed);
        self.spawn(|me, ticket| me.load(ticket));
    }

    pub fn set_view(self: &Arc<Self>, view: View) {
        *self.view.lock() = view;
        self.loading.store(true, Relaxed);
        self.spawn(|me, ticket| {
            // A folder still being read (or never read) needs the full pass; this request replaced that one.
            let (data, stats) = {
                let s = me.shown.read();
                (s.data.clone(), s.stats.clone())
            };
            if stats.read().is_empty() || stats.read().len() != data.len() {
                return me.load(ticket);
            }
            me.arrange(ticket, data, stats, true);
            if me.wanted.load(Relaxed) == ticket {
                me.loading.store(false, Relaxed);
                me.bump();
            }
        });
    }

    pub fn view(&self) -> View {
        self.view.lock().clone()
    }

    fn spawn(self: &Arc<Self>, work: impl FnOnce(&Arc<Self>, u64) + Send + 'static) {
        let ticket = self.wanted.fetch_add(1, Relaxed) + 1;
        let me = self.clone();
        std::thread::spawn(move || {
            let _turn = me.turn.lock();
            if me.wanted.load(Relaxed) == ticket {
                work(&me, ticket);
            }
        });
    }

    fn bump(&self) {
        let v = self.version.fetch_add(1, Relaxed) + 1;
        if !self.closed.load(Relaxed) {
            (self.notify)(v);
        }
    }

    fn load(self: &Arc<Self>, ticket: u64) {
        let stale = || self.wanted.load(Relaxed) != ticket;
        let first = self.version.load(Relaxed) == 0;
        let mut data = Data::default();
        let mut known: Vec<Stat> = Vec::new();
        let started = Instant::now();
        let mut next_show = Duration::from_millis(60);
        let done = sys::view_dir(&self.dir).and_then(|fd| {
            self.writable.store(sys::can_write(&fd), Relaxed);
            sys::read_names(&fd, |e| {
                // An operation's unfinished file isn't something to show.
                if !sys::is_part_name(e.name) {
                    data.push(e.name, e.kind, e.hidden);
                    // A link's own details aren't what is shown: those of the file behind it are, read when needed.
                    known.push(e.meta.filter(|_| e.kind != FileKind::Link).map_or(BLANK, |m| pack(&m, READ)));
                }
                if data.len() & 0xFFF == 0 {
                    if stale() || data.arena.len() > u32::MAX as usize - 256 {
                        return false;
                    }
                    // First visit of a big folder: show what is there, more and more rarely.
                    if first && started.elapsed() > next_show {
                        next_show = started.elapsed() * 3;
                        let part = Data { arena: data.arena.clone(), ends: data.ends.clone(), kinds: data.kinds.clone(), hidden: data.hidden.clone() };
                        self.arrange(ticket, Arc::new(part), Arc::new(RwLock::new(known.clone())), false);
                        self.bump();
                    }
                }
                true
            })
            .map_err(|e| Error::from(e).at(&self.dir))
        });
        if stale() {
            return;
        }
        match done {
            Err(e) => {
                *self.error.lock() = Some(e);
                *self.shown.write() = Shown { data: Arc::default(), stats: Arc::default(), order: Vec::new(), hidden: 0 };
            }
            Ok(()) => {
                *self.error.lock() = None;
                data.arena.shrink_to_fit();
                self.arrange(ticket, Arc::new(data), Arc::new(RwLock::new(known)), true);
            }
        }
        if !stale() {
            self.loading.store(false, Relaxed);
            self.bump();
        }
    }

    /// Filters and sorts, then swaps the result in.
    fn arrange(&self, ticket: u64, data: Arc<Data>, stats: Arc<RwLock<Vec<Stat>>>, complete: bool) {
        let stale = || self.wanted.load(Relaxed) != ticket;
        let view = self.view.lock().clone();
        let by_meta = matches!(view.sort, SortBy::Size | SortBy::Modified);
        if complete && (by_meta || view.filter.needs_meta()) {
            self.read_all_stats(&data, &stats, &stale);
        }
        if stale() {
            return;
        }
        let st = stats.read();
        // Links and unknown types need one look to know whether they lead to a folder.
        let unsure: Vec<u32> = (0..data.len() as u32).filter(|&i| matches!(data.kinds[i as usize], FileKind::Link | FileKind::Unknown) && st[i as usize].state == UNREAD).collect();
        drop(st);
        if complete && !unsure.is_empty() {
            self.fill(&data, &stats, &unsure);
        }
        let st = stats.read();
        let folder = |i: u32| {
            let s = &st[i as usize];
            if s.state == READ { s.kind == FileKind::Folder } else { data.kinds[i as usize] == FileKind::Folder }
        };

        let hidden = (0..data.len() as u32).into_par_iter().filter(|&i| data.hidden[i as usize]).count();
        let q = &view.filter;
        let mut order: Vec<u32> = (0..data.len() as u32)
            .into_par_iter()
            .filter(|&i| {
                let name = data.name(i);
                if !view.hidden && data.hidden[i as usize] {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                let s = &st[i as usize];
                q.matches_name(name, folder(i)) && (!q.needs_meta() || (s.state != UNREAD && q.matches_meta(s.size, s.mtime, folder(i))))
            })
            .collect();
        let by_name = |a: u32, b: u32| natural(data.name(a), data.name(b));
        order.par_sort_unstable_by(|&a, &b| {
            // Folders stay first, whichever way the rest is turned.
            folder(b).cmp(&folder(a)).then_with(|| {
                let (x, y) = (&st[a as usize], &st[b as usize]);
                let o = match view.sort {
                    SortBy::Name => by_name(a, b),
                    SortBy::Size => x.size.cmp(&y.size).then_with(|| by_name(a, b)),
                    SortBy::Modified => x.mtime.cmp(&y.mtime).then_with(|| by_name(a, b)),
                    SortBy::Type => (kinds::family(data.name(a)) as u8).cmp(&(kinds::family(data.name(b)) as u8)).then_with(|| kinds::extension(data.name(a)).cmp(&kinds::extension(data.name(b)))).then_with(|| by_name(a, b)),
                };
                if view.descending { o.reverse() } else { o }
            })
        });
        drop(st);
        if !stale() {
            *self.shown.write() = Shown { data, stats, order, hidden };
        }
    }

    fn read_all_stats(&self, data: &Data, stats: &RwLock<Vec<Stat>>, stale: &(dyn Fn() -> bool + Sync)) {
        let todo: Vec<u32> = {
            let s = stats.read();
            (0..data.len() as u32).filter(|&i| s[i as usize].state == UNREAD).collect()
        };
        for part in todo.chunks(1 << 16) {
            if stale() {
                return;
            }
            self.fill(data, stats, part);
        }
    }

    fn fill(&self, data: &Data, stats: &RwLock<Vec<Stat>>, which: &[u32]) {
        // Opened for each batch: a window must not keep a USB drive busy.
        let Ok(fd) = sys::view_dir(&self.dir) else { return };
        let got: Vec<(u32, Stat)> = if which.len() < 64 {
            which.iter().map(|&i| (i, read_stat(&fd, data.name(i), data.kinds[i as usize]))).collect()
        } else {
            which.par_iter().with_min_len(32).map(|&i| (i, read_stat(&fd, data.name(i), data.kinds[i as usize]))).collect()
        };
        let mut s = stats.write();
        for (i, v) in got {
            s[i as usize] = v;
        }
    }

    pub fn rows(&self, offset: usize, count: usize) -> Rows {
        let count = count.min(2000);
        let (data, stats, ids, total, hidden) = {
            let s = self.shown.read();
            let ids: Vec<u32> = s.order.iter().skip(offset).take(count).copied().collect();
            (s.data.clone(), s.stats.clone(), ids, s.order.len(), s.hidden)
        };
        let missing: Vec<u32> = {
            let s = stats.read();
            ids.iter().copied().filter(|&i| s[i as usize].state == UNREAD).collect()
        };
        if !missing.is_empty() {
            self.fill(&data, &stats, &missing);
        }
        let s = stats.read();
        let rows = ids.iter().enumerate().map(|(k, &i)| make_row(offset + k, data.name(i), data.kinds[i as usize], data.hidden[i as usize], &s[i as usize])).collect();
        Rows {
            version: self.version.load(Relaxed),
            total,
            all: data.len(),
            hidden,
            loading: self.loading.load(Relaxed),
            error: self.error.lock().clone(),
            writable: self.writable.load(Relaxed),
            rows,
        }
    }

    /// Exact names of a stretch of the view (Shift-click over thousands of rows).
    pub fn ids(&self, from: usize, to: usize) -> Vec<String> {
        let s = self.shown.read();
        let to = to.min(s.order.len());
        if from >= to {
            return Vec::new();
        }
        s.order[from..to].iter().map(|&i| paths::encode_os(&paths::name_from(s.data.name(i)))).collect()
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        let want = paths::decode_os(id).ok()?;
        let want = paths::bytes(&want);
        let s = self.shown.read();
        s.order.iter().position(|&i| s.data.name(i) == want)
    }

    /// Typing jumps to the next name starting with `text`, from row `from` on, then round from the top.
    pub fn seek(&self, text: &str, from: usize) -> Option<usize> {
        let want = crate::query::fold(text);
        let s = self.shown.read();
        let n = s.order.len();
        (0..n).map(|k| (from + k) % n).find(|&k| crate::query::fold(&String::from_utf8_lossy(s.data.name(s.order[k]))).starts_with(&want))
    }

    /// The chosen files as full paths. `all`: everything in the view except `ids`.
    pub fn resolve(&self, all: bool, ids: &[String]) -> Result<Vec<PathBuf>> {
        let mut out = Vec::new();
        if !all {
            for id in ids {
                let n = paths::decode_os(id)?;
                paths::safe_name(&n)?;
                out.push(self.dir.join(n));
            }
            return Ok(out);
        }
        let except: std::collections::HashSet<std::ffi::OsString> = ids.iter().map(|i| paths::decode_os(i)).collect::<Result<_>>()?;
        let s = self.shown.read();
        for &i in &s.order {
            let n = paths::name_from(s.data.name(i));
            if !except.contains(&n) {
                out.push(self.dir.join(n));
            }
        }
        Ok(out)
    }
}

fn make_row(i: usize, name: &[u8], kind: FileKind, hidden: bool, s: &Stat) -> Row {
    let os = paths::name_from(name);
    let real = if s.state == READ { s.kind } else { kind };
    let folder = real == FileKind::Folder;
    Row {
        i,
        id: paths::encode_os(&os),
        name: paths::display_os(&os),
        folder,
        kind: real,
        family: if folder { Family::Folder } else { kinds::family(name) },
        ext: if folder { String::new() } else { kinds::extension(name) },
        link: kind == FileKind::Link || s.state == BROKEN,
        broken: s.state == BROKEN,
        hidden,
        size: if folder { 0 } else { s.size },
        modified: s.mtime,
        mode: meta::mode_text(real, s.mode as u32),
        executable: real == FileKind::File && meta::may_run(name, s.mode as u32),
        owner: meta::user_name(s.uid),
        known: matches!(s.state, READ | BROKEN),
    }
}

/// A single row for a path outside any open folder (search results, bookmarks).
pub fn row_for(path: &Path) -> Option<Row> {
    let (dir, name) = sys::parent_of(path).ok()?;
    let b = paths::bytes(OsStr::new(&name)).to_vec();
    let m = sys::lstat_at(&dir, &name).ok()?;
    let kind = m.kind;
    let mut r = make_row(0, &b, kind, sys::is_hidden(&b, &m), &read_stat(&dir, &b, kind));
    r.id = paths::encode(path);
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(l: &Arc<Listing>) -> Rows {
        for _ in 0..2000 {
            let r = l.rows(0, 500);
            if !r.loading {
                return r;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("still loading");
    }
    fn names(r: &Rows) -> Vec<&str> {
        r.rows.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["img10", "Img9", "img1", "éclair", "Echo", "zoo", "a01", "a1", "2", "10", "_x"];
        v.sort_by(|a, b| natural(a.as_bytes(), b.as_bytes()));
        assert_eq!(v, ["2", "10", "_x", "a01", "a1", "Echo", "éclair", "img1", "Img9", "img10", "zoo"]);
    }

    #[test]
    fn sorts_filters_and_describes() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        for (n, s) in [("b10.txt", 5), ("b9.txt", 50), ("a.jpg", 500), (".hid", 1), (".zima-part-0123456789abcdef", 9)] {
            std::fs::write(d.join(n), vec![0u8; s]).unwrap();
        }
        std::fs::create_dir(d.join("zdir")).unwrap();
        let here = crate::sys::open_dir(d).unwrap();
        crate::sys::make_link("zdir".as_ref(), &here, "link".as_ref()).unwrap();
        crate::sys::make_link("nowhere".as_ref(), &here, "bad".as_ref()).unwrap();
        drop(here);
        // On Windows a mark hides a file, not a dot.
        #[cfg(windows)]
        crate::sys::set_attributes(&d.join(".hid"), 2).unwrap();
        let l = Listing::open(1, d.to_path_buf(), View::default(), |_| {});
        let r = settle(&l);
        // A link to a folder sorts and opens like the folder; unfinished copies never show.
        assert_eq!(names(&r), ["link", "zdir", "a.jpg", "b9.txt", "b10.txt", "bad"]);
        assert_eq!((r.all, r.hidden, r.total), (7, 1, 6));
        assert!(r.rows[0].link && r.rows[0].folder && r.rows[5].broken && r.rows[2].size == 500 && r.writable);
        l.set_view(View { sort: SortBy::Size, descending: true, hidden: true, ..Default::default() });
        // A link has the size of its text on Linux, and none on Windows.
        let last: [&str; 3] = if cfg!(windows) { ["b10.txt", ".hid", "bad"] } else { ["bad", "b10.txt", ".hid"] };
        assert_eq!(names(&settle(&l)), [&["zdir", "link", "a.jpg", "b9.txt"][..], &last].concat());
        l.set_view(View { filter: crate::query::parse("txt", 0, 0), ..Default::default() });
        assert_eq!(names(&settle(&l)), ["b9.txt", "b10.txt"]);
        assert_eq!(l.resolve(true, &["b9.txt".into()]).unwrap(), [d.join("b10.txt")]);
        assert_eq!((l.position("b10.txt"), l.seek("B1", 0)), (Some(1), Some(1)));
        assert!(l.resolve(false, &["../x".into()]).is_err());
        std::fs::write(d.join("c.txt"), "").unwrap();
        l.refresh();
        assert_eq!(settle(&l).total, 3);
    }

    #[test]
    fn a_missing_folder_says_so() {
        let l = Listing::open(1, std::env::temp_dir().join("nope").join("nope"), View::default(), |_| {});
        assert_eq!(settle(&l).error.unwrap().kind, crate::Kind::NotFound);
    }
}
