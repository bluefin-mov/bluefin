use super::*;
use crate::motion;
use gpui::{Point, relative};
#[derive(Clone, Copy)]
pub(super) struct Turn {
    pub(super) from: Option<usize>,
    pub(super) forward: bool,
    pub(super) offset: Pixels,
    pub(super) started: f64,
    pub(super) fraction: f32,
}
impl Turn {
    pub(super) fn new(from: Option<usize>, forward: bool) -> Self {
        Self {
            from,
            forward,
            offset: px(0.),
            started: motion::now(),
            fraction: 0.,
        }
    }
}

#[derive(Default)]
pub(super) struct Gesture {
    fingers: Vec<(u64, Point<Pixels>)>,
    start: Point<Pixels>,
    scroll: Pixels,
    pub(super) drag: f32,
    pub(super) scale: Option<f32>,
    initial: f32,
    pub(super) wheel: Option<f32>,
}

fn distance(a: Point<Pixels>, b: Point<Pixels>) -> f32 {
    f32::from(a.x - b.x).hypot(f32::from(a.y - b.y))
}

impl Reader {
    #[cfg(not(target_os = "tvos"))]
    fn contact(&mut self, e: &gpui::TouchEvent, bounds: Bounds<Pixels>) -> bool {
        use gpui::TouchPhase::*;
        let g = &mut self.touch;
        if e.phase == Started {
            if !bounds.contains(&e.position) || self.credits || !self.error.is_empty() {
                return false;
            }
            if g.fingers.is_empty() {
                g.start = e.position;
                g.scroll = self.scroll.offset().y;
                self.turn_animation = None;
            }
            if g.fingers.len() == 1 {
                g.initial = distance(e.position, g.fingers[0].1).max(12.);
                g.scale = Some(self.zoom);
                g.drag = 0.;
            }
            g.fingers.push((e.id.0, e.position));
            return true;
        }
        let Some(i) = g.fingers.iter().position(|f| f.0 == e.id.0) else {
            return false;
        };
        g.fingers[i].1 = e.position;
        if e.phase == Cancelled {
            *g = Default::default();
            return true;
        }
        if g.scale.is_some() {
            if g.fingers.len() == 2 {
                let ratio = distance(g.fingers[0].1, g.fingers[1].1) / g.initial;
                g.scale = Some((self.zoom * ratio).clamp(0.78, 1.85));
            }
            if e.phase == Ended {
                g.fingers.remove(i);
                if g.fingers.is_empty() {
                    if !self.closed {
                        self.zoom = g.scale.unwrap_or(self.zoom);
                    }
                    *g = Default::default();
                }
            }
            return true;
        }
        let width = f32::from(bounds.size.width).max(1.);
        let dx = f32::from(e.position.x - g.start.x);
        let dy = f32::from(e.position.y - g.start.y);
        if dx.abs() > dy.abs() * 1.15 {
            g.drag = (dx / width).clamp(-1., 1.);
        } else {
            g.drag = 0.;
            if !self.closed {
                self.scroll.set_offset(gpui::point(
                    px(0.),
                    (g.scroll + px(dy))
                        .max(-self.scroll.max_offset().y)
                        .min(px(0.)),
                ));
            }
        }
        if e.phase == Ended {
            let fraction = g.drag.abs();
            let tap = dx.hypot(dy) < 8.;
            let x = f32::from(e.position.x - bounds.origin.x) / width;
            *g = Default::default();
            if (fraction * width) > (width * 0.14).min(56.)
                || tap && (self.closed || !(0.28..0.72).contains(&x))
            {
                self.turn(if tap { self.closed || x > 0.5 } else { dx < 0. });
                if let Some(turn) = self.turn_animation.as_mut() {
                    turn.fraction = fraction;
                }
            }
        }
        true
    }

    pub(super) fn gesture_layer(cx: &Context<Bluefin>) -> gpui::Div {
        let overlay = div().absolute().inset_0();
        #[cfg(target_os = "tvos")]
        {
            let _ = cx;
            overlay
        }
        #[cfg(not(target_os = "tvos"))]
        {
            let owner = cx.weak_entity();
            overlay.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        w.on_mouse_event(move |e: &gpui::TouchEvent, phase, w, cx| {
                            if phase != gpui::DispatchPhase::Capture {
                                return;
                            }
                            let _ = owner.update(cx, |this, cx| {
                                if this
                                    .reader
                                    .as_mut()
                                    .is_some_and(|reader| reader.contact(e, bounds))
                                {
                                    w.prevent_default();
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            });
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
        }
    }
    pub(super) fn text_at(&self, index: usize) -> String {
        self.pages
            .get(index)
            .map(|r| {
                self.text[r.clone()]
                    .trim_start_matches(['\r', '\n'])
                    .trim_end()
                    .replace('\r', "")
            })
            .unwrap_or_default()
    }
    pub(super) fn page_leaf(
        &self,
        page: Option<usize>,
        width: Pixels,
        height: Pixels,
        ink: u32,
        live: bool,
        offset: Pixels,
    ) -> gpui::Div {
        let layout = self.layout.unwrap();
        let frame = div()
            .absolute()
            .left_0()
            .top_0()
            .w(width)
            .h(height)
            .overflow_hidden();
        let navy = ink == SILVER;
        if let Some(n) = page {
            let mut text = div()
                .id(if live { "book-text" } else { "turning-text" })
                .size_full()
                .text_size(layout.font)
                .line_height(layout.line)
                .when(!cfg!(target_os = "tvos"), |d| d.font_family("Lora"));
            if live {
                text = text
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.scroll);
            } else {
                text = text.relative().top(offset);
            }
            return frame
                .rounded(px(7.))
                .bg(rgb(if navy { NAVY } else { SILVER }))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba((ink << 8) | if navy { 12 } else { 4 })),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(24.))
                        .right(px(24.))
                        .top(px(23.))
                        .bottom(px(22.))
                        .overflow_hidden()
                        .child(text.child(self.text_at(n))),
                )
                .child(spine(false))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(px(5.))
                        .border_l_1()
                        .border_r_1()
                        .border_color(rgba((ink << 8) | 35))
                        .bg(rgba((ink << 8) | 14)),
                );
        }
        let aspect = self
            .cover
            .as_ref()
            .map(|img| {
                let s = img.size(0);
                s.width.0 as f32 / s.height.0.max(1) as f32
            })
            .unwrap_or(0.66);
        let book_w = (width - px(12.))
            .min((height - px(16.)) * aspect)
            .max(px(24.));
        let book_h = book_w / aspect;
        let mut face = div()
            .relative()
            .w(book_w)
            .h(book_h)
            .rounded(px(6.))
            .overflow_hidden();
        face = if let Some(image) = self.cover.as_ref() {
            face.child(
                img(image.clone())
                    .w(book_w)
                    .h(book_h)
                    .object_fit(ObjectFit::Contain),
            )
        } else {
            face.child(jacket::jacket(&self.tile, book_w.into(), book_h.into()))
        };
        frame.flex().items_center().justify_center().child(
            div()
                .relative()
                .rounded(px(7.))
                .bg(rgb(SILVER))
                .pr(px(3.))
                .pb(px(4.))
                .shadow_lg()
                .child(face.child(spine(true)))
                .child(
                    div()
                        .absolute()
                        .bottom(px(2.))
                        .h(px(1.))
                        .left(px(4.))
                        .right(px(3.))
                        .bg(rgba((NAVY << 8) | 83)),
                ),
        )
    }
    pub(super) fn spread(
        &self,
        width: Pixels,
        height: Pixels,
        ink: u32,
        w: &mut Window,
        cx: &Context<Bluefin>,
    ) -> gpui::Div {
        let current = (!self.closed).then_some(self.page);
        let mut under = current;
        let mut front = None;
        if !motion::reduced(cx) {
            let dx = self.touch.drag;
            if dx.abs() > 0.012 {
                if dx < 0. && (self.closed || self.page + 1 < self.pages.len()) {
                    under = Some(if self.closed { 0 } else { self.page + 1 });
                    front = Some((current, 1. + dx, self.scroll.offset().y));
                } else if dx > 0. && !self.closed {
                    front = Some((self.page.checked_sub(1), dx, px(0.)));
                }
            } else if let Some(turn) = self.turn_animation {
                let t = (motion::now() - turn.started) as f32 / 360.;
                if t < 1. {
                    let f = turn.fraction + (1. - turn.fraction) * motion::ease(t);
                    if turn.forward {
                        front = Some((turn.from, 1. - f, turn.offset));
                    } else {
                        under = turn.from;
                        front = Some((current, f, px(0.)));
                    }
                    w.request_animation_frame();
                }
            }
        }
        let mut scene = div()
            .relative()
            .w(width)
            .h(height)
            .flex_none()
            .overflow_hidden()
            .child(self.page_leaf(under, width, height, ink, under == current, px(0.)));
        if let Some((page, fraction, offset)) = front {
            let crest = (std::f32::consts::PI * fraction).sin().max(0.);
            let fold = (width * 0.22).min(px(105.)) * crest;
            let end = width * fraction;
            scene = scene
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(end)
                        .overflow_hidden()
                        .child(self.page_leaf(page, width, height, ink, false, offset)),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(end - fold)
                        .w(fold)
                        .bg(linear_gradient(
                            90.,
                            linear_color_stop(rgba((NAVY << 8) | 0), 0.),
                            linear_color_stop(rgba((NAVY << 8) | 151), 1.),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .top(height * 0.018 * crest)
                        .bottom_0()
                        .left(end - fold * 0.74)
                        .w(fold * 0.74)
                        .rounded_tl(px(18. * crest))
                        .rounded_bl(px(8. * crest))
                        .bg(linear_gradient(
                            90.,
                            linear_color_stop(
                                rgb(if ink == NAVY { SILVER } else { PERIWINKLE }),
                                0.,
                            ),
                            linear_color_stop(rgb(if ink == NAVY { PERIWINKLE } else { NAVY }), 1.),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(relative(fraction))
                        .w(fold * 0.4)
                        .bg(linear_gradient(
                            90.,
                            linear_color_stop(rgba((NAVY << 8) | 118), 0.),
                            linear_color_stop(rgba(NAVY << 8), 1.),
                        )),
                );
        }
        let zoom = self.touch.scale.or(self.touch.wheel);
        scene
            .when_some(zoom, |d, zoom| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .bg(rgb(PERIWINKLE))
                                .text_color(rgb(NAVY))
                                .rounded_full()
                                .px_5()
                                .py_3()
                                .text_size(px(19. * zoom))
                                .child(format!("Aa   {:.0}%", zoom * 100.)),
                        ),
                )
            })
            .child(Self::gesture_layer(cx))
    }
}

fn spine(cover: bool) -> gpui::Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(px(if cover { 19. } else { 14. }))
        .bg(linear_gradient(
            90.,
            linear_color_stop(rgba((NAVY << 8) | 137), 0.),
            linear_color_stop(rgba(NAVY << 8), 1.),
        ))
        .child(
            div()
                .absolute()
                .left(px(5.))
                .top_0()
                .bottom_0()
                .w(px(1.))
                .bg(rgba((SILVER << 8) | 85)),
        )
}
