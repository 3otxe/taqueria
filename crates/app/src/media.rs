//! What's playing: one video or sound at a time, like Instagram. Starting something stops the
//! previous one. Video frames arrive on a Windows worker thread; a GPUI task repaints on each.

use std::{
    sync::{Arc, Mutex},
    task::{Poll, Waker},
};

use gpui_kit::{App, Global, RenderImage};
use net::media::Player;

struct NowPlaying {
    key: String,
    player: Player,
    /// The newest frame as a GPUI image, and its frame number.
    image: Option<(u64, Arc<RenderImage>)>,
}

#[derive(Default)]
struct Wake {
    dirty: bool,
    waker: Option<Waker>,
}

pub struct Media {
    now: Option<NowPlaying>,
    wake: Arc<Mutex<Wake>>,
    /// Volume for everything that plays (0 – 1), kept across videos.
    volume: f32,
}

impl Default for Media {
    fn default() -> Self {
        Self { now: None, wake: Arc::default(), volume: 1.0 }
    }
}

pub fn volume(cx: &App) -> f32 {
    cx.try_global::<Media>().map_or(1.0, |m| m.volume)
}

/// Set the volume (and unmute) for what plays now and later.
pub fn set_volume(cx: &mut App, v: f32) {
    let m = cx.default_global::<Media>();
    m.volume = v.clamp(0., 1.);
    if let Some(n) = &m.now {
        n.player.set_volume(m.volume);
        n.player.set_muted(false);
    }
}
impl Global for Media {}

/// Start the repaint loop (once, at startup).
pub fn init(cx: &mut App) {
    let wake = cx.default_global::<Media>().wake.clone();
    cx.spawn(async move |cx| {
        loop {
            std::future::poll_fn(|c| {
                let mut w = wake.lock().unwrap();
                if std::mem::take(&mut w.dirty) {
                    Poll::Ready(())
                } else {
                    w.waker = Some(c.waker().clone());
                    Poll::Pending
                }
            })
            .await;
            cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
}

/// Is `key` the thing loaded (playing or paused)?
pub fn is_current(cx: &App, key: &str) -> bool {
    cx.try_global::<Media>().and_then(|m| m.now.as_ref()).is_some_and(|n| n.key == key)
}

pub fn is_playing(cx: &App, key: &str) -> bool {
    cx.try_global::<Media>().and_then(|m| m.now.as_ref()).is_some_and(|n| n.key == key && n.player.is_playing())
}

/// (position, duration) in ms of `key`, if it's loaded.
pub fn progress(cx: &App, key: &str) -> Option<(u64, u64)> {
    cx.try_global::<Media>().and_then(|m| m.now.as_ref()).filter(|n| n.key == key).map(|n| n.player.progress())
}

/// Stop whatever plays (closing a story, leaving a chat…).
pub fn stop(cx: &mut App) {
    if let Some(n) = cx.default_global::<Media>().now.take()
        && let Some((_, img)) = n.image
    {
        cx.drop_image(img, None);
    }
}

/// Stop only if `key` is what plays (closing a note popup).
pub fn stop_if(cx: &mut App, key: &str) {
    if is_current(cx, key) {
        stop(cx);
    }
}

/// Pause or resume `key` (story viewer pause / hold).
pub fn set_paused(cx: &mut App, key: &str, paused: bool) {
    let Some(n) = cx.default_global::<Media>().now.as_ref().filter(|n| n.key == key) else { return };
    match (paused, n.player.is_playing()) {
        (true, true) => n.player.pause(),
        (false, false) if !n.player.ended() => n.player.play(),
        _ => {}
    }
}

/// Seek `key` to `ms`.
pub fn seek(cx: &mut App, key: &str, ms: u64) {
    if let Some(n) = cx.default_global::<Media>().now.as_ref().filter(|n| n.key == key) {
        n.player.seek(ms);
    }
}

/// Toggle mute on `key`; returns the new state.
pub fn toggle_mute(cx: &mut App, key: &str) -> bool {
    let Some(n) = cx.default_global::<Media>().now.as_ref().filter(|n| n.key == key) else { return false };
    let m = !n.player.is_muted();
    n.player.set_muted(m);
    m
}

pub fn is_muted(cx: &App, key: &str) -> bool {
    cx.try_global::<Media>().and_then(|m| m.now.as_ref()).is_some_and(|n| n.key == key && n.player.is_muted())
}

/// Played to the end.
pub fn ended(cx: &App, key: &str) -> bool {
    cx.try_global::<Media>().and_then(|m| m.now.as_ref()).is_some_and(|n| n.key == key && n.player.ended())
}

/// Click on a video: start it (drawn at `w × h` logical px), or pause / resume it.
pub fn toggle_video(cx: &mut App, key: &str, url: &str, w: f32, h: f32, looping: bool) {
    if toggle_current(cx, key) {
        return;
    }
    stop(cx);
    // Frames at the physical size they're shown at (zoom and display scale included).
    let scale = ui::zoom::zoom() * cx.windows().first().and_then(|w| w.update(cx, |_, win, _| win.scale_factor()).ok()).unwrap_or(1.);
    let wake = cx.default_global::<Media>().wake.clone();
    let on_frame = move || {
        let mut w = wake.lock().unwrap();
        w.dirty = true;
        if let Some(waker) = w.waker.take() {
            waker.wake();
        }
    };
    match Player::video(url, (w * scale) as u32, (h * scale) as u32, looping, on_frame) {
        Ok(player) => {
            player.set_volume(volume(cx));
            cx.default_global::<Media>().now = Some(NowPlaying { key: key.to_owned(), player, image: None });
        }
        Err(e) => {
            eprintln!("[media] video: {e}");
            crate::shell::toast(cx, "Couldn't play this video", "", 3);
        }
    }
}

/// Click on a voice note or music note: play, pause or resume it.
pub fn toggle_audio(cx: &mut App, key: &str, url: &str) {
    if toggle_current(cx, key) {
        return;
    }
    stop(cx);
    match Player::audio(url, false) {
        Ok(player) => {
            player.set_volume(volume(cx));
            cx.default_global::<Media>().now = Some(NowPlaying { key: key.to_owned(), player, image: None });
        }
        Err(e) => {
            eprintln!("[media] audio: {e}");
            crate::shell::toast(cx, "Couldn't play this audio", "", 3);
        }
    }
}

/// Pause / resume when `key` is already loaded; false otherwise.
fn toggle_current(cx: &mut App, key: &str) -> bool {
    let Some(n) = cx.default_global::<Media>().now.as_ref().filter(|n| n.key == key) else { return false };
    if n.player.is_playing() {
        n.player.pause();
    } else {
        if n.player.ended() {
            // Replay from the start, like a second click on Instagram.
            n.player.pause();
        }
        n.player.play();
    }
    true
}

/// The newest frame of `key` as an image (rebuilt only when a new frame arrived; the old one's
/// GPU tile is freed).
pub fn frame(cx: &mut App, key: &str) -> Option<Arc<RenderImage>> {
    let media = cx.default_global::<Media>();
    let n = media.now.as_mut().filter(|n| n.key == key)?;
    let seq = n.player.frame_seq();
    if seq == 0 {
        return None;
    }
    if n.image.as_ref().is_some_and(|(s, _)| *s == seq) {
        return n.image.as_ref().map(|(_, i)| i.clone());
    }
    let f = n.player.frame()?;
    let img = ui::assets::bgra_to_render_image(f.width, f.height, f.bgra)?;
    let old = n.image.replace((f.seq, img.clone()));
    if let Some((_, old)) = old {
        cx.drop_image(old, None);
    }
    Some(img)
}
