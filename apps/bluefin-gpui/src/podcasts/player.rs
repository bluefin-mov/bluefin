//! Web audio uses a hidden media element. Give it the same touch controls as
//! native audio while video and AVKit retain their normal presentation.
use super::*;
#[cfg(not(target_os = "tvos"))]
use crate::{NAVY, PERIWINKLE, SILVER};
use gpui::Window;
#[cfg(not(target_os = "tvos"))]
use gpui::{FontWeight, ObjectFit, StyledImage, div, img, prelude::*, px, rgb};

#[cfg(not(target_os = "tvos"))]
fn clock(seconds: f64) -> String {
    let s = seconds as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(not(target_os = "tvos"))]
fn skip(player: &host::Player, target: f64) {
    #[cfg(target_family = "wasm")]
    player.0.set_current_time(target);
    #[cfg(not(target_family = "wasm"))]
    player
        .0
        .send(bluefin_universal::service::Command::Seek(target));
}

impl Bluefin {
    #[cfg(target_os = "tvos")]
    pub(crate) fn podcast_playback(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        None
    }

    #[cfg(not(target_os = "tvos"))]
    pub(crate) fn podcast_playback(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let tile = self.playing.as_ref()?;
        if !matches!(tile.source.as_str(), SOURCE | crate::editions::ARCHIVE)
            || tile.plan["item"]["kind"] != "audio"
        {
            return None;
        }
        let instance::Player::Public(player) = self.player.as_ref()? else {
            return None;
        };
        #[cfg(not(target_family = "wasm"))]
        let (position, duration, paused, finished, message) = {
            let s = player.0.snapshot();
            (s.position, s.duration, s.paused, s.finished, s.message)
        };
        #[cfg(target_family = "wasm")]
        let (position, duration, paused, finished, message) = {
            let media = &player.0;
            // NETWORK_NO_SOURCE also occurs during asynchronous source selection.
            let failed = media.error().is_some();
            (
                media.current_time(),
                media.duration(),
                media.paused(),
                media.ended() || failed,
                if failed {
                    "This recording couldn’t be played."
                } else {
                    "Playback finished"
                }
                .to_owned(),
            )
        };
        if !finished && self.podcasts.wake.is_none() {
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(350));
            self.podcasts.wake = Some(cx.spawn(async move |weak, cx| {
                timer.await;
                let _ = weak.update(cx, |ui, cx| {
                    ui.podcasts.wake = None;
                    cx.notify();
                });
            }));
        }
        let size = crate::visible_area(w).size;
        let short = size.height < px(475.);
        let edge = f32::from(size.height).min(size.width.into()) * if short { 0.34 } else { 0.54 };
        let mut page = div().flex().flex_col().size_full().gap_2().child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    self.button("podcasts-back", "‹ Back", SILVER)
                        .min_h(px(44.))
                        .on_click(cx.listener(|ui, _, w, cx| {
                            ui.stop(w);
                            ui.changed(cx);
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(tile.source_title.clone()),
                )
                .child(crate::video::output_buttons()),
        );
        let mut body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap_3()
            .when(!short, |d| d.flex_col());
        if let Some(art) = self.artwork(tile) {
            body = body.child(
                img(art)
                    .size(px(edge))
                    .rounded_xl()
                    .object_fit(ObjectFit::Contain),
            );
        } else {
            body = body.child(
                div()
                    .relative()
                    .size(px(edge))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(self.previews.visible(tile, cx), |d, layer| d.child(layer))
                    .child(crate::jacket::jacket(tile, edge, edge)),
            );
        }
        page = page.child(
            body.child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap_2()
                    .when(!short, |d| d.text_center())
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(3)
                            .text_ellipsis()
                            .child(tile.title.clone()),
                    )
                    .child(div().text_sm().child(tile.subtitle.clone()))
                    .when_some(
                        crate::quality::label(tile, self.player.as_ref()?),
                        |d, format| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(PERIWINKLE))
                                    .line_clamp(2)
                                    .child(format),
                            )
                        },
                    ),
            ),
        );
        if finished {
            return Some(page.child(div().text_center().child(message)));
        }
        let known = duration.is_finite() && duration > 0.;
        let mut controls = div()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .flex_wrap();
        if known {
            page = page.child(div().text_sm().text_center().child(format!(
                "{} / {}",
                clock(position),
                clock(duration)
            )));
        }
        for (id, label, delta) in [
            ("podcast-rewind", "−15 s", -15.0),
            ("podcast-toggle", if paused { "Play" } else { "Pause" }, 0.0),
            ("podcast-skip", "+30 s", 30.0),
        ] {
            if delta != 0. && !known {
                continue;
            }
            controls = controls.child(
                self.button(id, label, SILVER)
                    .min_h(px(44.))
                    .when(delta == 0., |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        if let Some(instance::Player::Public(p)) = &ui.player {
                            if delta == 0. {
                                p.toggle();
                            } else {
                                skip(p, (position + delta).clamp(0., duration));
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        Some(
            page.child(controls)
                .child(div().text_xs().text_center().child(tile.credit.clone())),
        )
    }
}
