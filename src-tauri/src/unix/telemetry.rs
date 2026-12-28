//! `win32/telemetry.rs` on macOS and Linux: same API. Wi-Fi, Bluetooth and the hotspot switch through the system's
//! own tools. Linux also has the system meter (`linux_proc.rs`); macOS does not yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::{linux_proc, unsupported};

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
#[cfg(target_os = "linux")]
pub fn details() -> SystemDetails {
    SystemDetails { cores: CORES.lock().clone(), top_memory: linux_proc::top_memory(5), drives: linux_proc::drives(), gpu_name: None }
}
#[cfg(not(target_os = "linux"))]
pub fn details() -> SystemDetails { Default::default() }

/// Adapter with the most dedicated memory: (name, bytes). Software adapters skipped.
pub(crate) fn gpu_adapter() -> Option<(String, f64)> { Default::default() }

/// Installed keyboards in Windows' order. shortcut: a row names the language only, so two layouts of one language look
/// alike; read the layout's « Layout Display Name » from the registry if someone installs both.
pub fn keyboard_layouts() -> Vec<KeyboardLayoutEntry> { Default::default() }

/// `(used GB, total GB, percent)`.
pub(crate) fn memory() -> (f64, f64, f64) { linux_proc::memory() }

/// A window started or stopped showing telemetry (hardware tile, Quick Toggles, Windows menu,
/// system monitor). With no window left the telemetry thread parks: no PDH, WMI or radio queries.
pub fn set_demand(label: &str, wanted: bool) {
    let mut demand = DEMAND.lock();
    demand.retain(|l| l != label);
    if wanted {
        demand.push(label.to_string());
        if let Some(thread) = THREAD.get() {
            thread.unpark();
        }
    }
}

static DEMAND: Mutex<Vec<String>> = Mutex::new(Vec::new());
static CORES: Mutex<Vec<f64>> = Mutex::new(Vec::new());
static THREAD: once_cell::sync::OnceCell<std::thread::Thread> = once_cell::sync::OnceCell::new();

/// Same shape as Windows' sample; what Linux has no figure for is None.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RadioStatus {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub hotspot: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySample {
    pub ts: i64,
    pub cpu_percent: f64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_percent: f64,
    pub cpu_temp_c: Option<f64>,
    pub net_up_bps: f64,
    pub net_down_bps: f64,
    pub has_battery: bool,
    pub battery_percent: Option<u8>,
    pub charging: bool,
    pub disk_free_gb: f64,
    pub disk_total_gb: f64,
    pub keyboard_layout: String,
    pub radios: RadioStatus,
    pub network_type: &'static str,
    pub network_adapter: Option<String>,
    pub gpu_percent: Option<f64>,
    pub vram_used_gb: Option<f64>,
    pub vram_total_gb: Option<f64>,
}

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

#[cfg(not(target_os = "linux"))]
pub fn start(app: AppHandle) {}

#[cfg(target_os = "linux")]
pub fn start(app: AppHandle) {
    let spawned = std::thread::Builder::new().name("zima-telemetry".into()).spawn(move || {
        let _ = THREAD.set(std::thread::current());
        let mut meter = linux_proc::Meter::default();
        let mut disk = (0.0, 0.0);
        let mut tick: u64 = 0;
        loop {
            // No tile shows the meter: sleep until one does (`set_demand` unparks).
            while DEMAND.lock().is_empty() {
                std::thread::park();
            }
            if tick % 30 == 0 {
                disk = linux_proc::drives().first().map(|d| (d.free_gb, d.total_gb)).unwrap_or_default();
            }
            let (network_type, network_adapter) = linux_proc::connection();
            let (cpu_percent, cores) = meter.cpu();
            *CORES.lock() = cores;
            let (net_up_bps, net_down_bps) = meter.net(network_adapter.as_deref());
            let (ram_used_gb, ram_total_gb, ram_percent) = linux_proc::memory();
            let (has_battery, battery_percent, charging) = linux_proc::battery();
            let sample = TelemetrySample {
                ts: chrono::Utc::now().timestamp_millis(),
                cpu_percent,
                ram_used_gb,
                ram_total_gb,
                ram_percent,
                cpu_temp_c: linux_proc::cpu_temp(),
                net_up_bps,
                net_down_bps,
                has_battery,
                battery_percent,
                charging,
                disk_free_gb: disk.0,
                disk_total_gb: disk.1,
                radios: RadioStatus { wifi: linux_proc::radio("wlan"), bluetooth: linux_proc::radio("bluetooth"), hotspot: None },
                network_type,
                network_adapter,
                ..TelemetrySample::default()
            };
            let _ = app.emit("telemetry:sample", &sample);
            tick += 1;
            std::thread::park_timeout(Duration::from_secs(2));
        }
    });
    if let Err(e) = spawned {
        eprintln!("[zima] system meter: {e}");
    }
}

/// Top CPU / Top RAM tiles: busiest apps over a 0.5 s window, and the biggest by memory.
#[cfg(target_os = "linux")]
pub fn top_processes(top: usize) -> TopProcesses {
    TopProcesses { cpu: linux_proc::top_cpu(top), memory: linux_proc::top_memory(top) }
}
#[cfg(not(target_os = "linux"))]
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

