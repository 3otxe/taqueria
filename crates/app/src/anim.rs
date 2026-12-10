//! Animated GIFs and stickers in chats. Instagram sends them as animated WebP; the frames are
//! decoded once (scaled down, capped) into a multi-frame image, which GPUI's `img` plays itself.
//! At most two decodes run at a time so the shared thread pool stays free for everything else.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use gpui_kit::{App, Global, RenderImage};

const MAX_FRAMES: usize = 150;
const IN_FLIGHT: usize = 2;

#[derive(Default)]
struct Anims {
    /// `None`: tried and couldn't decode (fall back to the still).
    done: HashMap<String, Option<Arc<RenderImage>>>,
    pending: HashSet<String>,
    queue: Vec<(String, u32)>,
}
impl Global for Anims {}

/// The animation for `url` drawn about `side` px wide, once decoded; `None` meanwhile (show the
/// still) or if it isn't an animated WebP.
pub fn get(url: &str, side: u32, cx: &mut App) -> Option<Arc<RenderImage>> {
    let a = cx.default_global::<Anims>();
    if let Some(done) = a.done.get(url) {
        return done.clone();
    }
    if a.pending.insert(url.to_owned()) {
        a.queue.push((url.to_owned(), side));
        pump(cx);
    }
    None
}

fn pump(cx: &mut App) {
    let a = cx.default_global::<Anims>();
    let running = a.pending.len() - a.queue.len();
    if running >= IN_FLIGHT || a.queue.is_empty() {
        return;
    }
    let (url, side) = a.queue.remove(0);
    cx.spawn(async move |cx| {
        let u = url.clone();
        let image = cx.background_executor().spawn(async move { decode(&u, side) }).await;
        cx.update(|cx| {
            let a = cx.default_global::<Anims>();
            a.pending.remove(&url);
            a.done.insert(url, image.map(Arc::new));
            pump(cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

fn decode(url: &str, side: u32) -> Option<RenderImage> {
    use image::AnimationDecoder;
    let bytes = net::cdn::get(url).ok()?;
    let decoder = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let mut frames = smallvec::SmallVec::<[image::Frame; 1]>::new();
    for frame in decoder.into_frames().take(MAX_FRAMES) {
        let frame = frame.ok()?;
        let delay = frame.delay();
        let mut buf = frame.into_buffer();
        let (w, h) = buf.dimensions();
        let scale = (side as f32 / w.max(h) as f32).min(1.0);
        if scale < 1.0 {
            buf = image::imageops::resize(&buf, ((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1), image::imageops::FilterType::Triangle);
        }
        // GPUI images are BGRA.
        for px in buf.pixels_mut() {
            px.0.swap(0, 2);
        }
        frames.push(image::Frame::from_parts(buf, 0, 0, delay));
    }
    // A single frame isn't an animation: keep the still.
    (frames.len() > 1).then(|| RenderImage::new(frames))
}
