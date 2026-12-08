//! Restyled primitives: pressable surfaces, icon buttons, avatars, story rings, skeletons.
//!
//! GPUI has no element scale transform, so the press (scale .97) is rendered by
//! insetting the pressed surface and scaling SVG icons with `Transformation`; text never scales.

use std::{rc::Rc, sync::Arc};

use crate::zoom::px;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, Hsla, ImageSource, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, RenderImage, RenderOnce, SharedString, StatefulInteractiveElement,
    Styled, StyleRefinement, Transformation, Window, div, img, linear_color_stop, linear_gradient,
    prelude::FluentBuilder, size, svg,
};
use motion::{Animated, Spring};

use crate::{
    assets::icon_path,
    theme::{radius, theme},
    typography::{Type, TypeExt},
};

pub type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Per-element press/hover animation, kept in GPUI keyed state.
pub struct PressState {
    pub scale: Animated<f32>,
    pub hover: Animated<f32>,
}

impl PressState {
    fn new() -> Self {
        Self { scale: Animated::new(1.0, Spring::PRESS), hover: Animated::fade(0.0, Spring::SNAPPY) }
    }
    /// Advance both springs; returns true while moving.
    fn tick(&mut self) -> bool {
        self.scale.tick() | self.hover.tick()
    }
}

/// Wire press + hover springs onto an interactive element.
pub fn press_handlers<E: InteractiveElement + StatefulInteractiveElement>(el: E, state: &Entity<PressState>, enabled: bool) -> E {
    if !enabled {
        return el;
    }
    let (down, up, out, hover) = (state.clone(), state.clone(), state.clone(), state.clone());
    el.on_mouse_down(MouseButton::Left, move |_, _, cx| {
        down.update(cx, |s, cx| {
            s.scale.animate_to(0.97);
            cx.notify();
        })
    })
    .on_mouse_up(MouseButton::Left, move |_, _, cx| {
        up.update(cx, |s, cx| {
            s.scale.animate_to(1.0);
            cx.notify();
        })
    })
    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
        out.update(cx, |s, cx| {
            s.scale.animate_to(1.0);
            cx.notify();
        })
    })
    .on_hover(move |h, _, cx| {
        hover.update(cx, |s, cx| {
            s.hover.animate_to(if *h { 1.0 } else { 0.0 });
            if !*h {
                s.scale.animate_to(1.0);
            }
            cx.notify();
        })
    })
}

pub fn use_press(id: &ElementId, window: &mut Window, cx: &mut App) -> (Entity<PressState>, f32, f32) {
    let state = window.use_keyed_state(id.clone(), cx, |_, _| PressState::new());
    let (moving, scale, hover) = state.update(cx, |s, _| (s.tick(), s.scale.value(), s.hover.value()));
    motion::drive(window, moving);
    (state, scale, hover)
}

fn with_alpha(c: Hsla, a: f32) -> Hsla {
    Hsla { a: c.a * a, ..c }
}

// ---------------------------------------------------------------------------------------------

/// A row/card/button surface with hover tint and spring press.
#[derive(IntoElement)]
pub struct Pressable {
    id: ElementId,
    base: Div,
    radius: Pixels,
    fill: Option<Hsla>,
    selected: bool,
    on_click: Option<ClickHandler>,
    children: Vec<AnyElement>,
}

impl Pressable {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), base: div(), radius: radius::MD, fill: None, selected: false, on_click: None, children: Vec::new() }
    }
    pub fn radius(mut self, r: Pixels) -> Self {
        self.radius = r;
        self
    }
    /// Resting fill (otherwise transparent).
    pub fn fill(mut self, c: Hsla) -> Self {
        self.fill = Some(c);
        self
    }
    pub fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl Styled for Pressable {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}
impl ParentElement for Pressable {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for Pressable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (state, scale, hover) = use_press(&self.id, window, cx);
        let t = theme(cx);
        // 0.97 → ~0.9px inset per side on a 60px row; feels like the surface sinking.
        let inset = px((1.0 - scale) * 30.0);
        let tint = if self.selected { t.overlay_press } else { with_alpha(t.overlay_hover, hover) };
        let fill = self.fill;
        let r = self.radius;
        let el = self.base.id(self.id).relative().child(
            div()
                .absolute()
                .top(inset)
                .bottom(inset)
                .left(inset)
                .right(inset)
                .rounded(r)
                .when_some(fill, |d, f| d.bg(f))
                .child(div().size_full().rounded(r).bg(tint)),
        );
        let on_click = self.on_click.clone();
        press_handlers(el, &state, true)
            .when_some(on_click, |el, f| el.on_click(move |e, w, cx| f(e, w, cx)))
            .children(self.children)
    }
}

// ---------------------------------------------------------------------------------------------

/// Lucide icon (from `assets/icons`).
pub fn icon(name: &str, side: f32, color: Hsla) -> gpui_kit::Svg {
    svg().path(icon_path(name)).size(px(side)).text_color(color)
}

/// Round icon-only button; the glyph itself scales on press.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: SharedString,
    side: f32,
    color: Option<Hsla>,
    selected: bool,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: impl Into<SharedString>) -> Self {
        Self { id: id.into(), icon: icon.into(), side: 20., color: None, selected: false, on_click: None }
    }
    pub fn side(mut self, s: f32) -> Self {
        self.side = s;
        self
    }
    pub fn color(mut self, c: Hsla) -> Self {
        self.color = Some(c);
        self
    }
    pub fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (state, scale, hover) = use_press(&self.id, window, cx);
        let t = theme(cx);
        let color = self.color.unwrap_or(if self.selected { t.text } else { t.text_secondary });
        let box_side = px(self.side + 16.);
        let el = div()
            .id(self.id)
            .size(box_side)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::FULL)
            .bg(with_alpha(t.overlay_hover, hover))
            .child(
                svg()
                    .path(icon_path(&self.icon))
                    .size(px(self.side))
                    .text_color(color)
                    .with_transformation(Transformation::scale(size(scale, scale))),
            );
        let on_click = self.on_click.clone();
        press_handlers(el, &state, true).when_some(on_click, |el, f| el.on_click(move |e, w, cx| f(e, w, cx)))
    }
}

// ---------------------------------------------------------------------------------------------

/// Circular avatar from a decoded image, with an initials fallback while loading.
pub fn avatar(image: Option<Arc<RenderImage>>, initials: &str, side: f32, tint: Hsla, cx: &App) -> Div {
    let t = theme(cx);
    let d = div().size(px(side)).rounded(radius::FULL).overflow_hidden().flex_shrink_0();
    match image {
        Some(image) => d.child(img(ImageSource::Render(image)).size_full().rounded(radius::FULL)),
        None => d
            .bg(tint)
            .flex()
            .items_center()
            .justify_center()
            .text_color(t.on_accent)
            .type_style(if side > 40. { Type::Headline } else { Type::Caption })
            .child(SharedString::from(initials.to_string())),
    }
}

/// Instagram story ring (PolarisStoryRing) around an avatar of `side` px: gap 2–3.5, stroke 1.8–3.2.
/// GPUI gradients have 2 stops, so the 4-stop sweep is stacked layers: yellow→orange, then pink and
/// lavender fading in from transparent at their stop positions (bottom-left → top-right).
pub fn story_ring(child: impl IntoElement, side: f32, seen: bool, cx: &App) -> Div {
    let t = theme(cx);
    let gap = if side <= 42. { 2. } else if side <= 56. { 2.5 } else if side <= 64. { 3. } else { 3.5 };
    let a = side / 2. + gap;
    let stroke = if a < 22. { 1.8 } else if a < 32. { 2.3 } else if a < 37. { 2.7 } else { 3.2 };
    let layer = || div().absolute().inset_0().rounded(radius::FULL);
    let stop = |i: usize, at: f32, o: f32| linear_color_stop(t.ring_story[i].opacity(o), at);
    div()
        .size(px(side + 2. * (gap + stroke)))
        .relative()
        .rounded(radius::FULL)
        .flex_shrink_0()
        .when(seen, |d| d.bg(t.ring_seen))
        .when(!seen, |d| {
            d.child(layer().bg(linear_gradient(45., stop(0, 0.12, 1.), stop(1, 0.35, 1.))))
                .child(layer().bg(linear_gradient(45., stop(2, 0.35, 0.), stop(2, 0.58, 1.))))
                .child(layer().bg(linear_gradient(45., stop(3, 0.58, 0.), stop(3, 0.80, 1.))))
        })
        .child(layer().m(px(stroke)).bg(t.bg_app).flex().items_center().justify_center().child(child))
}

/// Static skeleton block (no shimmer loop: idle CPU stays ~0).
pub fn skeleton(cx: &App) -> Div {
    div().bg(theme(cx).surface4).rounded(radius::SM)
}
