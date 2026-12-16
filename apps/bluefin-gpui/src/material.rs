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
    #[cfg(not(target_os = "tvos"))]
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
        return None;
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
