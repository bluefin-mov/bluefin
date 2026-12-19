//! Choose a contrasting color from the visible ink of a title or station mark.
//! RenderImage owns BGRA pixels. Keep neither the artwork nor its URL here.
use super::*;

#[derive(Clone, Copy)]
struct Sample {
    color: u32,
    cutout: bool,
    luminance: f32,
    hue: Option<f32>,
    field_light: f32,
}

fn linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn light(r: u8, g: u8, b: u8) -> f32 {
    static LINEAR: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    let lut = LINEAR.get_or_init(|| std::array::from_fn(|i| linear(i as u8)));
    0.2126 * lut[r as usize] + 0.7152 * lut[g as usize] + 0.0722 * lut[b as usize]
}

// Find a saturated tint at a specific relative luminance. Keeping hue and
// contrast separate prevents a bright yellow from behaving like dark violet.
fn tint(hue: f32, target: f32) -> u32 {
    let channel = |offset: f32| ((hue + offset).rem_euclid(6.) - 3.).abs().clamp(1., 2.) - 1.;
    let primary = [channel(0.), channel(4.), channel(2.)];
    let (mut lo, mut hi) = (0., 1.);
    let mut rgb = [0; 3];
    for _ in 0..9 {
        let mid = (lo + hi) * 0.5f32;
        // Bound the RGB spread as well as luminance. A green backing can
        // otherwise turn fluorescent at the same luminance as soft coral.
        let span = (0.80 * mid.min(1. - mid)).min(0.135);
        rgb = primary.map(|c| ((mid + span * (2. * c - 1.)) * 255.).round() as u8);
        if light(rgb[0], rgb[1], rgb[2]) < target {
            lo = mid
        } else {
            hi = mid
        }
    }
    u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]])
}

fn sample(bytes: &[u8]) -> Sample {
    // Transparent margins must not vote for black. Weight antialiasing by
    // coverage, and cap contrast credit so a few highlights cannot dominate.
    let mut ink = 0.;
    let mut total_light = 0.;
    // An RGBA buffer alone says nothing about transparency. Check coverage
    // independently of the color sample so a one-pixel gutter counts too.
    let clear = bytes.chunks_exact(4).any(|p| p[3] != 255);
    let mut scores = [0.; 2];
    let levels = [0.032, 0.62];
    let mut chroma = [0f32; 2];
    let mut pigments = [0f32; 6];
    let mut silhouette = 2166136261u32;
    let stride = (bytes.len() / 4).div_ceil(1024).max(1);
    // A fixed pixel stride can land between every thin stroke of a logo.
    // For each block, find visible ink starting at a varying offset.
    for (i, block) in bytes.chunks(4 * stride).enumerate() {
        let start = (i.wrapping_mul(0x9e3779b1) % (block.len() / 4).max(1)) * 4;
        let (left, right) = block.split_at(start);
        let Some(p) = right
            .chunks_exact(4)
            .chain(left.chunks_exact(4))
            .find(|p| p[3] >= 32)
        else {
            continue;
        };
        // Fingerprint coverage only. Transparent RGB padding, paths and
        // catalog IDs cannot influence the result for a monochrome mark.
        silhouette = (silhouette ^ ((i as u32) << 4 | u32::from(p[3] >> 4))).wrapping_mul(16777619);
        let alpha = f32::from(p[3]) / 255.;
        let (r, g, b) = (f32::from(p[2]), f32::from(p[1]), f32::from(p[0]));
        let weight = alpha * (r.max(g).max(b) - r.min(g).min(b)) / 255.;
        // Also remember secondary strokes. An exact complement of yellow
        // can swallow the blue outline on a two-color logo.
        if weight > 0.08 {
            let mid = (r.max(g).max(b) + r.min(g).min(b)) * 0.5;
            let sector = match (r > mid, g > mid, b > mid) {
                (true, false, false) => 0, // red
                (true, true, false) => 1,
                (false, true, false) => 2, // green
                (false, true, true) => 3,
                (false, false, true) => 4, // blue
                (true, false, true) => 5,
                _ => unreachable!("nonzero chroma has distinct low and high channels"),
            };
            pigments[sector] += weight;
        }
        chroma[0] += weight * (2. * r - g - b);
        chroma[1] += weight * 3f32.sqrt() * (g - b);
        let l = light(p[2], p[1], p[0]);
        ink += alpha;
        total_light += alpha * l;
        for (score, bg) in scores.iter_mut().zip(levels) {
            let fg = bg + (l - bg) * alpha;
            let contrast = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
            *score += alpha * contrast.min(4.5);
        }
    }
    let [dark, pale] = scores;
    let field_light = if dark >= pale { levels[0] } else { levels[1] };
    // The chroma-weighted hue is circular, so reds either side of zero
    // reinforce each other. Near-neutral marks have no meaningful hue.
    let [x, y] = chroma;
    let hue = (x.hypot(y) > ink * 3.).then(|| y.atan2(x) * 3. / std::f32::consts::PI);
    let backing_hue = hue.map_or_else(
        || (silhouette % 360) as f32 / 60.,
        |h| {
            let opposite = h + 3.;
            let penalty = |candidate: f32| {
                let mut penalty = (candidate - opposite).abs() * 0.035 * ink;
                for (sector, pigment) in pigments.iter().enumerate() {
                    let distance = ((candidate - sector as f32 + 3.).rem_euclid(6.) - 3.).abs();
                    penalty += pigment * (1. - distance).max(0.);
                }
                penalty
            };
            [opposite, opposite + 1., opposite - 1.]
                .into_iter()
                .min_by(|a, b| penalty(*a).total_cmp(&penalty(*b)))
                .unwrap_or(opposite)
        },
    );
    Sample {
        color: tint(backing_hue, field_light),
        cutout: ink > 0. && clear,
        luminance: total_light / ink.max(f32::EPSILON),
        hue,
        field_light,
    }
}

// A bounded direct-mapped cache also covers art owned by attached libraries.
// Adjacent repaints and changes of theme reuse the source sample.
fn inspect(art: &RenderImage) -> Sample {
    const SLOTS: usize = 256;
    thread_local! {
        static CACHE:std::cell::RefCell<[Option<(usize,Sample)>;SLOTS]>=const {std::cell::RefCell::new([None;SLOTS])};
    }
    CACHE.with_borrow_mut(|cache| {
        let id = art.id.0;
        let slot = &mut cache[id % SLOTS];
        if let Some((key, value)) = *slot
            && key == id
        {
            return value;
        }
        let value = sample(art.as_bytes(0).unwrap_or_default());
        *slot = Some((id, value));
        value
    })
}

pub(crate) fn cutout_background(art: &RenderImage) -> Option<u32> {
    let sample = inspect(art);
    sample.cutout.then_some(sample.color)
}

pub(crate) fn background(art: &RenderImage) -> u32 {
    inspect(art).color
}

fn plate(art: Arc<RenderImage>, color: u32, w: f32, h: f32, r: f32) -> gpui::Div {
    let pad = (h.min(w) * 0.105).min(18.);
    div()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(px(r))
        .bg(rgb(color))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(
            img(art)
                .w(px(w - 2. * pad))
                .h(px(h - 2. * pad))
                .object_fit(ObjectFit::Contain),
        )
}

// A hero already has its own backdrop. Check the lower title area rather
// than putting a second card behind a mark that is readable on the still.
fn legible(ink: f32, scene: &RenderImage) -> bool {
    let Some(bytes) = scene.as_bytes(0) else {
        return false;
    };
    let size = scene.size(0);
    let (w, h) = (size.width.0 as usize, size.height.0 as usize);
    if w == 0 || h == 0 || inspect(scene).cutout {
        return false;
    }
    let mut readable = 0;
    for y in 5..10 {
        for x in 0..8 {
            let i = ((h * y / 10) * w + w * (2 * x + 1) / 24) * 4;
            if let Some([b, g, r, _]) = bytes.get(i..i + 4) {
                let bg = light(*r, *g, *b);
                if (ink.max(bg) + 0.05) / (ink.min(bg) + 0.05) >= 4.5 {
                    readable += 1;
                }
            }
        }
    }
    readable >= 36
}

pub(super) fn heading(
    art: Arc<RenderImage>,
    width: f32,
    height: f32,
    scene: Option<&RenderImage>,
) -> gpui::Div {
    let sample = inspect(&art);
    if scene.is_some_and(|image| legible(sample.luminance, image)) {
        return div()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .child(img(art).size_full().object_fit(ObjectFit::Contain));
    }
    let color = if sample.hue.is_none()
        && let Some(hue) = scene.and_then(|image| inspect(image).hue)
    {
        tint(hue, sample.field_light)
    } else {
        sample.color
    };
    plate(art, color, width, height, (height * 0.16).min(14.))
}

pub(crate) fn card(art: Arc<RenderImage>, w: f32, h: f32, r: f32) -> gpui::AnyElement {
    let field = inspect(&art);
    if field.cutout {
        plate(art, field.color, w, h, r)
            .absolute()
            .top_0()
            .left_0()
            .into_any_element()
    } else {
        fit_image(art, w, h).rounded(px(r)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlay_checks_the_art_behind_the_title() {
        let scene = |level| {
            image_for(image::RgbaImage::from_pixel(
                80,
                40,
                image::Rgba([level, level, level, 255]),
            ))
        };
        assert!(legible(1., &scene(16)));
        assert!(!legible(1., &scene(240)));
        assert!(legible(0., &scene(230)));
        assert!(!legible(0., &scene(32)));
        assert!(sample(&[6, 8, 11, 255, 255, 255, 255, 128]).cutout);
    }
    #[test]
    fn thin_ink_and_clear_margins_survive_sampling() {
        let mut pixels = [0, 0, 0, 255].repeat(4096);
        pixels[7] = 0;
        assert!(sample(&pixels).cutout);
        pixels.fill(0);
        pixels[7] = 255;
        let mark = sample(&pixels);
        assert!(mark.cutout);
        assert!(luminance(mark.color) > 0.60);
    }

    fn luminance(color: u32) -> f32 {
        let [_, r, g, b] = color.to_be_bytes();
        light(r, g, b)
    }

    #[test]
    fn transparent_margins_do_not_choose_the_backing() {
        for ink in [
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            [5, 9, 33, 255],
            [16, 204, 245, 255],
        ] {
            let mut pixels = [255, 255, 255, 0].repeat(99);
            pixels.extend(ink);
            let mark = sample(&pixels);
            assert!(mark.cutout);
            let fg = light(ink[2], ink[1], ink[0]);
            let bg = luminance(mark.color);
            assert!((fg.max(bg) + 0.05) / (fg.min(bg) + 0.05) > 4.5);
            pixels[..396].fill(0);
            assert_eq!(sample(&pixels).color, mark.color);
        }
        assert!(!sample(&[0, 0, 0, 0]).cutout);
        assert!(!sample(&[0, 0, 0, 255, 255, 255, 255, 255]).cutout);
        let mixed = sample(&[0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 0]);
        assert!(luminance(mixed.color) > 0.60);
    }

    #[test]
    fn all_generated_fields_are_chromatic_and_respond_to_artwork() {
        for angle in 0..360 {
            for level in [0.032, 0.62] {
                let color = tint(angle as f32 / 60., level);
                let [_, r, g, b] = color.to_be_bytes();
                assert!((36..=70).contains(&(r.max(g).max(b) - r.min(g).min(b))));
                assert!((luminance(color) - level).abs() < 0.015);
            }
        }
        let red = sample(&[0, 0, 252, 255, 0, 0, 0, 0]);
        let blue = sample(&[252, 0, 0, 255, 0, 0, 0, 0]);
        assert_ne!(red.color, blue.color);
        assert!(red.hue.is_some() && blue.hue.is_some());
        let mark = sample(&[0, 0, 0, 255, 0, 0, 0, 0]);
        assert!(mark.hue.is_none());
        assert_ne!(mark.color, sample(&[0, 0, 0, 0, 0, 0, 0, 255]).color);
    }
}
