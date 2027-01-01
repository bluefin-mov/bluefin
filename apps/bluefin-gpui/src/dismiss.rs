//! One-finger pull from the body of a page. The normal scroll and native
//! player controls own the gesture until a downward release is confirmed.
#[derive(Default)]
pub(super) struct Pull {
    start: Option<(u64, f32, f32)>,
    dragging: bool,
    full_card: bool,
}

// A gesture sample is expressed in viewport points. The native video
// element and GPUI pass through the same release and cancellation path.
#[derive(Clone, Copy)]
pub(super) enum Drag {
    Track(f32),
    Release(bool),
}

#[derive(Default)]
pub(super) struct Slide {
    distance: f32,
    #[cfg(target_family = "wasm")]
    pub(super) preview: Option<(gpui::Point<gpui::Pixels>, f32)>,
    settling: Option<(f64, bool)>,
}

impl Slide {
    pub(super) fn open(&mut self, now: f64) {
        self.distance = f32::MAX;
        self.settling = Some((now, false));
    }
    pub(super) fn input(&mut self, drag: Drag, now: f64) {
        if matches!(self.settling, Some((_, true))) {
            return;
        }
        match drag {
            Drag::Track(y) => {
                self.distance = y;
                self.settling = None;
            }
            Drag::Release(close) => self.settling = Some((now, close)),
        }
    }

    fn sample(&self, now: f64, travel: f32, reduced: bool) -> (f32, bool) {
        let from = self.distance.min(travel);
        if let Some((start, close)) = self.settling {
            let duration = if close {
                245.
            } else if self.distance >= travel {
                285.
            } else {
                205.
            };
            let t = ((now - start) / duration).clamp(0., 1.) as f32;
            if reduced || t >= 1. {
                return (0., close);
            }
            // Decelerate into the dock. A cancelled gesture returns without
            // overshooting the top safe area.
            let to = if close { travel } else { 0. };
            let amount = if close {
                super::motion::settle(t)
            } else {
                super::motion::settle(t)
            };
            (from + (to - from) * amount, false)
        } else {
            (if reduced { 0. } else { from }, false)
        }
    }
}

impl Pull {
    pub(super) fn player(
        &mut self,
        id: u64,
        kind: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> Option<Drag> {
        let down = self.start;
        let close = self.pointer(id, kind, x, y, width, height);
        if self.start.is_none() {
            return (std::mem::take(&mut self.dragging) || close).then_some(Drag::Release(close));
        }
        let (_, x0, y0) = down?;
        let dy = y - y0;
        if self.dragging || (dy > 8. && dy > (x - x0).abs() * 1.5) {
            self.dragging = true;
            return Some(Drag::Track(dy.max(0.)));
        }
        None
    }

    pub(super) fn pointer(
        &mut self,
        id: u64,
        kind: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> bool {
        if kind == "pointerdown" {
            let single = self.start.is_none();
            let inside = if self.full_card {
                (0.0..width).contains(&x) && (0.0..height).contains(&y)
            } else {
                x > width * 0.1 && x < width * 0.9 && y > height * 0.18 && y < height * 0.76
            };
            self.start = (single && inside).then_some((id, x, y));
            return false;
        }
        let Some((finger, x0, y0)) = self.start else {
            return false;
        };
        let dx = (x - x0).abs();
        let dy = y - y0;
        if finger != id || dy < -12. || dx > (dy * 0.75).max(18.) || kind == "pointercancel" {
            self.start = None;
        } else if kind == "pointerup" {
            self.start = None;
            let threshold = if self.full_card { 48. } else { (height * 0.15).clamp(55., 112.) };
            return dy >= threshold && dy > 2. * dx;
        }
        false
    }
}

#[cfg(not(target_os = "tvos"))]
use super::*;

#[cfg(not(target_os = "tvos"))]
impl Bluefin {
    pub(super) fn dismissible(&self) -> bool {
        if self.television || self.searching {
            return false;
        }
        if self.player.is_some() {
            return true;
        }
        if let Some(reader) = &self.reader {
            return reader.at_top();
        }
        if self.detail.is_some() {
            return self.detail_scroll.offset().y >= px(-0.5);
        }
        if self.shelf == Shelf::Guide {
            return self.guide.expanded && self.guide.scroll.offset().y >= px(-0.5);
        }
        (self.parent.is_some() || self.shelf == Shelf::Live) && self.scroll.offset().y >= px(-0.5)
    }
}

#[cfg(not(target_os = "tvos"))]
pub(super) fn listener(cx: &Context<Bluefin>) -> gpui::Div {
    let owner = cx.weak_entity();
    div().absolute().inset_0().child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let mouse = owner.clone();
                let album = move |phase, p, cx: &mut gpui::App| {
                    mouse
                        .update(cx, |ui, cx| {
                            if ui.music.expanded()
                                && ui.can_pull_player()
                                && !ui.tuner.adjusting()
                                && ui.music.swipe_album(None, phase, p)
                            {
                                cx.notify();
                            }
                        })
                        .ok();
                };
                let down = album.clone();
                w.on_mouse_event(move |e: &gpui::MouseDownEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture && e.button == gpui::MouseButton::Left
                    {
                        down(gpui::TouchPhase::Started, e.position, cx)
                    }
                });
                w.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture && e.button == gpui::MouseButton::Left
                    {
                        album(gpui::TouchPhase::Ended, e.position, cx)
                    }
                });
                w.on_mouse_event(move |e: &gpui::TouchEvent, phase, w, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    use gpui::TouchPhase::*;
                    let kind = match e.phase {
                        Started => "pointerdown",
                        Moved => "pointermove",
                        Ended => "pointerup",
                        Cancelled => "pointercancel",
                    };
                    let _ = owner.update(cx, |ui, cx| {
                        if !ui.dismissible() {
                            ui.pull = Pull::default();
                            return;
                        }
                        if ui.player.is_some() && (ui.scrubbing() || ui.tuner.adjusting()) {
                            ui.music.album_drag = None;
                            ui.pull = Pull::default();
                            return;
                        }
                        #[cfg(target_family = "wasm")]
                        if ui.room.studio.pan && ui.room.heritage() && !ui.music.expanded() {
                            ui.pull = Pull::default();
                            return;
                        }
                        if ui.music.expanded()
                            && ui.can_pull_player()
                            && ui.music.swipe_album(Some(e.id.0), e.phase, e.position)
                        {
                            ui.pull = Pull::default();
                            w.prevent_default();
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                        // Scrollable music panels own their gesture. Do not let
                        // it fall through to the generic page-dismiss handler.
                        if ui.music.expanded() && !ui.can_pull_player() {
                            ui.pull = Pull::default();
                            return;
                        }
                        if e.phase == Started {
                            ui.pull.full_card = ui.music.expanded() && ui.player.is_some();
                        }
                        if ui.player.is_some() && ui.can_pull_player() {
                            if let Some(drag) = ui.pull.player(
                                e.id.0,
                                kind,
                                (e.position.x - bounds.origin.x).into(),
                                (e.position.y - bounds.origin.y).into(),
                                bounds.size.width.into(),
                                bounds.size.height.into(),
                            ) {
                                ui.slide.input(drag, motion::now());
                                w.stop_touch_momentum();
                                w.prevent_default();
                                cx.stop_propagation();
                                cx.notify();
                            }
                            return;
                        }
                        if ui.pull.pointer(
                            e.id.0,
                            kind,
                            (e.position.x - bounds.origin.x).into(),
                            (e.position.y - bounds.origin.y).into(),
                            bounds.size.width.into(),
                            bounds.size.height.into(),
                        ) {
                            w.stop_touch_momentum();
                            w.prevent_default();
                            cx.stop_propagation();
                            if ui.player.is_none()
                                && ui.reader.is_none()
                                && ui.detail.is_none()
                                && ui.shelf == Shelf::Guide
                            {
                                ui.close_expanded_guide();
                                ui.changed(cx);
                            } else {
                                ui.key(
                                    &KeyDownEvent {
                                        keystroke: gpui::Keystroke::parse("escape").unwrap(),
                                        is_held: false,
                                        prefer_character_input: false,
                                    },
                                    w,
                                    cx,
                                );
                            }
                        }
                    });
                });
            },
        )
        .size_full(),
    )
}

#[cfg(not(target_os = "tvos"))]
impl Bluefin {
    pub(super) fn moving_player(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if self.player.is_none() || (self.slide.distance == 0. && self.slide.settling.is_none()) {
            return None;
        }
        let area = visible_area(w);
        let viewport = w.viewport_size();
        let width = f32::from(area.size.width);
        let mut nav = Layout::new(&self.order, width, area.size.height.into(), self.television);
        self.strip.apply(&mut nav, &self.order);
        let expanded = self.shelf == Shelf::Guide && self.guide.expanded && self.detail.is_none();
        if expanded {
            nav.side = false;
            nav.top = false;
            nav.compact = true;
        }
        let margin = if nav.compact {
            10.
        } else if nav.top {
            32.
        } else {
            22.
        };
        let rail = if nav.side {
            if nav.compact { 184. } else { 222. }
        } else {
            0.
        };
        let dock = !self.television;
        let travel = if dock {
            f32::from(area.bottom())
                - margin
                - if expanded || nav.side || nav.top {
                    0.
                } else {
                    74.
                }
                - 62.
        } else {
            f32::from(viewport.height)
        }
        .max(1.);
        let reduced = motion::reduced(cx);
        let (y, done) = self.slide.sample(motion::now(), travel, reduced);
        if done || (y == 0. && self.slide.settling.is_some_and(|(_, close)| !close)) {
            self.slide = Default::default();
            if done {
                self.dock_music();
                self.presented = false;
                self.changed(cx);
            }
            return None;
        }
        if self.slide.settling.is_some() {
            w.request_animation_frame();
        }
        let progress = y / travel;
        let curve = motion::ease(progress * 3.);
        let radius = (26. - 6. * progress) * curve;
        if y <= 0. {
            return None;
        }

        // Render the actual destination at its existing scroll position.
        // Translate a fixed-size player inside a shrinking clip. Its controls
        // keep the same layout throughout the gesture.
        let page = self.scene(w, cx, Layer::Backdrop);
        let landing = if dock {
            ((progress - 0.50) * 2.).clamp(0., 1.)
        } else {
            0.
        };
        let target = if !nav.side && !nav.top {
            margin.max((width - 580.) * 0.5)
        } else if self.page_bleeds(&nav) {
            0.
        } else {
            margin
        };
        let inset = (margin + (target - margin) * landing) * curve;
        let left = (f32::from(area.origin.x) + rail) * landing + inset;
        let right = f32::from(viewport.width - area.right()) * landing + inset;
        #[cfg(target_family = "wasm")]
        {
            // While the TV is visible, use its actual moving screen bounds.
            // As it fades, converge on the preview at the top of the card.
            let t = ((progress - 0.18) / 0.82).clamp(0., 1.);
            self.slide.preview = (dock && t > 0.).then_some((
                gpui::point(px(left + 48.), px(y + 31.)),
                t * t * (3. - 2. * t),
            ));
        }
        let player = self.scene(w, cx, Layer::Card);
        // Fade the controls before the travelling artwork crosses the header.
        let controls = if dock {
            1. - motion::ease((progress - 0.16) / 0.24)
        } else {
            1.
        };
        let height = if dock {
            (f32::from(viewport.height) * (1. - progress) + 62. * progress).max(62.)
        } else {
            viewport.height.into()
        };
        let mut card = div()
            .absolute()
            .top(px(y))
            .left(px(left))
            .right(px(right))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(radius))
            .shadow_lg()
            .bg(rgb(NAVY))
            .when(dock || self.is_recording(), |d| {
                d.bg(linear_gradient(
                    155.,
                    linear_color_stop(rgb(0x293547), 0.),
                    linear_color_stop(rgb(0x101c2b), 1.),
                ))
            })
            .when(!dock && !self.is_recording(), |d| {
                d.bg(rgb(
                    if self.appearance.unwrap_or_else(|| w.appearance()) == WindowAppearance::Light
                    {
                        material::PAPER
                    } else {
                        NAVY
                    },
                ))
            })
            .when(dock && self.music.expanded(), |d| {
                d.child(self.music.album_background().opacity(controls))
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(-left))
                    .w(viewport.width)
                    .h(viewport.height)
                    .opacity(controls)
                    .child(player),
            );
        if landing > 0.
            && let Some(mini) = self.landing_player(width, cx)
        {
            card = card.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .opacity(landing)
                    .child(mini),
            );
        }
        if self.music.expanded()
            && let Some(sleeve) = self.moving_sleeve(
                progress * progress * (3. - 2. * progress),
                left,
                f32::from(viewport.width) - left - right,
            )
        {
            card = card.child(sleeve);
        }
        card = card.child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .border_1()
                .border_color(rgba((SILVER << 8) | (curve * 65.) as u32)),
        );
        Some(
            div()
                .relative()
                .size_full()
                .overflow_hidden()
                .when(cfg!(target_family = "wasm"), |d| d.font_family("Inter"))
                .child(page)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba((NAVY << 8) | (112. * (1. - progress)) as u32)),
                )
                .child(card)
                .child(div().absolute().inset_0().occlude().child(listener(cx))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Drag, Pull, Slide};

    #[test]
    fn card_tracks_then_returns_or_completes_at_any_refresh_rate() {
        for hz in [30., 60., 90., 120., 144.] {
            for close in [false, true] {
                let mut slide = Slide::default();
                slide.input(Drag::Track(84.), 0.);
                assert_eq!(slide.sample(0., 600., false), (84., false));
                assert_eq!(slide.sample(0., 600., true), (0., false));
                slide.input(Drag::Release(close), 10.);
                assert_eq!(slide.sample(10., 600., true), (0., close));
                let mut previous = 84.;
                for frame in 0..50 {
                    let (y, done) = slide.sample(10. + f64::from(frame) * 1000. / hz, 600., false);
                    if done || y == 0. {
                        assert_eq!(done, close);
                        break;
                    }
                    assert!(if close { y >= previous } else { y <= previous });
                    previous = y;
                }
                assert_eq!(slide.sample(300., 600., false), (0., close));
            }
        }
    }

    #[test]
    fn music_pull_includes_the_lower_controls_and_preserves_horizontal_movement() {
        let mut pull = Pull { full_card: true, ..Default::default() };
        for (x, y) in [(6., 22.), (393., 680.), (160., 734.)] {
            assert!(!pull.pointer(1, "pointerdown", x, y, 400., 800.));
            assert!(pull.pointer(1, "pointerup", x, y + 55., 400., 800.));
        }
        assert!(!pull.pointer(1, "pointerdown", 90., 660., 400., 800.));
        assert!(!pull.pointer(1, "pointerup", 180., 715., 400., 800.));
    }

    #[test]
    fn dismisses_once_only_after_an_uninterrupted_downward_pull() {
        let mut state = Pull::default();
        let mut event = |id, kind, x, y| state.pointer(id, kind, x, y, 400., 800.);
        for (id, kind, x, y) in [
            (2, "pointerdown", 200., 310.),
            (1, "pointermove", 250., 310.),
            (1, "pointermove", 200., 270.),
            (1, "pointercancel", 200., 450.),
        ] {
            assert!(!event(1, "pointerdown", 200., 300.));
            assert!(!event(id, kind, x, y));
            assert!(!event(1, "pointerup", 200., 500.));
        }
        for (start, end) in [(300., 333.), (680., 795.), (15., 180.)] {
            assert!(!event(1, "pointerdown", 200., start));
            assert!(!event(1, "pointerup", 200., end));
        }
        assert!(!event(1, "pointerdown", 200., 300.));
        assert!(!event(1, "pointermove", 214., 452.));
        assert!(event(1, "pointerup", 210., 470.));
        assert!(!event(1, "pointerup", 210., 480.));
    }
}
