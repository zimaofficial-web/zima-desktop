//! Stand-in for `win32/wifi.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WifiNetwork {
    pub ssid: String,
    /// 0..=100 (Windows' link quality).
    pub signal: u32,
    pub secured: bool,
    pub connected: bool,
    /// Windows has a saved profile: one click connects.
    pub saved: bool,
}

/// Connect: a saved profile by name, or an open network through a temporary (unsaved) profile.
/// Err("password") for a secured network Windows has no profile for.
pub fn connect(ssid: &str) -> Result<(), String> { Err(unsupported()) }

pub fn disconnect() -> Result<(), String> { Err(unsupported()) }

/// Nearby networks. `rescan` asks the adapter for a fresh scan (results land a few seconds later; the UI
/// lists again then).
pub fn list(rescan: bool) -> Result<Vec<WifiNetwork>, String> { Err(unsupported()) }

