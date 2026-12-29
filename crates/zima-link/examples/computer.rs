//! A stand-in computer for the phone tests (zima-launcher: tools/link/test.sh): pairs with a phone, sends it a file,
//! asks for its screen and saves the pictures.
//!
//!   computer <phone ip:port> <code> <folder> <file to send>
//!
//! It watches for 45 seconds, asks to control the phone meanwhile (then swipes, types and goes home), and stops; then it asks again and waits until the phone stops.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use zima_link::core::{Event, Link, Nearby, Store};

#[derive(Default)]
struct Memory(Mutex<HashMap<String, String>>);

impl Store for Memory {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) {
        self.0.lock().unwrap().insert(key.into(), value.into());
    }
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }
    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        Ok(sealed.to_vec())
    }
}

/// Saves the pictures of the phone's screen until it ends or `limit` passes; returns how many came.
fn watch(link: &Arc<Link>, id: &str, events: &mpsc::Receiver<Event>, folder: &std::path::Path, limit: Duration) -> usize {
    let started = Instant::now() + Duration::from_secs(90);
    loop {
        match events.recv_timeout(started.saturating_duration_since(Instant::now())).expect("the phone did not share its screen") {
            Event::ScreenStarted { .. } => break,
            _ => continue,
        }
    }
    println!("SHARING");
    let screen = link.screen(id).expect("screen");
    let tap = serde_json::json!({ "do": "stroke", "path": [[0.5, 0.5]], "ms": 40 });
    assert!(link.send_input(id, tap).is_err(), "seeing is not controlling");
    let (mut asked, mut controlled) = (!folder.ends_with("first"), false);
    let (until, mut seen, mut count, mut bytes) = (Instant::now() + limit, 0, 0, 0);
    while Instant::now() < until {
        if !asked && count > 0 {
            asked = true;
            link.ask_control(id).expect("asking for control");
            println!("CONTROL ASKED");
        }
        if !controlled && screen.control() {
            controlled = true;
            println!("CONTROL ALLOWED");
            let (link, id) = (Arc::clone(link), id.to_string());
            std::thread::spawn(move || {
                // Time for the test to open the app it types in.
                std::thread::sleep(Duration::from_secs(8));
                for c in "zima".chars() {
                    let _ = link.send_input(&id, serde_json::json!({ "do": "text", "text": c.to_string() }));
                }
                println!("TYPED");
                std::thread::sleep(Duration::from_secs(5));
                let _ = link.send_input(&id, serde_json::json!({ "do": "stroke", "path": [[0.5, 0.7], [0.5, 0.3]], "ms": 300 }));
                let _ = link.send_input(&id, serde_json::json!({ "do": "key", "key": "home" }));
                println!("HOME");
            });
        }
        match screen.next(seen, Duration::from_secs(1)) {
            Ok(Some((seq, jpeg))) => {
                seen = seq;
                count += 1;
                bytes += jpeg.len();
                std::fs::write(folder.join(format!("{count:04}.jpg")), &*jpeg).unwrap();
            }
            Ok(None) => {}
            Err(()) => break,
        }
    }
    println!("PICTURES {count}, {} KB each", bytes / 1024 / count.max(1));
    count
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [phone, code, folder, file] = args.as_slice() else { panic!("computer <phone ip:port> <code> <folder> <file>") };
    let phone: SocketAddr = phone.parse().expect("ip:port");
    let folder = PathBuf::from(folder);
    let (tx, events) = mpsc::channel();
    let tx = Mutex::new(tx);
    let link = Link::open(Arc::new(Memory::default()), "Test PC".into(), "linux".into(), folder.join("inbox"), move |e| {
        let _ = tx.lock().unwrap().send(e);
    })
    .unwrap();
    link.listen("127.0.0.1:47811".parse().unwrap()).unwrap();
    let device = link.pair(&phone.to_string(), code).expect("pairing");
    println!("PAIRED {} {:?}", device.name, device.features);
    // The phone's own port is not reachable from here: always through the forwarded one.
    link.set_nearby(Nearby { id: device.id.clone(), name: device.name.clone(), kind: device.kind, addresses: vec![], paired: true }, vec![phone]);
    link.send_files(&device.id, &[PathBuf::from(file)]).expect("sending a file");
    println!("FILE SENT");

    for (round, limit) in [("first", 60), ("second", 90)] {
        let dir = folder.join(round);
        std::fs::create_dir_all(&dir).unwrap();
        link.ask_screen(&device.id).expect("asking");
        println!("ASKED {round}");
        assert!(watch(&link, &device.id, &events, &dir, Duration::from_secs(limit)) > 0, "no picture came");
        if round == "first" {
            link.stop_screen(&device.id);
        }
        while !matches!(events.recv_timeout(Duration::from_secs(12)).expect("sharing did not end"), Event::ScreenEnded { .. }) {}
        println!("ENDED {round}");
        std::thread::sleep(Duration::from_secs(4));
    }
}
