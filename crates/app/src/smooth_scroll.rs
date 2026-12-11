//! Smooth mouse-wheel scrolling for every scroll view at once: a wheel notch is swallowed at the
//! window (capture phase) and replayed as small pixel steps over the next frames, easing out.
//! Trackpads already send fine-grained (precise) deltas and pass through untouched.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use gpui_kit::{App, DispatchPhase, IntoElement, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, Styled, TouchPhase, Window, canvas, point, px};

/// Time constant of the glide: ~95% of a notch lands within 3× this.
const TAU: f32 = 0.045;

#[derive(Default)]
struct Glide {
    /// Pixels still to scroll.
    left: Point<f32>,
    at: Point<Pixels>,
    last: Option<Instant>,
    running: bool,
}

thread_local! {
    static GLIDE: RefCell<Glide> = RefCell::default();
    /// Set while we dispatch our own steps, so the capture listener lets them through.
    static REPLAYING: Cell<bool> = const { Cell::new(false) };
}

/// An invisible element for the window root; it installs the wheel listener each frame.
pub fn hook() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|e: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || REPLAYING.get() || e.delta.precise() || e.modifiers.control {
                    return;
                }
                cx.stop_propagation();
                let d = e.delta.pixel_delta(window.line_height());
                let start = GLIDE.with_borrow_mut(|g| {
                    // A reversed notch cancels what's left instead of fighting it.
                    if g.left.y * d.y.as_f32() < 0. || g.left.x * d.x.as_f32() < 0. {
                        g.left = point(0., 0.);
                    }
                    g.left.x += d.x.as_f32();
                    g.left.y += d.y.as_f32();
                    g.at = e.position;
                    !std::mem::replace(&mut g.running, true)
                });
                if start {
                    // No timestamp: the first step assumes a 60 Hz frame so the notch moves on the very next frame.
                    GLIDE.with_borrow_mut(|g| g.last = None);
                    window.on_next_frame(step);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

fn step(window: &mut Window, cx: &mut App) {
    let (delta, at, more) = GLIDE.with_borrow_mut(|g| {
        let now = Instant::now();
        let dt = g.last.map_or(1. / 60., |t| (now - t).as_secs_f32()).clamp(0.001, 0.05);
        g.last = Some(now);
        let k = 1. - (-dt / TAU).exp();
        let mut d = point(g.left.x * k, g.left.y * k);
        // The tail: finish instead of crawling sub-pixel steps.
        if g.left.x.abs() < 1.0 && g.left.y.abs() < 1.0 {
            d = g.left;
        }
        g.left.x -= d.x;
        g.left.y -= d.y;
        let more = g.left.x.abs() >= 0.01 || g.left.y.abs() >= 0.01;
        g.running = more;
        (d, g.at, more)
    });
    if delta.x != 0. || delta.y != 0. {
        let e = ScrollEvent { position: at, delta: ScrollDelta::Pixels(point(px(delta.x), px(delta.y))), touch_phase: TouchPhase::Moved, ..Default::default() };
        REPLAYING.set(true);
        window.dispatch_event(PlatformInput::Scroll(e), cx);
        REPLAYING.set(false);
    }
    if more {
        window.on_next_frame(step);
    }
}
