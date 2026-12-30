//! How you watched the reel on screen, told to Instagram the way its website does: that it came up,
//! when its video started and stopped, how often it looped, and how long it was on screen. So it
//! can stop repeating reels, and creators get their numbers. Nothing is kept here: once a reel is
//! gone, so is what was measured. Off, measuring included, unless "Stop repeating reels" is on in Settings.

use std::time::{Duration, Instant};

use gpui_kit::{App, Global, Task};

use crate::data::{Data, ReelEvent};

/// How often the reel on screen is looked at.
const TICK: Duration = Duration::from_millis(250);
/// The most one look may add to the time on screen: a longer gap is the PC sleeping, not you watching.
const LONGEST_GAP: Duration = Duration::from_secs(1);
/// The position jumping back by more than this (ms) is the video starting over.
const LOOP_JUMP: u64 = 500;
/// How long quitting waits for Instagram's page to save what it hasn't sent yet.
const SAVE_WAIT: Duration = Duration::from_millis(150);

/// The video as it is right now (positions in ms).
#[derive(Clone, Copy)]
struct Video {
    playing: bool,
    at: u64,
    duration: u64,
}

/// One stretch of playing, from start to pause.
struct Play {
    asked: Instant,
    from: u64,
    /// The latest position.
    at: u64,
    duration: u64,
    /// Loaded and really playing.
    moving: bool,
    loops: u32,
}

impl Play {
    fn paused(self) -> ReelEvent {
        ReelEvent::Paused { from: self.from, at: self.at, duration: self.duration, loops: self.loops }
    }
}

/// What a series of looks at one reel adds up to. No clock or player in here, so tests can drive it.
struct Watch {
    /// Time on screen so far; `None` while the window is hidden or minimized.
    up: Option<Duration>,
    looked: Instant,
    play: Option<Play>,
}

impl Watch {
    fn new(now: Instant) -> Self {
        Self { up: None, looked: now, play: None }
    }

    /// Look at the reel: what happened since the last look, in the order the website reports it.
    fn look(&mut self, now: Instant, visible: bool, video: Option<Video>) -> Vec<ReelEvent> {
        let mut out = Vec::new();
        let gap = now.duration_since(std::mem::replace(&mut self.looked, now)).min(LONGEST_GAP);
        if let Some(up) = &mut self.up {
            *up += gap;
        } else if visible {
            self.up = Some(Duration::ZERO);
            out.push(ReelEvent::Shown);
        }
        if let Some(v) = video {
            if let Some(p) = &mut self.play {
                if !p.moving && v.at != p.at {
                    p.moving = true;
                    out.push(ReelEvent::Started { at: p.from, delay: now.duration_since(p.asked).as_millis() as u64 });
                } else if v.at + LOOP_JUMP < p.at {
                    p.loops += 1;
                }
                (p.at, p.duration) = (v.at, v.duration);
                // Windows' player also says it's paused for a moment while it loads.
                if !v.playing && p.moving {
                    out.extend(self.play.take().map(Play::paused));
                }
            } else if v.playing {
                self.play = Some(Play { asked: now, from: v.at, at: v.at, duration: v.duration, moving: false, loops: 0 });
                out.push(ReelEvent::Start { at: v.at });
            }
        }
        if !visible {
            out.extend(self.left());
        }
        out
    }

    /// The last look.
    fn end(mut self, now: Instant, video: Option<Video>) -> Vec<ReelEvent> {
        let mut out = self.look(now, self.up.is_some(), video);
        out.extend(self.play.take().map(Play::paused));
        out.extend(self.left());
        out
    }

    fn left(&mut self) -> Option<ReelEvent> {
        self.up.take().map(|up| ReelEvent::Left { ms: up.as_millis() as u64 })
    }

    /// Its video should start any moment.
    fn waiting(&self) -> bool {
        self.play.as_ref().is_none_or(|p| !p.moving)
    }
}

struct Reel {
    post: u64,
    index: usize,
    /// Its video, as `media` knows it.
    key: String,
    /// Reports about it so far.
    seq: u32,
    watch: Watch,
    _tick: Task<()>,
}

#[derive(Default)]
struct Watching {
    reel: Option<Reel>,
    /// Something was reported in this run.
    told: bool,
}
impl Global for Watching {}

/// At startup: quitting ends the reel on screen too, and gives Instagram's page a moment to save it.
pub fn init(cx: &mut App) {
    cx.on_app_quit(|cx| {
        leave(cx);
        let told = cx.default_global::<Watching>().told;
        if told {
            cx.global::<Data>().0.closing();
        }
        let wait = cx.background_executor().timer(if told { SAVE_WAIT } else { Duration::ZERO });
        async move { wait.await }
    })
    .detach();
}

/// The reel at `index` in the Reels tab is on screen (its video plays as `key`).
pub fn show(cx: &mut App, post: u64, index: usize, key: &str) {
    if watching(cx, key) {
        return;
    }
    leave(cx);
    if !crate::settings::watch_time() {
        return;
    }
    let tick = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(TICK).await;
            cx.update(look);
        }
    });
    let reel = Reel { post, index, key: key.to_owned(), seq: 0, watch: Watch::new(Instant::now()), _tick: tick };
    cx.default_global::<Watching>().reel = Some(reel);
    look(cx);
}

/// Is `key` the reel on screen?
pub fn watching(cx: &App, key: &str) -> bool {
    cx.try_global::<Watching>().and_then(|w| w.reel.as_ref()).is_some_and(|r| r.key == key)
}

/// The reel was drawn. Until its video plays that's a look too, so its start is timed to the frame.
pub fn drawn(cx: &mut App) {
    if cx.try_global::<Watching>().and_then(|w| w.reel.as_ref()).is_some_and(|r| r.watch.waiting()) {
        look(cx);
    }
}

/// The reel is going away (the next one, another tab, quitting). Call it while its video is still loaded.
pub fn leave(cx: &mut App) {
    let Some(Reel { post, index, key, mut seq, watch, .. }) = cx.default_global::<Watching>().reel.take() else { return };
    let events = watch.end(Instant::now(), video(cx, &key));
    tell(cx, post, index, &mut seq, events);
}

fn look(cx: &mut App) {
    let Some(mut reel) = cx.default_global::<Watching>().reel.take() else { return };
    let events = reel.watch.look(Instant::now(), net::tray::main_window_on_screen(), video(cx, &reel.key));
    tell(cx, reel.post, reel.index, &mut reel.seq, events);
    cx.default_global::<Watching>().reel = Some(reel);
}

fn video(cx: &App, key: &str) -> Option<Video> {
    let playing = crate::media::is_playing(cx, key);
    // Told to play but still loading: at the start, its length not known yet.
    let (at, duration) = crate::media::progress(cx, key).or(playing.then_some((0, 0)))?;
    Some(Video { playing, at, duration })
}

fn tell(cx: &mut App, post: u64, index: usize, seq: &mut u32, events: Vec<ReelEvent>) {
    if events.is_empty() || !crate::settings::watch_time() {
        return;
    }
    cx.default_global::<Watching>().told = true;
    let data = cx.global::<Data>().0.clone();
    for e in events {
        // The website numbers a reel's video reports only.
        if matches!(e, ReelEvent::Start { .. } | ReelEvent::Started { .. } | ReelEvent::Paused { .. }) {
            *seq += 1;
        }
        data.reel_event(post, index, *seq, e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks at a reel every `TICK`; `video` says what it's doing at each.
    fn run(w: &mut Watch, t: &mut Instant, looks: &[(bool, Option<(bool, u64)>)]) -> Vec<ReelEvent> {
        let mut out = Vec::new();
        for (visible, v) in looks {
            out.extend(w.look(*t, *visible, v.map(|(playing, at)| Video { playing, at, duration: 1000 })));
            *t += TICK;
        }
        out
    }

    #[test]
    fn skipped_after_a_moment() {
        let mut t = Instant::now();
        let mut w = Watch::new(t);
        // The player says "paused" once while it loads.
        let mut e = run(&mut w, &mut t, &[(true, Some((true, 0))), (true, Some((false, 0))), (true, Some((true, 200)))]);
        e.extend(w.end(t, Some(Video { playing: true, at: 450, duration: 1000 })));
        assert_eq!(
            e,
            [
                ReelEvent::Shown,
                ReelEvent::Start { at: 0 },
                ReelEvent::Started { at: 0, delay: 500 },
                ReelEvent::Paused { from: 0, at: 450, duration: 1000, loops: 0 },
                ReelEvent::Left { ms: 750 },
            ]
        );
    }

    #[test]
    fn skipped_before_it_loaded() {
        let mut t = Instant::now();
        let mut w = Watch::new(t);
        let e = run(&mut w, &mut t, &[(true, Some((true, 0)))]);
        assert_eq!(e, [ReelEvent::Shown, ReelEvent::Start { at: 0 }]);
        assert_eq!(w.end(t, Some(Video { playing: true, at: 0, duration: 0 })), [ReelEvent::Paused { from: 0, at: 0, duration: 0, loops: 0 }, ReelEvent::Left { ms: 250 }]);
    }

    #[test]
    fn loops_pause_and_resume() {
        let mut t = Instant::now();
        let mut w = Watch::new(t);
        // Plays through twice, pauses at 300, goes on from there.
        let e = run(
            &mut w,
            &mut t,
            &[(true, Some((true, 0))), (true, Some((true, 900))), (true, Some((true, 50))), (true, Some((true, 950))), (true, Some((true, 100))), (true, Some((false, 300))), (true, Some((false, 300)))],
        );
        assert_eq!(e[3..], [ReelEvent::Paused { from: 0, at: 300, duration: 1000, loops: 2 }]);
        let mut e = run(&mut w, &mut t, &[(true, Some((true, 300))), (true, Some((true, 500)))]);
        e.extend(w.end(t, Some(Video { playing: true, at: 600, duration: 1000 })));
        assert_eq!(
            e,
            [
                ReelEvent::Start { at: 300 },
                ReelEvent::Started { at: 300, delay: 250 },
                ReelEvent::Paused { from: 300, at: 600, duration: 1000, loops: 0 },
                ReelEvent::Left { ms: 9 * 250 },
            ]
        );
    }

    #[test]
    fn hidden_window_does_not_count() {
        let mut t = Instant::now();
        let mut w = Watch::new(t);
        let playing = Some((true, 0));
        let e = run(&mut w, &mut t, &[(true, playing), (true, playing), (false, playing), (false, playing), (false, playing), (true, playing), (false, playing), (false, playing)]);
        assert_eq!(e, [ReelEvent::Shown, ReelEvent::Start { at: 0 }, ReelEvent::Left { ms: 500 }, ReelEvent::Shown, ReelEvent::Left { ms: 250 }]);
    }

    #[test]
    fn a_sleeping_pc_does_not_count() {
        let t = Instant::now();
        let mut w = Watch::new(t);
        w.look(t, true, None);
        assert_eq!(w.end(t + Duration::from_secs(3600), None), [ReelEvent::Left { ms: 1000 }]);
    }
}
