//! Stand-in for `win32/brightness.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    /// `internal` for the WMI panel, `ddc:<device>:<index>` for an external monitor.
    pub id: String,
    pub name: String,
    pub internal: bool,
    /// 0..=100
    pub percent: u32,
}

/// Every display whose brightness zima can change: the internal panel first, then DDC/CI monitors.
pub fn list() -> Vec<Display> { Default::default() }

pub fn set(id: &str, percent: u32) -> Result<Display, String> { Err(unsupported()) }

