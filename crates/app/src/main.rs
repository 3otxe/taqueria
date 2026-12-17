// Release builds are GUI-subsystem: no console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod archive;
mod budget;
mod call;
mod ctxmenu;
mod data;
#[cfg(feature = "demo")]
mod demo;
/// Public builds: no demo mode at all, just the answer "off".
#[cfg(not(feature = "demo"))]
mod demo {
    pub fn on() -> bool {
        false
    }
    pub fn sample(_seed: u64, _w: u32, _h: u32) -> Option<image::DynamicImage> {
        None
    }
}
mod edit_profile;
mod emoji_picker;
mod feed;
mod images;
mod live;
mod media;
mod media_view;
mod messages;
mod onboarding;
mod overlays;
mod presence;
mod profile;
mod panels;
mod post_view;
mod reels;
mod settings;
mod shell;
mod smooth_scroll;
mod widgets;

use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, AssetSource, Bounds, KeyBinding, Result, SharedString, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, px, size,
};

use crate::data::{Data, Users};

/// Lumen icons/fonts/emoji first, then gpui-kit's component icons.
struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        match ui::assets::LumenAssets.load(path)? {
            Some(b) => Ok(Some(b)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut v = ui::assets::LumenAssets.list(path)?;
        v.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(v)
    }
}

/// Start the hidden WebView2 (in parallel with the first frame) and the live data source.
fn start_live() -> live::InstagramDataSource {
    use std::sync::atomic::{AtomicBool, Ordering};
    static NET: std::sync::OnceLock<net::Net> = std::sync::OnceLock::new();
    // Ready can arrive before NET is set; remember it so login still opens.
    static WANTS_LOGIN: AtomicBool = AtomicBool::new(false);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(mock::NOW, |d| d.as_secs() as i64);
    mock::set_now(now);
    mock::set_utc_offset(net::local_utc_offset());
    let net = net::Net::start(settings::profile_dir(net::Net::default_profile_dir(), &settings::account()), |event| {
        if event == net::Event::Realtime {
            eprintln!("[rt] poke {:?}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() % 100_000).unwrap_or(0));
            return net::watch::poke_all();
        }
        if let net::Event::Call(e) = event {
            return crate::call::push(e);
        }
        if matches!(event, net::Event::Typing { .. } | net::Event::Presence(_)) {
            return crate::presence::push(event);
        }
        eprintln!("[net] {event:?}");
        if let net::Event::LoggedIn { .. } = event {
            net::health::logged_in();
        }
        // No session yet: Instagram's own login page, once.
        if event == (net::Event::Ready { user_id: None }) {
            match NET.get() {
                Some(net) => net.show_login(),
                None => WANTS_LOGIN.store(true, Ordering::SeqCst),
            }
        }
    });
    let _ = NET.set(net.clone());
    if WANTS_LOGIN.load(Ordering::SeqCst) {
        net.show_login();
    }
    live::InstagramDataSource::new(Arc::new(net::api::Client::new(net)))
}

/// Remember the window's place for the next launch (its restored size when maximized).
fn save_bounds(window: &gpui_kit::Window) {
    let (b, max) = match window.window_bounds() {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
    };
    settings::save_window_bounds([b.origin.x.as_f32(), b.origin.y.as_f32(), b.size.width.as_f32(), b.size.height.as_f32()], max);
}

/// Tray icon: Open brings the window back, Quit exits.
fn start_tray(cx: &mut gpui_kit::App) {
    net::taskbar::GAME_MODE.store(settings::game_mode(), std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(|| {
        if let Err(e) = net::taskbar::set_jump_list() {
            eprintln!("[jump list] {e}");
        }
    });
    use std::sync::{Arc, Mutex};
    #[derive(Default)]
    struct Mail {
        events: Vec<net::tray::TrayEvent>,
        waker: Option<std::task::Waker>,
    }
    let mail: Arc<Mutex<Mail>> = Arc::default();
    let m = mail.clone();
    net::tray::start(net::APP_NAME, move |e| {
        let mut m = m.lock().unwrap();
        m.events.push(e);
        if let Some(w) = m.waker.take() {
            w.wake();
        }
    });
    cx.spawn(async move |cx| loop {
        let events = std::future::poll_fn(|c| {
            let mut m = mail.lock().unwrap();
            if m.events.is_empty() {
                m.waker = Some(c.waker().clone());
                std::task::Poll::Pending
            } else {
                std::task::Poll::Ready(std::mem::take(&mut m.events))
            }
        })
        .await;
        for e in events {
            match e {
                net::tray::TrayEvent::Open => net::tray::show_main_window(),
                net::tray::TrayEvent::Go(target) => cx.update(|cx| shell::jump(cx, target)),
                net::tray::TrayEvent::Quit => cx.update(|cx| {
                    for w in cx.windows() {
                        let _ = w.update(cx, |_, window, _| save_bounds(window));
                    }
                    cx.quit()
                }),
            }
        }
    })
    .detach();
}

/// Re-read Windows' app mode and accent and rebuild the theme from the saved choices.
pub fn apply_appearance(cx: &mut App) {
    let mut a = *cx.global::<ui::Appearance>();
    a.system_dark = net::accent::system_dark();
    a.windows_accent = net::accent::windows_accent().unwrap_or(a.windows_accent);
    set_appearance(a, cx);
}

pub fn set_appearance(a: ui::Appearance, cx: &mut App) {
    cx.set_global(a);
    cx.set_global(a.theme());
    net::tray::set_dark_frame(a.mode() == ui::Mode::Dark);
    cx.refresh_windows();
}

/// Windows tells us on a worker thread when its mode or accent changes: flag it and wake a task
/// on the main thread that rebuilds the theme.
fn watch_system(cx: &mut App) {
    #[derive(Default)]
    struct Flag {
        dirty: bool,
        waker: Option<std::task::Waker>,
    }
    let flag: Arc<std::sync::Mutex<Flag>> = Arc::default();
    let f = flag.clone();
    net::accent::watch(move || {
        let mut f = f.lock().unwrap();
        f.dirty = true;
        if let Some(w) = f.waker.take() {
            w.wake();
        }
    });
    cx.spawn(async move |cx| loop {
        std::future::poll_fn(|c| {
            let mut f = flag.lock().unwrap();
            if std::mem::take(&mut f.dirty) {
                std::task::Poll::Ready(())
            } else {
                f.waker = Some(c.waker().clone());
                std::task::Poll::Pending
            }
        })
        .await;
        cx.update(apply_appearance);
    })
    .detach();
}

fn main() {
    let started = std::time::Instant::now();
    // One taqueria at a time: a second launch brings the running one back (from the tray too).
    // `--account` launches come from switching accounts, while the old process is still quitting.
    let args: Vec<String> = std::env::args().collect();
    // `--demo` runs beside your real taqueria (its own settings, no account, no network).
    if !demo::on() && !net::tray::claim_single_instance(args.iter().any(|a| a == "--account"), args.iter().any(|a| a == "--background")) {
        return;
    }
    gpui_kit::application().with_assets(Assets).run(move |cx: &mut App| {
        gpui_kit::init(cx);
        // A blinking caret in every text box, like Windows (530 ms phases).
        gpui_kit::base::Theme::global_mut(cx).cursor_blink = gpui_kit::base::input::CursorBlink::blinking(std::time::Duration::from_millis(530));
        ui::assets::register_fonts(cx);
        ui::assets::load_emoji(cx);
        ui::theme::self_check();
        cx.set_global(ui::Appearance { pref: settings::theme_pref(), accent: settings::accent(), system_dark: net::accent::system_dark(), windows_accent: net::accent::windows_accent().unwrap_or(0x0095f6) });
        cx.set_global(cx.global::<ui::Appearance>().theme());
        watch_system(cx);
        #[cfg(feature = "demo")]
        let source: Arc<dyn crate::data::DataSource> = if demo::on() { Arc::new(demo::DemoSource) } else { Arc::new(start_live()) };
        #[cfg(not(feature = "demo"))]
        let source: Arc<dyn crate::data::DataSource> = Arc::new(start_live());
        cx.set_global(Users(Arc::new(source.users())));
        cx.set_global(crate::data::Overrides::default());
        cx.set_global(Data(source));
        images::init(cx);
        media::init(cx);
        emoji_picker::init(cx);
        call::init(cx);
        presence::init(cx);
        budget::start(cx);
        // gpui-base read Windows "Animation effects" into App::reduce_motion during init.
        motion::set_reduced_motion(cx.reduce_motion());

        cx.bind_keys([
            KeyBinding::new("ctrl-k", shell::TogglePalette, None),
            KeyBinding::new("ctrl-=", shell::ZoomIn, None),
            KeyBinding::new("ctrl-+", shell::ZoomIn, None),
            KeyBinding::new("ctrl-shift-=", shell::ZoomIn, None),
            KeyBinding::new("ctrl--", shell::ZoomOut, None),
            KeyBinding::new("ctrl-0", shell::ZoomReset, None),
            KeyBinding::new("f11", shell::ToggleSlowMotion, None),
            KeyBinding::new("f12", shell::ToggleFrameOverlay, None),
            KeyBinding::new("ctrl-shift-l", shell::ToggleTheme, None),
            KeyBinding::new("escape", shell::Dismiss, None),
            // Registered after gpui-base's ctrl-v → Paste, so it wins in the DM composer's text box.
            KeyBinding::new("ctrl-v", messages::PasteMedia, Some("Composer > Input")),
            // Only while no text input has focus, so typing "/" or "n" in the composer still works.
            KeyBinding::new("/", shell::OpenSearch, Some("Lumen && !Input")),
            KeyBinding::new("n", shell::OpenNotifications, Some("Lumen && !Input")),
            KeyBinding::new("shift-?", shell::ShowShortcuts, Some("Lumen && !Input")),
            KeyBinding::new("f1", shell::ShowShortcuts, None),
            KeyBinding::new("ctrl-r", shell::RefreshFeed, None),
            KeyBinding::new("f5", shell::RefreshFeed, None),
            // Feed / profile grid / post dialog navigation (the shell routes them; unhandled ones fall through).
            KeyBinding::new("j", shell::NavNext, Some("Lumen && !Input")),
            KeyBinding::new("k", shell::NavPrev, Some("Lumen && !Input")),
            KeyBinding::new("up", shell::NavUp, Some("Lumen && !Input && !Button && !CtxMenu")),
            KeyBinding::new("down", shell::NavDown, Some("Lumen && !Input && !Button && !CtxMenu")),
            KeyBinding::new("left", shell::NavLeft, Some("Lumen && !Input && !Button && !CtxMenu")),
            KeyBinding::new("right", shell::NavRight, Some("Lumen && !Input && !Button && !CtxMenu")),
            KeyBinding::new("l", shell::NavLike, Some("Lumen && !Input")),
            KeyBinding::new("s", shell::NavSave, Some("Lumen && !Input")),
            KeyBinding::new("c", shell::NavOpen, Some("Lumen && !Input")),
            KeyBinding::new("enter", shell::NavOpen, Some("Lumen && !Input && !Button && !CtxMenu")),
            KeyBinding::new("m", shell::NavMute, Some("Lumen && !Input")),
            KeyBinding::new("space", shell::NavPlay, Some("Lumen && !Input && !Button && !CtxMenu")),
        ]);

        // Where you left it, if that spot is still on a connected screen; else centered.
        let centered = Bounds::centered(None, size(px(1280.), px(840.)), cx);
        let window_bounds = match settings::window_bounds() {
            Some(([x, y, w, h], max)) => {
                let b = Bounds::new(gpui_kit::point(px(x), px(y)), size(px(w), px(h)));
                let visible = cx.displays().iter().any(|d| d.bounds().intersects(&b));
                match (visible, max) {
                    (true, true) => WindowBounds::Maximized(b),
                    (true, false) => WindowBounds::Windowed(b),
                    (false, _) => WindowBounds::Windowed(centered),
                }
            }
            None => WindowBounds::Windowed(centered),
        };
        let options = WindowOptions {
            window_bounds: Some(window_bounds),
            window_min_size: Some(size(px(960.), px(620.))),
            titlebar: Some(TitlebarOptions { title: Some(net::APP_NAME.into()), appears_transparent: true, traffic_light_position: None }),
            window_background: WindowBackgroundAppearance::Opaque,
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            // Zoom you left Lumen at (Ctrl + / Ctrl -).
            if let Some(z) = settings::zoom() {
                ui::zoom::set_zoom(z);
                window.set_rem_size(gpui_kit::px(16. * ui::zoom::zoom()));
            }
            let view = cx.new(|cx| shell::AppView::new(window, cx));
            // Closing hides Lumen to the tray (it keeps notifying); Quit from the tray menu exits.
            window.on_window_should_close(cx, |window, _| {
                save_bounds(window);
                if settings::tray() {
                    net::tray::hide_main_window();
                    false
                } else {
                    true
                }
            });
            // Cold-start metric: time from process start to the first frame being scheduled.
            window.on_next_frame(move |_, _| eprintln!("first frame after {:?}", started.elapsed()));
            view
        })
        .expect("failed to open window");
        cx.activate(true);
        start_tray(cx);
        // Started with Windows: stay in the tray until opened.
        if std::env::args().any(|a| a == "--background") {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                net::tray::hide_main_window();
            })
            .detach();
        }
    });
}
