//! Taking back the last operation. Undo never overwrites and never deletes: created items go to the Trash, moved ones
//! return only if their old place is still free.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::Serialize;

use crate::error::{Error, Kind, Result};
use crate::job::{Ctl, Outcome};
use crate::trash::{self, Trashed};
use crate::{ops, paths, sys};

#[derive(Debug, Clone)]
pub enum Undo {
    /// (from, to)
    Moved(Vec<(PathBuf, PathBuf)>),
    /// Files moved into folders, and the folders made for them: those go too, if nothing else is in them by then.
    Tidied { moved: Vec<(PathBuf, PathBuf)>, made: Vec<PathBuf> },
    Created(Vec<PathBuf>),
    Trashed(Vec<Trashed>),
}

impl Undo {
    pub fn label(&self) -> String {
        let n = |n: usize| if n == 1 { "1 item".to_string() } else { format!("{n} items") };
        match self {
            Undo::Moved(v) if v.len() == 1 && v[0].0.parent() == v[0].1.parent() => "Undo rename".into(),
            Undo::Moved(v) if v.iter().all(|(a, b)| a.parent() == b.parent()) => format!("Undo renaming {}", n(v.len())),
            Undo::Moved(v) => format!("Undo moving {}", n(v.len())),
            Undo::Tidied { moved, .. } => format!("Undo tidying up {}", n(moved.len())),
            Undo::Created(v) => format!("Undo creating {}", n(v.len())),
            Undo::Trashed(v) => format!("Restore {} from the {}", n(v.len()), crate::BIN),
        }
    }

    /// The first step was approved, so putting it back needs no second yes. What must never move still never does.
    pub fn run(self, ctl: &Ctl) -> Result<Outcome> {
        if let Undo::Tidied { moved, made } = self {
            let r = Undo::Moved(moved).run(ctl)?;
            for d in &made {
                // Only ever removes an empty folder.
                let _ = std::fs::remove_dir(d);
            }
            return Ok(r);
        }
        let mut out = Outcome::default();
        let mut note = |p: &Path| {
            let d = paths::encode(p.parent().unwrap_or(p));
            if !out.touched.contains(&d) {
                out.touched.push(d);
            }
        };
        match self {
            Undo::Moved(list) => {
                for (from, to) in list.iter().rev() {
                    note(from);
                    note(to);
                    if sys::lstat(from).is_ok() {
                        return Err(Error::new(Kind::Exists, "Something else is in the old place now, so it wasn't moved back").at(from));
                    }
                    let dir = from.parent().unwrap_or(from);
                    if to.parent() == from.parent() {
                        ops::rename(to, from.file_name().unwrap_or_default(), true)?;
                    } else {
                        let r = ops::mv(ctl, std::slice::from_ref(to), dir, true)?;
                        if !r.problems.is_empty() {
                            return Ok(r);
                        }
                        let back = dir.join(to.file_name().unwrap_or_default());
                        if &back != from {
                            ops::rename(&back, from.file_name().unwrap_or_default(), true)?;
                        }
                    }
                }
            }
            Undo::Created(list) => {
                for p in &list {
                    note(p);
                }
                let r = trash::put(ctl, &list, true)?;
                out.problems = r.problems;
            }
            Undo::Tidied { .. } => unreachable!("handled above"),
            Undo::Trashed(list) => {
                for t in &list {
                    note(&t.original);
                    trash::restore(t)?;
                }
            }
        }
        Ok(out)
    }
}

#[derive(Default)]
pub struct History(Mutex<Vec<Undo>>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Next {
    pub label: Option<String>,
}

impl History {
    pub fn push(&self, u: Undo) {
        let mut h = self.0.lock();
        h.push(u);
        let extra = h.len().saturating_sub(50);
        h.drain(..extra);
    }
    pub fn next(&self) -> Next {
        Next { label: self.0.lock().last().map(Undo::label) }
    }
    pub fn pop(&self) -> Option<Undo> {
        self.0.lock().pop()
    }
}
