//! Menus, the share menu, Quick Look, glass and Spotlight, drawn by macOS (`mac/Native.swift`).

use std::{collections::HashMap, path::Path, sync::{Mutex, OnceLock, atomic::{AtomicU64, Ordering}}};

use serde_json::Value;

use super::ffi;

pub(super) static BAR: OnceLock<Box<dyn Fn(String, usize) + Send + Sync>> = OnceLock::new();

pub(super) static PALETTE: OnceLock<Box<dyn Fn(String) + Send + Sync>> = OnceLock::new();

type Picked = Box<dyn FnOnce(Option<usize>) + Send>;
static MENUS: Mutex<Option<HashMap<u64, Picked>>> = Mutex::new(None);
pub(super) static DOCK: OnceLock<Box<dyn Fn(Option<usize>) + Send + Sync>> = OnceLock::new();

/// Show a menu at `x`, `y`. `rows`: `{label, header, danger, checked, line, symbol}`. `picked` hears
/// the row's index, or `None`, on the main thread but never before this returns.
pub fn menu(rows: &Value, x: f32, y: f32, picked: impl FnOnce(Option<usize>) + Send + 'static) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    MENUS.lock().unwrap().get_or_insert_default().insert(token, Box::new(picked));
    unsafe { ffi::taq_menu(ffi::c(&rows.to_string()).as_ptr(), x.into(), y.into(), token) }
}

pub(super) fn menu_done(token: u64, index: i32) {
    let f = MENUS.lock().unwrap().as_mut().and_then(|m| m.remove(&token));
    if let Some(f) = f {
        f(usize::try_from(index).ok());
    }
}

/// The share menu for web links and files.
pub fn share(items: &[String], x: f32, y: f32) {
    unsafe { ffi::taq_share(ffi::c(&Value::from(items).to_string()).as_ptr(), x.into(), y.into()) }
}

pub fn quick_look(file: &Path) {
    unsafe { ffi::taq_quick_look(ffi::c(&file.to_string_lossy()).as_ptr()) }
}

/// A tap on trackpads that can.
pub fn haptic() {
    unsafe { ffi::taq_haptic() }
}

/// Put the glass where `scene` says (see `Scene` in Native.swift).
pub fn glass(scene: &Value) {
    unsafe { ffi::taq_glass(ffi::c(&scene.to_string()).as_ptr()) }
}

/// Clicks on the floating Messages button: a face's index, or `None` for the rest of it.
pub fn on_dock(f: impl Fn(Option<usize>) + Send + Sync + 'static) {
    let _ = DOCK.set(Box::new(f));
}

/// Clicks on the glass bars: the bar's id and which button.
pub fn on_bar(f: impl Fn(String, usize) + Send + Sync + 'static) {
    let _ = BAR.set(Box::new(f));
}

/// Typing, keys and clicks in the search window.
pub fn on_palette(f: impl Fn(String) + Send + Sync + 'static) {
    let _ = PALETTE.set(Box::new(f));
}

/// Give macOS one of our icons to draw on glass.
pub fn icon(name: &str, svg: &str) {
    unsafe { ffi::taq_icon(ffi::c(name).as_ptr(), ffi::c(svg).as_ptr()) }
}

/// This macOS has Liquid Glass (26 or later); earlier ones get blur.
pub fn liquid() -> bool {
    unsafe { ffi::taq_liquid() }
}

/// Hear clicks on Spotlight results; they arrive like a clicked notification. Call at launch.
pub fn spotlight_listen() {
    unsafe { ffi::taq_spotlight_listen() }
}

/// Replace what Spotlight finds with these people: `{id, name, username, file}`.
pub fn spotlight(people: &Value) {
    unsafe { ffi::taq_spotlight(ffi::c(&people.to_string()).as_ptr()) }
}
