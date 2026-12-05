//! Link state on a phone: one JSON file in the app's private storage, written atomically. The private key is
//! sealed with ChaCha20-Poly1305 under a key kept next to it, both readable only by this app (the per-app sandbox
//! of Android and iOS). Nothing here expires.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use parking_lot::Mutex;
use crate::core::Store;

const MAGIC: &[u8; 4] = b"ZSL1";
const NONCE: usize = 12;

pub struct FileStore {
    dir: PathBuf,
    values: Mutex<HashMap<String, String>>,
    key: [u8; 32],
}

fn write_atomic(path: &PathBuf, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(tmp, path)
}

impl FileStore {
    pub fn open(dir: PathBuf) -> Result<FileStore, String> {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let key_path = dir.join("device.key");
        let key: [u8; 32] = match fs::read(&key_path) {
            Ok(bytes) => bytes.try_into().map_err(|_| "device.key is damaged".to_string())?,
            Err(_) => {
                let mut fresh = [0u8; 32];
                getrandom::getrandom(&mut fresh).map_err(|e| e.to_string())?;
                write_atomic(&key_path, &fresh).map_err(|e| e.to_string())?;
                fresh
            }
        };
        let values = fs::read_to_string(dir.join("link.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Ok(FileStore { dir, values: Mutex::new(values), key })
    }
}

impl Store for FileStore {
    fn get(&self, key: &str) -> Option<String> {
        self.values.lock().get(key).cloned()
    }

    fn set(&self, key: &str, value: &str) {
        let mut values = self.values.lock();
        values.insert(key.to_string(), value.to_string());
        if let Ok(json) = serde_json::to_vec(&*values) {
            let _ = write_atomic(&self.dir.join("link.json"), &json);
        }
    }

    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut nonce = [0u8; NONCE];
        getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
        let sealed = ChaCha20Poly1305::new(Key::from_slice(&self.key)).encrypt(Nonce::from_slice(&nonce), plain).map_err(|_| "encryption failed")?;
        Ok([MAGIC.as_slice(), &nonce, &sealed].concat())
    }

    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        let rest = sealed.strip_prefix(MAGIC.as_slice()).ok_or("not sealed by Zima")?;
        if rest.len() < NONCE {
            return Err("sealed data is too short".into());
        }
        let (nonce, data) = rest.split_at(NONCE);
        ChaCha20Poly1305::new(Key::from_slice(&self.key)).decrypt(Nonce::from_slice(nonce), data).map_err(|_| "sealed with another key".into())
    }
}
