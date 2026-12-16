//! Regenerate static materials with `cargo run --example material -- <four PNGs>`.
//! Only measurements in the blank side margins are used. The illustrations
//! and type are excluded, and none of the original images ship in Bluefin.
use std::{fs, path::Path};

const SIDE: usize = 768;

/// Remove all local shading. Sample a 7-pixel neighborhood at the original
/// resolution, including across the cut edges of each strip. Retain only the
/// signed fine detail. No scaled noise layers, gradients or cell interpolation.
fn sample(image: &image::RgbImage, x: u32, y: u32) -> f32 {
    let luma = |x, y| {
        let [r, g, b] = image.get_pixel(x, y).0.map(f32::from);
        0.25 * r + 0.55 * g + 0.20 * b
    };
    let mut sum = 0.;
    for row in y - 3..=y + 3 {
        for col in x - 3..=x + 3 {
            sum += luma(col, row);
        }
    }
    luma(x, y) - sum / 49.
}

fn material(name: &str, base: [u8; 3], images: &[image::RgbImage], gain: f32) {
    let mut samples = Vec::with_capacity(SIDE * SIDE);
    for y in 0..SIDE {
        // Carry the rounding error forward so quantization cannot introduce
        // patches of a different tone in otherwise neutral areas.
        let mut error = 0.;
        for x in 0..SIDE {
            let strip = x / 192;
            let image = &images[strip / 2];
            let start = if strip % 2 == 0 { 12 } else { 1050 };
            let detail = sample(image, start + (x % 192) as u32, 116 + y as u32);
            // Only the base and its two nearest neighbours may be painted.
            let value = (detail * gain).clamp(-1., 1.) + error;
            let rounded = value.round().clamp(-1., 1.);
            error = (value - rounded) * 0.56;
            samples.push(rounded as i8);
        }
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, SIDE as u32, SIDE as u32);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Two);
    encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
    let palette: Vec<_> = [-1, 0, 1]
        .into_iter()
        .flat_map(|d| base.map(|c| c.saturating_add_signed(d)))
        .collect();
    encoder.set_palette(palette);
    let packed: Vec<u8> = samples
        .chunks_exact(4)
        .map(|chunk| chunk.iter().fold(0u8, |a, b| a << 2 | (b + 1) as u8))
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&packed)
        .unwrap();

    let apps = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let file = format!("bluefin_{name}.png");
    let imageset = apps.join(format!(
        "bluefin-apple/Resources/Assets.xcassets/bluefin_{name}.imageset"
    ));
    fs::create_dir_all(&imageset).unwrap();
    fs::write(
        imageset.join("Contents.json"),
        format!(
            r#"{{
  "images": [{{ "idiom": "universal", "filename": "{file}", "scale": "1x" }}],
  "info": {{ "author": "xcode", "version": 1 }}
}}
"#
        ),
    )
    .unwrap();
    for path in [
        apps.join("bluefin-universal/assets/material"),
        imageset,
        apps.join("bluefin-android/app/src/main/res/drawable-nodpi"),
    ] {
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join(&file), &bytes).unwrap();
    }
}

fn main() {
    let mut images: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|path| {
            let image = image::open(path).unwrap().to_rgb8();
            assert_eq!(image.dimensions(), (1254, 1254));
            image
        })
        .collect();
    assert_eq!(images.len(), 4);
    images.sort_by_key(|img| {
        (
            img.get_pixel(0, 0)[0] > 80,
            img.get_pixel(0, 0).0,
            img.get_pixel(100, 50).0,
        )
    });
    let (dark, light) = images.split_at(2);
    assert!(dark.iter().all(|img| img.get_pixel(0, 0)[0] < 12));
    assert!(light.iter().all(|img| img.get_pixel(0, 0)[0] > 150));
    material("navy", [7, 24, 40], dark, 0.74);
    material("silver", [162, 172, 176], light, 0.7);
    material("periwinkle", [128, 136, 165], dark, 1.0);
}
