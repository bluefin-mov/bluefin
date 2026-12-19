//! A typographic jacket only while an edition has no publisher image.
//! Titles are GPUI text, never markup interpolated into an SVG.
use super::*;

// The Canvas renderer packs alpha masks into 1024px pages. GPUI also
// supersamples vector artwork after scaling it for the display.
pub(super) fn wave_size(requested: f32) -> f32 {
    #[cfg(target_family = "wasm")]
    {
        let scale = web_sys::window().map_or(1., |w| w.device_pixel_ratio().max(1.) as f32);
        requested.min(1020. / (scale * gpui::SMOOTH_SVG_SCALE_FACTOR))
    }
    #[cfg(not(target_family = "wasm"))]
    requested
}

pub(super) fn waves(seed: u32, vinyl: bool) -> gpui::Svg {
    use std::fmt::Write;
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 160"><g fill="none" stroke="black" stroke-width="1.25">"#,
    );
    if vinyl {
        let offset = 70 + (seed % 19);
        for n in 0..16 {
            let r = 21 + n * 3;
            match (seed / 7) % 3 {
                0 => {
                    let _ = write!(svg, r#"<circle cx="{offset}" cy="79" r="{r}"/>"#);
                }
                1 => {
                    let y = 24 + n * 7;
                    let _ = write!(svg, r#"<path d="M4 {y} C45 0 100 168 156 {y}"/>"#);
                }
                _ => {
                    let x = 10 + n * 9;
                    let h = 15 + (seed.rotate_left(n) % 111);
                    let y = (160 - h) / 2;
                    let _ = write!(
                        svg,
                        r#"<rect x="{x}" y="{y}" width="4" height="{h}" rx="2"/>"#
                    );
                }
            }
        }
        if (seed / 7) % 3 == 0 {
            let _ = write!(svg, r#"<circle cx="{offset}" cy="79" r="4" fill="black"/>"#);
        }
    } else {
        // Contours cut across the jacket like the two wave strokes in the mark.
        let crest = 101 + seed % 53;
        for n in 0..21 {
            let y = 47 + n * 4;
            let first = 50 + n * 6 + (seed % 34);
            let second = 8 + n * 5 + (seed >> 6) % 35;
            let end = 57 + n * 3;
            let _ = write!(
                svg,
                r#"<path d="M0 {y}C59 {first} {crest} {second} 160 {end}"/>"#
            );
        }
    }
    svg.push_str("</g></svg>");
    gpui::svg().data(svg.as_bytes())
}

pub(super) fn jacket(t: &Tile, width: f32, height: f32) -> gpui::Div {
    if t.shelf == Shelf::Radio {
        return crate::receiver::cover(t, width, height);
    }
    let seed =
        t.id.bytes()
            .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b.into()));
    let print = t.shelf == Shelf::Books;
    let audio = matches!(
        t.shelf,
        Shelf::Audiobooks | Shelf::Music | Shelf::Podcasts | Shelf::Radio
    );
    let (base, ink, line) = match seed % 4 {
        0 => (PERIWINKLE, NAVY, SILVER),
        1 => (SILVER, NAVY, PERIWINKLE),
        2 => (NAVY, SILVER, PERIWINKLE),
        _ => (PERIWINKLE, NAVY, NAVY),
    };
    let edge = width.min(height);
    let font = (edge * if print { 0.13 } else { 0.108 }).clamp(13., 32.);
    let title = t.title.split_once(" by ").map_or(t.title.as_str(), |v| v.0);
    let mut cover = div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .bg(rgb(base))
        .text_color(rgb(ink))
        .rounded(px(11.))
        .overflow_hidden()
        .border_1()
        .border_color(rgba((line << 8) | 64));
    if !audio && !print {
        return cover
            .flex()
            .items_center()
            .justify_center()
            .child(nav_icon(t.shelf).size(px(edge * 0.40)).text_color(rgb(ink)));
    }
    let margin = edge * 0.094;
    let emblem = if t.shelf == Shelf::Music {
        let side = wave_size(edge * 0.70);
        waves(seed, true)
            .size(px(side))
            .left(px((width - side) * 0.5))
            .bottom(px(height * 0.012))
    } else {
        let side = wave_size(edge - 3.);
        waves(seed, false)
            .size(px(side))
            .bottom(px(-side * 0.07))
            .left(px((width - side) * 0.5))
    };
    cover = cover
        .child(
            emblem
                .absolute()
                .text_color(rgba((line << 8) | if base == NAVY { 205 } else { 143 })),
        )
        .child(
            div()
                .absolute()
                .left(px(margin))
                .right(px(margin))
                .top(px(margin))
                .text_size(px(font))
                .line_height(px(font * 1.11))
                .line_clamp(if print { 4 } else { 2 })
                .text_ellipsis()
                .font_weight(FontWeight::BOLD)
                .child(title.to_owned()),
        );
    if print {
        cover = cover
            .child(
                div()
                    .absolute()
                    .left(px(5.))
                    .top(px(3.))
                    .bottom(px(3.))
                    .w(px(1.))
                    .bg(rgba((ink << 8) | 52)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(margin))
                    .bottom(px(margin * 0.60))
                    .w(px(edge * 0.17))
                    .h(px(2.))
                    .rounded_full()
                    .bg(rgb(ink)),
            );
    }
    cover
}
