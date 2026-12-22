//! Stand-in for `win32/window_previews.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowPreview {
    pub hwnd: i64,
    pub title: String,
    pub is_minimized: bool,
    pub is_active: bool,
    /// PNG data URL, or None (minimized, hung, or the window rendered nothing).
    pub thumbnail: Option<String>,
}

/// Ask the window to close (the app may still prompt to save, or hide to the tray).
pub fn close(hwnd: i64) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return super::x11_windows::close(hwnd);
    #[cfg(not(target_os = "linux"))]
    Err(unsupported())
}

/// Bring that window to the front, restoring it when minimized.
pub fn focus(hwnd: i64) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return super::x11_windows::focus(hwnd);
    #[cfg(not(target_os = "linux"))]
    Err(unsupported())
}

/// Every open window of the dock entry `app_id` (no pictures yet: their titles).
pub fn previews(app_id: &str) -> Vec<WindowPreview> {
    let app = super::apps_enum::list_apps().into_iter().find(|a| a.id == app_id);
    app.into_iter()
        .flat_map(|a| a.windows)
        .map(|w| WindowPreview { hwnd: w.hwnd, title: w.title, is_minimized: w.is_minimized, is_active: w.is_active, thumbnail: None })
        .collect()
}

/// Show live thumbnails of `items` (listed app windows; rects in CSS px of a page `css_width` wide) inside
/// the dock window `dest`; every other live thumbnail is removed. An empty list removes them all.
pub fn set_live(dest: isize, css_width: f64, items: Vec<(i64, [f64; 4])>) -> Result<(), String> { Err(unsupported()) }

