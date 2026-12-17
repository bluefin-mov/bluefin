//! The wgpu renderer composites tinted lenses before their text and icons.
//! Other backends retain a legible, translucent material.
use super::*;
use gpui::relative;

#[cfg(target_os = "tvos")]
pub(super) fn gradient(
    angle: f32,
    color: u32,
    start: u32,
    end: u32,
    a: f32,
    b: f32,
) -> gpui::Background {
    linear_gradient(
        angle,
        linear_color_stop(rgba((color << 8) | start), a),
        linear_color_stop(rgba((color << 8) | end), b),
    )
}

pub(super) fn glass(radius: f32, ink: u32, selected: bool) -> gpui::Div {
    let (tint, alpha) = if selected {
        (PERIWINKLE, 165)
    } else if ink == NAVY {
        (SILVER, 69)
    } else {
        (SILVER, 26)
    };
    let color = rgba((tint << 8) | alpha);
    let pane = div().absolute().inset_0().rounded(px(radius));
    // On a tile-based GPU each backdrop copy can end a render pass. A
    // translucent gradient keeps web controls in the current quad batch.
    #[cfg(target_family = "wasm")]
    return pane
        .border_1()
        .border_color(rgba((SILVER << 8) | 50))
        .bg(linear_gradient(
            150.,
            linear_color_stop(rgba((tint << 8) | (alpha + 20)), 0.),
            linear_color_stop(color, 1.),
        ));
    #[cfg(not(any(target_os = "tvos", target_family = "wasm")))]
    return pane.child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let r = px(radius)
                    .min(bounds.size.width * 0.5)
                    .min(bounds.size.height * 0.5);
                let bg = gpui::Background::glass(color, window.scale_factor());
                window.paint_quad(gpui::fill(bounds, bg).corner_radii(gpui::Corners::all(r)));
            },
        )
        .absolute()
        .inset_0(),
    );
    #[cfg(target_os = "tvos")]
    pane.border_1()
        .border_color(rgba((SILVER << 8) | 75))
        .bg(gradient(158., tint, alpha, alpha / 3, 0., 1.))
}

pub(super) fn progress(t: &Tile) -> Option<f32> {
    if !matches!(
        t.source.as_str(),
        attached::SOURCE | instance::LIBRARY | instance::DEVICE
    ) {
        return super::progress::fraction(t);
    }
    let ticks = t.plan["progress"].as_u64()?;
    (1..1000).contains(&ticks).then_some(ticks as f32 / 1000.)
}

pub(super) fn bar(fraction: f32) -> gpui::Div {
    div()
        .absolute()
        .left_3()
        .right_3()
        .bottom(px(7.))
        .h(px(4.))
        .rounded_full()
        .bg(rgba((NAVY << 8) | 190))
        .child(
            div()
                .h_full()
                .rounded_full()
                .w(relative(fraction))
                .bg(rgb(PERIWINKLE)),
        )
}

// Preserve the three original pigments in the textures and the identity.
// UI foregrounds use lighter silver and periwinkle tints over navy.
pub(super) const PAPER: u32 = 0xeef3fa;
pub(super) const LILAC: u32 = 0xb7c4f1;

pub(super) fn secondary(ink: u32) -> u32 {
    if ink == NAVY { 0x41546a } else { 0xb2c2d5 }
}

pub(super) fn toggle(enabled: bool, ink: u32) -> gpui::Div {
    // The enclosing row owns activation, including its whole 44pt hit area.
    // The thumb position and the track fill both convey state.
    div()
        .flex_none()
        .relative()
        .flex()
        .items_center()
        .w(px(48.))
        .h(px(28.))
        .rounded_full()
        .p(px(3.))
        .when(enabled, |d| d.justify_end())
        .bg(if enabled {
            rgb(if ink == NAVY { 0x495b9c } else { LILAC })
        } else {
            rgba((ink << 8) | 47)
        })
        .child(
            div()
                .size(px(22.))
                .rounded_full()
                .bg(rgb(if enabled && ink != NAVY { NAVY } else { PAPER })),
        )
}

pub(super) fn chevron(ink: u32) -> gpui::Svg {
    gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="m9 5 7 7-7 7" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#)
        .size(px(17.)).flex_none().text_color(rgba((ink<<8)|165))
}
