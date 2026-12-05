//! macOS and Linux counterpart of `graphics/` (mounted as `graphics`). No live backdrop capture yet:
//! `glass://capture` answers 204 and the dock keeps its frosted surface.
#![allow(unused_variables, dead_code)]

use crate::win32::RECT;
use tauri::AppHandle;
use tauri::http::{Response, StatusCode};

pub fn start(app: AppHandle) {}

pub fn configure(app: &AppHandle, liquid_glass: bool, snapshot: bool, all_monitors: bool) {}

pub fn set_extra_rect(app: &AppHandle, label: &str, hwnd: isize, rect: RECT) {}

pub fn set_rect(rect: RECT) {}

pub fn set_panel(hwnd: isize, rect: Option<RECT>) {}

pub fn set_paused(paused: bool) {}

pub fn status() -> String {
    "frosted: live glass is not available on this system yet".into()
}

pub fn capture_response(panel: bool, dock: Option<&str>) -> Response<Vec<u8>> {
    Response::builder()
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "no-store")
        .status(StatusCode::NO_CONTENT)
        .body(Vec::new())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}
