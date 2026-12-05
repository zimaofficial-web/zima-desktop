//! Stand-in for `win32/usb.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;
use super::{HANDLE, HWND, RECT, SHOW_WINDOW_CMD};

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsbDrive {
    /// Device instance id of the node to eject (the disk's parent: the USB device).
    pub id: String,
    /// "E:"
    pub letter: String,
    /// Volume label, else the disk's friendly name ("Kingston DataTraveler 3.0 USB Device").
    pub label: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

/// Ask Windows to prepare the device for removal. `id` must be one of the drives listed right now
/// (it comes from the webview). A veto (a file open on the drive) is reported, never forced.
pub fn eject(id: &str) -> Result<(), String> { Err(unsupported()) }

pub fn list() -> Vec<UsbDrive> { Default::default() }

struct Volume(HANDLE);

