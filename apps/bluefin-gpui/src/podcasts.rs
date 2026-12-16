//! The local show index is searchable without a directory request. Opening a
//! show fetches its public Apple Podcasts listing. Only a subsequent Play
//! action can pass a reviewed publisher enclosure to the public player.
use super::{Action, Availability, Bluefin, Context, Shelf, Tile, catalog, host, instance};
use serde_json::{Value, json};
use std::collections::HashSet;

mod directory;
mod player;
mod shows;
use shows::SHOWS;

pub(super) const SOURCE: &str = "podcasts";
const UNAVAILABLE: &str = "Couldn’t load episodes from Apple Podcasts. Try again.";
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
    slug: &'static str,
    art: &'static str,
    directory: &'static str,
    format: Format,
}

impl Show {
    fn key(&self) -> String {
        format!("show-{}", self.id)
    }

    fn listing(&self) -> String {
        format!(
            "https://podcasts.apple.com/us/podcast/{}/id{}",
            self.slug, self.id
        )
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
            credit: format!("{} · Listed on Apple Podcasts", self.publisher),
            source_url: self.listing(),
            preview: Some(self.art.into()),
            parent: None,
            action: Action::Browse,
            countries: vec![],
            plan: Value::Null,
        }
    }

    // Check raw bytes before any URL normalization. This excludes alternate
    // hosts, ports, credentials, escaped separators, dot segments and queries.
    fn allows_media(&self, url: &str) -> bool {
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

    fn episode(&self, entry: &Value) -> Option<Tile> {
        let (content, media, mime) = match self.format {
            Format::Mp3 => ("audio", "audio", "audio/mpeg"),
            _ => ("video", "movie", "video/mp4"),
        };
        let track = entry["trackId"]
            .as_u64()
            .filter(|i| (1..10_000_000_000_000_000).contains(i))?;
        let stream = entry["episodeUrl"].as_str()?;
        if entry["kind"] != "podcast-episode"
            || entry["collectionId"] != self.id
            || entry["episodeContentType"] != content
            || !self.allows_media(stream)
        {
            return None;
        }
        let title = entry["trackName"].as_str()?.trim();
        if title.is_empty() || title.len() > 1024 || title.chars().any(char::is_control) {
            return None;
        }
        let mut tile = self.tile();
        tile.parent = Some(tile.id);
        tile.id = format!("episode-{}-{track}", self.id);
        tile.title = title.into();
        tile.source_title = self.title.into();
        tile.source_url.push_str(&format!("?i={track}"));
        tile.subtitle = if content == "audio" { "Audio" } else { "Video" }.into();
        if let Some(date) = entry["releaseDate"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        {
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
                "permittedActions": ["play"], "sourceUrl": tile.source_url,
                "attribution": tile.credit, "license": {"label": "Publisher terms apply", "url": self.listing()}
            }
        });
        Some(tile)
    }

    fn episodes(&self, data: &Value) -> Result<Vec<Tile>, String> {
        let entries = data["results"].as_array().ok_or(UNAVAILABLE)?;
        let (show, entries) = entries.split_first().ok_or(UNAVAILABLE)?;
        if show["kind"] != "podcast" || show["collectionId"] != self.id || entries.len() > LIMIT {
            return Err(UNAVAILABLE.into());
        }
        let mut seen = HashSet::new();
        let rows: Vec<_> = entries
            .iter()
            .filter_map(|e| self.episode(e))
            .filter(|row| seen.insert(row.id.clone()))
            .collect();
        if rows.is_empty() {
            return Err("No supported episodes are available for this show right now.".into());
        }
        Ok(rows)
    }
}

#[derive(Default)]
pub(super) struct Library {
    pub rows: Vec<Tile>,
    pub status: String,
    pending: Option<instance::Job<Vec<Tile>>>,
    #[cfg(not(target_os = "tvos"))]
    wake: Option<gpui::Task<()>>,
}

impl Library {
    pub fn allows_preview(&self, url: &str) -> bool {
        SHOWS.iter().any(|show| show.art == url)
            && self
                .rows
                .iter()
                .any(|tile| tile.preview.as_deref() == Some(url))
    }

    fn update(&mut self, shelf: Shelf, query: &str, parent: Option<&Tile>, prefs: &Availability) {
        if shelf != Shelf::Podcasts || !prefs.source_enabled(SOURCE) {
            *self = Self::default();
            if shelf == Shelf::Podcasts {
                self.status = "Enable public libraries in Sources to browse podcasts.".into();
            }
            return;
        }
        let Some(show) = parent else {
            self.pending = None;
            self.rows = SHOWS
                .iter()
                .map(Show::tile)
                .filter(|t| prefs.permits(t) && catalog::matches(t, shelf, query))
                .collect();
            self.status = if self.rows.is_empty() {
                "No matching shows. Try a different title, publisher or topic.".into()
            } else {
                String::new()
            };
            return;
        };
        if show.source != SOURCE || !prefs.permits(show) {
            *self = Self::default();
            self.status = "This show is unavailable with your current source choices.".into();
            return;
        }
        if let Some(result) = self.pending.as_ref().and_then(instance::Job::poll) {
            self.pending = None;
            match result {
                Ok(rows) => {
                    self.rows = rows;
                    self.status.clear();
                }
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
        self.rows
            .retain(|t| t.parent.as_ref() == Some(&show.id) && prefs.permits(t));
        if self.pending.is_none() && self.rows.is_empty() {
            self.status = "No episodes are available with your current source choices.".into();
        }
    }
}

impl Bluefin {
    pub(super) fn podcasts_tick(&mut self, cx: &mut Context<Self>) {
        self.podcasts.update(
            self.shelf,
            &self.query,
            self.parent.as_ref(),
            &self.preferences,
        );
        // A search can remove the selected category and its chip. Leave the
        // matching shows reachable even when only one topic remains.
        if self.shelf == Shelf::Podcasts
            && self.parent.is_none()
            && !self.category.is_empty()
            && !self
                .podcasts
                .rows
                .iter()
                .any(|row| row.category == self.category)
        {
            self.category.clear();
        }
        if let Some(job) = &mut self.podcasts.pending {
            job.notify_on_completion(cx);
        }
    }

    pub(super) fn podcasts_activate(&mut self, selected: Tile, cx: &mut Context<Self>) {
        // Resolve against the currently visible page again. Never accept a
        // stale detail view's copy of a plan or a caller-provided media URL.
        let Some(tile) = self
            .results()
            .into_iter()
            .find(|row| {
                self.shelf == Shelf::Podcasts
                    && row.source == SOURCE
                    && row.id == selected.id
                    && row.parent.as_ref() == self.parent.as_ref().map(|p| &p.id)
            })
            .filter(|row| host::preferences().is_ok_and(|p| p.permits(row)))
            .cloned()
        else {
            self.error = "This podcast changed. Choose it again.".into();
            return;
        };
        match tile.action {
            Action::Browse => {
                let key = tile.parent.as_ref().unwrap_or(&tile.id);
                let Some(show) = SHOWS.iter().find(|show| show.key() == *key) else {
                    return;
                };
                self.parent = Some(show.tile());
                self.selected = 0;
                self.reset_scroll();
                self.podcasts = Library {
                    status: "Loading episodes…".into(),
                    pending: Some(instance::run(directory::load(show))),
                    ..Default::default()
                };
            }
            Action::Play => match host::Player::new(&tile) {
                Ok(player) => {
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
