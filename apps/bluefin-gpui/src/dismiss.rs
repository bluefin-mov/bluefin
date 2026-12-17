//! One-finger pull from the body of a page. The normal scroll and native
//! player controls own the gesture until a downward release is confirmed.
#[derive(Default)]
pub(super) struct Pull {
    start: Option<(u64, f32, f32)>,
}

impl Pull {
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

#[cfg(test)]
mod tests {
    use super::Pull;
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
