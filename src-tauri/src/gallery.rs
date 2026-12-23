//! The Zima wallpaper collection: 30 finished pictures (design/wallpapers), chosen in Settings › Appearance. Only small
//! previews ship with the app. A full picture is downloaded the first time it is chosen, from Zima's public downloads
//! repository (zima-downloads: this one is private), checked against the checksum built into the app, and kept, so it is only ever downloaded once.

use crate::providers::api_poller::CLIENT;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

/// `HEAD` is that repository's default branch: released versions keep asking for these files, so they must stay there.
const SOURCE: &str = "https://raw.githubusercontent.com/zimaofficial-web/zima-downloads/HEAD/wallpapers";

#[derive(Deserialize)]
struct Picture {
    id: String,
    sha256: String,
}

/// The same list the interface shows (written by design/wallpapers/publish.py).
static PICTURES: LazyLock<Vec<Picture>> = LazyLock::new(|| serde_json::from_str(include_str!("../../src/lib/wallpaperGallery.json")).expect("the built-in wallpaper list"));

/// One download at a time: the picker and the settings sync can both ask for the same picture.
static DOWNLOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn folder() -> PathBuf {
    crate::storage::db::data_dir().join("wallpapers").join("gallery")
}

/// Downloads a picture unless it is already here. The picker waits for this before it changes the setting.
#[tauri::command]
pub async fn gallery_fetch(id: String) -> Result<(), String> {
    picture(&folder(), SOURCE, &id).await.map(|_| ())
}

/// A picture's bytes, for the lock screen: the interface may add a greeting to it (src/lib/zimaWallpapers.ts).
#[tauri::command]
pub async fn gallery_picture(id: String) -> Result<tauri::ipc::Response, String> {
    picture(&folder(), SOURCE, &id).await.map(tauri::ipc::Response::new)
}

/// Makes a picture of the collection the desktop wallpaper (downloading it first when it isn't here).
#[tauri::command]
pub async fn gallery_apply(id: String) -> Result<(), String> {
    let bytes = picture(&folder(), SOURCE, &id).await?;
    tauri::async_runtime::spawn_blocking(move || crate::wallpaper::save_and_apply(&bytes)).await.map_err(|e| e.to_string())?
}

async fn picture(dir: &Path, source: &str, id: &str) -> Result<Vec<u8>, String> {
    // Only ids from the built-in list: they become part of a path and an address.
    let known = PICTURES.iter().find(|p| p.id == id).ok_or("this picture is not in the collection")?;
    let _one = DOWNLOAD.lock().await;
    let path = dir.join(format!("{}.jpg", known.id));
    if let Ok(bytes) = std::fs::read(&path) {
        if is_whole(&bytes, known) {
            return Ok(bytes);
        }
    }
    let url = format!("{source}/{}.jpg", known.id);
    // About 1 MB: the client's usual 20 seconds is short for a slow connection.
    let answer = CLIENT.get(url).timeout(Duration::from_secs(120)).send().await.and_then(|r| r.error_for_status()).map_err(|e| plain(&e))?;
    let bytes = answer.bytes().await.map_err(|e| plain(&e))?.to_vec();
    if !is_whole(&bytes, known) {
        return Err("the downloaded picture is damaged".into());
    }
    // Keeping it is a convenience: a full disk must not stop the wallpaper from being set.
    let _ = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, &bytes));
    Ok(bytes)
}

/// What went wrong, in words that say what to do. The code stays, for bug reports.
fn plain(e: &reqwest::Error) -> String {
    match e.status() {
        Some(code) => format!("The picture can't be downloaded right now. Please try again later ({}).", code.as_u16()),
        None => "Check your internet connection and try again.".into(),
    }
}

fn is_whole(bytes: &[u8], known: &Picture) -> bool {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>() == known.sha256
}

#[cfg(test)]
mod tests {
    use super::{PICTURES, picture};
    use std::io::{Read, Write};
    use std::path::Path;

    fn published(id: &str) -> Vec<u8> {
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../design/wallpapers/desktop").join(format!("{id}.jpg"))).unwrap()
    }

    /// Answers `times` requests with `body`, then stops listening.
    fn serve(body: Vec<u8>, times: usize) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for _ in 0..times {
                let (mut s, _) = listener.accept().unwrap();
                let _ = s.read(&mut [0u8; 4096]);
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
            }
        });
        address
    }

    #[test]
    fn a_picture_is_downloaded_once_checked_and_kept() {
        let dir = std::env::temp_dir().join(format!("zima-gallery-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let id = PICTURES[0].id.as_str();
        let good = published(id);
        tauri::async_runtime::block_on(async {
            assert!(picture(&dir, "http://127.0.0.1:1", "../../secret").await.unwrap_err().contains("not in the collection"));
            // Something else than the published picture is refused and not kept.
            assert!(picture(&dir, &serve(b"<html>sign in to Wi-Fi</html>".to_vec(), 1), id).await.unwrap_err().contains("damaged"));
            assert!(!dir.join(format!("{id}.jpg")).exists());
            // One answer only: the second call has to come from the disk.
            let source = serve(good.clone(), 1);
            assert_eq!(picture(&dir, &source, id).await.unwrap(), good);
            assert_eq!(picture(&dir, "http://127.0.0.1:1", id).await.unwrap(), good);
            // A kept file that was cut short is downloaded again.
            std::fs::write(dir.join(format!("{id}.jpg")), &good[..100]).unwrap();
            assert_eq!(picture(&dir, &serve(good.clone(), 1), id).await.unwrap(), good);
        });
        let _ = std::fs::remove_dir_all(dir);
    }
}
