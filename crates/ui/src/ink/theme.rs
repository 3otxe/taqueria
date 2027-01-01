//! Themes are generated, not hand-listed (Linear's method): a `Spec` of mode, base, accent and
//! contrast is turned into every token in OKLCH, so any base and any accent stay in tune, and a
//! new preset is one line. Switching themes crossfades every token over 240 ms.

use std::{
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU32, Ordering},
    },
    time::Instant,
};

use gpui_kit::{Hsla, Rgba};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Dark,
    Light,
}

/// Surface family: (label, hue, chroma). Graphite is neutral like Zeron; the rest lean a little.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    Graphite,
    Warm,
    Midnight,
    Forest,
}

impl Base {
    pub const ALL: [Base; 4] = [Base::Graphite, Base::Warm, Base::Midnight, Base::Forest];
    fn tint(self) -> (f32, f32) {
        match self {
            Base::Graphite => (0., 0.),
            Base::Warm => (70., 0.008),
            Base::Midnight => (265., 0.022),
            Base::Forest => (160., 0.014),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Base::Graphite => "Graphite",
            Base::Warm => "Warm",
            Base::Midnight => "Midnight",
            Base::Forest => "Forest",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Base::Graphite => "graphite",
            Base::Warm => "warm",
            Base::Midnight => "midnight",
            Base::Forest => "forest",
        }
    }
}

/// Windows' accent colour as 0xRRGGBB, kept current by [`set_windows_accent`].
static WINDOWS_ACCENT: AtomicU32 = AtomicU32::new(0x0078d4);

/// Windows' accent changed (or was first read). `true` if it's a new colour.
pub fn set_windows_accent(rgb: u32) -> bool {
    WINDOWS_ACCENT.swap(rgb, Ordering::Relaxed) != rgb
}

/// Accents share one lightness and chroma (Zeron's family): only the hue changes. Windows' brings
/// its own hue and chroma, at the family's lightness so text on it always reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    /// Follows Windows' accent, live.
    Windows,
    Orange,
    Salsa,
    Amber,
    Green,
    Cyan,
    Blue,
    Violet,
    Pink,
}

impl Accent {
    pub const ALL: [Accent; 9] = [Accent::Windows, Accent::Orange, Accent::Salsa, Accent::Amber, Accent::Green, Accent::Cyan, Accent::Blue, Accent::Violet, Accent::Pink];
    /// (hue, chroma).
    fn hc(self) -> (f32, f32) {
        match self {
            Accent::Windows => match hue_chroma(WINDOWS_ACCENT.load(Ordering::Relaxed)) {
                // A grey accent has no hue of its own: what needs one (story rings) gets Orange's.
                (_, c) if c < 0.01 => (48., c),
                hc => hc,
            },
            Accent::Orange => (48., 0.13),
            Accent::Salsa => (33., 0.18),
            Accent::Amber => (78., 0.13),
            Accent::Green => (152., 0.12),
            Accent::Cyan => (205., 0.10),
            Accent::Blue => (255., 0.13),
            Accent::Violet => (300., 0.10),
            Accent::Pink => (350., 0.13),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Accent::Windows => "Windows",
            Accent::Orange => "Orange",
            Accent::Salsa => "Salsa",
            Accent::Amber => "Amber",
            Accent::Green => "Green",
            Accent::Cyan => "Cyan",
            Accent::Blue => "Blue",
            Accent::Violet => "Violet",
            Accent::Pink => "Pink",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Accent::Windows => "windows",
            Accent::Orange => "orange",
            Accent::Salsa => "salsa",
            Accent::Amber => "amber",
            Accent::Green => "green",
            Accent::Cyan => "cyan",
            Accent::Blue => "blue",
            Accent::Violet => "violet",
            Accent::Pink => "pink",
        }
    }
    /// The accent's own swatch colour (dark-mode value), for pickers.
    pub fn swatch(self) -> Hsla {
        let (h, c) = self.hc();
        oklch(0.70, c, h, 1.)
    }
}

/// What Windows draws behind the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Solid,
    Mica,
    MicaAlt,
    Acrylic,
    Glass,
    Frosted,
    /// The Mac's Liquid Glass under the rail, search and Messages button, over a light blur.
    Liquid,
}

impl Effect {
    pub const ALL: [Effect; 7] = [Effect::Solid, Effect::Liquid, Effect::Mica, Effect::MicaAlt, Effect::Acrylic, Effect::Glass, Effect::Frosted];
    pub fn label(self) -> &'static str {
        match self {
            Effect::Solid => "Solid",
            Effect::Mica => "Mica",
            Effect::MicaAlt => "Mica Alt",
            Effect::Acrylic => "Acrylic",
            Effect::Glass => "Glass",
            Effect::Frosted => "Frosted",
            Effect::Liquid => "Liquid Glass",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Effect::Solid => "solid",
            Effect::Mica => "mica",
            Effect::MicaAlt => "mica_alt",
            Effect::Acrylic => "acrylic",
            Effect::Glass => "glass",
            Effect::Frosted => "frosted",
            Effect::Liquid => "liquid",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Effect::Solid => "A plain background.",
            Effect::Mica => "Tinted by your wallpaper while the window is focused.",
            Effect::MicaAlt => "A stronger wallpaper tint while the window is focused.",
            Effect::Acrylic => "Blurs what's behind while the window is focused.",
            Effect::Glass => "Blurs what's behind, lightly tinted.",
            Effect::Frosted => "Blurs what's behind, strongly tinted.",
            Effect::Liquid => "Apple's glass on the sidebar, search and Messages button.",
        }
    }
    /// How much of the window's own colour lies over the effect. Windows tints its materials itself.
    fn tint(self, dark: bool) -> f32 {
        match self {
            Effect::Solid => 1.,
            Effect::Mica | Effect::MicaAlt | Effect::Acrylic => 0.,
            Effect::Glass => if dark { 0.31 } else { 0.40 },
            Effect::Frosted => if dark { 0.69 } else { 0.75 },
            Effect::Liquid => if dark { 0.46 } else { 0.5 },
        }
    }
}

/// Which parts of the window let the effect show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeeThrough {
    Everything,
    /// The title bar, rail, chat list and side columns; pages and the open chat stay solid.
    Shell,
    /// Only the title bar and rail.
    Frame,
}

impl SeeThrough {
    pub const ALL: [SeeThrough; 3] = [SeeThrough::Everything, SeeThrough::Shell, SeeThrough::Frame];
    pub fn label(self) -> &'static str {
        match self {
            SeeThrough::Everything => "Everything",
            SeeThrough::Shell => "Outer shell",
            SeeThrough::Frame => "Frame only",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            SeeThrough::Everything => "everything",
            SeeThrough::Shell => "shell",
            SeeThrough::Frame => "frame",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            SeeThrough::Everything => "The whole window. Menus and dialogs stay solid.",
            SeeThrough::Shell => "The title bar, rail, chat list and side columns.",
            SeeThrough::Frame => "Just the title bar and rail.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub mode: Mode,
    pub base: Base,
    pub accent: Accent,
    /// 0 = soft, 1 = high contrast (text tiers, hairlines, washes all firm up).
    pub contrast: f32,
    pub effect: Effect,
    pub see_through: SeeThrough,
}

impl Default for Spec {
    fn default() -> Self {
        Self { mode: Mode::Dark, base: Base::Graphite, accent: Accent::Orange, contrast: 0.5, effect: Effect::Solid, see_through: SeeThrough::Shell }
    }
}

macro_rules! ink_struct {
    ($($(#[$m:meta])* $f:ident),* $(,)?) => {
        /// Every colour the new interface draws. Generated from a [`Spec`]; never written by hand.
        #[derive(Clone, Debug)]
        pub struct Ink {
            pub mode: Mode,
            $($(#[$m])* pub $f: Hsla,)*
            pub ring_story: [Hsla; 3],
        }
        impl Ink {
            /// Per-token blend, for theme crossfades.
            fn lerp(a: &Ink, b: &Ink, t: f32) -> Ink {
                Ink { mode: if t < 0.5 { a.mode } else { b.mode }, $($f: mix(a.$f, b.$f, t),)* ring_story: [0, 1, 2].map(|k| mix(a.ring_story[k], b.ring_story[k], t)) }
            }
        }
    };
}

ink_struct! {
    /// Title bar, rail, list column.
    window,
    /// Main column card, one step nearer.
    page,
    /// What's painted for them, see-through where the window effect shows (`window` and `page`
    /// stay opaque: rings, fades and contrast are worked out from those). Behind everything:
    backdrop,
    /// The chat list; side columns (notifications, chat details).
    list, side,
    /// Page and chat cards; the message bar on one.
    card, bar,
    /// Raised block / incoming bubble, chips / strongest fill.
    wash1, wash2, wash3,
    hover, ripple, selected,
    edge, edge_strong,
    /// Menus, popovers, palette, toasts (solid: no backdrop blur in GPUI).
    overlay,
    scrim, scrim_viewer,
    text, text2, text3, text_off,
    /// The accent: selection, unread, focus, likes, live. Meaning only.
    accent, accent_hover,
    /// Deep accent: outgoing bubbles and accent fills (white text on it).
    accent_deep,
    /// Text on `accent` (pills).
    on_accent,
    link, focus,
    /// The one main button in a decision.
    primary, primary_hover, primary_press, on_primary,
    success, warning, danger,
    thumb, thumb_hover,
    close, white,
}

pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    Rgba { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }.into()
}

/// OKLCH → sRGB, chroma pulled in until the colour is inside the gamut.
pub fn oklch(l: f32, c: f32, h: f32, alpha: f32) -> Hsla {
    let mut c = c;
    loop {
        let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
        let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        let lin = [
            4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
            -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
            -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
        ];
        let inside = lin.iter().all(|v| (-0.0005..=1.0005).contains(v));
        if inside || c < 0.002 {
            let g = |v: f32| {
                let v = v.clamp(0., 1.);
                if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 }
            };
            return Rgba { r: g(lin[0]), g: g(lin[1]), b: g(lin[2]), a: alpha }.into();
        }
        c *= 0.95;
    }
}

/// An sRGB colour's OKLCH hue (degrees) and chroma.
fn hue_chroma(rgb: u32) -> (f32, f32) {
    let [r, g, b] = [16, 8, 0].map(|s| {
        let v = (rgb >> s & 0xff) as f32 / 255.;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_04 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (b.atan2(a).to_degrees().rem_euclid(360.), a.hypot(b))
}

fn white(a: f32) -> Hsla {
    Rgba { r: 1., g: 1., b: 1., a }.into()
}
fn black(a: f32) -> Hsla {
    Rgba { r: 0., g: 0., b: 0., a }.into()
}

/// WCAG ratio of two opaque colours.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let lum = |c: Hsla| {
        let c = Rgba::from(c);
        let f = |v: f32| if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl Ink {
    pub fn build(s: Spec) -> Ink {
        let (bh, bc) = s.base.tint();
        let (ah, ac) = s.accent.hc();
        let k = s.contrast.clamp(0., 1.);
        let surf = |l: f32| oklch(l, bc, bh, 1.);
        let dark = s.mode == Mode::Dark;
        let (window, page, overlay, text) = if dark {
            (surf(0.165 - 0.02 * k), surf(0.185 - 0.02 * k), surf(0.235), oklch(0.95 + 0.03 * k, bc * 0.5, bh, 1.))
        } else {
            (surf(0.965), surf(0.995), surf(1.0), oklch(0.22 - 0.06 * k, bc, bh, 1.))
        };
        let wash = |a: f32| if dark { white(a) } else { black(a) };
        let lift = 0.8 + 0.4 * k;
        let accent = oklch(if dark { 0.70 } else { 0.54 }, ac, ah, 1.);
        // Deepen until white text reads (>= 4.5:1) on it: bubbles and fills.
        let mut deep_l = if dark { 0.56 } else { 0.52 };
        let mut accent_deep = oklch(deep_l, ac * 1.05, ah, 1.);
        while contrast(white(1.), accent_deep) < 4.5 && deep_l > 0.3 {
            deep_l -= 0.01;
            accent_deep = oklch(deep_l, ac * 1.05, ah, 1.);
        }
        let ink_on = oklch(0.17, 0.02, ah, 1.);
        let on_accent = if contrast(ink_on, accent) >= contrast(white(1.), accent) { ink_on } else { white(1.) };
        let (primary, primary_hover, primary_press, on_primary) = if dark {
            (text, white(1.), oklch(0.86, bc, bh, 1.), window)
        } else {
            (text, oklch(0.32, bc, bh, 1.), oklch(0.12, bc, bh, 1.), white(1.))
        };
        // The faintest text firms up until it reads (>= 4.5:1) on the window and the page.
        let mut faint = 0.42 + 0.14 * k;
        while [window, page].iter().any(|bg| contrast(mix(*bg, text, faint), *bg) < 4.5) && faint < 0.9 {
            faint += 0.01;
        }
        // See-through surfaces are the same colours thinned out, so every base keeps its lean.
        let shows = |from: SeeThrough| s.effect != Effect::Solid && (s.see_through == SeeThrough::Everything || s.see_through == from);
        let (side_a, card_a) = if dark { (0.44, 0.22) } else { (0.55, 0.35) };
        let (shell, all) = (shows(SeeThrough::Shell), shows(SeeThrough::Everything));
        Ink {
            mode: s.mode,
            window,
            page,
            backdrop: window.opacity(s.effect.tint(dark)),
            list: if shell { page.opacity(side_a) } else { window },
            side: if shell { page.opacity(side_a) } else { page },
            card: if all { page.opacity(card_a) } else { page },
            bar: if all { page.opacity(side_a) } else { window },
            wash1: wash(0.03 * lift),
            wash2: wash(0.058 * lift),
            wash3: wash(0.09 * lift),
            hover: wash(0.05 * lift),
            ripple: wash(0.10 * lift),
            selected: accent.opacity(if dark { 0.16 } else { 0.14 }),
            edge: wash(0.055 + 0.04 * k),
            edge_strong: wash(0.11 + 0.07 * k),
            overlay,
            scrim: black(if dark { 0.55 } else { 0.32 }),
            scrim_viewer: Hsla { a: 0.94, ..window },
            text,
            text2: text.opacity((0.56 + 0.16 * k).max(faint + 0.08)),
            text3: text.opacity(faint),
            text_off: text.opacity(0.28),
            accent,
            accent_hover: oklch(if dark { 0.75 } else { 0.50 }, ac, ah, 1.),
            accent_deep,
            on_accent,
            link: oklch(if dark { 0.77 } else { 0.50 }, ac, ah, 1.),
            focus: accent.opacity(0.6),
            primary,
            primary_hover,
            primary_press,
            on_primary,
            success: oklch(if dark { 0.76 } else { 0.58 }, 0.15, 155., 1.),
            warning: oklch(if dark { 0.83 } else { 0.66 }, 0.15, 80., 1.),
            danger: oklch(if dark { 0.68 } else { 0.56 }, 0.19, 15., 1.),
            ring_story: [0., 30., 60.].map(|d| oklch(if dark { 0.72 } else { 0.62 } + d / 600., ac.max(0.12), ah + d, 1.)),
            thumb: text.opacity(0.26),
            thumb_hover: text.opacity(0.44),
            close: oklch(0.58, 0.22, 27., 1.),
            white: white(1.),
        }
    }
}

// ---------- the live theme ----------

static CURRENT: RwLock<Option<Arc<Ink>>> = RwLock::new(None);
static SPEC: Mutex<Option<Spec>> = Mutex::new(None);
/// (from, to, started): a switch in flight.
static FLIGHT: Mutex<Option<(Arc<Ink>, Arc<Ink>, Instant)>> = Mutex::new(None);
const SWITCH_S: f32 = 0.24;

/// The tokens to draw with this frame.
pub fn ink() -> Arc<Ink> {
    if let Some(i) = CURRENT.read().unwrap().as_ref() {
        return i.clone();
    }
    let i = Arc::new(Ink::build(spec()));
    *CURRENT.write().unwrap() = Some(i.clone());
    i
}

pub fn spec() -> Spec {
    SPEC.lock().unwrap().unwrap_or_default()
}

/// Switch theme; `animate` crossfades every token (reduced motion: 120 ms fade, still a fade).
pub fn set_spec(s: Spec, animate: bool) {
    *SPEC.lock().unwrap() = Some(s);
    let to = Arc::new(Ink::build(s));
    if animate {
        *FLIGHT.lock().unwrap() = Some((ink(), to, Instant::now()));
    } else {
        *FLIGHT.lock().unwrap() = None;
        *CURRENT.write().unwrap() = Some(to);
    }
}

/// Advance a theme switch; call once per frame from the shell. True while it's still blending.
pub fn tick() -> bool {
    let mut f = FLIGHT.lock().unwrap();
    let Some((from, to, at)) = f.as_ref() else { return false };
    let dur = if motion::reduced_motion() { motion::REDUCED_FADE.as_secs_f32() } else { SWITCH_S };
    let t = (at.elapsed().as_secs_f32() * motion::time_scale() / dur).min(1.);
    let next = if t >= 1. { to.clone() } else { Arc::new(Ink::lerp(from, to, motion::Ease::Out(3).apply(t))) };
    *CURRENT.write().unwrap() = Some(next);
    if t >= 1. {
        *f = None;
    }
    t < 1.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_accent_keeps_its_hue() {
        // Windows' default blue, its red and its yellow (hues from the OKLCH definition).
        for (rgb, hue) in [(0x0078d4, 252.), (0xe81123, 25.), (0xffb900, 80.)] {
            let (h, c) = hue_chroma(rgb);
            assert!((h - hue).abs() < 5. && c > 0.1, "{rgb:06x}: {h} {c}");
        }
        assert!(hue_chroma(0x767676).1 < 0.01);
    }

    #[test]
    fn effects_show_only_where_asked() {
        // (backdrop, list, side, card) are see-through.
        let clear = |effect, see_through| {
            let i = Ink::build(Spec { effect, see_through, ..Default::default() });
            assert!(i.window.a == 1. && i.page.a == 1. && i.overlay.a == 1.);
            [i.backdrop, i.list, i.side, i.card].map(|c| c.a < 1.)
        };
        for e in Effect::ALL.into_iter().filter(|e| *e != Effect::Solid) {
            assert_eq!(clear(e, SeeThrough::Everything), [true; 4]);
            assert_eq!(clear(e, SeeThrough::Shell), [true, true, true, false]);
            assert_eq!(clear(e, SeeThrough::Frame), [true, false, false, false]);
        }
        for s in SeeThrough::ALL {
            assert_eq!(clear(Effect::Solid, s), [false; 4]);
        }
    }

    #[test]
    fn every_preset_reads() {
        // The Windows accent can be any colour: greys, black and white too.
        for windows in [0x0078d4, 0xffb900, 0x767676, 0xffffff, 0x000000, 0xe81123] {
            set_windows_accent(windows);
            presets_read();
        }
    }

    fn presets_read() {
        for mode in [Mode::Dark, Mode::Light] {
            for base in Base::ALL {
                for accent in Accent::ALL {
                    for k in [0., 0.5, 1.] {
                        let i = Ink::build(Spec { mode, base, accent, contrast: k, ..Default::default() });
                        let over = |c: Hsla, bg: Hsla| mix(bg, Hsla { a: 1., ..c }, c.a);
                        for bg in [i.window, i.page] {
                            assert!(contrast(i.text, bg) >= 12., "{mode:?} {base:?}");
                            assert!(contrast(over(i.text3, bg), bg) >= 4.5, "text3 {mode:?} {base:?} {k}");
                        }
                        assert!(contrast(i.white, i.accent_deep) >= 4.5, "{accent:?} {mode:?}");
                        assert!(contrast(i.on_accent, i.accent) >= 4.5, "on_accent {accent:?} {mode:?}");
                        assert!(contrast(i.on_primary, i.primary) >= 4.5);
                    }
                }
            }
        }
    }
}

// ---------- hosting classic's screens ----------

static HOSTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The new interface is up: classic's screens it still hosts draw with its font and colours.
pub fn set_hosting(on: bool) {
    HOSTING.store(on, std::sync::atomic::Ordering::Relaxed);
}
pub fn hosting() -> bool {
    HOSTING.load(std::sync::atomic::Ordering::Relaxed)
}

impl Ink {
    /// Classic's `Theme` filled from these tokens, so screens not rebuilt yet follow the new look
    /// (and every theme switch).
    pub fn classic(&self) -> crate::theme::Theme {
        let dark = self.mode == Mode::Dark;
        let solid = |w: Hsla| mix(self.page, Hsla { a: 1., ..w }, w.a);
        let shade = |c: Hsla, k: f32| mix(c, black(1.), k);
        crate::theme::Theme {
            mode: if dark { crate::theme::Mode::Dark } else { crate::theme::Mode::Light },
            bg_window: self.window,
            bg_app: self.page,
            // Washes (they read on the page, a panel or an overlay alike). surface3 / 4 are what
            // classic draws dialogs, menus and popovers on: the solid overlay, never see-through.
            surface1: self.wash1,
            surface2: self.wash2,
            surface3: self.overlay,
            surface4: mix(self.overlay, Hsla { a: 1., ..self.wash3 }, self.wash3.a),
            overlay_hover: self.hover,
            overlay_press: self.ripple,
            scrim: self.scrim,
            border_subtle: self.edge,
            border: self.edge,
            border_strong: self.edge_strong,
            highlight: if dark { white(0.05) } else { white(0.6) },
            text: self.text,
            text_secondary: self.text2,
            text_tertiary: self.text3,
            text_disabled: self.text_off,
            accent: self.accent,
            accent_hover: self.accent_hover,
            bubble_out: self.accent_deep,
            bubble_out_press: shade(self.accent_deep, 0.15),
            on_accent: self.on_accent,
            accent_fill: self.accent_deep,
            accent_fill_hover: shade(self.accent_deep, 0.1),
            on_accent_fill: self.white,
            heart: self.accent,
            badge: self.accent_deep,
            success: self.success,
            warning: self.warning,
            danger: self.danger,
            ring_story: [self.ring_story[0], self.ring_story[1], self.ring_story[1], self.ring_story[2]],
            ring_seen: solid(self.edge_strong),
            shadow_drop: if dark { [black(0.32), black(0.24), black(0.4)] } else { [black(0.06), black(0.04), black(0.06)] },
        }
    }
}

static PAGE_W: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The page card's width (layout px), set by the new shell each frame for the screens it hosts.
pub fn set_page_width(w: f32) {
    PAGE_W.store(w.to_bits(), std::sync::atomic::Ordering::Relaxed);
}
static PAGE_TOP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Space a page leaves above its content (layout px), inside what scrolls: on the Mac's glass the
/// page runs up under the title bar. 0 everywhere else.
pub fn set_page_top(h: f32) {
    PAGE_TOP.store(h.to_bits(), std::sync::atomic::Ordering::Relaxed);
}
pub fn page_top() -> f32 {
    f32::from_bits(PAGE_TOP.load(std::sync::atomic::Ordering::Relaxed))
}
pub fn page_width() -> f32 {
    f32::from_bits(PAGE_W.load(std::sync::atomic::Ordering::Relaxed))
}
