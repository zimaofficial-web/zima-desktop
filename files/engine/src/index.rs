//! The search index: every name in the home folder (and other folders the person adds) in one compact file, mapped
//! into memory. Searching a million names is one pass over about 20 MB of text: milliseconds, no database.
//!
//! Refreshing asks each folder for its modification time and reads only the folders that changed. It runs in the
//! background at the lowest priority. The file is private to the person (0600), never leaves the computer, and can be
//! switched off, which deletes it.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use memchr::memmem;
use memmap2::Mmap;
use parking_lot::RwLock;
use serde::Serialize;

use crate::error::{Error, Result};
use crate::listing::{self, Row};
use crate::query::{Query, fold};
use crate::sys::{self, FileKind};
use crate::{kinds, paths};

const MAGIC: &[u8; 8] = b"ZFINDEX2";
const NONE: u32 = u32::MAX;
/// Folders whose content is machinery: caches, version control, package stores.
const SKIP: &[&str] = &[".cache", ".git", ".hg", ".svn", "node_modules", ".Trash", "__pycache__", ".npm", ".cargo", ".rustup", ".gradle", ".m2", ".var", ".steam", ".mozilla", ".thunderbird", "AppData", "$Recycle.Bin", "System Volume Information"];

// File layout: header (8 x u64), then folders, entry folder numbers, entry name ends, folded name ends (u32 each),
// kinds (u8), names, folded names. Everything little-endian and rebuilt whole, written beside and renamed into place.
#[derive(Clone, Copy)]
struct Counts {
    built: i64,
    folders: usize,
    entries: usize,
    names: usize,
    folded: usize,
}

/// One folder: its own entry number (or NONE for a root), modification time, first child entry and how many.
#[derive(Clone, Copy)]
struct Folder {
    entry: u32,
    first: u32,
    count: u32,
    mtime: i64,
}
const FOLDER: usize = 20;

pub struct Index {
    map: Mmap,
    c: Counts,
    roots: Vec<PathBuf>,
    at: [usize; 7],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub rows: Vec<Row>,
    pub total: usize,
    pub built: i64,
    pub ms: u64,
}

impl Index {
    fn u32(&self, part: usize, i: usize) -> u32 {
        let o = self.at[part] + i * 4;
        u32::from_le_bytes(self.map[o..o + 4].try_into().unwrap())
    }
    fn folder(&self, i: usize) -> Folder {
        let o = self.at[0] + i * FOLDER;
        let b = &self.map[o..o + FOLDER];
        let w = |k: usize| u32::from_le_bytes(b[k..k + 4].try_into().unwrap());
        Folder { entry: w(0), first: w(4), count: w(8), mtime: i64::from_le_bytes(b[12..20].try_into().unwrap()) }
    }
    fn span(&self, ends: usize, base: usize, i: usize) -> &[u8] {
        let a = if i == 0 { 0 } else { self.u32(ends, i - 1) as usize };
        &self.map[self.at[base] + a..self.at[base] + self.u32(ends, i) as usize]
    }
    /// The name without its closing NUL.
    fn name(&self, i: usize) -> &[u8] {
        self.span(2, 5, i).split_last().map_or(b"", |(_, n)| n)
    }
    fn folded(&self, i: usize) -> &[u8] {
        self.span(3, 6, i).split_last().map_or(b"", |(_, n)| n)
    }
    fn is_folder(&self, i: usize) -> bool {
        self.map[self.at[4] + i] == FileKind::Folder as u8
    }

    pub fn path(&self, entry: usize) -> PathBuf {
        let mut parts = vec![entry];
        let mut f = self.u32(1, entry) as usize;
        let root = loop {
            let e = self.folder(f).entry;
            if e == NONE || parts.len() > 4096 {
                break f;
            }
            parts.push(e as usize);
            f = self.u32(1, e as usize) as usize;
        };
        let mut p = self.roots.get(root).cloned().unwrap_or_default();
        for i in parts.into_iter().rev() {
            p.push(paths::name_from(self.name(i)));
        }
        p
    }

    pub fn open(file: &Path) -> Result<Index> {
        let bad = || Error::invalid("The search index is damaged and will be rebuilt");
        let f = std::fs::File::open(file)?;
        // Safe to map: the file is only ever replaced whole, never changed in place.
        let map = unsafe { Mmap::map(&f) }?;
        if map.len() < 72 || &map[..8] != MAGIC {
            return Err(bad());
        }
        let w = |i: usize| u64::from_le_bytes(map[8 + i * 8..16 + i * 8].try_into().unwrap());
        let big = map.len() as u64;
        if (1..7).any(|i| w(i) > big) {
            return Err(bad());
        }
        let c = Counts { built: w(0) as i64, folders: w(1) as usize, entries: w(2) as usize, names: w(3) as usize, folded: w(4) as usize };
        let roots_len = w(5) as usize;
        let a0 = 72 + roots_len;
        let a1 = a0 + c.folders * FOLDER;
        let a2 = a1 + c.entries * 4;
        let a3 = a2 + c.entries * 4;
        let a4 = a3 + c.entries * 4;
        let a5 = a4 + c.entries;
        let a6 = a5 + c.names;
        if a6 + c.folded != map.len() || blake3::hash(&map[72..]).as_bytes()[..8] != map[64..72] {
            return Err(bad());
        }
        let roots: Vec<PathBuf> = map[72..a0].split(|b| *b == 0).filter(|r| !r.is_empty()).map(|r| PathBuf::from(paths::name_from(r))).collect();
        Ok(Index { c, roots, at: [a0, a1, a2, a3, a4, a5, a6], map })
    }

    /// The best `limit` matches and how many there are. Items deleted since the last refresh are left out.
    pub fn search(&self, q: &Query, limit: usize, hidden: bool, inside: Option<&Path>) -> Found {
        let t = std::time::Instant::now();
        let folded = &self.map[self.at[6]..self.at[6] + self.c.folded];
        let mut hits: Vec<(i32, u32)> = Vec::new();
        let mut consider = |i: usize| {
            if q.matches_folded(self.folded(i), self.name(i), self.is_folder(i)) && (hidden || !self.name(i).starts_with(b".")) {
                hits.push((self.score(q, i), i as u32));
            }
        };
        match q.words.iter().max_by_key(|w| w.len()) {
            // One pass over all names at memory speed for the longest word; the rest is checked on what it finds.
            Some(w) => {
                let mut last = usize::MAX;
                for pos in memmem::find_iter(folded, w.as_bytes()) {
                    let i = self.entry_at(pos);
                    if i != last {
                        last = i;
                        consider(i);
                    }
                }
            }
            None => (0..self.c.entries).for_each(consider),
        }
        // Size and date live on the drive, not in the index: checked best matches first.
        hits.sort_unstable();
        let meta = q.needs_meta();
        let mut total = if meta || inside.is_some() { 0 } else { hits.len() };
        let mut rows = Vec::new();
        let cap = if meta { 200_000 } else { usize::MAX };
        for &(_, i) in hits.iter().take(cap) {
            if rows.len() >= limit && !meta && inside.is_none() {
                break;
            }
            let p = self.path(i as usize);
            if inside.is_some_and(|d| !p.starts_with(d)) {
                continue;
            }
            if meta {
                match sys::stat(&p) {
                    Ok(m) if q.matches_meta(m.size, m.mtime, m.is_dir()) => {}
                    _ => continue,
                }
            }
            if meta || inside.is_some() {
                total += 1;
            }
            if rows.len() < limit {
                match listing::row_for(&p) {
                    Some(r) => rows.push(r),
                    None => total = total.saturating_sub(1),
                }
            }
        }
        Found { rows, total, built: self.c.built, ms: t.elapsed().as_millis() as u64 }
    }

    /// Which entry's folded name covers byte `pos`.
    fn entry_at(&self, pos: usize) -> usize {
        let (mut lo, mut hi) = (0, self.c.entries);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.u32(3, mid) as usize <= pos { lo = mid + 1 } else { hi = mid }
        }
        lo
    }

    /// Lower is better: the exact name, then names starting with it, then a word starting with it; shorter first.
    fn score(&self, q: &Query, i: usize) -> i32 {
        let n = self.folded(i);
        let Some(w) = q.words.first().map(|w| w.as_bytes()) else { return n.len() as i32 };
        let stem = n.iter().rposition(|c| *c == b'.').filter(|p| *p > 0).map_or(n, |p| &n[..p]);
        let place = match memmem::find(n, w) {
            _ if n == w || stem == w => 0,
            Some(0) => 1000,
            Some(p) if !n[p - 1].is_ascii_alphanumeric() && n[p - 1] < 0x80 => 2000,
            _ => 3000,
        };
        place + n.len().min(255) as i32 + if n.starts_with(b".") { 5000 } else { 0 }
    }

    /// How many files of each family, and the newest: for suggestions.
    pub fn families(&self) -> HashMap<kinds::Family, usize> {
        let mut m = HashMap::new();
        for i in 0..self.c.entries {
            let f = if self.is_folder(i) { kinds::Family::Folder } else { kinds::family(self.name(i)) };
            *m.entry(f).or_insert(0) += 1;
        }
        m
    }
}

#[derive(Default)]
struct Builder {
    folders: Vec<Folder>,
    parent: Vec<u32>,
    ends: Vec<u32>,
    fends: Vec<u32>,
    kinds: Vec<u8>,
    names: Vec<u8>,
    folded: Vec<u8>,
}

impl Builder {
    fn push(&mut self, folder: u32, name: &[u8], kind: u8) {
        self.parent.push(folder);
        self.names.extend_from_slice(name);
        self.names.push(0);
        self.ends.push(self.names.len() as u32);
        self.folded.extend_from_slice(fold(&String::from_utf8_lossy(name)).as_bytes());
        self.folded.push(0);
        self.fends.push(self.folded.len() as u32);
        self.kinds.push(kind);
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Built {
    pub entries: usize,
    pub folders: usize,
    /// Folders read again because they changed.
    pub read: usize,
    pub ms: u64,
    pub bytes: usize,
}

pub fn build(roots: &[PathBuf], file: &Path, old: Option<&Index>, stop: &AtomicBool) -> Result<Built> {
    let t = std::time::Instant::now();
    let now = sys::now();
    // What the last run knew, by path. A folder touched just before it ran may have changed again unseen: read those.
    let mut known: HashMap<PathBuf, usize> = HashMap::new();
    if let Some(o) = old {
        for f in 0..o.c.folders {
            let e = o.folder(f).entry;
            let p = if e == NONE { o.roots.get(f).cloned().unwrap_or_default() } else { o.path(e as usize) };
            known.insert(p, f);
        }
    }
    let mut b = Builder::default();
    let mut read = 0;
    let mut queue: std::collections::VecDeque<(PathBuf, u32, u64)> = Default::default();
    for r in roots {
        b.folders.push(Folder { entry: NONE, first: 0, count: 0, mtime: 0 });
        let dev = sys::stat(r).map(|m| m.dev).unwrap_or(0);
        queue.push_back((r.clone(), (b.folders.len() - 1) as u32, dev));
    }
    while let Some((dir, id, dev)) = queue.pop_front() {
        if stop.load(Relaxed) {
            return Err(Error::cancelled());
        }
        // Room for every offset in 32 bits.
        if b.names.len() > 3_800_000_000 || b.folded.len() > 3_800_000_000 {
            break;
        }
        let Ok(m) = sys::lstat(&dir) else { continue };
        // Other drives come and go: they are searched live. Links are listed, not entered.
        if !m.is_dir() || m.dev != dev {
            continue;
        }
        let first = b.parent.len() as u32;
        let same = old.and_then(|o| known.get(&dir).map(|f| (o, o.folder(*f)))).filter(|(o, f)| f.mtime == m.mtime && m.mtime < o.c.built - 2 && f.mtime != 0);
        match same {
            Some((o, f)) => {
                for i in f.first..f.first + f.count {
                    b.push(id, o.name(i as usize), o.map[o.at[4] + i as usize]);
                }
            }
            None => {
                read += 1;
                if let Ok(fd) = sys::view_dir(&dir) {
                    let _ = sys::read_names(&fd, |e| {
                        let (n, k) = (e.name, e.kind);
                        if !sys::is_part_name(n) {
                            let k = if k == FileKind::Unknown { sys::lstat_at(&fd, &paths::name_from(n)).map_or(k, |m| m.kind) } else { k };
                            b.push(id, n, k as u8);
                        }
                        true
                    });
                }
            }
        }
        let count = b.parent.len() as u32 - first;
        let f = &mut b.folders[id as usize];
        (f.first, f.count, f.mtime) = (first, count, m.mtime);
        for i in first..first + count {
            if b.kinds[i as usize] == FileKind::Folder as u8 {
                let s = if i == 0 { 0 } else { b.ends[i as usize - 1] as usize };
                let name = paths::name_from(&b.names[s..b.ends[i as usize] as usize - 1]);
                if SKIP.iter().any(|x| name == OsStr::new(x)) || (name == OsStr::new("Trash") && dir.ends_with(".local/share")) {
                    continue;
                }
                b.folders.push(Folder { entry: i, first: 0, count: 0, mtime: 0 });
                queue.push_back((dir.join(name), (b.folders.len() - 1) as u32, dev));
            }
        }
    }
    let bytes = write(&b, roots, file, now)?;
    Ok(Built { entries: b.parent.len(), folders: b.folders.len(), read, ms: t.elapsed().as_millis() as u64, bytes })
}

fn write(b: &Builder, roots: &[PathBuf], file: &Path, now: i64) -> Result<usize> {
    let mut body = Vec::with_capacity(b.names.len() + b.folded.len() + b.parent.len() * 13 + b.folders.len() * FOLDER + 256);
    for r in roots {
        body.extend_from_slice(paths::bytes(r.as_os_str()));
        body.push(0);
    }
    let roots_len = body.len();
    for f in &b.folders {
        for v in [f.entry, f.first, f.count] {
            body.extend_from_slice(&v.to_le_bytes());
        }
        body.extend_from_slice(&f.mtime.to_le_bytes());
    }
    for v in [&b.parent, &b.ends, &b.fends] {
        body.extend(v.iter().flat_map(|x| x.to_le_bytes()));
    }
    body.extend_from_slice(&b.kinds);
    body.extend_from_slice(&b.names);
    body.extend_from_slice(&b.folded);
    let mut head = MAGIC.to_vec();
    for v in [now as u64, b.folders.len() as u64, b.parent.len() as u64, b.names.len() as u64, b.folded.len() as u64, roots_len as u64, 0] {
        head.extend_from_slice(&v.to_le_bytes());
    }
    let sum = blake3::hash(&body);
    head.truncate(64);
    head.extend_from_slice(&sum.as_bytes()[..8]);
    let dir = file.parent().ok_or_else(|| Error::invalid("no folder for the index"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(sys::part_name());
    let r = (|| -> Result<()> {
        let mut f = sys::private_file(&tmp)?;
        f.write_all(&head)?;
        f.write_all(&body)?;
        f.sync_all()?;
        // Windows can't replace a file that is still being read from memory, but it can be moved aside. What is left
        // over goes the next time.
        #[cfg(windows)]
        if let Some(dir) = file.parent() {
            for old in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "old")) {
                let _ = std::fs::remove_file(old.path());
            }
            let aside = dir.join(format!("{}.old", sys::random_tag()));
            let _ = std::fs::rename(file, &aside);
            std::fs::rename(&tmp, file)?;
            let _ = std::fs::remove_file(aside);
        }
        #[cfg(target_os = "linux")]
        std::fs::rename(&tmp, file)?;
        Ok(())
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.map(|_| head.len() + body.len())
}

/// The index the app keeps: loaded once, refreshed in the background.
pub struct Service {
    file: PathBuf,
    roots: RwLock<Vec<PathBuf>>,
    current: RwLock<Option<Arc<Index>>>,
    busy: AtomicBool,
    stop: AtomicBool,
}

impl Service {
    pub fn new(file: PathBuf, roots: Vec<PathBuf>) -> Arc<Service> {
        let current = Index::open(&file).ok().map(Arc::new);
        Arc::new(Service { file, roots: RwLock::new(roots), current: RwLock::new(current), busy: AtomicBool::new(false), stop: AtomicBool::new(false) })
    }
    pub fn get(&self) -> Option<Arc<Index>> {
        self.current.read().clone()
    }
    pub fn busy(&self) -> bool {
        self.busy.load(Relaxed)
    }
    pub fn built(&self) -> Option<i64> {
        self.current.read().as_ref().map(|i| i.c.built)
    }
    pub fn entries(&self) -> usize {
        self.current.read().as_ref().map_or(0, |i| i.c.entries)
    }
    /// Off: stops a running refresh and deletes the file.
    pub fn clear(&self) {
        self.stop.store(true, Relaxed);
        *self.current.write() = None;
        let _ = std::fs::remove_file(&self.file);
    }
    /// Refreshes on this thread (call it from one of your own, already lowered in priority).
    pub fn refresh(&self) -> Result<Option<Built>> {
        if self.busy.swap(true, Relaxed) {
            return Ok(None);
        }
        self.stop.store(false, Relaxed);
        let old = self.get();
        let roots = self.roots.read().clone();
        let usable = old.as_deref().filter(|o| o.roots == roots);
        let r = build(&roots, &self.file, usable, &self.stop).and_then(|b| {
            let new = Index::open(&self.file)?;
            if self.stop.load(Relaxed) {
                let _ = std::fs::remove_file(&self.file);
                return Err(Error::cancelled());
            }
            *self.current.write() = Some(Arc::new(new));
            Ok(Some(b))
        });
        self.busy.store(false, Relaxed);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn q(s: &str) -> Query {
        crate::query::parse(s, 0, 0)
    }
    fn names(f: &Found) -> Vec<&str> {
        f.rows.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn builds_searches_and_refreshes() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("home");
        std::fs::create_dir_all(root.join("Docs/deep")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        for f in ["report.pdf", "Docs/Annual Report 2024.pdf", "Docs/deep/Résumé.odt", "Docs/preport.txt", "node_modules/pkg/report.js", ".report-hidden"] {
            std::fs::write(root.join(f), "x").unwrap();
        }
        let file = t.path().join("i/index");
        let s = Service::new(file.clone(), vec![root.clone()]);
        assert!(s.get().is_none());
        let b = s.refresh().unwrap().unwrap();
        assert_eq!(b.folders, 3, "node_modules is listed but not entered");
        let i = s.get().unwrap();
        let f = i.search(&q("report"), 10, false, None);
        assert_eq!(names(&f), ["report.pdf", "Annual Report 2024.pdf", "preport.txt"], "exact, then word start, then inside");
        assert_eq!(f.total, 3);
        assert_eq!(names(&i.search(&q("resume"), 10, false, None)), ["Résumé.odt"]);
        assert_eq!(names(&i.search(&q("annual 2024"), 10, false, None)), ["Annual Report 2024.pdf"]);
        assert_eq!(i.search(&q("report"), 10, true, None).total, 4);
        assert_eq!(i.search(&q("report"), 10, false, Some(&root.join("Docs"))).total, 2);
        assert_eq!(i.search(&q("kind:pdf"), 10, false, None).total, 2);
        #[cfg(target_os = "linux")]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
        // Age the folders so the next run trusts their times; then change one.
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(100);
        for d in ["", "Docs", "Docs/deep", "node_modules"] {
            crate::sys::set_time_of(&root.join(d), past);
        }
        s.refresh().unwrap();
        std::fs::write(root.join("Docs/deep/new report.txt"), "").unwrap();
        std::fs::remove_file(root.join("report.pdf")).unwrap();
        sys::set_time_of(&root, past);
        let b = s.refresh().unwrap().unwrap();
        assert_eq!(b.read, 1, "only the changed folder is read again");
        let f = s.get().unwrap().search(&q("report"), 10, false, None);
        assert!(names(&f).contains(&"new report.txt") && !names(&f).contains(&"report.pdf"));
        s.clear();
        assert!(!file.exists());
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("a"), "x").unwrap();
        let file = t.path().join("index");
        build(&[t.path().to_path_buf()], &file, None, &AtomicBool::new(false)).unwrap();
        let good = std::fs::read(&file).unwrap();
        assert!(Index::open(&file).is_ok());
        for i in 0..good.len() {
            let mut b = good.clone();
            b[i] ^= 0x55;
            std::fs::write(&file, &b).unwrap();
            // Never a crash; the build time alone may differ without harm.
            assert!(Index::open(&file).is_err() || (8..16).contains(&i) || (56..64).contains(&i), "byte {i}");
        }
        std::fs::write(&file, &good[..good.len() - 1]).unwrap();
        assert!(Index::open(&file).is_err());
    }
}
