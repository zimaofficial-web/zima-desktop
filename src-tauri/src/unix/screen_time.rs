//! Stand-in for `win32/screen_time.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};
use chrono::{Local, Timelike};
use tauri::{AppHandle, Manager};
use crate::AppState;

pub fn start(app: AppHandle) {}

pub fn clear(db: &crate::storage::db::Db) -> rusqlite::Result<()> {
    db.clear_screen_time()
}

