//! The Mac's versions of the modules that talk to the system. Same names and functions as the
//! Windows ones, so the app doesn't know the difference. AppKit, WebKit and AVFoundation are used
//! from Swift (`mac/*.swift`, built by build.rs); `ffi` is the line between the two.

pub mod accent;
pub mod capture;
pub mod emoji;
mod ffi;
pub mod host;
pub mod hotkey;
pub mod media;
pub mod memory;
pub mod native;
pub mod taskbar;
pub mod toast;
pub mod tray;
pub mod update;
