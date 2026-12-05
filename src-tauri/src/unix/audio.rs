//! macOS and Linux counterpart of `win32/audio.rs`: master volume and mute.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;
use once_cell::sync::{Lazy, OnceCell};
use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

/// One app in the per-app mixer (all of its sessions on the default device).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppAudio {
    /// Representative process id (commands address the whole group through it).
    pub pid: u32,
    pub pids: Vec<u32>,
    pub exe: String,
    /// Product name; empty for the system-sounds session (the UI labels it « Sons système »).
    pub name: String,
    pub icon_key: String,
    pub is_system: bool,
    /// Some session of the app is currently playing.
    pub active: bool,
    pub volume: u32,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AudioState {
    pub available: bool,
    /// Master volume, 0–100 (what the Windows flyout shows).
    pub volume: u32,
    pub muted: bool,
    pub device_id: String,
    pub device_name: String,
    pub devices: Vec<AudioDevice>,
}
impl AudioState {
    const fn unavailable() -> Self {
        AudioState { available: false, volume: 0, muted: false, device_id: String::new(), device_name: String::new(), devices: Vec::new() }
    }
}

// Master volume through the system's own tools: `wpctl` (PipeWire) or `pactl` (PulseAudio) on Linux, `osascript`
// on macOS. Per-app volumes and output switching are not done yet.

static LATEST: once_cell::sync::Lazy<parking_lot::Mutex<AudioState>> = once_cell::sync::Lazy::new(|| parking_lot::Mutex::new(AudioState::unavailable()));
static APP: once_cell::sync::OnceCell<AppHandle> = once_cell::sync::OnceCell::new();

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Reads the master volume and mute state now.
fn read() -> AudioState {
    let mut state = AudioState::unavailable();
    if cfg!(target_os = "macos") {
        if let Some(out) = run("osascript", &["-e", "set s to get volume settings", "-e", "(output volume of s as text) & \",\" & (output muted of s as text)"]) {
            let mut parts = out.split(',');
            if let (Some(v), Some(m)) = (parts.next().and_then(|v| v.trim().parse::<u32>().ok()), parts.next()) {
                state = AudioState { available: true, volume: v.min(100), muted: m.trim() == "true", device_id: "default".into(), device_name: String::new(), devices: Vec::new() };
            }
        }
    } else if let Some(out) = run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        // "Volume: 0.45" or "Volume: 0.45 [MUTED]"
        if let Some(v) = out.split_whitespace().nth(1).and_then(|v| v.parse::<f64>().ok()) {
            state = AudioState { available: true, volume: (v * 100.0).round().clamp(0.0, 100.0) as u32, muted: out.contains("MUTED"), device_id: "default".into(), device_name: String::new(), devices: Vec::new() };
        }
    } else if let Some(vol) = run("pactl", &["get-sink-volume", "@DEFAULT_SINK@"]) {
        let percent = vol.split('/').nth(1).and_then(|p| p.trim().trim_end_matches('%').parse::<u32>().ok());
        let muted = run("pactl", &["get-sink-mute", "@DEFAULT_SINK@"]).is_some_and(|m| m.ends_with("yes"));
        if let Some(v) = percent {
            state = AudioState { available: true, volume: v.min(100), muted, device_id: "default".into(), device_name: String::new(), devices: Vec::new() };
        }
    }
    state
}

/// Re-reads the state, keeps it and tells the pages when it changed.
fn refresh() -> AudioState {
    let state = read();
    let changed = {
        let mut latest = LATEST.lock();
        let changed = *latest != state;
        *latest = state.clone();
        changed
    };
    if changed {
        if let Some(app) = APP.get() {
            use tauri::Emitter;
            let _ = app.emit("audio:state", &state);
        }
    }
    state
}

fn ensure_available() -> Result<(), String> {
    if LATEST.lock().available || read().available { Ok(()) } else { Err(unsupported()) }
}

pub fn latest() -> AudioState {
    LATEST.lock().clone()
}

pub fn sessions() -> Result<Vec<AppAudio>, String> { Ok(Vec::new()) }
pub fn set_app_mute(pid: u32, muted: bool) -> Result<Vec<AppAudio>, String> { Err(unsupported()) }
pub fn set_app_volume(pid: u32, volume: u32) -> Result<Vec<AppAudio>, String> { Err(unsupported()) }
pub fn set_default_device(id: String) -> Result<AudioState, String> { Err(unsupported()) }

pub fn set_mute(muted: Option<bool>) -> Result<AudioState, String> {
    ensure_available()?;
    let target = muted.unwrap_or(!LATEST.lock().muted);
    let ok = if cfg!(target_os = "macos") {
        run("osascript", &["-e", &format!("set volume output muted {target}")]).is_some()
    } else {
        let flag = if target { "1" } else { "0" };
        run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", flag]).is_some() || run("pactl", &["set-sink-mute", "@DEFAULT_SINK@", flag]).is_some()
    };
    if !ok {
        return Err("the volume could not be changed".into());
    }
    Ok(refresh())
}

pub fn set_volume(volume: u32) -> Result<AudioState, String> {
    ensure_available()?;
    let v = volume.min(100);
    let ok = if cfg!(target_os = "macos") {
        run("osascript", &["-e", &format!("set volume output volume {v}")]).is_some()
    } else {
        run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{v}%")]).is_some() || run("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &format!("{v}%")]).is_some()
    };
    if !ok {
        return Err("the volume could not be changed".into());
    }
    // Like the Windows flyout: moving the slider while muted unmutes.
    if LATEST.lock().muted && v > 0 {
        let _ = set_mute(Some(false));
    }
    Ok(refresh())
}

/// Polls every 2 s for changes made elsewhere (keyboard keys, the system's own volume menu).
pub fn start(app: AppHandle) {
    if APP.set(app).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("zima-audio".into()).spawn(|| loop {
        refresh();
        std::thread::sleep(std::time::Duration::from_secs(2));
    });
}

pub fn step(delta: i32) -> Result<AudioState, String> {
    let current = LATEST.lock().volume as i32;
    set_volume((current + delta).clamp(0, 100) as u32)
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

