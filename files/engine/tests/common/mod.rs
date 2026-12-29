//! These tests delete, move and rename for real, so they refuse to run with an administrator's powers: a mistake in the
//! code under test must not be able to touch anything but its own temporary folder. Use `files/test.sh`.
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use zima_files_engine::{paths, sys};

pub fn ordinary_account() {
    // Wine gives every account the look of an administrator; there the ordinary account is the Linux one around it.
    let wine = cfg!(windows) && std::env::var_os("ZIMA_TEST_WINE").is_some();
    assert!(wine || !sys::elevated(), "run these tests as an ordinary account: files/test.sh or files/test.ps1 does it for you");
}

/// A link to a file or folder, as the engine makes them.
pub fn symlink(target: impl AsRef<Path>, at: impl AsRef<Path>) {
    let (d, n) = sys::parent_of(at.as_ref()).unwrap();
    sys::make_link(target.as_ref(), &d, &n).unwrap_or_else(|e| panic!("link {}: {e:?}", at.as_ref().display()));
}

pub fn set_time(p: impl AsRef<Path>, ns: u64) {
    sys::set_time_of(p.as_ref(), UNIX_EPOCH + Duration::from_nanos(ns));
}

pub fn meta(p: impl AsRef<Path>) -> sys::Meta {
    sys::stat(p.as_ref()).unwrap()
}

/// The way the engine sees a temporary folder: no links or short names on the way.
pub fn real(p: &Path) -> PathBuf {
    paths::real(p).unwrap()
}
