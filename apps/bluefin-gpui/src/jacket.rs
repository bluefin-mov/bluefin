//! A typographic jacket only while an edition has no publisher image.
//! Titles are GPUI text, never markup interpolated into an SVG.
use super::*;

// Preserve the original jacket layout and keep masks within a 1024px atlas page.
pub(super) fn wave_size(requested: f32) -> f32 {
    #[cfg(target_family = "wasm")]
    {
        let scale = web_sys::window().map_or(1., |w| w.device_pixel_ratio().max(1.) as f32);
        requested.min(1020. / (scale * gpui::SMOOTH_SVG_SCALE_FACTOR))
    }
    #[cfg(not(target_family = "wasm"))]
    requested
}

// Decorative jacket art is already a vector path. Build it only on an
// atlas miss and rasterize coverage directly, without XML or an RGBA image.
fn wave_mask(seed: u32, vinyl: bool, w: u32, h: u32) -> Vec<u8> {
    use zeno::{Mask, PathBuilder, Stroke, Transform};
    let mut path: Vec<zeno::Command> = Vec::with_capacity(64);
    let scale = Transform::scale(w as f32 / 160., h as f32 / 160.);
    let design = (seed / 7) % 3;
    let offset = (70 + seed % 19) as f32;
    if vinyl {
        for n in 0..16 {
            match design {
                0 => {
                    path.add_circle((offset, 79.), (21 + n * 3) as f32);
                }
                1 => {
                    let y = (24 + n * 7) as f32;
                    path.move_to((4., y))
                        .curve_to((45., 0.), (100., 168.), (156., y));
                }
                _ => {
                    let x = (10 + n * 9) as f32;
                    let height = 15 + (seed.rotate_left(n) % 111);
                    path.add_round_rect(
                        (x, ((160 - height) / 2) as f32),
                        4.,
                        height as f32,
                        2.,
                        2.,
                    );
                }
            }
        }
    } else {
        let crest = (101 + seed % 53) as f32;
        for n in 0..21 {
            let y = (47 + n * 4) as f32;
            let first = (50 + n * 6 + seed % 34) as f32;
            let second = (8 + n * 5 + (seed >> 6) % 35) as f32;
            let end = (57 + n * 3) as f32;
            path.move_to((0., y))
                .curve_to((59., first), (crest, second), (160., end));
        }
    }
    let (mut pixels, _) = Mask::new(&path)
        .size(w, h)
        .style(Stroke::new(1.25))
        .transform(Some(scale))
        .render();
    if vinyl && design == 0 {
        path.clear();
        path.add_circle((offset, 79.), 4.625);
        Mask::new(&path)
            .size(w, h)
            .transform(Some(scale))
            .render_into(&mut pixels, None);
    }
    pixels
}

pub(super) fn waves(seed: u32, vinyl: bool) -> gpui::Div {
    div().relative().child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let key = match (vinyl, (seed / 7) % 3) {
                    (true, 0) => format!("bluefin:disc:{}", seed % 19),
                    (true, 1) => "bluefin:grooves".to_owned(),
                    _ => format!("bluefin:waves:{vinyl}:{seed}"),
                };
                let _ = window.paint_alpha_mask(
                    bounds,
                    key.into(),
                    gpui::TransformationMatrix::unit(),
                    window.text_style().color,
                    |size| wave_mask(seed, vinyl, size.width.0 as u32, size.height.0 as u32),
                );
            },
        )
        .absolute()
        .inset_0(),
    )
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

#[test]
fn jacket_masks_keep_ink_and_negative_space() {
    for (seed, vinyl) in [(42, false), (0, true), (7, true), (14, true)] {
        let mask = wave_mask(seed, vinyl, 320, 320);
        assert_eq!(mask.len(), 320 * 320);
        let ink = mask.iter().filter(|p| **p > 127).count();
        assert!((500..mask.len() / 2).contains(&ink), "{seed} {ink}");
        if seed == 0 {
            assert!(mask[158 * 320 + 140] > 200);
            assert_eq!(mask[158 * 320 + 160], 0);
            assert!(mask[158 * 320 + 182] > 200);
        }
    }
}
