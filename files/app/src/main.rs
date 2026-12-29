// Zima Files: the window around the engine. Everything that touches files lives in `zima-files-engine`.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod bus;
mod cmd;
#[cfg(target_os = "linux")]
mod desktop;
mod settings;
mod term;
#[cfg(windows)]
mod win;
#[cfg(windows)]
use win::{bus, desktop};

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use zima_files_engine::index::Service;
use zima_files_engine::job::{Jobs, State as JobState};
use zima_files_engine::listing::Listing;
use zima_files_engine::watch::Watcher;
use zima_files_engine::{paths, preview};

pub struct App {
    pub handle: AppHandle,
    pub jobs: Arc<Jobs>,
    pub listings: Mutex<HashMap<u64, Arc<Listing>>>,
    pub watcher: Option<Watcher>,
    pub index: Arc<Service>,
    pub next: AtomicU64,
    /// What a window opens with: window label -> folder and item to select.
    pub start: Mutex<HashMap<String, cmd::Start>>,
    pub terms: term::Terms,
}
pub type S<'a> = tauri::State<'a, Arc<App>>;

/// Opens a window showing `start` (the home folder when empty).
pub fn open_window(app: &AppHandle, start: cmd::Start) {
    let state = app.state::<Arc<App>>().inner().clone();
    let app = app.clone();
    // Windows are made on the main thread; callers may be on any.
    let _ = app.clone().run_on_main_thread(move || {
        let label = format!("w-{}", state.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        state.start.lock().insert(label.clone(), start);
        let b = tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App("index.html".into()))
            .title("Zima Files")
            .inner_size(1180.0, 760.0)
            .min_inner_size(520.0, 360.0)
            .decorations(false)
            // Windows rounds the corners and draws the shadow; on Linux the page does.
            .transparent(cfg!(target_os = "linux"))
            .shadow(cfg!(windows))
            // The page handles drags itself: inside the window, and to and from other programs.
            .disable_drag_drop_handler()
            // The page asks to be shown once it has drawn, so nobody sees an empty window.
            .visible(false)
            .on_navigation(|u| matches!(u.scheme(), "tauri" | "http") && matches!(u.host_str(), Some("localhost" | "tauri.localhost")));
        // A page that never leaves the program needs none of the browser's own services.
        #[cfg(windows)]
        let b = b.additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate,AutofillServerCommunication --disable-background-networking --disable-sync --disable-component-update");
        match b.build() {
            Ok(w) => {
                desktop::note_drags(&w);
                // If the page never gets that far, a visible error beats an invisible program.
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(4));
                    if !w.is_visible().unwrap_or(true) {
                        let _ = w.show();
                    }
                });
            }
            Err(e) => eprintln!("zima-files: couldn't open a window: {e}"),
        }
    });
}

/// Sends progress about ten times a second while something runs.
fn report(app: Arc<App>) {
    std::thread::spawn(move || {
        loop {
            let active = app.jobs.active();
            for j in &active {
                let _ = app.handle.emit("job", j);
            }
            std::thread::sleep(std::time::Duration::from_millis(if active.is_empty() { 250 } else { 100 }));
        }
    });
}

fn thumbnail(uri: &tauri::http::Uri) -> Result<Vec<u8>, u16> {
    let size = uri.query().and_then(|q| q.split('&').find_map(|p| p.strip_prefix("s="))).and_then(|s| s.parse().ok()).unwrap_or(256);
    let id = paths::percent_decode(uri.path().trim_start_matches('/'));
    let path = id.to_str().and_then(|s| paths::decode(s).ok()).ok_or(400u16)?;
    match preview::thumbnail(&path, size) {
        Ok(file) => std::fs::read(file).map_err(|_| 404),
        // Videos, PDFs and documents: what Windows shows for them.
        #[cfg(windows)]
        Err(_) => desktop::thumbnail(&path, size).ok_or(404),
        #[cfg(target_os = "linux")]
        Err(_) => Err(404),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("Zima Files {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Usage: zima-files [FOLDER or FILE]...\n\nOpens the folder, or the file's folder with the file selected.\n  --new-instance  don't hand over to a running Zima Files\n  --version");
        return;
    }
    let starts: Vec<cmd::Start> = args.iter().filter(|a| !a.starts_with("--")).filter_map(|a| cmd::Start::from_arg(a)).collect();
    let alone = args.iter().any(|a| a == "--new-instance");
    // A running copy opens the window; this one is done.
    if !alone && bus::hand_over(&starts) {
        return;
    }
    zima_files_engine::sys::raise_file_limit();

    let built = tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("zthumb", |_, req, responder| {
            let uri = req.uri().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let r = tauri::http::Response::builder().header("X-Content-Type-Options", "nosniff");
                responder.respond(match thumbnail(&uri) {
                    Ok(png) => r.header("Content-Type", "image/png").header("Cache-Control", "max-age=60").body(png),
                    Err(code) => r.status(code).body(Vec::new()),
                }.expect("plain response"));
            });
        })
        .invoke_handler(tauri::generate_handler![
            cmd::start,
            cmd::ready,
            cmd::new_window,
            cmd::locate,
            cmd::places,
            cmd::open_folder,
            cmd::set_view,
            cmd::refresh,
            cmd::close_folder,
            cmd::rows,
            cmd::ids,
            cmd::position,
            cmd::seek,
            cmd::suggest,
            cmd::paths_of,
            cmd::dropped,
            cmd::rename,
            cmd::create,
            cmd::properties,
            cmd::preview_item,
            cmd::transfer,
            cmd::trash,
            cmd::trash_list,
            cmd::trash_restore,
            cmd::trash_erase,
            cmd::delete,
            cmd::rename_preview,
            cmd::rename_many,
            cmd::change_mode,
            cmd::compress,
            cmd::extract,
            cmd::checksum,
            cmd::checksum_matches,
            cmd::verify,
            cmd::duplicates,
            cmd::usage,
            cmd::measure,
            cmd::tidy_plan,
            cmd::tidy_apply,
            cmd::undo_next,
            cmd::undo,
            cmd::job_pause,
            cmd::job_cancel,
            cmd::job_answer,
            cmd::search,
            cmd::search_live,
            cmd::index_state,
            cmd::index_refresh,
            cmd::index_clear,
            cmd::open,
            cmd::apps_for,
            cmd::drag_out,
            cmd::system_properties,
            cmd::system_menu,
            cmd::folders_here,
            cmd::open_with,
            cmd::recent,
            cmd::clip_set,
            cmd::clip_get,
            cmd::bookmark,
            cmd::mount,
            cmd::unmount,
            cmd::connect,
            cmd::answer_login,
            cmd::settings_get,
            cmd::settings_set,
            term::term_open,
            term::term_write,
            term::term_resize,
            term::term_close,
        ])
        .setup(move |tauri_app| {
            let handle = tauri_app.handle().clone();
            let (h1, h2) = (handle.clone(), handle.clone());
            let jobs = Jobs::new(move |s| {
                let _ = h1.emit("job", s);
                // Drives that send no change notices: read what the job touched again.
                if !matches!(s.state, JobState::Running)
                    && let Some(app) = h1.try_state::<Arc<App>>()
                {
                    let touched = s.outcome.as_ref().map(|o| o.touched.clone());
                    for l in app.listings.lock().values() {
                        if touched.as_ref().is_none_or(|t| t.iter().any(|t| *t == paths::encode(&l.dir))) {
                            l.refresh();
                        }
                    }
                    let _ = h1.emit("undo", app.jobs.undo.next());
                }
            });
            let watcher = Watcher::new(move |dir, gone| {
                let Some(app) = h2.try_state::<Arc<App>>() else { return };
                for l in app.listings.lock().values().filter(|l| l.dir == dir) {
                    l.refresh();
                }
                if gone {
                    let _ = h2.emit("gone", paths::encode(dir));
                }
            })
            .map_err(|e| eprintln!("zima-files: folders won't refresh by themselves: {e}"))
            .ok();
            let state = Arc::new(App {
                handle: handle.clone(),
                jobs,
                listings: Mutex::default(),
                watcher,
                index: Service::new(paths::cache_home().join("zima-files/index"), vec![paths::home()]),
                next: AtomicU64::new(1),
                start: Mutex::default(),
                terms: Default::default(),
            });
            tauri_app.manage(state.clone());
            report(state.clone());
            settings::keep_index_fresh(state.clone());
            desktop::init(&handle);
            if !alone {
                bus::serve(&handle);
            }
            if starts.is_empty() {
                open_window(&handle, cmd::Start::default());
            }
            for s in starts.clone() {
                open_window(&handle, s);
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::Destroyed = e
                && let Some(app) = w.try_state::<Arc<App>>()
            {
                app.terms.close_for(w.label());
            }
        })
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(|app, e| {
            // Closing the last window while files are being copied must not cut the copy short.
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = e
                && let Some(state) = app.try_state::<Arc<App>>()
                && !state.jobs.active().is_empty()
            {
                api.prevent_exit();
                let state = state.inner().clone();
                std::thread::spawn(move || {
                    // A question needs a window to be asked in.
                    while !state.jobs.active().is_empty() {
                        if state.jobs.active().iter().any(|j| j.question.is_some()) && state.handle.webview_windows().is_empty() {
                            open_window(&state.handle, cmd::Start::default());
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                    if state.handle.webview_windows().is_empty() {
                        state.handle.exit(0);
                    }
                });
            }
        }),
        Err(e) => {
            eprintln!("zima-files: {e}");
            std::process::exit(1);
        }
    }
}
