//! Zima Link: pair your devices and share files and the clipboard between them (docs/ZIMA-LINK.md).
//!
//! This crate is the one implementation every Zima app uses: Zima Desktop (Windows, macOS, Linux) links it
//! directly, the Android and iOS apps through a small native wrapper. One codebase means one protocol, so a
//! device on any system always understands the others.

pub mod core;
#[cfg(feature = "mdns")]
pub mod discovery;
pub mod screen;
pub mod wire;
#[cfg(feature = "mobile")]
pub mod mobile;
#[cfg(feature = "mobile")]
mod mobile_store;

#[cfg(test)]
mod tests;

/// Diagnostics line, printed with `ZIMA_DEBUG=1`.
pub fn log(message: &str) {
    if std::env::var_os("ZIMA_DEBUG").is_some() {
        eprintln!("[zima] link: {message}");
    }
}
