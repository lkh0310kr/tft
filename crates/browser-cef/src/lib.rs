//! GPUI client for the TFT CEF host process. Chromium lives in the separate
//! `tft-cef-host` binary; this crate only owns the socket and shared frame.

#[cfg(target_os = "macos")]
mod client;
#[cfg(target_os = "macos")]
mod frame;
#[cfg(target_os = "macos")]
mod view;

#[cfg(target_os = "macos")]
pub use client::BrowserClient;
#[cfg(target_os = "macos")]
pub use view::{BrowserEvent, BrowserView};
