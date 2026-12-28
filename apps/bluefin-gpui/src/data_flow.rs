//! Reconcile sources when a user command or a completed job changes the model.
//! Scroll, hover, momentum and player frames reuse the last committed data.
use super::{Bluefin, MusicSection, music_library, Context, Shelf, Sort, Tile, catalog, editions, host, instance, plex_source};

#[derive(Default)]
pub(super) struct LoadClock {
    active: Option<(Shelf, &'static str, f64)>,
    pending: bool,
}

impl LoadClock {
    pub(super) fn elapsed(&self) -> f64 {
        self.active.map_or(0., |(_,_,at)| (super::motion::now() - at).max(0.) / 1000.)
    }
}

impl Shelf {
    pub(crate) fn has_library(self) -> bool {
        matches!(
            self,
            Self::Movies
                | Self::Collections
                | Self::Series
                | Self::Books
                | Self::Audiobooks
                | Self::Music
                | Self::Podcasts
        )
    }
}

impl Bluefin {
    // A loading indicator belongs only to the visible request. Background
    // work for other tabs and individual images never marks the page busy.
    fn page_load_label(&self) -> Option<&'static str> {
        if self.attached.starting() { return Some("Starting playback"); }
        if let Some(reader) = &self.reader {
            return reader.pending.is_some().then_some("Loading book");
        }
        if let Some(detail) = &self.detail {
            return (detail.source == super::requests::SOURCE && self.requests.loading_title())
                .then_some("Loading details");
        }
        if self.library.busy() || self.on_device.busy() || self.attached.loading_page()
            || self.plex.page_loading()
        {
            return Some(if self.parent.is_some() { "Loading titles" } else {
                match self.shelf {
                    Shelf::Home => "Loading your library",
                    Shelf::Guide | Shelf::Live => "Loading channels",
                    Shelf::Search => "Searching your library",
                    Shelf::Sports => "Checking broadcasts",
                    _ => "Loading titles",
                }
            });
        }
        if self.requests.busy() || self.public_search.page_loading() {
            return Some("Finding titles");
        }
        if self.requests.reading_topics() {
            return Some("Loading Explore");
        }
        match self.shelf {
            Shelf::Guide if self.guide.pending.is_some() || self.guide.directory.loading()
                || self.library.schedule.page_loading() || self.on_device.schedule.page_loading()
                || self.attached.schedule.page_loading() => Some("Loading guide"),
            Shelf::Live if self.guide.directory.loading() => Some("Loading channels"),
            Shelf::Sports if self.sports.page_loading() => Some("Loading sports"),
            Shelf::YouTube if self.youtube.page_loading() => Some("Loading videos"),
            Shelf::Podcasts if self.podcasts.page_loading() => Some("Loading episodes"),
            Shelf::Settings | Shelf::Sources if self.settings.page_loading() => Some("Connecting"),
            shelf if editions::index(shelf).is_some_and(|i| self.editions[i].loading()) => Some("Loading books"),
            _ => None,
        }
    }

    // Share the Home speed tick across all foreground pages. Do not
    // schedule display-rate animation frames or poll any source for stats.
    pub(super) fn track_loading(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.page_load_label() else {
            self.loading.active = None;
            return;
        };
        if self.loading.active.is_none_or(|(s, label, _)| s != self.shelf || label != text) {
            self.loading.active = Some((self.shelf, text, super::motion::now()));
        }
        if self.loading.pending { return; }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        self.library.sample_speed();
        self.loading.pending = true;
        let tick = cx.background_executor().timer(std::time::Duration::from_secs(1));
        cx.spawn(async move |this, cx| {
            tick.await;
            let _ = this.update(cx, |ui, cx| {
                ui.loading.pending = false;
                if ui.loading.active.is_some() { cx.notify(); }
            });
        }).detach();
    }

    pub(super) fn page_progress(&self, ink: u32, cx: &Context<Self>) -> Option<gpui::Div> {
        use gpui::{ParentElement, Styled, div, px, relative, rgb, rgba};
        let (_,text,_) = self.loading.active?;
        let elapsed = self.loading.elapsed();
        if elapsed < 0.4 && self.shelf != Shelf::Home { return None; }
        let (done, total, rate) = if self.library.busy() {
            self.library.load_progress()
        } else { (0, 0, -1.) };
        let mut label = if total > 0 {
            format!("Library · {done} of {total} sections")
        } else {
            format!("{text}…")
        };
        label.push_str(&format!(" · {}s", elapsed as u64));
        if rate >= 0. {
            label.push_str(&if rate >= 1e6 {
                format!(" · {:.1} MB/s", rate / 1e6)
            } else if rate >= 1000. {
                format!(" · {:.1} KB/s", rate / 1000.)
            } else {
                format!(" · {rate:.0} B/s")
            });
        }
        let bar = div().relative().w_full().h(px(4.)).rounded_full().bg(rgba((ink << 8) | 44));
        let fill = div().h_full().rounded_full().bg(rgb(if self.attached.starting() {
            ink
        } else {
            super::PERIWINKLE
        }));
        // A single page has no reliable response length. Never fabricate
        // percentages. With reduced motion the marker stays stationary.
        let bar = if total > 0 {
            bar.child(fill.w(relative(done as f32 / total as f32)))
        } else {
            let step = (elapsed as u64 % 6) as f32;
            let offset = if super::motion::reduced(cx) { 0.34 } else { (3. - (step-3.).abs()) * 0.22 };
            bar.child(fill.absolute().left(relative(offset)).w(relative(0.32)))
        };
        Some(div().flex().flex_col().flex_none().gap_1().w_full().text_sm().child(label).child(bar))
    }

    pub(crate) fn my_library(&self) -> bool {
        self.shelf.has_library() && self.all_titles && self.parent.is_none()
    }

    pub(super) fn library_member(&self, t: &Tile) -> bool {
        if self.shelf == Shelf::Music
            && matches!(self.music_lane, super::music_library::Lane::Favorites | super::music_library::Lane::Recent)
            && super::shuffle::song(t)
            && t.parent.is_none()
        {
            return true;
        }
        self.shelf.accepts_title(t)
            && t.parent.is_none()
            && match t.source.as_str() {
                instance::LIBRARY
                | instance::DEVICE
                | super::attached::SOURCE
                | plex_source::SOURCE
                | "browser-files"
                | "library-card"
                | super::apple_music::SOURCE => true,
                super::podcasts::SOURCE => self.preferences.podcast_follows.contains(&t.id),
                _ => false,
            }
    }

    // Filter selectors and displayed rows use the same ownership predicate.
    pub(crate) fn filter_choices(&self) -> impl Iterator<Item = &Tile> {
        let choices = self.items
            .iter()
            .chain(&self.podcasts.rows)
            .chain(&self.requests.rows)
            .chain(&self.library.rows)
            .chain(&self.attached.rows)
            .chain(&self.on_device.rows)
            .chain(&self.plex.rows);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let choices = choices.chain(&self.files.loans);
        choices
            .filter(|t| t.shelf != Shelf::Live || self.guide.directory.ready(t))
            .filter(|t| !self.my_library() || self.library_member(t))
    }

    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        self.data_pending = true;
        cx.notify();
    }

    fn music_term(&self, term: &str) -> String {
        if self.shelf != Shelf::Music || self.parent.is_some() {
            return term.to_owned();
        }
        if term.is_empty() && self.music_lane == music_library::Lane::Albums
            && matches!(self.music_page, music_library::Page::Library | music_library::Page::Discover) {
            return String::new();
        }
        if term.is_empty() && self.music_section == MusicSection::Home {
            return "music:Home|".into();
        }
        self.music_lane.term(term)
    }

    pub(super) fn synchronize(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.data_pending) {
            return;
        }
        self.poll_music_import();
        #[cfg(target_family = "wasm")]
        self.sync_apple_music(cx);
        self.rails.invalidate();
        #[cfg(test)]
        {
            self.data_passes += 1;
        }
        self.sports_tick(cx);
        let sports_at = self.sports_start();
        let term = self.library_term();
        let attached_term = self.music_term(&term);
        self.attached.update(
            self.shelf,
            &attached_term,
            self.parent.as_ref(),
            sports_at.map(|at| at.timestamp()),
            cx,
        );
        self.previews.update(cx);
        self.youtube_tick(cx);
        self.podcasts_tick(cx);
        self.public_search_tick(cx);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        self.files_tick(cx);
        self.settings_tick(cx);
        self.request_tick(cx);
        self.download_tick(cx);
        #[cfg(not(target_family = "wasm"))]
        if let Some(job) = &mut self.tuning {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                self.tuning = None;
                match reply {
                    Ok(tile)
                        if self.shelf == Shelf::Radio
                            && self.preferences.permits(&tile)
                            && self
                                .requests
                                .rows
                                .iter()
                                .any(|r| r.id == tile.id && r.plan == tile.plan) =>
                    {
                        match host::Player::new(&tile) {
                            Ok(player) => {
                                self.player = Some(instance::Player::Public(player));
                                self.restore_radio_volume();
                                self.playing = Some(tile);
                            }
                            Err(e) => self.error = e,
                        }
                    }
                    Err(e) => self.error = e,
                    _ => (),
                }
            }
        }
        let term = self.library_term();
        if self
            .parent
            .as_ref()
            .is_none_or(|p| p.source == plex_source::SOURCE)
            && self.plex.update(
                self.shelf,
                if self.finder.scope.facet().is_some() {
                    ""
                } else {
                    &term
                },
                self.parent.as_ref(),
            )
        {
            self.plex.notify_on_completion(cx);
        }
        let music_term = self.music_term(&term);
        for (source, library) in [
            (instance::LIBRARY, &mut self.library),
            (instance::DEVICE, &mut self.on_device),
        ] {
            if self.parent.as_ref().is_none_or(|t| t.source == source)
                && library.update(self.shelf, &music_term, self.parent.as_ref(), sports_at)
            {
                library.notify_on_completion(cx);
            }
        }
        if self.library.session.is_some() || self.on_device.session.is_some() {
            let selected = self
                .detail
                .as_ref()
                .or_else(|| self.feature(&self.results()))
                .filter(|t| super::surface::poster_title(t) || t.category == "Episode")
                .and_then(|t| {
                    uuid::Uuid::parse_str(&t.id)
                        .ok()
                        .map(|id| (t.source.clone(), id))
                });
            let id = |source: &str| {
                selected
                    .as_ref()
                    .filter(|(s, _)| s == source)
                    .map(|(_, id)| *id)
            };
            self.library.prepare_feature(id(instance::LIBRARY), cx);
            self.on_device.prepare_feature(id(instance::DEVICE), cx);
        }
        if let Some(i) = editions::index(self.shelf)
            && !self.my_library()
            && self.editions[i].poll(&self.preferences, self.shelf, &mut self.items)
        {
            self.editions[i].notify_on_completion(cx);
        }
        self.public_channels_tick(cx);
        self.guide_tick(cx);
        if self.shelf == Shelf::Guide && self.preferences.live && !self.guide.loaded {
            self.request_guide();
        }
        if let Some(result) = self.guide.pending.as_ref().and_then(host::Pending::poll) {
            self.guide.pending = None;
            match result.and_then(|value| catalog::guide_response(&value)) {
                // Each gap has its own unavailable label. A partial feed must
                // not shift the timeline while someone is selecting a channel.
                Ok((programs, _)) => {
                    self.guide.programs = programs;
                    self.guide.error.clear();
                }
                Err(e) => self.guide.error = e,
            }
        }
        if let Some(job) = &mut self.guide.pending {
            job.notify_on_completion(cx);
        }
        if let Some(reader) = &mut self.reader {
            reader.synchronize(&self.preferences, cx);
        }
    }

    pub(super) fn results(&self) -> Vec<&Tile> {
        if self.in_franchise() {
            return self
                .requests
                .rows
                .iter()
                .filter(|t| t.shelf != Shelf::Collections)
                .collect();
        }
        let local = self
            .apple_music
            .rows
            .iter()
            .filter(|t| {
                self.shelf == Shelf::Music
                    && catalog::matches(t, self.shelf, &self.query)
                    && t.parent.as_ref() == self.parent.as_ref()
                        .filter(|p| p.source == super::apple_music::SOURCE)
                        .map(|p| &p.id)
            })
            .chain(&self.on_device.rows)
            .chain(&self.attached.rows)
            .chain(&self.library.rows)
            .chain(&self.plex.rows)
            .chain(&self.youtube.rows)
            .chain(&self.podcasts.rows)
            .chain(self.public_search.rows.iter().filter(|row| {
                self.parent
                    .as_ref()
                    .is_none_or(|p| p.source == editions::ARCHIVE)
                    && row.parent.as_ref() == self.parent.as_ref().map(|p| &p.id)
            }))
            .chain(
                (self.shelf == Shelf::Live || self.search_live())
                    .then_some(&self.guide.directory.rows)
                    .into_iter()
                    .flatten(),
            )
            .filter(|t| {
                (self.category.is_empty() || self.category == t.category)
                    && (self.source.is_empty() || self.source == t.source)
                    && self.parent.as_ref().is_none_or(|p| p.source == t.source)
            });
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let local = self
            .files
            .rows
            .iter()
            .chain(self.files.loans.iter().filter(|_| self.shelf != Shelf::Home))
            .filter(|t| {
                self.parent.is_none()
                    && catalog::matches(t, self.shelf, &self.query)
                    && (self.category.is_empty() || self.category == t.category)
                    && (self.source.is_empty() || self.source == t.source)
            })
            .chain(local);
        let public = catalog::results(
            &self.items,
            self.shelf,
            &self.query,
            &self.category,
            &self.source,
            self.parent
                .as_ref()
                .map(|t| (t.source.as_str(), t.id.as_str())),
            Sort::Featured,
        )
        .into_iter()
        .chain(
            self.home
                .discoveries
                .iter()
                .filter(|t| self.home_root() && super::home::Home::allowed(t, &self.preferences)),
        )
        .chain(self.home.opened.iter().filter(|t| {
            self.home_root()
                && t.parent.is_none()
                && self.preferences.permits(t)
                && super::progress::checkpoint(t).is_some()
        }));
        let mut rows: Vec<_> = local
            .chain(public)
            .chain(self.requests.rows.iter().filter(|t| {
                (self.source.is_empty() || self.source == t.source)
                    && (self.category.is_empty() || self.category == t.category)
                    && self.shelf.accepts_title(t)
            }))
            .filter(|t| t.shelf != Shelf::Live || self.guide.directory.ready(t))
            .filter(|t| !self.my_library() || self.library_member(t))
            // Cover cached search hits and resumed books as well as new pages.
            .filter(|t| {
                self.my_library()
                    || self.parent.is_some()
                    || !self.query.trim().is_empty()
                    || (editions::recommendable(t)
                        && editions::index(self.shelf).is_none_or(|i| {
                            self.editions[i].topic.is_empty() || t.source == editions::ARCHIVE
                        }))
            })
            // A late provider response can still hold the previous tab's rows.
            // Filter the merged result before it feeds features, rails or lists.
            .filter(|t| {
                !self.shelf.cinema()
                    || if self.parent.is_some() {
                        t.shelf == self.shelf
                    } else {
                        self.shelf.accepts_title(t)
                    }
            })
            .collect();
        // A playlist is an ordered sequence. Its repeated songs are intentional.
        if self.shelf == Shelf::Music && self.parent.as_ref().is_some_and(|p| p.category == "Playlist") {
            return rows;
        }
        self.refine_results(&mut rows);
        if self.shelf == Shelf::Music && self.my_library() {
            self.filter_music_lane(&mut rows);
            super::music_library::unify(&mut rows);
            if self.music_lane == super::music_library::Lane::Recent {
                return rows;
            }
        }
        if self.home_root() {
            self.arrange_home(&mut rows);
        }
        // Sorting the show index must not rearrange the episode sequence.
        if self.parent.as_ref().is_some_and(super::series::direct) {
            return rows;
        }
        match self.sort {
            Sort::Featured => (),
            Sort::Title => rows.sort_by_cached_key(|t| t.title.to_lowercase()),
            Sort::Creator => {
                rows.sort_by_cached_key(|t| (t.subtitle.to_lowercase(), t.title.to_lowercase()))
            }
        }
        rows
    }
}
