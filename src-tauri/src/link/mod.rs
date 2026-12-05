//! Zima Link inside Zima Desktop. The protocol, pairing and transfers are in the shared `zima-link` crate
//! (`crates/zima-link`, also used by the Android and iOS apps); `app.rs` connects it to the app.

pub mod app;
pub use zima_link::{core, discovery, log, wire};
