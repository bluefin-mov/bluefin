//! One-finger pull from the body of a page. The normal scroll and native
//! player controls own the gesture until a downward release is confirmed.
#[derive(Default)]
pub(super) struct Pull {
    start: Option<(u64, f32, f32)>,
    dragging: bool,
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
            self.start = (single
                && x > width * 0.1
                && x < width * 0.9
                && y > height * 0.18
                && y < height * 0.76)
                .then_some((id, x, y));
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
            return dy >= (height * 0.15).clamp(55., 112.) && dy > 2. * dx;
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
                            ui.pull = Pull::default();
                            return;
                        }
                        #[cfg(target_family = "wasm")]
                        if ui.room.studio.adjusting && ui.room.heritage() {
                            ui.pull = Pull::default();
                            ui.room.swipe = None;
                            return;
                        }
                        if ui.playing.as_ref().is_some_and(|t| t.screen_media()) {
                            let (x, y) = (f32::from(e.position.x), f32::from(e.position.y));
                            if e.phase == Started {
                                ui.room.swipe = Some((e.id.0, x, y));
                            }
                            if e.phase == Ended
                                && let Some((id, ax, ay)) = ui.room.swipe.take()
                                && e.id.0 == id
                                && (x - ax).abs() > 48.
                                && (x - ax).abs() > 1.7 * (y - ay).abs()
                            {
                                ui.room.change(if x < ax { 1 } else { -1 });
                                ui.pull = Pull::default();
                                w.prevent_default();
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            }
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
        let nav = Layout::new(&self.order, width, area.size.height.into(), self.television);
        let margin = if nav.compact { 10. } else { 22. };
        let rail = if nav.side {
            if nav.compact { 184. } else { 222. }
        } else {
            0.
        };
        let dock = !self.television;
        let travel = if dock {
            f32::from(area.bottom()) - margin - if nav.side || nav.top { 0. } else { 74. } - 62.
        } else {
            f32::from(viewport.height)
        }
        .max(1.);
        let reduced = motion::reduced(cx);
        let (y, done) = self.slide.sample(motion::now(), travel, reduced);
        if done || (y == 0. && self.slide.settling.is_some_and(|(_, close)| !close)) {
            self.slide = Default::default();
            #[cfg(target_family = "wasm")]
            if !done {
                self.move_video(0., 0., 1., 0.);
            }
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
        #[cfg(target_family = "wasm")]
        {
            // Move the native decoder's surface with the card. The first
            // portion of the pull follows the finger without any easing.
            let t = ((progress - 0.14) / 0.86).clamp(0., 1.);
            let t = t * t * (3. - 2. * t);
            let (center_x, center_y, end_scale) =
                self.video_element().map_or((0., 0., 1.), |video| {
                    let vw = video.client_width().max(1) as f32;
                    let vh = video.client_height().max(1) as f32;
                    (
                        video.offset_left() as f32 + vw * 0.5,
                        video.offset_top() as f32,
                        (80. / vw).min(45. / vh).min(1.),
                    )
                });
            let dx = (f32::from(area.left()) + rail + margin + 49. - center_x) * t;
            let dy = y * (1. - t) + (travel + 31. - center_y) * t;
            let scale = 1. - (1. - end_scale) * t;
            self.move_video(dy, radius + 38. * t, scale, dx);
        }
        if y <= 0. {
            return None;
        }

        // Render the actual destination at its existing scroll position.
        // Translate a fixed-size player inside a shrinking clip. Its controls
        // keep the same layout throughout the gesture.
        let page = self.scene(w, cx, Layer::Backdrop);
        let player = self.scene(w, cx, Layer::Card);
        let landing = if dock {
            ((progress - 0.50) * 2.).clamp(0., 1.)
        } else {
            0.
        };
        // Fade the controls before the travelling artwork crosses the header.
        let controls = if dock {
            1. - motion::ease((progress - 0.16) / 0.24)
        } else {
            1.
        };
        let inset = margin * curve;
        let left = (f32::from(area.origin.x) + rail) * landing + inset;
        let right = f32::from(viewport.width - area.right()) * landing + inset;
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
