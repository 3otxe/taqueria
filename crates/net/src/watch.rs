//! New-message delivery by polling. Instagram's web realtime stream is
//! a binary protocol decoded by its own WASM, which the slim page can't run; polling keeps WebView2
//! at ~70 MB. Swap this for a push source later without touching callers: they only see `Update`s.
//!
//! - focused: inbox every `inbox_every`, the open thread every `thread_every`
//! - unfocused or minimized: the inbox only, every `background_every` (new-message notifications)
//! - while Instagram's chat socket is connected (`set_socket`), it pokes on activity, so polling
//!   relaxes to `socket_every`, a safety net; when the socket drops, check now and go back to the
//!   normal pace
//! - `poke()` (open a thread, after sending, on refocus): check now. Instagram's thread query can
//!   lag its inbox by a beat, so an unchanged thread is re-checked a few times right after a poke
//!   (`settle_every` ×1, ×2, ×4), focused or not
//! - errors back off ×2 up to `max_backoff`; unchanged results are not re-sent

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    time::{Duration, Instant},
};

use crate::api::{DirectMessage, InboxThread, Page};

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Inbox(Page<InboxThread>),
    Thread { id: String, messages: Vec<DirectMessage> },
    /// A check failed; the next one is pushed back. The string is for logs.
    Error(String),
}

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub inbox_every: Duration,
    pub thread_every: Duration,
    /// Inbox interval while Lumen isn't focused.
    pub background_every: Duration,
    /// Inbox and thread interval while the chat socket is connected (it pokes on activity).
    pub socket_every: Duration,
    pub max_backoff: Duration,
    /// First re-check of an unchanged thread after a poke (then ×2, ×4).
    pub settle_every: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        // Instagram's chat socket pokes us the moment something happens, but its hidden page can go
        // quiet without the socket closing; so the fallback stays fast enough that nothing waits long.
        Timing {
            inbox_every: Duration::from_secs(5),
            thread_every: Duration::from_millis(2500),
            background_every: Duration::from_secs(10),
            socket_every: Duration::from_secs(5),
            max_backoff: Duration::from_secs(120),
            settle_every: Duration::from_millis(600),
        }
    }
}

impl Timing {
    fn inbox(&self, focused: bool, socket: bool) -> Duration {
        // Game mode: the socket still pokes on new messages; the fallback poll backs off.
        let base = if focused { self.inbox_every } else if crate::taskbar::game_running() { self.background_every * 3 } else { self.background_every };
        if socket { base.max(self.socket_every) } else { base }
    }

    fn thread(&self, socket: bool) -> Duration {
        if socket { self.thread_every.max(self.socket_every / 2) } else { self.thread_every }
    }
}

enum Ctl {
    Focused(bool),
    Thread(Option<String>),
    Socket(bool),
    Poke,
    Stop,
}

/// Handle to the polling thread. Dropping it stops the thread.
pub struct Watch {
    tx: Sender<Ctl>,
}

impl Watch {
    /// `inbox` / `thread` do the fetching (blocking); `on_update` receives changes on the watch thread.
    pub fn start<I, T, U>(timing: Timing, inbox: I, thread: T, on_update: U) -> Watch
    where
        I: Fn() -> Result<Page<InboxThread>, String> + Send + 'static,
        T: Fn(&str) -> Result<Vec<DirectMessage>, String> + Send + 'static,
        U: Fn(Update) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        LIVE.lock().unwrap().push(tx.clone());
        std::thread::Builder::new()
            .name("dm-watch".into())
            .spawn(move || {
                let mut focused = false;
                let mut socket = SOCKET.load(Ordering::SeqCst);
                let mut open: Option<String> = None;
                let (mut last_inbox, mut last_thread) = (None, None);
                // Starts unfocused: the first background check waits a full interval (the app loads the inbox itself).
                let (mut next_inbox, mut next_thread) = (Instant::now() + timing.inbox(false, socket), Instant::now());
                let mut backoff = Duration::ZERO;
                // Re-checks left of the open thread after a poke (it can lag the inbox).
                const SETTLE_TRIES: u8 = 3;
                let mut settle = 0u8;
                loop {
                    // Unfocused: only the (slower) inbox timer runs, plus re-checks after a poke.
                    let thread_on = open.is_some() && (focused || settle > 0);
                    let due = if thread_on { next_inbox.min(next_thread) } else { next_inbox };
                    let msg = rx.recv_timeout(due.saturating_duration_since(Instant::now()));
                    match msg {
                        Ok(Ctl::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                        Ok(Ctl::Focused(f)) => {
                            // Refocusing counts as a poke.
                            if f && !focused {
                                next_inbox = Instant::now();
                                next_thread = Instant::now();
                            } else if !f && focused {
                                next_inbox = Instant::now() + timing.inbox(false, socket);
                            }
                            focused = f;
                            continue;
                        }
                        Ok(Ctl::Socket(up)) => {
                            // Dropped: anything since the last ping may have been missed, check now.
                            if !up && socket && backoff.is_zero() {
                                next_inbox = Instant::now();
                                next_thread = Instant::now();
                            }
                            socket = up;
                            continue;
                        }
                        Ok(Ctl::Thread(t)) => {
                            if t != open {
                                last_thread = None;
                                next_thread = Instant::now();
                            }
                            open = t;
                            continue;
                        }
                        // While backing off after errors, pokes wait for the backoff too.
                        Ok(Ctl::Poke) if backoff.is_zero() => {
                            next_inbox = Instant::now();
                            next_thread = Instant::now();
                            settle = SETTLE_TRIES;
                            continue;
                        }
                        Ok(Ctl::Poke) => continue,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    let now = Instant::now();
                    let mut failed = None;
                    if now >= next_inbox {
                        match inbox() {
                            Ok(p) => {
                                if last_inbox.as_ref() != Some(&p) {
                                    last_inbox = Some(p.clone());
                                    on_update(Update::Inbox(p));
                                    // Something moved in the inbox: the open chat may be what changed.
                                    if open.is_some() {
                                        next_thread = now;
                                        settle = settle.max(1);
                                    }
                                }
                                next_inbox = now + timing.inbox(focused, socket);
                            }
                            Err(e) => failed = Some(e),
                        }
                    }
                    if let Some(id) = open.clone().filter(|_| (focused || settle > 0) && failed.is_none() && now >= next_thread) {
                        match thread(&id) {
                            Ok(m) => {
                                if last_thread.as_ref() != Some(&m) {
                                    last_thread = Some(m.clone());
                                    on_update(Update::Thread { id, messages: m });
                                    settle = 0;
                                    next_thread = now + timing.thread(socket);
                                } else if settle > 0 {
                                    next_thread = now + timing.settle_every * (1 << (SETTLE_TRIES - settle));
                                    settle -= 1;
                                } else {
                                    next_thread = now + timing.thread(socket);
                                }
                            }
                            Err(e) => failed = Some(e),
                        }
                    }
                    match failed {
                        None => backoff = Duration::ZERO,
                        Some(e) => {
                            backoff = (backoff * 2).max(timing.thread_every.min(timing.inbox_every)).min(timing.max_backoff);
                            next_inbox = now + backoff;
                            next_thread = now + backoff;
                            on_update(Update::Error(e));
                        }
                    }
                }
            })
            .expect("spawn dm-watch thread");
        Watch { tx }
    }

    /// Focused: full speed. Unfocused: inbox only, every `background_every`.
    pub fn set_focused(&self, focused: bool) {
        let _ = self.tx.send(Ctl::Focused(focused));
    }

    /// The thread on screen (its `InboxThread::id`), or `None` when no thread is open.
    pub fn set_thread(&self, id: Option<String>) {
        let _ = self.tx.send(Ctl::Thread(id));
    }

    /// Check right now (thread opened, message sent).
    pub fn poke(&self) {
        let _ = self.tx.send(Ctl::Poke);
    }
}

/// Every running watch, for `poke_all` and `set_socket`.
static LIVE: std::sync::Mutex<Vec<mpsc::Sender<Ctl>>> = std::sync::Mutex::new(Vec::new());
/// Instagram's chat socket is connected (watches started later read it too).
static SOCKET: AtomicBool = AtomicBool::new(false);

/// Instagram pushed something: every watch checks now (stopped ones drop out).
pub fn poke_all() {
    LIVE.lock().unwrap().retain(|tx| tx.send(Ctl::Poke).is_ok());
}

/// The chat socket connected (`true`) or dropped (`false`): polling relaxes or tightens back.
pub fn set_socket(up: bool) {
    SOCKET.store(up, Ordering::SeqCst);
    LIVE.lock().unwrap().retain(|tx| tx.send(Ctl::Socket(up)).is_ok());
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.tx.send(Ctl::Stop);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;

    const T: Timing = Timing {
        inbox_every: Duration::from_millis(60),
        thread_every: Duration::from_millis(30),
        background_every: Duration::from_millis(1000),
        socket_every: Duration::from_millis(1000),
        max_backoff: Duration::from_millis(200),
        settle_every: Duration::from_millis(20),
    };

    #[test]
    fn socket_relaxes_polling_and_a_drop_checks_now() {
        let socket = |w: &Watch, up: bool| w.tx.send(Ctl::Socket(up)).unwrap();
        let (thread_calls, inbox_calls) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (tc, ic) = (thread_calls.clone(), inbox_calls.clone());
        let w = Watch::start(T, move || { ic.fetch_add(1, Ordering::SeqCst); Ok(page(0)) }, move |_| { tc.fetch_add(1, Ordering::SeqCst); Ok(vec![]) }, |_| {});
        w.set_thread(Some("t".into()));
        w.set_focused(true);
        std::thread::sleep(Duration::from_millis(50));
        socket(&w, true);
        // Checks already scheduled at the old pace run once more, then the relaxed pace applies.
        std::thread::sleep(Duration::from_millis(100));
        let (t0, i0) = (thread_calls.load(Ordering::SeqCst), inbox_calls.load(Ordering::SeqCst));
        std::thread::sleep(Duration::from_millis(250));
        // Unrelaxed, 250 ms would be ~8 thread and ~4 inbox checks; relaxed, none fall due.
        assert_eq!((thread_calls.load(Ordering::SeqCst), inbox_calls.load(Ordering::SeqCst)), (t0, i0), "socket up: polling relaxes");
        socket(&w, false);
        std::thread::sleep(Duration::from_millis(20));
        assert!(inbox_calls.load(Ordering::SeqCst) > i0 && thread_calls.load(Ordering::SeqCst) > t0, "socket drop: checks now");
        std::thread::sleep(Duration::from_millis(150));
        assert!(thread_calls.load(Ordering::SeqCst) >= t0 + 3, "and polls at the normal pace again");
    }

    #[test]
    fn poke_rechecks_a_lagging_thread_even_unfocused() {
        // The thread query lags: the first fetch after a poke is still the old list.
        let calls = Arc::new(AtomicUsize::new(0));
        let fresh_from = Arc::new(AtomicUsize::new(usize::MAX));
        let updates = Arc::new(Mutex::new(Vec::new()));
        let (c, f, u) = (calls.clone(), fresh_from.clone(), updates.clone());
        let msg = |id: &str| vec![DirectMessage { id: id.into(), ..Default::default() }];
        let w = Watch::start(T, || Ok(page(0)), move |_| Ok(msg(if c.fetch_add(1, Ordering::SeqCst) >= f.load(Ordering::SeqCst) { "new" } else { "old" })), move |x| u.lock().unwrap().push(x));
        w.tx.send(Ctl::Socket(true)).unwrap();
        w.set_thread(Some("t".into()));
        w.set_focused(true);
        std::thread::sleep(Duration::from_millis(60));
        // Unfocused, with the socket up the plain thread timer is 500 ms away.
        w.set_focused(false);
        fresh_from.store(calls.load(Ordering::SeqCst) + 1, Ordering::SeqCst);
        w.poke();
        std::thread::sleep(Duration::from_millis(120));
        let got = updates.lock().unwrap().iter().any(|x| matches!(x, Update::Thread { messages, .. } if messages[0].id == "new"));
        assert!(got, "the lagging thread is re-checked within the settle window");
    }

    fn thread_(n: usize) -> InboxThread {
        InboxThread { id: "t".into(), thread_key: "k".into(), title: String::new(), usernames: vec![], avatar_urls: vec![], user_ids: vec![], last_activity_ms: n as i64, unread: false, muted: false, viewer_fbid: String::new(), last_message: None, reaction_preview: None, is_group: false, pinned: false, viewer_read_ms: 0, seen_by_others_ms: 0, image_url: String::new() , nicknames: vec![], viewer_nickname: String::new(), user_fbids: vec![], thread_id: String::new()}
    }

    fn page(n: usize) -> Page<InboxThread> {
        Page { items: vec![thread_(n)], next_cursor: None }
    }

    #[test]
    fn slow_until_focused_then_polls_and_dedups() {
        let calls = Arc::new(AtomicUsize::new(0));
        let updates = Arc::new(Mutex::new(Vec::new()));
        let (c, u) = (calls.clone(), updates.clone());
        let w = Watch::start(T, move || { c.fetch_add(1, Ordering::SeqCst); Ok(page(1)) }, |_| Ok(vec![]), move |x| u.lock().unwrap().push(x));
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "background pace while unfocused");

        w.set_focused(true);
        std::thread::sleep(Duration::from_millis(200));
        let n = calls.load(Ordering::SeqCst);
        assert!((3..=6).contains(&n), "polls on its interval, got {n}");
        assert_eq!(updates.lock().unwrap().len(), 1, "an unchanged inbox is sent once");

        w.set_focused(false);
        std::thread::sleep(Duration::from_millis(30));
        let paused = calls.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(calls.load(Ordering::SeqCst), paused, "slows to the background pace when unfocused");
    }

    #[test]
    fn poke_checks_immediately() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let slow = Timing { inbox_every: Duration::from_secs(60), ..T };
        let w = Watch::start(slow, move || Ok(page(c.fetch_add(1, Ordering::SeqCst))), |_| Ok(vec![]), |_| {});
        w.set_focused(true);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        w.poke();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn open_thread_polls_faster_and_errors_back_off() {
        let thread_calls = Arc::new(AtomicUsize::new(0));
        let inbox_calls = Arc::new(AtomicUsize::new(0));
        let (tc, ic) = (thread_calls.clone(), inbox_calls.clone());
        let w = Watch::start(T, move || { ic.fetch_add(1, Ordering::SeqCst); Ok(page(0)) }, move |_| { tc.fetch_add(1, Ordering::SeqCst); Ok(vec![]) }, |_| {});
        w.set_thread(Some("t".into()));
        w.set_focused(true);
        std::thread::sleep(Duration::from_millis(200));
        assert!(thread_calls.load(Ordering::SeqCst) > inbox_calls.load(Ordering::SeqCst), "thread polls more often");
        drop(w);

        let errs = Arc::new(AtomicUsize::new(0));
        let e = errs.clone();
        let w = Watch::start(T, || Err("offline".into()), |_| Ok(vec![]), move |x| if matches!(x, Update::Error(_)) { e.fetch_add(1, Ordering::SeqCst); });
        w.set_focused(true);
        std::thread::sleep(Duration::from_millis(400));
        // Without backoff a 60 ms interval would fail ~7 times in 400 ms; doubling from 30 ms allows ~4.
        let n = errs.load(Ordering::SeqCst);
        assert!((2..=5).contains(&n), "backs off on errors, got {n}");
    }
}
