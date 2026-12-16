//! A drag only previews the requested level. Releasing it issues one command,
//! so intermediate pointer positions never create a series of media leases.
use super::*;
use gpui::{MouseButton, Pixels, TouchDragEvent, TouchPhase};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct Slider {
    pub(super) track: Rc<Cell<Option<Bounds<Pixels>>>>,
    preview: Option<u8>,
}
impl Slider {
    fn level(&self, x: Pixels) -> Option<u8> {
        let track = self.track.get()?;
        if track.size.width <= px(0.) {
            return None;
        }
        let fraction = (x - track.origin.x) / track.size.width;
        Some((fraction.clamp(0., 1.) * 100.).round() as u8)
    }

    pub(super) fn view(&self, level: u8, lead: bool, cx: &Context<Bluefin>) -> gpui::Div {
        let level = self.preview.unwrap_or(level);
        let track = self.track.clone();
        let apply = move |this: &mut Bluefin, x: Pixels, cx: &mut Context<Bluefin>| {
            let slider = &mut this.sing.slider;
            if slider.preview.take().is_some()
                && let Some(value) = slider.level(x)
            {
                this.sing_command(
                    if lead {
                        Control::Lead(Some(value))
                    } else {
                        Control::Center(value)
                    },
                    cx,
                );
            }
        };
        let release = move |this: &mut Bluefin,
                            event: &gpui::MouseUpEvent,
                            _: &mut Window,
                            cx: &mut Context<Bluefin>| {
            apply(this, event.position.x, cx);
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
                    // Claim only gestures beginning on the track. The lyric list
                    // and the rest of the surface keep their usual scroll handling.
                    if event.phase == TouchPhase::Started {
                        w.prevent_default();
                    }
                    let _ = owner.update(cx, |this, cx| {
                        let x = event.position.x;
                        match event.phase {
                            TouchPhase::Started | TouchPhase::Moved => {
                                this.sing.slider.preview = this.sing.slider.level(x)
                            }
                            TouchPhase::Cancelled => this.sing.slider.preview = None,
                            TouchPhase::Ended => apply(this, x, cx),
                        }
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .inset_0();
        let fraction = gpui::relative(f32::from(level) / 100.);
        let bar = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(44.))
            .px(px(10.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(7.))
                    .rounded_full()
                    .bg(rgba(0xa2acb045))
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
                            .ml(px(-10.))
                            .top(px(-6.5))
                            .size(px(20.))
                            .rounded_full()
                            .bg(rgb(SILVER)),
                    ),
            )
            .child(touch)
            .on_children_prepainted(move |bounds, _, _| track.set(bounds.first().copied()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    this.sing.slider.preview = this.sing.slider.level(event.position.x);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if this.sing.slider.preview.is_some() {
                    this.sing.slider.preview = if event.pressed_button == Some(MouseButton::Left) {
                        this.sing.slider.level(event.position.x)
                    } else {
                        None
                    };
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release));
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .text_sm()
            .child(if lead { "Lead vocal" } else { "Reduce center" })
            .child(bar)
            .child(div().w(px(44.)).text_right().child(format!("{level}%")))
    }
}

#[cfg(test)]
#[test]
fn thumb_uses_laid_out_track_limits() {
    let slider = Slider::default();
    assert_eq!(slider.level(px(200.)), None);
    slider.track.set(Some(Bounds::new(
        gpui::point(px(120.), px(0.)),
        size(px(200.), px(7.)),
    )));
    assert_eq!(slider.level(px(0.)), Some(0));
    assert_eq!(slider.level(px(194.)), Some(37));
    assert_eq!(slider.level(px(350.)), Some(100));
}
