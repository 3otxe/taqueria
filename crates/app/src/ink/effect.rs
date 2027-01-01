//! What Windows draws behind the window: Mica, Mica Alt and Acrylic (its own materials), or a plain
//! blur (Glass, Frosted). Which surfaces let it show is `Ink::build`'s business.

use gpui_kit::{App, Styled as _, Window, WindowBackgroundAppearance};
use net::tray::Material;
use ui::ink::theme::{Effect, Mode};

/// The effects this Windows can draw: the materials came with Windows 11 22H2.
pub(crate) fn offered() -> impl Iterator<Item = Effect> {
    Effect::ALL.into_iter().filter(|e| match e {
        Effect::Mica | Effect::MicaAlt | Effect::Acrylic => net::tray::has_materials(),
        Effect::Liquid => cfg!(target_os = "macos"),
        _ => true,
    })
}

/// Put `e` behind the window. GPUI's blur and Windows' materials are separate switches, so both
/// are set every time.
pub(crate) fn apply(e: Effect, window: &mut Window, cx: &mut App) {
    window.set_background_appearance(WindowBackgroundAppearance::Opaque);
    window.set_background_appearance(match e {
        Effect::Solid => WindowBackgroundAppearance::Opaque,
        // GPUI has no Acrylic: any backdrop makes it draw see-through, the material is set below.
        Effect::Mica | Effect::MicaAlt | Effect::Acrylic => WindowBackgroundAppearance::MicaBackdrop,
        Effect::Glass | Effect::Frosted | Effect::Liquid => WindowBackgroundAppearance::Blurred,
    });
    // Deferred: a window that's just opening has no root and can't be found by its title yet.
    window.defer(cx, move |window, cx| {
        // gpui-kit's root paints its own (white) background under ours, which the effect can't pass.
        gpui_kit::base::Root::update(window, cx, |root, _, cx| {
            root.style().background = Some(gpui_kit::transparent_black().into());
            cx.notify();
        });
        net::tray::set_material(match e {
            Effect::Mica => Material::Mica,
            Effect::MicaAlt => Material::MicaAlt,
            Effect::Acrylic => Material::Acrylic,
            Effect::Solid | Effect::Glass | Effect::Frosted | Effect::Liquid => Material::None,
        });
        // The materials are tinted dark or light by the frame's own mode.
        let dark = if ui::ink::theme::hosting() { ui::ink::theme::spec().mode == Mode::Dark } else { ui::theme(cx).mode == ui::Mode::Dark };
        net::tray::set_dark_frame(dark);
    });
}
