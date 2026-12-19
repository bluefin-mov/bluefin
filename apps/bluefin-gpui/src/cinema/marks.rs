//! Choose a contrasting color from the visible ink of a title or station mark.
//! RenderImage owns BGRA pixels. Keep neither the artwork nor its URL here.
use super::*;
mod wada;
use wada::{COMBINATIONS, END, SWATCHES};

#[derive(Clone, Copy)]
struct Sample {
    fingerprint: u64,
    tones: [[f32; 2]; 8],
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

fn family(i: usize) -> usize {
    // Keep nearly identical shades together when alternating fields on reload.
    static FAMILIES: std::sync::OnceLock<[u8; 159]> = std::sync::OnceLock::new();
    let groups = FAMILIES.get_or_init(|| {
        let mut groups = [0; 159];
        for (i, &p) in palette().iter().enumerate() {
            groups[i] = (0..i)
                .find(|&j| p.distance(palette()[j]) < 0.05 * 0.05)
                .map_or((i % 2) as u8, |j| groups[j]);
        }
        groups
    });
    groups[i] as usize
}

// Preserve the dictionary's harmonies. Match ink to one member, and choose
// a different member of that same combination as the backing. An unreadable
// pairing costs more than moving to the next nearest match for the ink.
struct Rotation {
    turn: u32,
    serial: u32,
    last: Option<Pigment>,
    used: [u32; 159],
    order: std::collections::VecDeque<(u64, usize)>,
    assigned: std::collections::HashMap<(u64, usize), u32>,
}

thread_local! {
    static ROTATION:std::cell::RefCell<Rotation>=std::cell::RefCell::new(Rotation::new(0));
}

pub(crate) fn start(turn: usize) {
    ROTATION.with_borrow_mut(|r| *r = Rotation::new(turn as u32));
}

impl Sample {
    fn field(self, scene: Option<&RenderImage>) -> u32 {
        ROTATION.with_borrow_mut(|r| r.select(&self, scene))
    }
}

impl Rotation {
    fn new(turn: u32) -> Self {
        Self {
            turn,
            serial: 0,
            last: None,
            used: [0; 159],
            order: Default::default(),
            assigned: Default::default(),
        }
    }

    fn select(&mut self, sample: &Sample, scene: Option<&RenderImage>) -> u32 {
        let key = (
            sample.fingerprint,
            scene.map_or(0, |image| image.id.0.wrapping_add(1)),
        );
        if let Some(color) = self.assigned.get(&key) {
            return *color;
        }
        if self.order.len() >= 1024
            && let Some(oldest) = self.order.pop_front()
        {
            self.assigned.remove(&oldest);
        }
        self.order.push_back(key);
        let color = self.pick(sample, scene.map(|img| inspect(img).ink));
        self.assigned.insert(key, color);
        color
    }

    fn pick(&mut self, sample: &Sample, scene: Option<Pigment>) -> u32 {
        let ink = sample.ink;
        let dark = sample.dark_field;
        let shape = sample.fingerprint as u32;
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
        let mut scores = [f32::INFINITY; 159];
        let mut readability = [0f32; 159];
        let mut highest = [0f32; 2];
        for (i, &p) in colors.iter().enumerate() {
            let chroma = p.chroma();
            // The final six swatches form the achromatic series. Also rule out
            // near-black, near-white, low-chroma and fluorescent alternatives.
            if i >= 153 || !(0.275..=0.93).contains(&p.lab[0]) || !(0.045..=0.17).contains(&chroma)
            {
                continue;
            }
            // Measure all visible tones, including a secondary outline, against
            // the actual candidate. A single dominant-color test can lose the fill.
            let a = p.luminance;
            let mut quality = 0.;
            for &[weight, energy] in &sample.tones {
                if weight > 0. {
                    let b = energy / weight;
                    let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    quality += weight * contrast.min(4.5);
                }
            }
            readability[i] = quality;
            highest[family(i)] = highest[family(i)].max(quality);
            let mut score = 3. * cost[i]
                + (4.5 - quality) * 0.32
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
            // Alternate preferences between launches. The turn is the existing
            // Home counter. No artwork identifiers are saved between sessions.
            let rank = (i as u32)
                .wrapping_mul(0x9e3779b1)
                .wrapping_add(self.turn.wrapping_mul(0x6a09e667));
            scores[i] = score + (rank >> 24) as f32 * (0.030 / 255.);
        }
        // Exhaust suitable unused colors first. Prefer the other half of the
        // palette on the next unlock. When exhausted, recycle the oldest field.
        // Keep flat lettering near maximum contrast. Multicolor logos can
        // have competing outlines and fills. Allow several readable options
        // per family so one such logo cannot consume its neighbor's only hue.
        let floor = highest.map(|q| if q >= 4.49 { q - 0.1 } else { q * 0.83 });
        let mut best = (u32::MAX, u32::MAX, f32::INFINITY, 0usize);
        for (i, &score) in scores.iter().enumerate() {
            if !score.is_finite() || readability[i] < floor[family(i)] {
                continue;
            }
            // Avoid consecutive near-duplicates even when their RGB differs.
            let near = self
                .last
                .is_some_and(|p| p.distance(colors[i]) < 0.085 * 0.085);
            let rank = (
                self.used[i],
                (family(i) as u32 ^ self.turn) & 1,
                score + if near { 0.38 } else { 0. },
                i,
            );
            if rank < best {
                best = rank;
            }
        }
        self.serial = self.serial.saturating_add(1);
        self.last = Some(colors[best.3]);
        self.used[best.3] = self.serial;
        SWATCHES[best.3]
    }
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
    let mut fingerprint = bytes.len() as u64;
    let mut tones = [[0f32; 2]; 8];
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
        // Stable through cache eviction and redraw. Ignore empty RGB padding.
        let pixel = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        fingerprint =
            (fingerprint ^ (i as u64) << 32 ^ u64::from(pixel)).wrapping_mul(0x100000001b3);
        let alpha = f32::from(p[3]) / 255.;
        let bin = usize::from((p[2] & 192) >> 2 | (p[1] & 192) >> 4 | (p[0] >> 6));
        let bucket = &mut bins[bin];
        bucket[0] += f32::from(p[2]) * alpha;
        bucket[1] += f32::from(p[1]) * alpha;
        bucket[2] += f32::from(p[0]) * alpha;
        bucket[3] += alpha;
        let l = light(p[2], p[1], p[0]);
        let tone = &mut tones[((l.sqrt() * 8.) as usize).min(7)];
        tone[0] += alpha;
        tone[1] += l * alpha;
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
    for tone in &mut tones {
        tone[0] /= ink.max(f32::EPSILON);
        tone[1] /= ink.max(f32::EPSILON);
    }
    Sample {
        fingerprint,
        tones,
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
    sample.cutout.then(|| sample.field(None))
}

pub(crate) fn background(art: &RenderImage) -> u32 {
    inspect(art).field(None)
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
            Some(sample.field(Some(scene)))
        } else {
            Some(sample.field(None))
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
        plate(art, field.field(None), w, h, r)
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
        assert!(luminance(mark.field(None)) > 0.25);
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
            let bg = luminance(mark.field(None));
            assert!((fg.max(bg) + 0.05) / (fg.min(bg) + 0.05) > 4.5);
            pixels[..396].fill(0);
            assert_eq!(sample(&pixels).field(None), mark.field(None));
        }
        assert!(!sample(&[0, 0, 0, 0]).cutout);
        assert!(!sample(&[0, 0, 0, 255, 255, 255, 255, 255]).cutout);
        let mixed = sample(&[0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 0]);
        // For two-tone ink a pale field loses the white outline. Both
        // strokes can have 4.5:1 contrast against the same middle value.
        let value = luminance(mixed.field(None));
        assert!((value + 0.05) / 0.05 >= 4.5);
        assert!(1.05 / (value + 0.05) >= 4.5);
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
        for i in 0..palette().len() {
            for scene in [None, Some(palette()[15])] {
                let [_, r, g, b] = SWATCHES[i].to_be_bytes();
                let field = Rotation::new(0).pick(&sample(&[b, g, r, 255]), scene);
                let other = Rotation::new(1).pick(&sample(&[b, g, r, 255]), scene);
                assert_ne!(field, other, "unchanged on reload for {i}");
                let index = SWATCHES.iter().position(|&color| color == field).unwrap();
                assert!(index < 153 && palette()[index].chroma() >= 0.045);
                assert_ne!(i, index);
            }
        }
        let red = sample(&[0, 0, 252, 255, 0, 0, 0, 0]);
        let blue = sample(&[252, 0, 0, 255, 0, 0, 0, 0]);
        assert_ne!(red.field(None), blue.field(None));
        let black = sample(&[0, 0, 0, 255, 0, 0, 0, 0]);
        let field = Rotation::new(0).pick(&black, None);
        assert!(
            COMBINATIONS.iter().any(|g| g.contains(&158)
                && g.iter().any(|&v| v != END && SWATCHES[v as usize] == field))
        );
    }

    #[test]
    fn neighboring_multicolored_marks_rotate_together() {
        let mark = |counts: [usize; 3]| {
            let mut pixels = vec![0; 4];
            for (tone, count) in [[0, 207, 255, 255], [183, 92, 32, 255], [31, 34, 212, 255]]
                .into_iter()
                .zip(counts)
            {
                pixels.extend(tone.repeat(count));
            }
            sample(&pixels)
        };
        let pair = [mark([41, 28, 31]), mark([30, 69, 1])];
        let mut previous = [0; 2];
        for turn in 0..16 {
            let mut session = Rotation::new(turn);
            let fields = pair.map(|m| session.select(&m, None));
            assert_ne!(fields[0], fields[1]);
            assert_ne!(fields[0], previous[0]);
            assert_ne!(fields[1], previous[1]);
            previous = fields;
        }
    }

    #[test]
    fn successive_logos_rotate_without_changing_on_repaint() {
        let mut session = Rotation::new(4);
        let mut reload = Rotation::new(5);
        let mut fields = std::collections::HashSet::new();
        for i in 0..18 {
            let mark = sample(&[i, i, i, 255, 0, 0, 0, 0]);
            let field = session.select(&mark, None);
            assert!(fields.insert(field));
            assert_eq!(session.select(&mark, None), field);
            assert_ne!(reload.select(&mark, None), field);
            assert!(luminance(field) > 0.18);
        }
        let mut previous = 0;
        for i in 0..360 {
            let mut mark = sample(&[0, 0, 0, 255]);
            mark.fingerprint = i;
            let field = session.select(&mark, None);
            assert_ne!(field, previous);
            previous = field;
        }
    }
}
