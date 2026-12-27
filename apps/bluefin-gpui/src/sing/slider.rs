//! Preview pointer movement locally. Release commits one seek or mix change.
use super::*;
use gpui::{MouseButton, Pixels, TouchDragEvent, TouchPhase};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct Slider {
    pub(super) track: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(super) preview: Option<f32>,
}

#[derive(Clone, Copy)]
pub(super) enum Purpose {
    Lead,
    Center,
    Microphone,
    Seek,
    Recording,
}

impl Purpose {
    fn slider(self, ui: &mut Bluefin) -> &mut Slider {
        match self {
            Self::Seek | Self::Recording => &mut ui.music.seek,
            Self::Microphone => &mut ui.sing.microphone_slider,
            _ => &mut ui.sing.slider,
        }
    }

    fn release(self, ui: &mut Bluefin, x: Pixels, cx: &mut Context<Bluefin>) {
        let slider = self.slider(ui);
        if slider.preview.take().is_none() {
            return;
        }
        if let Some(fraction) = slider.fraction(x) {
            let level = (fraction * 100.).round() as u8;
            match self {
                Self::Lead => ui.sing_command(Control::Lead(Some(level)), cx),
                Self::Center => ui.sing_command(Control::Center(100 - level), cx),
                Self::Microphone => ui.sing_command(Control::MicLevel(level), cx),
                Self::Recording => ui.recording_seek(|_, duration| duration * f64::from(fraction)),
                Self::Seek => ui.music_seek(|out| out.status.duration * f64::from(fraction)),
            }
        }
        cx.notify();
    }
}

impl Slider {
    fn fraction(&self, x: Pixels) -> Option<f32> {
        let track = self.track.get()?;
        if track.size.width <= px(0.) {
            return None;
        }
        Some(((x - track.origin.x) / track.size.width).clamp(0., 1.))
    }

    pub(super) fn microphone(&self, level: u8, cx: &Context<Bluefin>) -> gpui::Div {
        let fraction = self.preview.unwrap_or(f32::from(level) / 100.);
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .text_sm()
            .child("Microphone")
            .child(self.bar(fraction, Purpose::Microphone, cx))
            .child(
                div()
                    .w(px(44.))
                    .text_right()
                    .child(format!("{:.0}%", fraction * 100.)),
            )
    }

    pub(super) fn view(&self, level: u8, lead: bool, cx: &Context<Bluefin>) -> gpui::Div {
        let level = self
            .preview
            .unwrap_or(f32::from(if lead { level } else { 100 - level }) / 100.);
        let purpose = if lead { Purpose::Lead } else { Purpose::Center };
        let shown = if !lead && level <= 0. {
            "Minimum".to_owned()
        } else {
            format!("{:.0}%", level * 100.)
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .text_sm()
            .child(if lead {
                "Lead vocals"
            } else {
                "Vocals · stereo reduction"
            })
            .child(self.bar(level, purpose, cx))
            .child(div().w(px(56.)).text_right().child(shown))
    }

    pub(super) fn bar(&self, level: f32, purpose: Purpose, cx: &Context<Bluefin>) -> gpui::Div {
        let track = self.track.clone();
        let release = move |this: &mut Bluefin,
                            event: &gpui::MouseUpEvent,
                            _: &mut Window,
                            cx: &mut Context<Bluefin>| {
            purpose.release(this, event.position.x, cx);
        };
        let owner = cx.weak_entity();
        let touch = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                w.on_mouse_event(move |event: &TouchDragEvent, phase, w, cx| {
                    if phase != gpui::DispatchPhase::Bubble
                        || !bounds.contains(&event.start_position)
                    {
                        return;
                    }
                    if event.phase == TouchPhase::Started {
                        w.prevent_default();
                    }
                    let _ = owner.update(cx, |this, cx| {
                        let x = event.position.x;
                        let slider = purpose.slider(this);
                        match event.phase {
                            TouchPhase::Started | TouchPhase::Moved => {
                                slider.preview = slider.fraction(x)
                            }
                            TouchPhase::Cancelled => slider.preview = None,
                            TouchPhase::Ended => purpose.release(this, x, cx),
                        }
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .inset_0();
        let fraction = gpui::relative(level);
        let seek = matches!(purpose, Purpose::Seek | Purpose::Recording);
        let width = if matches!(purpose, Purpose::Seek) {
            38.
        } else if seek {
            32.
        } else {
            20.
        };
        let height = if matches!(purpose, Purpose::Seek) {
            24.
        } else if seek && self.preview.is_none() {
            17.
        } else {
            20.
        };
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(44.))
            .px(px(width * 0.5))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(6.))
                    .rounded_full()
                    .bg(rgba(material::PLAYER_TRACK))
                    .child(
                        div()
                            .h_full()
                            .w(fraction)
                            .rounded_full()
                            .bg(rgb(PERIWINKLE)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(fraction)
                            .ml(px(-width * 0.5))
                            .top(px((6. - height) * 0.5))
                            .w(px(width))
                            .h(px(height))
                            .rounded_full()
                            .bg(rgb(if self.preview.is_some() {
                                material::PLAYER_INK
                            } else {
                                PERIWINKLE
                            })),
                    ),
            )
            .child(touch)
            .on_children_prepainted(move |bounds, _, _| track.set(bounds.first().copied()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    let slider = purpose.slider(this);
                    slider.preview = slider.fraction(event.position.x);
                    cx.notify();
                }),
            )
            .on_mouse_move(
                cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                    let slider = purpose.slider(this);
                    if slider.preview.is_some() {
                        slider.preview = if event.pressed_button == Some(MouseButton::Left) {
                            slider.fraction(event.position.x)
                        } else {
                            None
                        };
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
    }
}

#[cfg(test)]
#[test]
fn thumb_uses_laid_out_track_limits() {
    let slider = Slider::default();
    assert_eq!(slider.fraction(px(200.)), None);
    slider.track.set(Some(Bounds::new(
        gpui::point(px(120.), px(0.)),
        size(px(200.), px(6.)),
    )));
    assert_eq!(slider.fraction(px(0.)), Some(0.));
    assert_eq!(slider.fraction(px(194.)), Some(0.37));
    assert_eq!(slider.fraction(px(350.)), Some(1.));
}

impl Bluefin {
    // Only one transport can be mounted. Its slider is reset in Bluefin::stop.
    pub(crate) fn recording_bar(&self, progress: f32, cx: &Context<Self>) -> (gpui::Div, f32) {
        let seek = &self.music.seek;
        let shown = seek.preview.unwrap_or(progress);
        (seek.bar(shown, Purpose::Recording, cx), shown)
    }
}
