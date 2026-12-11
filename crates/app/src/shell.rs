//! Window chrome: custom title bar, Instagram-style hover-expanding nav, side panels, screen switching, overlays.

use ui::px;
use gpui_kit::{
    AnyElement, AppContext as _, BoxShadow, Context, DebugFrameOverlayMode, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Transformation, Window, WindowControlArea, actions, div, prelude::FluentBuilder, size,
};
use motion::{Animated, Spring};
use ui::{Pressable, Theme, Type, TypeExt, icon, radius, theme};

use crate::{
    feed::FeedView,
    messages::MessagesView,
    overlays::{Palette, PaletteEvent, StoryViewer, Toasts},
    panels::{PANEL_W, SearchEvent, SearchPanel},
    widgets::user_avatar,
};

actions!(lumen, [TogglePalette, ToggleSlowMotion, ToggleFrameOverlay, ToggleTheme, Dismiss, OpenSearch, OpenNotifications, ShowShortcuts, ZoomIn, ZoomOut, ZoomReset]);

/// Window chrome sizes other views lay out around.
pub const TITLE_H: f32 = 40.;
pub const SIDEBAR_W: f32 = 72.;
const SIDEBAR_WIDE: f32 = 238.;
const NAV_ITEM: f32 = 48.;
/// Mock unread counts for the nav and the Messages pill.
const UNREAD_THREADS: u32 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Home,
    Messages,
    Profile,
    Settings,
    Reels,
    Explore,
    /// A hashtag's or place's posts (`App::collection`).
    Collection,
    /// Screens Lumen doesn't have yet (Reels, Create, More-menu entries).
    Soon(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Search,
    Notifications,
}

#[derive(Clone, Copy)]
enum Nav {
    Go(Section),
    Panel(Panel),
    More,
}

/// (target, icon, active icon, label). An empty icon is the profile avatar.
type NavItem = (Nav, &'static str, &'static str, &'static str);
const NAV: [NavItem; 8] = [
    (Nav::Go(Section::Home), "house", "house-fill", "Home"),
    (Nav::Go(Section::Explore), "grid-3x3", "grid-3x3-fill", "Explore"),
    (Nav::Go(Section::Reels), "clapperboard", "clapperboard-fill", "Reels"),
    (Nav::Go(Section::Messages), "send", "send-fill", "Messages"),
    (Nav::Panel(Panel::Search), "search", "search-bold", "Search"),
    (Nav::Panel(Panel::Notifications), "heart", "heart-fill", "Notifications"),
    (Nav::Go(Section::Soon("Create")), "square-plus", "square-plus-fill", "Create"),
    (Nav::Go(Section::Profile), "", "", "Profile"),
];
const MORE: NavItem = (Nav::More, "menu", "menu-bold", "More");

/// Red count pill (Messages nav item and pill).
fn count_badge(n: u32, t: &Theme) -> gpui_kit::Div {
    div()
        .absolute()
        .top(px(-6.))
        .right(px(-8.))
        .h(px(18.))
        .min_w(px(18.))
        .px(px(5.))
        .rounded(radius::FULL)
        .bg(t.heart)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(t.on_accent)
        .child(n.to_string())
}

/// App-wide navigation for views that don't own the shell: profile links, highlights → stories.
pub struct Navigator {
    app: gpui_kit::WeakEntity<AppView>,
    window: gpui_kit::AnyWindowHandle,
}
impl gpui_kit::Global for Navigator {}

/// Open `user`'s profile (0 = you) from anywhere; closes any open panel or story.
pub fn open_profile(cx: &mut gpui_kit::App, user: u64) {
    let Some((app, window)) = cx.try_global::<Navigator>().map(|n| (n.app.clone(), n.window)) else { return };
    // Deferred: called from a click inside this window, which can't be re-entered until the handler returns.
    cx.defer(move |cx| { let _ = window.update(cx, |_, window, cx| {
        let _ = app.update(cx, |a, cx| a.show_profile(user, window, cx));
    }); });
}

/// Open a hashtag's or place's posts from anywhere (search results).
pub fn open_collection(cx: &mut gpui_kit::App, key: crate::data::CollectionKey) {
    let Some((app, window)) = cx.try_global::<Navigator>().map(|n| (n.app.clone(), n.window)) else { return };
    cx.defer(move |cx| { let _ = window.update(cx, |_, window, cx| {
        let _ = app.update(cx, |a, cx| a.show_collection(key, window, cx));
    }); });
}

/// Open a conversation by thread id from anywhere (profile "Message" button).
pub fn open_thread(cx: &mut gpui_kit::App, thread: u64) {
    let Some((app, window)) = cx.try_global::<Navigator>().map(|n| (n.app.clone(), n.window)) else { return };
    // Deferred: called from a click inside this window, which can't be re-entered until the handler returns.
    cx.defer(move |cx| { let _ = window.update(cx, |_, window, cx| {
        let _ = app.update(cx, |a, cx| {
            a.set_panel(None, window, cx);
            a.open_thread(thread, window, cx);
        });
    }); });
}

/// Restore and focus Lumen's window (from a Windows notification click).
pub fn bring_to_front(cx: &mut gpui_kit::App) {
    let Some(window) = cx.try_global::<Navigator>().map(|n| n.window) else { return };
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, _| window.activate_window());
    });
}

/// Show a toast from anywhere. `kind`: 0 success, 1 saved, 2 info, 3 error.
pub fn toast(cx: &mut gpui_kit::App, title: impl Into<SharedString>, body: impl Into<SharedString>, kind: usize) {
    let Some(app) = cx.try_global::<Navigator>().map(|n| n.app.clone()) else { return };
    let (title, body) = (title.into(), body.into());
    cx.defer(move |cx| {
        let _ = app.update(cx, |a, cx| a.toasts.update(cx, |t, cx| t.push(title, body, kind, cx)));
    });
}

/// Open a post on its own (comments dialog) from anywhere.
pub fn open_post(cx: &mut gpui_kit::App, post: mock::Post) {
    let Some((app, window)) = cx.try_global::<Navigator>().map(|n| (n.app.clone(), n.window)) else { return };
    // Deferred: called from a click inside this window, which can't be re-entered until the handler returns.
    cx.defer(move |cx| { let _ = window.update(cx, |_, window, cx| {
        let _ = app.update(cx, |a, cx| {
            a.post_view = Some(cx.new(|cx| crate::post_view::PostView::new(post, window, cx)));
            cx.notify();
        });
    }); });
}

/// Open the story viewer from anywhere (highlights, profile rings).
/// A full-window overlay (story or media viewer) finished closing: the shell drops it on its
/// next render, so notify it (deferred: we're called from inside that overlay's render).
pub fn overlay_done(cx: &mut gpui_kit::App) {
    let Some(app) = cx.try_global::<Navigator>().map(|n| n.app.clone()) else { return };
    cx.defer(move |cx| {
        let _ = app.update(cx, |_, cx| cx.notify());
    });
}

/// The "Switch accounts" dialog.
pub fn open_accounts(cx: &mut gpui_kit::App) {
    let Some(app) = cx.try_global::<Navigator>().map(|n| n.app.clone()) else { return };
    cx.defer(move |cx| {
        let _ = app.update(cx, |a, cx| {
            a.accounts_open = true;
            cx.notify();
        });
    });
}

/// The "Edit profile" dialog.
pub fn open_edit_profile(cx: &mut gpui_kit::App) {
    let Some((app, window)) = cx.try_global::<Navigator>().map(|n| (n.app.clone(), n.window)) else { return };
    cx.defer(move |cx| { let _ = window.update(cx, |_, window, cx| {
        let _ = app.update(cx, |a, cx| {
            a.edit_profile = Some(cx.new(|cx| crate::edit_profile::EditProfile::new(window, cx)));
            cx.notify();
        });
    }); });
}

/// Open a photo or video full size, story-style.
pub fn open_media(cx: &mut gpui_kit::App, open: crate::media_view::MediaOpen) {
    let Some((app, window)) = cx.try_global::<Navigator>().map(|n| (n.app.clone(), n.window)) else { return };
    cx.defer(move |cx| { let _ = window.update(cx, |_, window, cx| {
        let _ = app.update(cx, |a, cx| {
            a.media_view = Some(cx.new(|cx| crate::media_view::MediaViewer::new(open, window, cx)));
            cx.notify();
        });
    }); });
}

pub fn open_story(cx: &mut gpui_kit::App, ev: crate::feed::OpenStory) {
    let Some((app, window)) = cx.try_global::<Navigator>().map(|n| (n.app.clone(), n.window)) else { return };
    // Deferred: called from a click inside this window, which can't be re-entered until the handler returns.
    cx.defer(move |cx| { let _ = window.update(cx, |_, window, cx| {
        let _ = app.update(cx, |a, cx| {
            a.story = Some(cx.new(|cx| StoryViewer::new(ev, window, cx)));
            cx.notify();
        });
    }); });
}

pub struct AppView {
    section: Section,
    /// Whose profile `Section::Profile` shows (0 = you).
    profile_user: u64,
    /// What `Section::Collection` shows; posts `None` while loading.
    collection: Option<(crate::data::CollectionKey, Option<Vec<mock::Post>>)>,
    /// A post opened on its own (comments dialog), drawn over everything but the palette.
    post_view: Option<Entity<crate::post_view::PostView>>,
    /// Appearance progress of the current screen (0 → 1) for the switch crossfade.
    appear: Animated<f32>,
    /// Nav hover-expand progress (0 = 72 px icons, 1 = 238 px with labels).
    expand: Animated<f32>,
    nav_hover: bool,
    panel: Option<Panel>,
    /// Last opened panel, still drawn while it slides out.
    panel_shown: Panel,
    panel_p: Animated<f32>,
    more_open: bool,
    more_p: Animated<f32>,
    search: Entity<SearchPanel>,
    messages: Entity<MessagesView>,
    feed: Entity<FeedView>,
    reels: Entity<crate::reels::ReelsView>,
    explore: Entity<crate::reels::ExploreView>,
    palette: Option<Entity<Palette>>,
    /// The palette is open (false while it animates out).
    palette_open: bool,
    story: Option<Entity<StoryViewer>>,
    /// Full-size photo / video viewer.
    media_view: Option<Entity<crate::media_view::MediaViewer>>,
    edit_profile: Option<Entity<crate::edit_profile::EditProfile>>,
    /// "Switch accounts" dialog.
    accounts_open: bool,
    /// Likes / follows / comments: polled in the background, Windows notifications when away.
    _activity: Option<gpui_kit::Task<()>>,
    toasts: Entity<Toasts>,
    focus: FocusHandle,
    slow_motion: bool,
    /// The Notifications panel was opened this run (its dot clears).
    notif_seen: bool,
    /// Collapsed-nav tooltip: hovered item, item whose tooltip shows, its fade, and the 850 ms delay.
    tip_hover: Option<usize>,
    tip_shown: Option<usize>,
    tip_p: Animated<f32>,
    _tip_task: Option<gpui_kit::Task<()>>,
    /// Keyboard shortcuts dialog (Shift+? / F1).
    shortcuts: bool,
    shortcuts_p: Animated<f32>,
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let messages = cx.new(|cx| MessagesView::new(window, cx));
        let feed = cx.new(|cx| FeedView::new(window, cx));
        let toasts = cx.new(|_| Toasts::default());
        let search = cx.new(|cx| SearchPanel::new(window, cx));
        cx.subscribe_in(&feed, window, |this, _, ev: &crate::feed::OpenStory, window, cx| {
            this.story = Some(cx.new(|cx| StoryViewer::new(ev.clone(), window, cx)));
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&search, window, |this, _, ev: &SearchEvent, window, cx| {
            this.set_panel(None, window, cx);
            match ev {
                SearchEvent::OpenProfile(user) => this.show_profile(*user, window, cx),
                SearchEvent::Close => {}
            }
        })
        .detach();
        // Windows' "Animation effects" is read once at init; re-read whenever the window regains focus.
        cx.observe_window_activation(window, |this, window, cx| {
            let active = window.is_window_active();
            if active {
                gpui_kit::base::apply_system_reduce_motion(cx);
                motion::set_reduced_motion(cx.reduce_motion());
            }
            // Live DMs: full-speed polling while focused; otherwise new messages go to Windows notifications.
            this.messages.update(cx, |m, _| m.set_focused(active));
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let app = cx.entity().downgrade();
        cx.set_global(Navigator { app, window: window.window_handle() });
        Self {
            section: Section::Home,
            media_view: None,
            edit_profile: None,
            accounts_open: false,
            _activity: None,
            profile_user: 0,
            collection: None,
            post_view: None,
            appear: Animated::fade(1.0, Spring::SMOOTH),
            expand: Animated::new(0.0, Spring::SNAPPY),
            nav_hover: false,
            panel: None,
            panel_shown: Panel::Search,
            panel_p: Animated::new(0.0, Spring::SNAPPY),
            more_open: false,
            more_p: Animated::fade(0.0, Spring::SNAPPY),
            search,
            messages,
            feed,
            reels: cx.new(crate::reels::ReelsView::new),
            explore: cx.new(|_| crate::reels::ExploreView::new()),
            palette: None,
            palette_open: false,
            story: None,
            toasts,
            focus,
            slow_motion: false,
            notif_seen: false,
            tip_hover: None,
            tip_shown: None,
            tip_p: Animated::fade(0.0, Spring::SNAPPY),
            _tip_task: None,
            shortcuts: false,
            shortcuts_p: Animated::fade(0.0, Spring::SNAPPY),
        }
    }

    pub fn select(&mut self, section: Section, cx: &mut Context<Self>) {
        if section == self.section {
            return;
        }
        self.section = section;
        // Leaving a page stops what it was playing.
        crate::media::stop(cx);
        self.messages.update(cx, |m, cx| m.set_visible(section == Section::Messages, cx));
        self.appear.snap(0.0);
        self.appear.animate_to(1.0);
        cx.notify();
    }

    pub fn show_collection(&mut self, key: crate::data::CollectionKey, window: &mut Window, cx: &mut Context<Self>) {
        self.set_panel(None, window, cx);
        self.collection = Some((key.clone(), None));
        self.appear.snap(0.0);
        self.appear.animate_to(1.0);
        self.select(Section::Collection, cx);
        let data = cx.global::<crate::data::Data>().0.clone();
        cx.spawn(async move |this, cx| {
            let k = key.clone();
            let posts = cx.background_spawn(async move { data.collection(&k) }).await;
            this.update(cx, |a, cx| {
                crate::data::refresh_users(cx);
                if let Some((shown, slot)) = a.collection.as_mut().filter(|(shown, _)| *shown == key) {
                    let _ = shown;
                    *slot = Some(posts);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn collection_screen(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let Some((key, posts)) = self.collection.clone() else { return div().into_any_element() };
        let grid_w = (window.viewport_size().width.as_f32() / ui::zoom::zoom() - SIDEBAR_W - 40.).clamp(300., 935.);
        let tile_w = ((grid_w - 2.) / 3.).floor();
        let tile_h = (tile_w * 4. / 3.).floor();
        let body = match &posts {
            None => div().py(px(48.)).type_style(Type::Callout).text_color(t.text_secondary).child("Loading…").into_any_element(),
            Some(p) if p.is_empty() => div().py(px(48.)).type_style(Type::Callout).text_color(t.text_secondary).child("No posts to show.").into_any_element(),
            Some(p) => crate::profile::post_grid("collection", p, tile_w, tile_h, window, cx),
        };
        div()
            .id("collection")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .w(px(grid_w))
                    .pt(px(36.))
                    .pb(px(24.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().type_style(Type::Title1).font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(key.title()))
                    .when_some(posts.as_ref().filter(|p| !p.is_empty()), |d, p| d.child(div().type_style(Type::Callout).text_color(t.text_secondary).child(format!("Top {} posts", p.len())))),
            )
            .child(body)
            .into_any_element()
    }

    /// Check activity every minute; anything new while Lumen isn't in front becomes a Windows
    /// notification.
    fn start_activity_watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = window.window_handle();
        let toasts = net::toast::Toasts::start(|_| {});
        let data = cx.global::<crate::data::Data>().0.clone();
        self._activity = Some(cx.spawn(async move |this, cx| {
            let mut seen: Option<std::collections::HashSet<(u64, String, i64)>> = None;
            loop {
                let d = data.clone();
                let items = cx.background_spawn(async move { d.activity() }).await;
                let keys: std::collections::HashSet<(u64, String, i64)> = items.iter().map(|a| (a.user, a.text.clone(), a.at)).collect();
                // The first check only learns what's already there.
                if let Some(old) = &seen {
                    let fresh: Vec<_> = items.iter().filter(|a| !old.contains(&(a.user, a.text.clone(), a.at))).cloned().collect();
                    let away = handle.update(cx, |_, window, _| !window.is_window_active()).unwrap_or(true);
                    if !fresh.is_empty() {
                        cx.update(|cx| {
                            crate::data::refresh_users(cx);
                            if away {
                                for a in fresh.iter().take(3) {
                                    let name = crate::data::user(cx, a.user).username.to_string();
                                    let line = if a.text.starts_with(&name) { a.text.clone() } else { format!("{name} {}", a.text) };
                                    toasts.show_plain("activity", "Instagram", &line);
                                }
                            }
                        });
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }
                }
                seen = Some(keys);
                cx.background_executor().timer(std::time::Duration::from_secs(60)).await;
            }
        }));
    }

    /// Your accounts; picking one (or "Add account") restarts Lumen signed in as it.
    fn accounts_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.accounts_open {
            return None;
        }
        let t = theme(cx).clone();
        let a = crate::widgets::enter("accounts-in", Spring::SMOOTH, window, cx);
        let current = crate::settings::account();
        let me = crate::data::user(cx, 0).clone();
        let switch = |id: String| {
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut gpui_kit::App| match crate::settings::switch_to(&id) {
                Ok(()) => cx.quit(),
                Err(e) => toast(cx, "Couldn't switch accounts", e.to_string(), 3),
            }
        };
        let rows: Vec<AnyElement> = crate::settings::accounts()
            .into_iter()
            .map(|(id, username)| {
                let here = id == current;
                let name = if here { me.username.to_string() } else if username.is_empty() { "Account".to_owned() } else { username.clone() };
                let row = ui::Pressable::new(gpui_kit::ElementId::Name(format!("acct-{id}").into()))
                    .radius(radius::LG)
                    .h(px(56.))
                    .px_3()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(if here { user_avatar(&me, 40., window, cx).into_any_element() } else { div().size(px(40.)).rounded(radius::FULL).bg(t.surface3).flex().items_center().justify_center().type_style(Type::BodyStrong).text_color(t.text).child(name.chars().next().unwrap_or('?').to_uppercase().to_string()).into_any_element() })
                    .child(div().flex_1().type_style(Type::BodyStrong).text_color(t.text).child(name))
                    .when(here, |d| d.child(icon("circle-check", 20., t.accent)));
                if here { row.into_any_element() } else { row.on_click(switch(id)).into_any_element() }
            })
            .collect();
        let new_id = format!("a{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
        Some(
            div()
                .id("accounts")
                .absolute()
                .inset_0()
                .occlude()
                .bg(gpui_kit::hsla(0., 0., 0., 0.6 * a))
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.accounts_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("accounts-card")
                        .relative()
                        .top(px((1. - a) * 16.))
                        .opacity(a)
                        .w(px(400.))
                        .p_4()
                        .rounded(radius::XL)
                        .bg(t.surface2)
                        .shadow(t.e3())
                        .flex()
                        .flex_col()
                        .gap_1()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(div().pb_2().flex().justify_center().type_style(Type::Headline).text_color(t.text).child("Switch accounts"))
                        .children(rows)
                        .child(div().my_2().h(px(1.)).bg(t.border_subtle))
                        .child(
                            ui::Pressable::new("acct-add")
                                .radius(radius::LG)
                                .h(px(48.))
                                .px_3()
                                .flex()
                                .items_center()
                                .on_click(switch(new_id))
                                .child(div().type_style(Type::BodyStrong).text_color(t.accent).child("Add account")),
                        ),
                )
                .into_any_element(),
        )
    }

    pub fn show_profile(&mut self, user: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.set_panel(None, window, cx);
        if let Some(story) = &self.story {
            story.update(cx, |s, cx| s.close(cx));
        }
        if self.section == Section::Profile && self.profile_user != user {
            // Same screen, different person: replay the entrance.
            self.appear.snap(0.0);
            self.appear.animate_to(1.0);
        }
        self.profile_user = user;
        self.select(Section::Profile, cx);
        cx.notify();
    }

    /// Ctrl + / Ctrl - / Ctrl 0: every `ui::px` size and the rem size scale; lists that cached
    /// row heights measure again.
    fn set_zoom(&mut self, z: f32, window: &mut Window, cx: &mut Context<Self>) {
        if (z - ui::zoom::zoom()).abs() < 0.001 {
            return;
        }
        ui::zoom::set_zoom(z);
        crate::settings::save_zoom(ui::zoom::zoom());
        window.set_rem_size(gpui_kit::px(16. * ui::zoom::zoom()));
        self.feed.update(cx, |f, _| f.on_zoom());
        self.messages.update(cx, |m, _| m.on_zoom());
        toast(cx, format!("Zoom {:.0}%", ui::zoom::zoom() * 100.), "Ctrl + / Ctrl - · Ctrl 0 resets", 2);
        window.refresh();
        cx.notify();
    }

    pub fn open_thread(&mut self, thread: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Section::Messages, cx);
        self.messages.update(cx, |m, cx| m.open_thread(thread, window, cx));
    }

    /// Start the palette's exit animation; `render` drops it once `is_closed`. False if none was open.
    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.palette_open {
            return false;
        }
        self.palette_open = false;
        if let Some(p) = &self.palette {
            p.update(cx, |p, cx| p.close(cx));
        }
        window.focus(&self.focus, cx);
        true
    }

    fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close_palette(window, cx) {
            let palette = cx.new(|cx| Palette::new(window, cx));
            cx.subscribe_in(&palette, window, |this, _, ev: &PaletteEvent, window, cx| {
                this.close_palette(window, cx);
                match ev {
                    PaletteEvent::OpenThread(id) => this.open_thread(*id, window, cx),
                    PaletteEvent::Dismiss => {}
                }
                cx.notify();
            })
            .detach();
            self.palette = Some(palette);
            self.palette_open = true;
        }
        cx.notify();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcuts {
            self.shortcuts = false;
        } else if self.close_palette(window, cx) {
        } else if let Some(m) = self.media_view.as_ref().filter(|m| !m.read(cx).is_closed()) {
            m.update(cx, |m, cx| m.close(cx));
            window.focus(&self.focus, cx);
        } else if let Some(post) = self.post_view.as_ref().filter(|p| !p.read(cx).is_closed()) {
            post.update(cx, |p, cx| p.close(cx));
            window.focus(&self.focus, cx);
        } else if let Some(story) = &self.story {
            story.update(cx, |s, cx| s.close(cx));
        } else if self.more_open {
            self.more_open = false;
        } else if self.panel.is_some() {
            self.set_panel(None, window, cx);
        }
        cx.notify();
    }

    /// Open/close a side panel; Search takes keyboard focus, everything else returns it to the root.
    fn set_panel(&mut self, panel: Option<Panel>, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = panel;
        self.more_open = false;
        if let Some(p) = panel {
            self.panel_shown = p;
        }
        if panel == Some(Panel::Notifications) {
            self.notif_seen = true;
        }
        if panel == Some(Panel::Search) {
            self.search.update(cx, |s, cx| s.focus(window, cx));
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn nav_click(&mut self, nav: Nav, window: &mut Window, cx: &mut Context<Self>) {
        match nav {
            Nav::Go(Section::Profile) => self.show_profile(0, window, cx),
            Nav::Go(s) => {
                self.set_panel(None, window, cx);
                self.select(s, cx);
            }
            Nav::Panel(p) => self.set_panel((self.panel != Some(p)).then_some(p), window, cx),
            Nav::More => {
                self.more_open = !self.more_open;
                cx.notify();
            }
        }
    }

    /// Collapsed-nav tooltip: appears 850 ms into a hover (moves at once between items once shown).
    fn nav_tip(&mut self, ix: usize, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.tip_hover = Some(ix);
            if self.tip_shown.is_some() && self.tip_p.target() > 0.0 {
                self.tip_shown = Some(ix);
                return cx.notify();
            }
            self._tip_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(850)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.tip_hover == Some(ix) && this.expand.value() < 0.01 {
                        this.tip_shown = Some(ix);
                        this.tip_p.animate_to(1.0);
                        cx.notify();
                    }
                });
            }));
        } else if self.tip_hover == Some(ix) {
            self.tip_hover = None;
            self._tip_task = None;
            self.tip_p.animate_to(0.0);
            cx.notify();
        }
    }

    fn nav_tooltip(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ix = self.tip_shown?;
        let p = self.tip_p.value();
        if p < 0.01 || self.expand.value() > 0.01 {
            return None;
        }
        let t = theme(cx).clone();
        let vh = window.viewport_size().height.as_f32();
        // Mirrors `sidebar`'s layout: padding 24, the mark (48 + 8), then items with a 2×margin gap.
        let gap = 2. * if vh >= 900. { 8. } else if vh >= 600. { 4. } else { 2. };
        let top = if ix >= NAV.len() { vh - TITLE_H - 24. - NAV_ITEM } else { 24. + NAV_ITEM + 8. + gap + ix as f32 * (NAV_ITEM + gap) };
        let label = NAV.get(ix).unwrap_or(&MORE).3;
        Some(
            div()
                .absolute()
                .top(px(TITLE_H + top + 10.))
                .left(px(SIDEBAR_W + 2. + 6. * p))
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(radius::MD)
                .bg(t.surface3)
                .shadow(t.e2())
                .opacity(p)
                .type_style(Type::Callout)
                .text_color(t.text)
                .child(label)
                .into_any_element(),
        )
    }

    /// Keyboard shortcuts dialog: the bindings registered in main.rs.
    fn shortcuts_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.shortcuts_p.value();
        if p < 0.01 {
            return None;
        }
        let t = theme(cx).clone();
        const KEYS: [(&str, &str); 10] = [
            ("Ctrl+K", "Search people and conversations"),
            ("/", "Search"),
            ("N", "Notifications"),
            ("Shift+? or F1", "Keyboard shortcuts"),
            ("Esc", "Close"),
            ("Enter", "Send message"),
            ("Shift+Enter", "New line in a message"),
            ("Ctrl+Shift+L", "Switch appearance"),
            ("F11", "Slow motion"),
            ("F12", "Frame-time overlay"),
        ];
        Some(
            div()
                .id("shortcuts-layer")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.shortcuts = false;
                    cx.notify();
                }))
                .child(div().absolute().inset_0().bg(t.scrim).opacity(0.5 * p))
                .child(
                    div()
                        .id("shortcuts")
                        .absolute()
                        .top(px(96. - 8. * (1. - p)))
                        .left(gpui_kit::relative(0.5))
                        .ml(px(-220.))
                        .w(px(440.))
                        .opacity(p)
                        .p(px(24.))
                        .rounded(radius::XL)
                        .bg(t.surface3)
                        .shadow(t.e3())
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(div().mb(px(6.)).type_style(Type::Title2).text_color(t.text).child("Keyboard shortcuts"))
                        .children(KEYS.iter().map(|(k, what)| {
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .child(div().flex_1().type_style(Type::Body).text_color(t.text).child(*what))
                                .child(div().px(px(8.)).py(px(2.)).rounded(radius::SM).bg(t.surface2).type_style(Type::CalloutStrong).text_color(t.text_secondary).child(*k))
                        })),
                )
                .into_any_element(),
        )
    }

    /// One 48 px nav row: hover tint, icon scale 1.05 on hover / 0.97 on press, label fading in from −16 px.
    fn nav_item(&self, ix: usize, (nav, glyph, active_glyph, label): NavItem, active: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        let e = self.expand.value();
        let id = SharedString::from(format!("nav-{label}"));
        let state = window.use_keyed_state(id.clone(), cx, |_, _| Animated::new(1.0f32, Spring::PRESS));
        let (moving, scale) = state.update(cx, |a, _| (a.tick(), a.value()));
        motion::drive(window, moving);
        let glyph_el: AnyElement = if glyph.is_empty() {
            let me = crate::data::user(cx, 0).clone();
            div()
                .size(px(24.))
                .rounded(radius::FULL)
                .flex()
                .items_center()
                .justify_center()
                .when(active, |d| d.border_2().border_color(t.text))
                .child(user_avatar(&me, if active { 18. } else { 24. }, window, cx))
                .into_any_element()
        } else {
            icon(if active { active_glyph } else { glyph }, 24., t.text).with_transformation(Transformation::scale(size(scale, scale))).into_any_element()
        };
        // Badge counts are mock-only for now.
        let live = crate::data::is_live(cx);
        let badge = match nav {
            Nav::Go(Section::Messages) => {
                let n = if live { self.messages.read(cx).unread_threads() } else { UNREAD_THREADS };
                (n > 0).then(|| count_badge(n, &t))
            }
            // 8 px dot with a 2 px ring in the nav colour.
            // Unseen activity until the panel is first opened this run.
            Nav::Panel(Panel::Notifications) if !self.notif_seen => Some(
                div().absolute().top(px(-2.)).right(px(-5.)).size(px(12.)).rounded(radius::FULL).bg(t.heart).border_2().border_color(t.bg_window),
            ),
            _ => None,
        };
        let (hover, down, up) = (state.clone(), state.clone(), state);
        div()
            .id(id)
            .h(px(NAV_ITEM))
            .w_full()
            .flex_shrink_0()
            .px(px(12.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(16.))
            .rounded(radius::MD)
            .overflow_hidden()
            .cursor_pointer()
            .hover(|s| s.bg(t.overlay_hover))
            .on_hover(cx.listener(move |this, h: &bool, _, cx| {
                hover.update(cx, |a, cx| {
                    a.animate_to(if *h { 1.05 } else { 1.0 });
                    cx.notify();
                });
                this.nav_tip(ix, *h, cx);
            }))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| down.update(cx, |a, cx| {
                a.animate_to(0.97);
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |a, cx| {
                a.animate_to(1.05);
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.nav_click(nav, window, cx)))
            .child(div().relative().size(px(24.)).flex_shrink_0().flex().items_center().justify_center().child(glyph_el).children(badge))
            .child(
                div()
                    .ml(px(-16. * (1. - e)))
                    .opacity(e)
                    .whitespace_nowrap()
                    .text_size(px(16.))
                    .font_weight(if active { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(t.text)
                    .child(label),
            )
            .into_any_element()
    }

    /// The "More" popover: settings, theme switch, and placeholders.
    fn more_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let p = self.more_p.value();
        let h = window.viewport_size().height.as_f32();
        let row = |label: &'static str, glyph: &'static str| {
            Pressable::new(SharedString::from(format!("more-{label}")))
                .radius(radius::MD)
                .h(px(48.))
                .px(px(16.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .when(!glyph.is_empty(), |d| d.child(icon(glyph, 18., t.text)))
                .child(div().type_style(Type::Body).text_color(t.text).child(label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.more_open = false;
                    match label {
                        "Settings" => this.select(Section::Settings, cx),
                        "Switch appearance" => window.dispatch_action(Box::new(ToggleTheme), cx),
                        "Switch accounts" => this.accounts_open = true,
                        // shortcut: placeholder screen instead of a "Coming soon" toast; Toasts has no custom-text push yet.
                        _ => this.select(Section::Soon(label), cx),
                    }
                    cx.notify();
                }))
        };
        div()
            .id("more-menu")
            .absolute()
            .left(px(12.))
            .bottom(px(24. + NAV_ITEM + 8. - 8. * (1. - p)))
            .max_h(px(h - TITLE_H - 32.))
            .w(px(266.))
            .opacity(p)
            .p(px(8.))
            .rounded(px(20.))
            .bg(t.surface3)
            .shadow(t.e2())
            .occlude()
            .flex()
            .flex_col()
            .child(row("Settings", "settings"))
            .child(row("Your activity", "activity"))
            .child(row("Saved", "bookmark"))
            .child(row("Switch appearance", "moon"))
            .child(row("Report a problem", "triangle-alert"))
            .child(div().my(px(8.)).mx(px(-8.)).h(px(6.)).bg(t.border_subtle))
            .child(row("Switch accounts", ""))
            .child(div().my(px(4.)).h(px(1.)).bg(t.border_subtle))
            .child(row("Log out", ""))
    }

    fn title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        let maximized = window.is_maximized();
        let caption = |id: &'static str, icon_name: &'static str, area: WindowControlArea, close: bool| {
            let hover = if close { gpui_kit::rgb(0xc42b1c).into() } else { t.overlay_hover };
            div()
                .id(id)
                .w(px(46.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.text_secondary)
                .hover(move |s| s.bg(hover).text_color(if close { gpui_kit::white() } else { t.text }))
                .window_control_area(area)
                .child(icon(icon_name, 14., t.text_secondary))
        };
        div()
            .id("title-bar")
            .h(px(TITLE_H))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .child(
                div()
                    .id("drag")
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(SIDEBAR_W + 4.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(div().type_style(Type::CalloutStrong).text_color(t.text_secondary).child(net::APP_NAME))
                    .when(self.slow_motion, |d| {
                        d.child(div().ml_3().type_style(Type::Caption).text_color(t.warning).child("0.2× motion"))
                    }),
            )
            .child(caption("min", "minus", WindowControlArea::Min, false))
            .child(caption("max", if maximized { "copy" } else { "square" }, WindowControlArea::Max, false))
            .child(caption("close", "x", WindowControlArea::Close, true))
    }

    /// Instagram's nav: items stacked from the top, More pinned to the bottom; hovering expands it
    /// over the content (it never pushes it). Collapsed while a side panel is open.
    fn sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let e = self.expand.value();
        let vh = window.viewport_size().height.as_f32();
        let margin = if vh >= 900. { 8. } else if vh >= 600. { 4. } else { 2. };
        let items: Vec<AnyElement> = NAV
            .into_iter()
            .map(|item| {
                let active = match (item.0, self.panel) {
                    (Nav::Panel(p), open) => open == Some(p),
                    (_, Some(_)) => false,
                    (Nav::Go(s), None) => s == self.section,
                    (Nav::More, None) => false,
                };
                (item, active)
            })
            .collect::<Vec<_>>()
            .into_iter()
            .enumerate()
            .map(|(i, (item, active))| self.nav_item(i, item, active, window, cx))
            .collect();
        let more = self.nav_item(NAV.len(), MORE, self.more_open, window, cx);
        div()
            .id("nav")
            .absolute()
            .top(px(TITLE_H))
            .bottom_0()
            .left_0()
            .w(px(SIDEBAR_W + (SIDEBAR_WIDE - SIDEBAR_W) * e))
            .when(e > 0.01, |d| d.bg(t.bg_window).border_r_1().border_color(t.border_subtle))
            .pt(px(24.))
            .pb(px(24.))
            .px(px(12.))
            .flex()
            .flex_col()
            .gap(px(2. * margin))
            .overflow_hidden()
            .on_hover(cx.listener(|this, h: &bool, _, cx| {
                this.nav_hover = *h;
                cx.notify();
            }))
            .child(
                div()
                    .id("nav-mark")
                    .h(px(NAV_ITEM))
                    .mb(px(8.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(16.))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.nav_click(Nav::Go(Section::Home), window, cx)))
                    .child(icon("aperture", 24., t.text).flex_shrink_0())
                    .child(div().ml(px(-16. * (1. - e))).opacity(e).type_style(Type::Title2).text_color(t.text).child(net::APP_NAME)),
            )
            .children(items)
            .child(div().flex_1())
            .child(more)
    }

    /// Instagram's floating "Messages" pill with recent faces; opens the inbox.
    fn messages_pill(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let live = crate::data::is_live(cx);
        // One face per recent conversation, like Instagram (live), or fixed mock faces.
        let people = if live { self.messages.read(cx).recent_people(3) } else { vec![3, 9, 17] };
        let unread = if live { self.messages.read(cx).unread_threads() } else { UNREAD_THREADS };
        let faces: Vec<AnyElement> = people
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                let u = crate::data::user(cx, id).clone();
                div()
                    .ml(px(if i == 0 { 0. } else { -6. }))
                    .rounded(radius::FULL)
                    .border_2()
                    .border_color(t.surface3)
                    .child(user_avatar(&u, 24., window, cx))
                    .into_any_element()
            })
            .collect();
        div().absolute().right(px(32.)).bottom(px(32.)).child(
            Pressable::new("messages-pill")
                .radius(px(44.))
                .fill(t.surface3)
                .rounded(px(44.))
                .shadow(t.e2())
                .w(px(251.))
                .h(px(56.))
                .px(px(16.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .on_click(cx.listener(|this, _, _, cx| this.select(Section::Messages, cx)))
                .child(div().relative().child(icon("send", 24., t.text)).when(unread > 0, |d| d.child(count_badge(unread, &t))))
                .child(div().flex_1().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(t.text).child("Messages"))
                .child(div().flex().flex_row().children(faces)),
        )
    }

    fn screen(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx).clone();
        match self.section {
            Section::Home => self.feed.clone().into_any_element(),
            Section::Messages => self.messages.clone().into_any_element(),
            Section::Profile => crate::profile::profile(self.profile_user, window, cx).into_any_element(),
            Section::Settings => self.settings(cx).into_any_element(),
            Section::Reels => self.reels.clone().into_any_element(),
            Section::Explore => self.explore.clone().into_any_element(),
            Section::Collection => self.collection_screen(window, cx),
            Section::Soon(label) => div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(div().type_style(Type::Title1).text_color(t.text).child(label))
                .child(div().type_style(Type::Body).text_color(t.text_secondary).child("Coming soon"))
                .into_any_element(),
        }
    }

    fn settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx).clone();
        let row = |id: &'static str, label: &'static str, hint: &'static str| {
            ui::Pressable::new(id)
                .radius(radius::LG)
                .fill(t.surface2)
                .w(px(420.))
                .px_4()
                .py_3()
                .flex()
                .flex_col()
                .child(div().type_style(Type::BodyStrong).text_color(t.text).child(label))
                .child(div().type_style(Type::Callout).text_color(t.text_secondary).child(hint))
        };
        div()
            .size_full()
            .p(px(32.))
            .flex()
            .flex_col()
            .gap_3()
            .child(div().type_style(Type::Title1).text_color(t.text).mb_2().child("Settings"))
            .child(div().type_style(Type::Micro).text_color(t.text_tertiary).child("APP"))
            .child({
                let on = crate::settings::tray();
                row("set-tray", "Keep running in the tray when closed", if on { "On: closing hides taqueria; notifications keep coming" } else { "Off: closing quits taqueria" }).on_click(cx.listener(move |_, _, _, cx| {
                    crate::settings::set("tray", !on);
                    cx.notify();
                }))
            })
            .child({
                let on = crate::settings::start_with_windows();
                row("set-autostart", "Start taqueria with Windows", if on { "On: starts hidden in the tray" } else { "Off" }).on_click(cx.listener(move |_, _, _, cx| {
                    match net::tray::set_start_with_windows(!on) {
                        Ok(()) => crate::settings::set("start_with_windows", !on),
                        Err(e) => toast(cx, "Couldn't change that", e, 3),
                    }
                    cx.notify();
                }))
            })
            .child(div().type_style(Type::Micro).text_color(t.text_tertiary).child("APPEARANCE"))
            .child(row("set-theme", "Switch light / dark", "Ctrl+Shift+L").on_click(cx.listener(|_, _, w, cx| w.dispatch_action(Box::new(ToggleTheme), cx))))
            .child(div().type_style(Type::Micro).text_color(t.text_tertiary).mt_4().child("DEBUG"))
            .child(row("set-toast", "Show a toast", "Stacks; × or swipe right to dismiss").on_click(cx.listener(|this, _, _, cx| {
                this.toasts.update(cx, |t, cx| t.push_random(cx));
            })))
            .child(row("set-toast-3", "Show three toasts", "Tests stacking").on_click(cx.listener(|this, _, _, cx| {
                this.toasts.update(cx, |t, cx| {
                    for _ in 0..3 {
                        t.push_random(cx)
                    }
                });
            })))
            .child(row("set-slow", "Slow motion (0.2×)", "F11").on_click(cx.listener(|_, _, w, cx| w.dispatch_action(Box::new(ToggleSlowMotion), cx))))
            .child(row("set-fps", "Frame-time overlay", "F12").on_click(cx.listener(|_, _, w, cx| w.dispatch_action(Box::new(ToggleFrameOverlay), cx))))
            .child(row("set-reduce", "Toggle reduced motion", "Simulates Windows animation effects off").on_click(cx.listener(|_, _, _, cx| {
                let reduced = !motion::reduced_motion();
                motion::set_reduced_motion(reduced);
                cx.set_reduce_motion(reduced);
                cx.notify();
            })))
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // gpui-kit's inputs take caret / selection colors from its own theme: keep it on Lumen's
        // (white caret in dark mode). Only written on change; carets observe this global.
        let (text, accent) = (theme(cx).text, theme(cx).accent);
        if gpui_kit::base::Theme::global(cx).tokens.colors.foreground != text {
            let base = gpui_kit::base::Theme::global_mut(cx);
            base.tokens.colors.foreground = text;
            base.tokens.colors.selection = accent.opacity(0.35);
        }
        let me = crate::data::user(cx, 0).username.to_string();
        if crate::data::is_live(cx) && me != "you" && !me.is_empty() {
            crate::settings::remember_account(&crate::settings::account(), &me);
        }
        if self._activity.is_none() && crate::data::is_live(cx) {
            self.start_activity_watch(window, cx);
        }
        self.expand.animate_to(if self.nav_hover && self.panel.is_none() { 1.0 } else { 0.0 });
        self.panel_p.animate_to(if self.panel.is_some() { 1.0 } else { 0.0 });
        self.more_p.animate_to(if self.more_open { 1.0 } else { 0.0 });
        self.shortcuts_p.animate_to(if self.shortcuts { 1.0 } else { 0.0 });
        let moving = self.appear.tick() | self.expand.tick() | self.panel_p.tick() | self.more_p.tick() | self.tip_p.tick() | self.shortcuts_p.tick();
        if self.tip_p.is_settled() && self.tip_p.value() == 0.0 {
            self.tip_shown = None;
        }
        motion::drive(window, moving);
        let panel_p = self.panel_p.value();
        let t = theme(cx).clone();
        let appear = self.appear.value();
        let screen = self.screen(window, cx);
        if self.palette.as_ref().is_some_and(|p| p.read(cx).is_closed()) {
            self.palette = None;
        }
        if self.post_view.as_ref().is_some_and(|p| p.read(cx).is_closed()) {
            self.post_view = None;
        }
        if self.edit_profile.as_ref().is_some_and(|m| m.read(cx).is_closed()) {
            self.edit_profile = None;
        }
        if self.media_view.as_ref().is_some_and(|m| m.read(cx).is_closed()) {
            self.media_view = None;
            window.focus(&self.focus, cx);
        }
        let story_done = self.story.as_ref().is_some_and(|s| s.read(cx).is_closed());
        if story_done {
            self.story = None;
            window.focus(&self.focus, cx);
        }
        let mica = mica_supported();
        div()
            .id("root")
            .key_context("Lumen")
            // Window-wide text selection (messages, comments); must be the root's first child.
            .child(gpui_kit::base::TextSelectionLayer)
            .child(crate::smooth_scroll::hook())
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .font_family(ui::FONT)
            .text_color(t.text)
            .when(!mica, |d| d.bg(t.bg_window))
            .on_action(cx.listener(|this, _: &TogglePalette, w, cx| this.toggle_palette(w, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, w, cx| this.set_zoom(ui::zoom::step(1), w, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, w, cx| this.set_zoom(ui::zoom::step(-1), w, cx)))
            .on_action(cx.listener(|this, _: &ZoomReset, w, cx| this.set_zoom(1.0, w, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, w, cx| this.dismiss(w, cx)))
            .on_action(cx.listener(|this, _: &OpenSearch, w, cx| this.set_panel(Some(Panel::Search), w, cx)))
            .on_action(cx.listener(|this, _: &OpenNotifications, w, cx| this.set_panel(Some(Panel::Notifications), w, cx)))
            .on_action(cx.listener(|this, _: &ShowShortcuts, _, cx| {
                this.shortcuts = !this.shortcuts;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleSlowMotion, _, cx| {
                this.slow_motion = !this.slow_motion;
                motion::set_time_scale(if this.slow_motion { 0.2 } else { 1.0 });
                cx.notify();
            }))
            .on_action(|_: &ToggleFrameOverlay, w, _| {
                let next = if w.debug_frame_overlay_mode() == DebugFrameOverlayMode::Hidden {
                    DebugFrameOverlayMode::Full
                } else {
                    DebugFrameOverlayMode::Hidden
                };
                w.set_debug_frame_overlay_mode(next);
                w.refresh();
            })
            .on_action(cx.listener(|_, _: &ToggleTheme, w, cx| {
                let next = theme(cx).toggled();
                cx.set_global::<Theme>(next);
                w.refresh();
            }))
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(self.title_bar(window, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_row()
                            // The nav itself is an overlay (below) so hover-expanding never pushes the content.
                            .child(div().w(px(SIDEBAR_W)).flex_shrink_0())
                            .child(
                                // Content panel: Win11-style inset sheet with a rounded top-left corner.
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .rounded_tl(radius::LG)
                                    .bg(t.bg_app)
                                    .border_t_1()
                                    .border_l_1()
                                    .border_color(t.border_subtle)
                                    .overflow_hidden()
                                    .relative()
                                    .child(
                                        div()
                                            .absolute()
                                            .size_full()
                                            .top(px((1.0 - appear) * 8.0))
                                            .opacity(appear)
                                            .child(screen),
                                    )
                                    .when(self.section == Section::Home, |d| d.child(self.messages_pill(window, cx))),
                            ),
                    ),
            )
            // Click-outside catcher for the side panel and the More menu (below the nav, which stays clickable).
            .when(self.panel.is_some() || self.more_open, |d| {
                d.child(
                    div().id("dismiss-catcher").absolute().top(px(TITLE_H)).bottom_0().left_0().right_0().occlude().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.more_open = false;
                            this.set_panel(None, window, cx);
                        }),
                    ),
                )
            })
            // Side panel slides out from behind the nav; the clip keeps it from showing through a translucent nav.
            .when(panel_p > 0.001, |d| {
                let content: AnyElement = match self.panel_shown {
                    Panel::Search => self.search.clone().into_any_element(),
                    Panel::Notifications => crate::panels::notifications(window, cx).into_any_element(),
                };
                d.child(
                    div().absolute().top(px(TITLE_H)).bottom_0().left(px(SIDEBAR_W)).right_0().overflow_hidden().child(
                        div()
                            .id("side-panel")
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(-PANEL_W * (1. - panel_p)))
                            .w(px(PANEL_W))
                            .opacity(panel_p.min(1.))
                            .bg(t.surface1)
                            .rounded_tr(radius::XL)
                            .rounded_br(radius::XL)
                            .border_1()
                            .border_color(t.border_subtle)
                            .shadow(vec![BoxShadow::new(px(4.), px(0.), t.shadow_drop[1]).blur_radius(px(24.))])
                            .overflow_hidden()
                            .occlude()
                            .child(content),
                    ),
                )
            })
            .child(self.sidebar(window, cx))
            .children(self.nav_tooltip(window, cx))
            .when(self.more_p.value() > 0.001, |d| d.child(self.more_menu(window, cx)))
            // Entity views size from their parent; give each overlay a full-window box.
            .child(div().absolute().inset_0().child(self.toasts.clone()))
            .when_some(self.story.clone(), |d, s| d.child(div().absolute().inset_0().child(s)))
            .when_some(self.post_view.clone(), |d, p| d.child(div().absolute().inset_0().child(p)))
            .when_some(self.media_view.clone(), |d, m| d.child(div().absolute().inset_0().child(m)))
            .when_some(self.edit_profile.clone(), |d, m| d.child(div().absolute().inset_0().child(m)))
            .children(self.accounts_dialog(window, cx))
            .when_some(self.palette.clone(), |d, p| d.child(div().absolute().inset_0().child(p)))
            .children(self.shortcuts_dialog(cx))
    }
}

/// Mica needs Windows 11 (build 22000+). On Windows 10 the window stays opaque.
pub fn mica_supported() -> bool {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct OsVersionInfo {
            size: u32,
            major: u32,
            minor: u32,
            build: u32,
            platform: u32,
            csd: [u16; 128],
        }
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn RtlGetVersion(info: *mut OsVersionInfo) -> i32;
        }
        let mut info = OsVersionInfo { size: std::mem::size_of::<OsVersionInfo>() as u32, major: 0, minor: 0, build: 0, platform: 0, csd: [0; 128] };
        // SAFETY: `info` is a correctly sized OSVERSIONINFOW that outlives the call.
        unsafe { RtlGetVersion(&mut info) == 0 && info.build >= 22000 }
    }
    #[cfg(not(windows))]
    false
}
