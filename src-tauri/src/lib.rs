mod app_icon;
mod commands;
mod cover;
mod desktop_icons;
mod desktop_room;
mod desktop_widgets;
mod tilt;
mod diagnostics;
mod gallery;
#[cfg_attr(not(windows), path = "unix/graphics.rs")]
mod graphics;
mod i18n;
mod link;
mod live_wallpaper;
mod lockscreen;
mod lru;
mod page_watchdog;
mod providers;
mod resilient;
mod rhythm;
mod spectrum;
mod screenshot;
mod storage;
mod updater;
#[cfg(windows)]
mod volume_popup;
mod wallpaper;
#[cfg_attr(not(windows), path = "unix/mod.rs")]
mod win32;

use parking_lot::RwLock;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};

use i18n::{Lang, Text, tr};
use storage::db::Db;
use storage::settings::Settings;
use win32::sentinel::{self, SentinelEvent};
use win32::taskbar;
use win32::window_manager;

pub use win32::guardian::GUARDIAN_FLAG;
pub use win32::win_key::WINKEY_FLAG;

const TRAY_ID: &str = "zima-tray";

/// `zima --restore-taskbar`: put the Windows taskbar back as it was, then exit (no window, no single-instance check).
pub const RESTORE_TASKBAR_FLAG: &str = "--restore-taskbar";

/// `zima --restore-taskbar` (run after Zima is closed for a newer version): the taskbar back as it was before Zima. The
/// wallpaper, lock screen and desktop stay as the user has them, the next version takes over from here.
pub fn restore_taskbar() {
    taskbar::repair_standalone();
    wallpaper::repaint_desktop();
}

/// `zima --leave`: the uninstaller, once Zima is closed and before its files go.
pub const LEAVE_FLAG: &str = "--leave";

/// Windows as it was before Zima: taskbar, wallpaper, lock screen picture and tips, desktop icons, start with Windows.
/// Settings that are kept for a later install no longer claim a wallpaper or lock screen that isn't there.
pub fn leave() {
    taskbar::repair_standalone();
    wallpaper::restore_after_zima();
    lockscreen::restore_after_zima();
    desktop_icons::restore_after_zima();
    providers::accounts::remove_own_clis();
    let _ = win32::set_launch_at_login(false);
    if let Ok(db) = Db::open() {
        let mut settings = Settings::load(&db);
        settings.zima_wallpaper = String::new();
        settings.lock_screen = String::new();
        settings.lock_screen_clean = false;
        let _ = settings.save(&db);
    }
}

/// Development builds, `zima --probe-changes <picture.jpg>`: makes the changes `--leave` has to undo (CI).
#[cfg(debug_assertions)]
pub fn probe_changes(picture: &str) {
    let bytes = std::fs::read(picture).expect("the picture");
    println!("wallpaper {:?}", wallpaper::save_and_apply(&bytes));
    #[cfg(windows)]
    {
        println!("tidy {:?}", desktop_icons::tidy());
        println!("hide {:?}", desktop_icons::set_icons(false));
    }
    println!("tips {:?}", tauri::async_runtime::block_on(lockscreen::set_lock_screen_clean(true)));
}

/// Development builds, `zima --probe-icons [<name> <x> <y>]`: puts that desktop icon there, then prints every icon's
/// place (CI).
#[cfg(debug_assertions)]
pub fn probe_icons(args: &[String]) {
    #[cfg(windows)]
    win32::desktop_icons::probe(args);
    #[cfg(not(windows))]
    let _ = args;
}

/// Development builds, `zima --probe-sign-in`: can the sign-in tools be downloaded and started (CI)?
#[cfg(debug_assertions)]
pub fn probe_sign_in() -> bool {
    #[cfg(windows)]
    {
        providers::accounts::probe_sign_in()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Entry point of the out-of-process taskbar guardian (see win32/guardian.rs).
pub fn run_guardian(pid: u32) {
    win32::guardian::run(pid);
}

/// Entry point of the Windows key helper process (see win32/win_key.rs).
pub fn run_win_key_helper(args: &[String]) {
    win32::win_key::run_helper(args);
}

pub struct AppState {
    pub db: Db,
    pub settings: RwLock<Settings>,
}

/// The user quits Zima. Its cards go, so the desktop icons that made room for them go back first. Not when a newer
/// version's installer or Windows closes Zima: the cards are back a moment later.
pub fn quit_for_user(app: &AppHandle, reason: &str) {
    #[cfg(windows)]
    desktop_room::all_back();
    restore_and_quit(app, reason);
}

/// Restore the native taskbar and exit the process.
pub fn restore_and_quit(app: &AppHandle, reason: &str) {
    win32::exit_log(&format!("quit: {reason}"));
    win32::win_key::set_enabled(app, None);
    taskbar::restore_for_exit();
    win32::arm_exit_watchdog();
    app.exit(0);
}

/// Emergency hotkey (Ctrl+Alt+Shift+R): Windows fully back. The Windows taskbar returns and Zima closes; the settings
/// are left as they are, so the next start is the usual Zima (it used to switch the taskbar to « Keep » for good, and
/// the bar then sat above the Windows taskbar on every start).
fn emergency_restore(app: &AppHandle) {
    quit_for_user(app, "Ctrl+Alt+Shift+R (emergency)");
}

fn tray_menu(app: &AppHandle, lang: Lang) -> tauri::Result<Menu<tauri::Wry>> {
    let settings_item = MenuItem::with_id(app, "settings", tr(lang, Text::TraySettings), true, None::<&str>)?;
    let widgets_item = MenuItem::with_id(app, "picker", tr(lang, Text::TrayAddWidgets), true, None::<&str>)?;
    let restore_item = MenuItem::with_id(app, "restore", tr(lang, Text::TrayRestore), true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", tr(lang, Text::TrayRestoreQuit), true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    Menu::with_items(app, &[&widgets_item, &settings_item, &separator, &restore_item, &quit_item])
}

fn build_tray(app: &AppHandle, lang: Lang) -> tauri::Result<()> {
    let menu = tray_menu(app, lang)?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID).tooltip("Zima").menu(&menu);
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder
        .on_menu_event(|app, event| match event.id().as_ref() {
            // Menu events arrive on the main thread, where creating a window is safe.
            label @ ("settings" | "picker") => {
                if let Err(err) = window_manager::open_modal(app, label, None) {
                    eprintln!("[zima] {err}");
                }
            }
            "restore" => emergency_restore(app),
            "quit" => quit_for_user(app, "tray menu « Quit »"),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/// Re-label the tray menu after a language switch.
pub fn refresh_tray_language(app: &AppHandle, language: &str) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    match tray_menu(app, Lang::parse(language)) {
        Ok(menu) => {
            let _ = tray.set_menu(Some(menu));
        }
        Err(err) => eprintln!("[zima] could not rebuild the tray menu: {err}"),
    }
}

pub fn run() {
    diagnostics::mark_start();
    // A `tauri dev` build loads its pages from the Vite server. Relaunched without it (Windows
    // restoring apps at sign-in), every overlay would show a full-size "can't reach this page".
    #[cfg(not(feature = "custom-protocol"))]
    {
        // Vite binds `localhost`, which Node resolves to ::1 on Windows: probe IPv4 and IPv6.
        let vite_up = [std::net::SocketAddr::from(([127, 0, 0, 1], 1420)), std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 1420))]
            .iter()
            .any(|addr| std::net::TcpStream::connect_timeout(addr, std::time::Duration::from_millis(500)).is_ok());
        if !vite_up {
            return;
        }
    }

    // Invariant 4: refuse to start (and touch nothing) when another instance is running.
    let Some(instance_guard) = win32::acquire_single_instance() else {
        return;
    };
    // Before anything below opens %APPDATA%\zima (taskbar state, db) or creates the WebView2 profile.
    storage::db::migrate_legacy_data();

    win32::install_crash_guards();
    taskbar::init();
    win32::guardian::spawn();

    // zima's async work is a handful of HTTPS polls and short blocking commands: two workers
    // are plenty, and far cheaper than Tokio's default of one thread (and stack) per logical core.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(8)
        .thread_name("zima-async")
        .enable_all()
        .build()
        .expect("build the async runtime");
    tauri::async_runtime::set(runtime.handle().clone());

    let db = Db::open().unwrap_or_else(|err| {
        eprintln!("[zima] could not open the data folder ({err}); settings will not be kept this time");
        Db::in_memory().expect("in-memory database")
    });
    #[cfg_attr(not(debug_assertions), allow(unused_mut))]
    let mut settings = Settings::load(&db);
    // Development builds: `ZIMA_PROBE_TASKBAR=native` (CI's smoke test) runs with that taskbar mode, not saved.
    #[cfg(debug_assertions)]
    if std::env::var_os("ZIMA_PROBE_DESK").is_some() {
        // The desktop cards test, not saved; without the setup window in front of them.
        settings.desktop_widgets = true;
        settings.has_completed_setup = true;
    }
    #[cfg(debug_assertions)]
    if let Ok(mode) = std::env::var("ZIMA_PROBE_TASKBAR") {
        settings.taskbar_mode = mode;
    }
    // Autostart follows the setting (on for a fresh install) and is re-pointed at this exe on every
    // start, so a moved or renamed copy (zima.exe -> Zima.exe) keeps launching with Windows.
    // Builds run from cargo's `target\` (dev, e2e) never register implicitly; the Settings toggle still does.
    let build_output = std::env::current_exe().map(|p| p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target") || c.as_os_str().eq_ignore_ascii_case("debug"))).unwrap_or(true);
    if settings.launch_at_login && !build_output {
        let _ = win32::set_launch_at_login(true);
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState { db, settings: RwLock::new(settings) })
        // Image-frame widget files (read-only, our own file names only).
        .register_asynchronous_uri_scheme_protocol("wgmedia", |_ctx, request, responder| {
            let path = request.uri().path().to_string();
            std::thread::spawn(move || responder.respond(storage::media::response(&path)));
        })
        .register_asynchronous_uri_scheme_protocol("glass", |_ctx, request, responder| {
            let query = request.uri().query().unwrap_or("");
            let panel = query.split('&').any(|p| p == "panel=1");
            let dock = query.split('&').find_map(|p| p.strip_prefix("dock="));
            responder.respond(graphics::capture_response(panel, dock));
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            wallpaper::wallpaper_sample,
            wallpaper::wallpaper_picture,
            wallpaper::set_wallpaper,
            wallpaper::restore_wallpaper,
            gallery::gallery_fetch,
            gallery::gallery_picture,
            gallery::gallery_apply,
            lockscreen::set_lock_screen,
            lockscreen::restore_lock_screen,
            lockscreen::set_lock_screen_clean,
            live_wallpaper::live_wallpaper,
            desktop_widgets::desktop_widgets,
            desktop_widgets::desk_available,
            cover::cover_screen,
            #[cfg(windows)]
            volume_popup::volume_popup_ready,
            desktop_icons::tidy_desktop,
            desktop_icons::desktop_icons_visible,
            desktop_icons::set_desktop_icons,
            desktop_room::desk_make_room,
            rhythm::music_rhythm,
            spectrum::music_spectrum,
            link::app::link_overview,
            link::app::link_show_code,
            link::app::link_hide_code,
            link::app::link_pair,
            link::app::link_remove,
            link::app::link_send_files,
            link::app::link_send_clipboard,
            link::app::link_ring,
            link::app::link_status,
            link::app::link_ask_screen,
            link::app::link_ask_control,
            link::app::link_input,
            link::app::link_screens,
            link::app::link_screen_frame,
            link::app::link_send_screenshot,
            link::app::link_send_upload,
            link::app::link_open_inbox,
            commands::update_settings,
            commands::get_dock_layout,
            commands::set_hit_regions,
            page_watchdog::dock_heartbeat,
            commands::overlay_ready,
            commands::snap_dock_to_cursor,
            commands::set_dock_position,
            commands::set_taskbar_mode,
            commands::restore_taskbar_and_quit,
            commands::open_window,
            commands::close_window,
            commands::push_toast,
            commands::toast_take_pending,
            commands::toast_idle,
            commands::set_telemetry_demand,
            commands::set_glass_rect,
            commands::get_glass_status,
            commands::user_display_name,
            commands::set_menu_backdrop,
            commands::list_apps,
            commands::pin_app,
            commands::unpin_app,
            commands::list_pins,
            commands::move_pin,
            commands::get_app_icon,
            crate::providers::lyrics::fetch_lyrics,
            commands::activate_window,
            commands::genie_prepare,
            commands::preview_window_animation,
            commands::launch_app,
            commands::open_files_with,
            commands::set_dock_icon_rects,
            commands::open_target,
            commands::search_installed_apps,
            commands::audio_state,
            commands::audio_set_volume,
            commands::audio_step,
            commands::audio_set_mute,
            commands::audio_set_device,
            commands::get_audio_sessions,
            commands::set_app_volume,
            commands::set_app_mute,
            commands::get_tray_icons,
            commands::tray_icon_action,
            commands::complete_path,
            commands::open_path,
            commands::get_brightness,
            commands::set_brightness,
            commands::account_status,
            commands::account_login,
            commands::media_state,
            commands::media_command,
            commands::media_pause,
            commands::media_open_source,
            commands::get_screen_time,
            commands::clear_screen_time,
            commands::set_radio,
            commands::set_hotspot,
            commands::power_action,
            commands::open_winx_item,
            commands::get_app_window_previews,
            commands::focus_app_window,
            commands::close_app_window,
            commands::set_win_key_search,
            commands::winkey_ack,
            commands::check_for_update,
            commands::update_available,
            commands::keyboard_layouts,
            commands::set_keyboard_layout,
            commands::get_providers,
            commands::refresh_provider,
            commands::set_secret,
            commands::get_secret_names,
            commands::geocode_city,
            commands::search_mawaqit_mosques,
            commands::fetch_mawaqit_timings,
            commands::notify_native,
            commands::add_local_event,
            commands::delete_local_event,
            commands::get_layout,
            commands::save_layout,
            commands::get_note,
            commands::save_note,
            commands::list_todos,
            commands::add_todo,
            commands::set_todo_done,
            commands::delete_todo,
            commands::clear_done_todos,
            commands::clipboard_list,
            commands::clipboard_paste,
            commands::clipboard_pin,
            commands::clipboard_delete,
            commands::clipboard_clear,
            commands::media_seek,
            commands::system_details,
            commands::clear_ram,
            commands::mic_state,
            commands::mic_set_mute,
            commands::top_processes,
            commands::recent_files,
            commands::open_recent,
            commands::sun_times,
            commands::usb_drives,
            commands::usb_eject,
            commands::media_frame_save,
            commands::media_frame_delete,
            commands::wifi_networks,
            commands::wifi_connect,
            commands::wifi_disconnect,
            commands::bluetooth_devices,
            commands::bluetooth_pair,
            commands::bluetooth_nearby,
            commands::virtual_desktops,
            commands::switch_desktop,
            commands::app_window_command,
            commands::set_live_thumbnails,
            commands::hung_apps,
            commands::end_hung_app,
            commands::end_app_task,
            commands::bug_report_snapshot,
            commands::open_bug_report,
            commands::save_bug_report,
            commands::report_client_error,
            commands::report_action,
            commands::launch_app_admin,
            commands::uninstall_app,
            commands::app_recent_files,
            commands::browser_profiles,
            commands::launch_browser_profile,
            commands::shelf_list,
            commands::shelf_add,
            commands::shelf_remove,
            commands::shelf_open,
            commands::shelf_copy,
            commands::export_recipe,
            commands::search_hotkey_status,
            commands::lock_hotkey_status,
            commands::launch_new_window,
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                // Picker / settings are created on demand and simply close (their webview is
                // destroyed with them). Closing the dock or toast overlay (Alt+F4, `taskkill`)
                // quits, restoring the taskbar first.
                if window.label() != link::app::SCREEN_WINDOW && window_manager::modal_spec(window.label(), Lang::Fr).is_none() {
                    api.prevent_close();
                    restore_and_quit(window.app_handle(), &format!("close requested on the {} window (Alt+F4 / WM_CLOSE / taskkill)", window.label()));
                }
            }
            // Settings refracts the desktop behind it: the capture follows the window.
            WindowEvent::Moved(_) | WindowEvent::Resized(_) if window.label() == "settings" => window_manager::track_panel(window),
            #[cfg(target_os = "linux")]
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => window_manager::on_overlay_configured(window),
            // The phone is told, and stops sharing.
            WindowEvent::Destroyed if window.label() == link::app::SCREEN_WINDOW => link::app::stop_screens(),
            WindowEvent::Destroyed if window.label() == "toast" => window_manager::on_toast_destroyed(window.app_handle()),
            WindowEvent::Destroyed => {
                if window_manager::modal_spec(window.label(), Lang::Fr).is_some() {
                    window_manager::on_modal_destroyed(window.label());
                }
            }
            _ => {}
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = handle.state::<AppState>().settings.read().clone();

            // The taskbar mode is applied by the dock page's first `overlay_ready`, never before: a dock that never came up
            // (broken WebView2, GPU) left the PC with neither taskbar nor Start, again after every reboot (autostart).
            // A Zima killed before its guardian ran may have left its reserved bands behind.
            win32::appbar::repair_from_persisted();
            win32::sentinel::set_search_hotkey(settings.search_hotkey);
            #[cfg(windows)]
            {
                volume_popup::start(handle.clone());
                win32::sentinel::set_volume_keys(settings.volume_popup);
                win32::sentinel::set_lock_hotkey(settings.cover_lock);
            }

            window_manager::layout_windows(&handle);
            // The toast window is created by the first toast (`window_manager::push_toast`).
            if let Some(window) = handle.get_webview_window("dock") {
                // Shown by `overlay_ready` once the webview painted.
                window_manager::prepare_overlay(&window);
            }
            // Fallback: never leave the user without a dock if the frontend fails to report. The taskbar stays as it is then.
            let ready_handle = handle.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(30));
                if !window_manager::dock_reported() {
                    win32::exit_log("the dock page did not come up within 30 s: reloading it; the taskbar waits for it");
                    // A webview started at sign-in can sit idle until something wakes it (it came up on the first
                    // click): load the page again. Its report, or its first drawn bar, then hides the taskbar.
                    if let Some(dock) = ready_handle.get_webview_window("dock") {
                        let _ = dock.reload();
                    }
                }
                let h = ready_handle.clone();
                let _ = ready_handle.run_on_main_thread(move || window_manager::mark_overlay_ready(&h, "dock"));
            });

            let sentinel_handle = handle.clone();
            sentinel::start(Box::new(move |event| match event {
                SentinelEvent::EmergencyRestore => {
                    diagnostics::action("hotkey", "Ctrl+Alt+Shift+R: taskbar restored");
                    emergency_restore(&sentinel_handle)
                }
                SentinelEvent::SessionEnding => {
                    win32::exit_log("session ending (logoff / shutdown)");
                    taskbar::restore();
                }
                SentinelEvent::CloseRequested => restore_and_quit(&sentinel_handle, "WM_CLOSE on the sentinel (graceful taskkill)"),
                SentinelEvent::TaskbarRecreated => {
                    diagnostics::action("system", "Explorer restarted (taskbar recreated)");
                    taskbar::reapply();
                    win32::appbar::explorer_restarted();
                }
                SentinelEvent::BugReportHotkey => {
                    let h = sentinel_handle.clone();
                    std::thread::spawn(move || diagnostics::open_report(&h, "hotkey"));
                }
                SentinelEvent::SearchHotkey => {
                    diagnostics::action("hotkey", "search hotkey");
                    let h = sentinel_handle.clone();
                    std::thread::spawn(move || window_manager::summon_search(&h));
                }
                #[cfg(windows)]
                SentinelEvent::LockHotkey => {
                    diagnostics::action("hotkey", "lock screen");
                    let h = sentinel_handle.clone();
                    std::thread::spawn(move || {
                        if let Err(err) = cover::lock(&h) {
                            win32::exit_log(&format!("lock screen: Ctrl+Alt+L did not lock: {err}"));
                        }
                    });
                }
                SentinelEvent::DevicesChanged => {
                    let _ = window_manager::emit_to_docks(&sentinel_handle, "usb:changed", ());
                }
                SentinelEvent::BrightnessChanged(percent) => {
                    let _ = sentinel_handle.emit("brightness:changed", percent);
                }
                SentinelEvent::ForegroundChanged(hwnd) => {
                    // Alt+Tab / Win key out of a fullscreen game: re-evaluate the dock right now.
                    window_manager::notify_foreground_changed();
                    let _ = window_manager::emit_to_docks(&sentinel_handle, "apps:foreground", hwnd as i64);
                }
            }));

            win32::genie::set_style(&settings.window_animation_style, &settings.window_animation_speed);
            win32::genie::set_title_bar_hook(settings.macos_window_animation);
            #[cfg(any(windows, target_os = "linux"))]
            win32::aside::attach(handle.clone());
            #[cfg(any(windows, target_os = "linux"))]
            win32::aside::set_enabled(settings.desk_reveal);
            win32::os::set_eco_setting(settings.eco_mode);
            window_manager::start_hit_testing();
            page_watchdog::start(handle.clone());
            updater::start_auto_check(handle.clone());
            window_manager::start_fullscreen_watch(handle.clone());
            graphics::start(handle.clone());
            // `ZIMA_PROBE_DOCK` (the Windows smoke test, below) needs the dock in its screenshots: snapshot mode, not saved.
            let probe_dock = cfg!(debug_assertions) && std::env::var_os("ZIMA_PROBE_DOCK").is_some();
            graphics::configure(&handle, settings.uses_glass_capture(), settings.capture_visible || probe_dock, settings.glass_all_monitors);
            win32::memory::start();
            win32::media_smtc::start(handle.clone());
            win32::audio::start(handle.clone());
            if let Some(pins) = handle.state::<AppState>().db.kv_get("pinned_apps").and_then(|j| serde_json::from_str(&j).ok()) {
                win32::apps_enum::set_pins(pins);
            }
            let snapshot = handle
                .state::<AppState>()
                .db
                .kv_get("app_index")
                .and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default();
            let index_handle = handle.clone();
            win32::app_search::start(snapshot, move |hits| {
                if let Ok(json) = serde_json::to_string(hits) {
                    let _ = index_handle.state::<AppState>().db.kv_set("app_index", &json);
                }
                let _ = index_handle.emit("apps-index-updated", hits.len());
            });
            win32::screen_time::start(handle.clone());
            #[cfg(windows)]
            cover::start_idle_watch(handle.clone());
            win32::telemetry::start(handle.clone());
            providers::api_poller::start(handle.clone());
            link::app::start(&handle);
            // Development builds: `ZIMA_PROBE_LOCK=1` shows the lock screen 20 s after the start, for the smoke test.
            #[cfg(all(debug_assertions, windows))]
            if std::env::var_os("ZIMA_PROBE_LOCK").is_some() {
                let probe = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    let _ = cover::lock(&probe);
                });
            }
            // Development builds: `ZIMA_OPEN=settings:devices` opens a window (and tab) at launch, for screenshots.
            #[cfg(debug_assertions)]
            if let Ok(spec) = std::env::var("ZIMA_OPEN") {
                let (label, tab) = spec.split_once(':').map_or((spec.as_str(), None), |(l, t)| (l, Some(t)));
                let _ = window_manager::open_modal(&handle, label, tab);
            }
            // Development builds: `ZIMA_PROBE_EDGES=1` puts the dock on each edge in turn (not saved), prints the window
            // frame the OS really gave it (`PROBE edge x y w h | monitor x y w h`) and quits. CI runs it on macOS / Linux.
            #[cfg(debug_assertions)]
            if std::env::var_os("ZIMA_PROBE_EDGES").is_some() {
                let probe = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(10));
                    for edge in ["bottom", "left", "top", "right"] {
                        let h = probe.clone();
                        let _ = probe.run_on_main_thread(move || {
                            h.state::<AppState>().settings.write().position = edge.to_string();
                            window_manager::relayout_and_broadcast(&h);
                        });
                        std::thread::sleep(std::time::Duration::from_secs(3));
                        let Some(dock) = probe.get_webview_window("dock") else {
                            eprintln!("PROBE {edge}: no dock window");
                            continue;
                        };
                        match (dock.outer_position(), dock.outer_size(), dock.current_monitor()) {
                            (Ok(p), Ok(sz), Ok(Some(m))) => println!(
                                "PROBE {edge} {} {} {} {} | monitor {} {} {} {}",
                                p.x, p.y, sz.width, sz.height, m.position().x, m.position().y, m.size().width, m.size().height
                            ),
                            other => eprintln!("PROBE {edge}: frame not readable ({:?})", (other.0.is_ok(), other.1.is_ok(), other.2.map(|m| m.is_some()))),
                        }
                    }
                    probe.exit(0);
                });
            }
            // Development builds: `ZIMA_PROBE_DOCK=<folder>` writes the diagnostics snapshot (windows, their region,
            // the dock's interactive rects, layout) there at 20, 45 and 90 s, then quits. CI's Windows smoke test
            // screenshots the screen at the same moments, so a cut, black or empty dock shows up before a release.
            #[cfg(debug_assertions)]
            if let Some(dir) = std::env::var_os("ZIMA_PROBE_DOCK") {
                let probe = handle.clone();
                std::thread::spawn(move || {
                    let dir = std::path::PathBuf::from(dir);
                    let _ = std::fs::create_dir_all(&dir);
                    // `ZIMA_PROBE_AT=600,1200,...` (seconds) for the long nightly run; 20, 45 and 90 s by default.
                    let mut times: Vec<u64> = std::env::var("ZIMA_PROBE_AT")
                        .ok()
                        .map(|v| v.split(',').filter_map(|t| t.trim().parse().ok()).collect())
                        .unwrap_or_default();
                    if times.is_empty() {
                        times = vec![20, 45, 90];
                    }
                    times.sort_unstable();
                    let mut waited = 0;
                    for at in times {
                        std::thread::sleep(std::time::Duration::from_secs(at - waited));
                        waited = at;
                        let snapshot = diagnostics::capture(&probe, "probe");
                        let text = serde_json::to_string_pretty(&snapshot).unwrap_or_default();
                        let _ = std::fs::write(dir.join(format!("diag-{at}s.json")), text);
                    }
                    probe.exit(0);
                });
            }
            build_tray(&handle, Lang::parse(&settings.language))?;
            app_icon::apply(&handle);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("build zima");

    app.run(|_app, event| {
        if let RunEvent::ExitRequested { .. } | RunEvent::Exit = event {
            #[cfg(windows)]
            win32::aside::set_enabled(false); // the windows that are aside come back first
            if matches!(event, RunEvent::Exit) {
                win32::exit_log("run loop exit");
                // Global hooks go before the process: each is removed on the thread that set it.
                win32::genie::set_title_bar_hook(false);
                win32::win_key::set_enabled(_app, None);
                sentinel::stop();
            }
            taskbar::restore_for_exit();
            win32::arm_exit_watchdog();
        }
    });

    taskbar::restore();
    runtime.shutdown_background();
    drop(instance_guard);
}
