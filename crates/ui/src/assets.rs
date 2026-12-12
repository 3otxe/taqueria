//! Embedded fonts, icons and emoji; registers fonts and decodes emoji off the UI thread.

use std::{borrow::Cow, collections::HashMap, sync::Arc};

use gpui_kit::{App, AssetSource, Global, RenderImage, Result, SharedString};

include!(concat!(env!("OUT_DIR"), "/assets_table.rs"));

/// Lumen's own asset source: everything is compiled in, nothing touches disk or network.
pub struct LumenAssets;

impl AssetSource for LumenAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ASSETS.iter().find(|(p, _)| *p == path).map(|(_, b)| Cow::Borrowed(*b)))
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ASSETS.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| SharedString::from(*p)).collect())
    }
}

pub fn icon_path(name: &str) -> SharedString {
    SharedString::from(format!("icons/{name}.svg"))
}

/// Registers DM Sans / DM Mono with the text system.
pub fn register_fonts(cx: &mut App) {
    let fonts = ASSETS
        .iter()
        .filter(|(p, _)| p.starts_with("fonts/") && p.ends_with(".ttf"))
        .map(|(_, b)| Cow::Borrowed(*b))
        .collect();
    cx.text_system().add_fonts(fonts).expect("bundled fonts must load");
}

/// Decoded Apple emoji, keyed by codepoint.
#[derive(Default)]
pub struct EmojiImages(pub HashMap<char, Arc<RenderImage>>);
impl Global for EmojiImages {}

impl EmojiImages {
    pub fn get(&self, ch: char) -> Option<&Arc<RenderImage>> {
        self.0.get(&ch)
    }
}

/// Is this char in the bundled emoji pack?
/// Asks the app to render an emoji that isn't bundled (Windows draws it; the result lands in
/// `EmojiImages`). Set once by the app at startup.
pub static EMOJI_REQUEST: std::sync::OnceLock<Box<dyn Fn(char) + Send + Sync>> = std::sync::OnceLock::new();

/// Bundled, or a pictograph Windows can draw (rendered on demand via `EMOJI_REQUEST`).
pub fn has_emoji(ch: char) -> bool {
    bundled_emoji(ch) || (ch as u32) >= 0x1F000 || (0x2600..=0x27BF).contains(&(ch as u32))
}

fn bundled_emoji(ch: char) -> bool {
    static SET: std::sync::OnceLock<std::collections::HashSet<char>> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        ASSETS
            .iter()
            .filter_map(|(p, _)| p.strip_prefix("emoji/")?.strip_suffix(".png"))
            .filter_map(|hex| char::from_u32(u32::from_str_radix(hex, 16).ok()?))
            .collect()
    })
    .contains(&ch)
}

/// Decode the emoji pack on a worker, then install it as a global.
pub fn load_emoji(cx: &mut App) {
    cx.set_global(EmojiImages::default());
    let task = cx.background_executor().spawn(async move {
        let mut map = HashMap::new();
        for (path, bytes) in ASSETS.iter().filter(|(p, _)| p.starts_with("emoji/")) {
            let hex = path.trim_start_matches("emoji/").trim_end_matches(".png");
            let Some(ch) = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32) else { continue };
            if let Some(img) = decode_png(bytes) {
                map.insert(ch, img);
            }
        }
        map
    });
    cx.spawn(async move |cx| {
        let map = task.await;
        cx.update(|cx| {
            // Keep emoji Windows rendered while the bundled set was decoding.
            cx.default_global::<EmojiImages>().0.extend(map);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// PNG bytes → BGRA RenderImage. Call only from a background thread.
pub fn decode_png(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let rgba = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.into_rgba8();
    Some(rgba_to_render_image(rgba))
}

/// RGBA buffer → BGRA RenderImage (GPUI's atlas format).
pub fn rgba_to_render_image(mut rgba: image::RgbaImage) -> Arc<RenderImage> {
    for px in rgba.pixels_mut() {
        px.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(rgba)]))
}

/// Already-BGRA pixels (video frames) straight into an image; `None` if the size doesn't match.
pub fn bgra_to_render_image(width: u32, height: u32, bgra: Vec<u8>) -> Option<Arc<RenderImage>> {
    let buf = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buf)])))
}

pub use image::RgbaImage;
