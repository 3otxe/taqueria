//! Design tokens (contrast-checked).

use gpui_kit::{App, BoxShadow, Global, Hsla, Pixels, px, rgb, rgba};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Dark,
    Light,
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub mode: Mode,
    pub bg_window: Hsla,
    pub bg_app: Hsla,
    pub surface1: Hsla,
    pub surface2: Hsla,
    pub surface3: Hsla,
    /// Never a text background (skeletons, pressed fills only).
    pub surface4: Hsla,
    pub overlay_hover: Hsla,
    pub overlay_press: Hsla,
    pub scrim: Hsla,
    pub border_subtle: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    /// Inner top highlight for raised surfaces (bevel).
    pub highlight: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub text_disabled: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub bubble_out: Hsla,
    pub bubble_out_press: Hsla,
    pub on_accent: Hsla,
    pub heart: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    /// pastels: rose → peach → butter → lilac.
    pub ring_story: [Hsla; 4],
    pub ring_seen: Hsla,
    pub shadow_drop: [Hsla; 3],
}

impl Global for Theme {}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}
fn ca(hex_rgba: u32) -> Hsla {
    rgba(hex_rgba).into()
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            mode: Mode::Dark,
            bg_window: c(0x0e0e0d),
            bg_app: c(0x121211),
            surface1: c(0x181817),
            surface2: c(0x1f1f1d),
            surface3: c(0x272725),
            surface4: c(0x30302d),
            overlay_hover: ca(0xffffff0a),
            overlay_press: ca(0xffffff12),
            scrim: ca(0x000000b3),
            border_subtle: ca(0xffffff0d),
            border: ca(0xffffff17),
            border_strong: ca(0xffffff26),
            highlight: ca(0xffffff0d),
            text: c(0xf2f1ee),
            text_secondary: c(0xb3b1ab),
            text_tertiary: c(0x989790),
            text_disabled: c(0x4d4c48),
            accent: c(0x3d8bff),
            accent_hover: c(0x5a9cff),
            bubble_out: c(0x2563eb),
            bubble_out_press: c(0x1d4fd0),
            on_accent: c(0xffffff),
            heart: c(0xff3b5c),
            success: c(0x2fcf7d),
            warning: c(0xffbe3d),
            danger: c(0xff5a4e),
            ring_story: [c(0xffd600), c(0xff7a00), c(0xff0169), c(0xd300c5)],
            ring_seen: c(0x2b3036),
            shadow_drop: [ca(0x00000052), ca(0x0000003d), ca(0x00000066)],
        }
    }

    pub fn light() -> Self {
        Self {
            mode: Mode::Light,
            bg_window: c(0xf3f2ef),
            bg_app: c(0xfbfaf9),
            surface1: c(0xf6f5f2),
            surface2: c(0xffffff),
            surface3: c(0xffffff),
            surface4: c(0xefeeea),
            overlay_hover: ca(0x0000000a),
            overlay_press: ca(0x00000012),
            scrim: ca(0x00000066),
            border_subtle: ca(0x0000000d),
            border: ca(0x00000017),
            border_strong: ca(0x00000029),
            highlight: ca(0xffffff99),
            text: c(0x1c1b1a),
            text_secondary: c(0x4f4c48),
            text_tertiary: c(0x6e6b66),
            text_disabled: c(0xc2c0bb),
            accent: c(0x1d5fd6),
            accent_hover: c(0x1f6fe5),
            bubble_out: c(0x2563eb),
            bubble_out_press: c(0x1d4fd0),
            on_accent: c(0xffffff),
            heart: c(0xf0284a),
            success: c(0x1f9d5c),
            warning: c(0xb7791f),
            danger: c(0xd93a2f),
            ring_story: [c(0xffd600), c(0xff7a00), c(0xff0169), c(0xd300c5)],
            ring_seen: c(0xdbdfe4),
            shadow_drop: [ca(0x0000000f), ca(0x0000000a), ca(0x0000000f)],
        }
    }

    pub fn toggled(&self) -> Self {
        match self.mode {
            Mode::Dark => Self::light(),
            Mode::Light => Self::dark(),
        }
    }

    /// Card: 1px ring + tight drop.
    pub fn e1(&self) -> Vec<BoxShadow> {
        vec![ring(self.border), drop(0., 1., 2., 0., self.shadow_drop[0])]
    }
    /// Popover / menu / toast.
    pub fn e2(&self) -> Vec<BoxShadow> {
        vec![
            ring(self.border),
            inner_top(self.highlight),
            drop(0., 4., 8., -4., self.shadow_drop[1]),
            drop(0., 16., 24., -8., self.shadow_drop[2]),
        ]
    }
    /// Palette / story chrome.
    pub fn e3(&self) -> Vec<BoxShadow> {
        vec![
            ring(self.border_strong),
            inner_top(self.highlight),
            drop(0., 8., 16., -4., self.shadow_drop[1]),
            drop(0., 24., 32., -8., self.shadow_drop[2]),
        ]
    }
}

fn drop(x: f32, y: f32, blur: f32, spread: f32, color: Hsla) -> BoxShadow {
    BoxShadow::new(px(x), px(y), color).blur_radius(px(blur)).spread_radius(px(spread))
}
fn ring(color: Hsla) -> BoxShadow {
    drop(0., 0., 0., 1., color)
}
fn inner_top(color: Hsla) -> BoxShadow {
    drop(0., 1., 0., 0., color).inset()
}

pub fn theme(cx: &App) -> &Theme {
    cx.global::<Theme>()
}

/// Radii.
pub mod radius {
    use super::*;
    pub const XS: Pixels = px(4.);
    pub const SM: Pixels = px(6.);
    pub const MD: Pixels = px(8.);
    pub const LG: Pixels = px(12.);
    pub const XL: Pixels = px(16.);
    pub const XXL: Pixels = px(24.);
    pub const BUBBLE: Pixels = px(18.);
    pub const BUBBLE_INNER: Pixels = px(6.);
    pub const FULL: Pixels = px(9999.);
}
