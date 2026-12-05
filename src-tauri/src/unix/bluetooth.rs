//! Stand-in for `win32/bluetooth.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BtDevice {
    pub id: String,
    pub name: String,
    /// "audio" | "mouse" | "keyboard" | "phone" | "controller" | "computer" | "other".
    pub kind: &'static str,
    pub connected: bool,
    /// false = seen nearby, not paired yet.
    pub paired: bool,
}

/// Paired devices, from their device nodes (milliseconds, radio on or off).
pub fn devices() -> Result<Vec<BtDevice>, String> { Err(unsupported()) }

/// Unpaired devices seen nearby within `NEARBY_SCAN` (sooner if Windows ends its enumeration first).
pub fn nearby() -> Result<Vec<BtDevice>, String> { Err(unsupported()) }

/// Pairs a nearby device (no-PIN pairing). `Err("pin")` when it needs a PIN or a confirmation Zima cannot show:
/// the UI then opens Windows' Bluetooth page.
pub fn pair(id: &str) -> Result<(), String> { Err(unsupported()) }

