//! Clear controls share a neutral rim. The renderer samples the scene before
//! the label is painted, so the refraction cannot distort text or hit targets.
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
    optical_pane(radius, ink, selected, None)
}

// The travelling lens is painted after the icons, so its center magnifies
// the glyphs without changing their layout, tap targets or scroll offsets.
#[cfg(not(target_os = "tvos"))]
pub(super) fn magnifier(ink: u32, lift: f32) -> gpui::Div {
    optical_pane(1000., ink, true, Some(lift))
}

fn optical_pane(radius: f32, ink: u32, selected: bool, lift: Option<f32>) -> gpui::Div {
    #[cfg(target_os = "tvos")]
    let _ = lift;
    let pane = div().absolute().inset_0().rounded(px(radius));
    #[cfg(not(target_os = "tvos"))]
    let pane = pane.child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let r = px(radius)
                    .min(bounds.size.width * 0.5)
                    .min(bounds.size.height * 0.5);
                // Black/white encode foreground polarity. Intermediate grays
                // encode the lift of a clear magnifier. No pigment is painted.
                let marker = if let Some(lift) = lift {
                    let step = 64 + (lift.clamp(0., 1.) * 127.).round() as u32;
                    rgba(step * 0x01010100 + 1)
                } else {
                    rgba(if ink == NAVY { 0xffffff01 } else { 0x00000001 })
                };
                let bg = gpui::Background::glass(marker, window.scale_factor());
                window.paint_quad(gpui::fill(bounds, bg).corner_radii(gpui::Corners::all(r)));
            },
        )
        .absolute()
        .inset_0(),
    );
    pane.child(rim(radius, ink, selected))
}

// Nested controls share their group's refracted image. Only the raised
// perimeter is drawn again, with no extra render pass per icon.
pub(super) fn rim(radius: f32, ink: u32, selected: bool) -> gpui::Div {
    let edge = if ink == NAVY { 0 } else { 0xffffff00 };
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .border_1()
        .border_color(rgba(edge | if selected { 52 } else { 16 }))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0xffffff00 | if selected { 57 } else { 9 }), 0.),
            linear_color_stop(
                rgba(if selected { 0xffffff1a } else { 0xffffff00 }),
                if selected { 1. } else { 0.18 },
            ),
        ))
}

pub(super) fn navigation(radius: f32, ink: u32) -> gpui::Div {
    glass(radius, ink, false)
}

// A media dock sits above a native video or a separate room canvas.
// Encode its rounded edge as displacement vectors, never as a color layer.
// Only geometry enters this function. The browser samples its own backdrop.
#[cfg(any(target_family = "wasm", test))]
pub(super) fn displacement(width: u32, height: u32, radius: f32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    let half = (width as f32 * 0.5, height as f32 * 0.5);
    let bevel = (radius * 0.68).min(6.);
    for y in 0..height {
        for x in 0..width {
            let (x, y) = (x as f32 + 0.5 - half.0, y as f32 + 0.5 - half.1);
            let dx = (x.abs() - half.0 + radius).max(0.);
            let dy = (y.abs() - half.1 + radius).max(0.);
            let len = (dx * dx + dy * dy).sqrt();
            let slope = (1. - (radius - len) / (bevel * 0.88)).clamp(0., 1.);
            let sine = 0.995 * slope * slope * (3. - 2. * slope);
            let transmitted = sine / 1.48;
            let bend = sine * (1. - transmitted * transmitted).sqrt()
                - (1. - sine * sine).sqrt() * transmitted;
            let channel = |v: f32| (127.5 - 150. * bend * v / len.max(0.001)).round() as u8;
            pixels.extend([channel(x.signum() * dx), channel(y.signum() * dy), 0, 255]);
        }
    }
    pixels
}

#[test]
fn dock_lens_has_a_stationary_center_and_symmetric_inward_edges() {
    for (w, h, r) in [(192, 76, 14.), (52, 24, 12.)] {
        let map = displacement(w, h, r);
        let pixel = |x, y, channel: usize| map[((y * w + x) * 4) as usize + channel];
        assert_eq!(pixel(w / 2, h / 2, 0), 128);
        assert_eq!(pixel(w / 2, h / 2, 1), 128);
        assert!(pixel(0, h / 2, 0) > 188 && pixel(w - 1, h / 2, 0) < 67);
        // The optical center falls between two texels on an even grid.
        // At a semicircular cap their vertical components must cancel.
        for (x, y) in [(0, h / 2), (2, h / 2), (w / 2, 0)] {
            let mirror = |channel| {
                u16::from(pixel(x, y, channel)) + u16::from(pixel(w - x - 1, h - y - 1, channel))
            };
            assert!((255..=256).contains(&mirror(0)));
            assert!((255..=256).contains(&mirror(1)));
        }
        assert!(pixel(w / 2, 0, 1) > 188 && pixel(w / 2, h - 1, 1) < 67);
        assert!(pixel(0, h / 2, 0) > pixel(2, h / 2, 0));
    }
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
    // The resting header sits on the page margin. Sample the frame only
    // after scrolling has carried artwork underneath the bar.
    let group = if offset.abs() > 0.5 {
        navigation(radius, ink)
    } else {
        // The area underneath is solid at rest. Keep the same neutral
        // face and highlights without copying a uniform rectangle.
        rim(radius, ink, false).bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0xffffff23), 0.),
            linear_color_stop(rgba(0xffffff12), 0.65),
        ))
    };
    group.child(
        div()
            .absolute()
            .inset_0()
            .rounded(px(radius))
            .border_1()
            .border_color(rgba(0xffffff00 | (32. + 20. * phase) as u32)),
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
