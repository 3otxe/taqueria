//! Wrapped text with Apple emoji drawn as inline images.
//!
//! GPUI's DirectWrite path only rasterizes COLR color glyphs, so each emoji is replaced by an
//! EM SPACE placeholder (1em wide, in DM Sans' latin subset) and the PNG is painted over the
//! placeholder's position once the text has been laid out. Wrapping and measuring stay native.

use std::sync::Arc;

use crate::zoom::px;
use gpui_kit::{
    App, Bounds, Corners, Element, ElementId, GlobalElementId, HighlightStyle, Hsla, InspectorElementId,
    LayoutId, Pixels, RenderImage, SharedString, StyledText, Window, point, size,
};

use crate::assets::{EmojiImages, has_emoji};

const PLACEHOLDER: char = '\u{2003}';
/// Emoji are drawn slightly larger than 1em, like native color emoji.
const EMOJI_SCALE: f32 = 1.18;

pub struct EmojiText {
    text: StyledText,
    /// (byte index of placeholder, emoji)
    emoji: Vec<(usize, char)>,
    /// (source byte index, bytes dropped there) from emoji substitution, to map source ranges.
    shifts: Vec<(usize, usize)>,
    /// Styled runs in output byte ranges; applied together at layout (StyledText keeps only one set).
    highlights: Vec<(std::ops::Range<usize>, HighlightStyle)>,
}

/// Prepare text for display: emoji become placeholders. Cheap enough to call per render.
pub fn emoji_text(source: impl AsRef<str>) -> EmojiText {
    let source = source.as_ref();
    let mut out = String::with_capacity(source.len());
    let mut emoji = Vec::new();
    let mut shifts = Vec::new();
    for (i, ch) in source.char_indices() {
        if ch == '\u{fe0f}' {
            shifts.push((i, ch.len_utf8()));
            continue;
        }
        if has_emoji(ch) {
            emoji.push((out.len(), ch));
            shifts.push((i, ch.len_utf8() - PLACEHOLDER.len_utf8()));
            out.push(PLACEHOLDER);
        } else {
            out.push(ch);
        }
    }
    EmojiText { text: StyledText::new(SharedString::from(out)), emoji, shifts, highlights: Vec::new() }
}

impl EmojiText {
    /// Semibold for the first `len` bytes (e.g. a username before a caption), wrapping as one run.
    /// The prefix must not contain emoji, so its byte range is unchanged by placeholder substitution.
    pub fn bold_prefix(mut self, len: usize) -> Self {
        self.highlights.push((0..len, HighlightStyle { font_weight: Some(gpui_kit::FontWeight::SEMIBOLD), ..Default::default() }));
        self
    }

    /// Colour a byte range of the source text (e.g. a trailing "… more" in secondary).
    /// Must not overlap other styled ranges.
    pub fn color_range(mut self, range: std::ops::Range<usize>, color: Hsla) -> Self {
        let map = |ix: usize| ix - self.shifts.iter().take_while(|(at, _)| *at < ix).map(|(_, n)| n).sum::<usize>();
        let range = map(range.start)..map(range.end);
        self.highlights.push((range, HighlightStyle { color: Some(color), ..Default::default() }));
        self
    }
}

/// Splits text into "only emoji" (rendered big) vs normal.
pub fn emoji_only(source: &str) -> Option<Vec<char>> {
    let chars: Vec<char> = source.chars().filter(|c| *c != '\u{fe0f}' && !c.is_whitespace()).collect();
    (!chars.is_empty() && chars.len() <= 3 && chars.iter().all(|c| has_emoji(*c))).then_some(chars)
}

impl Element for EmojiText {
    type RequestLayoutState = ();
    type PrepaintState = Vec<(Bounds<Pixels>, Arc<RenderImage>)>;

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        if !self.highlights.is_empty() {
            let mut runs = std::mem::take(&mut self.highlights);
            runs.sort_by_key(|(r, _)| r.start);
            self.text = std::mem::replace(&mut self.text, StyledText::new("")).with_highlights(runs);
        }
        self.text.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.text.prepaint(id, inspector_id, bounds, state, window, cx);
        if self.emoji.is_empty() {
            return Vec::new();
        }
        let Some(images) = cx.try_global::<EmojiImages>() else { return Vec::new() };
        let layout = self.text.layout();
        let line_height = layout.line_height();
        let em = window.text_style().font_size.to_pixels(window.rem_size());
        let side = em * EMOJI_SCALE;
        self.emoji
            .iter()
            .filter_map(|(ix, ch)| {
                let pos = layout.position_for_index(*ix)?;
                let Some(img) = images.get(*ch).cloned() else {
                    if let Some(request) = crate::assets::EMOJI_REQUEST.get() {
                        request(*ch);
                    }
                    return None;
                };
                let origin = point(pos.x + (em - side) / 2., pos.y + (line_height - side) / 2.);
                Some((Bounds::new(origin, size(side, side)), img))
            })
            .collect()
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        images: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text.paint(id, inspector_id, bounds, state, &mut (), window, cx);
        for (b, img) in images.drain(..) {
            window.paint_image(b, b, Corners::all(px(0.)), img, 0, false).ok();
        }
    }
}

#[test]
fn color_range_maps_past_emoji() {
    // No emoji table in tests, so only variation selectors shift: "a\u{fe0f}b more" drops 3 bytes.
    let t = emoji_text("a\u{fe0f}b more").color_range(5..10, gpui_kit::black());
    assert_eq!(t.highlights[0].0, 2..7);
}
