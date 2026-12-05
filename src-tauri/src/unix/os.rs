//! Stand-in for `win32/os.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use once_cell::sync::Lazy;
use serde::Serialize;

/// A PC that gets « Mode économie » on by default: 8 GB of RAM or less, or 4 logical processors or fewer.
pub fn low_end_pc() -> bool { Default::default() }

pub fn set_eco_setting(on: bool) {}

pub fn version() -> OsVersion { Default::default() }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OsVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}
impl OsVersion {
    /// `WDA_EXCLUDEFROMCAPTURE` exists from Windows 10 2004 (build 19041). Earlier builds apply it as
    /// `WDA_MONITOR`: the window turns *black* in captures, so the live glass would refract a black pill.
    pub fn capture_exclusion(&self) -> bool {
        self.major > 10 || (self.major == 10 && self.build >= 19041)
    }

    pub fn name(&self) -> &'static str {
        match (self.major, self.minor) {
            (10, _) if self.build >= 22000 => "Windows 11",
            (10, _) => "Windows 10",
            (6, 3) => "Windows 8.1",
            (6, 2) => "Windows 8",
            _ => "Windows",
        }
    }
}

