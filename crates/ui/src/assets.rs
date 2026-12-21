//! Embedded fonts and icons (emoji: `crate::emoji`).

use std::{borrow::Cow, sync::Arc};

use gpui_kit::{App, AssetSource, RenderImage, Result, SharedString};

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

/// Registers the bundled fonts (DM Sans Taqueria for the new interface, DM Sans / DM Mono for classic).
pub fn register_fonts(cx: &mut App) {
    // One at a time: a damaged file is skipped (its text falls back to a system font) instead of
    // taking every font, and the app, down with it.
    for (path, bytes) in ASSETS.iter().filter(|(p, _)| p.starts_with("fonts/") && p.ends_with(".ttf")) {
        if let Err(e) = cx.text_system().add_fonts(vec![Cow::Borrowed(*bytes)]) {
            eprintln!("[fonts] skipped {path}: {e}");
        }
    }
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
