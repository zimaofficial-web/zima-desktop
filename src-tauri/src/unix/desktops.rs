//! Stand-in for `win32/desktops.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Desktops {
    /// One entry per desktop, in Task View order: the user's name, or "" (the UI says « Bureau n »).
    pub names: Vec<String>,
    pub current: usize,
}

/// A new desktop (Windows switches to it).
pub fn create() -> Result<(), String> { Err(unsupported()) }

pub fn list() -> Desktops { Default::default() }

/// Previous (-1) / next (+1) desktop, clamped at the ends like Windows.
pub fn step(delta: i32) -> Result<Desktops, String> { Err(unsupported()) }

/// Go to desktop `index` (0-based) from the current one.
pub fn switch_to(index: usize) -> Result<Desktops, String> { Err(unsupported()) }

