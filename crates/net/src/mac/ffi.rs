//! What Rust calls in Swift, and what Swift calls back. Strings are UTF-8 and valid for the call.

use std::{
    ffi::{CStr, CString, c_char, c_void},
    sync::Arc,
};

use super::{accent, host::{self, View}, media::Shared, toast::{self, Action}, tray::{self, TrayEvent}};

unsafe extern "C" {
    pub fn taq_run_js(view: u8, js: *const c_char);
    pub fn taq_navigate(view: u8, url: *const c_char);
    pub fn taq_login(show: bool);
    pub fn taq_stores(ids: *const c_char);
    pub fn taq_uuid(len: *mut usize) -> *mut u8;
    pub fn taq_http(url: *const c_char, accept: *const c_char, max: usize, len: *mut usize) -> *mut u8;
    pub fn taq_player_new(url: *const c_char, width: u32, height: u32, looping: bool, ctx: usize) -> *mut c_void;
    pub fn taq_player_close(p: *mut c_void);
    pub fn taq_player_play(p: *mut c_void);
    pub fn taq_player_pause(p: *mut c_void);
    pub fn taq_player_playing(p: *mut c_void) -> bool;
    pub fn taq_player_mute(p: *mut c_void, on: bool);
    pub fn taq_player_muted(p: *mut c_void) -> bool;
    pub fn taq_player_volume(p: *mut c_void, v: f32);
    pub fn taq_player_seek(p: *mut c_void, ms: u64);
    pub fn taq_player_progress(p: *mut c_void, position: *mut u64, duration: *mut u64);
    pub fn taq_thumbnail(path: *const c_char, max: u32, width: *mut u32, height: *mut u32, len: *mut usize) -> *mut u8;
    pub fn taq_emoji(emoji: *const c_char, side: u32, len: *mut usize) -> *mut u8;
    pub fn taq_record(path: *const c_char) -> i32;
    pub fn taq_record_stop();
    pub fn taq_to_m4a(from: *const c_char, to: *const c_char) -> bool;
    pub fn taq_accent() -> u32;
    pub fn taq_dark() -> bool;
    pub fn taq_watch_theme();
    pub fn taq_window_show();
    pub fn taq_window_hide();
    pub fn taq_window_on_screen() -> bool;
    pub fn taq_window_dark(dark: bool);
    pub fn taq_badge(n: u32);
    pub fn taq_bounce();
    pub fn taq_tray_start();
    pub fn taq_login_item(on: bool) -> bool;
    pub fn taq_toast_start();
    pub fn taq_toast(tag: *const c_char, title: *const c_char, body: *const c_char, reply: bool, icon: *const c_char);
    pub fn taq_memory() -> u64;
    fn free(p: *mut c_void);
}

pub fn c(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| CString::new(s.replace('\0', "")).unwrap_or_default())
}

/// Take bytes Swift made with `malloc`. `None` for null.
pub fn bytes(p: *mut u8, len: usize) -> Option<Vec<u8>> {
    if p.is_null() {
        return None;
    }
    let out = unsafe { std::slice::from_raw_parts(p, len) }.to_vec();
    unsafe { free(p.cast()) };
    Some(out)
}

unsafe fn text(s: *const c_char) -> String {
    unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
}

fn view(v: u8) -> View {
    if v == View::Realtime as u8 { View::Realtime } else { View::Main }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn taqr_message(v: u8, json: bool, s: *const c_char) {
    host::message(view(v), json, unsafe { text(s) });
}

#[unsafe(no_mangle)]
extern "C" fn taqr_navigated(v: u8, ok: bool) {
    host::navigated(view(v), ok);
}

#[unsafe(no_mangle)]
extern "C" fn taqr_crashed(v: u8) {
    host::crashed(view(v));
}

#[unsafe(no_mangle)]
extern "C" fn taqr_login_closed() {
    host::login_closed();
}

/// The script a view runs before every page.
#[unsafe(no_mangle)]
extern "C" fn taqr_script(v: u8) -> *mut c_char {
    c(if view(v) == View::Main { host::BRIDGE_JS } else { host::REALTIME_JS }).into_raw()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn taqr_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn taqr_frame(ctx: usize, width: u32, height: u32, stride: usize, bgra: *const u8) {
    // SAFETY: Swift's own reference keeps it alive until `taqr_player_gone`.
    unsafe { &*(ctx as *const Shared) }.frame(width, height, stride, bgra);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn taqr_player_gone(ctx: usize) {
    drop(unsafe { Arc::from_raw(ctx as *const Shared) });
}

#[unsafe(no_mangle)]
extern "C" fn taqr_theme_changed() {
    if let Some(f) = accent::CHANGED.get() {
        f();
    }
}

#[unsafe(no_mangle)]
extern "C" fn taqr_tray(event: i32) {
    if let Some(f) = tray::EVENT.get() {
        f(match event {
            0 => TrayEvent::Open,
            1 => TrayEvent::Quit,
            n => TrayEvent::Go(n as usize - 1),
        });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn taqr_toast(tag: *const c_char, reply: *const c_char) {
    let tag = unsafe { text(tag) };
    if let Some(f) = toast::ACTION.get() {
        f(if reply.is_null() { Action::Open { tag } } else { Action::Reply { tag, text: unsafe { text(reply) } } });
    }
}
