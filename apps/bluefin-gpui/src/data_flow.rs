//! Reconcile sources when a user command or a completed job changes the model.
//! Scroll, hover, momentum and player frames reuse the last committed data.
use super::{Bluefin, Context, Shelf, Sort, Tile, catalog, editions, host, instance, plex_source};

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
    pub(crate) fn my_library(&self) -> bool {
        self.shelf.has_library() && self.all_titles && self.parent.is_none()
    }

    pub(super) fn library_member(&self, t: &Tile) -> bool {
        self.shelf.accepts_title(t)
            && t.parent.is_none()
            && match t.source.as_str() {
                instance::LIBRARY
                | instance::DEVICE
                | super::attached::SOURCE
                | plex_source::SOURCE
                | "browser-files" => true,
                super::podcasts::SOURCE => self.preferences.podcast_follows.contains(&t.id),
                _ => false,
            }
    }

    // Filter selectors and displayed rows use the same ownership predicate.
    pub(crate) fn filter_choices(&self) -> impl Iterator<Item = &Tile> {
        self.items
            .iter()
            .chain(&self.podcasts.rows)
            .chain(&self.requests.rows)
            .chain(&self.library.rows)
            .chain(&self.attached.rows)
            .chain(&self.on_device.rows)
            .chain(&self.plex.rows)
            .filter(|t| t.shelf != Shelf::Live || self.guide.directory.ready(t))
            .filter(|t| !self.my_library() || self.library_member(t))
    }

    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        self.data_pending = true;
        cx.notify();
    }

    pub(super) fn synchronize(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.data_pending) {
            return;
        }
        self.rails.invalidate();
        #[cfg(test)]
        {
            self.data_passes += 1;
        }
        let term = self.library_term();
        self.attached
            .update(self.shelf, &term, self.parent.as_ref(), cx);
        self.previews.update(cx);
        self.youtube_tick(cx);
        self.podcasts_tick(cx);
        self.public_search_tick(cx);
        self.sports_tick(cx);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        self.files_tick(cx);
        self.settings_tick(cx);
        self.request_tick(cx);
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
        for (source, library) in [
            (instance::LIBRARY, &mut self.library),
            (instance::DEVICE, &mut self.on_device),
        ] {
            if self.parent.as_ref().is_none_or(|t| t.source == source)
                && library.update(self.shelf, &term, self.parent.as_ref())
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
            .on_device
            .rows
            .iter()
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
                self.guide
                    .directory
                    .rows
                    .iter()
                    .filter(|_| self.shelf == Shelf::Live || self.search_live()),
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
        self.refine_results(&mut rows);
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
