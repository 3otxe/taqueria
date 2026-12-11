//! Right-click menus: one popover hosted by the shell (`shell::context_menu`), plus the item lists
//! for posts, media and profiles. Opens at the cursor, closes on Esc / click outside / a pick;
//! Up/Down/Enter drive it from the keyboard.

use std::path::PathBuf;

use gpui_kit::{
    AnyElement, App, Context, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseMoveEvent, ParentElement, Pixels, Point, Render, SharedString, StatefulInteractiveElement as _, Styled, Window,
    anchored, deferred, div, hsla, prelude::FluentBuilder,
};
use motion::Spring;
use ui::{Type, TypeExt as _, px, radius, theme};

use crate::data::{self, Data};

pub struct Item {
    label: SharedString,
    danger: bool,
    run: Box<dyn FnOnce(&mut App)>,
}

pub fn item(label: impl Into<SharedString>, run: impl FnOnce(&mut App) + 'static) -> Item {
    Item { label: label.into(), danger: false, run: Box::new(run) }
}

impl Item {
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

struct Open {
    pos: Point<Pixels>,
    items: Vec<Item>,
    sel: Option<usize>,
    /// Focus before the menu stole it, given back on close.
    prev: Option<FocusHandle>,
}

pub struct CtxMenu {
    open: Option<Open>,
    focus: FocusHandle,
    /// Bumped per opening so the entrance spring replays.
    epoch: u64,
}

impl CtxMenu {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { open: None, focus: cx.focus_handle(), epoch: 0 }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn show(&mut self, pos: Point<Pixels>, items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) {
        if items.is_empty() {
            return;
        }
        self.epoch += 1;
        let prev = self.open.take().and_then(|o| o.prev).or_else(|| window.focused(cx));
        self.open = Some(Open { pos, items, sel: None, prev });
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Open> {
        let o = self.open.take()?;
        if let Some(p) = &o.prev {
            window.focus(p, cx);
        }
        cx.notify();
        Some(o)
    }

    fn pick(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut o) = self.close(window, cx) {
            if ix < o.items.len() {
                (o.items.swap_remove(ix).run)(cx);
            }
        }
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(o) = self.open.as_mut() else { return };
        let n = o.items.len();
        match e.keystroke.key.as_str() {
            "escape" => drop(self.close(window, cx)),
            "down" | "tab" => o.sel = Some(o.sel.map_or(0, |s| (s + 1) % n)),
            "up" => o.sel = Some(o.sel.map_or(n - 1, |s| (s + n - 1) % n)),
            "enter" | "space" => match o.sel {
                Some(ix) => self.pick(ix, window, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for CtxMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().id("ctx-menu-host").key_context("CtxMenu").track_focus(&self.focus).on_key_down(cx.listener(|this, e, window, cx| this.on_key(e, window, cx)));
        let Some(o) = self.open.as_ref() else { return root };
        let t = theme(cx).clone();
        let a = crate::widgets::enter(ElementId::NamedInteger("ctx-in".into(), self.epoch), Spring::SNAPPY, window, cx);
        let rows: Vec<AnyElement> = o
            .items
            .iter()
            .enumerate()
            .map(|(ix, it)| {
                div()
                    .id(ElementId::NamedInteger("ctx-item".into(), ix as u64))
                    .h(px(34.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .type_style(Type::Callout)
                    .text_color(if it.danger { t.heart } else { t.text })
                    .when(o.sel == Some(ix), |d| d.bg(hsla(0., 0., 0.5, 0.14)))
                    .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                        if let Some(o) = this.open.as_mut().filter(|o| o.sel != Some(ix)) {
                            o.sel = Some(ix);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| this.pick(ix, window, cx)))
                    .child(it.label.clone())
                    .into_any_element()
            })
            .collect();
        root.child(
            deferred(
                anchored().position(o.pos).child(
                    div()
                        .id("ctx-menu")
                        .relative()
                        .top(px((1. - a) * -6.))
                        .opacity(a)
                        .occlude()
                        .w(px(208.))
                        .p_1()
                        .rounded(radius::LG)
                        .bg(t.surface3)
                        .shadow(t.e2())
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| drop(this.close(window, cx))))
                        .children(rows),
                ),
            )
            .with_priority(3),
        )
    }
}

// ------------------------------------------------------------------ menus

/// Run `work` on a worker, then `done` with its result on the UI thread.
fn background<T: Send + 'static>(cx: &mut App, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T, &mut App) + 'static) {
    cx.spawn(async move |cx| {
        let r = cx.background_executor().spawn(async move { work() }).await;
        let _ = cx.update(|cx| done(r, cx));
    })
    .detach();
}

fn downloads() -> PathBuf {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads")).unwrap_or_else(std::env::temp_dir)
}

/// `name` + `ext` in Downloads, or "name (2).ext" if taken. Blocking file I/O: workers only.
fn save_bytes(bytes: &[u8], name: &str, ext: &str) -> Result<PathBuf, String> {
    let dir = downloads();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut path = dir.join(format!("{name}.{ext}"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{name} ({n}).{ext}"));
    }
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Full-resolution file of a photo or video, into Downloads; a toast says how it went.
fn save(cx: &mut App, url: String, video: bool, name: String) {
    background(
        cx,
        move || {
            // The original rendition; a photo is also likely in the image cache already.
            let bytes = if video { net::cdn::get(&url) } else { crate::images::fetch(&url).map(|b| b.to_vec()).ok_or_else(|| "download failed".to_owned()) }?;
            let ext = if video { "mp4" } else { url.split('?').next().and_then(|p| p.rsplit_once('.')).map(|(_, e)| e).filter(|e| e.len() <= 4).unwrap_or("jpg") };
            save_bytes(&bytes, &name, ext)
        },
        move |r, cx| match r {
            Ok(p) => crate::shell::toast(cx, "Saved to Downloads", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), 0),
            Err(e) => {
                eprintln!("[action] save media: {e}");
                crate::shell::toast(cx, if video { "Couldn't save video" } else { "Couldn't save image" }, e, 3);
            }
        },
    );
}

/// Photo to the clipboard as a PNG.
fn copy_image(cx: &mut App, url: String) {
    background(
        cx,
        move || {
            let bytes = crate::images::fetch(&url)?;
            let img = image::load_from_memory(&bytes).ok()?;
            let mut png = std::io::Cursor::new(Vec::new());
            img.write_to(&mut png, image::ImageFormat::Png).ok()?;
            Some(png.into_inner())
        },
        |png, cx| match png {
            Some(png) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_image(&gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, png)));
                crate::shell::toast(cx, "Image copied", "", 0);
            }
            None => crate::shell::toast(cx, "Couldn't copy image", "", 3),
        },
    );
}

fn copy_text(cx: &mut App, text: String, what: &'static str) {
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
    crate::shell::toast(cx, what, "", 0);
}

fn profile_link(username: &str) -> String {
    format!("https://www.instagram.com/{username}/")
}

/// The save / copy / open items for one photo or video file.
fn media_items(items: &mut Vec<Item>, seed: u64, video: Option<String>, name: String, open: Option<String>) {
    let image = crate::images::original(seed);
    if let Some(v) = video.clone() {
        let name = name.clone();
        items.push(item("Save video", move |cx| save(cx, v, true, name)));
    } else if let Some(u) = image.clone() {
        let name = name.clone();
        items.push(item("Save image", move |cx| save(cx, u, false, name)));
    }
    // A video's cover is still a photo worth copying.
    if let Some(u) = image.clone() {
        items.push(item("Copy image", move |cx| copy_image(cx, u)));
    }
    if let Some(u) = open.or(video).or(image) {
        items.push(item("Open in browser", move |cx| cx.open_url(&u)));
    }
}

/// Image / video outside a post (media viewer, DM photos): save, copy, open.
pub fn media_menu(cx: &mut App, pos: Point<Pixels>, seed: u64, video: Option<String>, name: &str) {
    let mut items = Vec::new();
    media_items(&mut items, seed, video, format!("instagram_{name}"), None);
    crate::shell::context_menu(cx, pos, items);
}

/// Post (feed card, post view, reel, grid tile).
pub fn post_menu(cx: &mut App, pos: Point<Pixels>, post: &mock::Post) {
    let data = cx.global::<Data>().0.clone();
    let user = data::user(cx, post.user).clone();
    let link = data.post_link(post).map(|l| if post.video.is_some() { l.replace("/p/", "/reel/") } else { l });
    let code = link.as_deref().and_then(|l| l.trim_end_matches('/').rsplit('/').next()).unwrap_or("post").to_owned();
    let mut items = Vec::new();
    if let Some(l) = link.clone() {
        items.push(item("Copy link", move |cx| copy_text(cx, l, "Link copied to clipboard")));
    }
    media_items(&mut items, post.image_seed, post.video.clone(), format!("{}_{code}", user.username), link);
    let uid = post.user;
    items.push(item(format!("Go to @{}", user.username), move |cx| crate::shell::open_profile(cx, uid)));
    let saved = data::is_saved(cx, post.id, false);
    let p = post.clone();
    items.push(item(if saved { "Remove from saved" } else { "Save" }, move |cx| data::set_saved(cx, &p, !saved)));
    if !post.caption.is_empty() {
        let c = post.caption.clone();
        items.push(item("Copy caption", move |cx| copy_text(cx, c, "Caption copied")));
    }
    crate::shell::context_menu(cx, pos, items);
}

/// Avatar, username or profile header.
pub fn profile_menu(cx: &mut App, pos: Point<Pixels>, user: u64) {
    let u = data::user(cx, user).clone();
    let mut items = Vec::new();
    let link = profile_link(&u.username);
    let l = link.clone();
    items.push(item("Copy profile link", move |cx| copy_text(cx, l, "Link copied to clipboard")));
    items.push(item("Open in browser", move |cx| cx.open_url(&link)));
    if user != 0 {
        items.push(item("Message", move |cx| crate::profile::message(user, cx)));
        let on = data::is_following(cx, user, u.you_follow.unwrap_or(false));
        let follow = item(if on { "Unfollow" } else { "Follow" }, move |cx| data::set_following(cx, user, !on));
        items.push(if on { follow.danger() } else { follow });
    }
    crate::shell::context_menu(cx, pos, items);
}
