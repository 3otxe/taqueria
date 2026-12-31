//! macOS' own look: light or dark, and the accent color.

use super::ffi;
use std::sync::OnceLock;

/// The user's macOS accent color as 0xRRGGBB. The name is the app's: it asks for the system's accent.
pub fn windows_accent() -> Option<u32> {
    Some(unsafe { ffi::taq_accent() })
}

pub fn system_dark() -> bool {
    unsafe { ffi::taq_dark() }
}

pub(super) static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Call `f` whenever the accent or light/dark changes. Call once.
pub fn watch(f: impl Fn() + Send + 'static) {
    let f = std::sync::Mutex::new(f);
    if CHANGED.set(Box::new(move || (f.lock().unwrap())())).is_ok() {
        unsafe { ffi::taq_watch_theme() };
    }
}
