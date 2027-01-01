//! Responsive music presentation. The portrait layout keeps the transport
//! within thumb reach. Landscape puts the same controls next to the sleeve.
use super::*;
use Button::*;

use crate::material::PLAYER_INK;

fn wash(angle: f32, a: u32, b: u32) -> gpui::Background {
    linear_gradient(
        angle,
        linear_color_stop(rgb(a), 0.),
        linear_color_stop(rgb(b), 1.),
    )
}

fn glyph(path: &str, size: f32, solid: bool) -> gpui::Svg {
    let style = if solid {
        r#"fill="black" stroke-width="1""#
    } else {
        r#"fill="none" stroke-width="2""#
    };
    gpui::svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path {style} stroke="black" stroke-linecap="round" stroke-linejoin="round" d="{path}"/></svg>"#).as_bytes()).size(px(size))
}

impl Music {
    fn button(
        &self,
        kind: Button,
        dim: f32,
        paused: bool,
        cx: &Context<Bluefin>,
    ) -> impl IntoElement + use<> {
        self.control(kind, dim, paused, None, cx)
    }

    fn control(
        &self,
        kind: Button,
        dim: f32,
        paused: bool,
        label: Option<&'static str>,
        cx: &Context<Bluefin>,
    ) -> impl IntoElement + use<> {
        let path = match kind {
            Collapse => "M5 9l7 7 7-7",
            Stop => "M6 6l12 12M18 6L6 18",
            Play if paused => "M6 3.4Q6 1.4 8 2.5L21 11Q22.5 12 21 13L8 21.5Q6 22.6 6 20.6Z",
            Play => {
                "M5 4Q5 3 6 3H9Q10 3 10 4V20Q10 21 9 21H6Q5 21 5 20ZM14 4Q14 3 15 3H18Q19 3 19 4V20Q19 21 18 21H15Q14 21 14 20Z"
            }
            Previous if self.multiple() => {
                "M11.6 5Q12.5 4.5 12.5 6V11L21 5Q22 4.5 22 6V18Q22 19.5 21 19L12.5 13V18Q12.5 19.5 11.6 19L2 12.8Q1 12 2 11.2Z"
            }
            Next if self.multiple() => {
                "M12.4 5Q11.5 4.5 11.5 6V11L3 5Q2 4.5 2 6V18Q2 19.5 3 19L11.5 13V18Q11.5 19.5 12.4 19L22 12.8Q23 12 22 11.2Z"
            }
            Previous => "M4 7L9 2M4 7H12A8 8 0 1 1 4.5 18",
            Next => "M20 7L15 2M20 7H12A8 8 0 1 0 19.5 18",
            Shuffle => {
                "M2 7h3c5 0 8 10 13 10h4m-3-3 3 3-3 3M2 17h3c1.7 0 3-1 4-2.3m6-5.4C16 8 17 7 18 7h4m-3-3 3 3-3 3"
            }
            Repeat => "M3 11V9a3 3 0 0 1 3-3h14m-3-3 3 3-3 3M21 13v2a3 3 0 0 1-3 3H4m3-3-3 3 3 3",
            Favorite => "M12 2L15 8.6L22 9.3L16.8 14L18.2 21L12 17.5L5.8 21L7.2 14L2 9.3L9 8.6Z",
            Sing | Karaoke => {
                "M5 3h14a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3h-6l-5 4v-4H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3ZM8 12l2-3H8v1h2m4 2 2-3h-2v1h2"
            }
            Info => "M4 12h.2M12 12h.2M20 12h.2",
            Queue => "M3 5h.3M3 12h.3M3 19h.3M8 5h13M8 12h13M8 19h13",
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Share => {
                "M12 15V2m-5 5 5-5 5 5M7 10H5a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-8a2 2 0 0 0-2-2h-2"
            }
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Route => {
                "M5 17H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-1M12 14l6 7H6z"
            }
            Expand => unreachable!(),
        };
        let selected = match kind {
            Shuffle => self.shuffled,
            Repeat => self.repeat,
            Info => self.info,
            Queue => self.up_next,
            Sing => self.lyrics,
            Favorite => self.favorite,
            _ => false,
        };
        let solid = (kind == Favorite && selected)
            || kind == Play
            || (self.multiple() && matches!(kind, Previous | Next));
        let size = match kind {
            Play => dim * 0.82,
            Previous | Next => dim * 0.72,
            _ => dim * 0.46,
        };
        let jump = !self.multiple() && matches!(kind, Previous | Next);
        div()
            .id(("music-control", kind as usize))
            .when(kind == Sing, |d| {
                d.aria_label("Show lyrics").aria_selected(selected)
            })
            .when(kind == Karaoke, |d| d.aria_label("Karaoke options"))
            .when(kind == Stop, |d| d.aria_label("Stop playback"))
            .when(kind == Collapse, |d| {
                d.aria_label("Minimize to mini player")
            })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_2()
            .h(px(dim.max(44.)))
            .min_w(px(dim.max(44.)))
            .rounded_full()
            .when(label.is_some(), |d| d.px_2())
            .border_1()
            .border_color(rgba(0))
            .cursor_pointer()
            .when_else(
                matches!(
                    kind,
                    Collapse | Info | Play | Previous | Next | Shuffle | Repeat
                ),
                material::player_button,
                material::player_row,
            )
            .when(selected, |d| d.bg(material::player_selected()))
            .when(self.focus == Some(kind), |d| d.bg(material::player_focus()))
            .child(
                glyph(path, if jump { dim * 0.68 } else { size }, solid)
                    .text_color(rgb(PLAYER_INK)),
            )
            .when(jump, |d| {
                d.child(
                    div()
                        .absolute()
                        .mt(px(5.))
                        .text_size(px(dim * 0.22))
                        .font_weight(FontWeight::BOLD)
                        .child("15"),
                )
            })
            .when(kind == Repeat && selected, |d| {
                d.child(div().absolute().text_size(px(9.)).child("1"))
            })
            .when_some(label, |d, label| {
                d.child(
                    div()
                        .text_size(px(dim * 0.34))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
            })
            .on_click(cx.listener(move |ui, _, w, cx| ui.music_button(kind, w, cx)))
    }

    pub(super) fn cover(&self, tile: &Tile, side: f32) -> gpui::Div {
        let radius = (side * 0.055).clamp(6., 22.);
        let sleeve = div()
            .size(px(side))
            .flex_none()
            .relative()
            .rounded(px(radius))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center();
        if let Some(art) = &self.credits.cover {
            // Embedded covers also include portrait scans and wide artwork.
            // Keep the transport stationary when the image arrives.
            return sleeve.child(cinema::fitted(art.clone(), side, side, radius));
        }
        // A small vinyl sleeve, stable per album, for files without embedded art.
        let name = if self.credits.album.is_empty() {
            &tile.title
        } else {
            &self.credits.album
        };
        let hue = name
            .bytes()
            .fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize));
        let (sky, sea) = [
            (0x82b6ce, 0x243152),
            (0xaaa5d5, 0x353b68),
            (0x6eaeb3, 0x173541),
            (0xc29fa8, 0x483454),
        ][hue % 4];
        let mut record = div()
            .size(px(side * 0.78))
            .rounded_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(wash(137., 0x263950, 0x050c18));
        for i in 0..10 {
            record = record.child(
                div()
                    .absolute()
                    .size(px(side * (0.75 - i as f32 * 0.042)))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(0xb4ccfb19)),
            );
        }
        sleeve.bg(wash(152., sky, sea)).child(
            record.child(
                div()
                    .size(px(side * 0.29))
                    .rounded_full()
                    .bg(wash(145., sky, sea))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        nav_icon(Shelf::Music)
                            .size(px(side * 0.15))
                            .text_color(rgb(PLAYER_INK)),
                    ),
            ),
        )
    }

    fn byline(&self) -> String {
        let c = &self.credits;
        if c.artist.is_empty() {
            c.album.clone()
        } else {
            c.artist.clone()
        }
    }

    fn source(&self, tile: &Tile, out: &Output) -> String {
        let name = if !self.credits.artist.is_empty() && !self.credits.album.is_empty() {
            &self.credits.album
        } else {
            &tile.source_title
        };
        match crate::quality::status_label(tile, &out.status) {
            Some(quality) if !name.is_empty() => format!("{name} · {quality}"),
            Some(quality) => quality,
            None => name.clone(),
        }
    }

    pub(super) fn timeline(&self, out: &Output, inline: bool, cx: &Context<Bluefin>) -> gpui::Div {
        let status = &out.status;
        let progress = if out.timed() {
            (status.position / status.duration).clamp(0., 1.) as f32
        } else {
            0.
        };
        let mut bar = div()
            .flex_1()
            .h(px(5.))
            .rounded_full()
            .bg(rgba(material::PLAYER_TRACK))
            .child(
                div()
                    .h_full()
                    .rounded_full()
                    .bg(rgb(PERIWINKLE))
                    .w(gpui::relative(progress)),
            );
        #[cfg(not(target_os = "tvos"))]
        let progress = self.seek.preview.unwrap_or(progress);
        #[cfg(not(target_os = "tvos"))]
        if out.seek_target(0.).is_some() {
            bar = self.seek.bar(progress, slider::Purpose::Seek, cx);
        }
        #[cfg(target_os = "tvos")]
        let _ = cx;
        let elapsed = if out.timed() {
            f64::from(progress) * status.duration
        } else {
            status.position
        };
        let start = clock(elapsed.round());
        let end = if out.timed() {
            format!("−{}", clock((status.duration - elapsed).round()))
        } else {
            "–:––".into()
        };
        let row = div()
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .text_sm()
            .text_color(rgba(0xffffffd9));
        if inline {
            return row.gap_2().child(start).child(bar).child(end);
        }
        row.flex_col()
            .child(div().flex().items_center().w_full().h(px(44.)).child(bar))
            .child(
                div()
                    .flex()
                    .w_full()
                    .justify_between()
                    .child(start)
                    .child(end),
            )
    }

    pub(super) fn layout(
        area: gpui::Size<gpui::Pixels>,
        tv: bool,
    ) -> (f32, f32, bool, bool, bool, f32, f32, f32, f32) {
        let (width, height) = (f32::from(area.width), f32::from(area.height));
        // Use the safe viewport, which can be much smaller than the screen
        // after landscape cutouts and browser chrome are subtracted.
        let wide = width > height && width >= 480.;
        let short = height < 530.;
        let large = wide && (tv || width > 1300.) && height >= 690. && width >= 880.;
        let pad = if short {
            8.
        } else if wide && width >= 750. {
            30.
        } else {
            18.
        };
        let gap = if short {
            6.
        } else if large {
            25.
        } else {
            16.
        };
        let small = if large { 56. } else { 44. };
        let side = if wide {
            // Leave room for all five transport targets, including their
            // spacing. On very short screens the header shares the art column.
            let transport = if short { 246. } else { 286. };
            (width * 0.42)
                .min(width - 2. * pad - (width * 0.065).min(96.) - transport)
                .min(height - small - 2. * pad - 2. * gap)
                .min(630.)
        } else {
            (width - 2. * pad - 12.)
                .min(
                    height
                        - if short {
                            310.
                        } else if height < 700. {
                            405.
                        } else if height >= 800. {
                            484.
                        } else {
                            464.
                        },
                )
                .min(520.)
        }
        .max(42.);
        (width, height, wide, short, large, pad, gap, small, side)
    }
    pub(super) fn now_playing(
        &self,
        tile: &Tile,
        out: &Output,
        area: gpui::Size<gpui::Pixels>,
        tv: bool,
        moving: bool,
        room: Option<(gpui::Div, gpui::Div)>,
        lyrics: Option<gpui::Div>,
        cx: &Context<Bluefin>,
    ) -> gpui::Div {
        let (width, height, wide, short, large, pad, gap, small, side) = Self::layout(area, tv);
        let (backdrop, receiver) = room
            .map(|(wall, art)| (Some(wall), Some(art)))
            .unwrap_or_default();
        let side_header = wide && height < 316.;
        let play = if short || width < 340. {
            50.
        } else if large {
            82.
        } else {
            66.
        };
        let title = if short {
            22.
        } else if large {
            40.
        } else if width < 370. {
            26.
        } else {
            31.
        };
        let header = div()
            .flex()
            .w_full()
            .max_w(px(1310.))
            .flex_none()
            .items_center()
            .justify_between()
            .child(self.button(Collapse, small, false, cx))
            .child(
                div()
                    .text_color(rgba(0xffffffd9))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(if large { 15. } else { 12. }))
                    .child(if side_header {
                        "Now Playing"
                    } else {
                        "N O W   P L A Y I N G"
                    }),
            )
            .child(self.button(Info, small, false, cx));
        let paused = out.status.paused || out.ended();
        let mut transport = div().flex().w_full().items_center().justify_between();
        if self.multiple() {
            transport = transport.child(self.button(Shuffle, small, false, cx));
        } else {
            transport = transport.child(div().w(px(small)));
        }
        transport = transport
            .child(self.button(Previous, play * 0.84, false, cx))
            .child(self.button(Play, play, paused, cx))
            .child(self.button(Next, play * 0.84, false, cx))
            .child(self.button(Repeat, small, false, cx));
        let mut tools = div()
            .flex()
            .items_center()
            .justify_around()
            .w_full()
            .p_1()
            .rounded_full()
            .relative()
            .when(!self.glass, |d| d.border_1().border_color(rgba(0)))
            .child(material::player_panel(1000., self.glass))
            .child(self.button(Favorite, small, false, cx))
            .child(self.button(Sing, small, false, cx));
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if host::can_route() {
            tools = tools.child(self.button(Route, small, false, cx));
        }
        tools = tools.child(self.button(Queue, small, false, cx));
        let source = if !self.notice.is_empty() {
            self.notice.clone()
        } else if out.status.natural_completion {
            "Playback finished".into()
        } else if out.status.finished
            || (out.status.plan.is_none() && !out.status.busy && !out.status.message.is_empty())
        {
            out.status.message.clone()
        } else if out.status.busy {
            "Preparing playback…".into()
        } else {
            self.source(tile, out)
        };
        let byline = self.byline();
        let labels = div()
            .flex()
            .flex_col()
            .w_full()
            .items_start()
            .gap(px(if short { 1. } else { 5. }))
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_size(px(title))
                    .line_height(px(title * 1.2))
                    .font_weight(FontWeight::BOLD)
                    .child(if self.credits.title.is_empty() {
                        tile.title.clone()
                    } else {
                        self.credits.title.clone()
                    }),
            )
            .when(!byline.is_empty(), |d| {
                d.child(
                    div()
                        .w_full()
                        .truncate()
                        .text_color(rgba(0xffffffd9))
                        .text_size(px(title * 0.67))
                        .line_height(px(title * 0.86))
                        .font_weight(FontWeight::MEDIUM)
                        .child(byline),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .mt(px(if height >= 760. && !wide { 13. } else { 0. }))
                    .max_w_full()
                    .gap_2()
                    .text_color(rgba(0xffffffd9))
                    .text_size(px(if large { 17. } else { 13. }))
                    .child(
                        glyph("M3 10v4M7.5 6v12M12 2v20M16.5 7v10M21 9v6", 16., false)
                            .text_color(rgba(0xffffffd9)),
                    )
                    .child(div().min_w_0().truncate().child(source)),
            );
        let controls = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .w_full()
            .max_w(px(if wide {
                if large { 520. } else { 426. }
            } else {
                (width - 56.).clamp(240., 520.)
            }))
            .min_w_0()
            .gap(px(if height < 700. && !wide { 7. } else { gap }))
            .child(labels)
            .child(self.timeline(out, short, cx))
            .child(transport)
            .child(tools);
        // Details and queue rows need a readable width even on phones where
        // only a small square of artwork fits above the controls.
        let panel = || {
            div()
                .w(px(if wide {
                    side
                } else {
                    (width - 2. * pad).min(520.)
                }))
                .h(px(side))
                .flex_none()
                .rounded(px(18.))
                .p_3()
                .relative()
                .child(material::player_panel(18., self.glass))
        };
        #[cfg(not(target_os = "tvos"))]
        if self.lyrics || self.info || self.up_next {
            self.sleeve.set(None);
        }
        let art = if self.up_next {
            let mut queue = div()
                .id("music-queue")
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().font_weight(FontWeight::BOLD).child("Playing queue"));
            for (index, title, current) in self.tracks() {
                queue = queue.child(
                    div()
                        .id(("queue-track", index))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(px(46.))
                        .px_2()
                        .rounded(px(10.))
                        .map(material::player_row)
                        .when(current, |row| row.bg(material::player_selected()))
                        .child(if current {
                            "▶".to_string()
                        } else {
                            (index + 1).to_string()
                        })
                        .child(div().min_w_0().truncate().child(title.to_owned()))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !current {
                                this.play_track(index);
                            }
                            this.music.up_next = false;
                            cx.notify();
                        })),
                );
            }
            panel().child(queue)
        } else if self.info {
            panel()
                .child(div().id("track-details").size_full().overflow_y_scroll().flex().flex_col()
                    .text_center().gap_2().text_sm()
                    .child(div().flex_none().truncate().font_weight(FontWeight::BOLD).child(tile.source_title.clone()))
                    .child(self.control(Karaoke, small, false, Some("Karaoke options"), cx))
                    .child(self.control(Stop, small, false, Some("Stop playback"), cx))
                    .map(|d|{
                        #[cfg(all(target_family="wasm",feature="static-site"))]
                        if host::can_share(){return d.child(self.button(Share,small,false,cx));}
                        d
                    })
                    .when(!tile.credit.is_empty(), |d| d.child(tile.credit.clone()))
                    .when_some(self.next_title(), |d, next| d.child(div().text_color(rgba(0xffffffd9)).child(format!("Next  ·  {next}"))))
                    .child(div().text_color(rgba(0xffffffd9)).child("Up and down seek 10 seconds. Space plays or pauses. M shows or hides the player.")))
        } else if let Some(lyrics) = lyrics {
            div()
                .w(px(if wide {
                    side.max(184.)
                } else {
                    (width - 2. * pad).min(520.)
                }))
                .h(px(side))
                .flex_none()
                .overflow_hidden()
                .child(lyrics)
        } else {
            let art = receiver.unwrap_or_else(|| self.cover(tile, side));
            #[cfg(not(target_os = "tvos"))]
            let art = if moving && self.sleeve.get().is_some() {
                // Preserve layout while the same image travels to the dock.
                div().size(px(side)).flex_none()
            } else {
                let rect = self.sleeve.clone();
                art.child(
                    gpui::canvas(|_, _, _| (), move |bounds, _, _, _| rect.set(Some(bounds)))
                        .absolute()
                        .inset_0(),
                )
            };
            art
        };
        let (header, art) = if side_header {
            (
                None,
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(side.max(184.)))
                    .items_center()
                    .gap(px(gap))
                    .child(header)
                    .child(art),
            )
        } else {
            (Some(header), art)
        };
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_center()
            .justify_center()
            .gap(px(if wide {
                (width * 0.065).min(96.)
            } else if height < 700. {
                12.
            } else {
                28.
            }))
            .when(!wide, |d| d.flex_col())
            .child(art)
            .child(controls);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .p(px(pad))
            .text_color(rgb(PLAYER_INK))
            .relative()
            .when_some(backdrop, |d, b| d.child(b))
            .when(!wide && height >= 800., |view| view.pt(px(38.)))
            .children(header)
            .child(body)
    }

    pub(super) fn mini(
        &self,
        tile: &Tile,
        out: &Output,
        width: f32,
        cx: &Context<Bluefin>,
    ) -> gpui::Div {
        let paused = out.status.paused || out.ended();
        let byline = self.byline();
        let detail = if byline.is_empty() {
            tile.source_title.clone()
        } else {
            byline
        };
        let label = div()
            .id("music-expand")
            .aria_label("Open Now Playing")
            .h_full()
            .flex()
            .items_center()
            .gap_3()
            .min_w_0()
            .flex_1()
            .cursor_pointer()
            .child(self.cover(tile, 44.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .child(if self.credits.title.is_empty() {
                                tile.title.clone()
                            } else {
                                self.credits.title.clone()
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(rgba(0xffffffd9))
                            .child(detail),
                    ),
            )
            .on_click(cx.listener(|ui, _, w, cx| ui.music_button(Expand, w, cx)));
        let bar = crate::mini::player_bar(self.glass)
            .max_w(px(940.))
            .child(label)
            .when(width >= 560., |d| {
                d.child(self.button(Previous, 36., false, cx))
            })
            .child(self.button(Play, 35., paused, cx))
            .when(width >= 320., |d| {
                d.child(self.button(Next, 36., false, cx))
            })
            .child(self.button(Stop, 35., false, cx))
            .when(out.timed(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left_4()
                        .right_4()
                        .bottom(px(1.))
                        .h(px(2.))
                        .rounded_full()
                        .bg(rgba(material::PLAYER_TRACK))
                        .child(div().h_full().rounded_full().bg(rgb(PERIWINKLE)).w(
                            gpui::relative(
                                (out.status.position / out.status.duration).clamp(0., 1.) as f32,
                            ),
                        )),
                )
            });
        div()
            .flex()
            .w_full()
            .justify_center()
            .flex_none()
            .child(bar)
    }
}
