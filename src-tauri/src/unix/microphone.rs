//! Stand-in for `win32/microphone.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicState {
    pub available: bool,
    pub name: String,
    pub muted: bool,
    /// Input volume 0..100.
    pub volume: u32,
    /// Peak 0..1 (0 unless an app is capturing).
    pub level: f32,
    /// Apps capturing right now ("Discord", "WindowsSoundRecorder").
    pub in_use: Vec<String>,
}

pub fn set_mute(muted: bool) -> Result<MicState, String> { Err(unsupported()) }

/// Polled by the widget while the dock is visible.
pub fn state() -> MicState { Default::default() }

