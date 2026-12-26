//! Clear controls share a neutral rim. The renderer samples the scene before
//! the label is painted, so the refraction cannot distort text or hit targets.
use super::*;
use gpui::relative;

/// Shared by the navigation rail and the full-width Home feature.
pub(super) const PANEL_RADIUS: f32 = 32.;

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
        .border_color(rgba(edge | if selected { 27 } else { 10 }))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0xffffff00 | if selected { 36 } else { 6 }), 0.),
            linear_color_stop(
                rgba(if selected { 0xffffff13 } else { 0xffffff00 }),
                if selected { 1. } else { 0.18 },
            ),
        ))
}

pub(super) fn navigation(radius: f32, ink: u32) -> gpui::Div {
    glass(radius, ink, false)
}

// Player controls can cross a white film frame or a dark room. Shade the
// glass independently of the foreground, including when refraction is off.
pub(super) const PLAYER_INK: u32 = 0xffffff;
const PLAYER_GLASS: u32 = 0x11182587;
const PLAYER_SOLID: u32 = 0x111825ed;
pub(super) const PLAYER_TRACK: u32 = 0xffffff33;

// The dock's optical layer compresses bright backgrounds. The floating guide
// sits directly on the decoder instead. Sample a sparse grid under its right
// edge without reading back a GPU surface or copying a video frame.
pub(super) fn guide_glass(frame: Option<&RenderImage>, glass: bool) -> gpui::Rgba {
    if !glass {
        return rgba(PLAYER_SOLID);
    }
    let mut peak = 0u32;
    if let Some(frame) = frame
        && let Some(bytes) = frame.as_bytes(0)
    {
        let size = frame.size(0);
        let (w, h) = (size.width.0 as usize, size.height.0 as usize);
        for y in 1..8 {
            for x in 4..8 {
                let i = (h * y / 8 * w + w * x / 8) * 4;
                if let Some([b, g, r, _]) = bytes.get(i..i + 4) {
                    peak = peak.max((19 * *b as u32 + 183 * *g as u32 + 54 * *r as u32) >> 8);
                }
            }
        }
    } else {
        // Native video elements don't expose CPU pixels.
        peak = 255;
    }
    let highlight = (peak.saturating_sub(205) as f32 / 50.).min(1.);
    let tint = rgba(PLAYER_GLASS);
    tint.alpha(tint.a + highlight * 0.085)
}

fn player_tint(amount: f32) -> gpui::Rgba {
    // Compose both translucent layers into one rounded fill. Rgba::blend
    // interpolates RGB and keeps the base alpha, so account for coverage here.
    let glass = rgba(PLAYER_GLASS).alpha(0.68);
    let alpha = amount + glass.a * (1. - amount);
    glass.blend(rgb(PERIWINKLE).alpha(amount / alpha)).alpha(alpha)
}

pub(super) fn player_focus() -> gpui::Rgba {
    player_tint(0.44)
}

// A latched toggle must stay distinct from the current remote target.
pub(super) fn player_selected() -> gpui::Rgba {
    player_tint(0.25)
}

pub(super) fn player_panel(radius: f32, glass: bool) -> gpui::Div {
    div()
        .absolute()
        .inset_0()
        .when(glass, |d| d.child(navigation(radius, PLAYER_INK)))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .bg(rgba(if glass { PLAYER_GLASS } else { PLAYER_SOLID }))
                .border_1()
                .border_color(rgba((PERIWINKLE << 8) | 60)),
        )
}

type Button = gpui::Stateful<gpui::Div>;

pub(super) fn player_row(d: Button) -> Button {
    d.text_color(rgb(PLAYER_INK))
        .hover(|d| d.bg(player_focus()))
        .active(|d| d.bg(player_focus().alpha(1.)))
}

pub(super) fn player_surface(d: Button) -> Button {
    // An inset rim preserves the measured size and every existing hit target.
    d.bg(rgba(PLAYER_GLASS)).shadow(vec![
        gpui::BoxShadow::new(px(0.), px(0.), rgba((PERIWINKLE << 8) | 60).into())
            .spread_radius(px(1.))
            .inset(),
    ])
}

pub(super) fn player_button(d: Button) -> Button {
    player_row(player_surface(d))
}

pub(super) fn player_pill(id: &'static str, label: &'static str) -> Button {
    div()
        .id(id)
        .cursor_pointer()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(44.))
        .min_w(px(44.))
        .rounded_full()
        .px_4()
        .py_2()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .map(player_button)
        .child(label)
}

#[test]
fn player_text_contrasts_on_bright_and_dark_video() {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    assert_eq!(PLAYER_INK, 0xffffff);
    for frame in [rgb(0), rgb(0xffffff)] {
        let pixel = if frame.r == 0. { 0 } else { 255 };
        let video = image_for(image::RgbaImage::from_pixel(
            32, 24, image::Rgba([pixel, pixel, pixel, 255]),
        ));
        let guide = guide_glass(Some(&video), true);
        if pixel == 0 {
            assert!((0.50..=0.55).contains(&guide.a));
        } else {
            assert_eq!(guide, guide_glass(None, true));
        }
        for fill in [guide, guide_glass(None, false), player_selected(), player_focus()] {
            let bg = frame.blend(fill);
            let luminance = 0.2126 * linear(bg.r) + 0.7152 * linear(bg.g) + 0.0722 * linear(bg.b);
            assert!(1.05 / (luminance + 0.05) >= 4.5);
        }
    }
}

// A media dock sits above a native video or a separate room canvas.
// Encode its rounded edge as displacement vectors, never as a color layer.
// Only geometry enters this function. The browser samples its own backdrop.
#[cfg(any(target_family = "wasm", test))]
pub(super) fn displacement(width: u32, height: u32, radius: f32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    let half = (width as f32 * 0.5, height as f32 * 0.5);
    // Keep the rounded shoulder in step with fs_glass in the navigation renderer.
    let bevel = (radius * 0.45).min(7.5);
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
