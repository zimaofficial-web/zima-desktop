//! Stand-in for `win32/audio.rs` on macOS and Linux: same API, nothing done yet.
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

pub fn latest() -> AudioState { Default::default() }

pub fn sessions() -> Result<Vec<AppAudio>, String> { Err(unsupported()) }

pub fn set_app_mute(pid: u32, muted: bool) -> Result<Vec<AppAudio>, String> { Err(unsupported()) }

pub fn set_app_volume(pid: u32, volume: u32) -> Result<Vec<AppAudio>, String> { Err(unsupported()) }

pub fn set_default_device(id: String) -> Result<AudioState, String> { Err(unsupported()) }

pub fn set_mute(muted: Option<bool>) -> Result<AudioState, String> { Err(unsupported()) }

pub fn set_volume(volume: u32) -> Result<AudioState, String> { Err(unsupported()) }

/// Start the audio worker. Safe to call once.
pub fn start(app: AppHandle) {}

pub fn step(delta: i32) -> Result<AudioState, String> { Err(unsupported()) }

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

