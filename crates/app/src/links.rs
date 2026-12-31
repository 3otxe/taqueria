//! Instagram links clicked in other programs: the reel, post or profile they point at opens here.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::{App, AppContext as _, Global};

use crate::data::Data;

/// The setting's test: the link it opened, until that arrives here.
struct Test(Rc<Cell<Option<String>>>);
impl Global for Test {}

/// Counts up: a newer link wins over one that's still loading.
#[derive(Default)]
struct Latest(u64);
impl Global for Latest {}

pub fn open(cx: &mut App, url: String) {
    let tested = cx.try_global::<Test>().is_some_and(|t| {
        let ours = t.0.take();
        let hit = ours.as_ref() == Some(&url);
        t.0.set(ours.filter(|_| !hit));
        hit
    });
    match net::links::target(&url) {
        Some(net::links::Target::Media { pk, reel }) => open_media(cx, pk, reel, url, tested),
        Some(net::links::Target::User(name)) => crate::classic::shell::open_username(cx, &name),
        None => browse(cx, &url),
    }
}

fn open_media(cx: &mut App, pk: String, reel: bool, url: String, tested: bool) {
    let latest = cx.default_global::<Latest>();
    latest.0 += 1;
    let turn = latest.0;
    if reel {
        crate::classic::shell::on_reels(cx, |v, cx| v.wait_for_link(cx));
    }
    let data = cx.global::<Data>().0.clone();
    cx.spawn(async move |cx| {
        let mut got = Err(String::new());
        // Right after starting, the first try can be too early.
        for wait in [0, 1500, 3000] {
            cx.background_executor().timer(Duration::from_millis(wait)).await;
            let (data, pk) = (data.clone(), pk.clone());
            got = cx.background_spawn(async move { data.linked_post(&pk) }).await;
            if got.as_ref().err().is_none_or(|e| e.contains("HTTP 4")) {
                break;
            }
        }
        cx.update(|cx| {
            if cx.default_global::<Latest>().0 != turn {
                return;
            }
            crate::data::refresh_users(cx);
            match got {
                Ok(post) if post.video.is_some() && post.slides.is_empty() => {
                    crate::classic::shell::on_reels(cx, |v, cx| v.show_linked(Some(post), cx));
                    if tested {
                        crate::nav::toast(cx, "It works", "Instagram links open in taqueria.", 0);
                    }
                }
                got => {
                    if reel {
                        crate::classic::shell::on_reels(cx, |v, cx| v.show_linked(None, cx));
                    }
                    match got {
                        Ok(post) => crate::classic::shell::open_post(cx, post),
                        Err(e) => {
                            eprintln!("[links] {e}");
                            crate::nav::toast_with(cx, "Couldn't open that link", "It may be deleted, or from a private account.", 3, "Open in browser", move |cx| browse(cx, &url));
                        }
                    }
                }
            }
        });
    })
    .detach();
}

/// Open a web page in the browser. An Instagram one would come straight back here, so those go
/// around the link handling.
pub fn browse(cx: &mut App, url: &str) {
    if !net::links::is_instagram(url) {
        return cx.open_url(url);
    }
    let url = url.to_owned();
    cx.spawn(async move |cx| {
        if let Err(e) = cx.background_spawn(async move { net::links::open_browser(&url) }).await {
            cx.update(|cx| crate::nav::toast(cx, "Couldn't open the browser", e, 3));
        }
    })
    .detach();
}

/// The setting: take Instagram links, or give them back to the browser.
pub fn set_on(cx: &mut App, on: bool) {
    crate::settings::set("open_links", on);
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let done = cx.background_spawn(async move { if on { net::links::register() } else { net::links::unregister() } }).await;
        if let Err(e) = done {
            cx.update(|cx| {
                crate::settings::set("open_links", !on);
                cx.refresh_windows();
                crate::nav::toast(cx, "Couldn't change that", e, 3);
            });
        }
    })
    .detach();
}

/// Open a reel by its link through Windows, as if another program had, and say how it went.
pub fn test(cx: &mut App) {
    let data = cx.global::<Data>().0.clone();
    cx.spawn(async move |cx| {
        let link = cx.background_spawn(async move { data.any_reel_link() }).await;
        let waiting = Rc::new(Cell::new(link.as_ref().ok().cloned()));
        cx.update(|cx| match link {
            Ok(url) => {
                cx.set_global(Test(waiting.clone()));
                cx.open_url(&url);
            }
            Err(e) => {
                eprintln!("[links] test: {e}");
                crate::nav::toast(cx, "Couldn't find a reel to test with", "Try again in a moment.", 3);
            }
        });
        cx.background_executor().timer(Duration::from_secs(20)).await;
        if waiting.take().is_some() {
            cx.update(|cx| crate::nav::toast_with(cx, "The link didn't come to taqueria", "In Windows' settings, switch taqueria off and on for www.instagram.com, then test again.", 2, "Open settings", windows_settings));
        }
    })
    .detach();
}

pub fn windows_settings(cx: &mut App) {
    cx.open_url("ms-settings:appsforwebsites");
}
