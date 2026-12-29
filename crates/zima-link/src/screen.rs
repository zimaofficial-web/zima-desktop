//! Showing one device's screen on another, over the same encrypted connection as everything else.
//!
//! The device that shares opens the connection, after its owner agreed, and sends `{"type":"screen"}`. Then each
//! picture is `{"type":"frame","size":n}` and its JPEG in chunks. The viewer answers every picture with
//! `{"type":"frame-ok"}` before the next one is sent: on a slow network pictures are skipped instead of piling up,
//! so what is shown is never old. `size` 0 is a sign of life while nothing moves on the screen. Either side ends
//! it: the sharer with `{"type":"screen-end"}`, the viewer by answering `{"type":"screen-stop"}`.
//! `"control":true` on a picture: the owner lets the viewer tap and type for now (`Link::send_input`).

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use serde_json::json;

use super::wire::{CHUNK, Msg, Session};

/// The sharer speaks at least every couple of seconds: silence this long means it is gone.
const LOST_AFTER: Duration = Duration::from_secs(10);
const MAX_FRAME: usize = 8 << 20;

/// The sharing side.
pub struct ScreenSender(Session, bool);

impl ScreenSender {
    pub(crate) fn start(mut s: Session) -> io::Result<Self> {
        s.set_timeout(LOST_AFTER)?;
        s.send_json(&json!({ "type": "screen" }))?;
        Ok(Self(s, false))
    }

    /// Whether its owner lets the viewer control this device; told with every picture from now on.
    pub fn set_control(&mut self, on: bool) {
        self.1 = on;
    }

    /// Sends a picture (empty: only a sign of life). False when the viewer stopped watching.
    pub fn send(&mut self, jpeg: &[u8]) -> io::Result<bool> {
        self.0.send_json(&json!({ "type": "frame", "size": jpeg.len(), "control": self.1 }))?;
        for chunk in jpeg.chunks(CHUNK) {
            self.0.send_chunk(chunk)?;
        }
        loop {
            match self.0.recv_json()?["type"].as_str() {
                Some("frame-ok") => return Ok(true),
                Some("screen-stop") => return Ok(false),
                _ => {}
            }
        }
    }

    pub fn end(mut self) {
        let _ = self.0.send_json(&json!({ "type": "screen-end" }));
    }
}

#[derive(Default)]
struct Shown {
    seq: u64,
    jpeg: Arc<Vec<u8>>,
    stopped: bool,
    control: bool,
}

/// The viewing side: the newest picture of a device's screen.
#[derive(Default)]
pub struct Screen {
    shown: Mutex<Shown>,
    changed: Condvar,
}

impl Screen {
    /// The first picture newer than `after` (0: any), waiting up to `wait`. `Ok(None)`: nothing new yet.
    /// `Err(())`: sharing has ended.
    #[allow(clippy::result_unit_err)]
    pub fn next(&self, after: u64, wait: Duration) -> Result<Option<(u64, Arc<Vec<u8>>)>, ()> {
        let until = Instant::now() + wait;
        let mut shown = self.shown.lock();
        loop {
            if shown.stopped {
                return Err(());
            }
            if shown.seq > after {
                return Ok(Some((shown.seq, Arc::clone(&shown.jpeg))));
            }
            if self.changed.wait_until(&mut shown, until).timed_out() {
                return Ok(None);
            }
        }
    }

    /// The phone's owner lets this side control it now.
    pub fn control(&self) -> bool {
        let shown = self.shown.lock();
        shown.control && !shown.stopped
    }

    pub fn stop(&self) {
        self.shown.lock().stopped = true;
        self.changed.notify_all();
    }

    pub(crate) fn receive(&self, s: &mut Session) -> io::Result<()> {
        s.set_timeout(LOST_AFTER)?;
        loop {
            let msg = s.recv_json()?;
            match msg["type"].as_str().unwrap_or_default() {
                "frame" => {}
                "screen-end" | "bye" => return Ok(()),
                _ => continue,
            }
            let size = msg["size"].as_u64().unwrap_or(0) as usize;
            if size > MAX_FRAME {
                return Err(io::Error::other("picture too large"));
            }
            let mut jpeg = Vec::with_capacity(size);
            while jpeg.len() < size {
                match s.recv()? {
                    Msg::Chunk(data) if !data.is_empty() && jpeg.len() + data.len() <= size => jpeg.extend_from_slice(&data),
                    _ => return Err(io::Error::other("picture interrupted")),
                }
            }
            let mut shown = self.shown.lock();
            if shown.stopped {
                drop(shown);
                return s.send_json(&json!({ "type": "screen-stop" }));
            }
            shown.control = msg["control"].as_bool().unwrap_or(false);
            // Only pictures are ever handed to the window that shows them.
            if jpeg.starts_with(&[0xff, 0xd8]) {
                shown.seq += 1;
                shown.jpeg = Arc::new(jpeg);
                self.changed.notify_all();
            }
            drop(shown);
            s.send_json(&json!({ "type": "frame-ok" }))?;
        }
    }
}
