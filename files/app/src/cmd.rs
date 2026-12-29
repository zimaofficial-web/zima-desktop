//! What the interface may ask for. Each command checks its input, then calls the engine; anything that takes time is a
//! job with progress, questions and an end.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::Emitter;
use zima_files_engine::error::{Error, Kind, Result};
use zima_files_engine::job::{Choice, Ctl, Outcome};
use zima_files_engine::listing::{self, Listing, Row, Rows, SortBy, View};
use zima_files_engine::{archive, checksum, duplicates, index, meta, mounts, ops, paths, preview, query, search, sys, tidy, trash, undo, usage};

use crate::{App, S, desktop, settings};

/// Disk work never runs on the threads that answer the window.
async fn work<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| Error::new(Kind::Other, "Something went wrong inside Zima Files"))?
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    pub folder: Option<String>,
    pub select: Option<String>,
    pub properties: bool,
    #[serde(skip)]
    path: PathBuf,
}

impl Start {
    fn at(p: PathBuf, select: bool) -> Option<Start> {
        let p = std::path::absolute(p).ok()?;
        let m = sys::stat(&p).ok()?;
        Some(if m.is_dir() && !select {
            Start { folder: Some(paths::encode(&p)), path: p, ..Default::default() }
        } else {
            Start { folder: p.parent().map(paths::encode), select: p.file_name().map(paths::encode_os), path: p, ..Default::default() }
        })
    }
    pub fn from_arg(a: &str) -> Option<Start> {
        // `"D:\"` on a Windows command line arrives as `D:"`.
        #[cfg(windows)]
        let a = &a.strip_suffix('"').map_or_else(|| a.to_string(), |a| format!("{a}\\"));
        Start::from_uri(a, false).or_else(|| Start::at(a.into(), false))
    }
    pub fn from_uri(u: &str, select: bool) -> Option<Start> {
        Start::at(paths::from_uri(u)?, select)
    }
    pub fn to_uri(&self) -> String {
        paths::file_uri(&self.path)
    }
}

/// Which items a command is about: rows of an open folder, or full paths (search results, storage view…).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sel {
    listing: Option<u64>,
    /// Everything shown except `ids`.
    all: bool,
    ids: Vec<String>,
    paths: Vec<String>,
}
impl Sel {
    fn get(&self, app: &App) -> Result<Vec<PathBuf>> {
        let v = match self.listing {
            Some(l) => app.listing(l)?.resolve(self.all, &self.ids)?,
            None => paths::decode_all(&self.paths)?,
        };
        if v.is_empty() {
            return Err(Error::invalid("Nothing is selected"));
        }
        Ok(v)
    }
}

impl App {
    fn listing(&self, id: u64) -> Result<Arc<Listing>> {
        self.listings.lock().get(&id).cloned().ok_or_else(|| Error::new(Kind::NotFound, "This folder isn't open any more"))
    }
}

fn count(v: &[PathBuf]) -> String {
    match v {
        [one] => format!("“{}”", one.file_name().map(paths::display_os).unwrap_or_default()),
        v => format!("{} items", v.len()),
    }
}

// ------------------------------------------------------------------------------------------------------ windows

#[tauri::command]
pub async fn start(app: S<'_>, window: tauri::WebviewWindow) -> Result<Value> {
    let s = app.start.lock().remove(window.label()).unwrap_or_default();
    Ok(json!({ "start": s, "home": paths::encode(&paths::home()), "settings": settings::load(), "version": env!("CARGO_PKG_VERSION"), "admin": sys::elevated(), "windows": cfg!(windows), "undo": app.jobs.undo.next(), "jobs": app.jobs.active() }))
}

#[tauri::command]
pub async fn ready(window: tauri::WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

#[tauri::command]
pub async fn new_window(app: S<'_>, folder: Option<String>) -> Result<()> {
    crate::open_window(&app.handle, Start { folder, ..Default::default() });
    Ok(())
}

/// Turns what someone typed in the address bar into a place.
#[tauri::command]
pub async fn locate(text: String, base: Option<String>) -> Result<Value> {
    work(move || {
        let t = text.trim();
        if let Some((s, _)) = t.split_once("://")
            && s != "file"
        {
            return Ok(json!({ "uri": t }));
        }
        // A shared folder may need Windows to log in first.
        #[cfg(windows)]
        if t.starts_with(r"\\") || t.starts_with("//") {
            return Ok(json!({ "uri": t }));
        }
        // `C:` alone means the top of the drive to a person.
        #[cfg(windows)]
        let t = &if t.len() == 2 && t.ends_with(':') { format!("{t}/") } else { t.replace('\\', "/") };
        let t: &str = t;
        let p = if let Some(p) = paths::from_uri(t) {
            p
        } else if t == "~" {
            paths::home()
        } else if let Some(r) = t.strip_prefix("~/") {
            paths::home().join(r)
        } else {
            base.map(|b| paths::decode(&b)).transpose()?.unwrap_or_else(paths::home).join(t)
        };
        // `..` is fine when typed by a person: resolved here, once, before anything uses it.
        let p = if p.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::CurDir)) { paths::real(&p).map_err(|e| Error::from(e).at(&p))? } else { p };
        #[cfg(windows)]
        let p = paths::decode(&paths::encode(&p))?;
        let m = sys::stat(&p)?;
        Ok(if m.is_dir() { json!({ "folder": paths::encode(&p) }) } else { json!({ "folder": p.parent().map(paths::encode), "select": p.file_name().map(paths::encode_os) }) })
    })
    .await
}

/// Folders that complete what is being typed.
#[tauri::command]
pub async fn suggest(text: String) -> Result<Vec<String>> {
    work(move || {
        #[cfg(windows)]
        let text = text.replace('\\', "/");
        let full = if let Some(r) = text.strip_prefix('~') { format!("{}{r}", paths::encode(&paths::home())) } else { text };
        let Some((dir, start)) = full.rsplit_once('/') else { return Ok(vec![]) };
        let dir = paths::decode(&format!("{dir}/"))?;
        let want = query::fold(start);
        let fd = sys::view_dir(&dir)?;
        let mut v: Vec<PathBuf> = sys::names(&fd)?.into_iter().filter(|(n, k)| matches!(k, sys::FileKind::Folder | sys::FileKind::Link) && (start.starts_with('.') || !paths::bytes(n).starts_with(b".")) && query::fold(&n.to_string_lossy()).starts_with(&want)).map(|(n, _)| dir.join(n)).take(5000).collect();
        v.sort();
        Ok(v.into_iter().filter(|p| p.is_dir()).take(8).map(|p| p.display().to_string()).collect())
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    name: String,
    path: String,
    icon: &'static str,
}

/// What to call the top of a drive, which has no name of its own.
fn top_name(p: &Path) -> String {
    let t = p.to_string_lossy();
    if cfg!(windows) { t.trim_end_matches('\\').to_string() } else { t.into_owned() }
}

#[cfg(windows)]
fn user_dirs() -> Vec<Place> {
    let mut v = vec![Place { name: "Home".into(), path: paths::encode(&paths::home()), icon: "home" }];
    v.extend(desktop::user_dirs().into_iter().filter(|(_, p, _)| p.is_dir()).map(|(n, p, icon)| Place { name: n.into(), path: paths::encode(&p), icon }));
    v
}
#[cfg(target_os = "linux")]
fn user_dirs() -> Vec<Place> {
    let home = paths::home();
    let text = std::fs::read_to_string(paths::config_home().join("user-dirs.dirs")).unwrap_or_default();
    let mut v = vec![Place { name: "Home".into(), path: paths::encode(&home), icon: "home" }];
    for (key, name, icon) in [("DESKTOP", "Desktop", "desktop"), ("DOCUMENTS", "Documents", "documents"), ("DOWNLOAD", "Downloads", "downloads"), ("PICTURES", "Pictures", "pictures"), ("MUSIC", "Music", "music"), ("VIDEOS", "Videos", "videos")] {
        let line = text.lines().find_map(|l| l.trim().strip_prefix(&format!("XDG_{key}_DIR=\""))).and_then(|l| l.strip_suffix('"'));
        let p = line.map_or_else(|| home.join(name), |l| l.strip_prefix("$HOME").map_or_else(|| PathBuf::from(l), |r| home.join(r.trim_start_matches('/'))));
        if p != home && p.is_dir() {
            v.push(Place { name: name.into(), path: paths::encode(&p), icon });
        }
    }
    v
}

#[tauri::command]
pub async fn places(app: S<'_>) -> Result<Value> {
    let h = app.handle.clone();
    work(move || {
        let marks: Vec<Place> = desktop::bookmarks().into_iter().map(|(p, n)| Place { name: n.unwrap_or_else(|| p.file_name().map(paths::display_os).unwrap_or_else(|| top_name(&p))), path: paths::encode(&p), icon: "bookmark" }).collect();
        Ok(json!({ "home": user_dirs(), "bookmarks": marks, "drives": mounts::drives(), "volumes": desktop::volumes(&h).unwrap_or_default() }))
    })
    .await
}

// ------------------------------------------------------------------------------------------------------ folders

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    sort: SortBy,
    descending: bool,
    hidden: bool,
    filter: String,
}
impl Look {
    fn view(&self) -> View {
        View { sort: self.sort, descending: self.descending, hidden: self.hidden, filter: parse(&self.filter) }
    }
}

fn parse(text: &str) -> query::Query {
    let (now, midnight) = now();
    query::parse(text, now, midnight)
}

/// This moment, and today's midnight here.
fn now() -> (i64, i64) {
    let t = sys::now();
    (t, sys::from_local(sys::Local { hour: 0, minute: 0, second: 0, ..sys::local(t) }))
}

#[tauri::command]
pub async fn open_folder(app: S<'_>, path: String, look: Look) -> Result<Value> {
    let dir = paths::decode(&path)?;
    let id = app.next.fetch_add(1, Relaxed);
    if let Some(w) = &app.watcher {
        w.add(&dir);
    }
    let h = app.handle.clone();
    let l = Listing::open(id, dir.clone(), look.view(), move |_version| {
        let _ = h.emit("listing", id);
    });
    app.listings.lock().insert(id, l);
    let mut crumbs: Vec<Value> = dir.ancestors().map(|a| json!({ "name": a.file_name().map(paths::display_os).unwrap_or_else(|| top_name(a)), "path": paths::encode(a) })).collect();
    crumbs.reverse();
    Ok(json!({ "id": id, "path": paths::encode(&dir), "display": paths::display(&dir), "parent": dir.parent().map(paths::encode), "crumbs": crumbs, "network": mounts::holding(&dir).is_some_and(|m| m.network) }))
}

#[tauri::command]
pub async fn set_view(app: S<'_>, id: u64, look: Look) -> Result<()> {
    app.listing(id)?.set_view(look.view());
    Ok(())
}

#[tauri::command]
pub async fn refresh(app: S<'_>, id: u64) -> Result<()> {
    app.listing(id)?.refresh();
    Ok(())
}

#[tauri::command]
pub async fn close_folder(app: S<'_>, id: u64) -> Result<()> {
    if let Some(l) = app.listings.lock().remove(&id) {
        l.close();
        if let Some(w) = &app.watcher {
            w.remove(&l.dir);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn rows(app: S<'_>, id: u64, offset: usize, count: usize) -> Result<Rows> {
    let l = app.listing(id)?;
    work(move || Ok(l.rows(offset, count.min(1000)))).await
}

#[tauri::command]
pub async fn ids(app: S<'_>, id: u64, from: usize, to: usize) -> Result<Vec<String>> {
    let l = app.listing(id)?;
    work(move || Ok(l.ids(from, to))).await
}

#[tauri::command]
pub async fn position(app: S<'_>, id: u64, name: String) -> Result<Option<usize>> {
    let l = app.listing(id)?;
    work(move || Ok(l.position(&name))).await
}

#[tauri::command]
pub async fn seek(app: S<'_>, id: u64, text: String, from: usize) -> Result<Option<usize>> {
    let l = app.listing(id)?;
    work(move || Ok(l.seek(&text, from))).await
}

// ------------------------------------------------------------------------------------------------ single changes

#[tauri::command]
pub async fn rename(app: S<'_>, path: String, name: String, confirmed: bool) -> Result<String> {
    let (p, a) = (paths::decode(&path)?, app.inner().clone());
    work(move || {
        let new = ops::rename(&p, name.as_ref(), confirmed)?;
        a.jobs.undo.push(undo::Undo::Moved(vec![(p, new.clone())]));
        let _ = a.handle.emit("undo", a.jobs.undo.next());
        Ok(new.file_name().map(paths::encode_os).unwrap_or_default())
    })
    .await
}

#[tauri::command]
pub async fn create(app: S<'_>, dir: String, name: String, what: ops::New, target: Option<String>, number: bool) -> Result<String> {
    let (d, t, a) = (paths::decode(&dir)?, target.map(|t| paths::decode(&t)).transpose()?, app.inner().clone());
    work(move || {
        let new = ops::create(&d, name.as_ref(), what, t.as_deref(), number)?;
        a.jobs.undo.push(undo::Undo::Created(vec![new.clone()]));
        let _ = a.handle.emit("undo", a.jobs.undo.next());
        Ok(new.file_name().map(paths::encode_os).unwrap_or_default())
    })
    .await
}

#[tauri::command]
pub async fn properties(path: String) -> Result<Value> {
    let p = paths::decode(&path)?;
    work(move || {
        let mut v = serde_json::to_value(meta::properties(&p)?).unwrap_or_default();
        v["typeName"] = desktop::type_name(&p).into();
        Ok(v)
    })
    .await
}

#[tauri::command]
pub async fn preview_item(path: String) -> Result<Value> {
    let p = paths::decode(&path)?;
    work(move || Ok(json!({ "preview": preview::preview(&p)?, "row": listing::row_for(&p), "typeName": desktop::type_name(&p) }))).await
}

// --------------------------------------------------------------------------------------------------------- jobs

fn job(app: &S<'_>, kind: &str, title: String, f: impl FnOnce(&Ctl) -> Result<Outcome> + Send + 'static) -> Result<u64> {
    Ok(app.jobs.start(kind, title, f))
}

#[tauri::command]
pub async fn transfer(app: S<'_>, sel: Sel, dest: String, cut: Option<bool>, confirmed: bool) -> Result<u64> {
    let (v, d) = (sel.get(&app)?, paths::decode(&dest)?);
    // Dragged without a key held: within a drive it moves, to another drive it copies, as everywhere.
    let cut = match cut {
        Some(c) => c,
        None => sys::stat(&d)?.dev == sys::lstat(&v[0])?.dev,
    };
    let to = d.file_name().map(paths::display_os).unwrap_or_else(|| top_name(&d));
    if cut {
        job(&app, "move", format!("Moving {} to {to}", count(&v)), move |c| ops::mv(c, &v, &d, confirmed))
    } else {
        job(&app, "copy", format!("Copying {} to {to}", count(&v)), move |c| ops::copy(c, &v, &d))
    }
}

#[tauri::command]
pub async fn trash(app: S<'_>, sel: Sel, confirmed: bool) -> Result<u64> {
    let v = sel.get(&app)?;
    job(&app, "trash", format!("Moving {} to the {}", count(&v), zima_files_engine::BIN), move |c| trash::put(c, &v, confirmed))
}

#[tauri::command]
pub async fn trash_list() -> Result<Vec<trash::Item>> {
    work(|| Ok(trash::list())).await
}

#[tauri::command]
pub async fn trash_restore(app: S<'_>, sel: Sel) -> Result<u64> {
    let v = sel.get(&app)?;
    job(&app, "restore", format!("Restoring {}", count(&v)), move |c| trash::restore_all(c, &v))
}

/// For good. The interface asks first; an empty Trash is asked for by name (`everything`), never by an empty list.
#[tauri::command]
pub async fn trash_erase(app: S<'_>, sel: Sel, everything: bool) -> Result<u64> {
    if everything {
        return job(&app, "erase", format!("Emptying the {}", zima_files_engine::BIN), |c| trash::erase(c, None));
    }
    let v = sel.get(&app)?;
    job(&app, "erase", format!("Deleting {} for good", count(&v)), move |c| trash::erase(c, Some(&v)))
}

#[tauri::command]
pub async fn delete(app: S<'_>, sel: Sel, confirmed: bool) -> Result<u64> {
    let v = sel.get(&app)?;
    job(&app, "delete", format!("Deleting {} for good", count(&v)), move |c| ops::delete(c, &v, confirmed))
}

#[tauri::command]
pub async fn rename_preview(app: S<'_>, sel: Sel, pattern: String, find: String, replace: String) -> Result<Vec<(String, String)>> {
    let v = sel.get(&app)?;
    work(move || Ok(ops::rename_plan(&v, &pattern, &find, &replace)?.into_iter().map(|(a, b)| (a.file_name().map(paths::display_os).unwrap_or_default(), paths::display_os(&b))).collect())).await
}

#[tauri::command]
pub async fn rename_many(app: S<'_>, sel: Sel, pattern: String, find: String, replace: String) -> Result<u64> {
    let v = sel.get(&app)?;
    job(&app, "rename", format!("Renaming {}", count(&v)), move |c| ops::rename_many(c, &v, &pattern, &find, &replace))
}

#[tauri::command]
pub async fn change_mode(app: S<'_>, sel: Sel, change: meta::ModeChange, confirmed: bool) -> Result<u64> {
    let v = sel.get(&app)?;
    job(&app, "permissions", format!("Changing permissions of {}", count(&v)), move |c| meta::change_mode(c, &v, change, confirmed))
}

#[tauri::command]
pub async fn compress(app: S<'_>, sel: Sel, dest: String, name: String, format: archive::Format) -> Result<u64> {
    let (v, d) = (sel.get(&app)?, paths::decode(&dest)?);
    job(&app, "compress", format!("Compressing {}", count(&v)), move |c| archive::create(c, &v, &d, name.as_ref(), format))
}

#[tauri::command]
pub async fn extract(app: S<'_>, sel: Sel, dest: String) -> Result<u64> {
    let (v, d) = (sel.get(&app)?, paths::decode(&dest)?);
    job(&app, "extract", format!("Extracting {}", count(&v)), move |c| {
        let mut all = Outcome::default();
        for a in &v {
            let o = archive::extract(c, a, &d)?;
            all.problems.extend(o.problems);
            all.created.extend(o.created);
            all.touched = o.touched;
            all.undo = match (all.undo.take(), o.undo) {
                (Some(undo::Undo::Created(mut x)), Some(undo::Undo::Created(y))) => {
                    x.extend(y);
                    Some(undo::Undo::Created(x))
                }
                (_, u) => u,
            };
        }
        Ok(all)
    })
}

#[tauri::command]
pub async fn checksum(app: S<'_>, sel: Sel) -> Result<u64> {
    let v = sel.get(&app)?;
    job(&app, "checksum", format!("Reading {}", count(&v)), move |c| checksum::compute(c, &v))
}

#[tauri::command]
pub async fn checksum_matches(sums: checksum::Sums, expected: String) -> Option<bool> {
    checksum::matches(&sums, &expected)
}

#[tauri::command]
pub async fn verify(app: S<'_>, path: String) -> Result<u64> {
    let p = paths::decode(&path)?;
    job(&app, "verify", format!("Checking the files in {}", count(std::slice::from_ref(&p))), move |c| checksum::verify_list(c, &p))
}

#[tauri::command]
pub async fn duplicates(app: S<'_>, dirs: Vec<String>, min: u64, hidden: bool) -> Result<u64> {
    let v = paths::decode_all(&dirs)?;
    job(&app, "duplicates", format!("Looking for duplicates in {}", count(&v)), move |c| duplicates::find(c, &v, min, hidden))
}

#[tauri::command]
pub async fn usage(app: S<'_>, path: String) -> Result<u64> {
    let p = paths::decode(&path)?;
    job(&app, "usage", format!("Measuring {}", count(std::slice::from_ref(&p))), move |c| usage::scan(c, &p))
}

#[tauri::command]
pub async fn measure(app: S<'_>, sel: Sel) -> Result<u64> {
    let v = sel.get(&app)?;
    job(&app, "measure", format!("Measuring {}", count(&v)), move |c| usage::measure(c, &v))
}

#[tauri::command]
pub async fn tidy_plan(dir: String, by: tidy::By) -> Result<Vec<tidy::Group>> {
    let d = paths::decode(&dir)?;
    work(move || tidy::plan(&d, by)).await
}

#[tauri::command]
pub async fn tidy_apply(app: S<'_>, dir: String, groups: Vec<tidy::Group>) -> Result<u64> {
    let d = paths::decode(&dir)?;
    job(&app, "tidy", format!("Tidying up {}", count(std::slice::from_ref(&d))), move |c| tidy::apply(c, &d, &groups))
}

#[tauri::command]
pub async fn undo_next(app: S<'_>) -> Result<undo::Next> {
    Ok(app.jobs.undo.next())
}

#[tauri::command]
pub async fn undo(app: S<'_>) -> Result<Option<u64>> {
    let Some(u) = app.jobs.undo.pop() else { return Ok(None) };
    job(&app, "undo", u.label(), move |c| u.run(c)).map(Some)
}

#[tauri::command]
pub async fn job_pause(app: S<'_>, id: u64, paused: bool) -> Result<()> {
    app.jobs.pause(id, paused)
}
#[tauri::command]
pub async fn job_cancel(app: S<'_>, id: u64) -> Result<()> {
    app.jobs.cancel(id)
}
#[tauri::command]
pub async fn job_answer(app: S<'_>, id: u64, choice: Choice, for_all: bool) -> Result<()> {
    app.jobs.answer(id, choice, for_all)
}

// ------------------------------------------------------------------------------------------------------- search

/// The full paths of a selection, for dragging to other programs and for “Copy path”.
#[tauri::command]
pub async fn paths_of(app: S<'_>, sel: Sel) -> Result<Value> {
    let v = sel.get(&app)?;
    Ok(json!(v.iter().take(1000).map(|p| json!({ "path": paths::encode(p), "text": p.to_string_lossy(), "uri": paths::file_uri(p) })).collect::<Vec<_>>()))
}

/// What was just dropped on this window from another program. A page may not read file addresses from a drag itself.
#[tauri::command]
pub async fn dropped(window: tauri::WebviewWindow) -> Result<Vec<String>> {
    work(move || Ok(desktop::take_drag(window.label()))).await
}

/// Windows only: drags the selection with Windows' own dragging, so every program can take it.
#[tauri::command]
pub async fn drag_out(app: S<'_>, window: tauri::WebviewWindow, sel: Sel) -> Result<()> {
    let v = sel.get(&app)?;
    #[cfg(windows)]
    return work(move || desktop::drag_out(&window, v)).await;
    #[cfg(target_os = "linux")]
    {
        let _ = (v, window);
        Err(Error::new(Kind::Unsupported, "Dragging is done by the window here"))
    }
}

/// The desktop's own Properties window, for what Zima Files doesn't change itself (Windows: security, sharing).
#[tauri::command]
pub async fn system_properties(path: String) -> Result<()> {
    let p = paths::decode(&path)?;
    #[cfg(windows)]
    return desktop::windows_properties(p);
    #[cfg(target_os = "linux")]
    {
        let _ = p;
        Err(Error::new(Kind::Unsupported, "There is no such window here"))
    }
}
/// Whether folders opened anywhere in Windows come here instead of to Explorer; `on` changes it.
#[tauri::command]
pub async fn folders_here(on: Option<bool>) -> Result<bool> {
    #[cfg(windows)]
    return work(move || {
        on.map(crate::win::standard::set).transpose()?;
        Ok(crate::win::standard::get())
    })
    .await;
    #[cfg(target_os = "linux")]
    {
        let _ = on;
        Err(Error::new(Kind::Unsupported, "The desktop's settings decide this here"))
    }
}
/// Windows' own menu, with what other programs add to it.
#[tauri::command]
pub async fn system_menu(app: S<'_>, sel: Sel) -> Result<()> {
    let v = sel.get(&app)?;
    #[cfg(windows)]
    return desktop::windows_menu(v);
    #[cfg(target_os = "linux")]
    {
        let _ = v;
        Err(Error::new(Kind::Unsupported, "There is no such menu here"))
    }
}

/// Everything under the home folder, from the index: instant. None when a live search is needed instead.
#[tauri::command]
pub async fn search(app: S<'_>, text: String, hidden: bool, inside: Option<String>, limit: usize) -> Result<Value> {
    let dir = inside.map(|i| paths::decode(&i)).transpose()?;
    let ix = app.index.get();
    work(move || {
        let q = parse(&text);
        let explain = q.explain(); // the dates go as they are: the window writes them the person's way
        let covered = dir.as_ref().is_none_or(|d| d.starts_with(paths::home()));
        let found: Option<index::Found> = ix.filter(|_| covered && q.contents.is_none() && !q.is_empty()).map(|i| i.search(&q, limit.min(5000), hidden, dir.as_deref()));
        Ok(json!({ "found": found, "explain": explain, "after": q.after, "before": q.before }))
    })
    .await
}

#[derive(Serialize, Clone)]
struct Hits {
    job: u64,
    rows: Vec<Row>,
}

#[tauri::command]
pub async fn search_live(app: S<'_>, dir: String, text: String, hidden: bool) -> Result<u64> {
    let d = paths::decode(&dir)?;
    let q = parse(&text);
    if q.is_empty() {
        return Err(Error::invalid("Type what to look for"));
    }
    let h = app.handle.clone();
    // The job's number is only known once it has started, and hits may come before that.
    let (tx, rx) = std::sync::mpsc::channel::<u64>();
    let id = app.jobs.start("search", format!("Searching for “{text}”"), move |c| {
        let job = rx.recv().unwrap_or(0);
        search::run(c, &d, &q, &search::Options { hidden, one_drive: true }, &|rows| {
            let _ = h.emit("hits", Hits { job, rows });
        })
    });
    let _ = tx.send(id);
    Ok(id)
}

#[tauri::command]
pub async fn index_state(app: S<'_>) -> Result<Value> {
    Ok(json!({ "busy": app.index.busy(), "built": app.index.built(), "entries": app.index.entries() }))
}
#[tauri::command]
pub async fn index_refresh(app: S<'_>) -> Result<()> {
    let i = app.index.clone();
    work(move || i.refresh().map(|_| ())).await
}
#[tauri::command]
pub async fn index_clear(app: S<'_>) -> Result<()> {
    app.index.clear();
    Ok(())
}

// ------------------------------------------------------------------------------------------------------ desktop

#[tauri::command]
pub async fn open(app: S<'_>, sel: Sel, confirmed: bool) -> Result<Option<String>> {
    let (v, h) = (sel.get(&app)?, app.handle.clone());
    if v.len() > 30 {
        return Err(Error::invalid("That's a lot of files to open at once. Choose up to 30"));
    }
    work(move || Ok(desktop::open(&h, v, confirmed)?.map(|p| paths::encode(&p)))).await
}
#[tauri::command]
pub async fn apps_for(app: S<'_>, path: String) -> Result<Vec<desktop::OpenApp>> {
    let (p, h) = (paths::decode(&path)?, app.handle.clone());
    work(move || desktop::apps_for(&h, p)).await
}
#[tauri::command]
pub async fn open_with(app: S<'_>, sel: Sel, id: String, always: bool) -> Result<()> {
    let (v, h) = (sel.get(&app)?, app.handle.clone());
    work(move || desktop::open_with(&h, v, id, always)).await
}
#[tauri::command]
pub async fn recent(app: S<'_>) -> Result<Vec<Row>> {
    let h = app.handle.clone();
    work(move || Ok(desktop::recent(&h)?.iter().filter_map(|p: &PathBuf| listing::row_for(p)).collect())).await
}
#[tauri::command]
pub async fn clip_set(app: S<'_>, sel: Sel, cut: bool) -> Result<usize> {
    let (v, h) = (sel.get(&app)?, app.handle.clone());
    let n = v.len();
    work(move || desktop::clip_set(&h, v, cut)).await.map(|_| n)
}
#[tauri::command]
pub async fn clip_get(app: S<'_>) -> Result<desktop::Clip> {
    let h = app.handle.clone();
    work(move || desktop::clip_get(&h)).await
}
#[tauri::command]
pub async fn bookmark(app: S<'_>, path: String, on: bool) -> Result<()> {
    let p = paths::decode(&path)?;
    work(move || desktop::set_bookmark(&p, on)).await?;
    let _ = app.handle.emit("places", ());
    Ok(())
}
#[tauri::command]
pub async fn mount(app: S<'_>, id: String) -> Result<String> {
    let h = app.handle.clone();
    work(move || desktop::mount(&h, id).map(|p| paths::encode(&p))).await
}
#[tauri::command]
pub async fn unmount(app: S<'_>, id: String, path: Option<String>) -> Result<()> {
    let h = app.handle.clone();
    // Our own open folders would keep the drive busy.
    if let Some(p) = path.map(|p| paths::decode(&p)).transpose()? {
        let inside = |d: &Path| d.starts_with(&p);
        let gone: Vec<Arc<Listing>> = app.listings.lock().values().filter(|l| inside(&l.dir)).cloned().collect();
        for l in gone {
            let _ = app.handle.emit("leave", paths::encode(&l.dir));
            if let Some(w) = &app.watcher {
                w.remove(&l.dir);
            }
            l.close();
            app.listings.lock().retain(|_, x| !Arc::ptr_eq(x, &l));
        }
    }
    work(move || desktop::unmount(&h, id)).await
}
#[tauri::command]
pub async fn connect(app: S<'_>, uri: String) -> Result<String> {
    let h = app.handle.clone();
    work(move || desktop::connect(&h, uri).map(|p| paths::encode(&p))).await
}
#[tauri::command]
pub async fn answer_login(app: S<'_>, answer: desktop::Answer) -> Result<()> {
    let h = app.handle.clone();
    work(move || desktop::answer(&h, answer)).await
}
#[tauri::command]
pub async fn settings_get() -> Result<Value> {
    work(|| Ok(settings::load())).await
}
#[tauri::command]
pub async fn settings_set(app: S<'_>, value: Value) -> Result<()> {
    let v = value.clone();
    work(move || settings::save(&v)).await?;
    let _ = app.handle.emit("settings", value);
    Ok(())
}
