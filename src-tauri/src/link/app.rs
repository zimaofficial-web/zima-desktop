//! Zima Link inside the app: its state lives in Zima's database (private key sealed by the system), it listens
//! on every network interface, announces itself with mDNS, and tells the windows about changes ("link:event").

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use super::core::{Event, Link, Me, Nearby, Store, TrustedDevice};
use super::discovery::{self, Discovery};
use crate::AppState;
use crate::i18n::{Lang, Text, tr};

static LINK: OnceCell<Arc<Link>> = OnceCell::new();
static START_ERROR: Mutex<Option<String>> = Mutex::new(None);
static DISCOVERY: Mutex<Option<Discovery>> = Mutex::new(None);
/// Linux (X11/Wayland) clipboards belong to a live owner: the received text stays pasteable while this lives.
static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

struct DbStore(AppHandle);

impl Store for DbStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.state::<AppState>().db.kv_get(key)
    }
    fn set(&self, key: &str, value: &str) {
        let _ = self.0.state::<AppState>().db.kv_set(key, value);
    }
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        crate::win32::dpapi::protect(plain)
    }
    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        crate::win32::dpapi::unprotect(sealed)
    }
}

/// The name other devices see: the computer's own name, as the system shows it.
fn device_name() -> String {
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    #[cfg(target_os = "macos")]
    let name = std::process::Command::new("scutil").args(["--get", "ComputerName"]).output().ok().and_then(|o| String::from_utf8(o.stdout).ok());
    #[cfg(all(unix, not(target_os = "macos")))]
    let name = std::fs::read_to_string("/etc/hostname").ok().or_else(|| std::env::var("HOSTNAME").ok());
    name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Zima".into())
}

fn inbox() -> PathBuf {
    crate::diagnostics::dirs_downloads().unwrap_or_else(crate::storage::db::data_dir).join("Zima")
}

fn toast(app: &AppHandle, id: String, title: String, subtitle: String) {
    crate::win32::window_manager::push_toast(app, serde_json::json!({ "id": id, "kind": "system", "title": title, "subtitle": subtitle }));
}

fn say(app: &AppHandle, text: Text, name: &str) -> String {
    let lang = Lang::parse(&app.state::<AppState>().settings.read().language);
    tr(lang, text).replace("{name}", name)
}

fn on_event(app: &AppHandle, event: Event) {
    match &event {
        Event::ClipboardReceived { from, text } => {
            let mut clip = CLIPBOARD.lock();
            if clip.is_none() {
                *clip = arboard::Clipboard::new().ok();
            }
            if let Some(c) = clip.as_mut() {
                let _ = c.set_text(text.clone());
            }
            let name = device_label(from);
            toast(app, format!("link-clip-{from}"), say(app, Text::LinkClipboardFrom, &name), text.chars().take(80).collect());
        }
        Event::FileReceived { from, name, .. } => toast(app, format!("link-file-{from}-{name}"), say(app, Text::LinkFileFrom, &device_label(from)), name.clone()),
        Event::Ring { from, stop: false } => toast(app, format!("link-ring-{from}"), say(app, Text::LinkRing, &device_label(from)), "Zima Link".into()),
        Event::ScreenStarted { .. } => {
            let handle = app.clone();
            // Windows are created on the main thread only.
            let _ = app.run_on_main_thread(move || open_screen_window(&handle));
        }
        Event::Paired { device } => toast(app, format!("link-paired-{}", device.id), say(app, Text::LinkPaired, &device.name), "Zima Link".into()),
        _ => {}
    }
    let _ = app.emit("link:event", &event);
}

fn device_label(id: &str) -> String {
    LINK.get().and_then(|l| l.devices().into_iter().find(|d| d.id == id)).map(|d| d.name).unwrap_or_else(|| id.to_string())
}

/// Starts Link once at launch. A failure (no network, sealed key unreadable) is kept for Settings to show;
/// the rest of Zima runs normally.
pub fn start(app: &AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || {
        let events = handle.clone();
        let result = Link::open(Arc::new(DbStore(handle.clone())), device_name(), std::env::consts::OS.to_string(), inbox(), move |e| on_event(&events, e))
            .and_then(|link| {
                link.set_routers(crate::win32::os::routers);
                link.listen_everywhere().map_err(|e| e.to_string())?;
                Ok(link)
            });
        match result {
            Ok(link) => {
                match discovery::start(&link) {
                    Ok(d) => *DISCOVERY.lock() = Some(d),
                    Err(e) => super::log(&format!("mDNS off: {e}")),
                }
                watch_routers(Arc::downgrade(&link));
                let _ = LINK.set(link);
                let _ = handle.emit("link:event", Event::DevicesChanged);
            }
            Err(e) => {
                super::log(&format!("Link could not start: {e}"));
                *START_ERROR.lock() = Some(e);
            }
        }
    });
}

/// On another network (a phone's hotspot, a USB cable) the paired phones are greeted once at its router.
fn watch_routers(link: std::sync::Weak<Link>) {
    let _ = std::thread::Builder::new().name("zima-link-routers".into()).spawn(move || {
        let mut known = Vec::new();
        while let Some(link) = link.upgrade() {
            let now = crate::win32::os::routers();
            if now != known {
                known = now;
                if !known.is_empty() {
                    link.greet_router();
                }
            }
            drop(link);
            std::thread::sleep(std::time::Duration::from_secs(15));
        }
    });
}

fn link() -> Result<Arc<Link>, String> {
    LINK.get().cloned().ok_or_else(|| START_ERROR.lock().clone().unwrap_or_else(|| "Zima Link is starting".into()))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce(Arc<Link>) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let link = link()?;
    tauri::async_runtime::spawn_blocking(move || f(link)).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    ready: bool,
    error: Option<String>,
    me: Option<Me>,
    port: u16,
    code: Option<String>,
    devices: Vec<TrustedDevice>,
    nearby: Vec<Nearby>,
    inbox: String,
    /// "ip:port" another device can type when it cannot see this one.
    address: Option<String>,
}

/// The address this computer uses on its local network (a UDP "connect" picks the route; nothing is sent).
fn local_ip() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
}

#[tauri::command]
pub fn link_overview() -> Overview {
    let inbox = inbox().to_string_lossy().into_owned();
    match link() {
        Ok(l) => Overview { ready: true, error: None, me: Some(l.me()), port: l.port(), code: l.current_code(), devices: l.devices(), nearby: l.nearby(), inbox, address: local_ip().map(|ip| SocketAddr::new(ip, l.port()).to_string()) },
        Err(e) => Overview { ready: false, error: Some(e), me: None, port: 0, code: None, devices: vec![], nearby: vec![], inbox, address: None },
    }
}

#[tauri::command]
pub fn link_show_code() -> Result<String, String> {
    Ok(link()?.show_code())
}

#[tauri::command]
pub fn link_hide_code() -> Result<(), String> {
    link()?.hide_code();
    Ok(())
}

/// `target` is a nearby device id, or "address:port" typed by hand when mDNS is blocked.
#[tauri::command]
pub async fn link_pair(target: String, code: String) -> Result<TrustedDevice, String> {
    blocking(move |l| l.pair(target.trim(), code.trim())).await
}

#[tauri::command]
pub async fn link_remove(id: String) -> Result<(), String> {
    blocking(move |l| l.remove(&id)).await
}

#[tauri::command]
pub async fn link_send_files(id: String, paths: Vec<String>) -> Result<(), String> {
    blocking(move |l| l.send_files(&id, &paths.into_iter().map(PathBuf::from).collect::<Vec<_>>())).await
}

/// Sends what is on this computer's clipboard now (text).
#[tauri::command]
pub async fn link_send_clipboard(id: String) -> Result<(), String> {
    blocking(move |l| {
        let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).map_err(|_| "The clipboard holds no text".to_string())?;
        l.send_clipboard(&id, &text)
    })
    .await
}

/// Rings a paired phone so it can be found (`stop`: it was found).
#[tauri::command]
pub async fn link_ring(id: String, stop: bool) -> Result<(), String> {
    blocking(move |l| l.ring(&id, stop)).await
}

/// A paired phone's battery: `{ "battery": 81, "charging": true }`, `{}` before it has reported one.
#[tauri::command]
pub async fn link_status(id: String) -> Result<serde_json::Value, String> {
    blocking(move |l| l.status(&id)).await
}

/// The window showing a phone's screen. It exists only while a phone shares.
pub const SCREEN_WINDOW: &str = "screen";

fn open_screen_window(app: &AppHandle) {
    // Settings, where it is asked for, is always on top and would cover it. It saves as you go: nothing is lost.
    let _ = crate::win32::window_manager::close_modal(app, "settings");
    if let Some(w) = app.get_webview_window(SCREEN_WINDOW) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    // Shaped like a phone, and never taller than the screen (scaled laptops have few logical pixels).
    let height = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| f64::from(m.size().height) / m.scale_factor() * 0.82)
        .unwrap_or(760.0)
        .clamp(420.0, 900.0);
    let mut builder = WebviewWindowBuilder::new(app, SCREEN_WINDOW, WebviewUrl::App("index.html?window=screen".into()))
        .title("Zima Link")
        .inner_size((height * 0.48).round(), height.round())
        .min_inner_size(220.0, 220.0)
        .center();
    if let Some(args) = crate::win32::window_manager::shared_browser_args(app) {
        builder = builder.additional_browser_args(&args);
    }
    match builder.build() {
        Ok(w) => crate::app_icon::apply_to(&w),
        Err(e) => {
            super::log(&format!("no window for the phone's screen: {e}"));
            stop_screens();
        }
    }
}

/// Nobody is watching any more: every phone sharing its screen here is told to stop.
pub fn stop_screens() {
    if let Some(link) = LINK.get() {
        for id in link.screens() {
            link.stop_screen(&id);
        }
    }
}

/// Asks a paired phone to show its screen here; its owner answers on the phone.
#[tauri::command]
pub async fn link_ask_screen(id: String) -> Result<(), String> {
    blocking(move |l| l.ask_screen(&id)).await
}

/// Asks the phone that shows its screen here to be controlled too; its owner answers on the phone.
#[tauri::command]
pub async fn link_ask_control(id: String) -> Result<(), String> {
    blocking(move |l| l.ask_control(&id)).await
}

/// One tap, swipe, key or piece of text for that phone.
#[tauri::command]
pub async fn link_input(window: tauri::WebviewWindow, id: String, input: serde_json::Value) -> Result<(), String> {
    if window.label() != SCREEN_WINDOW || input.to_string().len() > 32 << 10 {
        return Err("refused".into());
    }
    blocking(move |l| l.send_input(&id, input)).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedScreen {
    id: String,
    name: String,
    /// The phone's Zima is recent enough to be controlled.
    can_control: bool,
}

fn can_control(id: &str) -> bool {
    LINK.get().is_some_and(|l| l.devices().iter().any(|d| d.id == id && d.features.iter().any(|f| f == "screen-control")))
}

/// The phones showing their screen here now.
#[tauri::command]
pub fn link_screens() -> Vec<SharedScreen> {
    LINK.get().map(|l| l.screens()).unwrap_or_default().into_iter().map(|id| SharedScreen { name: device_label(&id), can_control: can_control(&id), id }).collect()
}

/// The newest picture of a phone's screen after picture `after`, waiting up to a second for one: its number
/// (8 bytes, little-endian), 1 while the phone may be controlled from here (1 byte), then the JPEG, when there is a new
/// one. An error once sharing has ended.
#[tauri::command]
pub async fn link_screen_frame(id: String, after: u64) -> Result<tauri::ipc::Response, String> {
    let bytes = blocking(move |l| {
        let screen = l.screen(&id).ok_or("ended")?;
        match screen.next(after, std::time::Duration::from_secs(1)) {
            Ok(next) => {
                let (seq, jpeg) = next.unwrap_or((after, Default::default()));
                let mut out = Vec::with_capacity(jpeg.len() + 9);
                out.extend_from_slice(&seq.to_le_bytes());
                out.push(screen.control().into());
                out.extend_from_slice(&jpeg);
                Ok(out)
            }
            Err(()) => Err("ended".into()),
        }
    })
    .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// A file that lives only for one send (screenshot, or one picked in the browser's file chooser).
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn temp_file(name: &str) -> Result<TempFile, String> {
    let dir = std::env::temp_dir().join(format!("zima-send-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // The name the phone shows: no folders, nothing the file system rejects.
    let clean: String = name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()).collect();
    let clean = clean.trim().trim_start_matches('.');
    Ok(TempFile(dir.join(if clean.is_empty() { "file" } else { clean })))
}

/// Takes a picture of the screen and sends it to a paired device.
#[tauri::command]
pub async fn link_send_screenshot(id: String) -> Result<(), String> {
    let stamp = chrono::Local::now().format("%Y-%m-%d %H.%M.%S");
    let file = temp_file(&format!("Screenshot {stamp}.png"))?;
    blocking(move |l| {
        crate::screenshot::capture(&file.0)?;
        l.send_files(&id, std::slice::from_ref(&file.0))
    })
    .await
}

/// A file picked in the page (which has its bytes, not its path): body = the bytes,
/// headers `x-zima-device` and `x-zima-name` (URI-encoded).
#[tauri::command]
pub async fn link_send_upload(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("no file data".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(|v| percent_decode(v)).unwrap_or_default();
    let (id, name) = (header("x-zima-device"), header("x-zima-name"));
    let file = temp_file(&name)?;
    std::fs::write(&file.0, bytes).map_err(|e| e.to_string())?;
    blocking(move |l| l.send_files(&id, std::slice::from_ref(&file.0))).await
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn upload_names_are_decoded() {
        assert_eq!(super::percent_decode("Photo%20%C3%A9t%C3%A9.jpg"), "Photo été.jpg");
        assert_eq!(super::percent_decode("100%"), "100%");
        assert_eq!(super::percent_decode("a%zzb"), "a%zzb");
    }
}

#[tauri::command]
pub fn link_open_inbox() -> Result<(), String> {
    let dir = inbox();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    crate::win32::apps_enum::shell_open(&dir.to_string_lossy(), None)
}
