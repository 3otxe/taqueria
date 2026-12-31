//! Call hotkeys. There are no calls on the Mac yet, so nothing listens.

use std::sync::atomic::AtomicU32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hotkey {
    Mute,
    /// Push-to-talk held (`true`) or let go.
    Talk(bool),
}

pub static PTT_KEY: AtomicU32 = AtomicU32::new(0);

pub fn start(_on: impl Fn(Hotkey) + Send + Sync + 'static) {}

pub fn set_active(_on: bool) {}

pub fn capture() -> Option<u32> {
    None
}

pub fn key_name(vk: u32) -> String {
    if vk == 0 { "Off".into() } else { format!("Key {vk}") }
}
