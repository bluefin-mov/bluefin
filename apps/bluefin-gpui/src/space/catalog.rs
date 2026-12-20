pub(crate) const TV_ORDER: [usize; 11] = [0, 10, 2, 5, 4, 1, 6, 7, 8, 3, 9];

pub(crate) const TELEVISIONS: [&str; 11] = [
    "Den",
    "Hi-Fi · Flat screen",
    "Theater",
    "Hi-Fi · Wide",
    "Studio loft",
    "Parlor · CRT",
    "Den · Pioneer",
    "Parlor · Console",
    "Loft · Space age",
    "Hi-Fi · Aurora",
    "Penthouse",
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

const SCREENS: [[f32; 4]; TELEVISIONS.len()] = [
    [575., 351., 354., 199.],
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
    [158., 769., 388., 218.],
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
