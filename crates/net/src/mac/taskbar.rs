//! The Dock icon: its badge and bounce. Named like the Windows module the app asks for.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::ffi;

pub static GAME_MODE: AtomicBool = AtomicBool::new(true);

/// Game mode is Windows only.
pub fn game_running() -> bool {
    false
}

/// Bounce the Dock icon once, if the app isn't in front.
pub fn flash() {
    unsafe { ffi::taq_bounce() }
}

/// Show `n` unread chats on the Dock icon (none at 0). Cheap to call every frame.
pub fn set_badge(n: u32) {
    static LAST: AtomicU32 = AtomicU32::new(0);
    if LAST.swap(n, Ordering::Relaxed) != n {
        unsafe { ffi::taq_badge(n) }
    }
}

pub const JUMPS: [(&str, &str); 4] = [("home", "Home"), ("messages", "Messages"), ("notifications", "Notifications"), ("new-message", "New message")];

pub fn go_arg() -> usize {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == "--go").and_then(|i| args.get(i + 1)).and_then(|t| JUMPS.iter().position(|j| j.0 == t)).map_or(0, |i| i + 1)
}

/// The menu bar icon has these.
pub fn set_jump_list() -> Result<(), String> {
    Ok(())
}
