//! Pre-baked logo material. Only the clipped part of each tile is sampled.
//! A texel occupies exactly one backing pixel regardless of window DPI.
use gpui::{Bounds, Corners, IntoElement, RenderImage, Styled, canvas, point, px, size};
use std::sync::Arc;

pub const NAVY: &[u8] = include_bytes!("../../bluefin-universal/assets/material/bluefin_navy.png");
pub const SILVER: &[u8] =
    include_bytes!("../../bluefin-universal/assets/material/bluefin_silver.png");
pub const ACCENT: &[u8] =
    include_bytes!("../../bluefin-universal/assets/material/bluefin_periwinkle.png");

pub fn layer(tile: &Arc<RenderImage>, radius: f32) -> impl IntoElement {
    repeat(tile, radius, None)
}

// Both page textures are opaque. Compute the light theme's wash once when
// decoding the tile, so scrolling needs only one full-screen paint.
pub fn page_tile(dark: bool) -> Arc<RenderImage> {
    if dark {
        return super::decode(NAVY);
    }
    let mut tile = image::load_from_memory(SILVER)
        .expect("silver texture")
        .to_rgba8();
    for pixel in tile.pixels_mut() {
        for (component, wash) in pixel.0.iter_mut().zip([247u16, 249, 255]) {
            *component = ((u16::from(*component) * 30 + wash * 225 + 127) / 255) as u8;
        }
    }
    super::image_for(tile)
}

pub fn page(tile: &Arc<RenderImage>, fallback: u32) -> impl IntoElement {
    repeat(tile, 0., Some(fallback))
}

fn repeat(tile: &Arc<RenderImage>, radius: f32, fallback: Option<u32>) -> impl IntoElement {
    let tile = tile.clone();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let scale = window.scale_factor();
            let dim = tile.size(0);
            let step = size(
                px(dim.width.0 as f32 / scale),
                px(dim.height.0 as f32 / scale),
            );
            let mut y = bounds.origin.y;
            while y < bounds.bottom() {
                let mut x = bounds.origin.x;
                while x < bounds.right() {
                    // Controls have their own solid fill. The page needs a
                    // fallback only if its atlas allocation fails.
                    let image = Bounds::new(point(x, y), step);
                    let result = window.paint_image(
                        bounds,
                        image,
                        Corners::all(px(radius)),
                        tile.clone(),
                        0,
                        false,
                    );
                    if result.is_err()
                        && let Some(color) = fallback
                    {
                        window.paint_quad(gpui::fill(bounds, gpui::rgb(color)));
                        return;
                    }
                    x += step.width;
                }
                y += step.height;
            }
        },
    )
    .absolute()
    .inset_0()
}

#[test]
fn reference_material_matches_all_platforms() {
    for (name, bytes, color, expected) in [
        ("navy", NAVY, super::NAVY, [0.58, 0.61, 0.61, 0.61]),
        ("silver", SILVER, super::SILVER, [0.59, 0.62, 0.62, 0.62]),
        (
            "periwinkle",
            ACCENT,
            super::PERIWINKLE,
            [0.70, 0.77, 0.77, 0.77],
        ),
    ] {
        let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        for dir in [
            format!("bluefin-apple/Resources/Assets.xcassets/bluefin_{name}.imageset"),
            "bluefin-android/app/src/main/res/drawable-nodpi".into(),
        ] {
            let material =
                std::fs::read(apps.join(dir).join(format!("bluefin_{name}.png"))).unwrap();
            assert!(
                material == bytes,
                "regenerate {name} with cargo run --example material -- <four reference PNGs>"
            );
        }
        let data = image::load_from_memory(bytes).unwrap().to_rgb8();
        let (w, h) = data.dimensions();
        assert!(
            image::load_from_memory(bytes)
                .unwrap()
                .to_rgba8()
                .pixels()
                .all(|p| p.0[3] == 255)
        );
        for (i, center) in color.to_be_bytes()[1..].iter().enumerate() {
            let mut channel: Vec<_> = data.pixels().map(|p| p[i]).collect();
            channel.sort_unstable();
            assert_eq!(channel[channel.len() / 2], *center);
            assert!(channel.iter().all(|v| v.abs_diff(*center) <= 1));
        }
        // Differences between large patches are what makes a surface look cloudy.
        // Neighbour statistics alone don't detect this.
        for y in (0..h).step_by(16) {
            for x in (0..w).step_by(16) {
                let mut sum = 0i32;
                for row in y..y + 16 {
                    for col in x..x + 16 {
                        sum += data.get_pixel(col, row)[1] as i32 - color.to_be_bytes()[2] as i32;
                    }
                }
                assert!(
                    sum.abs() < 64,
                    "{name} block is too bright or dark at {x},{y}"
                );
            }
        }
        for (lag, target) in [1, 4, 16, 64].into_iter().zip(expected) {
            let mut delta = 0.;
            let mut edge = 0.;
            for (x, y, p) in data.enumerate_pixels() {
                let sq = (p[1] as f64 - data.get_pixel((x + lag) % w, y)[1] as f64).powi(2);
                delta += sq;
                if x + lag >= w {
                    edge += sq;
                }
            }
            let rms = (delta / (w * h) as f64).sqrt();
            assert!((rms - target).abs() < 0.10, "{name} at {lag}px: {rms}");
            assert!(
                ((edge / (lag * h) as f64).sqrt() - rms).abs() < 0.3,
                "{name} has a seam"
            );
        }
    }
}
