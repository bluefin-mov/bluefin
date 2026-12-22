//! Paper, case and jacket are separate from the typeset, accessible page.
use super::*;
use gpui::{Div, point};
use std::sync::OnceLock;

pub(super) const PAPER: u32 = 0xf8efd9;
pub(super) const INK: u32 = 0x322619;
const BRASS: u32 = 0xe3c18a;

pub(super) fn wash(angle: f32, a: u32, b: u32) -> gpui::Background {
    linear_gradient(
        angle,
        linear_color_stop(rgba(a), 0.),
        linear_color_stop(rgba(b), 1.),
    )
}

// Small seamless tile, one sample per display pixel. Short, randomly angled
// fibers break up the grain. A single atlas entry serves every sheet and turn.
fn stock() -> &'static Arc<RenderImage> {
    static TILE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    TILE.get_or_init(|| {
        const N: u32 = 320;
        let mut seed = 31_u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 16
        };
        let mut tile = image::RgbaImage::from_fn(N, N, |_, _| {
            let grain = ((random() % 10 + random() % 9) as i16 - 9) as i8;
            image::Rgba([
                248_u8.saturating_add_signed(grain),
                239_u8.saturating_add_signed(grain),
                217_u8.saturating_add_signed(grain),
                255,
            ])
        });
        for _ in 0..1700 {
            let (x, y) = (random() % N, random() % N);
            let (dy, dx) = (random() as f32 * 0.001).sin_cos();
            let tint = if random() % 2 == 0 { -7 } else { 6 };
            for i in 0..(random() % 10 + 3) {
                let axis =
                    |v: u32, d: f32| (v + N).wrapping_add_signed((d * i as f32).round() as i32) % N;
                let pixel = tile.get_pixel_mut(axis(x, dx), axis(y, dy));
                for c in &mut pixel.0[..3] {
                    *c = c.saturating_add_signed(tint);
                }
            }
        }
        image_for(tile)
    })
}

pub(super) fn sheet(left: bool) -> Div {
    let mut paper = div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(rgb(PAPER))
        .child(texture::layer(stock(), 0.))
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(wash(165., 0xfffef544, 0x9d622209)),
        );
    // Nested falloffs describe the valley at the binding, the raised shoulder
    // and the slight darkening where the fore-edge falls away.
    for (width, from, to, inner) in [
        (68., 0x6c42162c, 0x6c421600, true),
        (26., 0x51300e52, 0x51300e00, true),
        (6., 0x341b0a60, 0x341b0a00, true),
        (18., 0x8d5c2519, 0x8d5c2500, false),
        (3., 0xfffdee96, 0xfffdee00, false),
    ] {
        let at_right = left == inner;
        paper = paper.child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(width))
                .when(at_right, |d| d.right_0())
                .when(!at_right, |d| d.left_0())
                .bg(wash(if at_right { 270. } else { 90. }, from, to)),
        );
    }
    paper
}

// Expose the cut edges below the cover and at the outer side of each leaf.
// Lines are physical pixels so they stay delicate at Retina scale.
fn binding(width: Pixels, height: Pixels, spread: bool, progress: f32) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .w(width)
        .h(height)
        .bg(rgb(0x522d21))
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(0x301711))
        .shadow_lg()
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let unit = px(1. / window.scale_factor());
                    let mut paint = |x, y, w, h, color| {
                        window.paint_quad(gpui::fill(
                            Bounds::new(point(x, y), size(w, h)),
                            rgb(color),
                        ));
                    };
                    let x = bounds.origin.x;
                    let y = bounds.origin.y;
                    let s = bounds.size;
                    let e = px(EDGE);
                    let tones = [
                        0xb69a71, 0xf8edcf, 0xe4d2ae, 0xc4ac85, 0xf3e5c3, 0xd3bd96, 0xe8d5b0,
                    ];
                    let count = (px(EDGE - 2.) / unit).round() as usize;
                    for i in 0..count {
                        let depth = unit * i as f32;
                        let color = tones[i % tones.len()];
                        let inset = e - depth;
                        let step = unit + px(0.1);
                        paint(
                            x + inset,
                            y + s.height - inset - unit,
                            s.width - inset * 2.,
                            step,
                            color,
                        );
                        for left in [true, false] {
                            let thickness = if left {
                                if spread { progress } else { 0. }
                            } else {
                                1. - progress
                            };
                            if depth <= px(2. + 4. * thickness) {
                                let at = if left {
                                    x + inset - unit
                                } else {
                                    x + s.width - inset
                                };
                                paint(
                                    at,
                                    y + e + depth * 0.5,
                                    step,
                                    s.height - e * 2. + depth * 0.5,
                                    color,
                                );
                            }
                        }
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
}

pub(super) fn case(layout: PageLayout, progress: f32) -> Div {
    let width = layout.book_width();
    let height = layout.book_height();
    binding(width, height, layout.columns == 2, progress).child(
        div()
            .absolute()
            .left(px(EDGE))
            .right(px(EDGE))
            .top(px(EDGE))
            .bottom(px(EDGE))
            .bg(rgb(0xcbb38f))
            .shadow_md(),
    )
}

impl Reader {
    pub(super) fn title(&self) -> &str {
        self.tile
            .title
            .split_once(" by ")
            .map_or(&self.tile.title, |p| p.0)
    }

    fn cloth(&self, width: Pixels, base: Pixels, projection: f32) -> Div {
        let title = self.title();
        let author = self
            .tile
            .title
            .split_once(" by ")
            .map_or(self.tile.subtitle.as_str(), |p| p.1);
        let factor = if title.chars().count() > 42 {
            0.078
        } else {
            0.099
        };
        // Reserve room for the ornament and author on short screens. Scale
        // the lettering with the board so it won't wrap into extra lines.
        let font = (base * factor).clamp(px(13.), px(52.));
        let margin = base * 0.066;
        let projected = |v: Pixels| (v * projection).max(px(1.));
        div().size_full().relative().bg(wash(140., 0x28514aff, 0x102925ff))
            .child(div().absolute().inset_0().opacity(0.045).child(texture::layer(stock(), 0.)))
            .child(div().absolute().top(margin).bottom(margin).left(margin * (1.45 * projection)).right(margin * projection)
                .border_1().border_color(rgba(0xe3c18aa8)).p(px(4.)).child(
                    div().size_full().border_1().border_color(rgba(0xe3c18a59))
                        .flex().flex_col().justify_center().items_center().gap(margin)
                        .font_family(typeface()).text_center().text_color(rgb(BRASS))
                        .px(width * (0.057 * projection)).overflow_hidden().opacity((projection * 5. - 0.5).clamp(0., 1.))
                        .child(div().text_size(projected(font)).line_height(font * 1.18).line_clamp(5)
                            .text_color(rgb(0xffedc3)).child(title.to_owned()))
                        .child(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 48"><g fill="none" stroke="black" stroke-width="1.1"><path d="M0 24h120M36 24Q60 19 60 1Q60 19 84 24Q60 29 60 47Q60 29 36 24Z"/><path d="M25 24Q28 12 43 12Q29 13 25 24Q28 36 43 36Q29 35 25 24M95 24Q92 12 77 12Q91 13 95 24Q92 36 77 36Q91 35 95 24"/><path d="M60 12 66 24 60 36 54 24Z" fill="black"/></g></svg>"#)
                            .w(base * (0.33 * projection)).h(base * 0.132).text_color(rgb(BRASS)))
                        .child(div().text_size(projected((base * 0.052).max(px(11.)))).line_height(base * 0.072)
                            .line_clamp(2).child(author.to_owned())),
                ))
    }

    // The front board rotates about the left hinge. Project its illustration
    // and every piece of trim by the same amount, never refit a moving image.
    pub(super) fn cover(&self, layout: PageLayout, projection: f32) -> Div {
        let width = layout.closed().book_width() - px(3.);
        let height = layout.book_height() - px(4.);
        let crease = (width * 0.052).clamp(px(10.), px(29.));
        let rim = (width.min(height) * 0.032).clamp(px(7.), px(18.));
        let mut board = div()
            .absolute()
            .left_0()
            .top_0()
            .w(width * projection)
            .h(height)
            .rounded(px(4.))
            .overflow_hidden()
            .shadow_md();
        if let Some(art) = &self.cover {
            let size = art.size(0);
            let (w, h) = label_size(
                width - crease - rim * 2.,
                height - rim * 2.,
                size.width.0 as f32,
                size.height.0 as f32,
            );
            let left = (width + crease - w) * 0.5;
            let top = (height - h) * 0.5;
            let cloth = cloth_color(art);
            board = board
                .bg(rgb(cloth))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(0.058)
                        .child(texture::layer(stock(), 0.)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(wash(155., 0xffe9cf12, 0x130b0749)),
                );
            // Two inset tooling lines, the darker recess below a gilt lip,
            // and a paper label. The mat absorbs all differences in aspect.
            for (inset, color) in [(0.44, 0xeacc8969), (0.61, 0x150a0866)] {
                board = board.child(
                    div()
                        .absolute()
                        .top(rim * inset)
                        .bottom(rim * inset)
                        .left((crease + rim * inset) * projection)
                        .right(rim * inset * projection)
                        .rounded(px(2.))
                        .border_1()
                        .border_color(rgba(color)),
                );
            }
            for (pad, color) in [(3., 0xffd99170), (2., 0x130c09b3)] {
                board = board.child(
                    div()
                        .absolute()
                        .top(top - px(pad))
                        .left((left - px(pad)) * projection)
                        .w((w + px(2. * pad)) * projection)
                        .h(h + px(2. * pad))
                        .rounded(px(1.))
                        .bg(rgba(color)),
                );
            }
            board = board.child(
                div()
                    .absolute()
                    .top(top)
                    .left(left * projection)
                    .w(w * projection)
                    .h(h)
                    .overflow_hidden()
                    .child(img(art.clone()).size_full().object_fit(if projection < 1. {
                        ObjectFit::Fill
                    } else {
                        ObjectFit::Contain
                    }))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(wash(128., 0xfff3d70f, 0x10090508)),
                    ),
            );
        } else {
            board = board.child(if layout.columns == 2 {
                self.cloth(width, width.min(height * 0.83), projection)
            } else {
                self.cloth(width, width, 1.)
            });
        }
        // Raised, rounded spine and the pressed groove where the board bends.
        for (x, span, a, b) in [
            (px(0.), crease * 0.34, 0x0f0906ad, 0xffefd531),
            (crease * 0.34, crease * 0.66, 0xffefd531, 0x110c0870),
            (crease, px(3.), 0x110b0880, 0xfff0d137),
            (crease + px(3.), px(4.), 0xffffff16, 0xffffff00),
        ] {
            board = board.child(
                div()
                    .absolute()
                    .left(x * projection)
                    .w(span * projection)
                    .top_0()
                    .bottom_0()
                    .bg(wash(90., a, b)),
            );
        }
        board.child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(4.))
                .border_1()
                .border_color(rgba(0xfff2d539)),
        )
    }
}

fn label_size(width: Pixels, height: Pixels, src_w: f32, src_h: f32) -> (Pixels, Pixels) {
    let scale = (f32::from(width) / src_w).min(f32::from(height) / src_h);
    (px(src_w * scale), px(src_h * scale))
}

// A restrained buckram tone from a sparse grid of jacket pixels. GPUI
// stores BGRA. Weight coloured ink over neutral paper and retain darks.
fn cloth_color(art: &RenderImage) -> u32 {
    let bytes = art.as_bytes(0).unwrap_or_default();
    let mut sum = [0u32; 3];
    let mut weight = 0;
    let stride = (bytes.len() / (4 * 256)).max(1);
    for p in bytes.chunks_exact(4).step_by(stride).filter(|p| p[3] > 192) {
        let high = p[0].max(p[1]).max(p[2]);
        let low = p[0].min(p[1]).min(p[2]);
        let w = 1 + u32::from(high - low) * u32::from(255 - high);
        weight += w;
        for (channel, v) in sum.iter_mut().zip(&p[..3]) {
            *channel += u32::from(*v) * w;
        }
    }
    let channel = |i: usize| 12 + (sum[i] / weight.max(1)) * 38 / 100;
    (channel(2) << 16) | (channel(1) << 8) | channel(0)
}

#[test]
fn label_fits_the_board_without_cropping_or_distorting_the_edition() {
    for (w, h) in [
        (280., 440.),
        (375., 720.),
        (1120., 680.),
        (560., 200.),
        (1490., 860.),
    ] {
        for (x, y) in [(800., 1104.), (1482., 2304.), (1600., 500.), (480., 480.)] {
            let (a, b) = label_size(px(w), px(h), x, y);
            assert!(a <= px(w + 0.01) && b <= px(h + 0.01));
            assert!((a - px(w)).abs() < px(0.01) || (b - px(h)).abs() < px(0.01));
            assert!((a / b - x / y).abs() < 0.0001);
        }
    }
}
