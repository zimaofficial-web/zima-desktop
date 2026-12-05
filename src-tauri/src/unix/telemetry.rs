//! Stand-in for `win32/telemetry.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::time::{Duration, Instant};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use once_cell::sync::Lazy;
use parking_lot::Mutex;

/// One installed keyboard in the Keyboard tile's list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyboardLayoutEntry {
    /// The HKL, handed back as is to `set_keyboard_layout`.
    pub hkl: i64,
    /// ISO 639-2 code, uppercased ("FRA"), as on the tile.
    pub code: String,
    /// The language in its own words ("Français (France)", "English (South Africa)").
    pub name: String,
    /// The foreground app types with it.
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SystemDetails {
    pub cores: Vec<f64>,
    pub top_memory: Vec<ProcessMemory>,
    pub drives: Vec<DriveSpace>,
    pub gpu_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TopProcesses {
    pub cpu: Vec<ProcessCpu>,
    pub memory: Vec<ProcessMemory>,
}

/// Flyout snapshot: polled every 2 s while the system monitor flyout is open.
pub fn details() -> SystemDetails { Default::default() }

/// Adapter with the most dedicated memory: (name, bytes). Software adapters skipped.
pub(crate) fn gpu_adapter() -> Option<(String, f64)> { Default::default() }

/// Installed keyboards in Windows' order. shortcut: a row names the language only, so two layouts of one language look
/// alike; read the layout's « Layout Display Name » from the registry if someone installs both.
pub fn keyboard_layouts() -> Vec<KeyboardLayoutEntry> { Default::default() }

pub(crate) fn memory() -> (f64, f64, f64) { Default::default() }

/// A window started or stopped showing telemetry (hardware tile, Quick Toggles, Windows menu,
/// system monitor). With no window left the telemetry thread parks: no PDH, WMI or radio queries.
pub fn set_demand(label: &str, wanted: bool) {}

pub fn set_hotspot(on: bool) -> Result<(), String> { Err(unsupported()) }

/// Switch the foreground app to an installed keyboard the user picked (every app, while Windows keeps one input
/// language for all). Only a keyboard Windows lists is posted.
pub fn set_keyboard_layout(hkl: i64) -> Result<(), String> { Err(unsupported()) }

/// `kind`: "wifi" | "bluetooth". Must run on a thread with COM initialised (MTA).
pub fn set_radio(kind: &str, on: bool) -> Result<(), String> { Err(unsupported()) }

pub fn start(app: AppHandle) {}

/// Top CPU / Top RAM tiles: busiest apps over a 0.5 s window, and the biggest by memory.
pub fn top_processes(top: usize) -> TopProcesses { Default::default() }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveSpace {
    pub root: String,
    pub free_gb: f64,
    pub total_gb: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessMemory {
    /// Executable name without ".exe".
    pub name: String,
    /// Private working set, summed over every process of that name (Task Manager's "Memory").
    pub bytes: f64,
    pub processes: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessCpu {
    pub name: String,
    /// Share of the whole CPU (all cores), 0..100.
    pub percent: f64,
    pub processes: u32,
}

