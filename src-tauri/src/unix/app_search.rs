//! macOS and Linux counterpart of `win32/app_search.rs`: the launcher's index of installed apps.
//!
//! * Linux: the `.desktop` entries of `$XDG_DATA_HOME/applications` and every `$XDG_DATA_DIRS/applications`
//!   (Flatpak and Snap export theirs there too). The launch target is the `.desktop` file.
//! * macOS: the `.app` bundles of `/Applications`, `/System/Applications` (and their `Utilities`) and
//!   `~/Applications`. The launch target is the bundle.
//!
//! The ranking is the Windows one, unchanged.
#![allow(dead_code)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use once_cell::sync::Lazy;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

pub const MAX_RESULTS: usize = 8;
/// Windows-only prefix (packaged apps); never produced here.
pub const APPS_FOLDER_PREFIX: &str = "shell:AppsFolder\\";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppHit {
    pub name: String,
    /// Launch target (.lnk / .url / .exe / `shell:AppsFolder\<AUMID>`), also the icon key.
    pub path: String,
    pub kind: AppKind,
    /// Start Menu sub-folder ("Riot Games"), if any.
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PathHit {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    /// The typed path itself (not a completion).
    pub exact: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppKind {
    Shortcut,
    /// MSIX / Store app from the shell AppsFolder.
    Packaged,
    App,
}

struct Entry {
    hit: AppHit,
    name_f: String,
    folder_f: String,
    initials: String,
}

impl Entry {
    fn new(name: String, path: String, kind: AppKind, folder: Option<String>) -> Self {
        let name_f = fold(&name);
        let folder_f = folder.as_deref().map(fold).unwrap_or_default();
        let initials = words(&name_f).filter_map(|w| w.chars().next()).collect();
        Entry { hit: AppHit { name, path, kind, folder }, name_f, folder_f, initials }
    }
}

/// Lowercase and strip the accents found in French / European app names ("Éditeur" ~ "editeur").
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            c => c,
        })
        .collect()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Subsequence match ("vlrnt" in "valorant"): returns the number of skipped characters.
fn subsequence_gaps(hay: &str, needle: &str) -> Option<usize> {
    let mut gaps = 0;
    let mut chars = hay.chars();
    let mut started = false;
    for n in needle.chars() {
        loop {
            let c = chars.next()?;
            if c == n {
                started = true;
                break;
            }
            if started {
                gaps += 1;
            }
        }
    }
    Some(gaps)
}

/// Score one query token against one entry. Higher is better; `None` = no match.
fn token_score(e: &Entry, q: &str) -> Option<u32> {
    if e.name_f == q {
        return Some(1000);
    }
    if e.name_f.starts_with(q) {
        return Some(900 - (e.name_f.len() - q.len()).min(100) as u32);
    }
    if words(&e.name_f).any(|w| w.starts_with(q)) {
        return Some(760);
    }
    if e.name_f.contains(q) {
        return Some(620);
    }
    if q.len() >= 2 && e.initials.starts_with(q) {
        return Some(580);
    }
    if !e.folder_f.is_empty() {
        if e.folder_f.starts_with(q) || words(&e.folder_f).any(|w| w.starts_with(q)) {
            return Some(500);
        }
        if e.folder_f.contains(q) {
            return Some(420);
        }
    }
    if q.len() >= 3 {
        if let Some(gaps) = subsequence_gaps(&e.name_f, q) {
            if gaps <= q.len() * 2 {
                return Some(300u32.saturating_sub(gaps as u32 * 20).max(100));
            }
        }
    }
    None
}

fn entry_score(e: &Entry, tokens: &[String]) -> Option<u32> {
    let mut total = 0;
    for t in tokens {
        total += token_score(e, t)?;
    }
    // Shortcuts and packaged apps are what the Start Menu shows; App Paths entries are a fallback.
    if matches!(e.hit.kind, AppKind::Shortcut | AppKind::Packaged) {
        total += 5;
    }
    Some(total)
}

/// Command words typed before an app's name (« open spotify », « lance chrome »), folded, in the dock's languages.
const VERBS: &[&str] = &[
    "open", "launch", "start", "run", "ouvrir", "ouvre", "lancer", "lance", "demarrer", "demarre", "abrir", "abre", "iniciar", "inicia",
    "offne", "offnen", "starte", "starten", "apri", "avvia", "openen", "ac", "baslat", "calistir", "otkroi", "zapusti",
];

fn rank(entries: &[Entry], query: &str, limit: usize) -> Vec<AppHit> {
    let tokens: Vec<String> = words(&fold(query.trim())).map(String::from).collect();
    let hits = rank_tokens(entries, &tokens, limit);
    // Nothing for the whole text and it starts with a command word: the rest is the app (an app really named
    // « Open… » still wins above, since the full text is tried first).
    match tokens.split_first() {
        Some((first, rest)) if hits.is_empty() && !rest.is_empty() && VERBS.contains(&first.as_str()) => rank_tokens(entries, rest, limit),
        _ => hits,
    }
}

fn rank_tokens(entries: &[Entry], tokens: &[String], limit: usize) -> Vec<AppHit> {
    let tokens = tokens.to_vec();
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u32, &Entry)> = entries.iter().filter_map(|e| entry_score(e, &tokens).map(|s| (s, e))).collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.hit.name.len().cmp(&b.1.hit.name.len())).then_with(|| a.1.name_f.cmp(&b.1.name_f)));
    scored.into_iter().take(limit).map(|(_, e)| e.hit.clone()).collect()
}

// ---------------------------------------------------------------------------------------------
// Index building
// ---------------------------------------------------------------------------------------------

static INDEX: Lazy<RwLock<Vec<Entry>>> = Lazy::new(|| RwLock::new(Vec::new()));

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// The folders whose `.desktop` files are apps, most specific first (a user entry hides the system one).
fn desktop_dirs() -> Vec<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share"));
    let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let mut dirs = vec![data_home.join("applications")];
    dirs.extend(data_dirs.split(':').filter(|d| !d.is_empty()).map(|d| Path::new(d).join("applications")));
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs.push(home().join(".local/share/flatpak/exports/share/applications"));
    dirs.push(PathBuf::from("/var/lib/snapd/desktop/applications"));
    dirs
}

/// The `[Desktop Entry]` keys of a `.desktop` file (the localized `Name[xx]` of `$LANG` wins over `Name`).
pub(crate) fn desktop_entry(path: &Path) -> Option<std::collections::HashMap<String, String>> {
    let text = std::fs::read_to_string(path).ok()?;
    let lang = std::env::var("LANG").unwrap_or_default();
    let lang = lang.split(['.', '@']).next().unwrap_or("");
    let short = lang.split('_').next().unwrap_or("");
    let mut keys = std::collections::HashMap::new();
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let k = k.trim();
        let v = v.trim().to_string();
        if !lang.is_empty() && (k == format!("Name[{lang}]") || (k == format!("Name[{short}]") && !keys.contains_key("Name@lang"))) {
            keys.insert("Name@lang".to_string(), v);
        } else if !k.contains('[') {
            keys.insert(k.to_string(), v);
        }
    }
    Some(keys)
}

fn scan_linux(out: &mut Vec<Entry>) {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mut seen_ids = HashSet::new();
    let mut seen_names = HashSet::new();
    for dir in desktop_dirs() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for item in read.flatten() {
            let path = item.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let id = item.file_name().to_string_lossy().to_string();
            if !seen_ids.insert(id) {
                continue;
            }
            let Some(keys) = desktop_entry(&path) else { continue };
            let flag = |k: &str| keys.get(k).is_some_and(|v| v == "true");
            if keys.get("Type").map(String::as_str) != Some("Application") || flag("NoDisplay") || flag("Hidden") {
                continue;
            }
            // OnlyShowIn / NotShowIn: entries meant for another desktop environment.
            let listed = |k: &str| keys.get(k).is_some_and(|v| v.split(';').any(|d| !d.is_empty() && desktop.split(':').any(|c| c.eq_ignore_ascii_case(d))));
            if (keys.contains_key("OnlyShowIn") && !listed("OnlyShowIn")) || listed("NotShowIn") {
                continue;
            }
            let Some(name) = keys.get("Name@lang").or_else(|| keys.get("Name")).cloned() else { continue };
            if !seen_names.insert(fold(&name)) {
                continue;
            }
            let folder = keys.get("Categories").and_then(|c| c.split(';').find(|c| !c.is_empty()).map(str::to_string));
            out.push(Entry::new(name, path.to_string_lossy().into_owned(), AppKind::App, folder));
        }
    }
}

fn scan_macos(out: &mut Vec<Entry>) {
    let roots = [
        PathBuf::from("/Applications"),
        PathBuf::from("/Applications/Utilities"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
        home().join("Applications"),
    ];
    let mut seen = HashSet::new();
    for root in roots {
        let Ok(read) = std::fs::read_dir(&root) else { continue };
        for item in read.flatten() {
            let path = item.path();
            if path.extension().and_then(|e| e.to_str()) != Some("app") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
            if !seen.insert(fold(&name)) {
                continue;
            }
            let folder = root.file_name().and_then(|f| f.to_str()).filter(|f| *f == "Utilities").map(str::to_string);
            out.push(Entry::new(name, path.to_string_lossy().into_owned(), AppKind::App, folder));
        }
    }
}

fn build_index() -> Vec<Entry> {
    let mut out = Vec::new();
    if cfg!(target_os = "macos") {
        scan_macos(&mut out);
    } else {
        scan_linux(&mut out);
    }
    out
}

fn hits(entries: &[Entry]) -> Vec<AppHit> {
    entries.iter().map(|e| e.hit.clone()).collect()
}

/// Seed the index from the last snapshot (the first search is instant), rebuild it from disk in the background,
/// then rescan every 30 s. `on_change` gets the new list only when it changed.
pub fn start(snapshot: Vec<AppHit>, on_change: impl Fn(&[AppHit]) + Send + Sync + 'static) {
    *INDEX.write() = snapshot.into_iter().map(|h| Entry::new(h.name, h.path, h.kind, h.folder)).collect();
    let _ = std::thread::Builder::new().name("zima-app-index".into()).spawn(move || loop {
        let fresh = build_index();
        let changed = {
            let current = INDEX.read();
            current.len() != fresh.len() || current.iter().zip(&fresh).any(|(a, b)| a.hit.path != b.hit.path || a.hit.name != b.hit.name)
        };
        if changed {
            let list = hits(&fresh);
            *INDEX.write() = fresh;
            on_change(&list);
        }
        std::thread::sleep(std::time::Duration::from_secs(30));
    });
}

pub fn search(query: &str) -> Vec<AppHit> {
    let index = INDEX.read();
    if index.is_empty() {
        drop(index);
        *INDEX.write() = build_index();
        return rank(&INDEX.read(), query, MAX_RESULTS);
    }
    rank(&index, query, MAX_RESULTS)
}

/// Path and name of every app in the index.
pub fn indexed() -> Vec<(String, String)> {
    INDEX.read().iter().map(|e| (e.hit.path.clone(), e.hit.name.clone())).collect()
}

/// True when `path` is something the index produced (the launcher only launches those).
pub fn is_indexed(path: &str) -> bool {
    INDEX.read().iter().any(|e| e.hit.path == path)
}

/// An absolute local path (`/…`, or `~/…` once expanded).
pub fn is_local_path(expanded: &str) -> bool {
    expanded.starts_with('/')
}

fn expand(query: &str) -> String {
    match query.strip_prefix('~') {
        Some(rest) => format!("{}{}", home().display(), rest),
        None => query.to_string(),
    }
}

/// The folder itself when it exists, then children of the folder being typed whose names start
/// with the last segment (folders first).
pub fn complete_path(query: &str) -> Vec<PathHit> {
    let full = expand(query.trim());
    if !is_local_path(&full) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let p = Path::new(&full);
    if p.exists() {
        out.push(PathHit { path: full.clone(), name: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(full.clone()), is_dir: p.is_dir(), exact: true });
    }
    let (dir, prefix) = if full.ends_with('/') { (p.to_path_buf(), String::new()) } else { (p.parent().map(Path::to_path_buf).unwrap_or_default(), p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()) };
    let Ok(read) = std::fs::read_dir(&dir) else { return out };
    let mut children: Vec<PathHit> = read
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') && !prefix.starts_with('.') {
                return None;
            }
            let path = e.path();
            (name.to_lowercase().starts_with(&prefix) && path.to_string_lossy() != full)
                .then(|| PathHit { path: path.to_string_lossy().to_string(), name, is_dir: path.is_dir(), exact: false })
        })
        .collect();
    children.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out.extend(children.into_iter().take(MAX_RESULTS));
    out
}

/// Folder -> the file manager at that folder; file -> its folder (never executed).
pub fn open_path(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err("this path does not exist".into());
    }
    if cfg!(target_os = "macos") {
        let mut cmd = std::process::Command::new("open");
        if p.is_dir() { cmd.arg(p) } else { cmd.arg("-R").arg(p) };
        cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
    } else {
        let dir = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
        std::process::Command::new("xdg-open").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entries_are_read_and_ranked() {
        let dir = std::env::temp_dir().join(format!("zima-apps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |file: &str, body: &str| std::fs::write(dir.join(file), body).unwrap();
        write("firefox.desktop", "[Desktop Entry]\nType=Application\nName=Firefox Web Browser\nName[fr]=Navigateur Firefox\nExec=firefox %u\nIcon=firefox\nCategories=Network;WebBrowser;\n\n[Desktop Action new]\nName=New Window\n");
        write("hidden.desktop", "[Desktop Entry]\nType=Application\nName=Helper\nNoDisplay=true\n");
        let keys = desktop_entry(&dir.join("firefox.desktop")).unwrap();
        assert_eq!(keys.get("Name").unwrap(), "Firefox Web Browser");
        assert_eq!(keys.get("Exec").unwrap(), "firefox %u");
        // Keys of other sections ([Desktop Action …]) are not mixed in.
        assert!(!keys.values().any(|v| v == "New Window"));

        // SAFETY: tests touching XDG_* run in this one test only.
        unsafe {
            std::env::set_var("XDG_DATA_HOME", dir.parent().unwrap());
            std::env::set_var("XDG_DATA_DIRS", "/nonexistent");
        }
        let apps_dir = dir.parent().unwrap().join("applications");
        let _ = std::fs::remove_dir_all(&apps_dir);
        std::fs::rename(&dir, &apps_dir).unwrap();
        let mut entries = Vec::new();
        scan_linux(&mut entries);
        let names: Vec<&str> = entries.iter().map(|e| e.hit.name.as_str()).collect();
        assert!(names.iter().any(|n| n.contains("Firefox")), "{names:?}");
        assert!(!names.contains(&"Helper"));
        let hits = rank(&entries, "fire", MAX_RESULTS);
        assert!(hits.first().is_some_and(|h| h.path.ends_with("firefox.desktop")));
        // « open firefox », « lance firefox »: the command word is not part of the name.
        for q in ["open firefox", "Lance Firefox", "ouvrir fire"] {
            assert!(rank(&entries, q, MAX_RESULTS).first().is_some_and(|h| h.path.ends_with("firefox.desktop")), "{q}");
        }
        assert!(rank(&entries, "open", MAX_RESULTS).is_empty());
        let _ = std::fs::remove_dir_all(&apps_dir);
    }
}
