//! Reconcile sources when a user command or a completed job changes the model.
//! Scroll, hover, momentum and player frames reuse the last committed data.
use super::{Bluefin, Context, Shelf, Sort, Tile, catalog, editions, host, instance, plex_source};

impl Bluefin {
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        self.data_pending = true;
        cx.notify();
    }

    pub(super) fn synchronize(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.data_pending) {
            return;
        }
        #[cfg(test)]
        {
            self.data_passes += 1;
        }
        self.attached
            .update(self.shelf, &self.query, self.parent.as_ref(), cx);
        self.previews.update(cx);
        self.youtube_tick(cx);
        self.podcasts_tick(cx);
        self.sports_tick(cx);
        self.settings_tick(cx);
        self.request_tick(cx);
        if self
            .parent
            .as_ref()
            .is_none_or(|p| p.source == plex_source::SOURCE)
            && self
                .plex
                .update(self.shelf, &self.query, self.parent.as_ref())
        {
            self.plex.notify_on_completion(cx);
        }
        for (source, library) in [
            (instance::LIBRARY, &mut self.library),
            (instance::DEVICE, &mut self.on_device),
        ] {
            if self.parent.as_ref().is_none_or(|t| t.source == source)
                && library.update(self.shelf, &self.query, self.parent.as_ref())
            {
                library.notify_on_completion(cx);
            }
        }
        if let Some(i) = editions::index(self.shelf)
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
                Ok((programs, unavailable)) => {
                    self.guide.programs = programs;
                    if unavailable {
                        self.guide.error =
                            "Some broadcaster schedules are temporarily unavailable.".into();
                    }
                }
                Err(e) => self.guide.error = e,
            }
        }
        if let Some(job) = &mut self.guide.pending {
            job.notify_on_completion(cx);
        }
        if let Some(reader) = &mut self.reader {
            if let Some(result) = reader.pending.as_ref().and_then(host::Pending::poll) {
                reader.pending = None;
                let result = result.and_then(|response| {
                    let input = host::preferences()?.book_request(&reader.tile)?;
                    bluefin_catalog::free_books::complete_response(&input, &response)
                        .map_err(str::to_owned)
                });
                match result {
                    Ok(value) => {
                        reader.pages = catalog::book_pages(value["text"].as_str().unwrap_or(""));
                    }
                    Err(e) => self.error = e,
                }
            }
            if let Some(job) = &mut reader.pending {
                job.notify_on_completion(cx);
            }
        }
    }

    pub(super) fn results(&self) -> Vec<&Tile> {
        let local = self
            .on_device
            .rows
            .iter()
            .chain(&self.attached.rows)
            .chain(&self.library.rows)
            .chain(&self.plex.rows)
            .chain(&self.youtube.rows)
            .chain(&self.podcasts.rows)
            .chain(
                self.guide
                    .directory
                    .rows
                    .iter()
                    .filter(|_| self.shelf == Shelf::Live),
            )
            .filter(|t| {
                (self.category.is_empty() || self.category == t.category)
                    && (self.source.is_empty() || self.source == t.source)
                    && self.parent.as_ref().is_none_or(|p| p.source == t.source)
            });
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
        .into_iter();
        let mut rows: Vec<_> = local
            .chain(public)
            .chain(self.requests.rows.iter().filter(|t| {
                self.source.is_empty() && (self.category.is_empty() || self.category == t.category)
            }))
            .filter(|t| self.creator.is_empty() || t.subtitle == self.creator)
            .filter(|t| {
                self.parent.is_some()
                    || editions::index(self.shelf).is_none_or(|i| {
                        self.editions[i].topic.is_empty() || t.source == "internet-archive"
                    })
            })
            .collect();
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
