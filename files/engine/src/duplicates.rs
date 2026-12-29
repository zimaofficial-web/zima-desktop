//! Files with the same content. Three passes, each only on what the last left: same size, same first and last blocks,
//! same full checksum (BLAKE3). Finding is all it does; the person decides what goes to the Trash.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use parking_lot::Mutex;
use rayon::prelude::*;
use serde::Serialize;

use crate::checksum::open_file;
use crate::error::Result;
use crate::job::{Ctl, Outcome};
use crate::sys::{self, FileKind};
use crate::{kinds, paths};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Copy {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub modified: i64,
    /// Our suggestion to keep: the oldest, in the shortest path, not named like a copy.
    pub keep: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub size: u64,
    pub family: kinds::Family,
    pub files: Vec<Copy>,
}

struct Found {
    path: PathBuf,
    size: u64,
    modified: i64,
}

fn walk(ctl: &Ctl, dir: &Path, dev: u64, min: u64, hidden: bool, seen: &mut HashSet<(u64, u64)>, out: &mut Vec<Found>) -> Result<()> {
    ctl.check()?;
    ctl.now(dir);
    let Ok(fd) = sys::open_dir(dir) else { return Ok(()) };
    for e in sys::entries(&fd).unwrap_or_default() {
        if !hidden && e.hidden {
            continue;
        }
        let n = e.name;
        let Some(m) = e.meta.or_else(|| sys::lstat_at(&fd, &n).ok()) else { continue };
        if m.is_dir() && m.dev == dev {
            // Program folders are full of intended copies: removing those breaks the program.
            if n != "node_modules" && n != ".git" {
                walk(ctl, &dir.join(&n), dev, min, hidden, seen, out)?;
            }
        } else if m.kind == FileKind::File && m.size >= min && !sys::is_away(&m) {
            // Two names of one file (hard links) take no extra space: count it once.
            if m.links == 1 || seen.insert((m.dev, m.ino)) {
                out.push(Found { path: dir.join(&n), size: m.size, modified: m.mtime });
            }
            ctl.add_item();
        }
    }
    Ok(())
}

fn ends(f: &std::fs::File, size: u64) -> std::io::Result<[u8; 32]> {
    let mut h = blake3::Hasher::new();
    let mut b = [0u8; 16 << 10];
    let n = sys::read_at(f, &mut b, 0)?;
    h.update(&b[..n]);
    if size > b.len() as u64 {
        let n = sys::read_at(f, &mut b, size - (16 << 10))?;
        h.update(&b[..n]);
    }
    Ok(*h.finalize().as_bytes())
}

fn whole(ctl: &Ctl, f: &std::fs::File) -> Result<[u8; 32]> {
    let mut h = blake3::Hasher::new();
    let mut b = vec![0u8; 1 << 20];
    let mut at = 0;
    loop {
        ctl.check()?;
        let n = sys::read_at(f, &mut b, at)?;
        if n == 0 {
            return Ok(*h.finalize().as_bytes());
        }
        h.update(&b[..n]);
        at += n as u64;
        ctl.add_bytes(n as u64);
    }
}

fn split<K: std::hash::Hash + Eq + Send>(ctl: &Ctl, groups: Vec<Vec<Found>>, key: impl Fn(&Found) -> Result<K> + Sync) -> Result<Vec<Vec<Found>>> {
    let failed = Mutex::new(None);
    let r = groups
        .into_par_iter()
        .flat_map_iter(|g| {
            let mut m: HashMap<K, Vec<Found>> = HashMap::new();
            for f in g {
                match key(&f) {
                    Ok(k) => m.entry(k).or_default().push(f),
                    Err(e) if e.is_cancelled() => *failed.lock() = Some(e),
                    // Unreadable or changed meanwhile: it can't be called a duplicate.
                    Err(_) => {}
                }
            }
            m.into_values().filter(|v| v.len() > 1).collect::<Vec<_>>()
        })
        .collect();
    ctl.check()?;
    failed.into_inner().map_or(Ok(r), Err)
}

fn looks_like_copy(p: &Path) -> bool {
    let n = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    n.contains("copy") || n.ends_with(')') && n.rfind('(').is_some_and(|i| n[i + 1..n.len() - 1].bytes().all(|c| c.is_ascii_digit()))
}

pub fn find(ctl: &Ctl, dirs: &[PathBuf], min: u64, hidden: bool) -> Result<Outcome> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    for d in dirs {
        walk(ctl, d, sys::stat(d)?.dev, min.max(1), hidden, &mut seen, &mut all)?;
    }
    let looked = all.len();
    // The same folder given twice (or one inside the other) isn't a duplicate.
    let mut once = HashSet::new();
    all.retain(|f| once.insert(f.path.clone()));
    let mut by_size: HashMap<u64, Vec<Found>> = HashMap::new();
    for f in all {
        by_size.entry(f.size).or_default().push(f);
    }
    let groups: Vec<_> = by_size.into_values().filter(|v| v.len() > 1).collect();
    let groups = split(ctl, groups, |f| Ok(ends(&open_file(&f.path)?, f.size)?))?;
    ctl.bytes_total.store(groups.iter().flatten().filter(|f| f.size > 32 << 10).map(|f| f.size).sum(), Relaxed);
    // Up to 32 KB the two ends were the whole file already.
    let (small, big): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| g[0].size <= 32 << 10);
    let mut done = split(ctl, big, |f| {
        ctl.now(&f.path);
        whole(ctl, &open_file(&f.path)?)
    })?;
    done.extend(small);
    let mut out: Vec<Group> = done
        .into_iter()
        .map(|mut g| {
            g.sort_by_key(|f| (looks_like_copy(&f.path), f.modified, f.path.as_os_str().len()));
            Group {
                size: g[0].size,
                family: kinds::family(paths::bytes(g[0].path.file_name().unwrap_or_default())),
                files: g.iter().enumerate().map(|(i, f)| Copy { path: paths::encode(&f.path), name: f.path.file_name().map(paths::display_os).unwrap_or_default(), folder: f.path.parent().map(paths::display).unwrap_or_default(), modified: f.modified, keep: i == 0 }).collect(),
            }
        })
        .collect();
    let waste = |g: &Group| g.size * (g.files.len() as u64 - 1);
    out.sort_by_key(|g| std::cmp::Reverse(waste(g)));
    let wasted: u64 = out.iter().map(waste).sum();
    let count = out.len();
    out.truncate(2000);
    Ok(Outcome { result: serde_json::json!({ "groups": out, "count": count, "wasted": wasted, "looked": looked }), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_only_true_copies() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::fs::create_dir_all(d.join("sub/.git")).unwrap();
        let big = |last: u8| {
            let mut v = vec![7u8; 100_000];
            v[50_000] = last;
            v
        };
        std::fs::write(d.join("a.bin"), big(1)).unwrap();
        std::fs::write(d.join("sub/a (2).bin"), big(1)).unwrap();
        // Same size, same ends, different middle.
        std::fs::write(d.join("sub/b.bin"), big(2)).unwrap();
        std::fs::write(d.join("s1"), "same").unwrap();
        std::fs::write(d.join("s2"), "same").unwrap();
        std::fs::write(d.join("sub/.git/s3"), "same").unwrap();
        std::fs::hard_link(d.join("sub/b.bin"), d.join("hard")).unwrap();
        std::fs::write(d.join("empty1"), "").unwrap();
        std::fs::write(d.join("empty2"), "").unwrap();
        #[cfg(target_os = "linux")]
        std::os::unix::fs::symlink(d.join("a.bin"), d.join("link")).unwrap();
        let r = find(&Ctl::default(), &[d.to_path_buf(), d.join("sub")], 1, false).unwrap().result;
        let g = r["groups"].as_array().unwrap();
        assert_eq!(g.len(), 2, "{r:#}");
        assert_eq!(g[0]["files"].as_array().unwrap().len(), 2);
        assert_eq!(g[0]["files"][0]["name"], "a.bin");
        assert_eq!((g[0]["files"][0]["keep"].as_bool(), g[0]["files"][1]["keep"].as_bool()), (Some(true), Some(false)));
        assert_eq!(r["wasted"], 100_004);
    }
}
