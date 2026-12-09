//! Stand-in for `win32/telemetry.rs` on macOS and Linux: same API. Wi-Fi, Bluetooth and the hotspot switch
//! through the system's own tools; the rest is not done yet.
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

/// Linux: NetworkManager's own hotspot (`nmcli device wifi hotspot`, which names the connection « Hotspot »).
/// macOS has no command for Internet Sharing, so it says so.
pub fn set_hotspot(on: bool) -> Result<(), String> {
    if cfg!(target_os = "linux") {
        if on {
            command("nmcli", &["device", "wifi", "hotspot"])
        } else {
            command("nmcli", &["connection", "down", "Hotspot"])
        }
    } else {
        Err("Turn on Internet Sharing in System Settings › General › Sharing.".into())
    }
}

/// Switch the foreground app to an installed keyboard the user picked (every app, while Windows keeps one input
/// language for all). Only a keyboard Windows lists is posted.
pub fn set_keyboard_layout(hkl: i64) -> Result<(), String> { Err(unsupported()) }

/// `kind`: "wifi" | "bluetooth". Must run on a thread with COM initialised (MTA).
/// Linux: `nmcli radio wifi`, and `bluetoothctl power` (or `rfkill` when BlueZ's tool is missing).
/// macOS: `networksetup` for Wi-Fi; Bluetooth needs the free `blueutil` tool, as macOS ships no command for it.
pub fn set_radio(kind: &str, on: bool) -> Result<(), String> {
    let state = if on { "on" } else { "off" };
    match (kind, cfg!(target_os = "macos")) {
        ("wifi", false) => command("nmcli", &["radio", "wifi", state]),
        ("bluetooth", false) => command("bluetoothctl", &["power", state])
            .or_else(|_| command("rfkill", &[if on { "unblock" } else { "block" }, "bluetooth"])),
        ("wifi", true) => {
            let device = mac_wifi_device().ok_or("no Wi-Fi adapter was found")?;
            command("networksetup", &["-setairportpower", &device, state])
        }
        ("bluetooth", true) => command("blueutil", &["--power", if on { "1" } else { "0" }])
            .map_err(|_| "Install blueutil (brew install blueutil) to switch Bluetooth from Zima.".to_string()),
        _ => Err(format!("unknown radio '{kind}'")),
    }
}

/// Runs a fixed program with fixed arguments (never a shell). Errors carry the tool's own message.
fn command(program: &str, args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new(program).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { format!("{program} is not installed") } else { e.to_string() }
    })?;
    if out.status.success() {
        return Ok(());
    }
    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(if msg.is_empty() { format!("{program} failed") } else { msg })
}

/// `networksetup -listallhardwareports`: the « Device: en0 » line under « Hardware Port: Wi-Fi ».
fn mac_wifi_device() -> Option<String> {
    let out = std::process::Command::new("networksetup").arg("-listallhardwareports").output().ok()?;
    wifi_device_in(&String::from_utf8_lossy(&out.stdout))
}

fn wifi_device_in(listing: &str) -> Option<String> {
    let mut lines = listing.lines();
    while let Some(line) = lines.next() {
        if line.trim().ends_with("Wi-Fi") || line.trim().ends_with("AirPort") {
            return lines.next()?.trim().strip_prefix("Device:").map(|d| d.trim().to_string());
        }
    }
    None
}

#[cfg(test)]
mod radio_tests {
    use super::*;

    #[test]
    fn finds_the_wifi_device_in_networksetup_output() {
        let listing = "Hardware Port: Ethernet\nDevice: en1\nEthernet Address: x\n\nHardware Port: Wi-Fi\nDevice: en0\nEthernet Address: y\n";
        assert_eq!(wifi_device_in(listing).as_deref(), Some("en0"));
        assert_eq!(wifi_device_in("Hardware Port: Ethernet\nDevice: en1\n"), None);
    }

    #[test]
    fn a_missing_program_says_so() {
        assert_eq!(command("zima-no-such-tool", &[]), Err("zima-no-such-tool is not installed".to_string()));
    }

    #[test]
    fn an_unknown_radio_is_refused() {
        assert!(set_radio("nfc", true).is_err());
    }
}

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

