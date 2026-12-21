//! Local subscriptions and playback from reviewed publisher feeds.
use super::{Action, Availability, Bluefin, Context, Shelf, Tile, catalog, host, instance};
use serde_json::{Value, json};
use std::{cmp::Reverse, collections::HashSet, mem};

mod controls;
pub(super) mod directory;
pub(super) mod index;
mod player;
#[cfg(not(all(target_family="wasm",feature="static-site")))]
mod shows;
#[cfg(any(test,all(target_family="wasm",feature="static-site")))]
mod open_feeds;
#[cfg(all(target_family="wasm",feature="static-site"))]
use open_feeds as shows;
use controls::Control;
use shows::SHOWS;

pub(super) const SOURCE: &str = "podcasts";
const UNAVAILABLE: &str = "Couldn’t load this publisher’s episodes. Try again.";
const LIMIT: usize = 30;

#[derive(Clone, Copy)]
enum Format {
    Mp3,
    Mp4,
    M4v,
}

struct Show {
    id: u64,
    title: &'static str,
    topic: &'static str,
    publisher: &'static str,
    summary: &'static str,
    feed: &'static str,
    art: &'static str,
    directory: &'static str,
    format: Format,
}

#[derive(Clone)]
struct Listing {
    id: u64,
    tile: Tile,
    publisher: Option<&'static Show>,
}

struct Episode {
    tile: Tile,
    published: Option<chrono::DateTime<chrono::FixedOffset>>,
}

impl Show {
    fn key(&self) -> String {
        format!("show-{}", self.id)
    }

    fn tile(&self) -> Tile {
        Tile {
            id: self.key(),
            shelf: Shelf::Podcasts,
            title: self.title.into(),
            subtitle: match self.format {
                Format::Mp3 => self.publisher.into(),
                _ => format!("Video · {}", self.publisher),
            },
            description: self.summary.into(),
            source: SOURCE.into(),
            source_title: self.publisher.into(),
            category: self.topic.into(),
            credit: self.publisher.into(),
            source_url: String::new(),
            // These publishers serve the audio but disallow cross-origin
            // artwork reads. Use the local sleeve instead of a failed request.
            preview: (!self.art.is_empty() && (!cfg!(target_family = "wasm")
                || self.art.starts_with("https://www.eso.org/")
                || self.art.starts_with("https://www3.nhk.or.jp/") && self.id != 1540884908))
                .then(|| self.art.into()),
            parent: None,
            action: Action::Browse,
            countries: vec![],
            plan: Value::Null,
        }
    }

    // Check raw bytes before any URL normalization. This excludes alternate
    // hosts, ports, credentials, escaped separators, dot segments and queries.
    fn allows_media(&self, url: &str) -> bool {
        #[cfg(any(test,all(target_family="wasm",feature="static-site")))]
        if self.directory.is_empty() {
            return open_feeds::records(self.id).any(|row|row["media"]==url);
        }
        let Some(mut file) = url.strip_prefix(self.directory) else {
            return false;
        };
        if self.directory == "https://voa-audio.voanews.eu/vle/" {
            let Some((date, rest)) = file.split_at_checked(11) else {
                return false;
            };
            if !date.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 | 10 => b == b'/',
                _ => b.is_ascii_digit(),
            }) || chrono::NaiveDate::parse_from_str(&date[..10], "%Y/%m/%d").is_err()
            {
                return false;
            }
            file = rest;
        }
        let suffix = match self.format {
            Format::Mp3 => ".mp3",
            Format::Mp4 => ".mp4",
            Format::M4v => ".m4v",
        };
        file.strip_suffix(suffix).is_some_and(|stem| {
            (1..=200).contains(&stem.len())
                && stem
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
    }

    fn selected(&'static self) -> Listing {
        Listing {
            id: self.id,
            tile: self.tile(),
            publisher: Some(self),
        }
    }
}

impl Listing {
    fn resolve(key: &str, _search: &crate::public_search::Directory) -> Option<Self> {
        if let Some(show) = SHOWS.iter().find(|show| show.key() == key) {
            return Some(show.selected());
        }
        index::resolve(key, _search)
    }
    fn feed(&self) -> &str {
        self.publisher.map_or(&self.tile.source_url, |p| p.feed)
    }
    fn allows_media(&self, stream: &str) -> bool {
        self.publisher
            .map_or_else(|| index::media(stream), |p| p.allows_media(stream))
    }
    fn format(&self) -> Format {
        self.publisher.map_or(Format::Mp3, |p| p.format)
    }

    fn episode(&self, entry: &Value) -> Option<Episode> {
        let track = entry["trackId"]
            .as_u64()
            .filter(|i| (1..10_000_000_000_000_000).contains(i))?;
        let stream = entry["episodeUrl"].as_str()?;
        if entry["kind"] != "podcast-episode" || entry["collectionId"] != self.id {
            return None;
        }
        let content = entry["episodeContentType"].as_str()?;
        if !self.allows_media(stream) {
            return None;
        }
        let mime = match (self.format(), content) {
            (Format::Mp3, "audio") => "audio/mpeg",
            (Format::Mp4 | Format::M4v, "video") => "video/mp4",
            _ => return None,
        };
        let media = if content == "audio" { "audio" } else { "movie" };
        let title = entry["trackName"].as_str()?.trim();
        if title.is_empty() || title.len() > 1024 || title.chars().any(char::is_control) {
            return None;
        }
        let mut tile = self.tile.clone();
        tile.parent = Some(tile.id);
        tile.id = format!("episode-{}-{track}", self.id);
        tile.title = title.into();
        tile.source_title = self.tile.title.clone();
        tile.subtitle = if content == "audio" { "Audio" } else { "Video" }.into();
        let published = entry["releaseDate"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
        if let Some(date) = published {
            tile.subtitle
                .push_str(&format!(" · {}", date.format("%b %-d, %Y")));
        }
        let millis = entry["trackTimeMillis"]
            .as_u64()
            .filter(|ms| (1..=604_800_000).contains(ms));
        if let Some(ms) = millis {
            tile.subtitle
                .push_str(&format!(" · {} min", ms.div_ceil(60_000)));
        }
        if let Some(summary) = entry["description"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            tile.description = summary
                .chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .take(4096)
                .collect();
        }
        tile.action = Action::Play;
        // "movie" and "audio" are decoder kinds. The catalog identity and
        // navigation remain Podcasts for both formats.
        tile.plan = json!({
            "schema": 1, "sourceId": SOURCE, "itemId": tile.id, "streamUrl": stream, "mimeType": mime,
            "item": {
                "sourceId": SOURCE, "id": tile.id, "kind": media, "title": tile.title,
                "description": tile.description, "durationSeconds": millis.map(|ms| ms as f64 / 1000.0),
                "permittedActions": ["play"], "sourceUrl": self.feed(),
                "attribution": tile.credit, "license": {"label": "Publisher terms apply", "url": self.feed()}
            }
        });
        Some(Episode { tile, published })
    }

    fn episodes(&self, data: &Value) -> Result<Vec<Episode>, String> {
        let entries = data["results"].as_array().ok_or(UNAVAILABLE)?;
        let (show, entries) = entries.split_first().ok_or(UNAVAILABLE)?;
        if show["kind"] != "podcast" || show["collectionId"] != self.id || entries.len() > LIMIT {
            return Err(UNAVAILABLE.into());
        }
        let mut seen = HashSet::new();
        let mut rows: Vec<_> = entries.iter().filter_map(|e| self.episode(e)).collect();
        // Compare actual instants, keeping the publisher order for ties and
        // placing undated episodes last. Only the dated rows can be Latest.
        rows.sort_by_key(|episode| Reverse(episode.published));
        rows.retain(|row| seen.insert(row.tile.id.clone()));
        if rows.is_empty() {
            return Err("No supported episodes are available for this show right now.".into());
        }
        Ok(rows)
    }
}

// A show owns its search and ordering. Back returns to the same show
// directory, including the horizontal rail position and the original query.
struct DirectoryView {
    parent: Option<Tile>,
    shelf: Shelf,
    online: crate::public_search::Directory,
    catalog: crate::requests::Directory,
    query: String,
    category: String,
    sort: crate::Sort,
    selected: usize,
    scroll: gpui::ScrollHandle,
    rails: crate::surface::Rails,
    focus: Option<crate::surface::Target>,
    preferred_column: usize,
    feature_choice: usize,
}

#[derive(Default)]
pub(super) struct Library {
    pub rows: Vec<Tile>,
    pub status: String,
    directory: Option<DirectoryView>,
    show: Option<Listing>,
    control: Option<Control>,
    episodes: Vec<Episode>,
    resume_on_load: bool,
    pending: Option<instance::Job<Vec<Episode>>>,
    #[cfg(not(target_os = "tvos"))]
    wake: Option<gpui::Task<()>>,
}

impl Library {
    pub(super) fn page_loading(&self) -> bool {
        self.pending.is_some()
    }

    pub fn allows_preview(&self, url: &str) -> bool {
        self.show
            .as_ref()
            .is_some_and(|show| show.tile.preview.as_deref() == Some(url))
            || (SHOWS.iter().any(|show| show.art == url)
                && self
                    .rows
                    .iter()
                    .any(|tile| tile.preview.as_deref() == Some(url)))
    }

    fn update(&mut self, shelf: Shelf, query: &str, parent: Option<&Tile>, prefs: &Availability) {
        if !(shelf == Shelf::Podcasts
            || (shelf == Shelf::Search && !query.trim().is_empty() && parent.is_none()))
            || !prefs.source_enabled(SOURCE)
        {
            *self = Self::default();
            if shelf == Shelf::Podcasts {
                self.status = if cfg!(all(target_family = "wasm", feature = "static-site")) { "Enable Podcasts in Sources or add your own audio." } else { "Enable public libraries in Sources to browse podcasts." }.into();
            }
            return;
        }
        let Some(show) = parent else {
            *self = Self::default();
            self.rows = SHOWS
                .iter()
                .map(Show::tile)
                .chain(
                    index::saved()
                        .into_iter()
                        .filter(|row| prefs.podcast_follows.contains(&row.id)),
                )
                .filter(|t| prefs.permits(t) && catalog::matches(t, shelf, query))
                .collect();
            // The featured show and the first Following card agree even
            // before a remote user moves focus into the rails.
            self.rows
                .sort_by_key(|tile| !prefs.podcast_follows.contains(&tile.id));
            self.status = if self.rows.is_empty() {
                "No matching shows. Try a different title, publisher or topic.".into()
            } else {
                String::new()
            };
            return;
        };
        if show.source != SOURCE
            || self
                .show
                .as_ref()
                .is_none_or(|current| current.tile.id != show.id)
            || !prefs.permits(show)
        {
            *self = Self::default();
            self.status = "This show is unavailable with your current source choices.".into();
            return;
        }
        if let Some(result) = self.pending.as_ref().and_then(instance::Job::poll) {
            self.pending = None;
            match result {
                Ok(episodes) => self.episodes = episodes,
                Err(reason) => {
                    self.status = reason;
                    self.rows = vec![Tile {
                        id: format!("retry-{}", show.id),
                        parent: Some(show.id.clone()),
                        title: "Try again".into(),
                        ..show.clone()
                    }];
                }
            }
        }
        // Leave the retry action available even if the query matches nothing.
        if self.episodes.is_empty() {
            self.rows
                .retain(|row| row.parent.as_ref() == Some(&show.id) && prefs.permits(row));
            return;
        }
        self.episodes.retain(|episode| {
            episode.tile.parent.as_ref() == Some(&show.id) && prefs.permits(&episode.tile)
        });
        let matches = self
            .episodes
            .iter()
            .map(|episode| &episode.tile)
            .filter(|tile| catalog::matches(tile, shelf, query));
        // Avoid copying a page of playback plans on every navigation event.
        if !matches
            .clone()
            .map(|t| &t.id)
            .eq(self.rows.iter().map(|t| &t.id))
        {
            self.rows = matches.cloned().collect();
        }
        self.status = if self.episodes.is_empty() {
            "No episodes are available with your current source choices.".into()
        } else if self.rows.is_empty() {
            "No matching recent episodes. Try a different title or keyword.".into()
        } else {
            String::new()
        };
    }
}

impl Bluefin {
    fn finish_podcast_search(&mut self) {
        self.searching = false;
        self.marked = None;
        let end = self.query.encode_utf16().count();
        self.text_selection = end..end;
    }

    pub(super) fn podcast_back(&mut self) -> bool {
        if self.shelf != Shelf::Podcasts || self.parent.as_ref().is_none_or(|t| t.source != SOURCE)
        {
            return false;
        }
        self.parent = None;
        self.error.clear();
        if let Some(view) = self.podcasts.directory.take() {
            self.parent = view.parent;
            self.shelf = view.shelf;
            self.public_search = view.online;
            self.requests = view.catalog;
            self.query = view.query;
            self.category = view.category;
            self.sort = view.sort;
            self.selected = view.selected;
            self.scroll = view.scroll;
            self.rails = view.rails;
            self.rail_focus = view.focus;
            self.preferred_column = view.preferred_column;
            self.feature_choice = view.feature_choice;
        } else {
            self.query.clear();
            self.selected = 0;
            self.reset_scroll();
        }
        self.finish_podcast_search();
        self.podcasts = Library::default();
        true
    }

    pub(super) fn podcasts_tick(&mut self, cx: &mut Context<Self>) {
        let loading = self.podcasts.pending.is_some();
        self.podcasts.update(
            if self.home_root() {
                Shelf::Podcasts
            } else {
                self.shelf
            },
            &self.query,
            self.parent.as_ref(),
            &self.preferences,
        );
        if loading && self.podcasts.pending.is_none() {
            let resume =
                crate::progress::continuation(&self.podcasts.rows.iter().collect::<Vec<_>>());
            self.selected = resume.unwrap_or(0);
            // After a reload only the episode identity remains. Resolve it in
            // the fresh feed and never silently substitute an unrelated show.
            if std::mem::take(&mut self.podcasts.resume_on_load)
                && self.shelf == Shelf::Podcasts
                && self.query.is_empty()
                && self.detail.is_none()
                && self.player.is_none()
                && let Some(episode) = resume.and_then(|i| self.podcasts.rows.get(i))
                && episode.action == Action::Play
            {
                self.podcasts_activate(episode.clone(), cx);
            }
        }
        // A search can remove the selected category and its chip. Leave the
        // matching shows reachable even when only one topic remains.
        if self.shelf == Shelf::Podcasts
            && self.parent.is_none()
            && !self.category.is_empty()
            && !self
                .podcasts
                .rows
                .iter()
                .chain(&self.public_search.rows)
                .any(|row| row.category == self.category)
        {
            self.category.clear();
        }
        if self.searching
            || self.in_menu
            || self
                .podcasts
                .control
                .is_some_and(|c| !self.podcast_actions().contains(&c))
        {
            self.podcasts.control = None;
        }
        if let Some(job) = &mut self.podcasts.pending {
            job.notify_on_completion(cx);
        }
    }

    fn enter_podcast(&mut self, show: Listing, pending: instance::Job<Vec<Episode>>) {
        let directory = if self.parent.is_some() && !self.in_franchise() {
            // Retrying a lookup keeps the directory and episode query.
            self.podcasts.directory.take()
        } else {
            self.public_search.pause();
            Some(DirectoryView {
                parent: self.parent.take(),
                shelf: self.shelf,
                online: mem::take(&mut self.public_search),
                catalog: self.requests.take_anonymous(),
                query: mem::take(&mut self.query),
                category: mem::take(&mut self.category),
                sort: mem::take(&mut self.sort),
                selected: self.selected,
                scroll: mem::take(&mut self.scroll),
                rails: mem::take(&mut self.rails),
                focus: self.rail_focus.take(),
                preferred_column: self.preferred_column,
                feature_choice: self.feature_choice,
            })
        };
        self.shelf = Shelf::Podcasts;
        self.parent = Some(show.tile.clone());
        self.selected = 0;
        self.finish_podcast_search();
        self.reset_scroll();
        self.podcasts = Library {
            directory,
            show: Some(show),
            status: "Loading episodes…".into(),
            pending: Some(pending),
            ..Default::default()
        };
    }

    pub(super) fn podcasts_activate(&mut self, selected: Tile, cx: &mut Context<Self>) {
        // Resolve against the currently visible page again. Never accept a
        // stale detail view's copy of a plan or a caller-provided media URL.
        let Some(tile) = self
            .results()
            .into_iter()
            .find(|row| {
                (self.shelf == Shelf::Podcasts
                    || self.in_franchise()
                    || self.home_root()
                    || (self.shelf == Shelf::Search && self.parent.is_none()))
                    && row.source == SOURCE
                    && row.id == selected.id
                    && (self.home_root()
                        || self.in_franchise() && row.parent.is_none()
                        || row.parent.as_ref() == self.parent.as_ref().map(|p| &p.id))
            })
            .filter(|row| host::preferences().is_ok_and(|p| p.permits(row)))
            .cloned()
        else {
            self.error = "This podcast changed. Choose it again.".into();
            return;
        };
        match tile.action {
            Action::Browse => {
                let show = if let Some(key) = &tile.parent {
                    self.podcasts.show.take().filter(|s| s.tile.id == *key)
                } else {
                    if self.in_franchise() {
                        index::listing(&tile.source_url, &tile.title, &tile.credit)
                            .filter(|s| s.tile.id == tile.id)
                    } else {
                        Listing::resolve(&tile.id, &self.public_search)
                    }
                };
                let Some(show) = show else {
                    self.error = "This podcast changed. Choose it again.".into();
                    return;
                };
                let pending = instance::run(directory::load(show.clone()));
                let resume = self.home_root() && crate::home::continuing(&tile);
                self.enter_podcast(show, pending);
                self.podcasts.resume_on_load = resume;
            }
            Action::Play => match host::Player::new(&tile) {
                Ok(player) => {
                    if let Some(show) = &self.parent {
                        self.home.remember(show);
                        self.home
                            .opened
                            .retain(|t| t.source != SOURCE || t.parent.as_ref() != Some(&show.id));
                        if let Some(previous) = self
                            .podcasts
                            .episodes
                            .iter()
                            .position(|e| e.tile.id == tile.id)
                            .and_then(|i| i.checked_sub(1))
                        {
                            self.home.remember(&self.podcasts.episodes[previous].tile);
                        }
                        self.home.remember(&tile);
                    }
                    self.podcasts.control = None;
                    self.player = Some(instance::Player::Public(player));
                    self.playing = Some(tile);
                }
                Err(e) => self.error = e,
            },
            _ => return,
        }
        self.changed(cx);
    }
}

#[cfg(test)]
mod tests;
