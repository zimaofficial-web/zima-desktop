//! "Tidy up": sorts the loose files of a folder into sub-folders. A plan first; nothing moves until the person agrees,
//! and one Undo puts it all back.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::job::{Ctl, Outcome};
use crate::kinds::{self, Family};
use crate::sys::{self, FileKind};
use crate::undo::Undo;
use crate::{ops, paths};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    Kind,
    Month,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub folder: String,
    /// Exact names, encoded.
    pub files: Vec<String>,
    pub size: u64,
}

fn folder_for(f: Family) -> Option<&'static str> {
    Some(match f {
        Family::Image => "Pictures",
        Family::Video => "Videos",
        Family::Audio => "Music",
        Family::Pdf | Family::Document | Family::Spreadsheet | Family::Presentation | Family::Text => "Documents",
        Family::Archive => "Archives",
        Family::Package | Family::Disk | Family::Program => "Installers",
        _ => return None,
    })
}

fn month(t: i64) -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&(t as libc::time_t), &mut tm) };
    format!("{}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1)
}

/// Loose, finished, visible files only. Folders stay: a person made those on purpose.
pub fn plan(dir: &Path, by: By) -> Result<Vec<Group>> {
    let fd = sys::open_dir(dir)?;
    let mut m: BTreeMap<String, Group> = BTreeMap::new();
    for (n, _) in sys::names(&fd).map_err(|e| Error::from(e).at(dir))? {
        let b = paths::bytes(&n);
        let ext = kinds::extension(b);
        if b.starts_with(b".") || ["part", "crdownload", "download", "tmp", "desktop"].contains(&ext.as_str()) {
            continue;
        }
        let Ok(s) = sys::lstat_at(&fd, &n) else { continue };
        if s.kind != FileKind::File {
            continue;
        }
        let Some(folder) = (match by {
            By::Kind => folder_for(kinds::family(b)).map(String::from),
            By::Month => Some(month(s.mtime)),
        }) else { continue };
        let g = m.entry(folder.clone()).or_insert(Group { folder, files: vec![], size: 0 });
        g.files.push(paths::encode_os(&n));
        g.size += s.size;
    }
    Ok(m.into_values().collect())
}

pub fn apply(ctl: &Ctl, dir: &Path, groups: &[Group]) -> Result<Outcome> {
    ctl.items_total.store(groups.iter().map(|g| g.files.len() as u64).sum(), Relaxed);
    let mut out = Outcome { touched: vec![paths::encode(dir)], ..Default::default() };
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut made: Vec<PathBuf> = Vec::new();
    let done = (|| {
        for g in groups {
            let name = paths::decode_os(&g.folder)?;
            paths::valid_name(&name)?;
            let to = dir.join(&name);
            match sys::lstat(&to) {
                Ok(m) if m.is_dir() => {}
                // A file or a link called "Pictures": following it could take files anywhere.
                Ok(_) => return Err(Error::invalid("Something that isn't a folder already has this name").at(&to)),
                Err(_) => made.push(ops::create(dir, &name, ops::New::Folder, None, false)?),
            }
            for f in &g.files {
                ctl.check()?;
                let f = paths::decode_os(f)?;
                paths::valid_name(&f)?;
                let from = dir.join(&f);
                ctl.now(&from);
                // A taken name gets a number; nothing is ever replaced and nothing is asked.
                match ops::move_new(&from, &to, OsStr::new(&f)) {
                    Ok(p) => moved.push((from, p)),
                    Err(e) => {
                        out.problems.push(crate::job::Problem { path: paths::display(&from), message: e.message });
                        out.skipped += 1;
                    }
                }
                ctl.add_item();
            }
        }
        Ok(())
    })();
    if !moved.is_empty() {
        out.undo = Some(Undo::Tidied { moved, made });
    }
    match done {
        // Stopped or failed half-way: what has moved can still be undone.
        Err(e) if out.undo.is_some() => {
            out.problems.push(crate::job::Problem { path: paths::display(dir), message: if e.is_cancelled() { "Stopped before the end".into() } else { e.message } });
            Ok(out)
        }
        r => r.map(|_| out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plans_applies_and_undoes() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        for n in ["a.jpg", "b.PDF", "c.mp4", "d.part", ".hidden.jpg", "odd.qqq"] {
            std::fs::write(d.join(n), n).unwrap();
        }
        std::fs::create_dir_all(d.join("Pictures")).unwrap();
        std::fs::write(d.join("Pictures/a.jpg"), "older").unwrap();
        let p = plan(d, By::Kind).unwrap();
        assert_eq!(p.iter().map(|g| (g.folder.as_str(), g.files.len())).collect::<Vec<_>>(), [("Documents", 1), ("Pictures", 1), ("Videos", 1)]);
        assert!(!d.join("Documents").exists(), "a plan changes nothing");
        let o = apply(&Ctl::unattended(&[]), d, &p).unwrap();
        assert!(o.problems.is_empty());
        assert_eq!(std::fs::read_to_string(d.join("Pictures/a.jpg")).unwrap(), "older");
        assert_eq!(std::fs::read_to_string(d.join("Pictures/a (2).jpg")).unwrap(), "a.jpg");
        o.undo.unwrap().run(&Ctl::default()).unwrap();
        assert!(d.join("a.jpg").exists() && d.join("b.PDF").exists());
        let bad = [Group { folder: "../out".into(), files: vec!["a.jpg".into()], size: 0 }];
        assert!(apply(&Ctl::unattended(&[]), d, &bad).is_err());
        assert!(plan(d, By::Month).unwrap()[0].folder.starts_with("20"));
    }
}
