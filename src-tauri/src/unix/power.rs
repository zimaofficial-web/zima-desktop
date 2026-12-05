//! Stand-in for `win32/power.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Sleep,
    Restart,
    Shutdown,
}
impl PowerAction {
    pub fn parse(raw: &str) -> Option<PowerAction> {
        match raw {
            "lock" => Some(PowerAction::Lock),
            "sleep" => Some(PowerAction::Sleep),
            "restart" => Some(PowerAction::Restart),
            "shutdown" => Some(PowerAction::Shutdown),
            _ => None,
        }
    }

    /// `shutdown.exe` arguments (restart / shut down only). The normal session-end path runs, so
    /// WM_QUERYENDSESSION restores the taskbar before Windows goes down.
    fn shutdown_args(self) -> Option<[&'static str; 3]> {
        match self {
            PowerAction::Restart => Some(["/r", "/t", "0"]),
            PowerAction::Shutdown => Some(["/s", "/t", "0"]),
            PowerAction::Lock | PowerAction::Sleep => None,
        }
    }
}

pub fn run(action: PowerAction) -> Result<(), String> { Err(unsupported()) }

