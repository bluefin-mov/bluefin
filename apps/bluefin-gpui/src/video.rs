//! Shared, safe-area-aware video chrome. WebKit and browser video elements
//! retain their native timeline, captions, volume and fullscreen controls.
use super::*;

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
impl instance::Player {
    pub(super) fn video_status(&self) -> bluefin_universal::service::Status {
        match self {
            Self::Public(p) => p.0.snapshot(),
            Self::Library(p, _) => p.snapshot(),
        }
    }
    pub(super) fn jump(&self, seconds: f64) {
        let s = self.video_status();
        if s.duration.is_finite() && s.duration > 0. {
            let seek = bluefin_universal::service::Command::Seek(
                (s.position + seconds).clamp(0., s.duration),
            );
            match self {
                Self::Public(p) => p.0.send(seek),
                Self::Library(p, _) => p.send(seek),
            }
        }
    }
}

fn output_width() -> f32 {
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    {
        44. * (u8::from(host::can_share()) + u8::from(host::can_route())) as f32
    }
    #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
    {
        0.
    }
}

/// The OS receives a title or a public playback request, never a library lease.
pub(crate) fn output_buttons() -> gpui::Div {
    outputs(true)
}
fn outputs(_include_route: bool) -> gpui::Div {
    let row = div().flex().items_center().flex_none();
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    let row = {
        let button = |id: &'static str, path: &str, run: fn()| {
            div().id(id).size(px(44.)).rounded_full().flex().flex_none().items_center()
                .justify_center().cursor_pointer().hover(|d| d.bg(rgba((PERIWINKLE << 8) | 60)))
                .child(gpui::svg().text_color(rgb(material::PAPER)).size(px(23.)).data(format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{path}" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"#
                ).as_bytes())).on_click(move |_, _, _| run())
        };
        row.when(host::can_share(), |d| d.child(button("share-title",
            "M12 15V2m-5 5 5-5 5 5M7 10H5a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-8a2 2 0 0 0-2-2h-2", host::share)))
            .when(_include_route && host::can_route(), |d| d.child(button("play-on-device",
            "M5 16H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-1M12 13l7 8H5z", host::route)))
    };
    row
}

impl Bluefin {
    pub(super) fn video_stage(
        &self,
        tile: &Tile,
        paused: bool,
        finished: bool,
        message: String,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let round = |id: &'static str| {
            div()
                .id(id)
                .size(px(44.))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .relative()
                .when(self.preferences.glass, |d| {
                    d.child(material::navigation(1000., SILVER))
                })
                .when(!self.preferences.glass, |d| d.bg(rgba((SILVER << 8) | 26)))
                .hover(|d| d.bg(rgba(0xffffff1c)))
        };
        let close = round("back").child(gpui::svg().text_color(rgb(material::PAPER)).size(px(24.)).data(
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 9l7 7 7-7" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
        )).on_click(cx.listener(|this, _, w, cx| {
            this.stop(w);
            this.changed(cx);
        }));
        let title = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_center()
            .child(
                div()
                    .truncate()
                    .line_height(px(21.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tile.title.clone()),
            );
        let end = output_buttons();
        let end_width = output_width();
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let (end, end_width) = if tile.screen_media() {
            let tracks = round("video-tracks")
                .role(gpui::Role::Button)
                .aria_label("Audio & subtitles")
                .child(gpui::svg().size(px(23.)).text_color(rgb(material::PAPER)).data(
                    br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2ZM6 12h2m4 0h6M6 16h7m3 0h2" stroke="black" stroke-width="1.9" stroke-linecap="round" fill="none"/></svg>"#
                )).on_click(cx.listener(|ui, _, _, cx| ui.video_tracks(cx)));
            (end.child(tracks), end_width + 44.)
        } else { (end, end_width) };
        let quality = self
            .player
            .as_ref()
            .and_then(|player| crate::quality::label(tile, player));
        let title = title.when_some(quality, |d, text| {
            d.child(
                div()
                    .text_xs()
                    .text_color(rgb(material::LILAC))
                    .truncate()
                    .child(text),
            )
        });
        let header = div()
            .w_full()
            .h(px(48.))
            .flex_none()
            .flex()
            .gap_3()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .w(px(44.))
                    .flex()
                    .items_center()
                    .child(close),
            )
            .child(title)
            .child(
                div()
                    .flex_none()
                    .w(px(end_width.max(44.)))
                    .flex()
                    .justify_end()
                    .items_center()
                    .child(end),
            );
        let mut film = div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_center()
            .justify_center()
            .overflow_hidden();
        if let Some(frame) = &self.frame {
            film = film.child(
                img(frame.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        }
        let stage = div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .text_color(rgb(material::PAPER))
            .child(header)
            .child(film);
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        let stage = if !finished && let Some(p) = &self.player {
            let mut stage = stage;
            let s = p.video_status();
            let seek = |id: &'static str, label: &'static str, offset: f64| {
                round(id)
                    .text_sm()
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(p) = &this.player {
                            p.jump(offset)
                        }
                        this.changed(cx);
                    }))
            };
            let mut controls = div().flex().items_center().gap_4().flex_none().h(px(52.));
            let timed = s.duration.is_finite() && s.duration > 0.;
            if timed {
                let clock =
                    |seconds: f64| format!("{}:{:02}", seconds as u64 / 60, seconds as u64 % 60);
                let time = s.position.clamp(0., s.duration);
                stage = stage.child(
                    div()
                        .w_full()
                        .max_w(px(720.))
                        .flex()
                        .gap_3()
                        .items_center()
                        .text_xs()
                        .child(clock(time))
                        .child(
                            div()
                                .flex_1()
                                .h(px(4.))
                                .rounded_full()
                                .bg(rgba((SILVER << 8) | 55))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(rgb(material::LILAC))
                                        .w(gpui::relative((time / s.duration) as f32)),
                                ),
                        )
                        .child(format!("−{}", clock(s.duration - time))),
                );
                controls = controls.child(seek("rewind", "−10", -10.));
            }
            controls = controls.child(round("pause").when(!self.preferences.glass, |d| d.bg(rgb(material::LILAC)).text_color(rgb(NAVY)))
                .child(gpui::svg().text_color(rgb(if self.preferences.glass { material::PAPER } else { NAVY })).size(px(24.)).data(if paused {
                    br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 3v18l15-9Z"/></svg>"#.as_slice()
                } else {
                    br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 4h5v16H5zm9 0h5v16h-5z"/></svg>"#.as_slice()
                })).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(p) = &this.player { p.toggle(); }
                    this.changed(cx);
                })));
            if timed {
                controls = controls.child(seek("advance", "+10", 10.));
            }
            stage.child(controls)
        } else {
            stage
        };
        #[cfg(any(target_family = "wasm", target_os = "tvos"))]
        let _ = (paused, finished);
        let note =
            if message.is_empty() || cfg!(all(feature = "static-site", target_family = "wasm")) {
                if tile.plan.get("creditLinks").is_some() {
                    String::new() // The web player owns the expandable credits here.
                } else if tile.shelf == Shelf::Live {
                    format!("LIVE   {}", tile.credit)
                } else {
                    tile.credit.clone()
                }
            } else {
                message
            };
        stage.child(
            div()
                .w_full()
                .h(px(42.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .max_w_full()
                        .text_xs()
                        .text_center()
                        .line_height(px(16.))
                        .line_clamp(2)
                        .child(note),
                ),
        )
    }
}

impl Bluefin {
    // The system picker is invoked only by a tap and is always bound to
    // the current public player. Never route a library lease or a blob URL.
    fn show_output_picker(&self) -> bool {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if host::can_route() {
            host::route();
            return true;
        }
        #[cfg(all(target_family = "wasm", not(feature = "static-site")))]
        if let Some(instance::Player::Public(player)) = &self.player {
            use wasm_bindgen::JsCast;
            let video = &player.0;
            if video.is_connected()
                && video.src().starts_with("https://")
                && !video.has_attribute("disableremoteplayback")
                && let Ok(picker) =
                    js_sys::Reflect::get(video, &"webkitShowPlaybackTargetPicker".into())
                && let Some(picker) = picker.dyn_ref::<js_sys::Function>()
            {
                return picker.call0(video).is_ok();
            }
        }
        false
    }
    pub(super) fn player_outputs(&self, radio: bool, cx: &Context<Self>) -> gpui::Div {
        let row = if radio {
            div().flex().flex_none()
        } else {
            outputs(false)
        };
        row.child(div().id("player-airplay").size(px(44.)).rounded_full()
            .flex_none().flex().items_center().justify_center().cursor_pointer()
            .relative().when(self.preferences.glass, |d| d.child(material::navigation(1000., SILVER)))
            .when(!self.preferences.glass, |d| d.bg(rgba((SILVER<<8)|29)))
            .hover(|d|d.bg(rgba(0xffffff1c)))
            .child(gpui::svg().text_color(rgb(material::PAPER)).size(px(24.)).data(
                br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 16H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-1" stroke="black" stroke-width="1.75" stroke-linecap="round" fill="none"/><path d="M12 12.5l7 8.5H5z" fill="black"/></svg>"#
            )).on_click(cx.listener(|ui,_,_,cx|{
                if !ui.show_output_picker() {
                    ui.room.output_help=true;
                    cx.notify();
                    let wait=cx.background_executor().timer(std::time::Duration::from_secs(4));
                    cx.spawn(async move|this,cx|{
                        wait.await;
                        let _=this.update(cx,|ui,cx|{ui.room.output_help=false;cx.notify();});
                    }).detach();
                }
            })))
    }
}
