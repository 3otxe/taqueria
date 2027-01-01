//! Notifications, with a Reply box for messages.

use std::{path::Path, sync::{Mutex, OnceLock}};

use super::ffi;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// The notification was clicked: bring Lumen up on this conversation.
    Open { tag: String },
    /// Text typed into the Reply box and sent.
    Reply { tag: String, text: String },
    /// Calls aren't on the Mac yet, so these two never come.
    Call { join: bool },
    CallIgnore,
}

static ACTION: OnceLock<Box<dyn Fn(Action) + Send + Sync>> = OnceLock::new();
/// Clicked before anyone listened: a Spotlight result or notification that opened the app.
static EARLY: Mutex<Vec<Action>> = Mutex::new(Vec::new());

pub(super) fn arrived(a: Action) {
    let mut early = EARLY.lock().unwrap();
    match ACTION.get() {
        Some(f) => {
            drop(early);
            f(a)
        }
        None => early.push(a),
    }
}

#[derive(Clone)]
pub struct Toasts;

impl Toasts {
    /// `on_action` runs on a worker thread; forward it, don't block.
    pub fn start(on_action: impl Fn(Action) + Send + Sync + 'static) -> Toasts {
        if ACTION.set(Box::new(on_action)).is_ok() {
            unsafe { ffi::taq_toast_start() };
            let early = std::mem::take(&mut *EARLY.lock().unwrap());
            early.into_iter().for_each(arrived);
        }
        Toasts
    }

    /// Show (or replace, per `tag`) a message notification with a Reply box.
    pub fn show(&self, tag: &str, title: &str, body: &str, icon: Option<&Path>) {
        send(tag, title, body, true, icon);
    }

    /// A notification without a Reply box (likes, follows, comments).
    pub fn show_plain(&self, tag: &str, title: &str, body: &str, icon: Option<&Path>) {
        send(tag, title, body, false, icon);
    }

    pub fn show_call(&self, _caller: &str, _video: bool) {}

    pub fn hide_call(&self) {}
}

fn send(tag: &str, title: &str, body: &str, reply: bool, icon: Option<&Path>) {
    let icon = icon.map(|p| ffi::c(&p.to_string_lossy()));
    unsafe { ffi::taq_toast(ffi::c(tag).as_ptr(), ffi::c(title).as_ptr(), ffi::c(body).as_ptr(), reply, icon.as_ref().map_or(std::ptr::null(), |i| i.as_ptr())) }
}
