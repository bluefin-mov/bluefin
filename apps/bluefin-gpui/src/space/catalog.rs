// Persisted IDs also travel on the watch-together wire. One selectable
// entry per interior, with the original IDs retained for incoming links.
pub(crate) const TV_ORDER: [usize; 5] = [0, 10, 2, 4, 1];
pub(crate) const AUDIO_ORDER: [usize; 5] = [0, 3, 1, 2, 9];
pub(crate) const TELEVISIONS: [&str; 11] = [
    "Den",
    "Listening room",
    "Theater",
    "Listening room",
    "Studio loft",
    "Den",
    "Den",
    "Den",
    "Studio loft",
    "Listening room",
    "Penthouse",
];
pub(crate) const RADIOS: [&str; 10] = [
    "Den",
    "Parlor",
    "Studio loft",
    "Penthouse",
    "Den",
    "Studio loft",
    "Den",
    "Parlor",
    "Studio loft",
    "Listening room",
];

pub(crate) fn order(screen: bool) -> &'static [usize] {
    if screen { &TV_ORDER } else { &AUDIO_ORDER }
}

pub(crate) fn canonical(screen: bool, kind: usize) -> usize {
    let ids: &[usize] = if screen {
        &[0, 1, 2, 1, 4, 0, 0, 0, 4, 1, 10]
    } else {
        &[0, 1, 2, 3, 0, 2, 0, 1, 2, 9]
    };
    ids.get(kind).copied().unwrap_or(0)
}

pub(crate) const RADIANCE: [&str; 6] = [
    "radiance-0.webp", "radiance-1.webp", "radiance-2.webp",
    "radiance-3.webp", "radiance-4.webp", "radiance-5.webp",
];
pub(crate) const PLATES: [&str; 6] = [
    "moon-print.webp",
    "parlor-360.webp",
    "loft-360.webp",
    "cinema-360.webp",
    "auditorium-360.webp",
    "oled-360.webp",
];
pub(crate) fn television_room(kind: usize) -> usize {
    if kind == 10 {
        5
    } else {
        super::geometry::era(true, kind)
    }
}

// Measured centres of the illuminated glass in the two Den captures.
// Keep the same physical display aspect when the viewport changes.
const fn tunr(cx: f32, cy: f32, width: f32) -> [f32; 4] {
    let height = width / super::geometry::TUNR_ASPECT;
    [cx - width * 0.5, cy - height * 0.5, width, height]
}

const SCREENS: [[f32; 4]; TELEVISIONS.len()] = [
    tunr(735.5, 527.5, 356.),
    [532., 285., 536., 301.],
    [378., 221., 844., 475.],
    [532., 285., 536., 301.],
    [532., 285., 536., 301.],
    [508., 269., 584., 329.],
    [539., 235., 522., 294.],
    [542., 237., 516., 290.],
    [546., 241., 508., 286.],
    [561., 254., 478., 269.],
    [447., 252., 706., 397.],
];

const UPRIGHT: [[f32; 4]; TELEVISIONS.len()] = [
    tunr(335., 961.5, 386.),
    [111., 696., 587., 331.],
    [66., 747., 678., 382.],
    [111., 696., 587., 331.],
    [111., 696., 587., 331.],
    [86., 680., 638., 359.],
    [119., 644., 570., 322.],
    [123., 646., 563., 318.],
    [127., 649., 557., 314.],
    [143., 663., 524., 295.],
    [32., 668., 746., 419.],
];

pub(crate) fn fixed(index: usize, width: f32, height: f32, enlarged: bool) -> ([f32; 5], [f32; 4]) {
    let portrait = width < height * 0.85;
    let (iw, ih, [x, y, w, h]) = if portrait {
        (810., 1755., UPRIGHT[index])
    } else {
        (1600., 900., SCREENS[index])
    };

    let scale = if enlarged {
        (width / w).min(height / h) * 0.985
    } else {
        (width / iw)
            .max(height / ih)
            .min(width * 0.94 / w)
            .min(height * 0.87 / h)
    };
    // Keep the entire aperture visible, recentering an off-axis CRT only
    // as far as the frame allows. Never stretch the room to fill a gap.
    let origin = |edge: f32, span: f32, image: f32, focus: f32| {
        let remaining = span - image * scale;
        edge + (span * 0.5 - focus * scale).clamp(remaining.min(0.), remaining.max(0.))
    };
    let left = origin(0., width, iw, x + w * 0.5);
    let top = origin(0., height, ih, y + h * 0.5);
    ([left, top, iw, ih, scale], [x, y, w, h])
}
