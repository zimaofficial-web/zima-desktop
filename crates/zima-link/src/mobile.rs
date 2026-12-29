//! Zima Link for the phone apps (Android, iOS): plain functions taking and returning strings (JSON), so the
//! native layers (JNI on Android, C on iOS) stay thin and this part can be tested on a computer. The phones find
//! devices with the system's own Bonjour / NsdManager and report them with `nearby_found` / `nearby_lost`.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use once_cell::sync::OnceCell;
use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};
use crate::core::{Link, Nearby};
use crate::mobile_store::FileStore;
use crate::screen::ScreenSender;

static LINK: OnceCell<Arc<Link>> = OnceCell::new();
static START_ERROR: Mutex<Option<String>> = Mutex::new(None);
static EVENTS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static EVENT_READY: Condvar = Condvar::new();
static INBOX: Mutex<String> = Mutex::new(String::new());
/// The screen this phone is showing on a computer, while it does.
static SCREEN: Mutex<Option<ScreenSender>> = Mutex::new(None);
const MAX_QUEUED: usize = 200;

fn push_event(event: String) {
    let mut q = EVENTS.lock();
    if q.len() >= MAX_QUEUED {
        q.pop_front();
    }
    q.push_back(event);
    EVENT_READY.notify_all();
}

fn link() -> Result<Arc<Link>, String> {
    LINK.get().cloned().ok_or_else(|| START_ERROR.lock().clone().unwrap_or_else(|| "Zima Link is starting".into()))
}

fn answer(result: Result<Value, String>) -> String {
    match result {
        Ok(Value::Object(mut map)) => {
            map.insert("ok".into(), true.into());
            Value::Object(map).to_string()
        }
        Ok(value) => json!({ "ok": true, "value": value }).to_string(),
        Err(error) => json!({ "ok": false, "error": error }).to_string(),
    }
}

/// Opens this phone's identity and trust list (created on first start, kept for life) and starts listening.
/// Returns the listening port, which the app announces with NsdManager.
pub fn start(data_dir: &str, name: &str, kind: &str, inbox: &str) -> String {
    *INBOX.lock() = inbox.to_string();
    if let Some(l) = LINK.get() {
        return answer(Ok(json!({ "port": l.port() })));
    }
    let result = FileStore::open(PathBuf::from(data_dir))
        .and_then(|store| Link::open(Arc::new(store), name.to_string(), kind.to_string(), PathBuf::from(inbox), |e| push_event(serde_json::to_string(&e).unwrap_or_default())))
        .and_then(|link| {
            let port = link.listen_everywhere().map_err(|e| e.to_string())?;
            let _ = LINK.set(link);
            Ok(json!({ "port": port }))
        });
    if let Err(e) = &result {
        *START_ERROR.lock() = Some(e.clone());
    }
    answer(result)
}

pub fn overview() -> String {
    let inbox = INBOX.lock().clone();
    match link() {
        Ok(l) => json!({ "ready": true, "me": l.me(), "port": l.port(), "code": l.current_code(), "devices": l.devices(), "nearby": l.nearby(), "inbox": inbox }),
        Err(e) => json!({ "ready": false, "error": e, "devices": [], "nearby": [], "inbox": inbox }),
    }
    .to_string()
}

pub fn show_code() -> String {
    answer(link().map(|l| json!({ "code": l.show_code() })))
}

pub fn hide_code() -> String {
    answer(link().map(|l| {
        l.hide_code();
        json!({})
    }))
}

pub fn pair(target: &str, code: &str) -> String {
    answer(link().and_then(|l| l.pair(target.trim(), code.trim())).map(|d| json!({ "device": d })))
}

pub fn remove(id: &str) -> String {
    answer(link().and_then(|l| l.remove(id)).map(|_| json!({})))
}

pub fn send_text(id: &str, text: &str) -> String {
    answer(link().and_then(|l| l.send_clipboard(id, text)).map(|_| json!({})))
}

/// Makes a paired device ring to find it (`stop`: stop ringing).
pub fn ring(id: &str, stop: bool) -> String {
    answer(link().and_then(|l| l.ring(id, stop)).map(|_| json!({})))
}

/// Starts showing this phone's screen on a paired computer. Call only after its owner agreed.
pub fn screen_start(id: &str) -> String {
    answer(link().and_then(|l| l.share_screen(id)).map(|s| {
        *SCREEN.lock() = Some(s);
        json!({})
    }))
}

/// Sends one picture (JPEG) and waits until the computer has it; an empty one only says the phone is still there.
/// False: the computer stopped watching or the connection is gone, so stop capturing.
pub fn screen_frame(jpeg: &[u8]) -> bool {
    let mut screen = SCREEN.lock();
    let going_on = screen.as_mut().is_some_and(|s| s.send(jpeg).unwrap_or(false));
    if !going_on {
        *screen = None;
    }
    going_on
}

/// Its owner lets the computer that sees this screen control the phone (or no longer).
pub fn screen_control(on: bool) {
    if let Some(s) = SCREEN.lock().as_mut() {
        s.set_control(on);
    }
}

pub fn screen_stop() {
    if let Some(s) = SCREEN.lock().take() {
        s.end();
    }
}

/// What this phone reports when a paired computer asks: `{"battery":81,"charging":true}`.
pub fn set_status(status_json: &str) -> String {
    let status: Value = match serde_json::from_str(status_json) {
        Ok(v) => v,
        Err(e) => return answer(Err(e.to_string())),
    };
    answer(link().map(|l| l.set_status(status)).map(|_| json!({})))
}

/// `paths_json`: a JSON array of file paths (the app copies shared content into its cache first).
pub fn send_files(id: &str, paths_json: &str) -> String {
    let paths: Vec<PathBuf> = match serde_json::from_str::<Vec<String>>(paths_json) {
        Ok(p) => p.into_iter().map(PathBuf::from).collect(),
        Err(e) => return answer(Err(e.to_string())),
    };
    answer(link().and_then(|l| l.send_files(id, &paths)).map(|_| json!({})))
}

/// NsdManager resolved a Zima device. `addresses`: "ip:port" entries.
pub fn nearby_found(id: &str, name: &str, kind: &str, addresses: &[String]) {
    let Ok(l) = link() else { return };
    let addrs: Vec<SocketAddr> = addresses.iter().filter_map(|a| a.parse().ok()).collect();
    if id.is_empty() || addrs.is_empty() {
        return;
    }
    let paired = l.devices().iter().any(|d| d.id == id);
    l.set_nearby(Nearby { id: id.into(), name: name.into(), kind: kind.into(), addresses: addresses.to_vec(), paired }, addrs);
}

pub fn nearby_lost(id: &str) {
    if let Ok(l) = link() {
        l.remove_nearby(id);
    }
}

/// The next Link event (JSON), waiting up to `timeout_ms`; None when nothing happened.
pub fn next_event(timeout_ms: u64) -> Option<String> {
    let mut q = EVENTS.lock();
    if q.is_empty() {
        EVENT_READY.wait_for(&mut q, Duration::from_millis(timeout_ms));
    }
    q.pop_front()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use crate::core::Store;

    /// A desktop-like peer, in memory.
    #[derive(Default)]
    struct Mem(Mutex<HashMap<String, String>>);
    impl Store for Mem {
        fn get(&self, k: &str) -> Option<String> {
            self.0.lock().get(k).cloned()
        }
        fn set(&self, k: &str, v: &str) {
            self.0.lock().insert(k.into(), v.into());
        }
        fn protect(&self, p: &[u8]) -> Result<Vec<u8>, String> {
            Ok(p.to_vec())
        }
        fn unprotect(&self, s: &[u8]) -> Result<Vec<u8>, String> {
            Ok(s.to_vec())
        }
    }

    fn wait_event(kind: &str) -> Value {
        for _ in 0..100 {
            if let Some(e) = next_event(100) {
                let v: Value = serde_json::from_str(&e).unwrap();
                if v["type"] == kind {
                    return v;
                }
            }
        }
        panic!("no {kind} event");
    }

    #[test]
    fn the_phone_pairs_with_a_computer_and_both_send() {
        let dir = std::env::temp_dir().join(format!("zima-mobile-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let started: Value = serde_json::from_str(&start(dir.join("data").to_str().unwrap(), "Phone", "android", dir.join("inbox").to_str().unwrap())).unwrap();
        assert_eq!(started["ok"], true);
        let phone_port = started["port"].as_u64().unwrap() as u16;

        let pc_events = Arc::new(Mutex::new(Vec::new()));
        let sink = pc_events.clone();
        let pc = Link::open(Arc::new(Mem::default()), "PC".into(), "windows".into(), dir.join("pc-inbox"), move |e| sink.lock().push(serde_json::to_value(&e).unwrap())).unwrap();
        let pc_port = pc.listen(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();

        // The computer shows a code; the phone finds it (as NsdManager would report) and types the code.
        let code = pc.show_code();
        nearby_found(&pc.me().id, "PC", "windows", &[format!("127.0.0.1:{pc_port}")]);
        let paired: Value = serde_json::from_str(&pair(&pc.me().id, &code)).unwrap();
        assert_eq!(paired["ok"], true, "{paired}");
        let ov: Value = serde_json::from_str(&overview()).unwrap();
        assert_eq!(ov["devices"][0]["kind"], "windows");

        // Phone -> computer: text and a file.
        assert_eq!(serde_json::from_str::<Value>(&send_text(&pc.me().id, "from the phone")).unwrap()["ok"], true);
        let file = dir.join("photo.jpg");
        std::fs::write(&file, vec![7u8; 200_000]).unwrap();
        let sent = send_files(&pc.me().id, &serde_json::to_string(&[file.to_str().unwrap()]).unwrap());
        assert_eq!(serde_json::from_str::<Value>(&sent).unwrap()["ok"], true, "{sent}");
        for _ in 0..50 {
            if pc_events.lock().iter().any(|e| e["type"] == "fileReceived") {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(pc_events.lock().iter().any(|e| e["type"] == "clipboardReceived" && e["text"] == "from the phone"));
        assert_eq!(std::fs::read(dir.join("pc-inbox/photo.jpg")).unwrap().len(), 200_000);

        // Computer -> phone, after the computer learns the phone's address from the pairing.
        let phone_id = ov["me"]["id"].as_str().unwrap().to_string();
        pc.set_nearby(Nearby { id: phone_id.clone(), name: "Phone".into(), kind: "android".into(), addresses: vec![], paired: true }, vec![SocketAddr::from(([127, 0, 0, 1], phone_port))]);
        pc.send_clipboard(&phone_id, "from the PC").unwrap();
        assert_eq!(wait_event("clipboardReceived")["text"], "from the PC");

        // The computer asks to see the phone's screen; the phone shows it.
        pc.ask_screen(&phone_id).unwrap();
        assert_eq!(wait_event("screenAsked")["from"], pc.me().id);
        assert!(!screen_frame(&[0xff, 0xd8, 1]), "nothing is sent before sharing starts");
        let shared: Value = serde_json::from_str(&screen_start(&pc.me().id)).unwrap();
        assert_eq!(shared["ok"], true, "{shared}");
        assert!(screen_frame(&[0xff, 0xd8, 1]));
        assert_eq!(pc.screen(&phone_id).unwrap().next(0, Duration::from_secs(2)).unwrap().unwrap().1[2], 1);
        // Watching is not controlling: only after the phone's owner allows it does anything reach the phone.
        let tap = json!({ "do": "stroke", "path": [[0.5, 0.5]], "ms": 40 });
        assert!(pc.send_input(&phone_id, tap.clone()).is_err());
        pc.ask_control(&phone_id).unwrap();
        assert_eq!(wait_event("controlAsked")["from"], pc.me().id);
        assert!(pc.send_input(&phone_id, tap.clone()).is_err(), "asking is not enough");
        screen_control(true);
        assert!(screen_frame(&[]), "a sign of life tells it");
        for n in 0..20 {
            pc.send_input(&phone_id, json!({ "do": "text", "text": n.to_string() })).unwrap();
        }
        for n in 0..20 {
            let e = wait_event("input");
            assert_eq!((e["from"].as_str(), e["input"]["text"].as_str()), (Some(pc.me().id.as_str()), Some(n.to_string().as_str())), "in order");
        }
        screen_control(false);
        assert!(screen_frame(&[]));
        assert!(pc.send_input(&phone_id, tap.clone()).is_err(), "taken back");
        screen_control(true);
        assert!(screen_frame(&[]));
        screen_stop();
        assert!(!screen_frame(&[0xff, 0xd8, 2]));
        for _ in 0..50 {
            if pc.screen(&phone_id).is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(pc.send_input(&phone_id, tap).is_err(), "nothing is shared any more");
        // A Mac has no second loopback address to play the router's part.
        if cfg!(target_os = "macos") {
            return;
        }
        // The computer moved to the phone's hotspot: its old address is dead, the phone is the router.
        let kept = pc.devices().into_iter().find(|d| d.id == phone_id).unwrap();
        assert_eq!(kept.last_address.unwrap(), format!("127.0.0.1:{phone_port}"));
        pc.remove_nearby(&phone_id);
        pc.set_routers(|| vec!["127.0.0.2".parse().unwrap()]);
        assert!(pc.greet_router());
        pc.send_clipboard(&phone_id, "over the hotspot").unwrap();
        assert_eq!(wait_event("clipboardReceived")["text"], "over the hotspot");
        let moved = pc.devices().into_iter().find(|d| d.id == phone_id).unwrap();
        assert_eq!(moved.last_address.unwrap(), format!("127.0.0.2:{phone_port}"), "reached at the router");
    }
}
