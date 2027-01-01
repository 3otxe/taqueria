//! What's playing: one video or sound at a time, like Instagram. Starting something stops the
//! previous one. Video frames arrive on a Windows worker thread; a GPUI task redraws only the views
//! that show what plays (they register through [`frame`] or [`watch`]), not the whole window.

use std::{
    sync::{Arc, Mutex},
    task::{Poll, Waker},
    time::Duration,
};

use gpui_kit::{App, AppContext as _, EntityId, Global, RenderImage, Task, Window};
use net::media::Player;

/// How often views showing an audio clip's progress redraw (audio has no frames to wake them).
const AUDIO_TICK: Duration = Duration::from_millis(200);

struct NowPlaying {
    key: String,
    player: Player,
    /// The newest frame as a GPUI image, and its frame number.
    image: Option<(u64, Arc<RenderImage>)>,
    /// Views that drew this in their last render; each new frame notifies only these.
    watchers: Vec<EntityId>,
    /// Audio only: redraws the watchers while it plays.
    _tick: Option<Task<()>>,
}

impl NowPlaying {
    fn new(key: &str, player: Player) -> Self {
        Self { key: key.to_owned(), player, image: None, watchers: Vec::new(), _tick: None }
    }

    /// The newest frame as an image, and the one it replaces (for its GPU tile to be freed).
    fn newest(&mut self) -> (Option<Arc<RenderImage>>, Option<Arc<RenderImage>>) {
        let shown = self.image.as_ref();
        if self.player.frame_seq() == shown.map_or(0, |(s, _)| *s) {
            return (shown.map(|(_, i)| i.clone()), None);
        }
        // Taken, not copied; None if this frame's number is out but its pixels aren't stored yet.
        let Some(f) = self.player.take_frame() else { return (shown.map(|(_, i)| i.clone()), None) };
        let Some(img) = ui::assets::bgra_to_render_image(f.width, f.height, f.bgra) else { return (None, None) };
        let old = self.image.replace((f.seq, img.clone()));
        (Some(img), old.map(|(_, i)| i))
    }
}

#[derive(Default)]
struct Wake {
    dirty: bool,
    waker: Option<Waker>,
}

pub struct Media {
    now: Option<NowPlaying>,
    /// The next reel, paused on its first frame, and what loads it (see [`preload`]).
    next: Option<NowPlaying>,
    loading: Option<(String, Task<()>)>,
    /// The reel to play as soon as its first frame is there.
    wanted: Option<String>,
    /// The reel just left and its last frame, shown while it slides away.
    last: Option<(String, Arc<RenderImage>)>,
    wake: Arc<Mutex<Wake>>,
    /// Volume for everything that plays (0 – 1), kept across videos and runs.
    volume: f32,
    /// Mute, shared the same way: muting one video mutes the next.
    muted: bool,
    /// Frames to free on the next render: `App::drop_image` skips the window that is mid-render,
    /// so a frame dropped without that window would stay in its GPU atlas for good.
    to_drop: Vec<Arc<RenderImage>>,
}

impl Default for Media {
    fn default() -> Self {
        let (volume, muted) = crate::settings::sound();
        Self { now: None, next: None, loading: None, wanted: None, last: None, wake: Arc::default(), volume, muted, to_drop: Vec::new() }
    }
}

pub fn volume(cx: &App) -> f32 {
    cx.try_global::<Media>().map_or(1.0, |m| m.volume)
}

/// Set the volume (and unmute) for what plays now and later.
pub fn set_volume(cx: &mut App, v: f32) {
    let m = cx.default_global::<Media>();
    m.volume = v.clamp(0., 1.);
    m.muted = false;
    if let Some(n) = &m.now {
        n.player.set_volume(m.volume);
        n.player.set_muted(false);
    }
    crate::settings::save_sound(m.volume, false);
}

/// Give a new player the shared volume and mute.
fn apply_sound(cx: &App, player: &Player) {
    player.set_volume(volume(cx));
    player.set_muted(cx.try_global::<Media>().is_some_and(|m| m.muted));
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
            cx.update(redraw_watchers);
        }
    })
    .detach();
}

/// Redraw the views showing what plays. Before any view has registered (the click that started it
/// may not have redrawn yet), fall back to redrawing every window once so the first frame shows.
fn redraw_watchers(cx: &mut App) {
    start_wanted(cx);
    let watchers = cx.try_global::<Media>().and_then(|m| m.now.as_ref()).map(|n| n.watchers.clone()).unwrap_or_default();
    if watchers.is_empty() {
        cx.refresh_windows();
    }
    for id in watchers {
        cx.notify(id);
    }
}

/// The view being rendered shows `key` (a progress line, a play button…): redraw it on each new
/// frame, and every [`AUDIO_TICK`] for audio. Call it from render while `key` is current.
pub fn watch(window: &Window, cx: &mut App, key: &str) {
    let Some(n) = cx.default_global::<Media>().now.as_mut().filter(|n| n.key == key) else { return };
    let id = window.current_view();
    if !n.watchers.contains(&id) {
        n.watchers.push(id);
    }
}

/// Is `key` the thing loaded (playing or paused), or about to be?
pub fn is_current(cx: &App, key: &str) -> bool {
    is_wanted(cx, key) || cx.try_global::<Media>().and_then(|m| m.now.as_ref()).is_some_and(|n| n.key == key)
}

pub fn is_playing(cx: &App, key: &str) -> bool {
    is_wanted(cx, key) || cx.try_global::<Media>().and_then(|m| m.now.as_ref()).is_some_and(|n| n.key == key && n.player.is_playing())
}

fn is_wanted(cx: &App, key: &str) -> bool {
    cx.try_global::<Media>().and_then(|m| m.wanted.as_deref()) == Some(key)
}

/// (position, duration) in ms of `key`, if it's loaded.
pub fn progress(cx: &App, key: &str) -> Option<(u64, u64)> {
    cx.try_global::<Media>().and_then(|m| m.now.as_ref()).filter(|n| n.key == key).map(|n| n.player.progress())
}

/// Stop whatever plays (closing a story, leaving a chat…).
pub fn stop(cx: &mut App) {
    crate::reel_watch::leave(cx);
    unload(cx);
    drop_preloaded(cx);
}

fn unload(cx: &mut App) {
    let media = cx.default_global::<Media>();
    media.wanted = None;
    if let Some((_, img)) = media.now.take().and_then(|n| n.image) {
        media.to_drop.push(img);
    }
}

/// Stop this reel and move on: the one loaded ahead stays, and so does this one's last frame.
pub fn stop_for_next(cx: &mut App) {
    crate::reel_watch::leave(cx);
    drop_last(cx);
    let media = cx.default_global::<Media>();
    media.wanted = None;
    media.last = media.now.take().and_then(|n| Some((n.key, n.image?.1)));
}

/// The reel just left is out of sight.
pub fn drop_last(cx: &mut App) {
    let media = cx.default_global::<Media>();
    if let Some((_, img)) = media.last.take() {
        media.to_drop.push(img);
    }
}

/// Free what's loaded ahead: you left Reels, or the app went to the tray.
fn drop_preloaded(cx: &mut App) {
    drop_last(cx);
    let media = cx.default_global::<Media>();
    if media.wanted.is_none() {
        media.loading = None;
        media.to_drop.extend(media.next.take().and_then(|n| Some(n.image?.1)));
    }
}

/// Load a reel up to its first frame, behind the one playing, so [`play_reel`] starts it at once.
/// One at a time: a second player is about 10 MB. A memory trim leaves it alone, it plays next.
pub fn preload(cx: &mut App, key: &str, url: &str, (w, h): (u32, u32)) {
    if crate::demo::on() || cx.default_global::<Media>().loading.as_ref().is_some_and(|(k, _)| k == key) {
        return;
    }
    let on_frame = on_frame(cx);
    let (k, url) = (key.to_owned(), url.to_owned());
    // Windows takes 20 ms and up to open one: not on the UI thread.
    let player = cx.background_spawn(async move { Player::video(&url, w, h, true, on_frame) });
    let task = cx.spawn(async move |cx| {
        let player = player.await;
        cx.update(|cx| match player {
            Ok(p) => {
                cx.default_global::<Media>().next = Some(NowPlaying::new(&k, p));
                redraw_watchers(cx);
            }
            Err(e) => {
                eprintln!("[media] video: {e}");
                if is_wanted(cx, &k) {
                    crate::nav::toast(cx, "Couldn't play this video", "", 3);
                } else {
                    // Tried again when you get to it.
                    cx.default_global::<Media>().loading = None;
                }
            }
        });
    });
    let media = cx.default_global::<Media>();
    media.to_drop.extend(media.next.take().and_then(|n| Some(n.image?.1)));
    media.loading = Some((key.to_owned(), task));
}

/// Play a reel: at once if it was loaded ahead, else as soon as it is. Never holds up the UI.
pub fn play_reel(cx: &mut App, key: &str, url: &str, size: (u32, u32)) {
    if crate::demo::on() {
        return;
    }
    unload(cx);
    preload(cx, key, url, size);
    cx.default_global::<Media>().wanted = Some(key.to_owned());
    start_wanted(cx);
}

/// Start the reel that's waited for. Only once its first frame is there: until then Windows is
/// opening it, and anything asked of the player waits for that.
fn start_wanted(cx: &mut App) {
    let media = cx.default_global::<Media>();
    let Some(now) = media.next.take_if(|n| media.wanted.as_ref() == Some(&n.key) && n.player.frame_seq() > 0) else { return };
    (media.wanted, media.loading) = (None, None);
    apply_sound(cx, &now.player);
    now.player.play();
    cx.default_global::<Media>().now = Some(now);
}

/// A reel beside the one playing: the last frame of the one just left, the first of the one loaded ahead.
pub fn still(cx: &mut App, key: &str) -> Option<Arc<RenderImage>> {
    let media = cx.default_global::<Media>();
    if let Some((_, img)) = media.last.as_ref().filter(|(k, _)| k == key) {
        return Some(img.clone());
    }
    let (img, old) = media.next.as_mut().filter(|n| n.key == key)?.newest();
    media.to_drop.extend(old);
    img
}

/// Pause whatever plays (hiding to the tray); a click resumes it.
pub fn pause(cx: &mut App) {
    // A reel still loading must not start in the tray.
    cx.default_global::<Media>().wanted = None;
    drop_preloaded(cx);
    if let Some(n) = cx.try_global::<Media>().and_then(|m| m.now.as_ref())
        && n.player.is_playing()
    {
        n.player.pause();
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

/// Toggle mute for `key` and everything after it; returns the new state.
pub fn toggle_mute(cx: &mut App, key: &str) -> bool {
    let m = cx.default_global::<Media>();
    m.muted = !m.muted;
    if let Some(n) = m.now.as_ref().filter(|n| n.key == key) {
        n.player.set_muted(m.muted);
    }
    let (v, muted) = (m.volume, m.muted);
    crate::settings::save_sound(v, muted);
    muted
}

/// Sound is off (shared by every video, so it shows right before one starts too).
pub fn is_muted(cx: &App, _key: &str) -> bool {
    cx.try_global::<Media>().is_some_and(|m| m.muted)
}

/// Played to the end.
pub fn ended(cx: &App, key: &str) -> bool {
    cx.try_global::<Media>().and_then(|m| m.now.as_ref()).is_some_and(|n| n.key == key && n.player.ended())
}

/// Click on a video: start it (drawn at `w × h` logical px), or pause / resume it.
pub fn toggle_video(cx: &mut App, key: &str, url: &str, w: f32, h: f32, looping: bool) {
    if crate::demo::on() || toggle_current(cx, key) {
        return;
    }
    if !crate::reel_watch::watching(cx, key) {
        crate::reel_watch::leave(cx);
    }
    unload(cx);
    drop_preloaded(cx);
    let (w, h) = frame_size(cx, w, h);
    let on_frame = on_frame(cx);
    match Player::video(url, w, h, looping, on_frame) {
        Ok(player) => {
            apply_sound(cx, &player);
            player.play();
            cx.default_global::<Media>().now = Some(NowPlaying::new(key, player));
        }
        Err(e) => {
            eprintln!("[media] video: {e}");
            crate::nav::toast(cx, "Couldn't play this video", "", 3);
        }
    }
}

/// Frames at the physical size they're shown at (zoom and display scale included).
fn frame_size(cx: &mut App, w: f32, h: f32) -> (u32, u32) {
    let scale = ui::zoom::zoom() * cx.windows().first().and_then(|w| w.update(cx, |_, win, _| win.scale_factor()).ok()).unwrap_or(1.);
    ((w * scale) as u32, (h * scale) as u32)
}

/// A reel's frames: 9:16, big enough to cover `w × h`. No taller than the video usually is: past that
/// the graphics card makes it bigger for free, and frames that size cost a lot of memory.
pub fn reel_size(window: &Window, w: f32, h: f32) -> (u32, u32) {
    let scale = ui::zoom::zoom() * window.scale_factor();
    let h = (h.max(w * 16. / 9.) * scale).min(1280.);
    ((h * 9. / 16.) as u32, h as u32)
}

/// What a player calls on each new frame, from its own thread: wakes the repaint loop.
fn on_frame(cx: &mut App) -> impl Fn() + Send + Sync + use<> {
    let wake = cx.default_global::<Media>().wake.clone();
    move || {
        let mut w = wake.lock().unwrap();
        w.dirty = true;
        if let Some(waker) = w.waker.take() {
            waker.wake();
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
            // Notes and voice messages are something you asked to hear: the video mute doesn't apply.
            player.set_volume(1.0);
            player.set_muted(false);
            let tick = cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(AUDIO_TICK).await;
                    let playing = cx.update(|cx| cx.try_global::<Media>().and_then(|m| m.now.as_ref()).is_some_and(|n| n.player.is_playing()));
                    if playing {
                        cx.update(redraw_watchers);
                    }
                }
            });
            let mut now = NowPlaying::new(key, player);
            now._tick = Some(tick);
            cx.default_global::<Media>().now = Some(now);
        }
        Err(e) => {
            eprintln!("[media] audio: {e}");
            crate::nav::toast(cx, "Couldn't play this audio", "", 3);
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
/// GPU tile is freed). The view rendering this is redrawn on each new frame (see [`watch`]).
pub fn frame(window: &mut Window, cx: &mut App, key: &str) -> Option<Arc<RenderImage>> {
    watch(window, cx, key);
    for img in std::mem::take(&mut cx.default_global::<Media>().to_drop) {
        cx.drop_image(img, Some(window));
    }
    let media = cx.default_global::<Media>();
    let (img, old) = media.now.as_mut().filter(|n| n.key == key)?.newest();
    if let Some(old) = old {
        // This runs mid-render: pass the window, or its atlas keeps every frame (gigabytes per minute).
        cx.drop_image(old, Some(window));
    }
    img
}

/// A feed video drawn in the last frame and how much of it showed (0 – 1).
struct Seen {
    key: String,
    url: String,
    w: f32,
    h: f32,
    shown: f32,
}

/// Feed autoplay: the most visible video plays, one scrolled out of view pauses.
#[derive(Default)]
struct Autoplay {
    seen: Vec<Seen>,
    /// Every key that ever autoplayed here, so videos elsewhere (a chat, a post) are left alone.
    feed_keys: std::collections::HashSet<String>,
    /// Paused by a click: stays paused until it leaves the screen.
    held: std::collections::HashSet<String>,
    /// Keys that already asked for the redraw that starts them (asked once while on screen).
    asked: std::collections::HashSet<String>,
}
impl Global for Autoplay {}

/// A feed video was drawn, `shown` of it on screen. Returns whether a redraw is needed so the
/// feed can start it.
pub fn offer(cx: &mut App, key: &str, url: &str, w: f32, h: f32, shown: f32) -> bool {
    let a = cx.default_global::<Autoplay>();
    a.feed_keys.insert(key.to_owned());
    let held = a.held.contains(key);
    a.seen.push(Seen { key: key.to_owned(), url: url.to_owned(), w, h, shown });
    let idle = cx.try_global::<Media>().and_then(|m| m.now.as_ref()).is_none_or(|n| n.key != key && !n.player.is_playing());
    shown >= 0.6 && !held && idle && cx.default_global::<Autoplay>().asked.insert(key.to_owned())
}

/// The person clicked a feed video: a pause sticks until it scrolls away.
pub fn hold(cx: &mut App, key: &str, on: bool) {
    let a = cx.default_global::<Autoplay>();
    if on {
        a.held.insert(key.to_owned());
    } else {
        a.held.remove(key);
    }
}

/// Once per feed render: play the most visible video, pause the one that scrolled away.
pub fn run_autoplay(cx: &mut App) {
    let a = cx.default_global::<Autoplay>();
    let seen = std::mem::take(&mut a.seen);
    // A frame where no feed video was drawn (list items not repainted) says nothing about what scrolled
    // away; clearing holds then would restart a video the person paused.
    if !seen.is_empty() {
        a.held.retain(|k| seen.iter().any(|s| &s.key == k && s.shown > 0.0));
        a.asked.retain(|k| seen.iter().any(|s| &s.key == k && s.shown > 0.0));
    }
    let held = a.held.clone();
    let feed_keys = a.feed_keys.clone();
    let now = cx.try_global::<Media>().and_then(|m| m.now.as_ref()).map(|n| (n.key.clone(), n.player.is_playing(), n.player.ended()));
    if let Some((key, playing, _)) = &now
        && *playing
        && feed_keys.contains(key)
        && !seen.iter().any(|s| &s.key == key && s.shown >= 0.3)
    {
        set_paused(cx, key, true);
    }
    let Some(best) = seen.iter().filter(|s| s.shown >= 0.6).max_by(|a, b| a.shown.total_cmp(&b.shown)) else { return };
    if held.contains(&best.key) {
        return;
    }
    match &now {
        Some((key, playing, ended)) if *key == best.key => {
            if !playing && !ended {
                set_paused(cx, key, false);
            }
        }
        Some((key, playing, _)) if !feed_keys.contains(key) && *playing => {}
        _ => {
            toggle_video(cx, &best.key, &best.url, best.w, best.h, true);
        }
    }
}

/// The message sound that's playing (dropping a `Player` stops it).
#[derive(Default)]
struct Ping(Option<Player>);
impl Global for Ping {}

/// A new message arrived: taqueria's own sound (Windows toasts for messages are silent), and
/// about one in ten times the "fahh".
pub fn message_sound(cx: &mut App) {
    const MESSAGE: &[u8] = include_bytes!("../../../assets/sounds/message.m4a");
    const FAHH: &[u8] = include_bytes!("../../../assets/sounds/fahh.m4a");
    if !crate::settings::message_sound() {
        return;
    }
    let roll = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() / 1000 % 10).unwrap_or(1);
    let (name, bytes) = if roll == 0 && crate::settings::fahh() { ("fahh.m4a", FAHH) } else { ("message.m4a", MESSAGE) };
    match Player::bundled(name, bytes, false) {
        Ok(p) => cx.default_global::<Ping>().0 = Some(p),
        Err(e) => eprintln!("[media] message sound: {e}"),
    }
}
