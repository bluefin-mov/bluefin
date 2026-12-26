//! Web audio uses a hidden media element. Give it the same touch controls as
//! native audio while video and AVKit retain their normal presentation.
use super::*;
#[cfg(not(target_os = "tvos"))]
use crate::material::{self, PLAYER_INK};
use gpui::Window;
#[cfg(not(target_os = "tvos"))]
use gpui::{FontWeight, div, prelude::*, px, rgb};

#[cfg(not(target_os = "tvos"))]
fn clock(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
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

#[cfg(not(target_os = "tvos"))]
fn recording(tile: &Tile) -> bool {
    tile.shelf == crate::Shelf::Audiobooks
        || (matches!(tile.source.as_str(), SOURCE | crate::editions::ARCHIVE)
            && tile.plan["item"]["kind"] == "audio")
}

impl Bluefin {
    #[cfg(not(target_os = "tvos"))]
    pub(crate) fn recording_seek(&self, target: impl FnOnce(f64, f64) -> f64) {
        let Some(instance::Player::Public(player)) = &self.player else {
            return;
        };
        if !self.playing.as_ref().is_some_and(recording) {
            return;
        }
        #[cfg(target_family = "wasm")]
        let (now, duration) = (player.0.current_time(), player.0.duration());
        #[cfg(not(target_family = "wasm"))]
        let (now, duration) = {
            let status = player.0.snapshot();
            (status.position, status.duration)
        };
        if duration.is_finite() && duration > 0. {
            let requested = target(now, duration);
            if requested.is_finite() {
                skip(player, requested.clamp(0., duration));
            }
        }
    }

    #[cfg(not(target_os = "tvos"))]
    pub(crate) fn is_recording(&self) -> bool {
        self.playing.as_ref().is_some_and(recording)
            && matches!(self.player, Some(instance::Player::Public(_)))
    }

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
        if !recording(tile) {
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
        let side_by_side = short || size.width > size.height && size.width >= px(640.);
        let height = f32::from(size.height);
        let width = f32::from(size.width);
        let edge = if side_by_side {
            (width * 0.34).min((height - 216.).max(78.))
        } else {
            (width * 0.77).min((height - 402.).max(96.))
        }
        .min(448.);
        let mut page = div()
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .text_color(rgb(PLAYER_INK))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        material::player_pill("podcasts-back", "‹ Back")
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
            .gap(px(if !short && height > 620. { 24. } else { 12. }))
            .when(!side_by_side, |d| d.flex_col());
        if let Some(art) = self.artwork(tile) {
            body = body.child(div().relative().size(px(edge)).flex_none().child(
                crate::cinema::fitted(art, edge, edge, if short { 12. } else { 20. }),
            ));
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
                    .max_w(px(530.))
                    .when(!side_by_side, |d| d.text_center())
                    .when(side_by_side, |d| d.flex_1())
                    .child(
                        div()
                            .text_size(px(if short {
                                16.
                            } else if height < 610. {
                                18.
                            } else {
                                22.
                            }))
                            .line_height(px(if short {
                                20.
                            } else if height < 610. {
                                23.
                            } else {
                                28.
                            }))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(if short || height < 610. { 2 } else { 3 })
                            .text_ellipsis()
                            .child(tile.title.clone()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .line_clamp(if short { 1 } else { 2 })
                            .text_color(rgb(PLAYER_INK))
                            .child(tile.subtitle.clone()),
                    )
                    .when_some(
                        crate::quality::label(tile, self.player.as_ref()?),
                        |d, format| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(PLAYER_INK))
                                    .line_clamp(2)
                                    .child(format),
                            )
                        },
                    ),
            ),
        );
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if tile.source == SOURCE
            && host::can_save_media()
            && let Some(key) = tile.parent.as_ref()
            && let Some(show) = self
                .podcasts
                .show
                .as_ref()
                .filter(|show| show.tile.id == *key)
            && let Some(stream) = tile.plan["streamUrl"].as_str()
            && show.allows_media(stream)
        {
            let url = stream.to_owned();
            let file = format!(
                "{}.{}",
                tile.id,
                if matches!(show.format(), Format::Mp3) {
                    "mp3"
                } else {
                    "mp4"
                }
            );
            page = page.child(
                material::player_pill("save-episode", "Download episode")
                    .on_click(cx.listener(move |_, _, _, _| host::save_media(&url, "", &file))),
            );
        }
        if finished {
            let rows = self.results();
            let next = rows
                .iter()
                .position(|t| t.source == tile.source && t.id == tile.id)
                .and_then(|i| {
                    if tile.shelf == Shelf::Podcasts {
                        i.checked_sub(1)
                    } else {
                        Some(i + 1)
                    }
                })
                .and_then(|i| rows.get(i))
                .filter(|t| {
                    t.action == Action::Play && t.parent.is_some() && t.parent == tile.parent
                })
                .copied()
                .cloned();
            if let Some(target) = next {
                let label = if tile.shelf == Shelf::Podcasts {
                    "Next episode"
                } else {
                    "Next chapter"
                };
                page = page.child(material::player_pill("next-recording", label).on_click(
                    cx.listener(move |ui, _, w, cx| {
                        ui.stop(w);
                        ui.activate(target.clone(), cx);
                        ui.changed(cx);
                    }),
                ));
            }
            return Some(page.child(div().text_center().child(message)));
        }
        let known = duration.is_finite() && duration > 0.;
        let mut controls = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(if short { 12. } else { 20. }));
        if known {
            let (track, shown) = self.recording_bar((position / duration).clamp(0., 1.) as f32, cx);
            let elapsed = f64::from(shown) * duration;
            let times = div()
                .text_xs()
                .text_color(rgb(PLAYER_INK))
                .flex()
                .justify_between()
                .px_3()
                .child(clock(elapsed.round()))
                .child(format!("−{}", clock((duration - elapsed).round())));
            page = page.child(
                div().flex_none().flex().justify_center().child(
                    div()
                        .max_w(px(590.))
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(div().flex().items_center().child(track))
                        .when(!short, |d| d.child(times.mt(px(-8.)))),
                ),
            );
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
                div().id(id).flex_none().flex().justify_center().items_center().cursor_pointer()
                    .size(px(if short {44.} else if delta==0. {60.} else {54.})).rounded_full()
                    .map(material::player_button)
                    .when(delta==0., |d|d.bg(material::player_selected())
                        .child(gpui::svg().size(px(26.)).text_color(rgb(PLAYER_INK)).data(if paused{
                            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 4q0-2 2-1l14 8q2 1 0 2L7 21q-2 1-2-1z"/></svg>"#.as_slice()
                        }else{
                            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="4" y="3" width="6" height="18" rx="2"/><rect x="14" y="3" width="6" height="18" rx="2"/></svg>"#.as_slice()
                        })))
                    .when(delta!=0., |d|d.text_sm().font_weight(FontWeight::SEMIBOLD).child(label))
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        if let Some(instance::Player::Public(p)) = &ui.player {
                            if delta == 0. {
                                p.toggle();
                            } else {
                                ui.recording_seek(|at,_| at+delta);
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        Some(
            page.child(controls).child(
                div()
                    .text_xs()
                    .text_center()
                    .text_color(rgb(PLAYER_INK))
                    .when(tile.plan.get("creditLinks").is_some(), |d| d.h(px(44.)))
                    .when(tile.plan.get("creditLinks").is_none(), |d| d.child(tile.credit.clone())),
            ),
        )
    }
}
