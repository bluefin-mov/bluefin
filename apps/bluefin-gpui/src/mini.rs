//! Dock existing playback. Browser video stays in its original decoder and
//! can be handed to the system picture-in-picture window on a user gesture.
use super::*;
use gpui::{Pixels, Point, TouchPhase};

#[derive(Default)]
pub(super) struct Contact {
    start: Option<(u64, Point<Pixels>)>,
    drag: Point<Pixels>,
    #[cfg(target_family = "wasm")]
    preview: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
}
#[cfg(target_family = "wasm")]
fn method(video: &web_sys::HtmlVideoElement, name: &str) -> Option<js_sys::Function> {
    use wasm_bindgen::JsCast;
    js_sys::Reflect::get(video, &name.into())
        .ok()?
        .dyn_into()
        .ok()
}

impl Bluefin {
    #[cfg(target_family = "wasm")]
    fn picture_in_picture(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video_element() else {
            return;
        };
        let fallback = move || {
            method(&video, "webkitSetPresentationMode")
                .is_some_and(|f| f.call1(&video, &"picture-in-picture".into()).is_ok())
        };
        let Some(video) = self.video_element() else {
            return;
        };
        if let Some(request) = method(&video, "requestPictureInPicture")
            && let Ok(result) = request.call0(&video)
        {
            cx.spawn(async move |owner, cx| {
                if wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&result))
                    .await
                    .is_err()
                {
                    let _ = owner.update(cx, |ui, cx| {
                        if ui.video_element().is_some_and(|m| m == video) && !fallback() {
                            ui.error = "Picture in Picture isn’t available for this video.".into();
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        } else if !fallback() {
            self.error = "Picture in Picture isn’t available in this browser.".into();
        }
    }

    pub(crate) fn mini_gesture(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                w.on_mouse_event(move |e: &gpui::TouchEvent, phase, w, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    let _ = owner.update(cx, |ui, cx| {
                        let p = &mut ui.mini_pull;
                        if e.phase == TouchPhase::Started {
                            p.start = bounds.contains(&e.position).then_some((e.id.0, e.position));
                            return;
                        }
                        let Some((id, origin)) = p.start else { return };
                        if e.id.0 != id || e.phase == TouchPhase::Cancelled {
                            *p = Contact::default();
                            cx.notify();
                            return;
                        }
                        let movement = e.position - origin;
                        if e.phase == TouchPhase::Moved {
                            if movement.x.abs().max(movement.y.abs()) <= px(7.)
                                && p.drag == Point::default()
                            {
                                return;
                            }
                            p.drag = movement;
                        } else {
                            let moved = p.drag != Point::default();
                            *p = Contact::default();
                            if !moved {
                                return;
                            }
                            let size = w.viewport_size();
                            let edge = e.position.x < px(22.)
                                || e.position.x > size.width - px(22.)
                                || e.position.y > size.height - px(22.)
                                || e.position.y < px(22.);
                            #[cfg(target_family = "wasm")]
                            if edge && ui.video_element().is_some() {
                                ui.picture_in_picture(cx);
                            }
                            if !edge && movement.y < px(-34.) && movement.y.abs() > movement.x.abs()
                            {
                                ui.restore_player();
                                ui.changed(cx);
                            }
                        }
                        w.stop_touch_momentum();
                        w.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    pub(crate) fn compact_player(
        &self,
        tile: &Tile,
        player: &instance::Player,
        resting: bool,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let (paused, ended, _) = player.state();
        let mut preview = div()
            .relative()
            .flex_none()
            .w(px(80.))
            .h(px(45.))
            .rounded(px(10.))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(NAVY));
        #[cfg(target_family = "wasm")]
        let mut pip = false;
        #[cfg(target_family = "wasm")]
        if let Some(video) = self.video_element() {
            pip = method(&video, "requestPictureInPicture").is_some()
                || method(&video, "webkitSetPresentationMode").is_some();
            if resting {
                let drag = self.mini_pull.drag;
                let last = self.mini_pull.preview.clone();
                preview = preview.child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |bounds, _, _, _| {
                            let mut preview = bounds;
                            preview.origin += drag;
                            // The library moves under this fixed decoder. Avoid
                            // reapplying inline styles on every scroll frame.
                            if last.replace(Some(preview)) != Some(preview) {
                                host::television::hide(&video);
                                host::clear_tube(&video);
                                host::place_video(&video, preview, 10.);
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
            }
        } else {
            preview = preview.child(nav_icon(tile.shelf).size(px(27.)).text_color(rgb(SILVER)));
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let _ = resting;
            if let Some(frame) = &self.frame {
                preview = preview.child(
                    img(frame.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                );
            } else {
                preview = preview.child(nav_icon(tile.shelf).size(px(27.)).text_color(rgb(SILVER)));
            }
        }
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .size(px(44.))
                .rounded_full()
                .flex_none()
                .flex()
                .justify_center()
                .items_center()
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0xffffff20)))
                .active(|d| d.bg(rgba(0xffffff36)))
                .child(label)
        };
        let mut bar = div()
            .flex()
            .items_center()
            .w_full()
            .h(px(62.))
            .px_2()
            .rounded(px(if self.preferences.glass { 31. } else { 19. }))
            .relative()
            .when(self.preferences.glass, |d| {
                d.child(material::navigation(31., SILVER))
            })
            .when(!self.preferences.glass, |d| d.bg(rgb(0x142538)))
            .text_color(rgb(material::PAPER))
            .child(
                div()
                    .id("restore")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .child(preview)
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_sm()
                            .child(tile.title.clone()),
                    )
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.restore_player();
                        ui.changed(cx);
                    })),
            );
        #[cfg(target_family = "wasm")]
        if pip {
            bar = bar.child(
                button("float", "PiP")
                    .text_sm()
                    .on_click(cx.listener(|ui, _, _, cx| ui.picture_in_picture(cx))),
            );
        }

        if !ended {
            bar = bar.child(
                button("mini-play", if paused { "▶" } else { "Ⅱ" }).on_click(cx.listener(
                    |ui, _, _, cx| {
                        ui.toggle_docked();
                        cx.notify();
                    },
                )),
            );
        }
        div()
            .w_full()
            .flex_none()
            .child(
                bar.child(button("mini-stop", "×").text_xl().on_click(cx.listener(
                    |ui, _, w, cx| {
                        ui.stop(w);
                        ui.changed(cx);
                    },
                ))),
            )
    }
}
