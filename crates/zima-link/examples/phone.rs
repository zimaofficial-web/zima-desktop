//! A stand-in phone, to try Zima Desktop's side without one: shows a pairing code, then shares the JPEG pictures of a
//! folder, over and over, each time the computer asks.
//!
//!   phone <port> <folder of .jpg>

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use zima_link::core::{Event, Link, Store};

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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [port, folder] = args.as_slice() else { panic!("phone <port> <folder of .jpg>") };
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "jpg")).collect();
    files.sort();
    let pictures: Vec<Vec<u8>> = files.iter().map(|f| std::fs::read(f).unwrap()).collect();
    assert!(!pictures.is_empty(), "no .jpg in {folder}");
    let (tx, events) = mpsc::channel();
    let tx = Mutex::new(tx);
    let link = Link::open(Arc::new(Memory::default()), "Test phone".into(), "android".into(), std::env::temp_dir(), move |e| {
        let _ = tx.lock().unwrap().send(e);
    })
    .unwrap();
    link.listen(format!("127.0.0.1:{port}").parse().unwrap()).unwrap();
    println!("CODE {}", link.show_code());
    for event in events {
        match event {
            Event::Paired { device } => println!("PAIRED {}", device.name),
            Event::ScreenAsked { from } => {
                let mut screen = link.share_screen(&from).expect("sharing");
                println!("SHARING");
                let mut sent = 0;
                while screen.send(&pictures[sent % pictures.len()]).unwrap_or(false) {
                    sent += 1;
                    std::thread::sleep(Duration::from_millis(40));
                }
                println!("STOPPED after {sent} pictures");
            }
            _ => {}
        }
    }
}
