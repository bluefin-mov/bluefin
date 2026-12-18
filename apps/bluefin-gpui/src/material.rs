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
        (PERIWINKLE, 151)
    } else if ink == NAVY {
        (SILVER, 59)
    } else {
        (SILVER, 20)
    };
    let color = rgba((tint << 8) | alpha);
    let pane = div().absolute().inset_0().rounded(px(radius));
    // On a tile-based GPU each backdrop copy can end a render pass. A
    // translucent gradient keeps web controls in the current quad batch.
    #[cfg(target_family = "wasm")]
    return pane
        .border_1()
        .border_color(rgba(((if ink == NAVY { NAVY } else { PAPER }) << 8) | 46))
        .bg(linear_gradient(
            154.,
            linear_color_stop(rgba((tint << 8) | (alpha + 36)), 0.),
            linear_color_stop(color, 0.78),
        ));
    #[cfg(not(any(target_os = "tvos", target_family = "wasm")))]
    return lens(pane, radius, color);
    #[cfg(target_os = "tvos")]
    pane.border_1()
        .border_color(rgba((SILVER << 8) | 75))
        .bg(gradient(158., tint, alpha, alpha / 3, 0., 1.))
}

// One backdrop per bar. Labels, icons and the moving selection are painted
// afterwards, so they stay sharp and never trigger a copy for each tab.
// On surfaces without copy support the same quad is a translucent tint.
pub(super) fn navigation(radius: f32, ink: u32) -> gpui::Div {
    #[cfg(target_os = "tvos")]
    return glass(radius, ink, false);
    #[cfg(not(target_os = "tvos"))]
    {
        let light = ink == NAVY;
        let tint = if light {
            (PAPER << 8) | 174
        } else {
            (NAVY << 8) | 148
        };
        let pane = div().absolute().inset_0().rounded(px(radius));
        lens(pane, radius, rgba(tint)).child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .border_1()
                .border_color(rgba((SILVER << 8) | 32))
                .bg(linear_gradient(
                    149.,
                    linear_color_stop(rgba((PAPER << 8) | 23), 0.),
                    linear_color_stop(rgba((SILVER << 8) | 5), 1.),
                )),
        )
    }
}

#[cfg(not(target_os = "tvos"))]
fn lens(pane: gpui::Div, radius: f32, color: gpui::Rgba) -> gpui::Div {
    pane.child(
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
    )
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

// The specular edge follows scroll travel. This is evaluated only when
// the scroll surface repaints and requires no separate animation clock.
pub(super) fn moving_glass(radius: f32, ink: u32, offset: f32, cx: &App) -> gpui::Div {
    let phase = if motion::reduced(cx) {
        0.
    } else {
        (offset / 96.).sin()
    };
    let edge = rgba((PAPER << 8) | (28. + 16. * phase) as u32);
    // At rest the header sits over an empty margin. Only copy its
    // backdrop once content actually passes under the floating group.
    let pane = if offset.abs() > 0.5 {
        navigation(radius, ink)
    } else {
        glass(radius, ink, false)
    };
    pane.child(
        div()
            .absolute()
            .inset_0()
            .rounded(px(radius))
            .border_1()
            .border_color(edge)
            .bg(linear_gradient(
                146. + 44. * phase,
                linear_color_stop(rgba((SILVER << 8) | 28), 0.),
                linear_color_stop(rgba(SILVER << 8), 0.74),
            )),
    )
}

// Fade the page only when content actually passes under floating controls.
// Use the same RGB at both ends, including the transparent stop.
pub(super) fn veil(height: f32, ink: u32, offset: f32) -> gpui::Div {
    let base = if ink == NAVY { PAPER } else { NAVY };
    let opacity = (motion::ease(offset.max(0.) / 36.) * 222.) as u32;
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(height + 16.))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba((base << 8) | opacity), height / (height + 16.) * 0.95),
            linear_color_stop(rgba(base << 8), 1.),
        ))
}
