//! Reels: one 9:16 reel at a time, playing with sound, sliding up / down on a spring between reels
//! (wheel, ↑ ↓, J K, or the arrows). Space or a click pauses, M mutes. Beside it: like, comments
//! (a side panel, like Instagram web), repost, share, save and a volume slider.

use std::{cell::Cell, collections::{HashMap, HashSet}, rc::Rc, time::{Duration, Instant}};

use gpui_kit::{
    AppContext as _, Bounds, Context, ElementId, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Render, ScrollEvent, StatefulInteractiveElement, Styled, StyledImage as _, Task, Transformation, Window,
    base::input::{Input, InputEvent, InputState},
    div, prelude::FluentBuilder, radians,
};
use mock::{Did, Friend, Post};
use motion::{Animated, Spring};
use ui::{IconButton, Type, TypeExt, icon, px, radius, theme};

use crate::classic::{
    data::{CommentData, Data, user},
    widgets::{Sheet, SheetKind, like_state, photo, profile_link, user_avatar},
};

/// A notch of the wheel (about 78 px, up is positive) is 5% of volume.
fn wheel_volume(now: f32, dy: f32) -> f32 {
    (now + dy / 78. * 0.05).clamp(0., 1.)
}

/// Comments beside the reel.
struct CommentsPanel {
    post: Post,
    list: Option<Vec<CommentData>>,
    error: Option<String>,
    hearts: HashSet<usize>,
    /// Opened replies per row; `None` while they load.
    replies: HashMap<usize, Option<Vec<CommentData>>>,
    input: Entity<InputState>,
    _sub: gpui_kit::Subscription,
    _load: Task<()>,
}

pub struct ReelsView {
    posts: Vec<Post>,
    index: usize,
    /// Animated position in `posts`; the column of reels slides to it.
    rail: Animated<f32>,
    loading: bool,
    tried: bool,
    /// Why the last load failed (offline, logged out…); cleared when a try starts.
    error: Option<String>,
    /// The reel whose video was started (so it starts once per reel).
    started: Option<u64>,
    /// The way you're going: the reel after this one that way is loaded ahead.
    dir: i32,
    /// The reel that had the one after it loaded (once per reel).
    ahead: Option<u64>,
    wheel: Wheel,
    focus: FocusHandle,
    comments: Option<CommentsPanel>,
    sheet: Option<Entity<Sheet>>,
    /// Volume slider bounds (last layout) and whether it's being dragged.
    vol_bar: Rc<Cell<Option<Bounds<Pixels>>>>,
    vol_drag: bool,
    /// Views by post id, for every reel asked about (`None`: hidden, or not here yet).
    views: HashMap<u64, Option<u32>>,
    /// Instagram refused: no more asking until then.
    views_wait: Option<Instant>,
    _views: Option<Task<()>>,
    /// This reel's caption is open in full.
    caption_open: bool,
    caption_scroll: gpui_kit::ScrollHandle,
    _load: Option<Task<()>>,
    _quick: gpui_kit::Subscription,
}

const GAP: f32 = 24.;

/// How the reel sits on the page (layout px).
#[derive(Debug, PartialEq)]
struct Fit {
    w: f32,
    h: f32,
    /// The buttons are on the reel, not beside it.
    over: bool,
}

/// As big as the page allows. A page too tall for the buttons beside it is all reel, like on a phone.
fn fit(page_w: f32, page_h: f32) -> Fit {
    const EDGE: f32 = 8.;
    /// The buttons right of the reel, and the arrows' room on both sides (the reel stays centered).
    const BESIDE: f32 = 232.;
    /// How much of a reel's sides may be cut to fill the height.
    const CUT: f32 = 1.12;
    let h = (page_h - 2. * EDGE).max(320.);
    if h * 9. / 16. + BESIDE <= page_w {
        return Fit { w: h * 9. / 16., h, over: false };
    }
    let w = (page_h * 9. / 16.).min(page_w);
    Fit { w, h: page_h.min(w * 16. / 9. * CUT), over: true }
}

/// With the comments open: a little smaller if that keeps them beside the reel. Without room even
/// then they cover part of it.
fn beside_comments(f: Fit, page_w: f32) -> Fit {
    let room = page_w - 72. - PANEL_W - 32.;
    if f.over || room >= f.w || room < f.w * 0.75 { f } else { Fit { w: room, h: room * 16. / 9., over: false } }
}

fn reel_fit(window: &Window) -> Fit {
    let page_h = ui::zoom::viewport(window).height;
    if ui::ink::theme::hosting() {
        // The page's border, and the gap under it.
        return fit(ui::ink::theme::page_width() - 2., page_h - crate::ink::TITLE_H - 6.);
    }
    let h = (page_h - crate::classic::shell::TITLE_H - 32.).clamp(320., 1100.);
    Fit { w: h * 9. / 16., h, over: false }
}
/// The comments beside the reel.
const PANEL_W: f32 = 400.;
/// The strip the buttons take on the reel.
const OVER_W: f32 = 76.;
/// Ask for more reels with this many left: a page takes Instagram about 3 s, and the first has only a few.
const MORE_AT: usize = 8;

/// Turns the wheel into steps: one reel per flick, right when it starts.
struct Wheel {
    /// Scrolled since the last step (px).
    sum: f32,
    last: Instant,
    /// When this flick moved on.
    stepped: Option<Instant>,
}

impl Wheel {
    /// Enough to mean it (px): less than one notch of a mouse wheel.
    const ENOUGH: f32 = 60.;
    /// The wheel resting this long ends a flick. Notches of one flick, and a touchpad gliding out, come closer together.
    const REST: Duration = Duration::from_millis(150);
    /// A flick that just goes on moves on again after this.
    const AGAIN: Duration = Duration::from_millis(450);

    fn new(now: Instant) -> Self {
        Self { sum: 0., last: now, stepped: None }
    }

    /// 1 for the next reel, -1 for the one before, 0 to stay.
    fn turn(&mut self, dy: f32, now: Instant) -> i32 {
        let rested = now.duration_since(std::mem::replace(&mut self.last, now)) > Self::REST;
        // Small notches add up; what's left of a flick that moved on, or the other way, doesn't count.
        if self.sum * dy < 0. || rested && self.stepped.take().is_some() {
            self.sum = 0.;
        }
        if self.stepped.is_some_and(|t| now.duration_since(t) < Self::AGAIN) {
            return 0;
        }
        self.sum += dy;
        if self.sum.abs() < Self::ENOUGH {
            return 0;
        }
        self.stepped = Some(now);
        -std::mem::take(&mut self.sum).signum() as i32
    }
}

impl ReelsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        crate::ink::quick_send::init(cx);
        Self {
            _quick: crate::ink::quick_send::observe(cx),
            posts: Vec::new(),
            index: 0,
            rail: Animated::new(0., Spring::SMOOTH),
            loading: false,
            tried: false,
            error: None,
            started: None,
            dir: 1,
            ahead: None,
            wheel: Wheel::new(Instant::now()),
            focus: cx.focus_handle(),
            comments: None,
            sheet: None,
            vol_bar: Rc::default(),
            vol_drag: false,
            views: HashMap::new(),
            views_wait: None,
            _views: None,
            caption_open: false,
            caption_scroll: gpui_kit::ScrollHandle::new(),
            _load: None,
        }
    }

    fn load(&mut self, more: bool, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.tried = true;
        self.error = None;
        let data = cx.global::<Data>().0.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let (posts, err) = cx.background_spawn(async move { net::health::track(|| data.reels(more)) }).await;
            this.update(cx, |v, cx| {
                crate::classic::data::refresh_users(cx);
                v.loading = false;
                v.error = err.filter(|_| posts.is_empty());
                // Reels without a video can't play here.
                let seen: HashSet<u64> = v.posts.iter().map(|p| p.id).collect();
                let before = v.posts.len();
                v.posts.extend(posts.into_iter().filter(|p| p.video.is_some() && !seen.contains(&p.id)));
                if v.posts.len() > before {
                    v.more_if_few(cx);
                }
                v.load_views(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Asks for the views of this reel and the next one, once each, after a moment: flicking past
    /// reels asks for nothing.
    fn load_views(&mut self, cx: &mut Context<Self>) {
        // Classic gets no new features.
        if !ui::ink::theme::hosting() {
            return;
        }
        self._views = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            this.update(cx, |v, cx| {
                if v.views_wait.is_some_and(|t| t > Instant::now()) {
                    return;
                }
                for p in v.posts.iter().skip(v.index).take(2) {
                    if v.views.contains_key(&p.id) {
                        continue;
                    }
                    v.views.insert(p.id, None);
                    let (data, p) = (cx.global::<Data>().0.clone(), p.clone());
                    cx.spawn(async move |this, cx| {
                        let id = p.id;
                        let views = cx.background_spawn(async move { data.views(&p) }).await;
                        this.update(cx, |v, cx| {
                            match views {
                                Ok(n) => drop(v.views.insert(id, n)),
                                Err(e) => {
                                    eprintln!("[reels] views: {e}");
                                    v.views.remove(&id);
                                    v.views_wait = Some(Instant::now() + Duration::from_secs(60));
                                }
                            }
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                }
            })
            .ok();
        }));
    }

    fn more_if_few(&mut self, cx: &mut Context<Self>) {
        if self.index + MORE_AT >= self.posts.len() {
            self.load(true, cx);
        }
    }

    fn key(p: &Post) -> String {
        format!("reel-{}", p.id)
    }

    fn step(&mut self, dir: i32, cx: &mut Context<Self>) {
        let next = (self.index as i32 + dir).clamp(0, self.posts.len().saturating_sub(1) as i32) as usize;
        if next == self.index {
            return;
        }
        crate::classic::media::stop_for_next(cx);
        self.index = next;
        crate::reel_watch::show(cx, self.posts[next].id, next, &Self::key(&self.posts[next]));
        self.dir = dir;
        self.rail.animate_to(next as f32);
        self.started = None;
        self.caption_open = false;
        // The panel follows the reel on screen.
        if self.comments.is_some() {
            self.comments = None;
        }
        self.more_if_few(cx);
        self.load_views(cx);
        cx.notify();
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.posts.get(self.index) {
            let key = Self::key(p);
            let playing = crate::classic::media::is_playing(cx, &key);
            crate::classic::media::set_paused(cx, &key, playing);
            cx.notify();
        }
    }

    fn on_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Typing a comment: keys belong to the input.
        if self.comments.is_some() && !matches!(e.keystroke.key.as_str(), "escape") {
            return;
        }
        match e.keystroke.key.as_str() {
            "down" | "j" | "pagedown" => self.step(1, cx),
            "up" | "k" | "pageup" => self.step(-1, cx),
            "space" => self.toggle_play(cx),
            "m" => {
                if let Some(p) = self.posts.get(self.index) {
                    crate::classic::media::toggle_mute(cx, &Self::key(p));
                    cx.notify();
                }
            }
            "escape" if self.comments.is_some() => {
                self.comments = None;
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn on_wheel(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let dy = crate::classic::smooth_scroll::turned(e, window);
        let dir = if dy == 0. { 0 } else { self.wheel.turn(dy, Instant::now()) };
        if dir != 0 {
            self.step(dir, cx);
        }
    }

    /// The wheel over the speaker or its bar sets the volume, not the reel.
    fn volume_wheel(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let dy = crate::classic::smooth_scroll::turned(e, window);
        let muted = crate::classic::media::is_muted(cx, "");
        let now = if muted { 0. } else { crate::classic::media::volume(cx) };
        let new = wheel_volume(now, dy);
        // Turning it down while muted leaves it muted.
        if new != now {
            crate::classic::media::set_volume(cx, new);
            cx.notify();
        }
    }

    fn set_volume_at(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(b) = self.vol_bar.get() else { return };
        crate::classic::media::set_volume(cx, ((x - b.origin.x) / b.size.width).clamp(0., 1.));
        cx.notify();
    }

    fn open_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(post) = self.posts.get(self.index).cloned() else { return };
        if self.comments.as_ref().is_some_and(|c| c.post.id == post.id) {
            self.comments = None;
            return cx.notify();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Add a comment…"));
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                let text = input.read(cx).value().trim().to_string();
                if !text.is_empty() {
                    input.update(cx, |i, cx| i.set_value("", window, cx));
                    this.post_comment(text, cx);
                }
            }
        });
        let load = Self::comments_task(post.clone(), cx);
        self.comments = Some(CommentsPanel { post, list: None, error: None, hearts: HashSet::new(), replies: HashMap::new(), input, _sub: sub, _load: load });
        cx.notify();
    }

    fn comments_task(p: Post, cx: &mut Context<Self>) -> Task<()> {
        let data = cx.global::<Data>().0.clone();
        cx.spawn(async move |this, cx| {
            let (list, err) = cx.background_spawn(async move { net::health::track(|| data.comments(&p)) }).await;
            this.update(cx, |v, cx| {
                crate::classic::data::refresh_users(cx);
                if let Some(c) = v.comments.as_mut() {
                    c.error = err.filter(|_| list.is_empty());
                    c.hearts = crate::data::liked_rows(&list);
                    c.list = Some(list);
                }
                cx.notify();
            })
            .ok();
        })
    }

    fn post_comment(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(c) = self.comments.as_mut() else { return };
        let mine = CommentData { key: String::new(), user: 0, text: text.clone(), at: mock::now(), likes: 0, liked: false, replies: 0, gif: None, photo: false, pinned: false, edited: false };
        c.list.get_or_insert_with(Vec::new).push(mine.clone());
        let (data, post) = (cx.global::<Data>().0.clone(), c.post.clone());
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { data.add_comment(&post, &text, None) }).await;
            this.update(cx, |v, cx| {
                if let Some(list) = v.comments.as_mut().and_then(|c| c.list.as_mut())
                    && let Some(i) = list.iter().position(|x| x.at == mine.at && x.text == mine.text)
                {
                    match result {
                        Ok(real) => list[i] = real,
                        Err(e) => {
                            list.remove(i);
                            crate::classic::shell::toast(cx, "Couldn't post comment", e, 3);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn heart_comment(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(c) = self.comments.as_mut() else { return };
        let Some(comment) = c.list.as_ref().and_then(|l| l.get(i)).cloned() else { return };
        let on = c.hearts.insert(i);
        if !on {
            c.hearts.remove(&i);
        }
        let (data, post) = (cx.global::<Data>().0.clone(), c.post.clone());
        cx.background_spawn(async move {
            if let Err(e) = data.set_comment_like(&post, &comment, on) {
                eprintln!("[action] comment like: {e}");
            }
        })
        .detach();
        cx.notify();
    }

    /// Open or close a comment's replies.
    fn toggle_replies(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(c) = self.comments.as_mut() else { return };
        cx.notify();
        if c.replies.remove(&i).is_some() {
            return;
        }
        let Some(comment) = c.list.as_ref().and_then(|l| l.get(i)).cloned() else { return };
        c.replies.insert(i, None);
        let (data, post) = (cx.global::<Data>().0.clone(), c.post.clone());
        let on = post.id;
        cx.spawn(async move |this, cx| {
            let rows = cx.background_spawn(async move { data.replies(&post, &comment) }).await;
            this.update(cx, |v, cx| {
                crate::classic::data::refresh_users(cx);
                // You may have scrolled to another reel, or closed them again.
                let Some(c) = v.comments.as_mut().filter(|c| c.post.id == on) else { return };
                if rows.is_empty() {
                    c.replies.remove(&i);
                    crate::classic::shell::toast(cx, "Couldn't load replies", "Try again in a moment.", 3);
                } else if let Some(slot) = c.replies.get_mut(&i) {
                    *slot = Some(rows);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Under a comment: "View 5 replies", and the replies once opened.
    fn replies_of(&self, i: usize, count: u64, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let open = self.comments.as_ref()?.replies.get(&i);
        let t = theme(cx).clone();
        let label = match open {
            Some(Some(_)) => "Hide replies".to_owned(),
            Some(None) => "Loading…".to_owned(),
            None if count == 1 => "View 1 reply".to_owned(),
            None => format!("View {count} replies"),
        };
        let rows: Vec<_> = open
            .and_then(Option::as_ref)
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(j, r)| {
                let id = (i * 1000 + j) as u64;
                let u = user(cx, r.user).clone();
                let meta = |s: String| div().type_style(Type::Caption).text_color(t.text_secondary).child(s);
                div()
                    .pt_3()
                    .flex()
                    .gap_2()
                    .child(profile_link(ElementId::NamedInteger("reel-r-face".into(), id), r.user, user_avatar(&u, 24., window, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(profile_link(ElementId::NamedInteger("reel-r-name".into(), id), r.user, div().type_style(Type::BodyStrong).text_color(t.text).hover(|s| s.underline()).child(u.username.clone())))
                                    .child(meta(mock::relative_time(r.at)))
                                    .children(crate::classic::widgets::comment_marks(r, cx)),
                            )
                            .when(!r.text.is_empty(), |d| d.child(div().type_style(Type::Body).text_color(t.text).child(crate::classic::widgets::selectable(ElementId::NamedInteger("reel-r-text".into(), id), r.text.clone(), 0, t.text, Type::Body, cx))))
                            .children(crate::classic::widgets::comment_gif(r, cx))
                            .children(crate::classic::widgets::comment_photo(r, cx))
                            .when(r.likes > 0, |d| d.child(meta(format!("{} {}", mock::compact_count(r.likes as u32), if r.likes == 1 { "like" } else { "likes" })))),
                    )
            })
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .child(
                    div().flex().child(
                        div()
                            .id(ElementId::NamedInteger("reel-c-replies".into(), i as u64))
                            .mt_1()
                            .py(px(2.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_replies(i, cx)))
                            .child(div().w(px(20.)).h(px(1.)).bg(t.text_tertiary))
                            .child(div().type_style(Type::CalloutStrong).text_color(t.text_secondary).child(label)),
                    ),
                )
                .children(rows)
                .into_any_element(),
        )
    }

    fn comments_panel(&self, h: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let c = self.comments.as_ref()?;
        let t = theme(cx).clone();
        // Slides in from the right (smooth), like an overlay panel.
        let a = crate::classic::widgets::enter(ElementId::NamedInteger("reel-c-in".into(), c.post.id), Spring::SMOOTH, window, cx);
        let rows: Vec<gpui_kit::AnyElement> = match &c.list {
            None => vec![crate::classic::widgets::slow_skeleton("reel-c-skel", window, cx, |cx| {
                div().children((0..6).map(|_| comment_skeleton(cx))).into_any_element()
            })],
            Some(l) if l.is_empty() => vec![match c.error.clone() {
                Some(why) => ui::error_state(
                    why,
                    crate::classic::widgets::retry(cx, |this, cx| {
                        let Some(c) = this.comments.as_mut() else { return };
                        c.list = None;
                        c.error = None;
                        c._load = Self::comments_task(c.post.clone(), cx);
                        cx.notify();
                    }),
                    cx,
                ),
                None => ui::empty_state("message-circle", "No comments yet", "Start the conversation.", None, cx),
            }],
            Some(l) => l
                .iter()
                .enumerate()
                .map(|(i, cm)| {
                    let u = user(cx, cm.user).clone();
                    let hearted = c.hearts.contains(&i);
                    let likes = cm.likes + hearted as u64;
                    let meta = |s: String| div().type_style(Type::Caption).text_color(t.text_secondary).child(s);
                    // Classic gets no new features.
                    let ink = ui::ink::theme::hosting();
                    let face = user_avatar(&u, 32., window, cx);
                    let name = div().type_style(Type::BodyStrong).text_color(t.text).child(u.username.clone());
                    let (face, name) = if ink {
                        let id = |what: &'static str| ElementId::NamedInteger(what.into(), i as u64);
                        (profile_link(id("reel-c-face"), cm.user, face).into_any_element(), profile_link(id("reel-c-name"), cm.user, name.hover(|s| s.underline())).into_any_element())
                    } else {
                        (face.into_any_element(), name.into_any_element())
                    };
                    div()
                        .px_4()
                        .py_2()
                        .flex()
                        .flex_row()
                        .gap_3()
                        .child(face)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().flex().flex_row().gap_2().child(name).child(meta(mock::relative_time(cm.at))).children(crate::classic::widgets::comment_marks(cm, cx)))
                                // A GIF or photo often comes without words.
                                .when(!cm.text.is_empty(), |d| d.child(div().type_style(Type::Body).text_color(t.text).child(crate::classic::widgets::selectable(ElementId::NamedInteger("reel-c-text".into(), i as u64), cm.text.clone(), 0, t.text, Type::Body, cx))))
                                .children(crate::classic::widgets::comment_gif(cm, cx))
                                .children(crate::classic::widgets::comment_photo(cm, cx))
                                .when(!ink, |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap_3()
                                            .when(likes > 0, |d| d.child(meta(format!("{likes} {}", if likes == 1 { "like" } else { "likes" }))))
                                            .when(cm.replies > 0, |d| d.child(meta(format!("{} replies", cm.replies)))),
                                    )
                                })
                                .when(ink && cm.replies > 0 && !cm.key.is_empty(), |d| d.children(self.replies_of(i, cm.replies, window, cx))),
                        )
                        .child(
                            div()
                                .id(ElementId::NamedInteger("reel-c-heart".into(), i as u64))
                                .pt_1()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| this.heart_comment(i, cx)))
                                // The count sits under its heart, and the whole column is the button.
                                .when(ink, |d| d.flex_shrink_0().w(px(40.)).mr(px(-8.)).flex().flex_col().items_center().gap(px(2.)))
                                .child(icon(if hearted { "heart-fill" } else { "heart" }, if ink { 16. } else { 14. }, if hearted { t.heart } else { t.text_secondary }))
                                .when(ink && likes > 0, |d| d.child(meta(mock::compact_count(likes as u32)))),
                        )
                        .into_any_element()
                })
                .collect(),
        };
        Some(
            div()
                .id("reel-comments-panel")
                .relative()
                .left(px((1. - a) * 24.))
                .opacity(a)
                .w(px(PANEL_W))
                .h(px((h - 24.).min(720.)))
                .flex_shrink_0()
                .rounded(radius::XL)
                .bg(t.surface2)
                .shadow(t.e2())
                .occlude()
                .flex()
                .flex_col()
                // Scrolling the comments doesn't move to the next reel.
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .h(px(56.))
                        .flex_shrink_0()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().absolute().left(px(12.)).child(IconButton::new("reel-c-close", "x").side(22.).color(t.text).tooltip("Close").on_click(cx.listener(|this, _, _, cx| {
                            this.comments = None;
                            cx.notify();
                        }))))
                        .child(div().type_style(Type::Headline).text_color(t.text).child("Comments")),
                )
                .child(div().id("reel-c-list").flex_1().min_h_0().overflow_y_scroll().children(rows))
                .child(
                    div()
                        .p_3()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(user_avatar(&user(cx, 0).clone(), 32., window, cx))
                        .child(div().flex_1().h(px(40.)).px_4().rounded(radius::FULL).border_1().border_color(t.border_subtle).flex().items_center().type_style(Type::Body).child(Input::new(&c.input))),
                )
                .into_any_element(),
        )
    }
}

/// "mina reposted", "mina and tom liked", "mina and 3 others".
fn friends_line(names: &[&str], friends: &[Friend]) -> String {
    let who = match names {
        [] => return String::new(),
        [a] => (*a).to_owned(),
        [a, b] => format!("{a} and {b}"),
        [a, rest @ ..] => format!("{a} and {} others", rest.len()),
    };
    let did = friends[0].did;
    if friends.iter().any(|f| f.did != did) {
        // Their badges say who did what.
        return who;
    }
    let did = match did {
        Did::Liked => "liked",
        Did::Reposted => "reposted",
        Did::Commented => "commented",
    };
    format!("{who} {did}")
}

/// Who you know that liked or reposted this reel, above its author. A click opens their profile.
fn friends_bubble(p: &Post, window: &mut Window, cx: &mut Context<ReelsView>) -> Option<gpui_kit::AnyElement> {
    const FACE: f32 = 32.;
    const FACES: usize = 3;
    let first = p.friends.iter().find(|f| !f.text.is_empty()).or(p.friends.first())?;
    let said = Some(first.text.as_str()).filter(|t| !t.is_empty()).map(|t| crate::classic::feed::clip_caption(t, 70).map_or(t.to_owned(), |c| format!("{c}…")));
    // Under a note is only who wrote it; the others are there with their faces.
    let friends = if said.is_some() { std::slice::from_ref(first) } else { &p.friends[..] };
    let line = friends_line(&friends.iter().map(|f| user(cx, f.user).username.as_str()).collect::<Vec<_>>(), friends);
    let users: Vec<_> = p.friends.iter().map(|f| user(cx, f.user).clone()).collect();
    let white = gpui_kit::white();
    let heart = theme(cx).heart;
    let faces: Vec<_> = p
        .friends
        .iter()
        .zip(&users)
        .take(FACES)
        .enumerate()
        .map(|(i, (f, u))| {
            let (name, color) = match f.did {
                Did::Liked => ("heart-fill", heart),
                Did::Reposted => ("repeat-2", white),
                Did::Commented => ("message-circle-fill", white),
            };
            // Side by side: overlapping, they'd hide each other's badge.
            let badge = div().absolute().right(px(-3.)).bottom(px(-3.)).size(px(17.)).rounded(radius::FULL).bg(gpui_kit::hsla(0., 0., 0.13, 1.)).flex().items_center().justify_center().child(icon(name, 11., color));
            div().relative().flex_shrink_0().when(i > 0, |d| d.ml(px(6.))).child(user_avatar(u, FACE, window, cx)).child(badge)
        })
        .collect();
    let who = first.user;
    Some(
        div()
            .flex()
            .child(
                ui::Pressable::new(("reel-friends", p.id))
                    .label(line.clone())
                    .radius(px(22.))
                    .fill(gpui_kit::hsla(0., 0., 0., 0.55))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        crate::classic::shell::open_profile(cx, who);
                    })
                    .min_w_0()
                    .max_w(px(340.))
                    .p(px(6.))
                    .pr(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex().children(faces))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .map(|d| match said {
                                Some(t) => d
                                    .child(div().type_style(Type::CalloutStrong).text_color(white).child(ui::emoji_text(&t)))
                                    .child(div().type_style(Type::Caption).text_color(white.opacity(0.8)).truncate().child(line)),
                                None => d.child(div().type_style(Type::CalloutStrong).text_color(white).truncate().child(line)),
                            }),
                    ),
            )
            .into_any_element(),
    )
}

impl Render for ReelsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        if self.posts.is_empty() && !self.tried {
            self.load(false, cx);
        }
        if self.sheet.as_ref().is_some_and(|s| s.read(cx).is_closed()) {
            self.sheet = None;
        }
        let root = div()
            .id("reels")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .on_key_down(cx.listener(Self::on_key))
            .on_scroll(cx.listener(Self::on_wheel))
            .on_mouse_move(cx.listener(|this, e: &gpui_kit::MouseMoveEvent, _, cx| {
                if this.vol_drag && e.pressed_button == Some(MouseButton::Left) {
                    this.set_volume_at(e.position.x, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.vol_drag = false));
        let Some(p) = self.posts.get(self.index).cloned() else {
            let Fit { w, h, .. } = reel_fit(window);
            let body = if self.loading || !self.tried {
                crate::classic::widgets::slow_skeleton("reels-skel", window, cx, |cx| {
                    div().flex().justify_center().child(ui::skeleton(cx).w(px(w)).h(px(h)).rounded(radius::LG)).into_any_element()
                })
            } else if let Some(why) = self.error.clone() {
                ui::error_state(why, crate::classic::widgets::retry(cx, |this, cx| this.load(false, cx)), cx)
            } else {
                ui::empty_state("clapperboard", "No reels to show", "", None, cx)
            };
            return root.child(body).into_any_element();
        };
        if self.comments.is_none() && !self.focus.is_focused(window) {
            window.focus(&self.focus, cx);
        }
        let page_w = ui::ink::theme::page_width();
        let commenting = ui::ink::theme::hosting() && self.comments.is_some();
        let f = reel_fit(window);
        let Fit { w, h, over } = if commenting { beside_comments(f, page_w) } else { f };
        let video = crate::classic::media::reel_size(window, w, h);
        let key = Self::key(&p);
        // A new reel, or this one was stopped (you left Reels, or something else played): start it.
        if (self.started != Some(p.id) || !crate::classic::media::is_current(cx, &key))
            && let Some(url) = p.video.clone()
        {
            self.started = Some(p.id);
            crate::reel_watch::show(cx, p.id, self.index, &key);
            self.ahead = None;
            crate::classic::media::play_reel(cx, &key, &url, video);
        }
        crate::reel_watch::drawn(cx);
        let moving = self.rail.tick();
        let playing = crate::classic::media::is_playing(cx, &key);
        motion::drive(window, moving);
        // Video frames redraw this view (media::frame registers it); no per-vsync redraw needed.
        let muted = crate::classic::media::is_muted(cx, &key);
        let volume = if muted { 0. } else { crate::classic::media::volume(cx) };
        let (pos, dur) = crate::classic::media::progress(cx, &key).unwrap_or((0, 0));
        let frame = crate::classic::media::frame(window, cx, &key);
        if !moving {
            crate::classic::media::drop_last(cx);
        }
        // This one plays: get the one after it ready, so moving on doesn't wait for Instagram. Not
        // while it slides in: Windows setting up another video can hold up a few frames.
        if !moving
            && frame.is_some()
            && self.ahead != Some(p.id)
            && let Some(q) = self.index.checked_add_signed(self.dir as isize).and_then(|i| self.posts.get(i))
        {
            self.ahead = Some(p.id);
            if let Some(url) = &q.video {
                crate::classic::media::preload(cx, &Self::key(q), url, video);
            }
            // And the cover of the one after that, for flicking past.
            if let Some(q) = self.index.checked_add_signed(2 * self.dir as isize).and_then(|i| self.posts.get(i)) {
                crate::classic::widgets::load_photo(q.image_seed, w, h, window, cx);
            }
        }
        let white = gpui_kit::white();
        let rail = self.rail.value();

        // The column: the current reel and its neighbours, sliding with `rail`.
        let mut column = div().relative().w(px(w)).h(px(h)).overflow_hidden().rounded(if ui::ink::theme::hosting() { gpui_kit::px(12.) } else { radius::MD });
        for i in self.index.saturating_sub(1)..(self.index + 2).min(self.posts.len()) {
            let q = self.posts[i].clone();
            let top = (i as f32 - rail) * (h + GAP);
            if top.abs() > h + GAP {
                continue;
            }
            let current = i == self.index;
            let u = user(cx, q.user).clone();
            let author = q.user;
            let mut card = div()
                .id(ElementId::NamedInteger("reel".into(), q.id))
                .absolute()
                .left_0()
                .top(px(top))
                .w(px(w))
                .h(px(h))
                .rounded(if ui::ink::theme::hosting() { gpui_kit::px(12.) } else { radius::MD })
                .overflow_hidden()
                .bg(gpui_kit::black())
                .on_mouse_down(gpui_kit::MouseButton::Right, {
                    let post = q.clone();
                    move |e, _, cx| crate::classic::ctxmenu::post_menu(cx, e.position, &post)
                });
            card = match frame.clone().filter(|_| current).or_else(|| crate::classic::media::still(cx, &Self::key(&q))) {
                Some(img) => card.child(gpui_kit::img(gpui_kit::ImageSource::Render(img)).size_full().object_fit(gpui_kit::ObjectFit::Cover)),
                None => card.child(photo(ElementId::NamedInteger("reel-still".into(), q.id), q.image_seed, w, h)),
            };
            if current {
                // Closed, a caption is about two lines and "… more", like on Instagram.
                const MORE: &str = "more";
                // The view count and its gap sit beside it in the new interface.
                let beside = if ui::ink::theme::hosting() { 72. } else { 0. } + if over { OVER_W } else { 0. };
                let caption = q.caption.trim();
                let clip = crate::classic::feed::clip_caption(caption, ((w - 32. - beside) / 3.6) as usize);
                let open = self.caption_open && clip.is_some();
                let caption = match clip.filter(|_| !open) {
                    Some(c) => {
                        // Underlined so it reads as a button; the hard space keeps it with the "…".
                        let text = format!("{c}…\u{a0}{MORE}");
                        let underline = Some(gpui_kit::UnderlineStyle { thickness: px(1.), ..Default::default() });
                        ui::emoji_text(&text).style_range(text.len() - MORE.len()..text.len(), gpui_kit::HighlightStyle { font_weight: Some(gpui_kit::FontWeight::SEMIBOLD), underline, ..Default::default() })
                    }
                    None => ui::emoji_text(caption),
                };
                card = card
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)))
                    .when(!playing, |d| {
                        d.child(div().absolute().inset_0().flex().items_center().justify_center().child(div().size(px(64.)).rounded(radius::FULL).bg(gpui_kit::hsla(0., 0., 0., 0.4)).flex().items_center().justify_center().child(icon("play", 30., white))))
                    })
                    // A whole caption reaches up over the video: darken it so the text reads.
                    .when(open, |d| d.child(div().absolute().inset_0().bg(gpui_kit::hsla(0., 0., 0., 0.5))))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .px_4()
                            .pb_4()
                            .pt_12()
                            .bg(gpui_kit::linear_gradient(180., gpui_kit::linear_color_stop(gpui_kit::hsla(0., 0., 0., 0.), 0.), gpui_kit::linear_color_stop(gpui_kit::hsla(0., 0., 0., 0.65), 1.)))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_end()
                                    .gap_3()
                                    .when(over, |d| d.pr(px(OVER_W)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            // Classic gets no new features.
                                            .when(ui::ink::theme::hosting(), |d| d.children(friends_bubble(&q, window, cx)))
                                            .child(
                                                div()
                                                    .id("reel-author")
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap_2()
                                                    .cursor_pointer()
                                                    .on_click(move |_, _, cx| {
                                                        cx.stop_propagation();
                                                        crate::classic::shell::open_profile(cx, author);
                                                    })
                                                    .child(user_avatar(&u, 32., window, cx))
                                                    .child(div().type_style(Type::BodyStrong).text_color(white).child(u.username.clone())),
                                            )
                                            .when(!q.caption.trim().is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .id("reel-caption")
                                                        .type_style(Type::Callout)
                                                        .text_color(white)
                                                        .when(clip.is_some(), |d| {
                                                            d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                                                                this.caption_open = !this.caption_open;
                                                                this.caption_scroll.set_offset(Default::default());
                                                                cx.stop_propagation();
                                                                cx.notify();
                                                            }))
                                                        })
                                                        // Scrolling a long caption doesn't move to the next reel.
                                                        .on_scroll(cx.listener(|this, _, _, cx| {
                                                            if this.caption_open && this.caption_scroll.max_offset().y > px(0.) {
                                                                cx.stop_propagation();
                                                            }
                                                        }))
                                                        .child(div().id("reel-caption-text").max_h(px(h * 0.5)).overflow_y_scroll().track_scroll(&self.caption_scroll).child(caption)),
                                                )
                                            })
                                            // Classic gets no new features.
                                            .when(ui::ink::theme::hosting() && !q.song.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.))
                                                        .child(icon("music", 14., white))
                                                        .child(div().flex_1().min_w_0().truncate().type_style(Type::Callout).text_color(white).child(ui::emoji_text(&q.song))),
                                                )
                                            })
                                            .when(ui::ink::theme::hosting(), |d| d.children(about_line(&q, cx))),
                                    )
                                    // Its room is always kept, so the caption doesn't rewrap when the number arrives.
                                    .when(ui::ink::theme::hosting(), |d| {
                                        d.child(
                                            div()
                                                .flex_shrink_0()
                                                .min_w(px(60.))
                                                .flex()
                                                .items_center()
                                                .justify_end()
                                                .gap_1()
                                                .when_some(self.views.get(&q.id).copied().flatten(), |d, n| {
                                                    d.child(icon("eye", 18., white)).child(div().type_style(Type::CalloutStrong).text_color(white).child(mock::compact_count(n)))
                                                }),
                                        )
                                    }),
                            )
                            .child(div().h(px(2.)).w_full().rounded(radius::FULL).bg(gpui_kit::hsla(0., 0., 1., 0.25)).child(div().h_full().w(gpui_kit::relative(if dur > 0 { pos as f32 / dur as f32 } else { 0. })).rounded(radius::FULL).bg(white))),
                    );
            }
            column = column.child(card);
        }

        // On the reel they're white on dark, whatever the theme.
        let on_dark = gpui_kit::hsla(0., 0., 0., 0.5);
        let (fg, fg_dim) = if over { (white, gpui_kit::hsla(0., 0., 1., 0.6)) } else { (t.text, t.text_tertiary) };
        let (liked, likes) = like_state(cx, &p);
        let reposted = crate::classic::data::is_reposted(cx, p.id);
        let saved = crate::classic::data::is_saved(cx, p.id, false);
        let count = |n: u32| div().type_style(Type::Caption).text_color(fg).child(mock::compact_count(n));
        let (pl, pr, ps, psv) = (p.clone(), p.clone(), p.clone(), p.clone());
        let vol_bar = self.vol_bar.clone();
        // Classic gets no new features.
        let quick = ui::ink::theme::hosting() && crate::ink::quick_send::has_picks(cx);
        // Sizes that look the same: the bubble and the plane fill their box, the bookmark and the
        // arrows don't. The plane leans right and the speaker left, so they move a little back. Classic stays as it is.
        let even = |b: IconButton, side: f32, dx: f32| if ui::ink::theme::hosting() { b.side(28.).glyph(side, dx) } else { b };
        let share = even(IconButton::new("reel-share", "send").side(28.), 24., -1.).color(fg).on_click(cx.listener(move |this, _, _, cx| {
            this.sheet = Some(cx.new(|cx| Sheet::new(SheetKind::Share(ps.clone()), cx)));
            cx.notify();
        }));
        let share = if quick { crate::ink::quick_send::share(share.label("Share"), &p, window, cx) } else { share.tooltip("Share").into_any_element() };
        let actions = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(div().flex().flex_col().items_center().gap_1().child(even(IconButton::new("reel-like", if liked { "heart-fill" } else { "heart" }).side(28.), 27., 0.).color(if liked { t.heart } else { fg }).tooltip(if liked { "Unlike" } else { "Like" }).on_click(move |_, _, cx| crate::classic::data::set_liked(cx, &pl, !liked))).child(if p.likes_hidden { div().type_style(Type::Caption).text_color(fg).child("Likes") } else { count(likes) }))
            .child(div().flex().flex_col().items_center().gap_1().child(even(IconButton::new("reel-comments", "message-circle").side(28.), 25., 0.).color(fg).tooltip("Comment").on_click(cx.listener(|this, _, window, cx| this.open_comments(window, cx)))).child(count(p.comments)))
            .child(div().flex().flex_col().items_center().gap_1().child(even(IconButton::new("reel-repost", "repeat-2").side(28.), 28., 0.).color(if reposted { t.accent } else { fg }).tooltip("Repost").on_click(move |_, _, cx| crate::classic::data::set_reposted(cx, &pr, !reposted))).child(count(p.reposts + reposted as u32)))
            .child(div().flex().flex_col().items_center().gap_1().child(share).when(!p.shares_hidden, |d| d.child(count(p.shares))))
            .child(even(IconButton::new("reel-save", if saved { "bookmark-fill" } else { "bookmark" }).side(28.), 26., 0.).color(fg).tooltip(if saved { "Remove from saved" } else { "Save" }).on_click(move |_, _, cx| crate::classic::widgets::toggle_saved(cx, &psv)))
            // Classic gets no new features.
            .when_some(p.video.clone().filter(|_| ui::ink::theme::hosting()), |d, url| {
                let saving = crate::classic::ctxmenu::saving(cx, &url);
                let name = crate::classic::ctxmenu::file_name(cx, &p);
                d.child(
                    div()
                        .relative()
                        .child(
                            even(IconButton::new("reel-download", "download").side(28.), 25., 0.)
                                .color(if saving.is_some() { fg_dim } else { fg })
                                .tooltip(if saving.is_some() { "Downloading" } else { "Download" })
                                .on_click(move |_, _, cx| crate::classic::ctxmenu::save_video(cx, url.clone(), name.clone())),
                        )
                        // In the gap below, so nothing moves when it shows.
                        .when_some(saving, |d, n| {
                            d.child(div().absolute().left_0().right_0().top_full().flex().justify_center().type_style(Type::Caption).text_color(fg).child(format!("{n}%")))
                        }),
                )
            })
            // Volume: the speaker mutes; the bar beneath sets the level (drag or click).
            .child(
                div()
                    .id("reel-volume-area")
                    // Classic gets no new features.
                    .when(ui::ink::theme::hosting(), |d| d.on_scroll(cx.listener(Self::volume_wheel)))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(even(IconButton::new("reel-mute", if volume == 0. { "volume-x" } else { "volume-2" }).side(24.), 24., 1.).color(fg).tooltip(if volume == 0. { "Unmute" } else { "Mute" }).on_click(cx.listener(move |_, _, _, cx| {
                        crate::classic::media::toggle_mute(cx, &key);
                        cx.notify();
                    })))
                    .child(
                        div()
                            .id("reel-volume")
                            .w(px(56.))
                            .h(px(16.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                                this.vol_drag = true;
                                this.set_volume_at(e.position.x, cx);
                                cx.stop_propagation();
                            }))
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(4.))
                                    .rounded(radius::FULL)
                                    .bg(if over { gpui_kit::hsla(0., 0., 1., 0.25) } else { t.surface3 })
                                    .child(div().absolute().left_0().top_0().h_full().w(gpui_kit::relative(volume)).rounded(radius::FULL).bg(fg))
                                    .child(div().absolute().top(px(-4.)).left(gpui_kit::relative(volume)).ml(px(-6.)).size(px(12.)).rounded(radius::FULL).bg(fg))
                                    .child(gpui_kit::canvas(move |b, _, _| vol_bar.set(Some(b)), |_, _, _, _| {}).absolute().inset_0()),
                            ),
                    ),
            );
        let arrow = |id: &'static str, up: bool| {
            div()
                .id(id)
                .size(px(44.))
                .rounded(radius::FULL)
                .bg(if over { on_dark } else { t.surface2 })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(if over { gpui_kit::hsla(0., 0., 0., 0.7) } else { t.surface3 }))
                .child(icon("chevron-right", 22., fg).with_transformation(Transformation::rotate(radians(if up { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 }))))
        };
        let arrows = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(arrow("reel-up", true).on_click(cx.listener(|this, _, _, cx| this.step(-1, cx))))
            .child(arrow("reel-down", false).on_click(cx.listener(|this, _, _, cx| this.step(1, cx))));
        let panel = self.comments_panel(h, window, cx);
        // No room beside the reel: the comments cover part of it, so not see-through there.
        let cover = over || commenting && w + 72. + PANEL_W + 32. > page_w + 1.;
        let (on_reel, panel) = if cover { (panel.map(|p| ui::ink::overlay::surface().rounded(radius::XL).absolute().right(px(12.)).bottom(px(12.)).child(p)), None) } else { (None, panel) };
        if over {
            return root
                .child(
                    div()
                        .relative()
                        .w(px(w))
                        .h(px(h))
                        .child(column)
                        // Under the comments there's nothing to press.
                        .when(on_reel.is_none(), |d| d.child(
                            div()
                                .absolute()
                                .right(px(12.))
                                .bottom(px(36.))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_3()
                                .when(h > 760., |d| d.child(arrows))
                                // The wheel still changes reels.
                                .child(div().id("reel-actions").block_mouse_except_scroll().w(px(OVER_W - 4.)).py_4().flex().justify_center().rounded(px(20.)).bg(on_dark).child(actions)),
                        ))
                        .children(on_reel),
                )
                .children(self.sheet.clone().map(|s| div().absolute().inset_0().child(s)))
                .into_any_element();
        }
        root.child(
            div()
                .relative()
                .flex()
                .flex_row()
                .items_end()
                .gap_4()
                .child(column)
                .child(actions)
                .children(panel)
                .children(on_reel),
        )
        // Not over the comments.
        .when(!(commenting && w + 72. + PANEL_W + 176. > page_w), |d| d.child(div().absolute().right(px(24.)).top_0().bottom_0().flex().flex_col().justify_center().child(arrows)))
        .children(self.sheet.clone().map(|s| div().absolute().inset_0().child(s)))
        .into_any_element()
    }
}

/// Where a reel was taken, who's tagged in it, and whether AI made it: a line under the caption.
fn about_line(p: &Post, cx: &mut Context<ReelsView>) -> Option<gpui_kit::AnyElement> {
    if p.place.is_none() && p.tagged.is_empty() && !p.ai {
        return None;
    }
    let white = gpui_kit::white();
    let part = |name: &'static str, text: String| {
        div().min_w_0().flex().items_center().gap(px(5.)).child(icon(name, 14., white).flex_shrink_0()).child(div().min_w_0().truncate().child(text))
    };
    let people = match p.tagged[..] {
        [] => None,
        [one] => Some(user(cx, one).username.clone().to_string()),
        _ => Some(format!("{} people", p.tagged.len())),
    };
    let tagged = p.tagged.clone();
    Some(
        div()
            .flex()
            .flex_wrap()
            .gap_x(px(14.))
            .gap_y(px(4.))
            .type_style(Type::Callout)
            .text_color(white)
            .when_some(p.place.clone(), |d, (id, title)| {
                d.child(part("map-pin", title.clone()).id("reel-place").cursor_pointer().hover(|s| s.underline()).on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    crate::classic::shell::open_collection(cx, crate::classic::data::CollectionKey::Place { id: id.clone(), title: title.clone() });
                }))
            })
            .when_some(people, |d, text| {
                d.child(part("user", text).id("reel-tagged").cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let [one] = tagged[..] {
                        return crate::classic::shell::open_profile(cx, one);
                    }
                    let people = tagged.clone();
                    this.sheet = Some(cx.new(|cx| Sheet::new(SheetKind::Tagged(people), cx)));
                    cx.notify();
                })))
            })
            .when(p.ai, |d| d.child(div().px(px(6.)).rounded(px(4.)).border_1().border_color(white.opacity(0.6)).type_style(Type::Caption).child("Made with AI")))
            .into_any_element(),
    )
}

/// Explore: a grid of posts and reels picked for you; "Load more" continues it.
pub struct ExploreView {
    posts: Vec<Post>,
    loading: bool,
    tried: bool,
    error: Option<String>,
    _load: Option<Task<()>>,
}

impl ExploreView {
    pub fn new() -> Self {
        Self { posts: Vec::new(), loading: false, tried: false, error: None, _load: None }
    }

    fn load(&mut self, more: bool, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.tried = true;
        self.error = None;
        let data = cx.global::<Data>().0.clone();
        self._load = Some(cx.spawn(async move |this, cx| {
            let (posts, err) = cx.background_spawn(async move { net::health::track(|| data.explore(more)) }).await;
            this.update(cx, |v, cx| {
                crate::classic::data::refresh_users(cx);
                v.loading = false;
                v.error = err.filter(|_| posts.is_empty() && v.posts.is_empty());
                let seen: std::collections::HashSet<u64> = v.posts.iter().map(|p| p.id).collect();
                v.posts.extend(posts.into_iter().filter(|p| !seen.contains(&p.id)));
                cx.notify();
            })
            .ok();
        }));
    }
}

impl Render for ExploreView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        if !self.tried {
            self.load(false, cx);
        }
        // Instagram's Explore: 4 columns of 3:4 tiles on wide windows (up to ~1480 px), 3 below.
        let avail = crate::classic::shell::content_w(window) - 80.;
        let (cols, tile_w, tile_h, grid_w) = crate::classic::profile::grid_dims(avail, if avail.clamp(300., 1480.) >= 1100. { 4 } else { 3 }, 1480.);
        let posts = self.posts.clone();
        div()
            .id("explore")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .child(div().w(px(grid_w)).pt(px(32.)).pb_4().type_style(Type::Title1).text_color(t.text).child("Explore"))
            .child(if posts.is_empty() {
                if self.loading {
                    crate::classic::widgets::slow_skeleton("explore-skel", window, cx, |cx| crate::classic::profile::grid_skeleton(cols, tile_w, tile_h, cx))
                } else if let Some(why) = self.error.clone() {
                    ui::error_state(why, crate::classic::widgets::retry(cx, |this, cx| this.load(false, cx)), cx)
                } else {
                    ui::empty_state("search", "Nothing to explore", "Check back in a bit.", None, cx)
                }
            } else {
                let grid = crate::classic::profile::post_grid_cols("explore", &posts, cols, tile_w, tile_h, window, cx);
                crate::classic::widgets::fade_in("explore-grid", div().flex().justify_center().child(grid), window, cx)
            })
            .when(!posts.is_empty(), |d| {
                d.child(
                    div()
                        .id("explore-more")
                        .my_8()
                        .px_4()
                        .py_2()
                        .rounded(radius::LG)
                        .bg(t.surface2)
                        .cursor_pointer()
                        .type_style(Type::CalloutStrong)
                        .text_color(t.text)
                        .on_click(cx.listener(|this, _, _, cx| this.load(true, cx)))
                        .child(if self.loading { "Loading…" } else { "Load more" }),
                )
            })
    }
}

/// A comment row at its real size: avatar and two text lines.
fn comment_skeleton(cx: &gpui_kit::App) -> gpui_kit::Div {
    div()
        .px_4()
        .py_2()
        .flex()
        .flex_row()
        .gap_3()
        .child(ui::skeleton(cx).size(px(32.)).rounded(radius::FULL))
        .child(div().flex().flex_col().gap(px(6.)).pt(px(4.)).child(ui::skeleton(cx).w(px(120.)).h(px(10.))).child(ui::skeleton(cx).w(px(190.)).h(px(10.))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reels_fill_the_page() {
        let wide = fit(2492., 1346.);
        assert!(!wide.over && wide.h == 1330., "{wide:?}");
        // A tall screen is all reel: the full height, its sides cut a little.
        assert_eq!(fit(1009., 1822.), Fit { w: 1009., h: 1822., over: true });
        // Much narrower than a reel: not cut to a strip.
        let thin = fit(500., 1800.);
        assert!(thin.over && thin.w == 500. && thin.h < 1000., "{thin:?}");
        // Comments beside it when it's nearly wide enough.
        let f = beside_comments(fit(1009., 1050.), 1009.);
        assert!(f.w + 72. + PANEL_W < 1009. && f.w > 450., "{f:?}");
        for (w, h) in [(890., 576.), (1009., 1050.), (890., 1300.), (600., 900.)] {
            let f = fit(w, h);
            assert!(f.w <= w && f.h <= h, "{w} x {h}: {f:?}");
        }
    }
    use std::time::{Duration, Instant};

    /// Every step out of wheel events given as (ms, px).
    fn steps(events: impl IntoIterator<Item = (u64, f32)>) -> Vec<(u64, i32)> {
        let t = Instant::now();
        let mut w = Wheel::new(t);
        events.into_iter().map(|(ms, dy)| (ms, w.turn(dy, t + Duration::from_millis(ms)))).filter(|(_, d)| *d != 0).collect()
    }

    #[test]
    fn each_notch_moves_on_at_once() {
        assert_eq!(steps([(0, -78.), (200, -78.), (400, -78.), (600, 78.)]), [(0, 1), (200, 1), (400, 1), (600, -1)]);
    }

    #[test]
    fn friends_read_as_a_sentence() {
        use super::{Did, Friend, friends_line};
        let f = |dids: &[Did]| dids.iter().map(|&did| Friend { user: 1, did, text: String::new() }).collect::<Vec<_>>();
        assert_eq!(friends_line(&["a"], &f(&[Did::Reposted])), "a reposted");
        assert_eq!(friends_line(&["a", "b"], &f(&[Did::Liked, Did::Liked])), "a and b liked");
        assert_eq!(friends_line(&["a", "b", "c"], &f(&[Did::Liked; 3])), "a and 2 others liked");
        assert_eq!(friends_line(&["a", "b"], &f(&[Did::Liked, Did::Reposted])), "a and b");
    }

    #[test]
    fn a_flick_of_notches_is_one_reel() {
        assert_eq!(steps([(0, -78.), (40, -78.), (80, -78.), (130, -78.)]), [(0, 1)]);
        // Holding on goes further.
        assert_eq!(steps((0..12).map(|i| (i * 100, -78.))), [(0, 1), (500, 1), (1000, 1)]);
    }

    #[test]
    fn a_touchpad_gliding_out_is_one_reel() {
        // A second of ever smaller moves.
        assert_eq!(steps((0..80).map(|i| (i * 12, -24. * 0.93f32.powi(i as i32)))), [(24, 1)]);
        // A finger brushing it isn't a flick.
        assert_eq!(steps([(0, -10.), (12, -15.), (24, -8.)]), []);
    }

    #[test]
    fn the_wheel_turns_the_volume() {
        use super::wheel_volume;
        assert!((wheel_volume(0.5, 78.) - 0.55).abs() < 0.001);
        assert!((wheel_volume(0.5, -156.) - 0.4).abs() < 0.001);
        assert_eq!((wheel_volume(0.98, 78.), wheel_volume(0.02, -78.)), (1., 0.));
    }

    #[test]
    fn slow_small_notches_add_up() {
        // Windows set to scroll one line per notch.
        assert_eq!(steps([(0, -26.), (300, -26.), (600, -26.), (900, -26.), (1200, -26.), (1500, -26.)]), [(600, 1), (1500, 1)]);
    }

    #[test]
    fn turning_around_counts_from_zero() {
        assert_eq!(steps([(0, -50.), (20, 40.), (40, 40.)]), [(40, -1)]);
    }
}
