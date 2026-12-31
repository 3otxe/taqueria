//! Color emoji as images, from Apple Color Emoji.

use super::ffi;

pub struct Renderer;

impl Renderer {
    pub fn new() -> Option<Renderer> {
        Some(Renderer)
    }

    /// `emoji` drawn in a `side × side` px square, BGRA premultiplied. `None` if there's no glyph.
    pub fn render(&self, emoji: &str, side: u32) -> Option<Vec<u8>> {
        let mut len = 0;
        let buf = ffi::bytes(unsafe { ffi::taq_emoji(ffi::c(emoji).as_ptr(), side.clamp(8, 256), &mut len) }, len)?;
        buf.chunks_exact(4).any(|p| p[3] != 0).then_some(buf)
    }
}

/// One-off render.
pub fn render(emoji: &str, side: u32) -> Option<Vec<u8>> {
    Renderer.render(emoji, side)
}
