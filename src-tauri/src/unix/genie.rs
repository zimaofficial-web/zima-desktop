//! Stand-in for `win32/genie.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;
use super::{HANDLE, HWND, RECT, SHOW_WINDOW_CMD};

use std::collections::HashSet;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use once_cell::sync::Lazy;
use parking_lot::Mutex;

/// Screen rectangle in physical pixels, as floats for the animation maths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rf {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}
impl Rf {
    pub(crate) fn from_rect(r: RECT) -> Self {
        Rf { l: r.left as f32, t: r.top as f32, r: r.right as f32, b: r.bottom as f32 }
    }
    pub(crate) fn flip(self) -> Self {
        Rf { l: self.l, t: -self.b, r: self.r, b: -self.t }
    }
}

/// One of the dock's icons on screen (Settings preview target), if the dock reported any.
pub fn any_icon() -> Option<RECT> { Default::default() }

/// A minimize / restore animation is running.
pub fn busy() -> bool { Default::default() }

pub fn set_icon_rects(rects: impl IntoIterator<Item = (isize, RECT)>) {}

pub fn set_style(s: &str, speed: &str) {}

pub fn set_title_bar_hook(enabled: bool) {}

/// Low-level mouse hook on its own thread: a click on a dock-listed window's minimize button turns
/// Windows' transition off for that window *before* the app gets the click, so the genie replaces it.
/// The hook only reads: every event is passed on unchanged, and it never blocks (`try_lock`, a 25 ms
/// abort-if-hung hit test, and only for presses near a listed window's top-right corner).
/// It exists only while `macosWindowAnimation` is on (with it off nothing global is installed), and
/// `false` (setting turned off, app exit) unhooks it on its own thread. Idempotent.
/// Bug report: whether the title-bar minimize hook is installed.
pub fn title_bar_hook_on() -> bool { Default::default() }

