//! Full emoji picker (composer, and the "+" on the reaction bar). Single-codepoint emoji only, so a
//! pick is one `char` (what reactions carry). Glyphs come from Windows' Segoe UI Emoji font.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{
    AnyElement, App, AppContext as _, ElementId, Entity, Global, InteractiveElement, IntoElement, ParentElement, RenderImage, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Window,
    base::input::{Input, InputEvent, InputState},
    div,
};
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
    // `ui::emoji_text` (captions, bios…) asks for emoji it has no image for; each is rendered once.
    let asked = std::sync::Mutex::new(HashSet::new());
    let request = tx.clone();
    let _ = ui::assets::EMOJI_REQUEST.set(Box::new(move |e| {
        if asked.lock().unwrap().insert(e) {
            let _ = request.send(e);
        }
    }));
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
            let cache = cx.default_global::<EmojiCache>().images.clone();
            let shared = cx.default_global::<ui::assets::EmojiImages>();
            for (e, img) in cache {
                shared.0.entry(e).or_insert(img);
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

/// Search keywords per emoji: `chars|words` lines (every char on the line shares the words). The
/// category name is always searchable too; emoji without a line are found by category only.
const NAMES: &str = "\
😀😃😄😁|grinning smile happy face
😆😅|laugh grin sweat happy
🤣😂|joy laugh lol tears funny
😊😇|blush smile angel innocent
🙂🙃|smile upside down slight
😉😌|wink relieved calm
😍🥰😘😗😙😚|love heart eyes kiss adore
😋😛😜🤪😝|yum tongue silly crazy playful
🤑|money rich face
🤗|hug hugging
🤔🤨🧐|think thinking hmm skeptical curious
🤐🤫|zip quiet shush secret
😐😑😶|neutral blank expressionless
😏|smirk
😒🙄|unamused eye roll bored
😬|grimace awkward
🤥|lying pinocchio
😔😪😴|sad sleepy tired sleep
🤤|drool
😷🤒🤕🤢🤮🤧|sick ill mask fever hurt nausea vomit sneeze
🥵🥶|hot cold sweat freezing
🥴😵🤯|dizzy woozy mind blown
🤠|cowboy hat
🥳|party celebrate
😎🤓|cool sunglasses nerd glasses
😕😟🙁😮😯😲😳|confused worried frown surprised shocked wow flushed
🥺|pleading puppy eyes please
😦😧😨😰😥😢😭|fear scared anxious cry sad tears sob
😱|scream scared
😖😣😞😓😩😫🥱|upset tired frustrated yawn
😤😠😡🤬|angry mad rage pout swear
😈👿|devil evil imp
💀|skull dead death
👻|ghost
👽|alien
🤖|robot
💩|poop
🤡|clown
👹👺|ogre goblin monster
🫠|melting
🫡|salute
🥹|touched grateful
👋🤚|wave hello hi bye hand
✋🖐|stop hand high five
👌🤌🤏|ok perfect pinch
✌🤞🤟🤘🤙|peace victory crossed fingers rock call
👈👉👆👇☝|point finger
👍|thumbs up like yes good
👎|thumbs down dislike no bad
✊👊🤛🤜|fist punch bump
👏🙌|clap applause hooray hands
🙏|pray please thanks thank you
🤝|handshake deal
💪|muscle strong flex
💅|nails polish
👀|eyes look
👁|eye
👅👄|tongue mouth lips
🧠|brain
👶🧒👦👧|baby child kid boy girl
👨👩🧑|man woman person
🧓👴👵|old elder grandma grandpa
🤷🤦|shrug facepalm
🙋🙇|raise hand bow
💃🕺|dance dancing
🤰|pregnant
👸🤴|prince princess royal
🎅🤶|santa claus christmas
🧙🧚🧛🧜🧝🧞🧟|wizard fairy vampire mermaid elf genie zombie fantasy
❤|red heart love
🧡|orange heart
💛|yellow heart
💚|green heart
💙|blue heart
💜|purple heart
🖤|black heart
🤍|white heart
🤎|brown heart
💔|broken heart sad
💕💞💓💗💖💘💝|hearts love sparkling pink
💋💌|kiss love letter
💯|hundred perfect score
💢|anger
💥|boom collision bang
💫✨|sparkles stars dizzy magic
💦💧|sweat water drops
💨|dash wind
💬💭|speech bubble comment thought
💤|zzz sleep
🐶🐕🐩|dog puppy
🐱🐈|cat kitten
🐭🐁🐹|mouse hamster
🐰🐇|rabbit bunny
🦊|fox
🐻🐼🐨|bear panda koala
🐯🦁|tiger lion
🐮🐄|cow
🐷🐖|pig
🐸|frog
🐵🙈🙉🙊🐒|monkey
🐔🐣🐤🐥🐓|chicken chick bird
🐧🐦|penguin bird
🦅🦆🦉🦢|eagle duck owl swan bird
🦇|bat
🐺|wolf
🐴🦄|horse unicorn
🐝🐛🦋🐌🐞|bee bug butterfly snail ladybug insect
🐢🐍🦎|turtle snake lizard
🐙🦑🦀🦞🦐|octopus squid crab lobster shrimp
🐠🐟🐡🐬🐳🐋🦈|fish dolphin whale shark ocean
🐘🦒🦓🦘|elephant giraffe zebra kangaroo
🌹🌺🌻🌼🌷💐🌸|flower rose bouquet blossom
🌲🌳🌴🌵🍀🍁🍂🍃🌿|tree plant leaf nature clover
🍎🍏|apple fruit
🍊🍋🍌🍉🍇🍓🍒🍑🍍🥭🥝|fruit orange lemon banana watermelon grapes strawberry cherry peach pineapple mango kiwi
🍅🥑🥕🌽🥔🍆|vegetable tomato avocado carrot corn potato eggplant
🍞🥐🥖🥞🧇|bread croissant baguette pancake waffle breakfast
🧀|cheese
🍔🍟🌭🍕|burger fries hot dog pizza fast food
🌮🌯|taco burrito
🍗🍖🥓🥩|chicken meat bacon steak
🍳|egg cooking
🍣🍱🍜🍝🍛🍚🍙|sushi ramen pasta noodles rice curry
🍦🍧🍨🍩🍪🎂🍰🧁🍫🍬🍭🍮🍯|dessert sweet ice cream donut cookie cake cupcake chocolate candy lollipop pudding honey
☕🍵|coffee tea hot drink
🍺🍻🍷🍸🍹🥂🍾|beer wine cocktail champagne cheers drink alcohol
🥤🧃🧋|soda juice boba
⚽🏀🏈⚾🎾🏐🏉🎱🏓🏸|ball sport soccer football basketball baseball tennis volleyball
🥊🥋|boxing karate
⛳🏌|golf
🏆🏅🥇🥈🥉|trophy medal winner first place
🎮🕹|game controller video game
🎲🎯🎰🧩|dice dart slot puzzle
🎸🎹🎺🎻🥁🎷🎤🎧🎼🎵🎶|music guitar piano trumpet violin drum sax mic headphones note song
🎬🎥📷📸|movie camera film photo
🎨|art palette paint
🎃|halloween pumpkin
🎄|christmas tree
🎆🎇🧨|fireworks
🎈🎉🎊🎁🎀|party balloon confetti gift present birthday
🌍🌎🌏🌐|world earth globe
🏠🏡🏢🏰|house home building castle
⛪🕌|church mosque
🚗🚕🚙🚌🏎|car taxi bus race
🚓🚔🚨|police siren
🚑🚒|ambulance fire truck
🚲🛵🏍|bike scooter motorcycle
✈🛫🛬|airplane plane flight travel
🚀🛸|rocket ufo space
🚂🚆🚄|train
⛵🚤🚢|boat ship sailboat
⚓|anchor
🌙🌛🌜🌚🌝🌞|moon sun face
🌑🌒🌓🌔🌕🌖🌗🌘|moon phase
☀🌤⛅|sun sunny weather
☁🌧⛈🌩🌨|cloud rain storm thunder snow weather
⚡|lightning bolt electric
❄☃⛄|snow snowman cold winter
🔥|fire hot lit flame
🌈|rainbow
☔🌂|umbrella rain
🌊|wave ocean sea
⭐🌟🌠|star shooting
⏰⏱⏲⌚⌛⏳🕰|clock time alarm watch hourglass
📱📲☎📞|phone mobile call
💻🖥⌨🖱|computer laptop keyboard mouse
🔋🔌|battery plug power
💡🔦🕯|light bulb idea flashlight candle
📷📹|camera video
📺📻|tv radio
🔍🔎|search magnifier zoom
🔒🔓🔐🔑🗝|lock key unlock security
🔔🔕|bell notification mute
📚📖📕📗📘📙📓📒|book books read
📝✏✒🖊🖋|pencil pen write note
📌📍📎|pin pushpin paperclip
✂|scissors cut
📦📫📪📬|package mail box
✉📧📨📩|email envelope mail message
💰💵💴💶💷💸💳|money cash dollar credit card pay
💎💍|diamond gem ring
👑|crown king queen
👓🕶|glasses sunglasses
👔👕👖👗👘|clothes shirt pants dress
👟👠👡👢|shoes sneakers heels boots
👜👛🎒|bag purse backpack
🎩🧢🎓|hat cap graduation
🔨🛠🔧⚙|tool hammer wrench gear settings
💊💉🩸🩹|medicine pill syringe blood bandage
🧪🔬🔭|science lab microscope telescope
🚪🛏🛋🚽🚿🛁|door bed couch toilet shower bath
🧹🧺🧼|clean broom laundry soap
🛒|cart shopping
💣|bomb
🔫|gun
⚠🚫⛔|warning forbidden no stop
✅☑✔|check done yes correct
❌❎|cross no wrong
❓❔|question
❗❕‼⁉|exclamation important
➕➖➗✖|plus minus divide multiply math
♻|recycle
🔴🟠🟡🟢🔵🟣⚫⚪🟤|circle color dot
🟥🟧🟨🟩🟦🟪⬛⬜🟫|square color
⬆↗➡↘⬇↙⬅↖|arrow direction
🔃🔄🔁🔂🔀|repeat loop refresh shuffle
▶⏩⏸⏹⏺|play pause stop record
🔊🔉🔈🔇|volume sound speaker mute
🏁🚩🎌🏴🏳|flag
♀♂⚧|gender female male
©®™|copyright trademark
🆕🆒🆓🆗🆘🔝🔜|new cool free ok sos top soon
🔞|adult 18
🏧|atm
🔱|trident
🔰|beginner
";

fn names() -> &'static HashMap<char, &'static str> {
    static N: std::sync::OnceLock<HashMap<char, &'static str>> = std::sync::OnceLock::new();
    N.get_or_init(|| {
        let mut m = HashMap::new();
        for line in NAMES.lines() {
            let Some((chars, words)) = line.split_once('|') else { continue };
            for c in chars.chars().filter(|c| *c != '\u{FE0F}' && *c != '\u{200D}') {
                m.entry(c).or_insert(words);
            }
        }
        m
    })
}

/// Every emoji whose keywords or category contain all the query words (everything when empty).
fn visible(q: &str) -> Vec<(&'static str, Vec<char>)> {
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return categories();
    }
    let names = names();
    let hits: Vec<char> = categories()
        .into_iter()
        .flat_map(|(cat, list)| {
            let words = &words;
            list.into_iter().filter(move |c| {
                let hay = format!("{} {}", names.get(c).copied().unwrap_or(""), cat.to_lowercase());
                words.iter().all(|w| hay.contains(w))
            })
        })
        .collect();
    vec![("Results", hits)]
}

const COLS: usize = 9;

struct PickerState {
    input: Entity<InputState>,
    /// Arrow-key cursor into the visible emoji; only drawn once the keyboard is used.
    sel: usize,
    nav: bool,
    scroll: ScrollHandle,
    _sub: Subscription,
}

/// A 340 × 320 panel: search box, category tabs, then a scrolling emoji grid. State lives as long as
/// the panel keeps being drawn, so it opens fresh and focused. `on_pick` gets the emoji.
pub fn picker(id: &'static str, on_pick: impl Fn(char, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let t = theme(cx).clone();
    let on_pick = Rc::new(on_pick);
    let st = window.use_keyed_state(ElementId::Name(format!("{id}-state").into()), cx, |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search emoji"));
        input.update(cx, |i, cx| i.focus(window, cx));
        let _sub = cx.subscribe(&input, |s: &mut PickerState, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                s.sel = 0;
                s.nav = false;
                s.scroll.set_offset(Default::default());
                cx.notify();
            }
        });
        PickerState { input, sel: 0, nav: false, scroll: ScrollHandle::new(), _sub }
    });
    let (input, sel, nav, scroll) = {
        let s = st.read(cx);
        (s.input.clone(), s.sel, s.nav, s.scroll.clone())
    };
    let query = input.read(cx).value().trim().to_lowercase();
    let searching = !query.is_empty();
    let cats = visible(&query);
    let flat: Rc<Vec<char>> = Rc::new(cats.iter().flat_map(|(_, l)| l.iter().copied()).collect());
    // Child index of each heading / emoji in the grid, for tabs and keyboard reveal.
    let (mut heads, mut item_child) = (Vec::new(), Vec::new());
    let mut body = div().id(ElementId::Name(format!("{id}-grid").into())).flex_1().min_h_0().w_full().flex().flex_col().overflow_y_scroll().track_scroll(&scroll).px_2().pb_2();
    let (mut child, mut n) = (0usize, 0usize);
    for (ci, (name, list)) in cats.iter().enumerate() {
        if !searching {
            heads.push(child);
            child += 1;
            body = body.child(div().id(ElementId::NamedInteger(format!("{id}-cat").into(), ci as u64)).flex_shrink_0().pt_2().pb_1().px_1().type_style(Type::Caption).text_color(t.text_secondary).child(*name));
        }
        for row in list.chunks(COLS) {
            let cells: Vec<AnyElement> = row
                .iter()
                .map(|e| {
                    let (e, f, i) = (*e, on_pick.clone(), n);
                    n += 1;
                    item_child.push(child);
                    let hl = (nav || searching) && i == sel;
                    div()
                        .id(ElementId::NamedInteger(format!("{id}-e").into(), i as u64))
                        .size(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(radius::MD)
                        .cursor_pointer()
                        .bg(gpui_kit::hsla(0., 0., 0.5, if hl { 0.15 } else { 0. }))
                        .hover(|s| s.bg(gpui_kit::hsla(0., 0., 0.5, 0.15)))
                        .on_click(move |_, window, cx| f(e, window, cx))
                        .child(emoji_image(e, 26., cx))
                        .into_any_element()
                })
                .collect();
            child += 1;
            body = body.child(div().flex_shrink_0().flex().flex_row().children(cells));
        }
    }
    if flat.is_empty() {
        body = body.child(div().pt_6().flex().justify_center().type_style(Type::Callout).text_color(t.text_secondary).child("No emoji found"));
    }
    let search_box = div()
        .mx_2()
        .mt_2()
        .h(px(34.))
        .px_3()
        .flex_shrink_0()
        .rounded(radius::FULL)
        .bg(t.surface2)
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .type_style(Type::Body)
        .text_color(t.text)
        .child(ui::icon("search", 16., t.text_secondary))
        .child(div().flex_1().min_w_0().child(Input::new(&input)));
    let tabs = (!searching).then(|| {
        div().flex_shrink_0().flex().flex_row().px_2().pt_1().gap_1().children(cats.iter().enumerate().map(|(ci, (_, list))| {
            let (scroll, at) = (scroll.clone(), heads[ci]);
            div()
                .id(ElementId::NamedInteger(format!("{id}-tab").into(), ci as u64))
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::MD)
                .cursor_pointer()
                .hover(|s| s.bg(gpui_kit::hsla(0., 0., 0.5, 0.15)))
                .on_click(move |_, _, _| scroll.scroll_to_top_of_item(at))
                .child(emoji_image(list[0], 20., cx))
        }))
    });
    let item_child = Rc::new(item_child);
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
        .capture_key_down(move |e, window, cx| {
            let k = &e.keystroke;
            if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
                return;
            }
            match k.key.as_str() {
                // First Esc clears the search; with nothing to clear it falls through and closes.
                "escape" if searching => {
                    input.update(cx, |i, cx| i.set_value("", window, cx));
                    cx.stop_propagation();
                }
                // Left/Right belong to the search caret once something is typed.
                key @ ("left" | "right" | "up" | "down") if !flat.is_empty() && !(matches!(key, "left" | "right") && !input.read(cx).value().is_empty()) => {
                    let last = flat.len() - 1;
                    let to = match key {
                        "left" => sel.saturating_sub(1),
                        "right" => (sel + 1).min(last),
                        "up" => sel.saturating_sub(COLS),
                        _ => (sel + COLS).min(last),
                    };
                    st.update(cx, |s, cx| {
                        s.sel = to;
                        s.nav = true;
                        s.scroll.scroll_to_item(item_child[to]);
                        cx.notify();
                    });
                    cx.stop_propagation();
                }
                "enter" => {
                    if let Some(&c) = flat.get(sel) {
                        on_pick(c, window, cx);
                    }
                    cx.stop_propagation();
                }
                _ => {}
            }
        })
        .child(search_box)
        .children(tabs)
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
