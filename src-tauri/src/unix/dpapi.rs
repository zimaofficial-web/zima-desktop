//! Stand-in for `win32/dpapi.rs` on macOS and Linux: same API, nothing done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;


pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>, String> { Err(unsupported()) }

pub fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, String> { Err(unsupported()) }

