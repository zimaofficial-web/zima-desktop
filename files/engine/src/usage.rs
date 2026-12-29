//! What takes the space: sizes of everything in a folder, counted the way the drive counts them.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use parking_lot::Mutex;
use rayon::prelude::*;
use serde::Serialize;

use crate::error::{Error, Result};
use crate::job::{Ctl, Outcome};
use crate::kinds::{self, Family};
use crate::sys::{self, Dir, FileKind, Listed, Meta};
use crate::paths;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub path: String,
    pub name: String,
    pub folder: bool,
    /// Space used on the drive.
    pub size: u64,
    pub items: u64,
    pub family: Family,
}

struct Scan<'a> {
    ctl: &'a Ctl,
    dev: u64,
    seen: Mutex<HashSet<(u64, u64)>>,
    families: [AtomicU64; 16],
    unreadable: AtomicU64,
    /// The biggest files anywhere inside.
    big: Mutex<Vec<(u64, PathBuf)>>,
}

const BIG: usize = 100;

impl Scan<'_> {
    /// (bytes on the drive, items) of one entry.
    fn entry(&self, dir: &Dir, name: &std::ffi::OsStr, path: &Path, known: Option<Meta>) -> (u64, u64) {
        let Some(m) = known.or_else(|| sys::lstat_at(dir, name).ok()) else { return (0, 0) };
        self.ctl.items.fetch_add(1, Relaxed);
        if m.dev != self.dev || (m.links != 1 && !m.is_dir() && !self.seen.lock().insert((m.dev, m.ino))) {
            return (0, 1);
        }
        if m.is_dir() {
            let (b, n) = self.folder(dir, name, path);
            return (b + m.disk, n + 1);
        }
        self.ctl.add_bytes(m.disk);
        if m.kind == FileKind::File {
            self.families[kinds::family(paths::bytes(name)) as usize].fetch_add(m.disk, Relaxed);
            if m.disk > 1 << 20 {
                let mut b = self.big.lock();
                if b.len() < BIG * 4 || b.last().is_some_and(|l| l.0 < m.disk) {
                    b.push((m.disk, path.to_path_buf()));
                    if b.len() >= BIG * 8 {
                        b.sort_unstable_by(|x, y| y.0.cmp(&x.0));
                        b.truncate(BIG);
                    }
                }
            }
        }
        (m.disk, 1)
    }

    fn folder(&self, dir: &Dir, name: &std::ffi::OsStr, path: &Path) -> (u64, u64) {
        if self.ctl.check().is_err() {
            return (0, 0);
        }
        self.ctl.now(path);
        let read = sys::open_dir_at(dir, name).and_then(|fd| sys::entries(&fd).map(|n| (fd, n)));
        let Ok((fd, names)) = read else {
            self.unreadable.fetch_add(1, Relaxed);
            return (0, 0);
        };
        names.par_iter().with_min_len(64).map(|e| self.entry(&fd, &e.name, &path.join(&e.name), e.meta)).reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    }
}

pub fn scan(ctl: &Ctl, dir: &Path) -> Result<Outcome> {
    let m = sys::stat(dir)?;
    let s = Scan { ctl, dev: m.dev, seen: Mutex::default(), families: Default::default(), unreadable: AtomicU64::new(0), big: Mutex::default() };
    let fd = sys::open_dir(dir)?;
    let names = sys::entries(&fd).map_err(|e| Error::from(e).at(dir))?;
    let pool = rayon::ThreadPoolBuilder::new().num_threads(std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8)).stack_size(64 << 20).build().map_err(|e| Error::new(crate::Kind::Other, e.to_string()))?;
    let mut parts: Vec<Part> = pool.install(|| {
        names
            .par_iter()
            .map(|Listed { name: n, kind: k, meta, .. }| {
                let p = dir.join(n);
                let (size, items) = s.entry(&fd, n, &p, *meta);
                let folder = *k == FileKind::Folder;
                Part { path: paths::encode(&p), name: paths::display_os(n), folder, size, items, family: if folder { Family::Folder } else { kinds::family(paths::bytes(n)) } }
            })
            .collect()
    });
    ctl.check()?;
    parts.sort_by_key(|p| std::cmp::Reverse(p.size));
    let total: u64 = parts.iter().map(|p| p.size).sum();
    let items: u64 = parts.iter().map(|p| p.items).sum();
    parts.truncate(1000);
    let mut fam: Vec<(Family, u64)> = kinds::FAMILIES.iter().map(|f| (*f, s.families[*f as usize].load(Relaxed))).filter(|(_, b)| *b > 0).collect();
    fam.sort_by_key(|f| std::cmp::Reverse(f.1));
    let mut big = s.big.into_inner();
    big.sort_unstable_by(|x, y| y.0.cmp(&x.0));
    big.truncate(BIG);
    let big: Vec<Part> = big.into_iter().map(|(size, p)| Part { path: paths::encode(&p), name: paths::display(p.strip_prefix(dir).unwrap_or(&p)), folder: false, size, items: 1, family: kinds::family(paths::bytes(p.file_name().unwrap_or_default())) }).collect();
    Ok(Outcome { result: serde_json::json!({ "path": paths::encode(dir), "total": total, "items": items, "parts": parts, "families": fam, "biggest": big, "unreadable": s.unreadable.load(Relaxed) }), ..Default::default() })
}

/// The apparent size of a selection, for Properties: (bytes, disk bytes, files, folders).
pub fn measure(ctl: &Ctl, list: &[PathBuf]) -> Result<Outcome> {
    fn go(ctl: &Ctl, dir: &Dir, name: &std::ffi::OsStr, t: &mut [u64; 4], seen: &mut HashSet<(u64, u64)>) -> Result<()> {
        ctl.check()?;
        let Ok(m) = sys::lstat_at(dir, name) else { return Ok(()) };
        if m.is_dir() {
            t[3] += 1;
            if let Ok(fd) = sys::open_dir_at(dir, name) {
                for (n, _) in sys::names(&fd).unwrap_or_default() {
                    go(ctl, &fd, &n, t, seen)?;
                }
            }
        } else if m.links < 2 || seen.insert((m.dev, m.ino)) {
            t[0] += m.size;
            t[2] += 1;
        }
        t[1] += m.disk;
        ctl.items.store(t[2] + t[3], Relaxed);
        ctl.bytes.store(t[0], Relaxed);
        Ok(())
    }
    let mut t = [0u64; 4];
    let mut seen = HashSet::new();
    for p in list {
        let (d, n) = sys::parent_of(p)?;
        go(ctl, &d, &n, &mut t, &mut seen)?;
    }
    Ok(Outcome { result: serde_json::json!({ "size": t[0], "disk": t[1], "files": t[2], "folders": t[3] }), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_once_and_ranks() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/film.mp4"), vec![1u8; 3 << 20]).unwrap();
        std::fs::hard_link(d.join("a/b/film.mp4"), d.join("a/same")).unwrap();
        std::fs::write(d.join("small.txt"), vec![1u8; 10]).unwrap();
        let r = scan(&Ctl::default(), d).unwrap().result;
        let total = r["total"].as_u64().unwrap();
        assert!((3 << 20..4 << 20).contains(&total), "a file with two names counts once: {total}");
        assert_eq!(r["parts"][0]["name"], "a");
        assert_eq!(r["items"], 5);
        assert_eq!(r["biggest"].as_array().unwrap().len(), 1);
        let m = measure(&Ctl::default(), &[d.join("a"), d.join("small.txt")]).unwrap().result;
        assert_eq!((m["size"].as_u64(), m["files"].as_u64(), m["folders"].as_u64()), (Some((3 << 20) + 10), Some(2), Some(2)));
    }
}
