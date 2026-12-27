//! Library navigation, artwork and track rows. Listeners capture a target,
//! never an account credential or a potentially superseded playback grant.
use super::music_library::Page;
use super::*;

fn glyph(path: &str, filled: bool) -> gpui::Svg {
    let fill = if filled { "black" } else { "none" };
    gpui::svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="{fill}" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="{path}"/></svg>"#).as_bytes())
}
const HEART: &str = "M12 21 3.8 12.5A5.8 5.8 0 0 1 12 4.4a5.8 5.8 0 0 1 8.2 8.1Z";
fn icon(lane: Lane) -> gpui::Svg {
    glyph(
        match lane {
            Lane::Recent => "M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l4 2",
            Lane::Albums => "M3 7h18v14H3ZM5 3h14M15 14a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
            Lane::Artists => "M17 8a5 5 0 1 1-10 0 5 5 0 0 1 10 0M3 21c1-9 17-9 18 0Z",
            Lane::Songs => return nav_icon(Shelf::Music),
            Lane::Playlists => {
                "M3 5h10M3 10h10M3 15h6M17 18V4l5 2M17 18a3 2.5 0 1 1-6 0 3 2.5 0 1 1 6 0"
            }
            Lane::Favorites => HEART,
        },
        false,
    )
}

impl Bluefin {
    pub(crate) fn music_columns(&self, stage: cinema::Stage) -> usize {
        if self.shelf != Shelf::Music || !self.my_library() || !self.music_lane.collection() {
            return 1;
        }
        ((music_width(stage) + 14.) / 167.).floor().clamp(2., 8.) as usize
    }
    pub(crate) fn music_home(&mut self, cx: &mut Context<Self>) {
        self.music_destination(Page::Library, Lane::Songs, cx);
    }

    pub(crate) fn switch_music(&mut self, lane: Option<Lane>, cx: &mut Context<Self>) {
        self.music_destination(
            if lane.is_some() {
                Page::Collection
            } else {
                Page::Discover
            },
            lane.unwrap_or(Lane::Songs),
            cx,
        );
    }

    pub(crate) fn select_music_section(&mut self, section: MusicSection, cx: &mut Context<Self>) {
        if section == MusicSection::Radio {
            self.browse(Shelf::Radio);
        } else {
            if self.shelf != Shelf::Music { self.browse(Shelf::Music); }
            let (page, lane) = match section {
                MusicSection::Home => (Page::Collection, Lane::Recent),
                MusicSection::New => (Page::Discover, Lane::Songs),
                MusicSection::Search => (Page::Collection, Lane::Songs),
                _ => (Page::Library, Lane::Songs),
            };
            self.music_destination(page, lane, cx);
        }
        self.music_section = section;
        self.apple_music.catalog = false;
        self.changed(cx);
    }

    fn music_destination(&mut self, page: Page, lane: Lane, cx: &mut Context<Self>) {
        self.music_page = page;
        self.apple_music.catalog = false;
        self.music_section = if page == Page::Discover { MusicSection::New } else { MusicSection::Library };
        self.music_lane = lane;
        self.all_titles = page != Page::Discover;
        self.category.clear();
        self.source.clear();
        self.query.clear();
        self.text_selection = 0..0;
        self.marked = None;
        self.searching = false;
        self.in_menu = false;
        self.shuffle.focus = None;
        self.selected = 0;
        self.sort = Sort::Featured;
        self.reset_scroll();
        self.changed(cx);
    }

    fn transfer_music(&mut self, cx: &mut Context<Self>) {
        self.music_destination(Page::Transfer, Lane::Songs, cx);
    }

    pub(crate) fn music_library_controls(
        &self,
        stage: cinema::Stage,
        ink: u32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let width = music_width(stage);
        let link =
            |id: &'static str, symbol: gpui::Svg, title: &'static str, hint: &'static str| {
                div()
                    .id(id)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .min_h(px(if hint.is_empty() { 49. } else { 66. }))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba((PERIWINKLE << 8) | 24)))
                    .child(symbol.size(px(24.)).flex_none().text_color(rgb(PERIWINKLE)))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(rgba((ink << 8) | 32))
                            .py_2()
                            .min_h(px(if hint.is_empty() { 49. } else { 66. }))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(div().text_size(px(18.)).child(title))
                                    .when(!hint.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .text_sm()
                                                .text_color(rgba((ink << 8) | 186))
                                                .child(hint),
                                        )
                                    }),
                            )
                            .child(
                                glyph("M9 5l7 7-7 7", false)
                                    .flex_none()
                                    .size(px(16.))
                                    .text_color(rgba((ink << 8) | 138)),
                            ),
                    )
            };
        let mut navigation = div().flex().gap_1().w_full();
        for (id, section, title) in [
            ("music-tab-home", MusicSection::Home, "Home"),
            ("music-tab-new", MusicSection::New, "New"),
            ("music-tab-radio", MusicSection::Radio, "Radio"),
            ("music-tab-library", MusicSection::Library, "Library"),
            ("music-tab-search", MusicSection::Search, "Search"),
        ] {
            navigation = navigation.child(self.button(id, title, ink).flex_1().min_w_0().px_1().text_size(px(13.))
                .when(self.music_section == section, |d| d.bg(rgba((PERIWINKLE << 8) | 60)))
                .on_click(cx.listener(move |this, _, _, cx| this.select_music_section(section, cx))));
        }
        let tools = div().flex().gap_2()
            .child(self.button("music-sources", "Sources", ink).flex_1().min_w_0().px_2()
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.shelf != Shelf::Music { this.browse(Shelf::Music); }
                    this.transfer_music(cx);
                })))
            .child(self.button("music-find-apple", "Find Apple Music", ink).flex_1().min_w_0().px_2().text_size(px(13.))
                .on_click(cx.listener(|this, _, _, cx| {
                    #[cfg(target_family = "wasm")]
                    { this.find_apple_music(cx); this.music_section = MusicSection::Search; }
                    #[cfg(not(target_family = "wasm"))]
                    { let _ = this; cx.open_url("https://music.apple.com/"); }
                })));
        let mut panel = div().flex().flex_col().flex_none().gap_2().child(navigation).child(tools);
        if self.shelf == Shelf::Music && self.music_page != Page::Library {
            panel = panel.child(
                div().flex().child(
                    self.button("music-library", "‹ Library", ink)
                        .on_click(cx.listener(|this, _, _, cx| this.music_home(cx))),
                ),
            );
        }
        if self.shelf == Shelf::Music && self.music_page == Page::Library && !self.searching && self.query.is_empty() {
            let mut links = div().flex().flex_col();
            let lanes = [
                ("music-playlists", Lane::Playlists),
                ("music-artists", Lane::Artists),
                ("music-albums", Lane::Albums),
                ("music-songs", Lane::Songs),
                ("music-favorites", Lane::Favorites),
                ("music-recent", Lane::Recent),
            ];
            for group in lanes.chunks(if width >= 700. { 3 } else { 1 }) {
                let mut row = div().flex().gap_4();
                for &(id, lane) in group {
                    row = row.child(div().flex_1().min_w_0().child(
                        link(id, icon(lane), lane.name(), "").on_click(
                            cx.listener(move |this, _, _, cx| this.switch_music(Some(lane), cx)),
                        ),
                    ));
                }
                links = links.child(row);
            }
            panel = panel.child(links);
        } else if self.shelf == Shelf::Music && self.music_page == Page::Transfer {
            let mut sources = div().flex().flex_col().gap_1();
            #[cfg(target_family = "wasm")]
            {
                sources = sources.child(
                    link(
                        "music-spotify",
                        nav_icon(Shelf::Music),
                        "Spotify",
                        "Your playlists and Liked Songs",
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_music_services(music_services::Source::Spotify, cx)
                    })),
                );
            }
            sources = sources
                .child(
                    link(
                        "music-assistant-open",
                        glyph("M3 9v6M7 5v14M11 2v20M15 7v10M19 5v14M23 10v4", false),
                        "Music Assistant",
                        "Connect your server for Apple Music, TIDAL, Deezer and more",
                    )
                    .on_click(cx.listener(|this, _, w, cx| this.open_music_assistant(w, cx))),
                )
                .child(
                    link(
                        "music-file",
                        glyph("M5 2h9l5 5v15H5ZM14 2v6h5M9 13h6M9 17h6", false),
                        "Playlist file",
                        "Choose a saved playlist or library export",
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_music_services(music_services::Source::File, cx)
                    })),
                );
            panel = panel.child(sources);
        }
        if self.shelf == Shelf::Music && self.music_section == MusicSection::Search {
            let mut categories = div().flex().gap_1();
            for (id, lane) in [("music-search-songs",Lane::Songs), ("music-search-albums",Lane::Albums),
                ("music-search-artists",Lane::Artists), ("music-search-playlists",Lane::Playlists)] {
                categories = categories.child(self.button(id,lane.name(),ink).flex_1().min_w_0().px_1().text_size(px(13.))
                    .when(self.music_lane == lane,|d|d.bg(rgba((PERIWINKLE << 8)|40)))
                    .on_click(cx.listener(move |this,_,_,cx| {
                        let query = this.query.clone();
                        let catalog = this.apple_music.catalog;
                        this.switch_music(Some(lane),cx);
                        this.query = query;
                        this.apple_music.catalog = catalog;
                        this.music_section = MusicSection::Search;
                        this.changed(cx);
                    })));
            }
            panel = panel.child(categories);
        }
        if self.music_section == MusicSection::Home && self.shelf == Shelf::Music {
            panel = panel.child(div().text_sm().child("Recently played in your library"));
        }
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if !self.music_import.choices.is_empty() {
            let mut choices = div()
                .id("music-import-options")
                .flex()
                .flex_col()
                .max_h(px(240.))
                .overflow_y_scroll();
            for (i, (name, _)) in self.music_import.choices.iter().enumerate() {
                choices = choices.child(
                    div()
                        .id(("music-import-choice", i))
                        .cursor_pointer()
                        .flex_none()
                        .py_3()
                        .truncate()
                        .child(name.clone())
                        .hover(|d| d.bg(rgba((ink << 8) | 20)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.poll_music_import();
                            if i < this.music_import.choices.len() {
                                let (_, raw) = this.music_import.choices.swap_remove(i);
                                this.music_import.choices.clear();
                                this.import_music_playlist(raw, cx);
                            }
                        })),
                );
            }
            panel = panel.child(choices).child(
                self.button("music-dismiss-choices", "Cancel import", ink)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.music_import = Default::default();
                        this.changed(cx);
                    })),
            );
        }
        #[cfg(target_family = "wasm")]
        let panel = if self.music_page == Page::Transfer { panel.child(self.apple_music_controls(ink,cx)) } else { panel };
        panel
            .when(!self.music_import.notice.is_empty(), |d| {
                d.child(div().text_sm().child(self.music_import.notice.clone()))
            })
            .when(
                self.music_import
                    .preview
                    .as_ref()
                    .is_some_and(|p| !p.ids.is_empty()),
                |d| {
                    d.child(
                        self.button(
                            "music-import-confirm",
                            if cfg!(feature = "static-site") {
                                "Save in this browser"
                            } else {
                                "Create private playlist"
                            },
                            ink,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.confirm_music_playlist(cx))),
                    )
                },
            )
            .when(self.music_import.preview.is_some(), |d| {
                d.child(
                    self.button("music-import-cancel", "Cancel import", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.music_import = Default::default();
                            this.changed(cx);
                        })),
                )
            })
    }
    pub(crate) fn music_rows(
        &self,
        tracks: &[&Tile],
        stage: cinema::Stage,
        ink: u32,
        cx: &Context<Self>,
    ) -> Vec<gpui::Div> {
        let columns = self.music_columns(stage);
        let width = music_width(stage);
        let side = if columns == 1 {
            54.
        } else {
            ((width - 14. * (columns - 1) as f32) / columns as f32)
                .floor()
                .max(60.)
        };
        let viewport = self.rails.viewport(&self.scroll, stage.width, stage.height);
        let mut rows = Vec::with_capacity(tracks.len().div_ceil(columns));
        for (line, items) in tracks.chunks(columns).enumerate() {
            if self.selected / columns != line
                && let Some(view) = viewport
                && let Some(b) = self.scroll.bounds_for_item(line + 1)
                && view.distant(b, false)
            {
                rows.push(div().flex_none().h(b.size.height));
                continue;
            }
            let mut strip = div().flex().flex_none().gap(px(14.));
            for (offset, &item) in items.iter().enumerate() {
                let index = line * columns + offset;
                let selected = index == self.selected
                    && !self.in_menu
                    && !self.searching
                    && self.shuffle.focus.is_none()
                    && self.television;
                let circle = item.category == "MusicArtist";
                let target = surface::Target::from(item);
                let action = target.clone();
                let scope = item.plan["musicScope"].as_str().map(str::to_owned);
                let play_scope = scope.clone();
                let radius = if circle {
                    side / 2.
                } else if columns == 1 {
                    9.
                } else {
                    15.
                };
                let mut cover = div()
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(side))
                    .rounded(px(radius))
                    .overflow_hidden()
                    .bg(rgba((PERIWINKLE << 8) | 33));
                cover = if let Some(art) = self.artwork(item) {
                    cover.child(cinema::fitted(art, side, side, radius))
                } else {
                    cover.child(
                        icon(if circle {
                            Lane::Artists
                        } else if item.category == "Playlist" {
                            Lane::Playlists
                        } else {
                            Lane::Songs
                        })
                        .size(px(side * 0.38))
                        .text_color(rgb(PERIWINKLE)),
                    )
                };
                let secondary = item.plan["artist"]
                    .as_str()
                    .filter(|a| !a.trim().is_empty())
                    .unwrap_or(&item.subtitle);
                let mut text = div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap_1()
                    .when(columns == 1, |d| d.flex_1())
                    .when(columns > 1, |d| d.w_full())
                    .when(circle, |d| d.items_center())
                    .child(
                        div()
                            .truncate()
                            .max_w_full()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(item.title.clone()),
                    );
                if !secondary.is_empty()
                    && !matches!(
                        secondary,
                        "Album" | "Artist" | "Playlist" | "Audio" | "Song"
                    )
                {
                    text = text.child(
                        div()
                            .truncate()
                            .max_w_full()
                            .text_sm()
                            .text_color(rgba((ink << 8) | 180))
                            .child(secondary.to_owned()),
                    );
                }
                let mut card = div()
                    .id(("music-item", index))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .gap_2()
                    .rounded(px(12.))
                    .when(columns > 1, |d| d.flex_col().pb_2())
                    .when(columns == 1, |d| d.items_center().py_1().gap_3())
                    .when(selected, |d| d.bg(rgba((PERIWINKLE << 8) | 76)))
                    .hover(|d| d.bg(rgba((ink << 8) | 16)))
                    .child(cover)
                    .child(text)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if !this.results().get(index).is_some_and(|t| {
                            action.matches(t)
                                && t.plan["musicScope"].as_str() == play_scope.as_deref()
                        }) {
                            return;
                        }
                        w.focus(&this.focus, cx);
                        this.selected = index;
                        this.select_target(&action, false, cx);
                        this.changed(cx);
                    }));
                if shuffle::song(item) && item.source != crate::apple_music::SOURCE {
                    let on = progress::is_favorite(item);
                    card = card.child(
                        div()
                            .id(("music-favorite", index))
                            .flex_none()
                            .size(px(46.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|d| d.bg(rgba((PERIWINKLE << 8) | 50)))
                            .child(glyph(HEART, on).size(px(23.)).text_color(rgb(if on {
                                PERIWINKLE
                            } else {
                                ink
                            })))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                let result = this
                                    .results()
                                    .into_iter()
                                    .find(|t| {
                                        target.matches(t)
                                            && t.plan["musicScope"].as_str() == scope.as_deref()
                                    })
                                    .cloned()
                                    .map(|song| this.toggle_song_favorite(&song));
                                if let Some(value) = result {
                                    this.music_import.notice = if value.is_err() {
                                        "Unable to save favorite. Check your library connection."
                                            .into()
                                    } else {
                                        String::new()
                                    };
                                    this.selected =
                                        this.selected.min(this.results().len().saturating_sub(1));
                                    this.changed(cx);
                                }
                            })),
                    );
                }
                strip = strip.child(card);
            }
            for _ in items.len()..columns {
                strip = strip.child(div().flex_1().min_w_0());
            }
            rows.push(strip);
        }
        rows
    }
}
fn music_width(stage: cinema::Stage) -> f32 {
    // Stage already excludes the rail margins and the outer page padding.
    stage.width
}
