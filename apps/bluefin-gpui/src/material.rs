//! Tinted GPUI material. Paint the rim and reflected light using native gradient
//! quads. No screen readback, extra render pass, or per-frame image processing.
use super::*;
use gpui::relative;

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
    let light = ink == NAVY && !selected;
    let (rim, glint, shade) = if selected {
        (132, 64, 41)
    } else if light {
        (145, 68, 35)
    } else {
        (90, 42, 87)
    };
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .overflow_hidden()
        .border_1()
        .border_color(rgba((SILVER << 8) | rim))
        .bg(gradient(175., SILVER, glint, 0, 0., 0.67))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .bg(gradient(178., NAVY, 0, shade, 0.62, 1.)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .bg(gradient(112., SILVER, glint, 0, 0., 0.30)),
        )
        .child(
            div()
                .absolute()
                .h(px(2.))
                .top_0()
                .left(relative(0.07))
                .w(relative(0.68))
                .rounded_full()
                .bg(gradient(90., SILVER, rim, 0, 0., 1.)),
        )
        .child(
            div()
                .absolute()
                .h(px(1.))
                .bottom_0()
                .right(relative(0.06))
                .w(relative(0.57))
                .rounded_full()
                .bg(gradient(90., SILVER, 0, rim, 0., 1.)),
        )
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
