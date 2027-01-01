//! What the Mac does its own way: menus, sharing, Quick Look, dragging photos out, glass, swipes
//! and Spotlight. On Windows every function here does nothing, and taqueria draws its own.

use gpui_kit::{App, Bounds, Div, Pixels, Point, ScrollEvent, Stateful, Window};

use crate::classic::ctxmenu::Item;

/// What's under the pointer, for Quick Look and dragging out.
#[derive(Clone, PartialEq, Debug)]
pub struct Media {
    pub seed: u64,
    /// The file, when it's a video.
    pub video: Option<String>,
}

/// One button on a glass bar, in layout px from the bar's corner.
#[derive(Clone, Default)]
pub struct BarItem {
    pub icon: &'static str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The icon's side.
    pub size: f32,
    pub on: bool,
    pub dim: bool,
    pub dot: bool,
    pub badge: u32,
    pub tip: String,
    pub text: &'static str,
    pub keys: String,
}

/// A row of the search window.
pub struct PaletteRow {
    pub title: String,
    pub hint: String,
    /// Empty for a person: `face` (an image seed) and `initials` instead.
    pub icon: &'static str,
    pub face: Option<u64>,
    pub initials: String,
    pub removable: bool,
}

/// The rest of the search window.
pub struct Palette {
    /// Which opening this is, so a new one starts empty.
    pub opening: usize,
    pub selected: usize,
    pub reveal: bool,
    pub empty: &'static str,
    pub placeholder: &'static str,
    pub enter: &'static str,
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    pub fn menu(_: &mut App, _: Point<Pixels>, items: Vec<Item>) -> Option<Vec<Item>> {
        Some(items)
    }
    pub fn share_link(_: &App, _: String, _: Point<Pixels>) {}
    pub fn share_media(_: &mut App, _: Media, _: Point<Pixels>) {}
    pub fn media(el: Stateful<Div>, _: Media) -> Stateful<Div> {
        el
    }
    pub fn hover(el: Stateful<Div>, _: Media) -> Stateful<Div> {
        el
    }
    pub fn quick_look(_: &mut App) -> bool {
        false
    }
    pub fn haptic() {}
    pub fn swipe(_: &ScrollEvent, _: &Window) -> Option<bool> {
        None
    }
    pub fn hold_swipe() {}
    pub fn spotlight(_: &[mock::Thread], _: &mut App) {}
    pub fn glass_on() -> bool {
        false
    }
    pub fn begin() {}
    pub fn flush() -> Option<gpui_kit::AnyElement> {
        None
    }
    pub fn clear() {}
    pub fn dock(_: u32, _: Vec<(String, String, u64)>, _: &mut App) -> gpui_kit::AnyElement {
        gpui_kit::IntoElement::into_any_element(gpui_kit::Empty)
    }
    pub fn palette(_: Vec<PaletteRow>, _: Palette, _: &mut App) -> gpui_kit::AnyElement {
        gpui_kit::IntoElement::into_any_element(gpui_kit::Empty)
    }
    pub fn bar(_: &'static str, _: f32, _: Vec<BarItem>) -> gpui_kit::AnyElement {
        gpui_kit::IntoElement::into_any_element(gpui_kit::Empty)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::{
        cell::{Cell, RefCell},
        path::PathBuf,
        sync::{Arc, Mutex, mpsc},
        task::{Poll, Waker},
        time::Duration,
    };

    use gpui_kit::{
        AppContext as _, Context, ExternalDragPayload, FileDragPaths, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _,
        Styled as _, StyledImage as _, TouchPhase, canvas, div, img,
    };
    use serde_json::{Value, json};

    use super::*;
    use crate::images;

    // ---------- menus ----------

    /// SF Symbols for what our menus say.
    fn symbol(label: &str) -> &'static str {
        match label {
            "Copy link" | "Copy profile link" => "link",
            "Share…" => "square.and.arrow.up",
            "Save image" | "Save video" => "square.and.arrow.down",
            "Copy image" => "photo.on.rectangle",
            "Copy caption" | "Copy" | "Copy text" => "doc.on.doc",
            "Open in browser" => "safari",
            "Save" => "bookmark",
            "Remove from saved" => "bookmark.slash",
            "Message" => "bubble.left",
            "Follow" => "person.badge.plus",
            "Unfollow" => "person.badge.minus",
            "Pin" => "pin",
            "Unpin" => "pin.slash",
            "Mute" => "bell.slash",
            "Unmute" => "bell",
            "Reply" => "arrowshape.turn.up.left",
            "Forward" => "arrowshape.turn.up.right",
            "Edit" => "pencil",
            "Unsend" | "Delete chat" | "Delete" => "trash",
            "Search in chat" | "Search" => "magnifyingglass",
            "Settings" => "gearshape",
            "Your activity" => "chart.line.uptrend.xyaxis",
            "Saved" => "bookmark",
            "Light mode" => "sun.max",
            "Dark mode" => "moon",
            "Replay onboarding" => "play",
            "Support taqueria" => "heart",
            "Switch to the classic interface" => "macwindow",
            "Switch accounts" => "person.2",
            "Log out" => "rectangle.portrait.and.arrow.right",
            l if l.starts_with("Go to @") => "person.crop.circle",
            _ => "",
        }
    }

    /// Opens a real menu; `None` because nothing is left for taqueria to draw.
    pub fn menu(cx: &mut App, pos: Point<Pixels>, items: Vec<Item>) -> Option<Vec<Item>> {
        // Lists with a current choice (devices) have checks instead of pictures.
        let checks = items.iter().any(|i| i.checked);
        let rows: Vec<Value> = items
            .iter()
            .enumerate()
            .map(|(n, i)| json!({ "label": i.label.as_ref(), "header": i.header, "danger": i.danger, "checked": i.checked, "line": i.line || i.danger && n > 0, "symbol": if checks { "" } else { symbol(&i.label) } }))
            .collect();
        let slot: Arc<Mutex<(Option<Option<usize>>, Option<Waker>)>> = Arc::default();
        let s = slot.clone();
        net::native::menu(&rows.into(), pos.x.as_f32(), pos.y.as_f32(), move |picked| {
            let mut s = s.lock().unwrap();
            s.0 = Some(picked);
            if let Some(w) = s.1.take() {
                w.wake();
            }
        });
        cx.spawn(async move |cx| {
            let picked = std::future::poll_fn(|c| {
                let mut s = slot.lock().unwrap();
                match s.0.take() {
                    Some(p) => Poll::Ready(p),
                    None => {
                        s.1 = Some(c.waker().clone());
                        Poll::Pending
                    }
                }
            })
            .await;
            if let Some(item) = picked.and_then(|ix| items.into_iter().nth(ix)) {
                let _ = cx.update(|cx| (item.run)(cx));
            }
        })
        .detach();
        None
    }

    // ---------- files ----------

    /// The full-size file of `m` in the temp folder. Blocks.
    fn file(m: &Media) -> Option<PathBuf> {
        let dir = std::env::temp_dir().join("taqueria-files");
        std::fs::create_dir_all(&dir).ok()?;
        let ext = |url: &str, or: &'static str| {
            url.split('?').next().and_then(|p| p.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase()).filter(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png" | "webp" | "heic" | "gif" | "mp4" | "mov")).unwrap_or(or.into())
        };
        let path = match &m.video {
            Some(v) => dir.join(format!("instagram_{:x}.{}", m.seed, ext(v, "mp4"))),
            None => dir.join(format!("instagram_{:x}.{}", m.seed, ext(&images::original(m.seed)?, "jpg"))),
        };
        if path.exists() {
            return Some(path);
        }
        // Under another name until it's whole.
        let part = path.with_extension("part");
        match &m.video {
            Some(v) => net::cdn::download(v, &mut std::fs::File::create(&part).ok()?, |_| {}).ok()?,
            None => std::fs::write(&part, &images::fetch(&images::original(m.seed)?)?[..]).ok()?,
        }
        std::fs::rename(&part, &path).ok()?;
        Some(path)
    }

    fn with_file(cx: &mut App, m: Media, f: impl FnOnce(PathBuf) + 'static) {
        cx.spawn(async move |cx| {
            let got = cx.background_executor().spawn(async move { file(&m) }).await;
            let _ = cx.update(|cx| match got {
                Some(p) => f(p),
                None => crate::nav::toast(cx, "Couldn't open that", "The file didn't download.", 3),
            });
        })
        .detach();
    }

    pub fn share_link(_: &App, link: String, pos: Point<Pixels>) {
        net::native::share(&[link], pos.x.as_f32(), pos.y.as_f32());
    }

    pub fn share_media(cx: &mut App, m: Media, pos: Point<Pixels>) {
        with_file(cx, m, move |p| net::native::share(&[p.to_string_lossy().into_owned()], pos.x.as_f32(), pos.y.as_f32()));
    }

    // ---------- Quick Look and dragging out ----------

    thread_local! {
        static HOVERED: RefCell<Option<Media>> = const { RefCell::new(None) };
    }

    /// Space over `el` opens it in Quick Look.
    pub fn hover(el: Stateful<Div>, m: Media) -> Stateful<Div> {
        el.on_hover(move |on, _, _| {
            HOVERED.with_borrow_mut(|h| {
                if *on {
                    *h = Some(m.clone());
                } else if h.as_ref() == Some(&m) {
                    *h = None;
                }
            })
        })
    }

    /// The picture that follows the pointer while it's dragged.
    struct Dragged(u64);
    impl Render for Dragged {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let image = images::get(images::ImageKey::new(self.0, 96., 96., window.scale_factor()), cx);
            div().size(gpui_kit::px(96.)).rounded(gpui_kit::px(10.)).overflow_hidden().opacity(0.85).children(image.map(|i| img(gpui_kit::ImageSource::Render(i)).size_full().object_fit(gpui_kit::ObjectFit::Cover)))
        }
    }

    /// A photo: Quick Look, and dragging it out of the window hands over the file.
    pub fn media(el: Stateful<Div>, m: Media) -> Stateful<Div> {
        if images::original(m.seed).is_none() {
            return el;
        }
        thread_local! {
            /// The dragged photo's file, fetched from the moment the drag starts.
            static COMING: RefCell<Option<mpsc::Receiver<Option<PathBuf>>>> = const { RefCell::new(None) };
        }
        let seed = m.seed;
        hover(el, m.clone())
            .on_drag(m, move |m, _, _, cx| {
                let (tx, rx) = mpsc::channel();
                let m = m.clone();
                std::thread::spawn(move || tx.send(file(&m)));
                COMING.set(Some(rx));
                cx.new(|_| Dragged(seed))
            })
            .external_drag_payload(|_: &Media, _, _| {
                let path = COMING.take()?.recv_timeout(Duration::from_secs(2)).ok()??;
                Some(ExternalDragPayload::Files(FileDragPaths::new([(path, false)])))
            })
    }

    /// Open what's under the pointer in Quick Look. False if that's nothing.
    pub fn quick_look(cx: &mut App) -> bool {
        let Some(m) = HOVERED.with_borrow(Clone::clone) else { return false };
        with_file(cx, m, |p| net::native::quick_look(&p));
        true
    }

    pub fn haptic() {
        net::native::haptic();
    }

    // ---------- swipes ----------

    #[derive(Clone, Copy, Default)]
    struct Swipe {
        /// Fingers are on the trackpad (what comes after is only momentum).
        down: bool,
        x: f32,
        y: f32,
        done: bool,
        /// Something that scrolls sideways itself saw this event first.
        held: bool,
    }
    thread_local!(static SWIPE: Cell<Swipe> = const { Cell::new(Swipe { down: false, x: 0., y: 0., done: false, held: false }) });

    /// Two fingers sideways: back (`false`) or forward (`true`), once per swipe.
    pub fn swipe(e: &ScrollEvent, window: &Window) -> Option<bool> {
        if !e.delta.precise() {
            return None;
        }
        let mut s = SWIPE.get();
        match e.touch_phase {
            TouchPhase::Started => s = Swipe { down: true, held: s.held, ..Default::default() },
            TouchPhase::Ended | TouchPhase::Cancelled => s.down = false,
            _ => {}
        }
        s.done |= std::mem::take(&mut s.held);
        let d = e.delta.pixel_delta(window.line_height());
        s.x += d.x.as_f32();
        s.y += d.y.as_f32();
        let go = s.down && !s.done && s.x.abs() > 90. && s.x.abs() > s.y.abs() * 2.5;
        s.done |= go;
        SWIPE.set(s);
        go.then_some(s.x < 0.)
    }

    /// Something that scrolls sideways itself took this swipe.
    pub fn hold_swipe() {
        SWIPE.set(Swipe { held: true, ..SWIPE.get() });
    }

    // ---------- Spotlight ----------

    /// Tell Spotlight who you have chats with (people only, no groups, no messages).
    pub fn spotlight(threads: &[mock::Thread], cx: &mut App) {
        if crate::demo::on() {
            return;
        }
        let people: Vec<(u64, String, String, u64)> = threads
            .iter()
            .filter(|t| t.members.len() == 1)
            .map(|t| {
                let u = crate::data::user(cx, t.user).clone();
                (t.id, crate::classic::messages::thread_name(cx, t), u.username.to_string(), u.avatar_seed)
            })
            .collect();
        thread_local!(static LAST: RefCell<Vec<(u64, String, String)>> = const { RefCell::new(Vec::new()) });
        let mut now: Vec<_> = people.iter().map(|(id, n, u, _)| (*id, n.clone(), u.clone())).collect();
        now.sort();
        if people.is_empty() || LAST.replace(now.clone()) == now {
            return;
        }
        cx.background_executor()
            .spawn(async move {
                let rows: Vec<Value> = people
                    .into_iter()
                    .map(|(id, name, username, face)| json!({ "id": id.to_string(), "name": name, "username": username, "file": images::avatar_file(face).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() }))
                    .collect();
                net::native::spotlight(&rows.into());
            })
            .detach();
    }

    // ---------- glass ----------

    #[derive(Default)]
    struct Scene {
        bars: Vec<Value>,
        dock: Option<Value>,
        palette: Option<Value>,
        /// What macOS was last told.
        told: String,
    }
    thread_local!(static SCENE: RefCell<Scene> = RefCell::default());

    pub fn glass_on() -> bool {
        ui::ink::theme::hosting() && ui::ink::theme::spec().effect == ui::ink::theme::Effect::Liquid
    }

    /// A new frame: forget where the glass was.
    pub fn begin() {
        SCENE.with_borrow_mut(|s| {
            s.bars.clear();
            s.dock = None;
            s.palette = None;
        });
    }

    fn rect(b: Bounds<Pixels>) -> [f32; 4] {
        // Whole pixels, so a spring settling by fractions doesn't move glass around.
        [b.origin.x, b.origin.y, b.size.width, b.size.height].map(|v| (v.as_f32() * 2.).round() / 2.)
    }

    fn accent() -> u32 {
        let c = gpui_kit::Rgba::from(ui::ink::ink().accent);
        [c.r, c.g, c.b].iter().fold(0u32, |a, v| a << 8 | (v * 255.).round() as u32)
    }

    /// Our own icon, handed to macOS the first time it's needed.
    fn send_icon(name: &'static str) {
        thread_local!(static SENT: RefCell<std::collections::HashSet<&'static str>> = RefCell::default());
        if SENT.with_borrow_mut(|s| s.insert(name))
            && let Ok(Some(svg)) = gpui_kit::AssetSource::load(&ui::assets::LumenAssets, &ui::assets::icon_path(name))
        {
            net::native::icon(name, &String::from_utf8_lossy(&svg));
        }
    }

    /// Buttons on a piece of glass that fills its parent and floats over the page: macOS draws it,
    /// and what scrolls under it bends and shines through.
    pub fn bar(id: &'static str, r: f32, items: Vec<BarItem>) -> gpui_kit::AnyElement {
        let accent = accent();
        canvas(
            move |b, _, _| {
                let z = ui::zoom::zoom();
                let [x, y, w, h] = rect(b);
                let items: Vec<Value> = items
                    .iter()
                    .map(|i| {
                        send_icon(i.icon);
                        json!({
                            "icon": i.icon, "x": i.x * z, "y": i.y * z, "w": i.w * z, "h": i.h * z, "size": i.size * z,
                            "on": i.on, "dim": i.dim, "dot": i.dot, "badge": i.badge, "tip": i.tip, "text": i.text, "keys": i.keys,
                        })
                    })
                    .collect();
                SCENE.with_borrow_mut(|s| s.bars.push(json!({ "id": id, "x": x, "y": y, "w": w, "h": h, "r": (r * z).min(h / 2.), "zoom": z, "accent": accent, "items": items })));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// The search window, drawn by macOS on glass, filling its parent.
    pub fn palette(rows: Vec<PaletteRow>, p: Palette, cx: &mut App) -> gpui_kit::AnyElement {
        send_icon("search");
        let rows: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                if !r.icon.is_empty() {
                    send_icon(r.icon);
                }
                json!({ "title": r.title, "hint": r.hint, "icon": r.icon, "face": r.face.map(|s| face(s, cx)).unwrap_or_default(), "initials": r.initials, "removable": r.removable })
            })
            .collect();
        let accent = accent();
        canvas(
            move |b, _, _| {
                let [x, y, w, h] = rect(b);
                SCENE.with_borrow_mut(|s| {
                    s.palette = Some(json!({
                        "x": x, "y": y, "w": w, "h": h, "zoom": ui::zoom::zoom(), "opening": p.opening, "accent": accent, "selected": p.selected, "reveal": p.reveal,
                        "empty": p.empty, "placeholder": p.placeholder, "enter": p.enter, "rows": rows,
                    }))
                });
            },
            |_, _, _, _| {},
        )
        .size_full()
        .into_any_element()
    }

    /// The floating Messages button, drawn by macOS over the page: it's glass and posts pass under it.
    pub fn dock(unread: u32, faces: Vec<(String, String, u64)>, cx: &mut App) -> gpui_kit::AnyElement {
        let faces: Vec<Value> = faces.into_iter().map(|(name, initials, seed)| json!({ "name": name, "initials": initials, "file": face(seed, cx) })).collect();
        let accent = accent();
        canvas(
            move |b, _, _| {
                let [x, y, w, h] = rect(b);
                SCENE.with_borrow_mut(|s| s.dock = Some(json!({ "x": x, "y": y, "w": w, "h": h, "zoom": ui::zoom::zoom(), "unread": unread, "accent": accent, "faces": faces })));
            },
            |_, _, _, _| {},
        )
        .size_full()
        .into_any_element()
    }

    /// A profile picture's file, once it's there.
    fn face(seed: u64, cx: &mut App) -> String {
        thread_local!(static FACES: RefCell<std::collections::HashMap<u64, Option<String>>> = RefCell::default());
        if let Some(f) = FACES.with_borrow(|f| f.get(&seed).cloned()) {
            return f.unwrap_or_default();
        }
        FACES.with_borrow_mut(|f| f.insert(seed, None));
        cx.spawn(async move |cx| {
            let path = cx.background_executor().spawn(async move { images::avatar_file(seed) }).await;
            if let Some(p) = path {
                FACES.with_borrow_mut(|f| f.insert(seed, Some(p.to_string_lossy().into_owned())));
                let _ = cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();
        String::new()
    }

    /// Last in the tree: tells macOS where the glass goes, if that changed.
    pub fn flush() -> Option<gpui_kit::AnyElement> {
        // After the search window, which is deferred itself.
        Some(gpui_kit::deferred(canvas(|_, _, _| tell(), |_, _, _, _| {}).absolute().size_0()).with_priority(9).into_any_element())
    }

    fn tell() {
        SCENE.with_borrow_mut(|s| {
            let now = json!({ "panes": [], "bars": s.bars, "dock": s.dock, "palette": s.palette });
            let text = now.to_string();
            if s.told != text {
                s.told = text;
                net::native::glass(&now);
            }
        });
    }

    /// No glass at all (the classic interface).
    pub fn clear() {
        begin();
        tell();
    }

    /// Clicks on the glass, for as long as the app runs: which piece (the Messages button is
    /// "dock"), and which button on it.
    pub fn clicks(cx: &mut App, f: impl Fn(&str, Option<usize>, &mut App) + 'static) {
        type Mail = (Vec<(String, Option<usize>)>, Option<Waker>);
        static MAIL: Mutex<Mail> = Mutex::new((Vec::new(), None));
        fn put(bar: String, hit: Option<usize>) {
            let mut m = MAIL.lock().unwrap();
            m.0.push((bar, hit));
            if let Some(w) = m.1.take() {
                w.wake();
            }
        }
        net::native::on_dock(|hit| put("dock".into(), hit));
        net::native::on_bar(|bar, item| put(bar, Some(item)));
        // The search window's own words travel as the name.
        net::native::on_palette(|event| put(format!("palette:{event}"), None));
        cx.spawn(async move |cx| loop {
            let hits = std::future::poll_fn(|c| {
                let mut m = MAIL.lock().unwrap();
                if m.0.is_empty() {
                    m.1 = Some(c.waker().clone());
                    Poll::Pending
                } else {
                    Poll::Ready(std::mem::take(&mut m.0))
                }
            })
            .await;
            for (bar, hit) in hits {
                let _ = cx.update(|cx| f(&bar, hit, cx));
            }
        })
        .detach();
    }
}

pub use imp::*;
