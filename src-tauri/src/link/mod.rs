//! Zima Link: pair your devices and share files and the clipboard between them (docs/ZIMA-LINK.md).

pub mod app;
pub mod core;
pub mod discovery;
pub mod wire;

#[cfg(test)]
mod tests;

/// Diagnostics line, also printed with `ZIMA_DEBUG=1`.
pub fn log(message: &str) {
    if std::env::var_os("ZIMA_DEBUG").is_some() {
        eprintln!("[zima] link: {message}");
    }
}
