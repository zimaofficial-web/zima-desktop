//! Stand-in for `win32/guardian.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::process::Command;

pub const GUARDIAN_FLAG: &str = "--zima-guardian";

/// Guardian entry point: block until `pid` exits, then repair if needed.
pub fn run(pid: u32) {}

/// Launch the guardian for the current process. Failure is logged, never fatal.
pub fn spawn() {}

