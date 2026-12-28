//! Checksums: proves a file is exactly the one it should be.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use serde::Serialize;
use sha2::Digest;

use crate::error::{Error, Result};
use crate::job::{Ctl, Outcome};
use crate::{paths, sys};

#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sums {
    pub path: String,
    pub name: String,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
    pub sha512: String,
    pub blake3: String,
}

pub fn hex(b: impl AsRef<[u8]>) -> String {
    b.as_ref().iter().map(|x| format!("{x:02x}")).collect()
}

/// A regular file, opened without waiting on pipes.
pub fn open_file(path: &Path) -> Result<std::fs::File> {
    use rustix::fs::{CWD, Mode, OFlags, openat};
    let fd = openat(CWD, path, OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK, Mode::empty()).map_err(|e| Error::from(e).at(path))?;
    let f = std::fs::File::from(fd);
    if !f.metadata().map_err(|e| Error::from(e).at(path))?.is_file() {
        return Err(Error::invalid("This isn't a regular file").at(path));
    }
    Ok(f)
}

/// Every kind in one read of the file.
fn sums(ctl: &Ctl, path: &Path) -> Result<Sums> {
    let mut f = open_file(path)?;
    let (mut m, mut s1, mut s2, mut s5, mut b3) = (md5::Md5::new(), sha1::Sha1::new(), sha2::Sha256::new(), sha2::Sha512::new(), blake3::Hasher::new());
    let mut buf = vec![0u8; 4 << 20];
    loop {
        ctl.check()?;
        let n = f.read(&mut buf).map_err(|e| Error::from(e).at(path))?;
        if n == 0 {
            break;
        }
        let d = &buf[..n];
        // Each on its own core: the slowest decides, not the sum.
        rayon::scope(|s| {
            s.spawn(|_| m.update(d));
            s.spawn(|_| s1.update(d));
            s.spawn(|_| s2.update(d));
            s.spawn(|_| s5.update(d));
            s.spawn(|_| {
                b3.update(d);
            });
        });
        ctl.add_bytes(n as u64);
    }
    Ok(Sums {
        path: paths::encode(path),
        name: path.file_name().map(paths::display_os).unwrap_or_default(),
        md5: hex(m.finalize()),
        sha1: hex(s1.finalize()),
        sha256: hex(s2.finalize()),
        sha512: hex(s5.finalize()),
        blake3: b3.finalize().to_hex().to_string(),
    })
}

pub fn compute(ctl: &Ctl, list: &[PathBuf]) -> Result<Outcome> {
    for p in list {
        ctl.bytes_total.fetch_add(sys::stat(p)?.size, Relaxed);
    }
    ctl.items_total.store(list.len() as u64, Relaxed);
    let mut v = Vec::new();
    for p in list {
        ctl.now(p);
        v.push(sums(ctl, p)?);
        ctl.add_item();
    }
    Ok(Outcome { result: serde_json::json!(v), ..Default::default() })
}

/// Which checksum `expected` is, by its length; None when it isn't one. Accepts "sha256:…", spaces and capitals.
pub fn matches(s: &Sums, expected: &str) -> Option<bool> {
    let e: String = expected.rsplit(':').next()?.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    if e.is_empty() || !e.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match e.len() {
        32 => Some(e == s.md5),
        40 => Some(e == s.sha1),
        64 => Some(e == s.sha256 || e == s.blake3),
        128 => Some(e == s.sha512),
        _ => None,
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    pub name: String,
    /// "ok", "different", "missing"
    pub state: &'static str,
}

/// Checks the files listed in a `SHA256SUMS`-style file, next to it.
pub fn verify_list(ctl: &Ctl, list: &Path) -> Result<Outcome> {
    let mut text = String::new();
    open_file(list)?.take(16 << 20).read_to_string(&mut text).map_err(|_| Error::invalid("This isn't a list of checksums").at(list))?;
    let dir = list.parent().unwrap_or(Path::new("/"));
    let mut jobs = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let Some((sum, name)) = l.split_once(|c: char| c.is_whitespace()) else { continue };
        let name = name.trim_start_matches([' ', '*', '\t']);
        // Only files beside or below the list: it must not be able to probe the rest of the computer.
        let ok = Path::new(name).components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir));
        if ok && [32, 40, 64, 128].contains(&sum.len()) && sum.bytes().all(|b| b.is_ascii_hexdigit()) {
            jobs.push((sum.to_string(), name.to_string()));
        }
    }
    if jobs.is_empty() {
        return Err(Error::invalid("This isn't a list of checksums").at(list));
    }
    ctl.items_total.store(jobs.len() as u64, Relaxed);
    for (_, n) in &jobs {
        ctl.bytes_total.fetch_add(sys::stat(&dir.join(n)).map_or(0, |m| m.size), Relaxed);
    }
    let mut out = Vec::new();
    for (sum, name) in jobs {
        let p = dir.join(&name);
        ctl.now(&p);
        let state = match sums(ctl, &p) {
            Ok(s) if matches(&s, &sum) == Some(true) => "ok",
            Ok(_) => "different",
            Err(e) if e.is_cancelled() => return Err(e),
            Err(_) => "missing",
        };
        out.push(Checked { name: paths::display(Path::new(&name)), state });
        ctl.add_item();
    }
    Ok(Outcome { result: serde_json::json!(out), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_answers_and_lists() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("abc.txt");
        std::fs::write(&f, "abc").unwrap();
        let s = sums(&Ctl::default(), &f).unwrap();
        assert_eq!(s.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(s.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(s.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(s.sha512.starts_with("ddaf35a193617aba"));
        assert_eq!(s.blake3, blake3::hash(b"abc").to_hex().to_string());
        assert_eq!(matches(&s, " SHA256:BA7816BF 8F01CFEA 414140DE 5DAE2223 B00361A3 96177A9C B410FF61 F20015AD"), Some(true));
        assert_eq!((matches(&s, "ff".repeat(32).as_str()), matches(&s, "hello")), (Some(false), None));
        let list = t.path().join("SUMS");
        std::fs::write(&list, format!("{}  abc.txt\n{} *gone\n{}  abc.txt\n{} ../../etc/passwd\n", s.sha256, s.md5, "0".repeat(64), s.sha256)).unwrap();
        let r = verify_list(&Ctl::default(), &list).unwrap().result;
        assert_eq!(r.as_array().unwrap().iter().map(|x| x["state"].as_str().unwrap()).collect::<Vec<_>>(), ["ok", "missing", "different"]);
        assert!(compute(&Ctl::default(), &["/dev/zero".into()]).is_err(), "an endless device must not be hashed");
    }
}
