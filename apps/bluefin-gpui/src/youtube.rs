//! YouTube rows are metadata, never streams. The provider receives a search
//! only when its action is selected. Guest filtering runs on the device.
use super::{Action, Availability, Bluefin, Context, Shelf, Tile, catalog, host, instance};
use bluefin_contract::youtube::{
    PublicBrowseAvailability, PublicKind, PublicSelection, PublicSource, PublicSourcePage,
    parse_public_selection, parse_public_source, valid_video_id,
};
use bluefin_universal::protocol::{self, Session};
use serde_json::Value;
use std::collections::HashSet;
use url::Url;

#[cfg(target_family = "wasm")]
mod browser;

pub const SOURCE: &str = "youtube";
const PROVIDER: &str = "https://www.youtube.com";
const UNAVAILABLE: &str = "Recent uploads are unavailable. Try again or open YouTube.";
const SEARCH_FAILED: &str =
    "Your library couldn’t search YouTube. Open the full results on YouTube.";
const CATALOG_FAILED: &str = "This catalog is unavailable. Open it on YouTube or try again.";
const MAX_PAGES: usize = 128;
type Result<T> = std::result::Result<T, String>;

fn tile(id: &str, title: &str, subtitle: &str, category: &str, url: String) -> Tile {
    Tile {
        shelf: Shelf::YouTube,
        source: SOURCE.into(),
        source_title: "YouTube".into(),
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        description: String::new(),
        category: category.into(),
        credit: "YouTube controls video availability and account benefits.".into(),
        source_url: url,
        preview: None,
        action: Action::Browse,
        parent: None,
        countries: Vec::new(),
        plan: Value::Null,
    }
}

// The featured release is a publisher link, not a search result or a local
// film. No thumbnail request, provider session or playback on Home entry.
const CRAB_ID: &str = "LDU_Txk06tM";
const CRAB_URL: &str = "https://www.youtube.com/watch?v=LDU_Txk06tM";

pub(super) fn featured_release(prefs: &Availability) -> Option<&'static Tile> {
    static RELEASE: std::sync::OnceLock<Tile> = std::sync::OnceLock::new();
    let release = RELEASE.get_or_init(|| {
        let mut t = tile(
            CRAB_ID,
            "Crab Rave",
            "Noisestorm · Monstercat Instinct",
            "Music video",
            CRAB_URL.into(),
        );
        t.description = "Noisestorm turns a deserted island into a dance floor.".into();
        t.credit = "Official music video · Monstercat Instinct on YouTube".into();
        t.action = Action::Play;
        t
    });
    permitted(prefs, release).then_some(release)
}

pub(super) fn is_release(t: &Tile) -> bool {
    t.source == SOURCE
        && t.shelf == Shelf::YouTube
        && t.id == CRAB_ID
        && t.source_url == CRAB_URL
        && t.parent.is_none()
        && t.action == Action::Play
}

fn artwork(id: &str) -> String {
    format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")
}

fn video(selection: PublicSelection, title: &str, channel: &str, topic: &str) -> Tile {
    let mut row = tile(&selection.id, title, channel, topic, selection.watch_url);
    row.preview = Some(artwork(&selection.id));
    row.action = Action::Play;
    row
}

fn label<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    let text = row[key].as_str()?.trim();
    (!text.is_empty() && text.len() <= 1024 && !text.chars().any(char::is_control)).then_some(text)
}

fn videos(values: &Value, highlights: bool) -> Option<Vec<Tile>> {
    let entries = values.as_array()?;
    if entries.len() > if highlights { 240 } else { 20 } {
        return None;
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for entry in entries {
        let id = entry["id"].as_str().filter(|id| valid_video_id(id))?;
        let channel = label(entry, "channel")?;
        let title = label(entry, "title")?;
        let topic = if highlights {
            label(entry, "topic").filter(|v| v.len() <= 128)?
        } else {
            "YouTube search"
        };
        if seen.insert(id) {
            rows.push(video(parse_public_selection(id)?, title, channel, topic));
        }
    }
    Some(rows)
}

async fn recent() -> Result<Vec<Tile>> {
    #[cfg(not(target_family = "wasm"))]
    let rows = serde_json::to_value(bluefin_catalog::youtube_feed::recent().await)
        .map_err(|_| UNAVAILABLE)?;
    #[cfg(target_family = "wasm")]
    let rows = browser::highlights().await.map_err(|_| UNAVAILABLE)?;
    videos(&rows, true)
        .filter(|r| !r.is_empty())
        .ok_or_else(|| UNAVAILABLE.into())
}

#[derive(Default)]
struct Page {
    rows: Vec<Tile>,
    next: Option<String>,
}

fn search_page(data: &Value) -> Option<Page> {
    let next = match data.get("next") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .filter(|s| {
                    (1..=256).contains(&s.len())
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'=' | b'-' | b'_'))
                })?
                .to_owned(),
        ),
    };
    Some(Page {
        rows: videos(&data["items"], false)?,
        next,
    })
}

fn catalog_page(data: Value, source: &PublicSource, now: u64) -> Result<Page> {
    let page: PublicSourcePage = serde_json::from_value(data).map_err(|_| CATALOG_FAILED)?;
    if !page.matches(source, now) || page.availability != PublicBrowseAvailability::Ready {
        return Err(CATALOG_FAILED.into());
    }
    let mut rows = Vec::new();
    for (index, item) in page.items.into_iter().enumerate() {
        // Playlists can repeat a video. Each occurrence gets its own GPUI
        // target, while activation checks the original canonical destination.
        let mut row = video(
            item.selection,
            &item.title,
            "YouTube",
            "Channel & playlist videos",
        );
        row.id.push_str(&format!("/{index}"));
        rows.push(row);
    }
    Ok(Page {
        rows,
        next: page.next_cursor,
    })
}

fn search_term(query: &str) -> bool {
    (2..=160).contains(&query.chars().count())
        && !query.chars().any(char::is_control)
        && !query.contains("://")
        && !query.contains(['?', '\\'])
}

fn search_url(query: &str) -> String {
    let encoded = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("search_query", query)
        .finish();
    format!("{PROVIDER}/results?{}", encoded.replace('+', "%20"))
}

async fn search(session: Option<Session>, query: String, cursor: Option<String>) -> Result<Page> {
    if !search_term(&query) {
        return Err(SEARCH_FAILED.into());
    }
    let Some(session) = session else {
        let mut input = serde_json::json!({"op":"youtubeSearch","query":query});
        if let Some(cursor) = cursor {
            input["cursor"] = cursor.into();
        }
        let data = super::attached::request(input)
            .await
            .map_err(|_| SEARCH_FAILED)?;
        return search_page(&data).ok_or_else(|| SEARCH_FAILED.into());
    };
    let mut query = vec![("q", query)];
    if let Some(value) = cursor {
        query.push(("cursor", value));
    }
    let response = protocol::request(
        &session.base,
        &session.token,
        "GET",
        "Bluefin/YouTube/Search",
        &query,
        None,
    )
    .await
    .map_err(|_| SEARCH_FAILED)?;
    search_page(&response).ok_or_else(|| SEARCH_FAILED.into())
}

fn catalog_url(base: &Url, source: &PublicSource, cursor: Option<String>) -> Result<Url> {
    let query = cursor
        .map(|s| ("cursor", s))
        .into_iter()
        .collect::<Vec<_>>();
    protocol::api_url(
        base,
        &format!(
            "Bluefin/Public/YouTube/Catalog/{}/{}",
            source.kind.as_str(),
            source.id
        ),
        &query,
    )
}

#[cfg(not(target_family = "wasm"))]
async fn public_catalog(url: Url) -> Result<Value> {
    let mut response = protocol::client()
        .get(url)
        .send()
        .await
        .map_err(|_| CATALOG_FAILED)?;
    let limit = 65_536;
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n > limit as u64)
        || response
            .headers()
            .get("Content-Type")
            .and_then(|s| s.to_str().ok())
            .and_then(|s| s.split(';').next())
            != Some("application/json")
    {
        return Err(CATALOG_FAILED.into());
    }
    let mut bytes = Vec::new();
    while let Some(b) = response.chunk().await.map_err(|_| CATALOG_FAILED)? {
        if b.len() > limit - bytes.len() {
            return Err(CATALOG_FAILED.into());
        }
        bytes.extend_from_slice(&b);
    }
    serde_json::from_slice(&bytes).map_err(|_| CATALOG_FAILED.into())
}

async fn catalog_request(base: Url, source: PublicSource, cursor: Option<String>) -> Result<Page> {
    let url = catalog_url(&base, &source, cursor)?;
    #[cfg(not(target_family = "wasm"))]
    let value = public_catalog(url).await?;
    #[cfg(target_family = "wasm")]
    let value = browser::read(url.as_str(), 65_536)
        .await
        .map_err(|_| CATALOG_FAILED)?;
    catalog_page(value, &source, now())
}

fn now() -> u64 {
    chrono::Utc::now().timestamp().max(0) as u64
}

fn public_base(session: Option<&Session>) -> Option<Url> {
    #[cfg(target_family = "wasm")]
    {
        let _ = session;
        browser::base()
    }
    #[cfg(not(target_family = "wasm"))]
    {
        session
            .filter(|s| !bluefin_universal::mesh::is_mesh(&s.token))
            .and_then(|s| protocol::server(s.base.as_str()).ok())
            .or_else(instance::origin)
    }
}

#[derive(PartialEq, Eq)]
struct Scope {
    shelf: Shelf,
    query: String,
    account: Option<(Url, uuid::Uuid)>,
    country: String,
    attached: bool,
}

impl Scope {
    fn new(
        shelf: Shelf,
        query: &str,
        prefs: &Availability,
        session: Option<&Session>,
        attached: bool,
    ) -> Self {
        Self {
            shelf,
            attached,
            query: query.trim().to_owned(),
            country: prefs.country.clone(),
            account: session.map(|s| (s.base.clone(), s.user)),
        }
    }
}

#[derive(Default)]
struct Results {
    page: Option<Page>,
    cursors: Vec<String>,
    job: Option<(Vec<String>, instance::Job<Page>)>,
    error: String,
}

impl Results {
    fn poll(&mut self) -> bool {
        let Some(result) = self.job.as_ref().and_then(|(_, job)| job.poll()) else {
            return false;
        };
        let (cursors, _) = self.job.take().unwrap();
        match result {
            Ok(mut page) => {
                if page
                    .next
                    .as_ref()
                    .is_some_and(|next| cursors.contains(next))
                    || cursors.len() >= MAX_PAGES
                {
                    page.next = None;
                }
                self.cursors = cursors;
                self.page = Some(page);
            }
            Err(error) => self.error = error,
        }
        true
    }
}

#[derive(Default)]
pub struct Library {
    pub rows: Vec<Tile>,
    pub status: String,
    scope: Option<Scope>,
    uploads: Vec<Tile>,
    refresh_at: u64,
    refreshing: Option<instance::Job<Vec<Tile>>>,
    results: Results,
    #[cfg(target_family = "wasm")]
    player: Option<instance::Job<()>>,
}

impl Library {
    pub(super) fn page_loading(&self) -> bool {
        self.refreshing.is_some() || self.results.job.is_some()
    }

    pub fn allows_preview(&self, url: &str) -> bool {
        self.rows.iter().any(|item| {
            item.preview.as_deref() == Some(url)
                && parse_public_selection(&item.source_url)
                    .is_some_and(|v| v.kind == PublicKind::Video && artwork(&v.id) == url)
        })
    }

    fn refresh(&mut self) {
        if self.refreshing.is_none() {
            self.refreshing = Some(instance::run(recent()));
        }
    }

    fn update(&mut self, scope: Scope, prefs: &Availability, session: Option<&Session>) {
        let mut dirty = self.scope.as_ref() != Some(&scope);
        if dirty {
            self.results = Results::default();
            #[cfg(target_family = "wasm")]
            {
                self.player = None;
            }
            if scope.shelf != Shelf::YouTube {
                self.refreshing = None;
            } else if self.refresh_at <= now() {
                self.refresh();
            }
            self.scope = Some(scope);
        }
        if let Some(result) = self.refreshing.as_ref().and_then(instance::Job::poll) {
            self.refreshing = None;
            self.uploads = result.unwrap_or_default();
            self.refresh_at = now() + if self.uploads.is_empty() { 30 } else { 300 };
            dirty = true;
        }
        if self.results.poll() || dirty {
            self.rebuild(prefs, session);
        }
    }

    fn rebuild(&mut self, prefs: &Availability, session: Option<&Session>) {
        self.rows.clear();
        self.status.clear();
        let Some(scope) = &self.scope else { return };
        let query = scope.query.as_str();
        let dedicated = scope.shelf == Shelf::YouTube;
        // Do not treat ordinary global searches as video IDs or provider queries.
        if (dedicated || query.starts_with("https://"))
            && let Some(selected) =
                parse_public_selection(query).filter(|s| s.kind == PublicKind::Video)
        {
            let title = format!("YouTube video · {}", selected.id);
            let mut entry = video(selected, &title, "Watch on YouTube", "Video link");
            if !query.starts_with("https://") {
                entry.preview = None;
            }
            self.rows.push(entry);
        }
        if let Some(page) = &self.results.page {
            self.rows.extend(page.rows.iter().cloned());
            self.status = format!(
                "Page {} · {} videos",
                self.results.cursors.len() + 1,
                page.rows.len()
            );
        } else if dedicated || !query.is_empty() {
            self.rows.extend(
                self.uploads
                    .iter()
                    .filter(|t| catalog::matches(t, Shelf::YouTube, query))
                    .cloned(),
            );
        }
        if dedicated {
            if self.results.job.is_some() {
                self.status = "Loading YouTube results…".into();
            } else if !self.results.error.is_empty() {
                self.status.clone_from(&self.results.error);
            } else if self.results.page.is_none() {
                self.status = if self.refreshing.is_some() {
                    "Loading recent uploads…".into()
                } else if self.uploads.is_empty() {
                    UNAVAILABLE.into()
                } else if query.is_empty() {
                    "Recent uploads · Search by title, channel or topic, or paste a YouTube link."
                        .into()
                } else {
                    format!("{} matches in recent uploads", self.rows.len())
                };
            }
            if query.is_empty() {
                // Keep the first topic above the account shortcuts.
                let insertion = self
                    .rows
                    .first()
                    .and_then(|first| self.rows.iter().position(|t| t.category != first.category))
                    .unwrap_or(self.rows.len());
                let mut actions = Vec::new();
                for (path, title, subtitle) in [
                    (
                        "/feed/subscriptions",
                        "Your subscriptions",
                        "Sign in on YouTube",
                    ),
                    (
                        "/paid_memberships",
                        "Account & Premium",
                        "Manage on YouTube",
                    ),
                    ("/feed/you", "Your library", "Open on YouTube"),
                    ("/feed/history", "Watch history", "Open on YouTube"),
                    ("/", "Open YouTube", "Watch as a guest or sign in"),
                ] {
                    actions.push(tile(
                        path,
                        title,
                        subtitle,
                        "Your YouTube",
                        format!("{PROVIDER}{path}"),
                    ));
                }
                if self.refreshing.is_none() {
                    actions.push(tile(
                        "refresh",
                        "Refresh uploads",
                        "Public channels",
                        "Your YouTube",
                        String::new(),
                    ));
                }
                self.rows.splice(insertion..insertion, actions);
            } else {
                let source = parse_public_source(query);
                let can_load = if source.is_some() {
                    public_base(session).is_some()
                } else {
                    (scope.attached || session.is_some()) && search_term(query)
                };
                if self.results.job.is_none() {
                    if self
                        .results
                        .page
                        .as_ref()
                        .is_some_and(|page| page.next.is_some())
                    {
                        self.rows.push(tile(
                            "next",
                            "Next page",
                            "More videos",
                            "Pages",
                            String::new(),
                        ));
                    }
                    if !self.results.cursors.is_empty() {
                        self.rows.push(tile(
                            "back",
                            "Previous page",
                            "Earlier videos",
                            "Pages",
                            String::new(),
                        ));
                    }
                    if can_load && (self.results.page.is_none() || !self.results.error.is_empty()) {
                        let title = if source.is_some() {
                            "Browse in bluefin"
                        } else {
                            "Search YouTube in bluefin"
                        };
                        self.rows
                            .insert(0, tile("load", title, query, "Search", String::new()));
                    }
                }
                if let Some(source) = source {
                    self.rows.push(tile(
                        "source",
                        "Open on YouTube",
                        query,
                        "Search",
                        source.watch_url,
                    ));
                } else if search_term(query) {
                    self.rows.push(tile(
                        "web",
                        "Search on YouTube",
                        query,
                        "Search",
                        search_url(query),
                    ));
                }
            }
        }
        self.rows.retain(|t| permitted(prefs, t));
    }
}

fn permitted(prefs: &Availability, row: &Tile) -> bool {
    prefs.permits(row)
        && row.id.split_once('/').is_none_or(|(id, _)| {
            !valid_video_id(id)
                || !prefs
                    .hidden
                    .iter()
                    .any(|v| v == id || v == &format!("{SOURCE}|{id}"))
        })
}

impl Bluefin {
    pub(super) fn home_release(&self) -> Option<&'static Tile> {
        if self.shelf != Shelf::Home
            || self.parent.is_some()
            || !self.query.is_empty()
            || !self.source.is_empty()
            || !self.category.is_empty()
            || self.all_titles
            || self.sort != super::Sort::Featured
        {
            return None;
        }
        featured_release(&self.preferences)
    }

    fn youtube_session(&self) -> Option<&Session> {
        self.library
            .session
            .as_ref()
            .or(self.on_device.session.as_ref())
    }

    pub(super) fn youtube_tick(&mut self, cx: &mut Context<Self>) {
        if !self.preferences.source_enabled(SOURCE) {
            self.youtube = Library::default();
            if self.shelf == Shelf::YouTube {
                self.youtube.status =
                    "Enable public libraries in Sources to browse YouTube.".into();
            }
            return;
        }
        #[cfg(target_family = "wasm")]
        if let Some(job) = &mut self.youtube.player {
            if let Some(result) = job.poll() {
                self.youtube.player = None;
                if let Err(message) = result {
                    self.error = message;
                }
            } else {
                job.notify_on_completion(cx);
            }
        }
        #[cfg(target_family = "wasm")]
        if self.shelf == Shelf::Home
            && self.youtube.player.is_some()
            && self.home_release().is_some()
        {
            return;
        }
        if !matches!(self.shelf, Shelf::YouTube | Shelf::Search) || self.parent.is_some() {
            self.youtube = Library {
                refresh_at: self.youtube.refresh_at,
                uploads: std::mem::take(&mut self.youtube.uploads),
                ..Default::default()
            };
            return;
        }
        let session = self
            .library
            .session
            .as_ref()
            .or(self.on_device.session.as_ref());
        let scope = Scope::new(
            if self.shelf == Shelf::Search
                && self.finder.scope == crate::search::Scope::Media(Shelf::YouTube)
            {
                Shelf::YouTube
            } else {
                self.shelf
            },
            &self.query,
            &self.preferences,
            session,
            self.attached.connected,
        );
        self.youtube.update(scope, &self.preferences, session);
        if let Some(job) = &mut self.youtube.refreshing {
            job.notify_on_completion(cx);
        }
        if let Some((_, job)) = &mut self.youtube.results.job {
            job.notify_on_completion(cx);
        }
    }

    pub(super) fn youtube_activate(&mut self, tile: Tile, cx: &mut Context<Self>) {
        let session = self.youtube_session();
        let scope = Scope::new(
            if self.shelf == Shelf::Search
                && self.finder.scope == crate::search::Scope::Media(Shelf::YouTube)
            {
                Shelf::YouTube
            } else {
                self.shelf
            },
            &self.query,
            &self.preferences,
            session,
            self.attached.connected,
        );
        let featured = self.home_release().is_some() && is_release(&tile);
        let listed = self.youtube.scope.as_ref() == Some(&scope)
            && self
                .youtube
                .rows
                .iter()
                .any(|row| row.id == tile.id && row.source_url == tile.source_url);
        if (!featured && !listed)
            || self.parent.is_some()
            || !host::preferences()
                .is_ok_and(|prefs| permitted(&prefs, &tile) && prefs.country == scope.country)
        {
            self.error = "This selection changed. Choose a YouTube item again.".into();
            return;
        }
        if tile.id == "refresh" {
            self.youtube.refresh();
        } else if matches!(tile.id.as_str(), "load" | "next" | "back") {
            let results = &self.youtube.results;
            if results.job.is_some() {
                return;
            }
            let mut cursors = results.cursors.clone();
            match tile.id.as_str() {
                "next" => {
                    let Some(token) = results.page.as_ref().and_then(|p| p.next.clone()) else {
                        return;
                    };
                    cursors.push(token);
                }
                "back" => {
                    if cursors.pop().is_none() {
                        return;
                    }
                }
                _ => cursors.clear(),
            }
            let cursor = cursors.last().cloned();
            let job = if let Some(source) = parse_public_source(&scope.query) {
                let Some(base) = public_base(session) else {
                    return;
                };
                instance::run(catalog_request(base, source, cursor))
            } else if session.is_some() || scope.attached {
                instance::run(search(session.cloned(), scope.query, cursor))
            } else {
                return;
            };
            self.youtube.results.job = Some((cursors, job));
            self.youtube.results.error.clear();
        } else if !tile.source_url.is_empty() {
            #[cfg(target_os = "tvos")]
            if !crate::television::youtube(&tile.source_url) {
                self.error = "YouTube could not be opened on this TV.".into();
            }
            #[cfg(all(not(target_family = "wasm"), not(target_os = "tvos")))]
            cx.open_url(&tile.source_url);
            #[cfg(target_family = "wasm")]
            match browser::open(&tile, session) {
                Ok(job) => self.youtube.player = job,
                Err(message) => self.error = message,
            }
            self.changed(cx);
            return;
        }
        self.youtube.rebuild(
            &self.preferences,
            self.library
                .session
                .as_ref()
                .or(self.on_device.session.as_ref()),
        );
        self.selected = 0;
        self.reset_scroll();
        self.changed(cx);
    }
}

#[cfg(test)]
mod tests;
