//! Both directions sample the same turn, from the earlier spread to the later
//! one. On a spread the reverse of the raised right leaf lands on the left.
use super::*;
use crate::motion;
use binding::wash;
use gpui::{Div, PathBuilder, point};

#[derive(Clone, Copy)]
pub(super) struct Turn {
    pub(super) from: Option<usize>,
    pub(super) forward: bool,
    pub(super) started: f64,
    pub(super) fraction: f32,
    pub(super) retreat: bool,
}

impl Turn {
    pub(super) fn new(from: Option<usize>, forward: bool) -> Self {
        Self {
            from,
            forward,
            started: motion::now(),
            fraction: 0.,
            retreat: false,
        }
    }
}

// An orthographic view of a rigid front board moving through 180 degrees.
// Positive projection shows the jacket, negative shows the inside left page.
// The spine travels half a leaf from the centered closed book to the gutter.
struct Opening {
    spine: Pixels,
    left: Pixels,
    projection: f32,
    lift: f32,
}

impl Opening {
    fn at(l: PageLayout, t: f32) -> Self {
        let (lift, projection) = (std::f32::consts::PI * t.clamp(0., 1.)).sin_cos();
        Self {
            spine: px(EDGE) + l.leaf * (0.75 - 0.25 * projection),
            left: l.leaf * (-projection).max(0.),
            projection,
            lift: lift.max(0.),
        }
    }
}

impl Reader {
    pub(super) fn transition(
        &self,
        w: &mut Window,
        cx: &App,
    ) -> Option<(Option<usize>, usize, f32)> {
        if motion::reduced(cx) {
            return None;
        }
        let current = (!self.closed).then_some(self.page);
        let drag = self.touch.drag;
        let (from, forward, progress) = if drag.abs() > 0.008 {
            (current, drag < 0., drag.abs())
        } else {
            let turn = self.turn_animation?;
            let end = if turn.retreat { 0. } else { 1. };
            let opening = self.stride() == 2
                && (turn.from.is_none() || (!turn.forward && turn.from == Some(0)));
            let travel = if opening { 395. } else { 165. };
            let time = (motion::now() - turn.started) as f32
                / (65. + travel * (end - turn.fraction).abs());
            if time >= 1. {
                return None;
            }
            w.request_animation_frame();
            let t = if turn.fraction > 0. {
                motion::ease(time)
            } else {
                time * time * (3. - 2. * time)
            };
            (
                turn.from,
                turn.forward,
                turn.fraction + (end - turn.fraction) * t,
            )
        };
        if forward {
            let next = from.map_or(0, |p| p + self.stride());
            (next < self.pages.len()).then_some((from, next, progress))
        } else {
            let page = from?;
            Some((page.checked_sub(self.stride()), page, 1. - progress))
        }
    }

    pub(super) fn opening(&self, l: PageLayout, to: usize, t: f32) -> Div {
        let Opening {
            spine,
            left,
            projection,
            lift,
        } = Opening::at(l, t);
        let e = px(EDGE);
        let board = l.closed();
        let hinge = spine - e;
        let mut scene = div()
            .absolute()
            .inset_0()
            .child(
                binding::case(l, 0.)
                    .left(hinge - left)
                    .w(board.book_width() + left),
            )
            .child(self.page_leaf(l, to + 1, false, false).left(spine));

        // Cast the moving edge onto the stationary page block.
        let edge = spine + (board.book_width() - e - px(3.)) * projection.max(0.);
        let shadow = (l.leaf * 0.21).min(px(125.)) * lift;
        if shadow > px(0.5) {
            scene = scene.child(
                div()
                    .absolute()
                    .top(e)
                    .bottom(e)
                    .left(edge.max(spine))
                    .w(shadow.min((spine + l.leaf - edge).max(px(0.))))
                    .bg(wash(90., 0x26160573, 0x26160500)),
            );
        }
        if board.book_width() * projection > px(0.5) {
            scene = scene.child(self.cover(l, projection).left(spine - e * projection));
        } else if left > px(0.5) {
            // Keep the typeset page fixed to the gutter throughout the turn.
            // Never rewrap its text to the transient projected width.
            let ink = ((-projection - 0.70) / 0.30).clamp(0., 1.);
            scene = scene
                .child(
                    div()
                        .absolute()
                        .top(e)
                        .bottom(e)
                        .left(spine - left)
                        .w(left)
                        .overflow_hidden()
                        .child(binding::sheet(true)),
                )
                .when(ink > 0., |d| {
                    d.child(
                        clip(
                            spine - left,
                            left,
                            self.page_leaf(l, to, true, false).left(left - l.leaf),
                        )
                        .opacity(ink),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .top(e)
                        .bottom(e)
                        .left(spine - left)
                        .w(left)
                        .opacity(lift)
                        .bg(wash(90., 0x58321368, 0x58321312)),
                );
        }
        if lift > 0. {
            let outer = if projection > 0. { edge } else { spine - left };
            scene = scene.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom(px(4.))
                    .left(outer - px(2.) * lift)
                    .w(px(4.) * lift)
                    .rounded(px(1.))
                    .bg(wash(90., 0x452c1bff, 0xc8a575ff)),
            );
        }
        scene
    }

    pub(super) fn turning(&self, l: PageLayout, from: Option<usize>, to: usize, t: f32) -> Div {
        let e = px(EDGE);
        let facing = l.columns == 2;
        let mut scene = div().absolute().inset_0();
        let Some(old) = from else {
            // The hard cover pivots as one rigid board.
            let k = (t * std::f32::consts::FRAC_PI_2).cos().clamp(0., 1.);
            let hinge = (l.book_width() - px(3.)) * k;
            let shadow = (l.book_width() * 0.12).min(px(84.)) * (1. - k);
            return scene
                .child(self.open_book(l, to))
                .child(
                    div()
                        .absolute()
                        .top(e)
                        .bottom(e)
                        .left(hinge)
                        .w(shadow)
                        .bg(wash(90., 0x14090066, 0x14090000)),
                )
                .when(hinge > px(1.), |d| d.child(self.cover(l, k)));
        };
        let spine = if facing { e + l.leaf } else { e };
        if facing {
            scene = scene.child(self.page_leaf(l, old, true, false).left(e));
        }
        scene = scene.child(
            self.page_leaf(l, to + l.columns - 1, false, false)
                .left(spine),
        );
        let lift = (std::f32::consts::PI * t).sin().max(0.);
        let roll = (l.leaf * 0.31).min(px(171.)) * lift;
        let edge = if facing {
            spine + l.leaf * (1. - 2. * t)
        } else {
            spine + l.leaf * (1. - t) - roll
        };
        let crest = if facing {
            edge.max(spine) + roll
        } else {
            edge + roll
        };
        if crest > spine {
            scene = scene.child(clip(
                spine,
                crest - spine,
                self.page_leaf(l, old + l.columns - 1, false, false),
            ));
        }
        if facing && edge < spine {
            scene = scene.child(clip(edge, spine - edge, self.page_leaf(l, to, true, false)));
        }
        if roll > px(0.5) {
            let start = crest - roll;
            // Let the lower corner lead the turn, flattening as the sheet
            // reaches the gutter and the printed reverse comes into view.
            let skew = if facing {
                ((0.56 - t) * 7.).clamp(0., 1.)
            } else {
                1.
            };
            scene = scene
                .child(
                    div()
                        .absolute()
                        .top(e)
                        .bottom(e)
                        .left(crest)
                        .w(roll * 0.6)
                        .bg(wash(90., 0x38200768, 0x38200700)),
                )
                .child(curl(start, roll, l.height, lift, skew));
        }
        scene
    }
}

fn clip(x: Pixels, width: Pixels, face: Div) -> Div {
    div()
        .absolute()
        .left(x)
        .top_0()
        .bottom_0()
        .w(width.max(px(0.)))
        .overflow_hidden()
        .child(face)
}

// The free corner stands above the sheet beneath it. The cast shadow
// follows that diagonal edge, then narrows as it approaches the crease.
fn curl(x: Pixels, width: Pixels, height: Pixels, lift: f32, skew: f32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let (left, right, top, bottom) = (b.origin.x, b.right(), b.origin.y, b.bottom());
            let rise = px(6. * lift);
            let upper = point(left + width * (0.72 * skew), top + width * (0.09 * skew));
            let lower = point(left, bottom - width * (0.4 * skew));
            let bow = point(left + width * (0.52 * skew), top + height * 0.55);
            let ridge = right - width * 0.12;
            let corner = point(ridge, bottom + rise);
            let tail = point(left + width * 0.67, bottom + rise);

            let mut shadow = PathBuilder::fill();
            shadow.move_to(upper);
            shadow.curve_to(lower, bow);
            shadow.curve_to(corner, tail);
            shadow.line_to(point(left - width * 0.46, bottom));
            shadow.curve_to(
                point(upper.x - width * 0.19, top),
                point(bow.x - width * 0.6, bow.y),
            );
            shadow.close();
            if let Ok(path) = shadow.build() {
                w.paint_path(path, wash(90., 0x38200700, 0x38200769));
            }
            let mut paper = PathBuilder::fill();
            paper.move_to(upper);
            paper.curve_to(
                point(ridge, top - rise),
                point(ridge - width * 0.13, top - rise),
            );
            paper.line_to(corner);
            paper.curve_to(lower, tail);
            paper.curve_to(upper, bow);
            paper.close();
            if let Ok(path) = paper.build() {
                w.paint_path(path, wash(81., 0xe4d2afff, 0xfff8e5ff));
            }
            let mut curve = PathBuilder::fill();
            curve.move_to(point(ridge - px(0.5), top - rise));
            curve.curve_to(point(right, top), point(right, top - rise));
            curve.line_to(point(right, bottom));
            curve.curve_to(
                point(ridge - px(0.5), bottom + rise),
                point(right, bottom + rise),
            );
            curve.close();
            if let Ok(path) = curve.build() {
                w.paint_path(path, wash(90., 0xfff8e5ff, 0xc5aa7eff));
            }
        },
    )
    .absolute()
    .left(x)
    .top(px(EDGE))
    .w(width)
    .h(height)
}

#[test]
fn cover_occupies_one_leaf_and_the_reverse_lands_on_the_left() {
    for (width, height, tv) in [
        (1920., 1080., true),
        (1280., 720., true),
        (844., 390., false),
        (1180., 800., false),
    ] {
        let l = PageLayout::new(gpui::size(px(width), px(height)), tv, 1.);
        let margin = px(EDGE);
        let board = l.closed();
        assert_eq!(board.book_width(), l.leaf + margin * 2.);
        assert_eq!(board.book_height(), l.book_height());
        let start = Opening::at(l, 0.);
        assert_eq!(start.projection, 1.);
        assert_eq!(
            start.spine - margin,
            (l.book_width() - board.book_width()) * 0.5
        );
        let edge = Opening::at(l, 0.5);
        assert!(edge.projection.abs() < 0.0001 && edge.lift > 0.999);
        let end = Opening::at(l, 1.);
        assert_eq!(end.spine, margin + l.leaf);
        assert_eq!(end.spine - end.left, margin);
        assert_eq!(end.spine + l.leaf, l.book_width() - margin);
        for i in 0..=100 {
            let frame = Opening::at(l, i as f32 / 100.);
            assert!(frame.spine - frame.left >= margin - px(0.01));
            assert!(frame.spine + l.leaf <= l.book_width() - margin + px(0.01));
        }
    }
}
