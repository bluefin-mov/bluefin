use super::*;
use binding::{INK, wash};
use gpui::{Div, Point};

#[derive(Default)]
pub(super) struct Gesture {
    fingers: Vec<(u64, Point<Pixels>)>,
    start: Point<Pixels>,
    scroll: Pixels,
    horizontal: Pixels,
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
    fn contact(
        &mut self,
        id: u64,
        phase: gpui::TouchPhase,
        position: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> bool {
        use gpui::TouchPhase::*;
        let right = self.stride() == 2
            && (if phase == Started {
                position
            } else {
                self.touch.start
            })
            .x >= bounds.center().x;
        let scroll = if right {
            &self.right_scroll
        } else {
            &self.scroll
        };
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let pan = self.is_scan() && scroll.max_offset().x > px(0.);
        #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
        let pan = false;
        let g = &mut self.touch;
        if phase == Started {
            if !bounds.contains(&position) || self.credits || !self.error.is_empty() {
                return false;
            }
            if g.fingers.is_empty() {
                g.start = position;
                g.scroll = scroll.offset().y;
                g.horizontal = scroll.offset().x;
                self.turn_animation = None;
            }
            if g.fingers.len() == 1 {
                g.initial = distance(position, g.fingers[0].1).max(12.);
                g.scale = Some(self.zoom);
                g.drag = 0.;
            }
            g.fingers.push((id, position));
            return true;
        }
        let Some(i) = g.fingers.iter().position(|f| f.0 == id) else {
            return false;
        };
        g.fingers[i].1 = position;
        if phase == Cancelled {
            *g = Default::default();
            return true;
        }
        if g.scale.is_some() {
            if g.fingers.len() == 2 {
                let ratio = distance(g.fingers[0].1, g.fingers[1].1) / g.initial;
                g.scale = Some((self.zoom * ratio).clamp(0.78, 1.85));
            }
            if phase == Ended {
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
        let dx = f32::from(position.x - g.start.x);
        let dy = f32::from(position.y - g.start.y);
        if !pan && dx.abs() > dy.abs() * 1.15 {
            g.drag = (dx / width).clamp(-1., 1.);
        } else {
            g.drag = 0.;
            if !self.closed {
                scroll.set_offset(gpui::point(
                    if pan { (g.horizontal + px(dx)).clamp(-scroll.max_offset().x, px(0.)) } else { px(0.) },
                    (g.scroll + px(dy)).max(-scroll.max_offset().y).min(px(0.)),
                ));
            }
        }
        if phase == Ended {
            let fraction = g.drag.abs();
            let tap = dx.hypot(dy) < 8.;
            let x = f32::from(position.x - bounds.origin.x) / width;
            let forward = if tap { self.closed || x > 0.5 } else { dx < 0. };
            *g = Default::default();
            if (fraction * width) > (width * 0.14).min(56.)
                || tap && (self.closed || !(0.28..0.72).contains(&x))
            {
                self.turn(forward);
                if let Some(turn) = self.turn_animation.as_mut() {
                    turn.fraction = fraction;
                }
            } else if fraction > 0.008 {
                self.turn_animation = Some(Turn {
                    fraction,
                    retreat: true,
                    ..Turn::new((!self.closed).then_some(self.page), forward)
                });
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
                        use gpui::{
                            MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, TouchEvent,
                            TouchPhase::*,
                        };
                        let input = move |id, phase, pos, w: &mut Window, cx: &mut App| {
                            let _ = owner.update(cx, |this, cx| {
                                if this
                                    .reader
                                    .as_mut()
                                    .is_some_and(|r| r.contact(id, phase, pos, bounds))
                                {
                                    w.prevent_default();
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            });
                        };
                        let touch = input.clone();
                        w.on_mouse_event(move |e: &TouchEvent, phase, w, cx| {
                            if phase == gpui::DispatchPhase::Capture {
                                touch(e.id.0, e.phase, e.position, w, cx);
                            }
                        });
                        let down = input.clone();
                        w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                            if phase == gpui::DispatchPhase::Capture
                                && e.button == MouseButton::Left
                            {
                                down(u64::MAX, Started, e.position, w, cx);
                            }
                        });
                        let drag = input.clone();
                        w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                            if phase == gpui::DispatchPhase::Capture
                                && e.pressed_button == Some(MouseButton::Left)
                            {
                                drag(u64::MAX, Moved, e.position, w, cx);
                            }
                        });
                        w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                            if phase == gpui::DispatchPhase::Capture
                                && e.button == MouseButton::Left
                            {
                                input(u64::MAX, Ended, e.position, w, cx);
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
        }
    }
    fn typeset(&self, index: usize) -> (gpui::SharedString, gpui::StyledText) {
        let page = self.pages[index].clone();
        let raw = &self.text[page.clone()];
        let trimmed = raw.trim_start_matches(['\r', '\n']);
        let offset = page.start + raw.len() - trimmed.len();
        let copy: gpui::SharedString = trimmed.trim_end().replace('\r', "").into();
        let end = offset + copy.len();
        let first = self.emphasis.partition_point(|span| span.end <= offset);
        let emphasis = self.emphasis[first..]
            .iter()
            .take_while(|span| !self.plain && span.start < end)
            .map(|span| {
                (
                    span.start.max(offset) - offset..span.end.min(end) - offset,
                    gpui::HighlightStyle {
                        font_style: Some(gpui::FontStyle::Italic),
                        ..Default::default()
                    },
                )
            });
        let styled = gpui::StyledText::new(copy.clone()).with_highlights(emphasis);
        (copy, styled)
    }
    pub(super) fn page_leaf(&self, l: PageLayout, index: usize, left: bool, live: bool) -> Div {
        let frame = div()
            .absolute()
            .left_0()
            .top(px(EDGE))
            .w(l.leaf)
            .h(l.height)
            .overflow_hidden()
            .font_family(typeface())
            .text_color(rgb(INK))
            .child(binding::sheet(left));
        if index >= self.pages.len() {
            return frame;
        }
        let second = l.columns == 2 && !left;
        let offset = if left {
            l.leaf - l.width - l.gutter
        } else {
            l.gutter
        };
        let handle = if second {
            &self.right_scroll
        } else {
            &self.scroll
        };
        // While pinching, resize just the two visible pages. Paginate the whole
        // book only on release, using the same pinned byte position.
        let scale = self.touch.scale.or(self.touch.wheel).unwrap_or(self.zoom) / self.zoom;
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if self.is_scan() {
            return frame.child(self.scan_leaf(l, index, handle, live));
        }
        let (copy, styled) = self.typeset(index);
        let id = if live {
            gpui::ElementId::from(if second {
                "book-text-right"
            } else {
                "book-text"
            })
        } else {
            gpui::ElementId::from(("turning-text", index))
        };
        let mut text = div()
            .id(id)
            .size_full()
            .text_size(l.font * scale)
            .line_height(l.line * scale);
        if live {
            text = text
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(handle)
                .role(gpui::Role::Paragraph)
                .aria_label(format!("Page {}", index + 1))
                .aria_description(copy);
        }
        let folio = (l.foot * 0.35).clamp(px(12.), px(18.));
        let rule = |angle| {
            div()
                .h(px(1.))
                .w(folio * 1.65)
                .bg(wash(angle, 0x80552400, 0x8055248e))
        };
        frame
            .child(
                div()
                    .absolute()
                    .left(offset)
                    .w(l.width)
                    .top(l.top)
                    .bottom(l.foot)
                    .overflow_hidden()
                    .child(text.child(styled)),
            )
            .child(
                div()
                    .absolute()
                    .left(offset)
                    .w(l.width)
                    .h(l.foot)
                    .bottom_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .text_color(rgb(0x765c3a))
                    .text_size(folio)
                    .child(rule(90.))
                    .child((index + 1).to_string())
                    .child(rule(270.)),
            )
    }

    // Keep the gesture surface fixed while the visible book changes width.
    pub(super) fn closed_book(&self, l: PageLayout) -> Div {
        let board = l.closed();
        board.volume()
            .absolute()
            .top_0()
            .left((l.book_width() - board.book_width()) * 0.5)
            .child(binding::case(board, 0.))
            .child(self.cover(l, 1.))
    }

    pub(super) fn open_book(&self, l: PageLayout, page: usize) -> Div {
        let facing = l.columns == 2;
        let current = !self.closed && self.page == page;
        let mut book = div()
            .absolute()
            .inset_0()
            .child(self.page_leaf(l, page, facing, current).left(px(EDGE)));
        if facing {
            book = book.child(
                self.page_leaf(l, page + 1, false, current)
                    .left(px(EDGE) + l.leaf),
            );
        }
        book
    }

    pub(super) fn spread(&self, l: PageLayout, w: &mut Window, cx: &Context<Bluefin>) -> Div {
        let turn = self.transition(w, cx);
        let progress = self.page as f32 / self.pages.len().max(1) as f32;
        let mut scene = match turn {
            Some((None, to, t)) if l.columns == 2 => l.volume().child(self.opening(l, to, t)),
            None if self.closed => l.volume().cursor_pointer().child(self.closed_book(l)),
            _ => l.volume().child(binding::case(l, progress)).child(match turn {
                Some((from, to, t)) => self.turning(l, from, to, t),
                None => self.open_book(l, self.page),
            }),
        };
        if let Some(zoom) = self
            .touch
            .scale
            .or(self.touch.wheel)
            .filter(|_| !self.closed)
        {
            scene = scene.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .bg(rgba(0x332417ed))
                            .text_color(rgb(binding::PAPER))
                            .rounded_full()
                            .px_5()
                            .py_3()
                            .text_size(px(18.))
                            .child(format!("Aa   {:.0}%", zoom * 100.)),
                    ),
            );
        }
        scene.child(Self::gesture_layer(cx))
    }
}
