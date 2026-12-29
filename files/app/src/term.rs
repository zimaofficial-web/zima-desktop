//! The built-in terminal: the person's own shell, in the folder on screen. Zima Files itself never types into it.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use parking_lot::Mutex;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tauri::Emitter;
use tauri::ipc::{Channel, InvokeResponseBody};
use zima_files_engine::error::{Error, Kind, Result};
use zima_files_engine::paths;

use crate::S;

struct Term {
    window: String,
    master: Box<dyn MasterPty + Send>,
    input: Box<dyn Write + Send>,
    kill: Box<dyn ChildKiller + Send + Sync>,
}

#[derive(Default)]
pub struct Terms {
    list: Mutex<HashMap<u64, Term>>,
    next: AtomicU64,
}

impl Terms {
    pub fn close_for(&self, window: &str) {
        self.list.lock().retain(|_, t| {
            if t.window == window {
                let _ = t.kill.kill();
            }
            t.window != window
        });
    }
}

fn bad(e: impl std::fmt::Display) -> Error {
    Error::new(Kind::Other, format!("The terminal couldn't start ({e})"))
}
fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { cols: cols.clamp(2, 1000), rows: rows.clamp(2, 1000), pixel_width: 0, pixel_height: 0 }
}

#[tauri::command]
pub async fn term_open(app: S<'_>, window: tauri::WebviewWindow, dir: String, cols: u16, rows: u16, output: Channel<InvokeResponseBody>) -> Result<u64> {
    let dir = paths::decode(&dir)?;
    let app = app.inner().clone();
    let pair = native_pty_system().openpty(size(cols, rows)).map_err(bad)?;
    #[cfg(target_os = "linux")]
    let mut c = CommandBuilder::new_default_prog();
    #[cfg(windows)]
    let mut c = {
        let mut c = CommandBuilder::new("powershell.exe");
        c.arg("-NoLogo");
        c
    };
    c.cwd(&dir);
    c.env("TERM", "xterm-256color");
    c.env("COLORTERM", "truecolor");
    let mut child = pair.slave.spawn_command(c).map_err(bad)?;
    drop(pair.slave);
    let mut read = pair.master.try_clone_reader().map_err(bad)?;
    let input = pair.master.take_writer().map_err(bad)?;
    let id = app.terms.next.fetch_add(1, Relaxed) + 1;
    app.terms.list.lock().insert(id, Term { window: window.label().into(), master: pair.master, input, kill: child.clone_killer() });
    // Windows ends the output only when the terminal itself is closed, so the end of the shell is watched for apart.
    #[cfg(windows)]
    {
        let app = app.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            app.terms.list.lock().remove(&id);
        });
    }
    std::thread::spawn(move || {
        let mut b = vec![0u8; 64 << 10];
        while let Ok(n) = read.read(&mut b) {
            if n == 0 || output.send(InvokeResponseBody::Raw(b[..n].to_vec())).is_err() {
                break;
            }
        }
        #[cfg(target_os = "linux")]
        let _ = child.wait();
        app.terms.list.lock().remove(&id);
        let _ = app.handle.emit("term-end", id);
    });
    Ok(id)
}

#[tauri::command]
pub async fn term_write(app: S<'_>, id: u64, text: String) -> Result<()> {
    if let Some(t) = app.terms.list.lock().get_mut(&id) {
        t.input.write_all(text.as_bytes())?;
        t.input.flush()?;
    }
    Ok(())
}

#[tauri::command]
pub async fn term_resize(app: S<'_>, id: u64, cols: u16, rows: u16) -> Result<()> {
    if let Some(t) = app.terms.list.lock().get(&id) {
        t.master.resize(size(cols, rows)).map_err(bad)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn term_close(app: S<'_>, id: u64) -> Result<()> {
    if let Some(mut t) = app.terms.list.lock().remove(&id) {
        let _ = t.kill.kill();
    }
    Ok(())
}
