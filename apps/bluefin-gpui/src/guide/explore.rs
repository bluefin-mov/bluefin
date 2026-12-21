//! A directory of categories, with just-in-time previews from the same
//! checked feeds as the timeline. Enter any row for its complete guide.
use super::*;

pub(crate) fn region_name(code: &str) -> &str {
    markets::MARKETS
        .iter()
        .find_map(|&(id, name)| (id == code).then_some(name))
        .unwrap_or(code)
}
pub(super) fn title(topic: &str) -> String {
    if let Some(country) = topic.strip_prefix("region:") {
        return region_name(country).to_owned();
    }
    let mut name = topic.replace('-', " ");
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    name
}

impl Bluefin {
    pub(crate) fn close_expanded_guide(&mut self) {
        self.guide.expanded = false;
        if self.guide.genre.take().is_some() {
            self.browse(Shelf::Live);
        }
    }
    pub(crate) fn open_guide(&mut self, topic: Option<String>) {
        self.browse(Shelf::Guide);
        self.guide.expanded = true;
        self.guide.genre = topic;
    }
    pub(crate) fn explore_tv(
        &self,
        stage: cinema::Stage,
        bottom: Option<gpui::Pixels>,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let dir = &self.guide.directory;
        let narrow = stage.width < 540.;
        let tint = |a: u32| rgba((ink << 8) | a);
        let mut page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_2()
            .px_2();
        page = page.children(self.page_progress(ink, cx));
        if let Some(draft) = self.guide.edit_checks {
            return self
                .channel_options(draft, ink, cx)
                .when_some(bottom, |d, end| d.pb(end));
        }
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .flex_none()
            .child(
                self.button("return-guide", "‹ Guide", ink)
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.browse(Shelf::Guide);
                        ui.changed(cx);
                    })),
            )
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .when(stage.width > 350., |d| d.text_lg().child("Explore")),
            )
            .child(
                self.button("live-options", "Options", ink)
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.guide.edit_checks = Some(ui.extra_checks);
                        ui.scroll = ScrollHandle::new();
                        cx.notify();
                    })),
            )
            .child(
                self.button("search", "", ink)
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.open_guide(None);
                        ui.searching = true;
                        ui.changed(cx);
                    })),
            );
        page = page.child(header);
        let all = if dir.total == 0 {
            "All channels".to_owned()
        } else {
            format!("All channels  ·  {} in directory", dir.total)
        };
        page = page.child(
            div()
                .id("all-live")
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .h(px(48.))
                .px_3()
                .rounded(px(16.))
                .bg(tint(22))
                .cursor_pointer()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(all))
                .child("›")
                .on_click(cx.listener(|ui, _, _, cx| {
                    ui.open_guide(None);
                    ui.changed(cx);
                })),
        );
        if !dir.countries.is_empty() {
            let mut regions = div()
                .id("live-regions")
                .flex_none()
                .flex()
                .gap_2()
                .overflow_x_scroll()
                .restrict_scroll_to_axis();
            for (i, code) in dir.countries.iter().enumerate() {
                let topic = format!("region:{code}");
                regions = regions.child(
                    div()
                        .id(("tv-region", i))
                        .flex_none()
                        .flex()
                        .items_center()
                        .h(px(41.))
                        .px_3()
                        .rounded_full()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(tint(20))
                        .when(dir.local.as_deref() == Some(code), |d| {
                            d.bg(rgb(SILVER)).text_color(rgb(NAVY))
                        })
                        .cursor_pointer()
                        .child(region_name(code).to_owned())
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            ui.open_guide(Some(topic.clone()));
                            ui.changed(cx);
                        })),
                );
            }
            page = page.child(regions);
        }
        if !self.error.is_empty() {
            page = page.child(div().text_sm().child(self.error.clone()));
        }
        let mut list = div()
            .id("explore-rows")
            .when_some(bottom, |d, end| d.pb(end))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll);
        if dir.topics.is_empty() {
            let status = if dir.loading() {
                "Loading channels…"
            } else if !dir.message.is_empty() {
                &dir.message
            } else {
                "No categories available. Open All channels for the guide."
            };
            list = list.child(div().py_4().child(status.to_owned()));
        }
        let offset = (-f32::from(self.scroll.offset().y)).max(0.);
        let mut start = false;
        let mut groups: Vec<_> = dir.topics.iter().collect();
        self.shelves.sort(Shelf::Live, &mut groups, |g| &g.name);
        let deck = shelves::Deck::new(groups.iter().map(|g| g.name.as_str()), &self.scroll);
        let mut y = 0.;
        for (index, group) in groups.into_iter().enumerate() {
            let mode = self.shelves.mode(Shelf::Live, &group.name);
            let height = if narrow { 82. } else { 106. };
            let pitch = match mode {
                0 => 54.,
                2 => height * 2. + 134.,
                _ => height + 98.,
            };
            let top = y;
            y += pitch;
            deck.estimate(index, self.scroll.bounds().top() + px(top - offset + 23.));
            if (y < offset - 100. || top > offset + stage.height)
                && !self.shelves.dragging(&group.name)
            {
                list = list.child(div().flex_none().h(px(pitch)));
                continue;
            }
            let heading = self.shelf_header(&deck, index, title(&group.name), ink, cx);
            if mode == 0 {
                list = list.child(div().flex_none().h(px(pitch)).child(heading));
                continue;
            }
            if !group.requested.replace(true) {
                start = true;
            }
            let mut row = div()
                .id(("tv-previews", index))
                .flex()
                .gap(px(12.))
                .min_w_0()
                .overflow_x_scroll()
                .restrict_scroll_to_axis();
            let width = if narrow { 146. } else { 200. };
            let mut count = 0usize;
            let ready: Vec<_> = group.rows.iter().filter(|t| dir.ready(t)).collect();
            for group in ready.chunks(if mode == 2 { 2 } else { 1 }) {
                let mut column = div().flex().flex_col().flex_none().gap_2();
                for &tile in group {
                    let i = count;
                    let t = tile.clone();
                    count += 1;
                    column = column.child(
                        div()
                            .id(("tv-preview", i))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_none()
                            .w(px(width))
                            .cursor_pointer()
                            .hover(|d| d.opacity(0.82))
                            .child(
                                div()
                                    .flex()
                                    .relative()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(14.))
                                    .w_full()
                                    .h(px(height))
                                    .bg(tint(19))
                                    .child(self.logo(tile, width * 0.66, height * 0.67, cx))
                                    .child(
                                        div()
                                            .absolute()
                                            .right_1()
                                            .bottom_1()
                                            .rounded_full()
                                            .px_2()
                                            .py_1()
                                            .bg(rgba((NAVY << 8) | 215))
                                            .text_color(rgb(SILVER))
                                            .text_xs()
                                            .child(tile.subtitle.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tile.title.clone()),
                            )
                            .on_click(cx.listener(move |ui, _, _, cx| {
                                ui.activate(t.clone(), cx);
                                ui.changed(cx);
                            })),
                    );
                }
                row = row.child(column);
            }
            if count == 0 {
                row = row.child(
                    div()
                        .w_full()
                        .h(px(height))
                        .rounded(px(14.))
                        .bg(tint(13))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .text_color(tint(200))
                        .child(if !group.loaded || dir.checking() {
                            "Checking broadcasts…"
                        } else {
                            "Open the guide for more channels"
                        }),
                );
            }
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .min_w_0()
                    .h(px(pitch))
                    .child(heading)
                    .child(row),
            );
        }
        if start {
            let owner = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |ui, cx| ui.changed(cx));
            });
        }
        page.child(list)
    }
}

impl Bluefin {
    fn channel_options(&self, draft: u8, ink: u32, cx: &mut Context<Self>) -> gpui::Div {
        let tint = |a: u32| rgba((ink << 8) | a);
        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .child(
                self.button("cancel-checks", "Cancel", ink)
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.guide.edit_checks = None;
                        cx.notify();
                    })),
            )
            .child(
                self.button("apply-checks", "Apply", ink)
                    .bg(rgb(SILVER))
                    .text_color(rgb(NAVY))
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        #[cfg(target_family = "wasm")]
                        if let Err(e) = host::save_checks(draft) {
                            ui.error = e;
                            cx.notify();
                            return;
                        }
                        ui.error.clear();
                        ui.extra_checks = draft;
                        ui.guide.edit_checks = None;
                        ui.guide.directory = Default::default();
                        ui.scroll = ScrollHandle::new();
                        ui.changed(cx);
                    })),
            );
        let mut content=div().id("channel-options").flex().flex_col().flex_1().min_h_0()
            .overflow_y_scroll().track_scroll(&self.scroll).gap_3().pb(px(100.))
            .child(div().text_2xl().font_weight(FontWeight::BOLD).child("Channel options"))
            .child("These checks contact more broadcasters. They can see your IP address and browser information. Checks use data, even before you press Play.")
            .child(div().text_sm().text_color(tint(200)).child(if cfg!(target_family="wasm") {
                "Applies to this profile. All options start off. Turn them off and apply to remove extra feeds."
            } else {"Applies for this session. All options start off."}));
        if !self.error.is_empty() {
            content = content.child(self.error.clone());
        }
        for (bit, title, description) in [
            (
                1u8,
                "HTTP listings",
                "Try the same host and path over HTTPS only. Some sites serve different content or have no secure stream.",
            ),
            (
                2,
                "Referring site requested",
                "Check whether the broadcaster accepts a direct request without the listed referring site. Your viewing may be refused.",
            ),
            (
                4,
                "Specific player requested",
                "Try your regular player without impersonating the listed app. Playback or captions may be limited.",
            ),
        ] {
            let on = draft & bit != 0;
            content = content.child(
                div()
                    .id(("extra-check", bit as usize))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded(px(18.))
                    .bg(tint(18))
                    .cursor_pointer()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .rounded_full()
                                    .px_3()
                                    .py_1()
                                    .bg(tint(28))
                                    .when(on, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                                    .child(if on { "On" } else { "Off" }),
                            ),
                    )
                    .child(div().text_sm().text_color(tint(220)).child(description))
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        ui.guide.edit_checks = Some(draft ^ bit);
                        cx.notify();
                    })),
            );
        }
        content=content.child(div().text_sm().child("A feed must pass every relevant check. Removed, restricted, unverified, private and credentialed feeds stay hidden. These options cannot change licensing, regional access, unsupported formats or browser security rules."));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .px_2()
            .child(controls)
            .child(content)
    }
}
