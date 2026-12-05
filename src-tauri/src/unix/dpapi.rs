//! macOS and Linux counterpart of `win32/dpapi.rs`: seals small secrets (account tokens, the Zima Link private
//! key) with ChaCha20-Poly1305 under a per-user key kept in Zima's data folder, readable by this user only
//! (mode 0600). The key is made once and never expires or rotates on its own, so sealed data stays readable.
//! (The doc's next step is the Keychain / Secret Service; this file is the fallback the design already names.)

use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use once_cell::sync::OnceCell;

const MAGIC: &[u8; 4] = b"ZSL1";
const NONCE: usize = 12;

fn key_path() -> PathBuf {
    super::data_dir().join("device.key")
}

fn key() -> Result<&'static [u8; 32], String> {
    static KEY: OnceCell<[u8; 32]> = OnceCell::new();
    KEY.get_or_try_init(|| {
        let path = key_path();
        if let Ok(bytes) = fs::read(&path) {
            // Tighten the mode if something loosened it; the key itself is kept.
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
            return bytes.try_into().map_err(|_| format!("{} is damaged", path.display()));
        }
        let mut fresh = [0u8; 32];
        getrandom::getrandom(&mut fresh).map_err(|e| e.to_string())?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
        file.write_all(&fresh).and_then(|_| file.sync_all()).map_err(|e| e.to_string())?;
        Ok(fresh)
    })
}

pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key()?));
    let mut nonce = [0u8; NONCE];
    getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), plaintext).map_err(|_| "encryption failed".to_string())?;
    Ok([MAGIC.as_slice(), &nonce, &sealed].concat())
}

pub fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    let rest = ciphertext.strip_prefix(MAGIC.as_slice()).ok_or("not sealed by Zima")?;
    if rest.len() < NONCE {
        return Err("sealed data is too short".into());
    }
    let (nonce, sealed) = rest.split_at(NONCE);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key()?));
    cipher.decrypt(Nonce::from_slice(nonce), sealed).map_err(|_| "this secret was sealed with another key".to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn sealed_data_opens_again() {
        let sealed = super::protect(b"secret").unwrap();
        assert_ne!(&sealed[4 + 12..], b"secret");
        assert_eq!(super::unprotect(&sealed).unwrap(), b"secret");
        let mut broken = sealed.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(super::unprotect(&broken).is_err());
    }
}
