//! The Mac side of `host`: the web views are WKWebViews, driven from Swift (`mac/Web.swift`). This keeps the same job as the WebView2 host: a slim page on instagram.com
//! that runs our requests, a login page when there is no session, and the hidden realtime page.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, mpsc::{Receiver, Sender}},
};

use super::ffi;
use crate::{Command, Event, Response, fetch_script};

pub const BRIDGE_JS: &str = include_str!("../bridge.js");
pub const REALTIME_JS: &str = include_str!("../realtime.js");
const REALTIME_URL: &str = "https://www.instagram.com/direct/inbox/?hl=en";
const IDLE_URL: &str = "https://www.instagram.com/robots.txt";
const LOGIN_URL: &str = "https://www.instagram.com/accounts/login/";

/// The web views the app owns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum View {
    /// Requests, and signing in.
    Main = 0,
    /// Instagram's inbox, never on screen, for its chat socket.
    Realtime = 1,
}

pub(crate) fn http(url: &str, accept: &str, max: usize) -> Result<Vec<u8>, String> {
    let mut len = 0;
    let p = unsafe { ffi::taq_http(ffi::c(url).as_ptr(), ffi::c(accept).as_ptr(), max, &mut len) };
    ffi::bytes(p, len).ok_or_else(|| "download failed".into())
}

// Swift hops to the main thread for these, so they never come back in here before returning.
fn run_js(v: View, js: &str) {
    unsafe { ffi::taq_run_js(v as u8, ffi::c(js).as_ptr()) }
}

fn open(v: View, url: &str) {
    unsafe { ffi::taq_navigate(v as u8, ffi::c(url).as_ptr()) }
}

fn login(show: bool) {
    unsafe { ffi::taq_login(show) }
}

type Reply = Sender<Result<Response, String>>;
type OnEvent = Box<dyn Fn(Event) + Send>;

struct Host {
    on_event: OnEvent,
    ready: bool,
    navigating: bool,
    logging_in: bool,
    realtime: bool,
    next_id: u64,
    pending: HashMap<u64, Reply>,
    queued: Vec<String>,
}

static HOST: Mutex<Option<Host>> = Mutex::new(None);

fn with_host(f: impl FnOnce(&mut Host)) {
    if let Some(h) = HOST.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        f(h);
    }
}

/// WebKit keeps cookies outside our folders, in stores named by an id. An account's profile folder
/// holds its id, so deleting the folder is what signs the account out: its store is no longer
/// listed here and gets erased. This account's id first, then the other accounts'.
fn stores(profile: &std::path::Path) -> String {
    let file = |dir: &std::path::Path| dir.join("store-id");
    let read = |dir: &std::path::Path| std::fs::read_to_string(file(dir)).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let mine = read(profile).unwrap_or_else(|| {
        let mut len = 0;
        let id = ffi::bytes(unsafe { ffi::taq_uuid(&mut len) }, len).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
        let _ = std::fs::create_dir_all(profile);
        if let Err(e) = std::fs::write(file(profile), &id) {
            eprintln!("[net] couldn't save the sign-in's id: {e}");
        }
        id
    });
    let others = profile.parent().and_then(|p| std::fs::read_dir(p).ok()).into_iter().flatten().flatten().filter_map(|e| read(&e.path()));
    std::iter::once(mine.clone()).chain(others.filter(|o| *o != mine)).collect::<Vec<_>>().join(" ")
}

/// Commands come over a channel, which wakes its own reader.
pub(crate) fn wake(_: u32) {}

pub(crate) fn run(profile: PathBuf, rx: Receiver<Command>, id_tx: Sender<u32>, on_event: OnEvent) {
    *HOST.lock().unwrap() = Some(Host { on_event, ready: false, navigating: false, logging_in: false, realtime: false, next_id: 1, pending: HashMap::new(), queued: Vec::new() });
    unsafe { ffi::taq_stores(ffi::c(&stores(&profile)).as_ptr()) };
    let _ = id_tx.send(0);
    with_host(idle);
    while let Ok(cmd) = rx.recv() {
        if matches!(cmd, Command::Shutdown) {
            with_host(|h| fail_all(h, "shutting down"));
            return;
        }
        with_host(|h| handle(h, cmd));
    }
}

fn handle(h: &mut Host, cmd: Command) {
    match cmd {
        Command::Request { method, path, body, headers, reply } => {
            let id = h.next_id;
            h.next_id += 1;
            h.pending.insert(id, reply);
            let script = fetch_script(id, method, &path, body.as_deref(), &headers);
            if h.ready {
                run_js(View::Main, &script);
            } else {
                h.queued.push(script);
                if !h.navigating && !h.logging_in {
                    idle(h);
                }
            }
        }
        Command::ShowLogin => {
            h.logging_in = true;
            h.ready = false;
            login(true);
            navigate(h, LOGIN_URL);
            (h.on_event)(Event::LoginShown);
        }
        Command::Typing { thread, on } if h.realtime => run_js(View::Realtime, &format!("window.__lumenTyping&&window.__lumenTyping(\"{thread}\",{on})")),
        Command::Reel(event) if h.realtime => run_js(View::Realtime, &format!("window.__lumenReel&&window.__lumenReel({event})")),
        Command::LeaveRealtime if h.realtime => {
            h.realtime = false;
            open(View::Realtime, "about:blank");
        }
        // No calls on the Mac yet.
        _ => {}
    }
}

/// A message from a page's script: `text` as posted, or the JSON of an object (`json`).
pub fn message(view: View, json: bool, text: String) {
    if view == View::Main && !json {
        if let Some((id, status, body)) = parse_response(text) {
            with_host(|h| {
                if let Some(reply) = h.pending.remove(&id) {
                    let _ = reply.send(Ok(Response { status, body }));
                }
            });
        }
        return;
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return };
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let user = v["user"].as_str().filter(|u| !u.is_empty()).map(str::to_owned);
    let kind = v["type"].as_str().unwrap_or_default();
    match (view, kind) {
        (View::Main, "ready") => with_host(|h| {
            if h.logging_in {
                return;
            }
            h.ready = true;
            for script in std::mem::take(&mut h.queued) {
                run_js(View::Main, &script);
            }
            if user.is_some() && !h.realtime {
                h.realtime = true;
                open(View::Realtime, REALTIME_URL);
            }
            if user.is_none() {
                // Signed out: Spotlight forgets who you talked to.
                super::native::spotlight(&serde_json::json!([]));
            }
            (h.on_event)(Event::Ready { user_id: user });
        }),
        (View::Main, "session") => with_host(|h| {
            if h.logging_in {
                h.logging_in = false;
                login(false);
                idle(h);
                (h.on_event)(Event::LoggedIn { user_id: user.unwrap_or_default() });
            }
        }),
        (View::Realtime, "rt") => with_host(|h| (h.on_event)(Event::Realtime)),
        (View::Realtime, "msg") if !s("thread").is_empty() => with_host(|h| (h.on_event)(Event::NewMessage { thread: s("thread") })),
        (View::Realtime, "typing") if !s("thread").is_empty() && !s("sender").is_empty() => {
            with_host(|h| (h.on_event)(Event::Typing { thread: s("thread"), sender: s("sender"), on: v["on"].as_bool() == Some(true) }))
        }
        (View::Realtime, "presence") => {
            let people = v["people"].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_str()?.to_owned(), p[1].as_bool() == Some(true), p[2].as_i64().unwrap_or(0)))).collect();
            with_host(|h| (h.on_event)(Event::Presence(people)));
        }
        (View::Realtime, "rt-open") => crate::watch::set_socket(true),
        (View::Realtime, "rt-closed") => crate::watch::set_socket(false),
        _ => {}
    }
}

/// A page finished loading, or couldn't.
pub fn navigated(view: View, ok: bool) {
    if view == View::Main {
        with_host(|h| {
            h.navigating = false;
            if !ok && !h.logging_in {
                fail_all(h, "instagram.com could not be reached");
            }
        });
    }
}

/// The view's web process went away: open its page again.
pub fn crashed(view: View) {
    with_host(|h| match view {
        View::Main => {
            fail_all(h, "the web page stopped");
            if h.logging_in { navigate(h, LOGIN_URL) } else { idle(h) }
        }
        View::Realtime if h.realtime => {
            crate::watch::set_socket(false);
            open(View::Realtime, REALTIME_URL);
        }
        View::Realtime => {}
    });
}

/// The login window was closed without signing in.
pub fn login_closed() {
    with_host(|h| {
        if h.logging_in {
            h.logging_in = false;
            (h.on_event)(Event::LoginClosed);
            idle(h);
        }
    });
}

fn idle(h: &mut Host) {
    navigate(h, IDLE_URL);
}

fn navigate(h: &mut Host, url: &str) {
    h.ready = false;
    h.navigating = true;
    open(View::Main, url);
}

fn fail_all(h: &mut Host, why: &str) {
    h.ready = false;
    h.queued.clear();
    for (_, reply) in h.pending.drain() {
        let _ = reply.send(Err(why.to_owned()));
    }
}

/// `"R <id> <status>\n" + body`, as bridge.js sends it.
fn parse_response(mut msg: String) -> Option<(u64, u16, String)> {
    let nl = msg.find('\n')?;
    let (id, status) = msg[..nl].strip_prefix("R ")?.split_once(' ')?;
    let (id, status) = (id.parse().ok()?, status.parse().ok()?);
    msg.drain(..=nl);
    Some((id, status, msg))
}
