//! Quick send: the chats you picked in Settings pop out of a reel's Share button when you point at
//! it. One click sends the reel; it really leaves a few seconds later, so Undo means your friend
//! never saw it.

use std::{cell::Cell, collections::HashMap, rc::Rc, time::Duration};

use gpui_kit::{Anchor, AnyElement, App, AppContext as _, Context, ElementId, Global, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, Task, Window, anchored, canvas, deferred, div, prelude::FluentBuilder};
use mock::{Post, Thread, User};
use motion::{Animated, Spring};
use ui::{
    Pressable,
    ink::{InkText, T, ink, radius},
    px, theme,
};

use crate::{
    classic::{messages::thread_name, widgets::user_avatar},
    data::{Data, user},
    settings,
};

/// How long Undo can stop a send: a bit longer than its toast stays.
const HOLD: Duration = Duration::from_millis(6_500);
/// Quitting waits at most this long for sends Undo was still holding.
const QUIT_WAIT: Duration = Duration::from_secs(4);
pub(crate) const MAX: usize = 5;
const FACE: f32 = 40.;
const BUTTON: f32 = 48.;

/// A picked chat, with what its button needs before the inbox has loaded.
#[derive(Clone, PartialEq)]
struct Pick {
    /// Instagram's id for the chat (`DataSource::chat_id`).
    chat: String,
    name: String,
    /// Avatar seeds: one, or two people for a group without a picture.
    faces: Vec<u64>,
}

impl Pick {
    fn of(t: &Thread, chat: String, cx: &App) -> Self {
        let faces = match (t.icon, &t.members[..]) {
            (Some(icon), _) => vec![icon],
            (None, []) => vec![user(cx, t.user).avatar_seed],
            (None, who) => who.iter().take(2).map(|&u| user(cx, u).avatar_seed).collect(),
        };
        Self { chat, name: thread_name(cx, t), faces }
    }

    fn load(v: &serde_json::Value) -> Option<Self> {
        // The links go back to the image cache; a picture without one (initials) keeps its seed.
        let face = |f: &serde_json::Value| f.as_str().map(crate::images::url_seed).or_else(|| f.as_u64());
        Some(Self { chat: v["chat"].as_str()?.to_owned(), name: v["name"].as_str()?.to_owned(), faces: v["faces"].as_array()?.iter().filter_map(face).collect() })
    }

    fn save(&self) -> serde_json::Value {
        let faces: Vec<serde_json::Value> = self.faces.iter().map(|&s| crate::images::seed_url(s).map_or_else(|| s.into(), Into::into)).collect();
        serde_json::json!({ "chat": self.chat, "name": self.name, "faces": faces })
    }

    fn face(&self, side: f32, window: &mut Window, cx: &mut App) -> gpui_kit::Div {
        let one = |seed: u64| User { id: 0, name: self.name.clone(), username: String::new(), avatar_seed: seed, hue: (seed % 360) as f32 / 360., verified: false, you_follow: None };
        match self.faces[..] {
            [a, b, ..] => {
                let small = (side * 0.72).round();
                div()
                    .relative()
                    .size(px(side))
                    .child(div().absolute().top_0().left_0().child(user_avatar(&one(b), small, window, cx)))
                    .child(div().absolute().bottom_0().right_0().child(user_avatar(&one(a), small, window, cx)))
            }
            _ => user_avatar(&one(self.faces.first().copied().unwrap_or(0)), side, window, cx),
        }
    }
}

/// Where a reel is on its way to a chat; not in the map: not sent.
enum Stage {
    /// Undo can still stop it.
    Held { post: Post, name: String, _timer: Task<()> },
    Sending,
    Sent,
}

/// (post, chat)
type Key = (u64, String);

struct QuickSend {
    picks: Vec<Pick>,
    sends: HashMap<Key, Stage>,
}
impl Global for QuickSend {}

/// Load this account's picks, once.
pub(crate) fn init(cx: &mut App) {
    if cx.has_global::<QuickSend>() {
        return;
    }
    let picks = settings::quick_send().iter().filter_map(Pick::load).take(MAX).collect();
    cx.set_global(QuickSend { picks, sends: HashMap::new() });
    // You clicked send, then quit within the Undo time: send it now rather than lose it.
    cx.on_app_quit(|cx| {
        let held: Vec<(Post, String)> = cx.global_mut::<QuickSend>().sends.drain().filter_map(|((_, chat), s)| if let Stage::Held { post, .. } = s { Some((post, chat)) } else { None }).collect();
        if !held.is_empty() {
            let data = cx.global::<Data>().0.clone();
            let (done, wait) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                for (post, chat) in held {
                    if let Err(e) = data.share_to(&post, &chat) {
                        eprintln!("[action] quick send: {e}");
                    }
                }
                let _ = done.send(());
            });
            let _ = wait.recv_timeout(QUIT_WAIT);
        }
        async {}
    })
    .detach();
}

/// Redraw a view when picks or sends change.
pub(crate) fn observe<V: 'static>(cx: &mut gpui_kit::Context<V>) -> gpui_kit::Subscription {
    cx.observe_global::<QuickSend>(|_, cx| cx.notify())
}

fn picks(cx: &App) -> &[Pick] {
    cx.try_global::<QuickSend>().map_or(&[], |q| &q.picks)
}

fn save(cx: &App) {
    settings::set_quick_send(picks(cx).iter().map(Pick::save).collect());
}

pub(crate) fn is_picked(t: &Thread, cx: &App) -> bool {
    !picks(cx).is_empty() && cx.global::<Data>().0.chat_id(t).is_some_and(|chat| picks(cx).iter().any(|p| p.chat == chat))
}

/// Settings: add or drop a chat.
pub(crate) fn toggle(t: &Thread, cx: &mut App) {
    init(cx);
    let Some(chat) = cx.global::<Data>().0.chat_id(t) else { return };
    let new = Pick::of(t, chat, cx);
    let picks = &mut cx.global_mut::<QuickSend>().picks;
    if let Some(i) = picks.iter().position(|p| p.chat == new.chat) {
        picks.remove(i);
    } else if picks.len() < MAX {
        picks.push(new);
    } else {
        return crate::nav::toast(cx, format!("You can pick up to {MAX}"), "Take one off to add another.", 2);
    }
    save(cx);
}

/// The inbox loaded: picked chats take their current name and picture.
pub(crate) fn refresh(threads: &[Thread], cx: &mut App) {
    init(cx);
    if picks(cx).is_empty() {
        return;
    }
    let data = cx.global::<Data>().0.clone();
    let fresh: Vec<Pick> = threads.iter().filter_map(|t| Some((t, data.chat_id(t)?))).filter(|(_, chat)| picks(cx).iter().any(|p| p.chat == *chat)).map(|(t, chat)| Pick::of(t, chat, cx)).collect();
    if fresh.is_empty() {
        return;
    }
    for p in &mut cx.global_mut::<QuickSend>().picks {
        if let Some(f) = fresh.iter().find(|f| f.chat == p.chat) {
            *p = f.clone();
        }
    }
    // Saved even when nothing looks new: picture links expire, and these are the latest.
    save(cx);
}

fn sending(name: &str) -> String {
    format!("Sending to {name}")
}

fn click(post: &Post, pick: &Pick, cx: &mut App) {
    let key = (post.id, pick.chat.clone());
    match cx.global::<QuickSend>().sends.get(&key) {
        Some(Stage::Held { .. }) => undo(&key, &pick.name, cx),
        Some(Stage::Sending) => {}
        Some(Stage::Sent) => crate::nav::toast(cx, format!("Already sent to {}", pick.name), "", 2),
        None => {
            let k = key.clone();
            let _timer = cx.spawn(async move |cx| {
                cx.background_executor().timer(HOLD).await;
                cx.update(|cx| deliver(k, cx));
            });
            cx.global_mut::<QuickSend>().sends.insert(key.clone(), Stage::Held { post: post.clone(), name: pick.name.clone(), _timer });
            let name = pick.name.clone();
            crate::nav::toast_with(cx, sending(&name), "", 2, "Undo", move |cx| undo(&key, &name, cx));
        }
    }
}

fn undo(key: &Key, name: &str, cx: &mut App) {
    let sends = &mut cx.global_mut::<QuickSend>().sends;
    if matches!(sends.get(key), Some(Stage::Held { .. })) {
        sends.remove(key);
        crate::nav::drop_toast(cx, sending(name));
        crate::nav::toast(cx, format!("Not sent to {name}"), "", 2);
    } else if sends.contains_key(key) {
        crate::nav::toast(cx, format!("Already sent to {name}"), "You can unsend it in the chat.", 2);
    }
}

fn deliver(key: Key, cx: &mut App) {
    let Some(Stage::Held { post, name, .. }) = cx.global_mut::<QuickSend>().sends.insert(key.clone(), Stage::Sending) else { return };
    let data = cx.global::<Data>().0.clone();
    cx.spawn(async move |cx| {
        let chat = key.1.clone();
        let sent = cx.background_spawn(async move { data.share_to(&post, &chat) }).await;
        cx.update(|cx| {
            let sends = &mut cx.global_mut::<QuickSend>().sends;
            match sent {
                Ok(()) => drop(sends.insert(key, Stage::Sent)),
                Err(e) => {
                    eprintln!("[action] quick send: {e}");
                    sends.remove(&key);
                    crate::nav::toast(cx, format!("Couldn't send to {name}"), "Try again in a moment.", 3);
                }
            }
        });
    })
    .detach();
}

pub(crate) fn has_picks(cx: &App) -> bool {
    !picks(cx).is_empty()
}

/// The pop-out: open while the pointer is on Share or on the faces.
struct Flyout {
    on_share: bool,
    on_faces: bool,
    /// The face under the pointer: its name shows above the row, where a tooltip would cover the next face.
    over: Option<usize>,
    open: bool,
    /// Share's right edge at the last layout, in window pixels.
    edge: Rc<Cell<f32>>,
    fade: Animated<f32>,
    _timer: Option<Task<()>>,
}

impl Flyout {
    /// Opens after a beat, so crossing Share on the way elsewhere shows nothing; closes after a
    /// grace long enough to get from one to the other.
    fn hover(&mut self, faces: bool, on: bool, cx: &mut Context<Self>) {
        *(if faces { &mut self.on_faces } else { &mut self.on_share }) = on;
        let want = self.on_share || self.on_faces;
        self._timer = (want != self.open).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(if want { 80 } else { 250 })).await;
                this.update(cx, |s, cx| s.set(want, cx)).ok();
            })
        });
    }

    fn set(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        self.fade.animate_to(if open { 1. } else { 0. });
        cx.notify();
    }
}

/// A reel's Share button with the picked faces popping out beside it.
pub(crate) fn share(button: impl IntoElement, post: &Post, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state("quick-send", cx, |_, _| Flyout { on_share: false, on_faces: false, over: None, open: false, edge: Rc::default(), fade: Animated::fade(0., Spring::SNAPPY), _timer: None });
    let (moving, open, over, a) = state.update(cx, |s, _| (s.fade.tick(), s.open, s.over, s.fade.value().clamp(0., 1.)));
    motion::drive(window, moving);
    let edge = state.read(cx).edge.clone();
    // Without room on the right it opens over the video: never over Share, where a click meant for
    // Share would send.
    let width = px(picks(cx).len() as f32 * BUTTON + 8. + 2. + 16.);
    let left = edge.get() + width.as_f32() > window.viewport_size().width.as_f32();
    let (on_share, on_faces, pressed) = (state.clone(), state.clone(), state.clone());
    let faces = (a > 0.01).then(|| {
        let mut name = None;
        let row: Vec<_> = picks(cx)
            .to_vec()
            .into_iter()
            .enumerate()
            .map(|(ix, p)| {
                let (button, label) = button_for(p, post, window, cx);
                if over == Some(ix) {
                    let tag = ui::ink::overlay::surface().rounded(px(radius::R8)).px(px(8.)).py(px(3.)).max_w_full().truncate().ink(T::Sm).text_color(ink().text).child(label);
                    name = Some(div().absolute().top(px(-32.)).left(px(ix as f32 * BUTTON + BUTTON / 2. - 96.)).w(px(200.)).flex().justify_center().child(tag));
                }
                let state = state.clone();
                div().id(("quick-over", ix)).child(button).on_hover(move |on, _, cx| {
                    state.update(cx, |s, cx| {
                        if *on {
                            s.over = Some(ix);
                        } else if s.over == Some(ix) {
                            s.over = None;
                        }
                        cx.notify();
                    })
                })
            })
            .collect();
        let pill = ui::ink::overlay::surface().relative().rounded(px(radius::FULL)).p(px(4.)).flex().children(row).children(name);
        // Level with the button, whose box it touches: no gap for the pointer to fall into.
        let gap = px(8. - 6. * (1. - a));
        div().absolute().top(px(-7.)).map(|d| if left { d.right(px(44.)) } else { d.left(px(44.)) }).child(
            deferred(
                anchored().anchor(if left { Anchor::TopRight } else { Anchor::TopLeft }).snap_to_window_with_margin(px(8.)).child(
                    div()
                        .id("quick-faces")
                        // The wheel still changes reels.
                        .when(open, |d| d.block_mouse_except_scroll())
                        .map(|d| if left { d.pr(gap) } else { d.pl(gap) })
                        .opacity(a)
                        .on_hover(move |on, _, cx| on_faces.update(cx, |s, cx| s.hover(true, *on, cx)))
                        .child(pill),
                ),
            )
            .with_priority(2),
        )
    });
    div()
        .id("quick-share")
        .relative()
        .on_hover(move |on, _, cx| on_share.update(cx, |s, cx| s.hover(false, *on, cx)))
        .child(canvas(move |b, _, _| edge.set(b.right().as_f32()), |_, _, _, _| {}).absolute().inset_0())
        // Share itself opens the full sheet.
        .child(div().on_mouse_down(MouseButton::Left, move |_, _, cx| pressed.update(cx, |s, cx| s.set(false, cx))).child(button))
        .children(faces)
        .into_any_element()
}

/// One face, and what it says above it.
fn button_for(p: Pick, post: &Post, window: &mut Window, cx: &mut App) -> (Pressable, SharedString) {
    let t = theme(cx).clone();
    let stage = cx.global::<QuickSend>().sends.get(&(post.id, p.chat.clone()));
    let (held, gone) = (matches!(stage, Some(Stage::Held { .. })), matches!(stage, Some(Stage::Sending | Stage::Sent)));
    let label: SharedString = match (held, gone) {
        (true, _) => "Undo".into(),
        (_, true) => format!("Sent to {}", p.name).into(),
        _ => p.name.clone().into(),
    };
    let face = p.face(FACE, window, cx);
    let post = post.clone();
    let button = Pressable::new(ElementId::Name(format!("quick-{}-{}", post.id, p.chat).into()))
        .radius(px(radius::FULL))
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .label(label.clone())
        // The second click of a double click would undo the first.
        .on_click(move |e, _, cx| if e.click_count() < 2 { click(&post, &p, cx) })
        .child(if held {
            div().size(px(FACE)).rounded(px(radius::FULL)).bg(t.surface3).flex().items_center().justify_center().child(ui::icon("undo-2", 20., t.text))
        } else {
            div().when(gone, |d| d.opacity(0.45)).child(face)
        })
        .when(gone, |d| d.child(div().absolute().right(px(1.)).bottom(px(1.)).size(px(18.)).rounded(px(radius::FULL)).bg(t.accent_fill).flex().items_center().justify_center().child(crate::classic::widgets::check_mark(&t))));
    (button, label)
}

/// Settings: who's picked, before the "Choose" button.
pub(crate) fn picked_faces(window: &mut Window, cx: &mut App) -> Vec<gpui_kit::Div> {
    init(cx);
    let picks = picks(cx).to_vec();
    picks.iter().map(|p| p.face(28., window, cx)).collect()
}

/// Settings: the row's line.
pub(crate) fn summary(cx: &App) -> SharedString {
    match picks(cx) {
        [] => "Pick friends, then point at Share on a reel: one click sends it to them, and you can undo.".into(),
        some => some.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ").into(),
    }
}
