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
    let height = layout.height + px(2. * EDGE);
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

    fn cloth(&self, width: Pixels) -> Div {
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
        let font = (width * factor).clamp(px(13.), px(52.));
        let margin = width * 0.066;
        div().size_full().relative().bg(wash(140., 0x28514aff, 0x102925ff))
            .child(div().absolute().inset_0().opacity(0.045).child(texture::layer(stock(), 0.)))
            .child(div().absolute().top(margin).bottom(margin).left(margin * 1.45).right(margin)
                .border_1().border_color(rgba(0xe3c18aa8)).p(px(4.)).child(
                    div().size_full().border_1().border_color(rgba(0xe3c18a59))
                        .flex().flex_col().justify_center().items_center().gap(margin)
                        .font_family(typeface()).text_center().text_color(rgb(BRASS))
                        .px(width * 0.057).overflow_hidden()
                        .child(div().text_size(font).line_height(font * 1.18).line_clamp(5)
                            .text_color(rgb(0xffedc3)).child(title.to_owned()))
                        .child(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 48"><g fill="none" stroke="black" stroke-width="1.1"><path d="M0 24h120M36 24Q60 19 60 1Q60 19 84 24Q60 29 60 47Q60 29 36 24Z"/><path d="M25 24Q28 12 43 12Q29 13 25 24Q28 36 43 36Q29 35 25 24M95 24Q92 12 77 12Q91 13 95 24Q92 36 77 36Q91 35 95 24"/><path d="M60 12 66 24 60 36 54 24Z" fill="black"/></g></svg>"#)
                            .w(width * 0.33).h(width * 0.132).text_color(rgb(BRASS)))
                        .child(div().text_size((width * 0.052).max(px(11.))).line_height(width * 0.072)
                            .line_clamp(2).child(author.to_owned())),
                ))
    }

    pub(super) fn cover(&self, layout: PageLayout) -> Div {
        let aspect = self.cover.as_ref().map_or(0.673, |image| {
            let size = image.size(0);
            size.width.0 as f32 / size.height.0.max(1) as f32
        });
        let width = ((layout.book_width() - px(28.)).min(layout.height * aspect))
            .floor()
            .max(px(18.));
        let height = (width / aspect).floor();
        let mut jacket = div()
            .absolute()
            .left_0()
            .top_0()
            .w(width)
            .h(height)
            .rounded(px(4.))
            .overflow_hidden()
            .bg(rgb(0x38281b));
        jacket = if let Some(art) = &self.cover {
            jacket
                .when_some(crate::cinema::marks::cutout_background(art), |d, color| {
                    d.bg(rgb(color))
                })
                .child(img(art.clone()).size_full().object_fit(ObjectFit::Contain))
        } else {
            jacket.child(self.cloth(width))
        };
        let crease = (width * 0.05).min(px(22.));
        for (x, width, a, b) in [
            (px(0.), crease, 0x150c0699, 0xfff5dd30),
            (crease, px(5.), 0x17110964, 0xffffff20),
            (crease + px(5.), px(8.), 0xffffff16, 0xffffff00),
        ] {
            jacket = jacket.child(
                div()
                    .absolute()
                    .left(x)
                    .w(width)
                    .top_0()
                    .bottom_0()
                    .bg(wash(90., a, b)),
            );
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .relative()
                    .w(width + px(EDGE))
                    .h(height + px(EDGE))
                    .shadow_xl()
                    .child(binding(width + px(EDGE), height + px(EDGE), false, 0.))
                    .child(jacket.border_1().border_color(rgba(0xfff2d539))),
            )
    }
}
