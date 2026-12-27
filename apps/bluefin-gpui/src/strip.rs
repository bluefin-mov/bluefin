//! The rail has one source of truth for hit tests, drag previews and saved order.
//! The ellipsis stays put while the destinations slide underneath the viewport.
use super::*;
use crate::motion;
use gpui::{DispatchPhase, MouseButton, Pixels, Point, TouchPhase};

// tvOS uses the focus engine and has no touch surface over this menu.
#[cfg(target_os = "tvos")]
pub(super) fn floating_menu_input() -> impl IntoElement {
    gpui::Empty
}

// The shelf extends behind the floating menu. Its rectangular scroll bounds
// include the ellipsis as well as the draggable strip. Use the painted menu
// bounds so a new contact anywhere on it immediately belongs to navigation.
#[cfg(not(target_os = "tvos"))]
pub(super) fn floating_menu_input() -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            window.on_mouse_event(move |e: &gpui::TouchEvent, phase, window, _| {
                if phase == DispatchPhase::Capture
                    && e.phase == TouchPhase::Started
                    && bounds.contains(&e.position)
                {
                    window.stop_touch_momentum();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

#[derive(Default)]
pub(super) struct Strip {
    offset: f32,
    wheel: f32,
    snap: Option<(f64, f32)>,
    press: Option<Press>,
    stride: f32,
    measured: f32,
    slots: usize,
    side: bool,
    shift: Shift,
    last: Option<Entry>,
    focus: Option<(f64, f32)>,
    lowering: Option<f64>,
}

// Keep the displayed position of every moving neighbor when a finger
// crosses another slot before the previous movement has finished.
#[derive(Default)]
struct Shift {
    start: f64,
    from: Vec<f32>,
}

impl Shift {
    fn at(&self, slot: usize, now: f64) -> f32 {
        let to = slot as f32;
        let Some(&from) = self.from.get(slot) else {
            return to;
        };
        from + (to - from) * motion::ease(((now - self.start) / 138.) as f32)
    }

    fn move_slot(&mut self, now: f64, count: usize, from: usize, to: usize, finger: f32) {
        self.from = (0..count).map(|i| self.at(i, now)).collect();
        self.from.remove(from);
        self.from.insert(to, finger);
        self.start = now;
    }
}

#[derive(Clone, Copy)]
struct Press {
    cross: f32,
    cancelled: bool,
    contact: Option<u64>,
    start: f32,
    last: f32,
    down: f64,
    sampled: f64,
    velocity: f32,
    origin: f32,
    index: usize,
    destination: usize,
    sliding: bool,
    lifted: bool,
    scrub: bool,
    edge_at: f64,
}

impl Press {
    // Keep the point the user grabbed under the finger, even off center.
    fn dragged(&self, stride: f32, slots: usize) -> f32 {
        (self.index as f32 - self.origin + (self.last - self.start) / stride)
            .clamp(0., slots.saturating_sub(1) as f32)
    }

    fn edge(&self, stride: f32, slots: usize) -> f32 {
        if (self.last - self.start).abs() < 7. {
            return 0.;
        }
        if self.last < stride * 0.27 {
            -1.
        } else if self.last > stride * (slots as f32 - 0.27) {
            1.
        } else {
            0.
        }
    }
}

fn position(point: Point<Pixels>, side: bool) -> f32 {
    if side { point.y.into() } else { point.x.into() }
}

// A slightly underdamped lens leads the selection, then settles. Time is
// sampled directly, so a missed frame doesn't delay the next input.
const FLIGHT_MS: f32 = 255.;
fn flight(t: f32) -> f32 {
    if t >= 1. {
        return 1.;
    }
    let u = t.max(0.) * 6.25;
    1. - (-u).exp() * (u.cos() + u.sin())
}

impl Strip {
    pub(super) fn reset(&mut self) {
        *self = Self::default()
    }
    fn align(&mut self, slots: usize, side: bool, count: usize, active: usize) {
        if self.slots != slots || self.side != side {
            self.reset();
            self.slots = slots;
            self.offset = active.saturating_sub(slots.saturating_sub(1)) as f32;
            self.side = side;
        }
        self.offset = self.offset.clamp(0., count.saturating_sub(slots) as f32);
    }
    pub(super) fn apply(&self, nav: &mut Layout, order: &[Shelf]) {
        if !nav.top && self.side == nav.side && self.slots + 1 == nav.entries.len() {
            for (slot, tab) in nav.entries[..self.slots]
                .iter_mut()
                .zip(order.iter().skip(self.offset.round() as usize))
            {
                *slot = Entry::Page(*tab)
            }
        }
    }
    // Store the logical destination immediately. Another input interrupts
    // the motion at its current visible position, even between frames.
    fn visible_offset(&self, now: f64) -> f32 {
        self.snap.map_or(self.offset, |(start, distance)| {
            self.offset + distance * (1. - motion::ease(((now - start) / 145.) as f32))
        })
    }
    pub(super) fn scroll(&mut self, delta: isize, count: usize) -> bool {
        self.scroll_at(delta, count, motion::now())
    }
    fn scroll_at(&mut self, delta: isize, count: usize, now: f64) -> bool {
        let from = self.offset;
        let to =
            ((from as isize) + delta).clamp(0, count.saturating_sub(self.slots) as isize) as f32;
        if to != from {
            self.snap = Some((now, self.visible_offset(now) - to));
            self.offset = to;
            true
        } else {
            false
        }
    }
    fn tween(&mut self, w: &mut Window, reduce: bool, now: f64) -> f32 {
        let at = self.visible_offset(now);
        if !reduce && at != self.offset {
            w.request_animation_frame();
            return at;
        }
        self.snap = None;
        self.offset
    }
    fn lift(&mut self) {
        if let Some(p) = &mut self.press
            && !p.sliding
            && !p.cancelled
            && motion::now() - p.down >= 350.
        {
            p.lifted = true;
        }
    }
    fn update(&mut self, point: f32, stride: f32, count: usize) {
        self.lift();
        let Some(p) = &mut self.press else { return };
        let max = count.saturating_sub(self.slots) as f32;
        let delta = point - p.start;
        let now = motion::now();
        let dt = (now - p.sampled) as f32;
        if dt > 0. && (p.last != point || dt > 56.) {
            let speed = (p.last - point) / stride.max(1.) / dt;
            // Low-pass in time, not event count. A stopped or reversing
            // finger must not inherit momentum from the previous stroke.
            let keep = if dt > 65. || speed * p.velocity < 0. {
                0.
            } else {
                (-dt / 28.).exp()
            };
            p.velocity = keep * p.velocity + (1. - keep) * speed;
            p.sampled = now;
        }
        p.last = point;
        if p.lifted {
            let now = motion::now();
            let direction = p.edge(stride, self.slots);
            if direction == 0. {
                p.edge_at = now + 175.;
            } else if now >= p.edge_at {
                let next = (self.offset + direction).clamp(0., max);
                if next != self.offset {
                    self.snap = Some((now, self.offset - next));
                    self.offset = next;
                }
                p.edge_at = now + 210.;
            }
            let finger = p.dragged(stride, self.slots) + self.offset;
            let to = finger.round().clamp(0., (count - 1) as f32) as usize;
            if p.destination != to {
                self.shift.move_slot(now, count, p.destination, to, finger);
                p.destination = to;
            }
        } else if delta.abs() > 7. || p.sliding {
            self.snap = None;
            if !p.sliding {
                // An outward swipe at the end still scrolls to more pages.
                // A drag into the visible tabs from the selection previews
                // them instead. Keep ownership until release or cancel.
                let slot = p.index as f32 - p.origin.round();
                if (delta < 0. && slot <= 0.) || (delta > 0. && slot >= self.slots as f32 - 1.) {
                    p.scrub = false;
                }
            }
            p.sliding = true;
            if p.scrub {
                self.offset = p.origin.round();
                p.destination = (p.dragged(stride, self.slots).round() as usize
                    + self.offset as usize)
                    .min(count - 1);
            } else {
                self.offset = (p.origin - delta / stride).clamp(0., max);
            }
        }
    }
}

impl Bluefin {
    #[cfg(not(target_os = "tvos"))]
    fn rail_contact(
        &mut self,
        contact: Option<u64>,
        phase: TouchPhase,
        point: Point<Pixels>,
        bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let strip = &mut self.strip;
        let local = position(point - bounds.origin, strip.side);
        let stride = if strip.side {
            strip.stride
        } else {
            f32::from(bounds.size.width) / strip.slots.max(1) as f32
        };
        strip.measured = stride;
        if phase == TouchPhase::Started {
            if !bounds.contains(&point) || strip.slots == 0 {
                return false;
            }
            if let Some(p) = &mut strip.press {
                if p.contact.is_some() {
                    p.cancelled = true;
                    return true;
                }
                // A mouse-up outside this window may never arrive.
                strip.offset = p.origin.round();
                strip.snap = None;
                strip.press = None;
            }
            let down = motion::now();
            let origin = strip.visible_offset(down);
            let index = (origin + local / stride).floor() as usize;
            if index >= self.order.len() {
                return false;
            }

            strip.wheel = 0.;
            strip.offset = origin.round();
            strip.snap = Some((down, origin - strip.offset));
            strip.press = Some(Press {
                cross: position(point, !strip.side),
                cancelled: false,
                contact,
                start: local,
                last: local,
                down,
                sampled: down,
                velocity: 0.,
                origin,
                index,
                destination: index,
                lifted: false,
                sliding: false,
                scrub: self.preferences.glass
                    && !strip.side
                    && strip.last == Some(Entry::Page(self.order[index]))
                    && (origin - strip.offset).abs() < 0.05,
                edge_at: down + 550.,
            });
            let delay = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(365));
            cx.spawn(async move |owner, cx| {
                delay.await;
                let _ = owner.update(cx, |this, cx| {
                    if this
                        .strip
                        .press
                        .is_some_and(|p| p.down == down && !p.sliding)
                    {
                        this.strip.lift();
                        cx.notify();
                    }
                });
            })
            .detach();
            w.focus(&self.focus, cx);
        } else {
            if strip.press.is_none_or(|p| p.contact != contact) {
                return false;
            }
            if let Some(p) = strip.press.as_mut()
                && !p.sliding
                && !p.lifted
                && (position(point, !strip.side) - p.cross).abs() > 13.
                && (local - p.start).abs() < 9.
            {
                p.cancelled = true;
            }
            // A busy frame can deliver a queued up-event after the hold
            // deadline. Only lift on a timer or movement, never on release
            // of an otherwise stationary tap.
            let tap = phase == TouchPhase::Ended
                && strip
                    .press
                    .is_some_and(|p| !p.sliding && !p.lifted && (local - p.start).abs() <= 7.);
            if !tap && phase != TouchPhase::Cancelled && !strip.press.is_some_and(|p| p.cancelled) {
                strip.update(local, stride, self.order.len());
            }
            if phase != TouchPhase::Moved {
                let p = strip.press.take().unwrap();
                if phase == TouchPhase::Cancelled || p.cancelled {
                    strip.shift.from.clear();
                    strip.offset = p.origin.round();
                    strip.snap = None;
                } else if p.lifted {
                    let now = motion::now();
                    let finger = p.dragged(stride, strip.slots) + strip.visible_offset(now);
                    strip.shift.move_slot(
                        now,
                        self.order.len(),
                        p.destination,
                        p.destination,
                        finger,
                    );
                    if p.destination != p.index {
                        let saved = self.selected;
                        let tab = self.order[p.index];
                        self.reorder(p.index, p.destination as isize - p.index as isize);
                        if self.order[p.destination] != tab {
                            self.strip.shift.from.clear();
                        }
                        if self.shelf != Shelf::More {
                            self.selected = saved;
                        }
                    }
                } else if p.sliding && p.scrub {
                    let now = motion::now();
                    let at = p.dragged(stride, strip.slots) + strip.offset;
                    let outside = (position(point, !strip.side) - p.cross).abs() > 48.;
                    let tab = if outside { p.index } else { p.destination };
                    let target = Entry::Page(self.order[tab]);
                    strip.last = Some(target);
                    strip.focus = Some((now, at));
                    strip.lowering = Some(now);
                    if tab != p.index {
                        self.go_to(target);
                    }
                } else if p.sliding {
                    let from = strip.offset;
                    let glide = if motion::reduced(cx) || motion::now() - p.sampled > 60. {
                        0.
                    } else {
                        (p.velocity * 82.).clamp(-1.6, 1.6)
                    };
                    let mut destination = (from + glide)
                        .round()
                        .clamp(0., self.order.len().saturating_sub(strip.slots) as f32);
                    if destination == p.origin.round()
                        && glide.abs() < 0.35
                        && (from - p.origin).abs() > 0.28
                    {
                        destination = (p.origin.round() + (from - p.origin).signum())
                            .clamp(0., self.order.len().saturating_sub(strip.slots) as f32);
                    }
                    strip.offset = destination;
                    strip.snap = Some((motion::now(), from - destination));
                    self.menu_slot = None;
                } else if bounds.contains(&point) {
                    self.go_to(Entry::Page(self.order[p.index]));
                }
            }
        }
        if phase == TouchPhase::Ended {
            self.changed(cx);
        } else {
            cx.notify()
        }
        true
    }

    #[cfg(not(target_os = "tvos"))]
    pub(super) fn strip_control(
        &mut self,
        nav: &Layout,
        ink: u32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let side = nav.side;
        let slots = nav.entries.len() - 1;
        let count = self.order.len();
        let stride = if side {
            if nav.compact { 47. } else { 53. }
        } else {
            0.
        };
        let reduce = motion::reduced(cx);
        let strip = &mut self.strip;
        strip.align(
            slots,
            side,
            count,
            self.order
                .iter()
                .position(|s| *s == self.shelf)
                .unwrap_or_default(),
        );
        strip.stride = stride;
        if let Some(p) = strip.press.filter(|p| p.lifted) {
            if strip.measured > 0. {
                strip.update(p.last, strip.measured, count);
                let edge = p.edge(strip.measured, slots);
                if (edge < 0. && strip.offset > 0.)
                    || (edge > 0. && strip.offset < count.saturating_sub(slots) as f32)
                {
                    w.request_animation_frame();
                }
            }
        }
        let now = motion::now();
        let origin = strip.tween(w, reduce, now);
        let lifted = strip.press.filter(|p| p.lifted);
        let mut preview;
        let tabs = if let Some(p) = lifted {
            preview = self.order.clone();
            let tab = preview.remove(p.index);
            preview.insert(p.destination, tab);
            &preview
        } else {
            &self.order
        };
        if reduce || now - strip.shift.start >= 138. {
            strip.shift.from.clear();
        } else if !strip.shift.from.is_empty() {
            w.request_animation_frame();
        }
        let mut surface = div()
            .relative()
            .when(side, |d| d.w_full().h(px(stride * slots as f32)))
            .when(!side, |d| d.flex_1().min_w_0().h(px(50.)));
        let mut viewport = div().absolute().inset_0().overflow_hidden();
        let mut floating = None;
        let current = if self.in_menu {
            nav.entries[self
                .menu_slot
                .unwrap_or_else(|| nav.current(self.shelf))
                .min(nav.entries.len() - 1)]
        } else {
            Entry::Page(if self.shelf == Shelf::Live {
                Shelf::Guide
            } else {
                self.shelf
            })
        };
        if strip.last != Some(current) {
            strip.focus = strip
                .last
                .and_then(|old| tabs.iter().position(|s| Entry::Page(*s) == old))
                .map(|i| {
                    let from = i as f32;
                    let visible = strip.focus.map_or(from, |(start, previous)| {
                        previous + (from - previous) * flight((now - start) as f32 / FLIGHT_MS)
                    });
                    (now, visible)
                });
            strip.last = Some(current);
        }
        let place = move |d: gpui::Div, at: f32| {
            if side {
                d.left_0().top(px(stride * at)).w_full().h(px(stride - 3.))
            } else {
                d.top_0()
                    .left(gpui::relative(at / slots as f32))
                    .w(gpui::relative(1. / slots as f32))
                    .h_full()
            }
        };
        if let Some(active) = tabs.iter().position(|s| Entry::Page(*s) == current)
            && lifted.is_none_or(|p| p.destination != active)
        {
            let mut at = strip.shift.at(active, now);
            let mut spread = 0.;
            let mut lift = 0_f32;
            if let Some((start, from)) = strip.focus {
                let t = (now - start) as f32 / FLIGHT_MS;
                if !reduce && t < 1. && (at - from).abs() < slots as f32 && lifted.is_none() {
                    let progress = flight(t);
                    if self.preferences.glass {
                        // Stretch along the direction of travel. Only the
                        // lens deforms. Labels and hit areas stay stationary.
                        spread = (at - from).abs().min(1.5) * (progress * (1. - progress)) * 0.68;
                        if !side {
                            lift = if strip.lowering == Some(start) {
                                (1. - progress).max(0.)
                            } else {
                                (4. * progress * (1. - progress)).max(0.)
                            };
                        }
                    }
                    at = from + (at - from) * progress;
                    w.request_animation_frame();
                } else {
                    strip.focus = None;
                }
            }
            if let Some(p) = strip.press.filter(|p| p.scrub && !p.lifted && !p.cancelled) {
                if p.sliding {
                    at = p.dragged(strip.measured.max(1.), slots) + origin;
                }
                if !reduce {
                    let t = (now - p.down) as f32 / 135.;
                    lift = motion::settle(t);
                    if t < 1. {
                        w.request_animation_frame();
                    }
                }
            }
            if lift > 0.005 {
                let extra = (spread + 0.29 * lift).max(0.);
                floating = Some(
                    div()
                        .absolute()
                        .left(gpui::relative((at - origin - extra * 0.5) / slots as f32))
                        .w(gpui::relative((1. + extra) / slots as f32))
                        .top(px(-10. * lift))
                        .h(px(50. + 20. * lift))
                        .child(material::magnifier(ink, lift)),
                );
            } else {
                let lens = place(div().absolute().px(px(1.5)), at - origin - spread * 0.5);
                let lens = if side {
                    lens.h(px(stride * (1. + spread) - 3.))
                } else {
                    lens.w(gpui::relative((1. + spread) / slots as f32))
                };
                viewport = viewport.child(
                    lens.child(
                        div()
                            .size_full()
                            .relative()
                            .rounded_full()
                            .overflow_hidden()
                            .when(self.preferences.glass, |d| {
                                if spread.abs() > 0.001 {
                                    d.child(material::glass(1000., ink, true))
                                } else {
                                    d.child(material::rim(1000., ink, true))
                                }
                            })
                            .when(!self.preferences.glass, |d| {
                                d.bg(rgb(PERIWINKLE))
                                    .child(texture::layer(&self.selection, 1000.))
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .rounded_full()
                                            .bg(rgba(0xd4deff80)),
                                    )
                            }),
                    ),
                );
            }
        }
        // Paint the lifted item last so its label never passes behind a neighbor.
        let raised = lifted.map(|p| p.destination);
        for i in (0..tabs.len()).filter(|i| Some(*i) != raised).chain(raised) {
            let tab = tabs[i];
            let dragging = raised == Some(i);
            let at = if let Some(p) = lifted.filter(|_| dragging && strip.measured > 0.) {
                p.dragged(strip.measured, slots)
            } else {
                strip.shift.at(i, now) - origin
            };
            if at <= -1. || at >= slots as f32 {
                continue;
            }
            let selected = Entry::Page(tab) == current;
            let touching = floating.is_none()
                && self.preferences.glass
                && strip
                    .press
                    .is_some_and(|p| p.index == i && !p.sliding && !p.lifted && !p.cancelled);
            let color = if (selected || dragging) && !self.preferences.glass {
                NAVY
            } else {
                ink
            };
            let item = div()
                .id(("destination", i))
                .cursor_pointer()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .rounded_full()
                .overflow_hidden()
                .when(side, |d| {
                    d.px(px(if nav.compact { 12. } else { 17. }))
                        .gap(px(if nav.compact { 10. } else { 14. }))
                })
                .when(!side, |d| d.flex_col().justify_center().gap_1())
                .when(touching, |d| {
                    d.bg(rgba(0xffffff29))
                        .when(!selected, |d| d.child(material::rim(1000., ink, true)))
                })
                .when(dragging && self.preferences.glass, |d| {
                    d.child(material::glass(1000., ink, true))
                })
                .when(dragging && !self.preferences.glass, |d| {
                    d.bg(linear_gradient(
                        152.,
                        linear_color_stop(rgb(material::PAPER), 0.),
                        linear_color_stop(rgb(material::LILAC), 1.),
                    ))
                    .border_1()
                    .border_color(rgb(material::PAPER))
                })
                .when(
                    !selected && !dragging && !touching && floating.is_none(),
                    |d| d.hover(|d| d.bg(rgba(0xffffff16))),
                )
                .text_color(rgb(color))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(if !side {
                    nav.tab_label_size(tab)
                } else if nav.compact {
                    16.
                } else {
                    17.
                }))
                .child(
                    nav_icon(tab)
                        .size(px(if side { 22. } else { 23. }))
                        .text_color(rgb(color)),
                )
                .child(div().min_w_0().truncate().child(nav.label(tab)));
            viewport = viewport.child(place(div().absolute().px(px(1.5)), at).child(item));
        }
        surface = surface.child(viewport);
        if let Some(lens) = floating {
            surface = surface.child(lens);
        }
        let owner = cx.weak_entity();
        surface.child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let wheel = owner.clone();
                    w.on_mouse_event(move |e: &gpui::ScrollWheelEvent, phase, w, cx| {
                        if phase != DispatchPhase::Capture || !bounds.contains(&e.position) {
                            return;
                        }
                        w.prevent_default();
                        cx.stop_propagation();
                        let _ = wheel.update(cx, |this, cx| {
                            let strip = &mut this.strip;
                            if strip.press.is_some() {
                                return;
                            }
                            let delta = e.delta.pixel_delta(px(28.));
                            let d = if delta.x.abs() > delta.y.abs() {
                                delta.x
                            } else {
                                delta.y
                            };
                            strip.wheel -= f32::from(d);
                            let steps = (strip.wheel / 48.).trunc() as isize;
                            if steps != 0 {
                                strip.wheel -= steps as f32 * 48.;
                                if strip.scroll(steps.clamp(-3, 3), this.order.len()) {
                                    this.menu_slot = None;
                                    cx.notify();
                                }
                            }
                        });
                    });
                    let pointer = move |id: Option<u64>,
                                        phase: TouchPhase,
                                        point: Point<Pixels>,
                                        w: &mut Window,
                                        cx: &mut App| {
                        let done = owner
                            .update(cx, |this, cx| {
                                this.rail_contact(id, phase, point, bounds, w, cx)
                            })
                            .unwrap_or(false);
                        if done {
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    };
                    let touch = pointer.clone();
                    w.on_mouse_event(move |e: &gpui::TouchEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture {
                            touch(Some(e.id.0), e.phase, e.position, w, cx)
                        }
                    });
                    let down = pointer.clone();
                    w.on_mouse_event(move |e: &gpui::MouseDownEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            down(None, TouchPhase::Started, e.position, w, cx)
                        }
                    });
                    let up = pointer.clone();
                    w.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            up(None, TouchPhase::Ended, e.position, w, cx)
                        }
                    });
                    w.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture
                            && e.pressed_button == Some(MouseButton::Left)
                        {
                            pointer(None, TouchPhase::Moved, e.position, w, cx)
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_lifts_then_settles_without_a_frame_counter() {
        assert_eq!(flight(0.), 0.);
        assert!(flight(0.25) > 0.75);
        assert!((1.0..1.05).contains(&flight(0.5)));
        assert_eq!(flight(1.), 1.);
        assert_eq!(flight(2.), 1.);
    }

    fn started() -> Strip {
        let now = motion::now();
        Strip {
            slots: 4,
            press: Some(Press {
                cross: 0.,
                cancelled: false,
                contact: Some(1),
                start: 120.,
                last: 120.,
                down: now,
                sampled: now,
                velocity: 0.,
                origin: 0.,
                index: 1,
                destination: 1,
                lifted: false,
                sliding: false,
                scrub: false,
                edge_at: now + 665.,
            }),
            ..Default::default()
        }
    }
    #[test]
    fn interrupted_slide_continues_from_the_visible_position_at_any_refresh_rate() {
        for hz in [24, 60, 90, 120, 144, 240] {
            let mut strip = Strip {
                slots: 4,
                offset: 3.,
                snap: Some((0., -3.)),
                ..Default::default()
            };
            let mut previous = 0.;
            for frame in 0..=hz {
                let now = 1000. * f64::from(frame) / f64::from(hz);
                let visible = strip.visible_offset(now);
                assert!((previous..=3.).contains(&visible));
                if now >= 145. {
                    assert_eq!(visible, 3.);
                }
                previous = visible;
            }
            let start = 35.;
            let before = strip.visible_offset(start);
            assert!(strip.scroll_at(-1, 14, start));
            assert!((strip.visible_offset(start) - before).abs() < 0.0001);
            assert_eq!(strip.visible_offset(start + 150.), 2.);
        }
    }

    #[test]
    fn reversing_mid_drag_continues_from_each_visible_position() {
        let mut shift = Shift::default();
        shift.move_slot(10., 14, 1, 3, 2.7);
        let left = shift.at(1, 45.);
        let right = shift.at(2, 45.);
        assert!(left > 1. && left < 2.);
        shift.move_slot(45., 14, 3, 1, 1.4);
        assert_eq!(shift.at(2, 45.), left);
        assert_eq!(shift.at(3, 45.), right);
        assert_eq!(shift.at(3, 200.), 3.);
    }

    #[test]
    fn holding_at_the_edge_does_not_move_a_tab_until_dragged() {
        let mut p = started().press.unwrap();
        p.start = 2.;
        p.index = 0;
        p.last = 2.;
        assert_eq!(p.edge(80., 4), 0.);
        p.last += 32.;
        assert_eq!(p.dragged(80., 4), 0.4);
    }

    #[test]
    fn dragging_the_selection_previews_without_moving_the_strip() {
        let mut strip = started();
        strip.press.as_mut().unwrap().scrub = true;
        strip.update(237., 80., 14);
        assert_eq!(strip.offset, 0.);
        assert_eq!(strip.press.unwrap().destination, 2);
        strip.update(245., 80., 14);
        assert_eq!(strip.press.unwrap().destination, 3);
        strip.update(30., 80., 14);
        assert_eq!(strip.press.unwrap().destination, 0);
        assert!(strip.press.unwrap().scrub);
    }

    #[test]
    fn slow_swipe_never_becomes_an_edit_after_moving() {
        let mut strip = started();
        strip.update(90., 80., 14);
        strip.press.as_mut().unwrap().down -= 1000.;
        strip.update(40., 80., 14);
        let press = strip.press.unwrap();
        assert!(press.sliding && !press.lifted);
        assert_eq!(strip.offset, 1.);
        assert_eq!(press.destination, 1);
    }
    #[test]
    fn dragging_to_either_end_cannot_escape_the_order() {
        let mut strip = started();
        strip.press.as_mut().unwrap().down -= 1000.;
        for (x, index) in [(325., 13), (-10., 0)] {
            for _ in 0..20 {
                strip.press.as_mut().unwrap().edge_at = 0.;
                strip.update(x, 80., 14);
            }
            assert!(strip.press.unwrap().lifted);
            assert_eq!(strip.press.unwrap().destination, index);
        }
    }
    #[test]
    fn release_after_rotation_cannot_commit_a_stale_drop() {
        let mut strip = started();
        strip.align(6, true, 14, 12);
        assert!(strip.press.is_none());
        assert_eq!(strip.offset, 7.);
    }
}
