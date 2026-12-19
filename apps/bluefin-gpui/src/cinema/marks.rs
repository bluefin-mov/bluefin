//! Choose a contrasting color from the visible ink of a title or station mark.
//! RenderImage owns BGRA pixels. Keep neither the artwork nor its URL here.
use super::*;
mod wada;
use wada::{COMBINATIONS, END, SWATCHES};

#[derive(Clone, Copy)]
struct Sample {
    color: u32,
    cutout: bool,
    luminance: f32,
    ink: Pigment,
    dark_field: bool,
}

fn linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn channels(r: u8, g: u8, b: u8) -> [f32; 3] {
    static LINEAR: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    let lut = LINEAR.get_or_init(|| std::array::from_fn(|i| linear(i as u8)));
    [lut[r as usize], lut[g as usize], lut[b as usize]]
}

fn light(r: u8, g: u8, b: u8) -> f32 {
    let [r, g, b] = channels(r, g, b);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[derive(Clone, Copy)]
struct Pigment {
    lab: [f32; 3],
    luminance: f32,
}

impl Pigment {
    // Oklab is used for matching only. Never interpolate a printed swatch.
    fn new(red: u8, green: u8, blue: u8) -> Self {
        let [r, g, b] = channels(red, green, blue);
        let l = (0.41222146 * r + 0.53633255 * g + 0.051445995 * b).cbrt();
        let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
        let s = (0.08830246 * r + 0.28171885 * g + 0.6299787 * b).cbrt();
        Self {
            lab: [
                0.21045426 * l + 0.7936178 * m - 0.004072047 * s,
                1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
                0.025904037 * l + 0.78277177 * m - 0.80867577 * s,
            ],
            luminance: light(red, green, blue),
        }
    }

    fn distance(self, other: Self) -> f32 {
        self.lab
            .iter()
            .zip(other.lab)
            .map(|(a, b)| (a - b) * (a - b))
            .sum()
    }

    fn chroma(self) -> f32 {
        self.lab[1].hypot(self.lab[2])
    }
}

fn palette() -> &'static [Pigment; 159] {
    static COLORS: std::sync::OnceLock<[Pigment; 159]> = std::sync::OnceLock::new();
    COLORS.get_or_init(|| {
        SWATCHES.map(|color| {
            let [_, r, g, b] = color.to_be_bytes();
            Pigment::new(r, g, b)
        })
    })
}

// Preserve the dictionary's harmonies. Match ink to one member, and choose
// a different member of that same combination as the backing. An unreadable
// pairing costs more than moving to the next nearest match for the ink.
fn choose(ink: Pigment, dark: bool, shape: u32, scene: Option<Pigment>) -> u32 {
    let colors = palette();
    let mut cost = [f32::INFINITY; 159];
    let matches = colors.map(|swatch| ink.distance(swatch));
    for group in &COMBINATIONS {
        for &field in group.iter().take_while(|&&i| i != END) {
            let best = &mut cost[field as usize];
            for &partner in group.iter().take_while(|&&i| i != END) {
                if partner != field {
                    *best = best.min(matches[partner as usize]);
                }
            }
        }
    }
    let neutral = ink.chroma() < 0.035;
    let mut best = (f32::INFINITY, 0usize);
    for (i, &p) in colors.iter().enumerate() {
        let chroma = p.chroma();
        // The final six swatches form the achromatic series. Also rule out
        // near-black, near-white, low-chroma and fluorescent alternatives.
        if i >= 153 || !(0.275..=0.93).contains(&p.lab[0]) || !(0.045..=0.17).contains(&chroma) {
            continue;
        }
        let a = p.luminance;
        let b = ink.luminance;
        let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        let mut score = cost[i]
            + (4.5 - contrast).max(0.) * 0.35
            + (p.lab[0] - if dark { 0.36 } else { 0.836 }).powi(2) * 0.32
            + (chroma - 0.087).abs() * 0.20;
        if neutral {
            if let Some(scene) = scene {
                score += scene.distance(p) * 0.12;
            } else {
                // No hue in the source. Resolve close matches consistently
                // with measured coverage, even across unrelated catalogs.
                let rank = shape.rotate_left(i as u32).wrapping_mul(0x9e37_79b1);
                score += 0.018 * (rank >> 24) as f32 / 255.;
            }
        }
        if score < best.0 {
            best = (score, i)
        }
    }
    SWATCHES[best.1]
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
    // Cluster visible colors instead of averaging unrelated pigments
    // (e.g. yellow type with blue outlines) into a nonexistent gray.
    let mut bins = [[0f32; 4]; 64];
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
        let bin = usize::from((p[2] & 192) >> 2 | (p[1] & 192) >> 4 | (p[0] >> 6));
        let bucket = &mut bins[bin];
        bucket[0] += f32::from(p[2]) * alpha;
        bucket[1] += f32::from(p[1]) * alpha;
        bucket[2] += f32::from(p[0]) * alpha;
        bucket[3] += alpha;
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
    let dark_field = dark >= pale;
    let [r, g, b, n] = bins
        .into_iter()
        .max_by(|a, b| a[3].total_cmp(&b[3]))
        .unwrap_or_default();
    let channel = |v: f32| (v / n.max(f32::EPSILON)).round() as u8;
    let pigment = Pigment::new(channel(r), channel(g), channel(b));
    Sample {
        color: choose(pigment, dark_field, silhouette, None),
        cutout: ink > 0. && clear,
        luminance: total_light / ink.max(f32::EPSILON),
        ink: pigment,
        dark_field,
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

// A heading can stay on screen through many animation frames. Cache the
// composite decision as well as the individual images. A changed still has
// a new image identity, even when it belongs to the same title.
fn heading_color(art: &RenderImage, scene: &RenderImage) -> Option<u32> {
    thread_local! {
        static PAIR:std::cell::Cell<Option<(usize,usize,Option<u32>)>>=const {std::cell::Cell::new(None)};
    }
    PAIR.with(|pair| {
        if let Some((a, b, color)) = pair.get()
            && (a, b) == (art.id.0, scene.id.0)
        {
            return color;
        }
        let sample = inspect(art);
        let color = if legible(sample.luminance, scene) {
            None
        } else if sample.ink.chroma() < 0.035 {
            Some(choose(
                sample.ink,
                sample.dark_field,
                0,
                Some(inspect(scene).ink),
            ))
        } else {
            Some(sample.color)
        };
        pair.set(Some((art.id.0, scene.id.0, color)));
        color
    })
}

pub(super) fn heading(
    art: Arc<RenderImage>,
    width: f32,
    height: f32,
    scene: Option<&RenderImage>,
) -> gpui::Div {
    match scene.map_or_else(
        || Some(background(&art)),
        |scene| heading_color(&art, scene),
    ) {
        Some(color) => plate(art, color, width, height, (height * 0.16).min(14.)),
        None => div()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .child(img(art).size_full().object_fit(ObjectFit::Contain)),
    }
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
        let ink = scene(255);
        let dark = scene(16);
        let pale = scene(240);
        assert!(heading_color(&ink, &dark).is_none());
        let field = heading_color(&ink, &pale).unwrap();
        assert!(SWATCHES.contains(&field));
        assert_eq!(heading_color(&ink, &pale), Some(field));
        assert!(heading_color(&ink, &dark).is_none());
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
        assert!(luminance(mark.color) > 0.25);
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
        assert!(luminance(mixed.color) > 0.25);
    }

    #[test]
    fn only_chromatic_dictionary_partners_can_be_backgrounds() {
        let mut sizes = [0; 5];
        for group in COMBINATIONS {
            sizes[group.iter().filter(|&&id| id != END).count()] += 1;
            assert!(
                group
                    .iter()
                    .all(|&id| id == END || (id as usize) < SWATCHES.len())
            );
        }
        assert_eq!(sizes, [0, 0, 120, 120, 108]);
        for (i, &ink) in palette().iter().enumerate() {
            for scene in [None, Some(palette()[15])] {
                let field = choose(ink, ink.luminance > 0.18, i as u32, scene);
                let index = SWATCHES.iter().position(|&color| color == field).unwrap();
                assert!(index < 153 && palette()[index].chroma() >= 0.045);
                assert_ne!(i, index);
            }
        }
        let red = sample(&[0, 0, 252, 255, 0, 0, 0, 0]);
        let blue = sample(&[252, 0, 0, 255, 0, 0, 0, 0]);
        assert_ne!(red.color, blue.color);
        let black = sample(&[0, 0, 0, 255, 0, 0, 0, 0]);
        let field = SWATCHES.iter().position(|&c| c == black.color).unwrap();
        assert!(
            COMBINATIONS
                .iter()
                .any(|group| group.contains(&158) && group.contains(&(field as u8)))
        );
    }
}
