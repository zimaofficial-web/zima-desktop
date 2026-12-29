//! Two Link instances on this machine, talking over localhost.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use super::core::{Event, Link, Store, safe_name};

#[derive(Default)]
struct MemStore(Mutex<HashMap<String, String>>);

impl Store for MemStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) {
        self.0.lock().insert(key.into(), value.into());
    }
    // Stand-in protection: reversible and visibly not the plain key.
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.iter().map(|b| b ^ 0x5a).collect())
    }
    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        self.protect(sealed)
    }
}

struct Node {
    link: Arc<Link>,
    store: Arc<MemStore>,
    events: Arc<Mutex<Vec<Event>>>,
    addr: SocketAddr,
    inbox: PathBuf,
}

fn node(name: &str) -> Node {
    node_with(name, Arc::new(MemStore::default()))
}

fn node_with(name: &str, store: Arc<MemStore>) -> Node {
    let inbox = std::env::temp_dir().join(format!("zima-link-test-{}-{name}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&inbox);
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let link = Link::open(store.clone(), name.into(), "linux".into(), inbox.clone(), move |e| sink.lock().push(e)).unwrap();
    let port = link.listen("127.0.0.1:0".parse().unwrap()).unwrap();
    Node { link, store, events, addr: format!("127.0.0.1:{port}").parse().unwrap(), inbox }
}

fn wait_for(events: &Mutex<Vec<Event>>, pred: impl Fn(&Event) -> bool) -> Event {
    for _ in 0..200 {
        if let Some(e) = events.lock().iter().find(|e| pred(e)) {
            return e.clone();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("event not seen");
}

#[test]
fn devices_pair_with_the_code_and_share_files_and_the_clipboard() {
    let a = node("Laptop");
    let b = node("Desktop");
    let code = b.link.show_code();
    let paired = a.link.pair(&b.addr.to_string(), &code).unwrap();
    assert_eq!(paired.name, "Desktop");
    assert_eq!(paired.fingerprint, b.link.me().fingerprint);
    wait_for(&b.events, |e| matches!(e, Event::Paired { .. }));
    assert_eq!(b.link.devices()[0].id, a.link.me().id);
    // The code is spent once used.
    assert!(b.link.current_code().is_none());

    a.link.send_clipboard(&paired.id, "hello from the laptop").unwrap();
    let got = wait_for(&b.events, |e| matches!(e, Event::ClipboardReceived { .. }));
    assert!(matches!(got, Event::ClipboardReceived { text, .. } if text == "hello from the laptop"));

    // A file bigger than one chunk, both ways.
    let src = std::env::temp_dir().join(format!("zima-link-src-{}.bin", std::process::id()));
    let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&src, &data).unwrap();
    a.link.send_files(&paired.id, std::slice::from_ref(&src)).unwrap();
    let got = wait_for(&b.events, |e| matches!(e, Event::FileReceived { .. }));
    let Event::FileReceived { path, .. } = got else { unreachable!() };
    assert_eq!(std::fs::read(&path).unwrap(), data);
    b.link.send_files(&a.link.me().id, std::slice::from_ref(&src)).unwrap();
    wait_for(&a.events, |e| matches!(e, Event::FileReceived { .. }));
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_dir_all(&a.inbox);
    let _ = std::fs::remove_dir_all(&b.inbox);
}

#[test]
fn a_paired_device_can_be_rung_and_stopped() {
    let pc = node("PC");
    let phone = node("Phone");
    let code = phone.link.show_code();
    let paired = pc.link.pair(&phone.addr.to_string(), &code).unwrap();
    pc.link.ring(&paired.id, false).unwrap();
    let got = wait_for(&phone.events, |e| matches!(e, Event::Ring { stop: false, .. }));
    assert!(matches!(got, Event::Ring { from, .. } if from == pc.link.me().id));
    pc.link.ring(&paired.id, true).unwrap();
    wait_for(&phone.events, |e| matches!(e, Event::Ring { stop: true, .. }));
    // Only paired devices can ring.
    let stranger = node("Stranger");
    assert!(stranger.link.ring(&phone.link.me().id, false).is_err());
}

#[test]
fn a_paired_device_reports_its_battery() {
    let pc = node("PC");
    let phone = node("Phone");
    let code = phone.link.show_code();
    let paired = pc.link.pair(&phone.addr.to_string(), &code).unwrap();
    assert_eq!(pc.link.status(&paired.id).unwrap(), serde_json::json!({}));
    phone.link.set_status(serde_json::json!({ "battery": 81, "charging": true }));
    assert_eq!(pc.link.status(&paired.id).unwrap(), serde_json::json!({ "battery": 81, "charging": true }));
    let stranger = node("Stranger");
    assert!(stranger.link.status(&phone.link.me().id).is_err());
}

#[test]
fn a_wrong_code_or_no_code_does_not_pair() {
    let a = node("A");
    let b = node("B");
    let code = b.link.show_code();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    assert!(a.link.pair(&b.addr.to_string(), wrong).is_err());
    assert!(a.link.devices().is_empty() && b.link.devices().is_empty());
    b.link.hide_code();
    assert!(a.link.pair(&b.addr.to_string(), &code).is_err(), "no code shown: no pairing");
    assert!(b.link.devices().is_empty());
}

#[test]
fn a_code_goes_after_too_many_wrong_guesses() {
    let a = node("A");
    let b = node("B");
    let code = b.link.show_code();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for _ in 0..super::core::CODE_TRIES {
        assert!(a.link.pair(&b.addr.to_string(), wrong).is_err());
    }
    assert!(a.link.pair(&b.addr.to_string(), &code).is_err(), "the right code no longer works");
    assert!(b.link.current_code().is_none() && b.link.devices().is_empty());
    // A new code works again.
    let code = b.link.show_code();
    assert!(a.link.pair(&b.addr.to_string(), &code).is_ok());
}

#[test]
fn pairing_survives_a_restart_and_unpaired_devices_are_refused() {
    let a = node("A");
    let b_store = Arc::new(MemStore::default());
    let b = node_with("B", b_store.clone());
    let code = b.link.show_code();
    let paired = a.link.pair(&b.addr.to_string(), &code).unwrap();
    let b_id = b.link.me().id;
    // B saves the pairing when its side of the handshake ends, a moment after A's.
    wait_for(&b.events, |e| matches!(e, Event::Paired { .. }));

    // B "restarts": same stored identity and trust list, new process state and port.
    drop(b);
    let b2 = node_with("B", b_store);
    assert_eq!(b2.link.me().id, b_id, "the identity is kept for life");
    assert_eq!(b2.link.devices().len(), 1, "the pairing is kept");
    // A finds B at its new address (discovery would tell it; here the test does).
    a.link.set_nearby(super::core::Nearby { id: paired.id.clone(), name: "B".into(), kind: "linux".into(), addresses: vec![], paired: true }, vec![b2.addr]);
    a.link.send_clipboard(&paired.id, "still paired").unwrap();
    wait_for(&b2.events, |e| matches!(e, Event::ClipboardReceived { .. }));

    // A stranger with its own key cannot send without pairing.
    let c = node("C");
    assert!(c.link.pair(&b2.addr.to_string(), "123456").is_err());
    assert!(c.link.send_clipboard(&b2.link.me().id, "x").is_err());
    let _ = c.store;
}

#[test]
fn removing_a_device_tells_the_other_side() {
    let a = node("A");
    let b = node("B");
    let code = b.link.show_code();
    let paired = a.link.pair(&b.addr.to_string(), &code).unwrap();
    wait_for(&b.events, |e| matches!(e, Event::Paired { .. }));
    a.link.remove(&paired.id).unwrap();
    assert!(a.link.devices().is_empty());
    wait_for(&b.events, |e| matches!(e, Event::Removed { .. }));
    assert!(b.link.devices().is_empty());
}

#[test]
fn received_file_names_cannot_escape_the_inbox() {
    assert_eq!(safe_name("../../etc/passwd"), "passwd");
    assert_eq!(safe_name("C:\\Windows\\evil.exe"), "evil.exe");
    assert_eq!(safe_name(".bashrc"), "bashrc");
    assert_eq!(safe_name(""), "file");
    assert_eq!(safe_name("photo:1?.jpg"), "photo1.jpg");
}

#[test]
fn a_phone_shows_its_screen_on_a_computer_until_either_side_stops() {
    let pc = node("PC");
    let phone_events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&phone_events);
    let phone = Link::open(Arc::new(MemStore::default()), "Phone".into(), "android".into(), std::env::temp_dir(), move |e| sink.lock().push(e)).unwrap();
    phone.listen("127.0.0.1:0".parse().unwrap()).unwrap();
    phone.pair(&pc.addr.to_string(), &pc.link.show_code()).unwrap();
    // The computer may still be saving the pairing when the phone is done.
    wait_for(&pc.events, |e| matches!(e, Event::Paired { .. }));
    let (phone_id, pc_id) = (phone.me().id, pc.link.me().id);

    pc.link.ask_screen(&phone_id).unwrap();
    wait_for(&phone_events, |e| matches!(e, Event::ScreenAsked { from } if *from == pc_id));
    assert!(pc.link.screens().is_empty(), "asking alone shows nothing");
    // A computer has no screen to share with a phone.
    assert!(phone.ask_screen(&pc_id).is_err());

    // A picture larger than one message arrives whole; a sign of life is not a picture.
    let mut picture = vec![9u8; 300_000];
    picture[..2].copy_from_slice(&[0xff, 0xd8]);
    let mut sender = phone.share_screen(&pc_id).unwrap();
    assert!(sender.send(&picture).unwrap());
    let screen = pc.link.screen(&phone_id).unwrap();
    let (seq, got) = screen.next(0, Duration::from_secs(2)).unwrap().unwrap();
    assert_eq!(*got, picture);
    assert!(sender.send(&[]).unwrap());
    assert!(sender.send(b"not a picture").unwrap());
    assert_eq!(screen.next(seq, Duration::from_millis(50)), Ok(None));

    // The computer stops watching: the phone learns it with its next picture.
    pc.link.stop_screen(&phone_id);
    assert!(!sender.send(&picture).unwrap());
    wait_for(&pc.events, |e| matches!(e, Event::ScreenEnded { .. }));
    assert!(pc.link.screens().is_empty());

    // The phone stops.
    pc.events.lock().clear();
    let mut sender = phone.share_screen(&pc_id).unwrap();
    assert!(sender.send(&picture).unwrap());
    sender.end();
    wait_for(&pc.events, |e| matches!(e, Event::ScreenEnded { .. }));

    // Removed from the computer: nothing more can be shown there.
    let mut sender = phone.share_screen(&pc_id).unwrap();
    assert!(sender.send(&picture).unwrap());
    pc.link.remove(&phone_id).unwrap();
    assert!(!sender.send(&picture).unwrap_or(false));
    assert!(phone.share_screen(&pc_id).is_err());
}
