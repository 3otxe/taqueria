//! The menu bar icon and the main window. Named like the Windows module the app asks for.

use std::sync::OnceLock;

use super::ffi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    Quit,
    /// 1-based index into `taskbar::JUMPS`.
    Go(usize),
}

pub(super) static EVENT: OnceLock<Box<dyn Fn(TrayEvent) + Send + Sync>> = OnceLock::new();

/// Show the menu bar icon (once per process).
pub fn start(_tooltip: &str, on_event: impl Fn(TrayEvent) + Send + Sync + 'static) {
    if EVENT.set(Box::new(on_event)).is_ok() {
        unsafe { ffi::taq_tray_start() };
    }
}

/// macOS opens an app once by itself.
pub fn claim_single_instance(_wait: bool, _quiet: bool) -> bool {
    true
}

pub fn downloads_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Downloads"))
}

pub fn hide_main_window() {
    unsafe { ffi::taq_window_hide() }
}

pub fn show_main_window() {
    unsafe { ffi::taq_window_show() }
}

pub fn main_window_visible() -> bool {
    main_window_on_screen()
}

pub fn main_window_on_screen() -> bool {
    unsafe { ffi::taq_window_on_screen() }
}

/// Native parts of the window (its buttons, menus) follow the app's theme, not the system's.
pub fn set_dark_frame(dark: bool) {
    unsafe { ffi::taq_window_dark(dark) }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Material {
    None,
    Mica,
    MicaAlt,
    Acrylic,
}

/// Mica and Acrylic are Windows' own.
pub fn set_material(_m: Material) -> bool {
    false
}

pub fn has_materials() -> bool {
    false
}

/// Open at login, or stop doing so.
pub fn set_start_with_windows(on: bool) -> Result<(), String> {
    if unsafe { ffi::taq_login_item(on) } { Ok(()) } else { Err("macOS didn't allow it (System Settings → General → Login Items)".into()) }
}

pub fn hide_share_bar() -> bool {
    false
}
