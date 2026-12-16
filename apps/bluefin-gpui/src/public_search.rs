//! Opt-in catalog search. Only the labelled action can start a keyword request.
//! Editing, browsing, changing country or disabling a provider drops its jobs.
use super::{
    Action, Availability, Bluefin, Context, Shelf, Tile, editions, host, instance, podcasts,
};
use bluefin_catalog::{CountryCode, free_libraries as free};
use serde_json::Value;
use std::{mem, sync::Arc};

mod apple;
mod audio;

// The shared library request accepts up to 120 UTF-8 bytes. Never truncate
// the query or send a different term to one of the participating providers.
const MAX_TERM_BYTES: usize = 120;
// Both book formats share a temporary cache with the ordinary shelf's budget.
const MAX_ARCHIVE_PER_FORMAT: usize = 60;

#[derive(PartialEq, Eq)]
struct Search {
    origin: Shelf,
    scope: Shelf,
    query: String,
    country: String,
    books: bool,
    podcasts: bool,
    archive: bool,
}

impl Search {
    fn new(origin: Shelf, scope: Shelf, query: &str, p: &Availability) -> Option<Self> {
        let query = query.trim();
        if !matches!(
            origin,
            Shelf::Search | Shelf::Books | Shelf::Audiobooks | Shelf::Podcasts
        ) || (origin != Shelf::Search && origin != scope)
            || query.is_empty()
            || query.len() > MAX_TERM_BYTES
            || query.chars().any(char::is_control)
        {
            return None;
        }
        let print_or_audio = matches!(scope, Shelf::Books | Shelf::Audiobooks | Shelf::Search);
        let books = print_or_audio && p.source_enabled(apple::BOOKS);
        let archive = print_or_audio && p.source_enabled(editions::ARCHIVE);
        let podcasts =
            matches!(scope, Shelf::Podcasts | Shelf::Search) && p.source_enabled(podcasts::SOURCE);
        (books || archive || podcasts).then(|| Self {
            origin,
            scope,
            query: query.into(),
            country: p.country.clone(),
            books,
            podcasts,
            archive,
        })
    }

    fn label(&self) -> &'static str {
        match (self.books, self.podcasts, self.archive) {
            (true, true, true) => "Search Apple Books, Apple Podcasts & Internet Archive",
            (true, true, false) => "Search Apple Books & Apple Podcasts",
            (true, false, true) => "Search Apple Books & Internet Archive",
            (false, true, true) => "Search Apple Podcasts & Internet Archive",
            (true, false, false) => "Search Apple Books",
            (false, true, false) => "Search Apple Podcasts",
            _ => "Search Internet Archive",
        }
    }

    fn storefront(&self) -> String {
        // The default storefront is for links and metadata only. It never
        // changes the user's eligibility for country-restricted works.
        CountryCode::parse(&self.country).map_or_else(|_| "US".into(), |c| c.to_string())
    }

    fn pages(&self) -> Vec<Page> {
        let mut pages = Vec::new();
        for shelf in [Shelf::Books, Shelf::Audiobooks] {
            if self.scope != Shelf::Search && self.scope != shelf {
                continue;
            }
            if self.books {
                pages.push(Page::Apple(shelf, 30));
            }
            if self.archive {
                pages.push(Page::Archive(shelf, None));
            }
        }
        if self.podcasts {
            pages.push(Page::Apple(Shelf::Podcasts, 30));
        }
        pages
    }
}

enum Page {
    Apple(Shelf, usize),
    Archive(Shelf, Option<String>),
}

impl Page {
    fn name(&self) -> &'static str {
        match self {
            Self::Archive(..) => "Internet Archive",
            Self::Apple(Shelf::Podcasts, _) => "Apple Podcasts",
            Self::Apple(..) => "Apple Books",
        }
    }

    fn start(&self, search: &Search, prefs: &Availability) -> Result<host::Pending, String> {
        match self {
            Self::Apple(shelf, limit) => {
                let url = apple::url(*shelf, &search.query, &search.storefront(), *limit)?;
                Ok(instance::run(podcasts::directory::search(url)))
            }
            Self::Archive(shelf, cursor) => {
                let mut input = editions::request(prefs, *shelf, "", cursor.as_deref())?;
                input["query"] = search.query.as_str().into();
                free::Request::parse(&input)?;
                host::edition(input)
            }
        }
    }

    fn decode(
        &self,
        search: &Search,
        prefs: &Availability,
        body: &Value,
    ) -> Result<(Vec<Tile>, Option<Page>), String> {
        match self {
            Self::Apple(shelf, limit) => {
                let (rows, next) = apple::page(*shelf, &search.storefront(), *limit, body)?;
                Ok((rows, next.map(|n| Self::Apple(*shelf, n))))
            }
            Self::Archive(shelf, cursor) => {
                let (rows, next) = editions::convert(prefs, *shelf, cursor.as_deref(), body)?;
                Ok((rows, next.map(|n| Self::Archive(*shelf, Some(n)))))
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Directory {
    pub rows: Vec<Tile>,
    pub status: String,
    search: Option<Search>,
    pending: Vec<(Page, host::Pending)>,
    next: Vec<Page>,
    failed: Vec<Page>,
    covers: editions::Page,
    audio: Option<audio::Chapters>,
}

impl Directory {
    #[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
    pub(super) fn podcast(&self, key: &str) -> Option<(&Tile, String)> {
        let search = self.search.as_ref().filter(|s| s.podcasts)?;
        let row = self.rows.iter().find(|row| {
            row.id == key
                && row.source == podcasts::SOURCE
                && row.shelf == Shelf::Podcasts
                && row.parent.is_none()
                && row.action == Action::Browse
        })?;
        Some((row, search.storefront()))
    }

    pub fn allows_preview(&self, url: &str) -> bool {
        self.rows
            .iter()
            .any(|row| row.preview.as_deref() == Some(url))
    }

    pub fn cover(&self, id: &str) -> Option<Arc<gpui::RenderImage>> {
        self.covers.images.get(id).cloned()
    }

    // Entering a show or a chapter list keeps the result set for Back.
    // A cancelled keyword request may only restart on another explicit action.
    pub(super) fn pause(&mut self) {
        self.next
            .extend(self.pending.drain(..).map(|(page, _)| page));
        self.covers.leave();
    }

    fn label(&self, search: &Search) -> Option<&'static str> {
        if self.search.as_ref() != Some(search) {
            Some(search.label())
        } else if !self.pending.is_empty() {
            None
        } else if !self.next.is_empty() {
            Some("More online results")
        } else if !self.failed.is_empty() {
            Some("Retry unavailable catalogs")
        } else {
            None
        }
    }

    fn start(&mut self, search: Search, prefs: &Availability) {
        let pages = if self.search.as_ref() != Some(&search) {
            *self = Self::default();
            search.pages()
        } else {
            let mut pages = mem::take(&mut self.next);
            pages.append(&mut self.failed);
            pages
        };
        for page in pages {
            match page.start(&search, prefs) {
                Ok(job) => self.pending.push((page, job)),
                Err(_) => self.failed.push(page),
            }
        }
        self.search = Some(search);
        self.status = "Searching online…".into();
    }

    fn accept(&mut self, page: Page, result: Result<Value, String>, prefs: &Availability) {
        let Some(search) = &self.search else { return };
        let Ok((rows, next)) = result.and_then(|body| page.decode(search, prefs, &body)) else {
            self.failed.push(page);
            return;
        };
        for tile in rows {
            if !prefs.permits(&tile)
                || self
                    .rows
                    .iter()
                    .any(|t| t.id == tile.id && t.source == tile.source)
            {
                continue;
            }
            if tile.source == editions::ARCHIVE {
                self.covers.queue_cover(&tile.id);
            }
            self.rows.push(tile);
        }
        if let Some(next) = next {
            let more = match &next {
                // Country, license and hidden-title filters can leave a full
                // provider page empty. Keep its cursor unless the cache is full.
                Page::Apple(..) => true,
                Page::Archive(shelf, _) => {
                    self.rows
                        .iter()
                        .filter(|t| t.shelf == *shelf && t.source == editions::ARCHIVE)
                        .count()
                        < MAX_ARCHIVE_PER_FORMAT
                }
            };
            if more {
                self.next.push(next);
            }
        }
    }

    fn reconcile(&mut self, current: Option<Search>, prefs: &Availability) {
        if self.search != current {
            *self = Self::default();
            return;
        }
        self.rows.retain(|t| t.parent.is_none() && prefs.permits(t));
        self.audio = None;
        for (page, job) in mem::take(&mut self.pending) {
            if let Some(result) = job.poll() {
                self.accept(page, result, prefs);
            } else {
                self.pending.push((page, job));
            }
        }
        self.status = if self.search.is_none() {
            String::new()
        } else if !self.pending.is_empty() {
            "Searching online…".into()
        } else if !self.failed.is_empty() {
            let mut names: Vec<_> = self.failed.iter().map(Page::name).collect();
            names.sort_unstable();
            names.dedup();
            format!("Couldn’t load results from {}.", names.join(", "))
        } else {
            match self.rows.len() {
                0 => "No online matches on this page.".into(),
                1 => "1 online result".into(),
                count => format!("{count} online results"),
            }
        };
    }
}

impl Bluefin {
    fn public_query(&self, prefs: &Availability) -> Option<Search> {
        if self.parent.is_some() || self.marked.is_some() {
            return None;
        }
        Search::new(self.shelf, self.public_search_shelf()?, &self.query, prefs)
    }

    pub(super) fn public_search_label(&self) -> Option<&'static str> {
        self.public_search
            .label(&self.public_query(&self.preferences)?)
    }

    pub(super) fn start_public_search(&mut self, cx: &mut Context<Self>) {
        let Some(search) = self.public_query(&self.preferences) else {
            return;
        };
        let Ok(prefs) = host::preferences() else {
            self.error = "Check your public library settings and try again.".into();
            self.changed(cx);
            return;
        };
        if self.public_query(&prefs).as_ref() != Some(&search) {
            self.reload();
            self.changed(cx);
            return;
        }
        if self.public_search.label(&search).is_none() {
            return;
        }
        if self.public_search.search.as_ref() != Some(&search) {
            self.selected = 0;
            self.category.clear();
            self.source.clear();
            self.reset_scroll();
        }
        self.error.clear();
        self.searching = false;
        self.public_search.start(search, &prefs);
        self.changed(cx);
    }

    pub(super) fn public_search_tick(&mut self, cx: &mut Context<Self>) {
        if let Some(parent) = self
            .parent
            .as_ref()
            .filter(|t| t.source == editions::ARCHIVE)
        {
            self.archive_audio_tick(parent.clone(), cx);
        } else {
            if self.public_search.search.is_some() || self.public_search.audio.is_some() {
                let search = self.public_query(&self.preferences);
                self.public_search.reconcile(search, &self.preferences);
            }
            if self.shelf == Shelf::Podcasts && self.public_search.search.is_some() {
                // Replace the bundled directory's empty-state hint with the
                // current online search status, even while results are loading.
                self.podcasts.status.clear();
            }
        }
        let directory = &mut self.public_search;
        for (_, job) in &mut directory.pending {
            job.notify_on_completion(cx);
        }
        directory.covers.poll_covers();
        directory.covers.notify_on_completion(cx);
    }

    pub(super) fn public_search_activate(
        &mut self,
        selected: &Tile,
        cx: &mut Context<Self>,
    ) -> bool {
        let listing = selected.source == apple::BOOKS
            || (!podcasts::BROWSE_DIRECTORY
                && selected.source == podcasts::SOURCE
                && selected.action == Action::Open);
        if !listing && selected.source != editions::ARCHIVE {
            // In-app shows go through the episode directory.
            return false;
        }
        self.close_detail();
        let current = self
            .results()
            .into_iter()
            .find(|row| {
                row.source == selected.source
                    && row.id == selected.id
                    && row.shelf == selected.shelf
            })
            .cloned();
        let Some((tile, prefs)) = current
            .zip(host::preferences().ok())
            .filter(|(row, p)| p.permits(row))
        else {
            self.error = "This title is unavailable. Search again.".into();
            return true;
        };
        match tile.action {
            Action::Open => {
                #[cfg(target_os = "tvos")]
                if !crate::television::publisher(&tile.source_url) {
                    self.error = "This publisher link is unavailable on TV.".into();
                }
                #[cfg(not(target_os = "tvos"))]
                cx.open_url(&tile.source_url);
            }
            Action::Read => self.open_reader(tile),
            _ if tile.source == editions::ARCHIVE && tile.shelf == Shelf::Audiobooks => {
                self.archive_audio_activate(tile, &prefs, cx);
            }
            _ => self.error = "This title is unavailable.".into(),
        }
        true
    }
}

#[cfg(test)]
mod tests;
