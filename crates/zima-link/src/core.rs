//! Zima Link on this device: its lifelong identity, the trusted-device list, the listener, pairing, and
//! sending / receiving files and clipboard text. Free of Tauri so two instances can be tested together.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::screen::{Screen, ScreenSender};
use super::wire::{self, CHUNK, Mode, Msg, Session};

/// What this build can do; other devices only offer what both sides list.
pub const FEATURES: &[&str] = &["files", "clipboard", "ring", "status"];

/// `FEATURES`, and the side of screen sharing this kind of device has: a phone shares its screen, a computer shows it.
pub fn features_of(kind: &str) -> Vec<&'static str> {
    let screen: &[&str] = match kind {
        "android" => &["screen-share", "screen-control"],
        "windows" | "macos" | "linux" => &["screen-view"],
        _ => &[],
    };
    FEATURES.iter().chain(screen).copied().collect()
}
/// Where a device listens when nothing else does already. A phone whose hotspot a computer uses is that computer's
/// router: with a known port it is found there without mDNS, which hotspots often block.
pub const USUAL_PORT: u16 = 47_653;
/// A pairing code is shown this long (the pairing it makes never expires).
pub const CODE_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// Pairing attempts one shown code answers; then it goes, so nobody on the network can try them all.
pub const CODE_TRIES: u32 = 10;
const MAX_CLIPBOARD: usize = 1 << 20;

/// Where Link keeps its state: Zima's database in the app, memory in tests.
pub trait Store: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
    /// Encrypts with the system's protection (DPAPI on Windows) before the private key is stored.
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String>;
    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String>;
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub fingerprint: String,
}

/// A paired device. Nothing here has an end date: it stays until its owner removes it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrustedDevice {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Static Noise key, hex.
    pub public_key: String,
    pub fingerprint: String,
    pub version: u16,
    pub features: Vec<String>,
    pub joined_at: i64,
    pub last_seen: Option<i64>,
    pub last_address: Option<String>,
}

/// A device announcing itself on the local network.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Nearby {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub addresses: Vec<String>,
    pub paired: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    DevicesChanged,
    NearbyChanged,
    Paired { device: TrustedDevice },
    FileReceived { from: String, name: String, path: String },
    ClipboardReceived { from: String, text: String },
    /// A paired device asks this one to ring loudly so it can be found (`stop`: it was found, stop ringing).
    Ring { from: String, stop: bool },
    Removed { id: String },
    /// A paired computer would like to see this device's screen. Nothing is shared until its owner agrees.
    ScreenAsked { from: String },
    /// The computer that sees this screen would like to control this device too.
    ControlAsked { from: String },
    /// A tap, a swipe, a key or text from a computer. The app obeys only what its owner allowed.
    Input { from: String, input: Value },
    /// A paired phone started, or stopped, showing its screen here.
    ScreenStarted { from: String },
    ScreenEnded { from: String },
}

struct Identity {
    id: String,
    private: [u8; 32],
    public: [u8; 32],
}

pub fn fingerprint(public: &[u8]) -> String {
    let h = Sha256::digest(public);
    h[..6].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().chunks(2).map(|c| c.concat()).collect::<Vec<_>>().join("-")
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub struct Link {
    store: Arc<dyn Store>,
    identity: Identity,
    name: String,
    kind: String,
    devices: Mutex<Vec<TrustedDevice>>,
    nearby: Mutex<HashMap<String, (Nearby, Vec<SocketAddr>)>>,
    /// The code on show, when it appeared, and the attempts it has answered.
    pairing: Mutex<Option<(String, Instant, u32)>>,
    inbox: PathBuf,
    on_event: Box<dyn Fn(Event) + Send + Sync>,
    port: Mutex<u16>,
    /// What this device reports when asked (`status`): battery level and charging, set by the app.
    status: Mutex<Value>,
    /// The screens other devices are showing here now, by device id.
    screens: Mutex<HashMap<String, Arc<Screen>>>,
    /// What is typed and tapped for each phone under control, on its way there.
    inputs: Mutex<HashMap<String, SyncSender<Value>>>,
    /// The routers of the networks this device is on now (asked each time: networks change).
    routers: Mutex<fn() -> Vec<IpAddr>>,
}

const KEY_IDENTITY: &str = "link_identity";
const KEY_DEVICES: &str = "link_devices";

impl Link {
    /// Loads this device's identity (made once, kept for life) and its paired devices.
    pub fn open(store: Arc<dyn Store>, name: String, kind: String, inbox: PathBuf, on_event: impl Fn(Event) + Send + Sync + 'static) -> Result<Arc<Link>, String> {
        let identity = match store.get(KEY_IDENTITY).and_then(|v| serde_json::from_str::<Value>(&v).ok()) {
            Some(v) => {
                let sealed = hex::decode(v["private"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
                let private: [u8; 32] = store.unprotect(&sealed)?.try_into().map_err(|_| "bad stored key")?;
                let public: [u8; 32] = hex::decode(v["public"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?.try_into().map_err(|_| "bad stored key")?;
                Identity { id: v["id"].as_str().unwrap_or_default().to_string(), private, public }
            }
            None => {
                let (private, public) = wire::generate_keypair();
                // The id comes from the first key and never changes, even if the key is replaced one day.
                let id = hex::encode(&Sha256::digest(public)[..8]);
                let sealed = store.protect(&private)?;
                store.set(KEY_IDENTITY, &json!({ "id": id, "public": hex::encode(public), "private": hex::encode(sealed), "createdAt": now() }).to_string());
                Identity { id, private, public }
            }
        };
        let devices = store.get(KEY_DEVICES).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        Ok(Arc::new(Link {
            store,
            identity,
            name,
            kind,
            devices: Mutex::new(devices),
            nearby: Mutex::new(HashMap::new()),
            pairing: Mutex::new(None),
            inbox,
            on_event: Box::new(on_event),
            port: Mutex::new(0),
            status: Mutex::new(json!({})),
            screens: Mutex::new(HashMap::new()),
            inputs: Mutex::new(HashMap::new()),
            routers: Mutex::new(Vec::new),
        }))
    }

    pub fn me(&self) -> Me {
        Me { id: self.identity.id.clone(), name: self.name.clone(), kind: self.kind.clone(), fingerprint: fingerprint(&self.identity.public) }
    }

    pub fn port(&self) -> u16 {
        *self.port.lock()
    }

    pub fn devices(&self) -> Vec<TrustedDevice> {
        self.devices.lock().clone()
    }

    pub fn nearby(&self) -> Vec<Nearby> {
        let devices = self.devices.lock();
        self.nearby
            .lock()
            .values()
            .map(|(n, _)| Nearby { paired: devices.iter().any(|d| d.id == n.id), ..n.clone() })
            .collect()
    }

    fn save_devices(&self) {
        let json = serde_json::to_string(&*self.devices.lock()).unwrap_or_else(|_| "[]".into());
        self.store.set(KEY_DEVICES, &json);
        (self.on_event)(Event::DevicesChanged);
    }

    // ---------------------------------------------------------------------------------------------
    // Discovery results (fed by discovery.rs)
    // ---------------------------------------------------------------------------------------------

    pub fn set_nearby(&self, n: Nearby, addrs: Vec<SocketAddr>) {
        if n.id == self.identity.id {
            return;
        }
        self.nearby.lock().insert(n.id.clone(), (n, addrs));
        (self.on_event)(Event::NearbyChanged);
    }

    pub fn remove_nearby(&self, id: &str) {
        if self.nearby.lock().remove(id).is_some() {
            (self.on_event)(Event::NearbyChanged);
        }
    }

    fn addresses_of(&self, id: &str) -> Vec<SocketAddr> {
        let mut out: Vec<SocketAddr> = self.nearby.lock().get(id).map(|(_, a)| a.clone()).unwrap_or_default();
        let Some(device) = self.devices.lock().iter().find(|d| d.id == id).cloned() else { return out };
        let last: Option<SocketAddr> = device.last_address.as_ref().and_then(|a| a.parse().ok());
        let mut add = |a: SocketAddr| {
            if !out.contains(&a) {
                out.push(a);
            }
        };
        // Through the phone's own hotspot (or USB tethering) the phone is the router. Whoever answers must still have its key.
        if matches!(device.kind.as_str(), "android" | "ios") {
            let ask = *self.routers.lock();
            for ip in ask() {
                add(SocketAddr::new(ip, USUAL_PORT));
                if let Some(last) = last {
                    add(SocketAddr::new(ip, last.port()));
                }
            }
        }
        if let Some(last) = last {
            add(last);
        }
        out
    }

    /// Tells how to find the routers of the current networks.
    pub fn set_routers(&self, ask: fn() -> Vec<IpAddr>) {
        *self.routers.lock() = ask;
    }

    /// Says hello to the paired phones that may be this computer's router now (their hotspot), and returns whether one
    /// answered. Each side then knows where the other is, also when the hotspot blocks mDNS.
    pub fn greet_router(&self) -> bool {
        let phones: Vec<String> = self.devices.lock().iter().filter(|d| matches!(d.kind.as_str(), "android" | "ios")).map(|d| d.id.clone()).collect();
        let ask = *self.routers.lock();
        let routers = ask();
        phones.iter().any(|id| {
            let there = self.addresses_of(id).into_iter().filter(|a| routers.contains(&a.ip()));
            self.open_session_at(id, there.collect()).is_ok_and(|mut s| s.send_json(&json!({ "type": "bye" })).is_ok())
        })
    }

    fn connect(&self, addr: SocketAddr) -> io::Result<Session> {
        let ask = *self.routers.lock();
        // A router is one hop away: it answers at once or not at all.
        let patience = if ask().contains(&addr.ip()) { Duration::from_millis(1200) } else { Duration::from_secs(5) };
        wire::connect_within(patience, addr, &self.identity.private, Mode::Known, None)
    }

    // ---------------------------------------------------------------------------------------------
    // Pairing
    // ---------------------------------------------------------------------------------------------

    /// Shows a new 6-digit code for `CODE_LIFETIME`; a device that enters it pairs with this one.
    pub fn show_code(&self) -> String {
        let n = u32::from_le_bytes(wire::generate_keypair().0[..4].try_into().unwrap()) % 1_000_000;
        let code = format!("{n:06}");
        *self.pairing.lock() = Some((code.clone(), Instant::now(), 0));
        code
    }

    pub fn hide_code(&self) {
        *self.pairing.lock() = None;
    }

    pub fn current_code(&self) -> Option<String> {
        let mut p = self.pairing.lock();
        match &*p {
            Some((code, at, _)) if at.elapsed() < CODE_LIFETIME => Some(code.clone()),
            _ => {
                *p = None;
                None
            }
        }
    }

    /// The code for one incoming attempt. Every attempt counts, also one that breaks off: the other side can tell from our
    /// answer whether its guess was right.
    fn code_for_attempt(&self) -> Option<String> {
        let code = self.current_code()?;
        let mut p = self.pairing.lock();
        match &mut *p {
            Some((_, _, tries)) if *tries < CODE_TRIES => {
                *tries += 1;
                Some(code)
            }
            _ => {
                *p = None;
                None
            }
        }
    }

    /// Pairs with the nearby device `id` (or the address `id` when it is `host:port`) using the code it shows.
    pub fn pair(&self, id: &str, code: &str) -> Result<TrustedDevice, String> {
        let addrs = match id.parse::<SocketAddr>() {
            Ok(a) => vec![a],
            Err(_) => self.addresses_of(id),
        };
        let code: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
        if code.len() != 6 {
            return Err("the code has 6 digits".into());
        }
        let mut last_err = "this device is not reachable".to_string();
        for addr in addrs {
            match wire::connect(addr, &self.identity.private, Mode::Pairing, Some(&code)) {
                Ok(mut s) => {
                    let device = self.exchange_hello(&mut s, true).map_err(|e| e.to_string())?;
                    let _ = s.send_json(&json!({ "type": "bye" }));
                    return Ok(device);
                }
                Err(e) => last_err = e.to_string(),
            }
        }
        Err(last_err)
    }

    /// Both sides send `hello`; in pairing mode the other device is added to the trust list.
    fn exchange_hello(&self, s: &mut Session, pairing: bool) -> io::Result<TrustedDevice> {
        let me = self.me();
        s.send_json(&json!({ "type": "hello", "id": me.id, "name": me.name, "kind": me.kind, "version": wire::VERSION, "features": features_of(&me.kind), "port": self.port() }))?;
        let hello = s.recv_json()?;
        if hello["type"] != "hello" {
            return Err(io::Error::other("expected hello"));
        }
        let key_hex = hex::encode(s.remote_key);
        let id = hello["id"].as_str().unwrap_or_default().to_string();
        // Where the other device listens: the address it connected from, with the port it announces.
        let listen_addr = match (s.peer, hello["port"].as_u64()) {
            (Some(peer), Some(port)) if port > 0 && port <= u16::MAX as u64 => Some(SocketAddr::new(peer.ip(), port as u16).to_string()),
            _ => None,
        };
        let mut devices = self.devices.lock();
        let existing = devices.iter().position(|d| d.public_key == key_hex);
        let device = match (existing, pairing) {
            (Some(i), _) => {
                let d = &mut devices[i];
                d.name = hello["name"].as_str().unwrap_or(&d.name).to_string();
                d.version = s.version;
                d.features = hello["features"].as_array().map(|a| a.iter().filter_map(|f| f.as_str().map(String::from)).collect()).unwrap_or_default();
                d.last_seen = Some(now());
                d.last_address = listen_addr.clone().or(d.last_address.clone());
                d.clone()
            }
            (None, true) => {
                devices.retain(|d| d.id != id);
                let d = TrustedDevice {
                    id,
                    name: hello["name"].as_str().unwrap_or("Device").to_string(),
                    kind: hello["kind"].as_str().unwrap_or("unknown").to_string(),
                    public_key: key_hex,
                    fingerprint: fingerprint(&s.remote_key),
                    version: s.version,
                    features: hello["features"].as_array().map(|a| a.iter().filter_map(|f| f.as_str().map(String::from)).collect()).unwrap_or_default(),
                    joined_at: now(),
                    last_seen: Some(now()),
                    last_address: listen_addr.clone(),
                };
                devices.push(d.clone());
                d
            }
            (None, false) => return Err(io::Error::other("this device is not paired")),
        };
        drop(devices);
        self.save_devices();
        if pairing && existing.is_none() {
            (self.on_event)(Event::Paired { device: device.clone() });
        }
        Ok(device)
    }

    /// Forgets a device and tells it so, when it can be reached.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        if let Ok(mut s) = self.open_session(id) {
            let _ = s.send_json(&json!({ "type": "removed" }));
            let _ = s.send_json(&json!({ "type": "bye" }));
        }
        self.stop_screen(id);
        self.devices.lock().retain(|d| d.id != id);
        self.save_devices();
        (self.on_event)(Event::Removed { id: id.to_string() });
        Ok(())
    }

    // ---------------------------------------------------------------------------------------------
    // Sending
    // ---------------------------------------------------------------------------------------------

    fn open_session(&self, id: &str) -> Result<Session, String> {
        self.open_session_at(id, self.addresses_of(id))
    }

    fn open_session_at(&self, id: &str, addrs: Vec<SocketAddr>) -> Result<Session, String> {
        let device = self.devices.lock().iter().find(|d| d.id == id).cloned().ok_or("this device is not paired")?;
        let mut last_err = format!("{} is not reachable", device.name);
        for addr in addrs {
            match self.connect(addr) {
                Ok(mut s) => {
                    if hex::encode(s.remote_key) != device.public_key {
                        last_err = "the device answering is not the paired one".into();
                        continue;
                    }
                    self.exchange_hello(&mut s, false).map_err(|e| e.to_string())?;
                    return Ok(s);
                }
                Err(e) => last_err = e.to_string(),
            }
        }
        Err(last_err)
    }

    fn require_feature(&self, id: &str, feature: &str) -> Result<(), String> {
        let devices = self.devices.lock();
        let d = devices.iter().find(|d| d.id == id).ok_or("this device is not paired")?;
        if d.features.iter().any(|f| f == feature) { Ok(()) } else { Err(format!("{} cannot receive this", d.name)) }
    }

    pub fn send_clipboard(&self, id: &str, text: &str) -> Result<(), String> {
        self.require_feature(id, "clipboard")?;
        if text.len() > MAX_CLIPBOARD {
            return Err("the clipboard text is too long".into());
        }
        let mut s = self.open_session(id)?;
        s.send_json(&json!({ "type": "clipboard", "text": text })).map_err(|e| e.to_string())?;
        s.send_json(&json!({ "type": "bye" })).map_err(|e| e.to_string())
    }

    /// Makes a paired device ring (or stop ringing), to find it. The connection's hello refreshes what the
    /// device can do, so a device updated since it was paired can be rung at once.
    pub fn ring(&self, id: &str, stop: bool) -> Result<(), String> {
        let mut s = self.open_session(id)?;
        self.require_feature(id, "ring")?;
        s.send_json(&json!({ "type": "ring", "stop": stop })).map_err(|e| e.to_string())?;
        s.send_json(&json!({ "type": "bye" })).map_err(|e| e.to_string())
    }

    /// What this device answers when another asks for its status (battery and charging).
    pub fn set_status(&self, status: Value) {
        *self.status.lock() = status;
    }

    /// Asks a paired device for its status, e.g. `{ "battery": 82, "charging": false }`.
    pub fn status(&self, id: &str) -> Result<Value, String> {
        let mut s = self.open_session(id)?;
        self.require_feature(id, "status")?;
        s.send_json(&json!({ "type": "status" })).map_err(|e| e.to_string())?;
        // Skips anything a newer device sends first; the answer comes before its own bye.
        for _ in 0..8 {
            let msg = s.recv_json().map_err(|e| e.to_string())?;
            if msg["type"] == "status" {
                let _ = s.send_json(&json!({ "type": "bye" }));
                return Ok(msg["status"].clone());
            }
        }
        Err("no answer".into())
    }

    pub fn send_files(&self, id: &str, paths: &[PathBuf]) -> Result<(), String> {
        self.require_feature(id, "files")?;
        let mut s = self.open_session(id)?;
        for path in paths {
            send_file(&mut s, path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        s.send_json(&json!({ "type": "bye" })).map_err(|e| e.to_string())
    }

    // ---------------------------------------------------------------------------------------------
    // Screens (see screen.rs)
    // ---------------------------------------------------------------------------------------------

    /// Asks a paired phone to show its screen here. Its owner decides, on the phone, every time.
    pub fn ask_screen(&self, id: &str) -> Result<(), String> {
        let mut s = self.open_session(id)?;
        self.require_feature(id, "screen-share")?;
        s.send_json(&json!({ "type": "screen-ask" })).map_err(|e| e.to_string())?;
        s.send_json(&json!({ "type": "bye" })).map_err(|e| e.to_string())
    }

    /// Asks a phone that shows its screen here to be controlled from here too. Its owner decides, on the phone, every time.
    pub fn ask_control(&self, id: &str) -> Result<(), String> {
        let mut s = self.open_session(id)?;
        self.require_feature(id, "screen-control")?;
        s.send_json(&json!({ "type": "control-ask" })).map_err(|e| e.to_string())?;
        s.send_json(&json!({ "type": "bye" })).map_err(|e| e.to_string())
    }

    /// Sends a tap, a swipe, a key or text to a phone whose owner allows it now. In order, over one connection that
    /// stays open while the phone shows its screen.
    pub fn send_input(self: &Arc<Self>, id: &str, input: Value) -> Result<(), String> {
        if !self.screen(id).is_some_and(|s| s.control()) {
            return Err("the phone does not allow it now".into());
        }
        let mut inputs = self.inputs.lock();
        let input = match inputs.get(id).map(|tx| tx.try_send(input.clone())) {
            Some(Ok(())) => return Ok(()),
            Some(Err(TrySendError::Full(_))) => return Err("the phone is not keeping up".into()),
            Some(Err(TrySendError::Disconnected(input))) => input,
            None => input,
        };
        let (tx, rx) = sync_channel::<Value>(64);
        let _ = tx.try_send(input);
        let (me, device) = (Arc::clone(self), id.to_string());
        std::thread::Builder::new()
            .name("zima-link-input".into())
            .spawn(move || {
                let mut session: Option<Session> = None;
                loop {
                    let msg = match rx.recv_timeout(Duration::from_secs(4)) {
                        Ok(input) => json!({ "type": "input", "input": input }),
                        // A sign of life: the phone gives up on a silent connection.
                        Err(RecvTimeoutError::Timeout) => json!({ "type": "alive" }),
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    if !me.screen(&device).is_some_and(|s| s.control()) {
                        break;
                    }
                    // Once more over a new connection when the old one is gone.
                    let sent = session.as_mut().is_some_and(|s| s.send_json(&msg).is_ok())
                        || me.open_session(&device).is_ok_and(|mut s| {
                            let ok = s.send_json(&msg).is_ok();
                            session = Some(s);
                            ok
                        });
                    if !sent {
                        break;
                    }
                }
                if let Some(mut s) = session {
                    let _ = s.send_json(&json!({ "type": "bye" }));
                }
            })
            .map_err(|e| e.to_string())?;
        inputs.insert(id.to_string(), tx);
        Ok(())
    }

    /// Starts showing this device's screen on a paired computer. Call only after its owner agreed.
    pub fn share_screen(&self, id: &str) -> Result<ScreenSender, String> {
        let s = self.open_session(id)?;
        self.require_feature(id, "screen-view")?;
        ScreenSender::start(s).map_err(|e| e.to_string())
    }

    /// The ids of the devices showing their screen here now.
    pub fn screens(&self) -> Vec<String> {
        self.screens.lock().keys().cloned().collect()
    }

    pub fn screen(&self, id: &str) -> Option<Arc<Screen>> {
        self.screens.lock().get(id).cloned()
    }

    /// Stops watching a device's screen; the device is told and stops sharing.
    pub fn stop_screen(&self, id: &str) {
        if let Some(screen) = self.screen(id) {
            screen.stop();
        }
    }

    fn serve_screen(&self, s: &mut Session, from: &str) -> io::Result<()> {
        let screen = Arc::new(Screen::default());
        if let Some(old) = self.screens.lock().insert(from.to_string(), Arc::clone(&screen)) {
            old.stop();
        }
        (self.on_event)(Event::ScreenStarted { from: from.to_string() });
        let result = screen.receive(s);
        screen.stop();
        let mut screens = self.screens.lock();
        // A newer connection from the same device may already have taken its place.
        let current = screens.get(from).is_some_and(|c| Arc::ptr_eq(c, &screen));
        if current {
            screens.remove(from);
        }
        drop(screens);
        if current {
            (self.on_event)(Event::ScreenEnded { from: from.to_string() });
        }
        result
    }

    // ---------------------------------------------------------------------------------------------
    // Receiving
    // ---------------------------------------------------------------------------------------------

    /// Listens on `bind` (port 0 = any) and answers every connection on its own thread.
    pub fn listen(self: &Arc<Self>, bind: SocketAddr) -> io::Result<u16> {
        let listener = TcpListener::bind(bind)?;
        let port = listener.local_addr()?.port();
        *self.port.lock() = port;
        let me = Arc::clone(self);
        std::thread::Builder::new().name("zima-link-listen".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let me = Arc::clone(&me);
                let _ = std::thread::Builder::new().name("zima-link-conn".into()).spawn(move || {
                    if let Err(e) = me.serve(stream) {
                        crate::log(&format!("incoming connection: {e}"));
                    }
                });
            }
        })?;
        Ok(port)
    }

    /// Listens on every network at the usual port, or any other when that one is taken.
    pub fn listen_everywhere(self: &Arc<Self>) -> io::Result<u16> {
        self.listen(SocketAddr::from(([0, 0, 0, 0], USUAL_PORT))).or_else(|_| self.listen(SocketAddr::from(([0, 0, 0, 0], 0))))
    }

    fn serve(&self, stream: TcpStream) -> io::Result<()> {
        let mut s = wire::accept(stream, &self.identity.private, || self.code_for_attempt())?;
        let pairing = s.mode == Mode::Pairing;
        if !pairing && !self.devices.lock().iter().any(|d| d.public_key == hex::encode(s.remote_key)) {
            return Err(io::Error::other("refused: not a paired device"));
        }
        if pairing {
            // One code, one pairing: spent as soon as the handshake with it succeeds, before anyone hears of it.
            self.hide_code();
        }
        let device = self.exchange_hello(&mut s, pairing)?;
        loop {
            let msg = match s.recv() {
                Ok(Msg::Json(v)) => v,
                Ok(Msg::Chunk(_)) => return Err(io::Error::other("file data outside a file")),
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                Err(e) => return Err(e),
            };
            match msg["type"].as_str().unwrap_or_default() {
                "bye" => return Ok(()),
                "clipboard" => {
                    let text = msg["text"].as_str().unwrap_or_default().to_string();
                    if text.len() <= MAX_CLIPBOARD {
                        (self.on_event)(Event::ClipboardReceived { from: device.name.clone(), text });
                    }
                }
                "status" => {
                    let status = self.status.lock().clone();
                    s.send_json(&json!({ "type": "status", "status": status }))?;
                }
                "ring" => (self.on_event)(Event::Ring { from: device.id.clone(), stop: msg["stop"].as_bool().unwrap_or(false) }),
                "screen-ask" if self.kind == "android" => (self.on_event)(Event::ScreenAsked { from: device.id.clone() }),
                "control-ask" if self.kind == "android" => (self.on_event)(Event::ControlAsked { from: device.id.clone() }),
                "input" if self.kind == "android" => (self.on_event)(Event::Input { from: device.id.clone(), input: msg["input"].clone() }),
                "screen" if features_of(&self.kind).contains(&"screen-view") => return self.serve_screen(&mut s, &device.id),
                "file" => {
                    let path = receive_file(&mut s, &msg, &self.inbox)?;
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    (self.on_event)(Event::FileReceived { from: device.name.clone(), name, path: path.to_string_lossy().to_string() });
                }
                "removed" => {
                    self.stop_screen(&device.id);
                    self.devices.lock().retain(|d| d.id != device.id);
                    self.save_devices();
                    (self.on_event)(Event::Removed { id: device.id.clone() });
                }
                // Messages from a newer version are skipped, not fatal: old devices keep working.
                _ => {}
            }
        }
    }
}

fn send_file(s: &mut Session, path: &Path) -> io::Result<()> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let size = f.metadata()?.len();
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    s.send_json(&json!({ "type": "file", "name": name, "size": size }))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        s.send_chunk(&buf[..n])?;
    }
    s.send_json(&json!({ "type": "file-end", "sha256": hex::encode(hash.finalize()) }))
}

/// A file name from another device, made safe: no folders, no hidden or empty names.
pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
    let clean = clean.trim().trim_start_matches('.').to_string();
    if clean.is_empty() { "file".into() } else { clean.chars().take(200).collect() }
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (2..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|p| !p.exists()).unwrap()
}

fn receive_file(s: &mut Session, header: &Value, inbox: &Path) -> io::Result<PathBuf> {
    use std::io::Write;
    let size = header["size"].as_u64().unwrap_or(0);
    std::fs::create_dir_all(inbox)?;
    let target = unique_path(inbox, &safe_name(header["name"].as_str().unwrap_or("file")));
    let part = target.with_extension(format!("{}zima-part", target.extension().map(|e| format!("{}.", e.to_string_lossy())).unwrap_or_default()));
    let mut f = std::fs::File::create(&part)?;
    let mut hash = Sha256::new();
    let mut got = 0u64;
    let end = loop {
        match s.recv()? {
            Msg::Chunk(data) => {
                got += data.len() as u64;
                if got > size {
                    let _ = std::fs::remove_file(&part);
                    return Err(io::Error::other("more data than announced"));
                }
                hash.update(&data);
                f.write_all(&data)?;
            }
            Msg::Json(v) if v["type"] == "file-end" => break v,
            Msg::Json(_) => {
                let _ = std::fs::remove_file(&part);
                return Err(io::Error::other("file interrupted"));
            }
        }
    };
    drop(f);
    if got != size || end["sha256"].as_str() != Some(hex::encode(hash.finalize()).as_str()) {
        let _ = std::fs::remove_file(&part);
        return Err(io::Error::other("the file arrived damaged"));
    }
    std::fs::rename(&part, &target)?;
    Ok(target)
}
