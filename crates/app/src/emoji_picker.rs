//! Full emoji picker (composer, and the "+" on the reaction bar). Single-codepoint emoji only, so a
//! pick is one `char` (what reactions carry). Glyphs come from Windows' Segoe UI Emoji font.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{AnyElement, App, ElementId, Global, InteractiveElement, IntoElement, ParentElement, RenderImage, StatefulInteractiveElement, Styled, Window, div};
use ui::{Type, TypeExt, px, radius, theme};

/// Emoji drawn by Windows (GPUI can't draw color font glyphs). One worker thread renders them in
/// order, off GPUI's thread pool, and hands results back in batches.
#[derive(Default)]
struct EmojiCache {
    images: HashMap<char, Arc<RenderImage>>,
    pending: HashSet<char>,
    worker: Option<std::sync::mpsc::Sender<char>>,
}
impl Global for EmojiCache {}

#[derive(Default)]
struct Done {
    ready: Vec<(char, Vec<u8>)>,
    waker: Option<std::task::Waker>,
}

const SIDE: u32 = 72;

/// Start the emoji worker and the task that files its results (once, at startup).
pub fn init(cx: &mut App) {
    let done: Arc<std::sync::Mutex<Done>> = Arc::default();
    let (tx, rx) = std::sync::mpsc::channel::<char>();
    let d = done.clone();
    std::thread::Builder::new()
        .name("emoji".into())
        .spawn(move || {
            let Some(r) = net::emoji::Renderer::new() else { return };
            while let Ok(e) = rx.recv() {
                let px = r.render(&e.to_string(), SIDE).unwrap_or_default();
                let mut d = d.lock().unwrap();
                d.ready.push((e, px));
                if let Some(w) = d.waker.take() {
                    w.wake();
                }
            }
        })
        .expect("spawn emoji thread");
    cx.default_global::<EmojiCache>().worker = Some(tx);
    cx.spawn(async move |cx| loop {
        let batch = std::future::poll_fn(|c| {
            let mut d = done.lock().unwrap();
            if d.ready.is_empty() {
                d.waker = Some(c.waker().clone());
                std::task::Poll::Pending
            } else {
                std::task::Poll::Ready(std::mem::take(&mut d.ready))
            }
        })
        .await;
        // Let a burst finish rendering before repainting once.
        cx.background_executor().timer(std::time::Duration::from_millis(60)).await;
        let more = std::mem::take(&mut done.lock().unwrap().ready);
        cx.update(|cx| {
            let cache = cx.default_global::<EmojiCache>();
            for (e, px) in batch.into_iter().chain(more) {
                if let Some(img) = (!px.is_empty()).then(|| ui::assets::bgra_to_render_image(SIDE, SIDE, px)).flatten() {
                    cache.images.insert(e, img);
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// An emoji as an image: Lumen's bundled set, else one Windows draws (blank for a moment while
/// it renders).
pub fn emoji_image(e: char, side: f32, cx: &mut App) -> AnyElement {
    let bundled = cx.try_global::<ui::assets::EmojiImages>().and_then(|m| m.get(e)).cloned();
    let img = bundled.or_else(|| {
        let cache = cx.default_global::<EmojiCache>();
        if let Some(i) = cache.images.get(&e) {
            return Some(i.clone());
        }
        if cache.pending.insert(e)
            && let Some(w) = &cache.worker
        {
            let _ = w.send(e);
        }
        None
    });
    match img {
        Some(i) => gpui_kit::img(gpui_kit::ImageSource::Render(i)).size(px(side)).into_any_element(),
        None => div().size(px(side)).into_any_element(),
    }
}

/// (category, emoji). Ranges are Unicode blocks of fully-qualified single-codepoint emoji.
fn categories() -> Vec<(&'static str, Vec<char>)> {
    let range = |a: u32, b: u32| (a..=b).filter_map(char::from_u32).collect::<Vec<_>>();
    let list = |s: &str| s.chars().collect::<Vec<_>>();
    vec![
        ("Smileys", [range(0x1F600, 0x1F64F), range(0x1F910, 0x1F92F), range(0x1F970, 0x1F976), list("🥸🥺🥹🫠🫡🫢🫣🫤🥱🥴🥵🥶🤠🤡🤥🤫🤭🧐🤓😈👿👹👺💀👻👽🤖💩")].concat()),
        ("People", list("👋🤚✋🖖👌🤌🤏✌🤞🫰🤟🤘🤙👈👉👆🖕👇☝🫵👍👎✊👊🤛🤜👏🙌🫶👐🤲🤝🙏✍💅🤳💪🦾🦵🦶👂🦻👃🧠🫀🫁🦷🦴👀👁👅👄🫦👶🧒👦👧🧑👱👨🧔👩🧓👴👵🙍🙎🙅🙆💁🙋🧏🙇🤦🤷👮🕵💂🥷👷🫅🤴👸👳👲🧕🤵👰🤰🫃🤱👼🎅🤶🦸🦹🧙🧚🧛🧜🧝🧞🧟💆💇🚶🧍🧎🏃💃🕺👯🧖🧗🤺🏇⛷🏂🏌🏄🚣🏊⛹🏋🚴🚵🤸🤼🤽🤾🤹🧘🛀🛌👭👫👬💏💑👪🗣👤👥🫂👣")),
        ("Hearts", list("❤🧡💛💚💙💜🤎🖤🤍💔❣💕💞💓💗💖💘💝💟💋💌💯💢💥💫💦💨🕳💬💭💤")),
        ("Animals", [list("🐵🐒🦍🦧🐶🐕🦮🐩🐺🦊🦝🐱🐈🦁🐯🐅🐆🐴🐎🦄🦓🦌🦬🐮🐂🐃🐄🐷🐖🐗🐽🐏🐑🐐🐪🐫🦙🦒🐘🦣🦏🦛🐭🐁🐀🐹🐰🐇🐿🦫🦔🦇🐻🐨🐼🦥🦦🦨🦘🦡🐾🦃🐔🐓🐣🐤🐥🐦🐧🕊🦅🦆🦢🦉🦤🪶🦩🦚🦜🐸🐊🐢🦎🐍🐲🐉🦕🦖🐳🐋🐬🦭🐟🐠🐡🦈🐙🐚🐌🦋🐛🐜🐝🪲🐞🦗🪳🕷🕸🦂🦟🪰🪱🦠💐🌸💮🏵🌹🥀🌺🌻🌼🌷🌱🪴🌲🌳🌴🌵🌾🌿☘🍀🍁🍂🍃🍄")].concat()),
        ("Food", list("🍇🍈🍉🍊🍋🍌🍍🥭🍎🍏🍐🍑🍒🍓🫐🥝🍅🫒🥥🥑🍆🥔🥕🌽🌶🫑🥒🥬🥦🧄🧅🥜🌰🍞🥐🥖🫓🥨🥯🥞🧇🧀🍖🍗🥩🥓🍔🍟🍕🌭🥪🌮🌯🫔🥙🧆🥚🍳🥘🍲🫕🥣🥗🍿🧈🧂🥫🍱🍘🍙🍚🍛🍜🍝🍠🍢🍣🍤🍥🥮🍡🥟🥠🥡🦀🦞🦐🦑🦪🍦🍧🍨🍩🍪🎂🍰🧁🥧🍫🍬🍭🍮🍯🍼🥛☕🫖🍵🍶🍾🍷🍸🍹🍺🍻🥂🥃🥤🧋🧃🧉🧊🥢🍽🍴🥄🔪🏺")),
        ("Activities", list("🎃🎄🎆🎇🧨✨🎈🎉🎊🎋🎍🎎🎏🎐🎑🧧🎀🎁🎗🎟🎫🎖🏆🏅🥇🥈🥉⚽⚾🥎🏀🏐🏈🏉🎾🥏🎳🏏🏑🏒🥍🏓🏸🥊🥋🥅⛳⛸🎣🤿🎽🎿🛷🥌🎯🪀🪁🎱🔮🪄🧿🎮🕹🎰🎲🧩🧸🪅🪆♠♥♦♣♟🃏🀄🎴🎭🖼🎨🧵🪡🧶🪢🎤🎧🎷🪗🎸🎹🎺🎻🪕🥁🪘🎬🎥📷📸")),
        ("Travel", list("🌍🌎🌏🌐🗺🗾🧭🏔⛰🌋🗻🏕🏖🏜🏝🏞🏟🏛🏗🧱🪨🪵🛖🏘🏚🏠🏡🏢🏣🏤🏥🏦🏨🏩🏪🏫🏬🏭🏯🏰💒🗼🗽⛪🕌🛕🕍⛩🕋⛲⛺🌁🌃🏙🌄🌅🌆🌇🌉🎠🎡🎢💈🎪🚂🚃🚄🚅🚆🚇🚈🚉🚊🚝🚞🚋🚌🚍🚎🚐🚑🚒🚓🚔🚕🚖🚗🚘🚙🛻🚚🚛🚜🏎🏍🛵🛺🚲🛴🛹🛼🚏🛣🛤⛽🚨🚥🚦🛑🚧⚓⛵🛶🚤🛳⛴🛥🚢✈🛩🛫🛬🪂💺🚁🚟🚠🚡🛰🚀🛸⌛⏳⌚⏰⏱⏲🕰🌑🌒🌓🌔🌕🌖🌗🌘🌙🌚🌛🌜🌡☀🌝🌞🪐⭐🌟🌠🌌☁⛅⛈🌤🌥🌦🌧🌨🌩🌪🌫🌬🌀🌈🌂☂☔⛱⚡❄☃⛄☄🔥💧🌊")),
        ("Objects", list("👓🕶🥽🥼🦺👔👕👖🧣🧤🧥🧦👗👘🥻🩱🩲🩳👙👚👛👜👝🛍🎒🩴👞👟🥾🥿👠👡🩰👢👑👒🎩🎓🧢🪖⛑📿💄💍💎🔇🔈🔉🔊📢📣📯🔔🔕🎼🎵🎶🎙🎚🎛📻📱📲☎📞📟📠🔋🔌💻🖥🖨⌨🖱🖲💽💾💿📀🧮🎞📽📺📹📼🔍🔎🕯💡🔦🏮🪔📔📕📖📗📘📙📚📓📒📃📜📄📰🗞📑🔖🏷💰🪙💴💵💶💷💸💳🧾💹✉📧📨📩📤📥📦📫📪📬📭📮🗳✏✒🖋🖊🖌🖍📝💼📁📂🗂📅📆🗒🗓📇📈📉📊📋📌📍📎🖇📏📐✂🗃🗄🗑🔒🔓🔏🔐🔑🗝🔨🪓⛏⚒🛠🗡⚔🔫🪃🏹🛡🪚🔧🪛🔩⚙🗜⚖🦯🔗⛓🪝🧰🧲🪜⚗🧪🧫🧬🔬🔭📡💉🩸💊🩹🩺🚪🛗🪞🪟🛏🛋🪑🚽🪠🚿🛁🪤🪒🧴🧷🧹🧺🧻🪣🧼🪥🧽🧯🛒🚬⚰🪦⚱🗿🪧")),
        ("Symbols", list("🏧🚮🚰♿🚹🚺🚻🚼🚾🛂🛃🛄🛅⚠🚸⛔🚫🚳🚭🚯🚱🚷📵🔞☢☣⬆↗➡↘⬇↙⬅↖↕↔↩↪⤴⤵🔃🔄🔙🔚🔛🔜🔝🛐⚛🕉✡☸☯✝☦☪☮🕎🔯♈♉♊♋♌♍♎♏♐♑♒♓⛎🔀🔁🔂▶⏩⏭⏯◀⏪⏮🔼⏫🔽⏬⏸⏹⏺⏏🎦🔅🔆📶📳📴♀♂⚧✖➕➖➗♾‼⁉❓❔❕❗〰💱💲⚕♻⚜🔱📛🔰⭕✅☑✔❌❎➰➿〽✳✴❇©®™🔟🔠🔡🔢🔣🔤🅰🆎🅱🆑🆒🆓ℹ🆔Ⓜ🆕🆖🅾🆗🅿🆘🆙🆚🈁🈂🈷🈶🈯🉐🈹🈚🈲🉑🈸🈴🈳㊗㊙🈺🈵🔴🟠🟡🟢🔵🟣🟤⚫⚪🟥🟧🟨🟩🟦🟪🟫⬛⬜◼◻◾◽▪▫🔶🔷🔸🔹🔺🔻💠🔘🔳🔲🏁🚩🎌🏴🏳")),
    ]
}

/// A 320 × 300 panel: category chips, then every emoji in a scrolling grid. `on_pick` gets the emoji.
pub fn picker(id: &'static str, on_pick: impl Fn(char, &mut Window, &mut App) + 'static, cx: &mut App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let t = theme(cx).clone();
    let on_pick = Rc::new(on_pick);
    let scroll = gpui_kit::ScrollHandle::new();
    let cats = categories();
    let mut body = div().id(ElementId::Name(format!("{id}-grid").into())).flex_1().min_h_0().w_full().flex().flex_col().overflow_y_scroll().track_scroll(&scroll).px_2().pb_2();
    for (ci, (name, list)) in cats.iter().enumerate() {
        body = body.child(div().id(ElementId::NamedInteger(format!("{id}-cat").into(), ci as u64)).pt_2().pb_1().px_1().type_style(Type::Caption).text_color(t.text_secondary).child(*name)).child(
            div().w_full().flex().flex_row().flex_wrap().children(list.iter().enumerate().map(|(i, e)| {
                let (e, f) = (*e, on_pick.clone());
                let glyph = emoji_image(e, 26., cx);
                div()
                    .id(ElementId::NamedInteger(format!("{id}-{ci}").into(), i as u64))
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .hover(|s| s.bg(gpui_kit::hsla(0., 0., 0.5, 0.15)))
                    .on_click(move |_, window, cx| f(e, window, cx))
                    .child(glyph)
            })),
        );
    }
    let tabs = div().flex().flex_row().px_2().pt_2().gap_1().children(cats.iter().enumerate().map(|(ci, (_, list))| {
        let scroll = scroll.clone();
        let glyph = emoji_image(list[0], 20., cx);
        div()
            .id(ElementId::NamedInteger(format!("{id}-tab").into(), ci as u64))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .cursor_pointer()
            .hover(|s| s.bg(gpui_kit::hsla(0., 0., 0.5, 0.15)))
            // Jump to the category: each heading is child 2*ci of the grid.
            .on_click(move |_, _, _| scroll.scroll_to_item(ci * 2))
            .child(glyph)
    }));
    div()
        .id(id)
        .w(px(340.))
        .h(px(320.))
        .rounded(radius::XL)
        .bg(t.surface3)
        .shadow(t.e2())
        .flex()
        .flex_col()
        .occlude()
        .child(tabs)
        .child(body)
}

#[cfg(test)]
mod tests {
    #[test]
    fn categories_are_single_emoji() {
        for (name, list) in super::categories() {
            assert!(list.len() > 20, "{name}");
            assert!(list.iter().all(|c| !c.is_ascii() && *c != '\u{FE0F}' && *c != '\u{200D}'), "{name}");
        }
    }
}
