//! Dock page watchdog. Each dock page calls `dock_heartbeat` every 10 s. A dock window that is on screen but whose
//! page has gone quiet for `QUIET` (its WebView2 renderer crashed or hung: a WebView2 runtime update, a graphics
//! driver reset, days into a session) is reloaded, so the bar comes back by itself instead of staying blank, black or
//! frozen until Zima is restarted. A hidden window is not judged (its timers may be throttled), and a gap in the
//! watchdog's own ticks (the PC was asleep) starts every count again.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};

/// Silence after which a shown dock page counts as dead. The page beats every 10 s; Chromium may throttle a page's
/// timers to once a minute, so this leaves room for that.
const QUIET: Duration = Duration::from_secs(150);
/// Two reloads of the same page at least this far apart (a page that dies on load is not reloaded in a loop).
const RELOAD_GAP: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_secs(10);
/// A tick this late means the PC slept: nobody could beat meanwhile.
const SLEPT: Duration = Duration::from_secs(40);

#[derive(Default)]
struct Page {
    last_beat: Option<Instant>,
    /// When the watchdog first saw the window, or last reloaded it, or woke from sleep: the count starts here.
    since: Option<Instant>,
    last_reload: Option<Instant>,
}

static PAGES: Lazy<Mutex<HashMap<String, Page>>> = Lazy::new(|| Mutex::new(HashMap::new()));

#[tauri::command]
pub fn dock_heartbeat(window: WebviewWindow) {
    PAGES.lock().entry(window.label().to_string()).or_default().last_beat = Some(Instant::now());
}

/// Should this shown page be reloaded now?
fn is_dead(page: &Page, now: Instant) -> bool {
    let Some(since) = page.since else { return false };
    let heard = page.last_beat.map_or(since, |b| b.max(since));
    let quiet = now.duration_since(heard) >= QUIET;
    let may_reload = page.last_reload.is_none_or(|r| now.duration_since(r) >= RELOAD_GAP);
    quiet && may_reload
}

pub fn start(app: AppHandle) {
    let _ = crate::resilient::spawn_supervised("zima-page-watchdog", move || {
        let app = app.clone();
        let mut last_tick = Instant::now();
        loop {
            std::thread::sleep(TICK);
            let now = Instant::now();
            let slept = now.duration_since(last_tick) >= SLEPT;
            last_tick = now;
            let docks: Vec<WebviewWindow> = app.webview_windows().into_iter().filter(|(l, _)| crate::window_manager::is_dock_label(l)).map(|(_, w)| w).collect();
            let mut reload = Vec::new();
            {
                let mut pages = PAGES.lock();
                pages.retain(|label, _| docks.iter().any(|w| w.label() == label));
                for window in &docks {
                    let page = pages.entry(window.label().to_string()).or_default();
                    let shown = window.is_visible().unwrap_or(false) && !crate::window_manager::overlays_hidden();
                    if slept || !shown || page.since.is_none() {
                        // Not judged while hidden or after sleep: the count restarts when it is shown again.
                        page.since = Some(now);
                        continue;
                    }
                    if is_dead(page, now) {
                        page.last_reload = Some(now);
                        page.since = Some(now);
                        reload.push(window.clone());
                    }
                }
            }
            for window in reload {
                crate::diagnostics::note("watchdog", "warn", &format!("{} page silent for {} s: reloaded", window.label(), QUIET.as_secs()));
                let _ = window.reload();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_shown_page_is_reloaded_once_then_waits() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut page = Page { since: Some(t0), last_beat: Some(t0), last_reload: None };
        assert!(!is_dead(&page, t0 + s(60)));
        assert!(is_dead(&page, t0 + QUIET));
        // Reloaded: the count starts again, and a second reload waits for RELOAD_GAP.
        page.last_reload = Some(t0 + QUIET);
        page.since = Some(t0 + QUIET);
        assert!(!is_dead(&page, t0 + QUIET + QUIET - s(1)));
        assert!(is_dead(&page, t0 + QUIET + RELOAD_GAP));
    }

    #[test]
    fn a_beating_page_is_never_reloaded() {
        let t0 = Instant::now();
        let mut page = Page { since: Some(t0), ..Default::default() };
        for i in 1..100 {
            let now = t0 + Duration::from_secs(i * 10);
            page.last_beat = Some(now);
            assert!(!is_dead(&page, now));
        }
    }

    #[test]
    fn a_page_never_seen_shown_is_not_judged() {
        assert!(!is_dead(&Page::default(), Instant::now()));
    }
}
