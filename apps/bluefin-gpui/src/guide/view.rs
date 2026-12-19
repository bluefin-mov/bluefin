//! One timeline for the ruler, clipping, selection and elapsed time. Only
//! visible stations request artwork, including on long directory pages.
use super::*;

#[derive(Clone, Copy)]
struct Grid {
    width: f32,
    rail: f32,
    row: f32,
    slots: i64,
    narrow: bool,
    small: bool,
    tv: bool,
    ink: u32,
    start: i64,
    now: i64,
}
impl Grid {
    fn new(stage: cinema::Stage, tv: bool, ink: u32, start: i64, now: i64) -> Self {
        let width = stage.width;
        let narrow = width < 540.;
        let small = width < 760. || stage.height < 540.;
        let rail = if width < 320. {
            108.
        } else if narrow {
            126.
        } else if small {
            172.
        } else if tv {
            266.
        } else {
            238.
        };
        let slots = ((width - rail) / if tv { 213. } else { 172. })
            .floor()
            .clamp(1., 4.) as i64;
        let row = if stage.height < 540. {
            62.
        } else if tv {
            80.
        } else {
            74.
        };
        Self {
            width,
            rail,
            row,
            slots,
            narrow,
            small,
            tv,
            ink,
            start,
            now,
        }
    }

    fn span(self) -> i64 {
        self.slots * STEP
    }
    fn tint(self, alpha: u32) -> gpui::Rgba {
        rgba((self.ink << 8) | alpha)
    }
    fn title(self) -> f32 {
        if self.tv {
            19.
        } else if self.small {
            15.
        } else {
            17.
        }
    }
    fn caption(self) -> f32 {
        if self.tv {
            15.
        } else if self.small {
            13.
        } else {
            14.
        }
    }

    fn ruler(self, status: String, glass: bool) -> gpui::Div {
        let mut times = div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center();
        for i in 0..self.slots {
            times = times.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .truncate()
                    .child(label(self.start + i * STEP, "%-I:%M %p")),
            );
        }

        div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(if self.tv { 38. } else { 32. }))
            .text_size(px(self.caption()))
            .font_weight(FontWeight::SEMIBOLD)
            .relative()
            .when(glass, |d| d.child(material::navigation(1000., self.ink)))
            .child(div().w(px(self.rail)).pl_2().truncate().child(label(
                self.start,
                if self.narrow {
                    "%a %-d %b"
                } else {
                    "%A, %b %-d"
                },
            )))
            .child(times)
            .child(
                div()
                    .flex_none()
                    .pr_2()
                    .text_color(self.tint(205))
                    .child(status),
            )
    }
}

fn visible_rows(count: usize, offset: f32, height: f32, pitch: f32) -> std::ops::Range<usize> {
    let first = (offset / pitch).floor() as usize;
    let end = ((offset + height) / pitch).ceil() as usize;
    first.saturating_sub(3).min(count)..end.saturating_add(3).min(count)
}

fn icon(name: &str, filled: bool) -> gpui::Svg {
    let path = match name {
        "earlier" => "M14.5 5.5 8 12l6.5 6.5",
        "later" => "M9.5 5.5 16 12l-6.5 6.5",
        "guide-refresh" => "M20.5 10a8.5 8.5 0 1 0-2.3 8M20.5 4v6h-6",
        "guide-explore" => "M3 4h7v7H3zM14 4h7v7h-7zM3 15h7v5H3zM14 15h7v5h-7z",
        _ => "m12 2.7 2.9 5.9 6.6 1-4.8 4.6 1.2 6.6-5.9-3.1-5.9 3.1 1.2-6.6-4.8-4.6 6.6-1z",
    };
    let fill = if filled { "black" } else { "none" };
    gpui::svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{path}" fill="{fill}" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#).as_bytes())
}

// Transparent station marks often supply only white or only black lettering.
// Sample a bounded number of visible BGRA pixels to choose the backing plate.
fn logo_background(pixels: &[u8]) -> u32 {
    let stride = (pixels.len() / (4 * 256)).max(1);
    let mut light = 0;
    let mut dark = 0;
    for p in pixels
        .chunks_exact(4)
        .step_by(stride)
        .filter(|p| p[3] >= 128)
    {
        let luma = (p[2] as u32 * 3 + p[1] as u32 * 6 + p[0] as u32) / 10;
        if luma >= 140 {
            light += 1;
        } else {
            dark += 1;
        }
    }
    if light > dark { NAVY } else { SILVER }
}

fn times(a: i64, b: i64) -> String {
    let format = if label(a, "%p") == label(b, "%p") {
        "%-I:%M"
    } else {
        "%-I:%M %p"
    };
    format!("{} – {}", label(a, format), label(b, "%-I:%M %p"))
}

impl Bluefin {
    fn guide_controls(&self, grid: Grid, cx: &mut Context<Self>) -> gpui::Div {
        let labels = grid.width >= 810.;
        let button = |id: &'static str, text: &'static str| {
            let focused = self.guide.focused(id);
            let on = id == "guide-favorites" && self.guide.favorites;
            let color = if focused && !self.preferences.glass {
                NAVY
            } else {
                grid.ink
            };
            div()
                .id(id)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .h(px(if grid.tv { 48. } else { 44. }))
                .min_w(px(44.))
                .rounded_full()
                .cursor_pointer()
                .text_size(px(grid.title() - 1.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .relative()
                .when(!self.preferences.glass, |d| {
                    d.when(!matches!(id, "earlier" | "now" | "later"), |d| {
                        d.bg(grid.tint(19))
                    })
                    .when(on, |d| d.bg(rgba((PERIWINKLE << 8) | 76)))
                    .when(focused, |d| d.bg(rgb(PERIWINKLE)))
                })
                .when(self.preferences.glass, |d| {
                    if matches!(id, "earlier" | "now" | "later") {
                        d.when(focused, |d| d.child(material::rim(1000., grid.ink, true)))
                    } else {
                        d.child(material::glass(1000., grid.ink, on || focused))
                    }
                })
                .hover(|d| d.bg(rgba(0xffffff18)))
                .when(id != "now", |d| {
                    d.child(icon(id, on).size(px(20.)).text_color(rgb(color)))
                })
                .when(!text.is_empty(), |d| {
                    d.px(px(if id == "now" { 9. } else { 15. })).child(text)
                })
        };
        let step = |by| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                this.guide.advance(by);
                this.guide.star = false;
                this.changed(cx)
            })
        };
        let timeline = div()
            .flex_none()
            .flex()
            .items_center()
            .rounded_full()
            .when(!self.preferences.glass, |d| d.bg(grid.tint(21)))
            .relative()
            .when(self.preferences.glass, |d| {
                d.child(material::navigation(1000., grid.ink))
            })
            .child(button("earlier", "").on_click(step(-1)))
            .child(button("now", "Live").on_click(step(0)))
            .child(button("later", "").on_click(step(1)));
        let tools = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .flex_none()
            .child(
                button("guide-favorites", if labels { "Favorites" } else { "" }).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.flip_favorites();
                        this.changed(cx)
                    }),
                ),
            )
            .child(
                button(
                    "guide-explore",
                    if labels || (335.0..535.).contains(&grid.width) {
                        "Explore"
                    } else {
                        ""
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.browse(Shelf::Live);
                    this.changed(cx)
                })),
            );
        let reload = button("guide-refresh", "").on_click(cx.listener(|this, _, _, cx| {
            this.refresh_guide();
            this.changed(cx)
        }));
        let expand = self
            .button(
                "guide-space",
                if self.guide.expanded {
                    "Done"
                } else {
                    "Expand"
                },
                grid.ink,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if this.guide.expanded {
                    this.close_expanded_guide();
                } else {
                    this.guide.expanded = true;
                }
                this.searching = false;
                this.changed(cx);
            }));
        let search = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(self.search_field(grid.ink, cx));
        let row = div().flex().flex_none().gap(px(8.)).items_center();
        if grid.width < 535. {
            return div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(row.justify_between().child(timeline).child(tools))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(search)
                        .child(reload)
                        .child(expand),
                );
        }
        row.child(timeline)
            .child(tools)
            .child(search)
            .child(reload)
            .child(expand)
    }

    pub(super) fn logo(&self, t: &Tile, w: f32, h: f32, cx: &Context<Self>) -> gpui::Div {
        let mut logo = div()
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .overflow_hidden();
        let url = channels::station_logo(t)
            .filter(|_| self.preferences.directory)
            .or(t.preview.as_deref());
        if let Some(image) = self.artwork(t).or_else(|| self.previews.image_url(url?)) {
            return logo
                .bg(rgb(logo_background(image.as_bytes(0).unwrap_or_default())))
                .p(px(4.))
                .child(img(image).size_full().object_fit(ObjectFit::Contain));
        }
        if let Some(url) = url {
            logo = logo.children(self.previews.visible_url(url.to_owned(), cx));
        }
        logo.bg(rgba((PERIWINKLE << 8) | 35)).child(
            nav_icon(Shelf::Guide)
                .size(px(22.))
                .text_color(rgb(PERIWINKLE)),
        )
    }

    fn guide_feature(&self, channel: &Tile, grid: Grid, cx: &mut Context<Self>) -> gpui::Div {
        let at = self.guide.cursor.unwrap_or(grid.now);
        let listing = self.listings(channel).find_map(|p| {
            let (a, b) = bounds(p)?;
            (a <= at && at < b).then_some((p, a, b))
        });
        let (meta, title, desc) = if let Some((p, a, b)) = listing {
            let live = if (a..b).contains(&grid.now) {
                "On now"
            } else if a > grid.now {
                "Upcoming"
            } else {
                "Earlier"
            };
            (
                format!("{live}   ·   {}   ·   {}", channel.title, times(a, b)),
                p.title.clone(),
                p.description.clone(),
            )
        } else {
            let status = if self.listings_pending(channel) {
                "Loading listings…"
            } else if self.guide.cursor.is_some() {
                "No listing for this time"
            } else {
                "Watch live"
            };
            (
                status.into(),
                channel.title.clone(),
                channel.description.clone(),
            )
        };
        let tile = channel.clone();
        let program = listing.map(|(p, _, _)| p.clone());
        let line = div()
            .text_size(px(grid.caption()))
            .line_height(px(21.))
            .truncate();
        let mut feature = div()
            .flex()
            .items_center()
            .gap(px(20.))
            .flex_none()
            .h(px(if grid.tv { 110. } else { 98. }))
            .rounded(px(18.))
            .px(px(20.))
            .bg(linear_gradient(
                90.,
                linear_color_stop(rgba((PERIWINKLE << 8) | 41), 0.),
                linear_color_stop(grid.tint(8), 1.),
            ))
            .child(self.logo(channel, 106., 66., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(grid.caption()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(meta),
                    )
                    .child(
                        div()
                            .text_size(px(if grid.tv { 28. } else { 24. }))
                            .line_height(px(34.))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(title),
                    )
                    .when(!desc.is_empty(), |d| d.child(line.child(desc))),
            );
        if program.is_some() || self.guide.cursor.is_none() {
            let watching = program
                .as_ref()
                .and_then(bounds)
                .is_none_or(|(a, b)| (a..b).contains(&grid.now));
            feature = feature.child(
                self.button(
                    "guide-action",
                    if watching { "Watch live" } else { "Details" },
                    grid.ink,
                )
                .bg(rgb(SILVER))
                .text_color(rgb(NAVY))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(p) = program.clone() {
                        this.open_listing(tile.clone(), p, cx);
                    } else {
                        this.activate(tile.clone(), cx);
                    }
                    this.changed(cx)
                })),
            );
        }
        feature
    }

    fn listings_pending(&self, channel: &Tile) -> bool {
        match channel.source.as_str() {
            "iptv-org" => self.guide.directory.listing_pending(&channel.id),
            attached::SOURCE => self.attached.schedule.pending.is_some(),
            "public-live" => self.guide.pending.is_some(),
            _ => self
                .owner(&channel.source)
                .is_some_and(|lib| lib.schedule.pending.is_some()),
        }
    }

    fn guide_station(
        &self,
        channel: &Tile,
        i: usize,
        grid: Grid,
        active: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let favorite = self.is_favorite(channel);
        let focused = active && self.guide.star;
        let t = channel.clone();
        let watch = channel.clone();
        let star = div()
            .id("star")
            .flex_none()
            .w(px(44.))
            .h(px(44.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|d| d.bg(grid.tint(28)))
            .when(focused, |d| d.bg(rgb(PERIWINKLE)))
            .child(
                icon("star", favorite)
                    .size(px(if grid.tv { 22. } else { 19. }))
                    .text_color(if focused {
                        rgb(NAVY)
                    } else if favorite {
                        rgb(grid.ink)
                    } else {
                        grid.tint(144)
                    }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_favorite(&t);
                this.changed(cx)
            }));
        let stacked = grid.rail < 200.;
        let title = div()
            .min_w_0()
            .overflow_hidden()
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(if stacked { 13. } else { grid.title() - 1. }))
            .line_height(px(if stacked { 17. } else { 21. }))
            .when(stacked, |d| d.truncate().text_center())
            .when(!stacked, |d| d.flex_1().line_clamp(2))
            .child(channel.title.clone());
        let mark = if stacked {
            self.logo(channel, grid.rail.min(120.) - 53., grid.row - 37., cx)
        } else {
            self.logo(channel, 66., 46., cx)
        };
        let name = div()
            .id("channel")
            .flex_1()
            .h_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .rounded(px(12.))
            .hover(|d| d.bg(grid.tint(13)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = i;
                this.activate(watch.clone(), cx);
                this.changed(cx)
            }));
        let rail = div()
            .flex_none()
            .flex()
            .items_center()
            .h_full()
            .w(px(grid.rail))
            .pr(px(8.));
        if stacked {
            // Keep the full station name as a second tap target on phones.
            let tile = channel.clone();
            rail.flex_col()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .w_full()
                        .h(px(grid.row - 23.))
                        .child(star)
                        .child(name.child(mark)),
                )
                .child(
                    div()
                        .id("station-name")
                        .w_full()
                        .cursor_pointer()
                        .child(title)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected = i;
                            this.activate(tile.clone(), cx);
                            this.changed(cx)
                        })),
                )
        } else {
            rail.child(star).child(name.child(mark).child(title))
        }
    }

    fn guide_lane(
        &self,
        channel: &Tile,
        i: usize,
        grid: Grid,
        active: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut lane = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden();
        let mut covered = grid.start;
        let at = self.guide.cursor.unwrap_or(grid.now);
        let mut any = false;
        let mut focused = false;
        for (j, p) in self.listings(channel).enumerate() {
            let Some((a, b)) = bounds(p) else { continue };
            let Some((left, width)) = segment(grid.start, grid.span(), covered, a, b) else {
                continue;
            };
            let visible_start = a.max(grid.start).max(covered);
            let visible_end = b.min(grid.start + grid.span());
            covered = b;
            any = true;
            let selected = active && (visible_start..visible_end).contains(&at);
            focused |= selected;
            let tile = channel.clone();
            let listing = p.clone();
            let live = (a..b).contains(&grid.now);
            let cell_width = (grid.width - grid.rail) * width;
            let mut card = div()
                .id(("program", j))
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .justify_center()
                .overflow_hidden()
                .rounded(px(12.))
                .border_2()
                .border_color(grid.tint(0))
                .bg(grid.tint(if live { 27 } else { 15 }))
                .cursor_pointer()
                .hover(|d| d.bg(grid.tint(43)))
                .when(selected, |d| d.border_color(rgb(grid.ink)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected = i;
                    this.open_listing(tile.clone(), listing.clone(), cx);
                    this.changed(cx)
                }));
            if live && visible_start < grid.now && grid.now < visible_end {
                let elapsed =
                    (grid.now - visible_start) as f32 / (visible_end - visible_start) as f32;
                card = card.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(gpui::relative(elapsed))
                        .bg(rgba((PERIWINKLE << 8) | 64)),
                );
            }
            if cell_width > 35. {
                let inset = if cell_width < 100. {
                    4.
                } else if grid.small {
                    9.
                } else {
                    13.
                };
                let sub = if cell_width >= 165. {
                    times(a, b)
                } else {
                    label(a, "%-I:%M")
                };
                card = card.child(
                    div()
                        .relative()
                        .px(px(inset))
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(grid.title()))
                                .line_height(px(grid.title() + 4.))
                                .when(grid.row >= 74., |d| d.line_clamp(2))
                                .when(grid.row < 74., |d| d.truncate())
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(p.title.clone()),
                        )
                        .when(cell_width > 60., |d| {
                            d.child(
                                div()
                                    .text_size(px(grid.caption()))
                                    .line_height(px(grid.caption() + 6.))
                                    .text_color(grid.tint(220))
                                    .truncate()
                                    .child(sub),
                            )
                        }),
                );
            }
            lane = lane.child(
                div()
                    .absolute()
                    .h_full()
                    .left(gpui::relative(left))
                    .w(gpui::relative(width))
                    .pr(px(4.))
                    .child(card),
            );
        }
        let live = self.guide.cursor.is_none();
        if !any {
            let tile = channel.clone();
            let pending = self.listings_pending(channel);
            lane = lane.child(
                div()
                    .id("no-program")
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .rounded(px(12.))
                    .px_3()
                    .bg(grid.tint(10))
                    .text_size(px(grid.title()))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if live {
                                "Watch live"
                            } else if pending {
                                "Loading listings…"
                            } else {
                                "No listing at this time"
                            }),
                    )
                    .when(live, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(grid.tint(24)))
                            .child(
                                div()
                                    .text_size(px(grid.caption()))
                                    .text_color(grid.tint(208))
                                    .truncate()
                                    .child(if pending {
                                        "Loading listings…"
                                    } else {
                                        "Schedule unavailable"
                                    }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected = i;
                                this.activate(tile.clone(), cx);
                                this.changed(cx)
                            }))
                    }),
            );
        }
        lane.when(active && !focused, |d| {
            d.rounded(px(12.)).border_2().border_color(rgb(grid.ink))
        })
    }

    pub(crate) fn guide_view(
        &self,
        stage: cinema::Stage,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(6.))
            .px_2();
        if !self.guide_enabled() {
            return page
                .justify_center()
                .items_center()
                .gap_3()
                .child(nav_icon(Shelf::Guide).size(px(46.)).text_color(rgb(ink)))
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::BOLD)
                        .child("Live TV"),
                )
                .child("Turn on public live TV in Sources to see the guide.")
                .child(
                    self.button("live-settings", "Sources", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.browse(Shelf::Sources);
                            this.changed(cx)
                        })),
                );
        }
        let now = Utc::now().timestamp();
        let grid = Grid::new(stage, self.television, ink, self.guide.start(now), now);
        let overlay = stage.guide_insets;
        let (top, bottom) = overlay.unwrap_or_default();
        page = page.child(self.guide_controls(grid, cx));
        if self.preferences.directory && stage.height > 420. && !self.searching {
            let chip = |active: bool| {
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(40.))
                    .px_3()
                    .rounded_full()
                    .text_sm()
                    .when(self.preferences.glass, |d| {
                        d.child(material::glass(1000., grid.ink, active))
                            .when(active, |d| d.font_weight(FontWeight::BOLD))
                    })
                    .when(!self.preferences.glass, |d| {
                        if active {
                            d.bg(rgb(SILVER)).text_color(rgb(NAVY))
                        } else {
                            d.bg(grid.tint(20))
                        }
                    })
            };
            let mut genres = div()
                .id("live-genres")
                .track_scroll(&self.guide.genres)
                .flex()
                .flex_none()
                .gap_2()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                // The floating header allows vertical scrolling through to
                // channels. Consume horizontal input even at the rail ends
                // so the timeline behind it never inherits the same swipe.
                .on_scroll_wheel(cx.listener(|ui, e: &gpui::ScrollWheelEvent, w, cx| {
                    let delta = e.delta.pixel_delta(w.line_height());
                    if e.modifiers.shift && delta.x == px(0.) {
                        let rail = &ui.guide.genres;
                        let x = (rail.offset().x + delta.y).clamp(-rail.max_offset().x, px(0.));
                        rail.set_offset(gpui::point(x, px(0.)));
                        cx.notify();
                    }
                    if e.modifiers.shift || delta.x.abs() > delta.y.abs() {
                        cx.stop_propagation();
                    }
                }));
            if let Some(name) = &self.guide.genre {
                genres = genres.child(chip(true).child(explore::title(name)));
            }
            for (i, (label, query)) in [
                ("All", ""),
                ("News", "news"),
                ("Sports", "sports"),
                ("Movies", "movies"),
                ("Music", "music"),
                ("Kids", "kids"),
                ("Entertainment", "entertainment"),
                ("Documentary", "documentary"),
                ("Culture", "culture"),
                ("Science", "science"),
                ("Weather", "weather"),
                ("Education", "education"),
                ("Travel", "travel"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = self.guide.genre.is_none() && self.query == query;
                genres = genres.child(
                    chip(active)
                        .id(("live-genre", i))
                        .cursor_pointer()
                        .child(label)
                        .on_click(cx.listener(move |ui, _, w, cx| {
                            ui.guide.genre = None;
                            ui.query = query.to_owned();
                            ui.text_selection = query.len()..query.len();
                            ui.marked = None;
                            ui.selected = 0;
                            ui.guide.scroll = ScrollHandle::new();
                            ui.searching = false;
                            w.dismiss_virtual_keyboard();
                            ui.changed(cx);
                        })),
                );
            }
            page = page.child(genres);
        }
        let channels: Vec<_> = self.channels().collect();
        let selected = self.selected.min(channels.len().saturating_sub(1));
        if !grid.small
            && overlay.is_none()
            && stage.height >= 600.
            && let Some(channel) = channels.get(selected)
        {
            page = page.child(self.guide_feature(channel, grid, cx));
        }
        let mut messages = Vec::new();
        for lib in [&self.on_device, &self.library] {
            for text in [&lib.error, &lib.schedule.error, &lib.schedule.message] {
                if !text.is_empty() {
                    messages.push(text.as_str());
                }
            }
        }
        for text in [
            &self.attached.error,
            &self.attached.schedule.message,
            &self.attached.schedule.error,
        ] {
            if !text.is_empty() {
                messages.push(text.as_str());
            }
        }
        if !self.guide.error.is_empty() {
            messages.push(&self.guide.error);
        }
        if !self.guide.directory.message.is_empty() {
            messages.push(&self.guide.directory.message)
        }

        if !self.error.is_empty() {
            messages.push(&self.error)
        }
        if let Some(msg) = messages.last() {
            page = page.child(div().text_sm().child(msg.to_string()))
        }
        let count = channels.len();
        let dir = &self.guide.directory;
        let loading = dir.loading() || self.library.busy() || self.on_device.busy();
        let checking = dir.checking();
        let more_owned =
            self.library.has_more() || self.on_device.has_more() || self.attached.has_more();
        let more = dir.more() || more_owned;
        let status = if loading {
            "Loading…".to_string()
        } else if checking {
            format!("{} ready…", count)
        } else if more {
            format!("{}+ live", count)
        } else {
            format!("{} live", count)
        };
        let offset = (-f32::from(self.guide.scroll.offset().y)).max(0.);
        let toolbar = if grid.width < 535. { 102. } else { 52. };
        let genres = if self.preferences.directory && stage.height > 420. && !self.searching {
            46.
        } else {
            0.
        };
        let notices = if messages.is_empty() { 0. } else { 28. };
        let head = if overlay.is_some() {
            top + toolbar + genres + 38. + notices
        } else {
            0.
        };
        let mut timeline = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .when(overlay.is_some(), |d| d.px_2())
            .on_scroll_wheel(cx.listener(move |ui, e: &gpui::ScrollWheelEvent, w, cx| {
                let delta = e.delta.pixel_delta(w.line_height());
                let dx = if e.modifiers.shift && delta.x == px(0.) {
                    delta.y
                } else {
                    delta.x
                };
                if dx == px(0.) || (!e.modifiers.shift && dx.abs() <= delta.y.abs()) {
                    return;
                }
                let seconds = (-f32::from(dx) * grid.span() as f32
                    / (grid.width - grid.rail).max(80.))
                .round() as i64;
                let now = Utc::now().timestamp();
                let start = ui.guide.start(now);
                // Snap when a swipe crosses the live boundary. A subsequent
                // deliberate drag can still reveal the previous half hour.
                let target = start + seconds;
                let home = slot(now);
                let target = if start != home && (start - home).signum() != (target - home).signum()
                {
                    home
                } else {
                    target
                };
                ui.guide.seek(target, now);
                ui.guide.star = false;
                if slot(start) != slot(ui.guide.start(now)) {
                    ui.changed(cx)
                } else {
                    cx.notify()
                }
                cx.stop_propagation();
            }));
        page = page.child(grid.ruler(status, overlay.is_some() && self.preferences.glass));
        let mut list = div()
            .id("guide-rows")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.guide.scroll)
            .pt(px(head))
            .pb(px(
                bottom + if self.guide.cursor.is_some() { 68. } else { 0. }
            ));
        let pitch = grid.row + 4.;
        self.guide.pitch.set(pitch);
        self.guide.insets.set(head + bottom);
        let height = f32::from(self.guide.scroll.bounds().size.height);
        let first = (offset - head).max(0.);
        let window = visible_rows(
            count,
            first,
            if height > 0. { height } else { stage.height },
            pitch,
        );
        // The spacers preserve scroll range and native momentum. Only the
        // visible guide and a small overscan need text, logos and hitboxes.
        let spacer = |rows: usize| div().flex_none().h(px(rows as f32 * pitch));
        list = list.child(spacer(window.start));
        for i in window.clone() {
            let channel = channels[i];
            let active =
                i == selected && !self.in_menu && self.guide.toolbar.is_none() && !self.searching;
            list = list.child(
                div()
                    .id(("guide-channel", i))
                    .flex()
                    .items_center()
                    .flex_none()
                    .h(px(pitch))
                    .pb(px(4.))
                    .child(self.guide_station(channel, i, grid, active, cx))
                    .child(self.guide_lane(channel, i, grid, active && !self.guide.star, cx)),
            );
        }
        list = list.child(spacer(count - window.end));
        let near_end = first + height + 4. * pitch >= count as f32 * pitch;
        // Bound speculative work if a country has very few playable feeds.
        // A manual continuation remains available even with zero results.
        if more
            && !checking
            && !loading
            && !self.guide.favorites
            && near_end
            && (offset > 0. || dir.rows.len() <= bluefin_catalog::public_live_directory::PAGE_SIZE)
            && (count > 0 || dir.more())
        {
            let owner = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |ui, cx| {
                    if ui.shelf != Shelf::Guide || ui.player.is_some() {
                        return;
                    }
                    if ui.guide.directory.more() {
                        ui.guide.directory.load(&ui.preferences);
                    }
                    ui.attached.next();
                    ui.library.next();
                    ui.on_device.next();
                    ui.changed(cx);
                });
            });
        }
        if channels.is_empty() {
            list = list.child(div().py_3().child(
                if self.guide.directory.loading() || self.library.busy() || self.on_device.busy() {
                    "Loading channels…"
                } else if self.guide.directory.checking() {
                    "Checking live broadcasts…"
                } else if self.guide.favorites {
                    "Select the star next to a channel to add it to Favorites."
                } else if self.guide.directory.no_signal() {
                    "No matching stream is available right now. Try another category or refresh."
                } else if !self.query.is_empty() {
                    "No matching channels."
                } else {
                    "No channels here yet. Add live TV in Sources."
                },
            ));
        }
        if dir.more() && !checking && !loading {
            list = list.child(
                self.button(
                    "more-public",
                    format!(
                        "More channels · {} of {} listed",
                        self.guide.directory.rows.len(),
                        self.guide.directory.total
                    ),
                    ink,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.guide.directory.load(&this.preferences);
                    this.changed(cx)
                })),
            );
        }
        if self.library.has_more() || self.on_device.has_more() || self.attached.has_more() {
            list = list.child(
                self.button("more-guide", "Load more channels", ink)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.attached.next();
                        this.library.next();
                        this.on_device.next();
                        this.changed(cx)
                    })),
            );
        }
        timeline = timeline.child(list);
        page = if overlay.is_some() {
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(timeline)
                .when(!self.preferences.glass, |d| {
                    d.child(material::veil(head, ink, offset))
                })
                .child(
                    page.absolute()
                        .top(px(top))
                        .left_0()
                        .right_0()
                        .flex_none()
                        .block_mouse_except_scroll(),
                )
        } else {
            page.relative().child(timeline)
        };
        if self.guide.cursor.is_some() {
            page = page.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(bottom + 12.))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("jump-live")
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(46.))
                            .w(px(104.))
                            .rounded_full()
                            .border_1()
                            .border_color(rgba((SILVER << 8) | 130))
                            .when(!self.preferences.glass, |d| d.bg(rgba((NAVY << 8) | 220)))
                            .text_color(rgb(SILVER))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .occlude()
                            .when(self.preferences.glass, |d| {
                                d.child(material::navigation(24., SILVER))
                            })
                            .child("Now")
                            .on_click(cx.listener(|ui, _, w, cx| {
                                w.stop_touch_momentum();
                                ui.guide.advance(0);
                                ui.guide.star = false;
                                ui.changed(cx);
                            })),
                    ),
            );
        }
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_window_and_now_do_not_depend_on_catalog_size() {
        assert_eq!(visible_rows(0, 0., 600., 75.), 0..0);
        assert_eq!(visible_rows(10000, 7500., 600., 75.), 97..111);
        assert_eq!(visible_rows(10000, 749625., 600., 75.), 9992..10000);
        let mut guide = Guide::default();
        let now = 1800 * 12345 + 10;
        guide.last_slot = Some(slot(now) + 2 * STEP);
        guide.seek(now + 7 * STEP, now);
        assert_eq!(guide.cursor, guide.last_slot);
        guide.seek(slot(now), now);
        assert_eq!(guide.cursor, None);
    }

    #[test]
    fn transparent_logos_get_a_contrasting_plate() {
        assert_eq!(logo_background(&[0, 0, 0, 0, 255, 255, 255, 255]), NAVY);
        assert_eq!(logo_background(&[255, 255, 255, 0, 0, 0, 0, 255]), SILVER);
    }

    #[test]
    fn time_columns_fit_the_stage_and_authenticated_window() {
        for (width, height, tv) in [
            (320., 568., false),
            (390., 844., false),
            (844., 390., false),
            (820., 1180., false),
            (1280., 720., true),
            (1920., 1080., true),
        ] {
            let nav = Layout::new(&catalog::TABS, width, height, tv);
            let grid = Grid::new(cinema::Stage::new(width, height, &nav), tv, NAVY, 0, 0);
            assert!((grid.width - grid.rail) / grid.slots as f32 >= 165.);
            assert!((STEP..=4 * STEP).contains(&grid.span()));
            if tv {
                assert_eq!(grid.slots, 4);
            }
        }
    }
}
