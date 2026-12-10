//! Image cache: procedural images (mock) or Instagram CDN photos (live), produced on workers at
//! display size and LRU-evicted under a byte budget.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    sync::{Arc, OnceLock, RwLock},
};

use gpui_kit::{App, AppContext as _, Context, Entity, Global, RenderImage};

/// Generated images are rounded up to this many device pixels so tiny resizes reuse entries.
const BUCKET: u32 = 32;
/// Texture/memory budget for generated images (4 bytes per pixel).
const BUDGET_BYTES: usize = 32 * 1024 * 1024;
/// At most this many generations in flight; extra requests wait for the next frame's ask.
const MAX_IN_FLIGHT: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ImageKey {
    pub seed: u64,
    pub w: u32,
    pub h: u32,
}

impl ImageKey {
    /// Key for an image displayed at `w × h` logical px on a display with `scale` factor.
    pub fn new(seed: u64, w: f32, h: f32, scale: f32) -> Self {
        let q = |v: f32| (((v * scale).ceil() as u32).div_ceil(BUCKET) * BUCKET).max(BUCKET);
        Self { seed, w: q(w), h: q(h) }
    }
}

struct Entry {
    image: Arc<RenderImage>,
    last_used: u64,
}

pub struct ImageCache {
    entries: HashMap<ImageKey, Entry>,
    pending: HashMap<ImageKey, ()>,
    bytes: usize,
    clock: u64,
}

#[derive(Clone)]
pub struct Images(pub Entity<ImageCache>);
impl Global for Images {}

pub fn init(cx: &mut App) {
    let cache = cx.new(|_| ImageCache { entries: HashMap::new(), pending: HashMap::new(), bytes: 0, clock: 0 });
    cx.set_global(Images(cache));
}

/// Remote images are addressed by a seed like procedural ones; this maps seeds to their URL.
fn urls() -> &'static RwLock<HashMap<u64, String>> {
    static URLS: OnceLock<RwLock<HashMap<u64, String>>> = OnceLock::new();
    URLS.get_or_init(Default::default)
}

/// Seed for a remote image. The top bit is set so it can never collide with a procedural seed.
pub fn url_seed(url: &str) -> u64 {
    // CDN links re-sign (oh=, oe=, _nc_*) on every fetch: key on the path and the size (`stp`) so a
    // refresh keeps the same image instead of flashing grey while it downloads again.
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let stp = query.split('&').find(|kv| kv.starts_with("stp=")).unwrap_or("");
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (path, stp).hash(&mut h);
    let seed = h.finish() | 1 << 63;
    // The newest signature, for the next download.
    urls().write().unwrap().insert(seed, url.to_owned());
    seed
}

/// Download, decode and cover-crop a CDN photo to exactly `w × h`; neutral grey on failure.
/// shortcut: each display size downloads again and the download blocks an executor thread; cache the
/// encoded bytes per URL and use a dedicated download pool if many sizes or slow networks show up.
fn remote(url: &str, w: u32, h: u32) -> Vec<u8> {
    let decoded = net::cdn::get(url).ok().and_then(|bytes| image::load_from_memory(&bytes).ok());
    match decoded {
        Some(img) => fit(img, w, h).into_raw(),
        None => [38u8, 38, 38, 255].repeat((w * h) as usize),
    }
}

/// Fill `w × h`. Close aspect ratios are cover-cropped; a clearly different shape (a square frame in a
/// 9:16 story) is shown whole, centred over a dimmed, blurred copy of itself, as Instagram does.
fn fit(img: image::DynamicImage, w: u32, h: u32) -> image::RgbaImage {
    use image::imageops::{FilterType, overlay};
    let (iw, ih) = (img.width().max(1) as f32, img.height().max(1) as f32);
    let off = (iw / ih) / (w as f32 / h as f32);
    if (0.85..=1.0 / 0.85).contains(&off) {
        return img.resize_to_fill(w, h, FilterType::Triangle).into_rgba8();
    }
    // Cheap blur: shrink to a few dozen pixels, then scale back up.
    let mut bg = img.resize_to_fill((w / 24).max(2), (h / 24).max(2), FilterType::Triangle).resize_exact(w, h, FilterType::Triangle).into_rgba8();
    for px in bg.pixels_mut() {
        for c in &mut px.0[..3] {
            *c = (*c as f32 * 0.55) as u8;
        }
    }
    let fg = img.resize(w, h, FilterType::Triangle).into_rgba8();
    overlay(&mut bg, &fg, ((w - fg.width()) / 2) as i64, ((h - fg.height()) / 2) as i64);
    bg
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn square_in_story_is_contained_not_cropped() {
        // A white square with a black 1 px border: a cover crop would cut the left/right borders off.
        let mut sq = image::RgbaImage::from_pixel(100, 100, image::Rgba([255, 255, 255, 255]));
        for i in 0..100 {
            for (x, y) in [(0, i), (99, i), (i, 0), (i, 99)] {
                sq.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let out = fit(image::DynamicImage::ImageRgba8(sq.clone()), 90, 160);
        assert_eq!((out.width(), out.height()), (90, 160));
        // Whole square scaled to 90×90, centred vertically: rows 35..125, full width visible.
        assert_eq!(out.get_pixel(45, 80).0, [255, 255, 255, 255], "centre is the photo");
        assert!(out.get_pixel(45, 10).0[0] < 200, "top band is the dimmed background, not the photo");
        // A close ratio (4:5 into 3:4) still cover-crops edge to edge.
        let close = fit(image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(80, 100, image::Rgba([255, 255, 255, 255]))), 75, 100);
        assert_eq!(close.get_pixel(37, 2).0, [255, 255, 255, 255]);
    }
}

/// Returns the image if ready, otherwise schedules generation on a worker (never decodes on the UI thread).
pub fn get(key: ImageKey, cx: &mut App) -> Option<Arc<RenderImage>> {
    let cache = cx.global::<Images>().0.clone();
    cache.update(cx, |c, cx| c.get(key, cx))
}

impl ImageCache {
    fn get(&mut self, key: ImageKey, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        self.clock += 1;
        if let Some(e) = self.entries.get_mut(&key) {
            e.last_used = self.clock;
            return Some(e.image.clone());
        }
        if self.pending.contains_key(&key) || self.pending.len() >= MAX_IN_FLIGHT {
            return None;
        }
        self.pending.insert(key, ());
        let url = urls().read().unwrap().get(&key.seed).cloned();
        let job = cx.background_executor().spawn(async move {
            let rgba = match url {
                Some(url) => remote(&url, key.w, key.h),
                None => mock::render_gradient(key.seed, key.w, key.h),
            };
            let buf = ui::assets::RgbaImage::from_raw(key.w, key.h, rgba).expect("buffer size matches");
            ui::assets::rgba_to_render_image(buf)
        });
        cx.spawn(async move |this, cx| {
            let image = job.await;
            this.update(cx, |c, cx| {
                c.pending.remove(&key);
                c.bytes += (key.w * key.h * 4) as usize;
                c.entries.insert(key, Entry { image, last_used: c.clock });
                c.evict(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        None
    }

    fn evict(&mut self, cx: &mut Context<Self>) {
        while self.bytes > BUDGET_BYTES {
            let Some((&key, _)) = self.entries.iter().min_by_key(|(_, e)| e.last_used) else { break };
            let e = self.entries.remove(&key).expect("key from iter");
            self.bytes -= (key.w * key.h * 4) as usize;
            // Frees the GPU atlas tile too.
            cx.drop_image(e.image, None);
        }
    }
}
