//! Catalog IDs are for metadata only. Never derive playback or request handles from them.
use super::*;
use crate::search::Scope;
use bluefin_contract::public_catalog::{CatalogId as Id, CatalogPage, CatalogRecord};
pub(super) type Page = (Vec<Tile>, Option<u32>);
pub(crate) fn identity(row: &Tile) -> Option<Id> {
    serde_json::from_value(row.plan.get("identity")?.clone()).ok()
}
pub(crate) fn library_id(kind: &str, provider: &str, key: &str) -> Option<Id> {
    let valid = || Uuid::parse_str(key).ok().filter(|id| !id.is_nil());
    let n = || {
        key.parse::<u64>()
            .ok()
            .filter(|n| *n > 0 && *n <= 999999999999)
    };
    match (kind, provider.to_ascii_lowercase().as_str()) {
        ("Movie" | "movie", "tmdb") => Some(Id::TmdbMovie(n()?)),
        ("Series" | "series", "tmdb") => Some(Id::TmdbSeries(n()?)),
        ("MusicArtist" | "artist", "musicbrainzartist" | "musicbrainz") => {
            Some(Id::MusicBrainzArtist(valid()?))
        }
        ("MusicAlbum" | "releaseGroup", "musicbrainzreleasegroup" | "musicbrainz") => {
            Some(Id::MusicBrainzReleaseGroup(valid()?))
        }
        ("MusicAlbum" | "release", "musicbrainzalbum" | "musicbrainz") => {
            Some(Id::MusicBrainzRelease(valid()?))
        }
        ("Audio" | "recording", "musicbrainztrack" | "musicbrainz") => {
            Some(Id::MusicBrainzRecording(valid()?))
        }
        _ => None,
    }
}
fn path(id: Id) -> Option<(&'static str, String, Shelf, &'static str)> {
    Some(match id {
        Id::TmdbMovie(n) if n > 0 => ("movie", n.to_string(), Shelf::Movies, "Movies"),
        Id::TmdbSeries(n) if n > 0 => ("series", n.to_string(), Shelf::Series, "TV Shows"),
        Id::TmdbPerson(n) if n > 0 => ("person", n.to_string(), Shelf::Collections, "People"),
        Id::MusicBrainzArtist(n) if !n.is_nil() => {
            ("artist", n.to_string(), Shelf::Music, "Artists")
        }
        Id::MusicBrainzReleaseGroup(n) if !n.is_nil() => {
            ("album", n.to_string(), Shelf::Music, "Albums")
        }
        Id::MusicBrainzRelease(n) if !n.is_nil() => {
            ("release", n.to_string(), Shelf::Music, "Albums")
        }
        Id::MusicBrainzRecording(n) if !n.is_nil() => {
            ("recording", n.to_string(), Shelf::Music, "Songs")
        }
        Id::MusicBrainzWork(n) if !n.is_nil() => ("work", n.to_string(), Shelf::Music, "Works"),
        _ => return None,
    })
}
fn artwork(value: &str) -> Option<String> {
    let (size, file) = value
        .strip_prefix("https://image.tmdb.org/t/p/")?
        .split_once('/')?;
    let token = file.strip_suffix(".jpg")?;
    (matches!(size, "w185" | "w342" | "w500" | "w780" | "w1280")
        && (1..=92).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then(|| value.into())
}
fn metadata(id: Id, title: &str, year: Option<i32>, role: &str, art: Option<&str>) -> Option<Tile> {
    let (kind, key, shelf, category) = path(id)?;
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 300 {
        return None;
    }
    let mut subtitle = role.trim().chars().take(150).collect::<String>();
    if subtitle.is_empty() {
        subtitle = category.into()
    }
    if let Some(year) = year.filter(|y| (1000..=9999).contains(y)) {
        subtitle.push_str(&format!(" · {year}"))
    }
    Some(Tile {
        source: SOURCE.into(),
        source_title: if shelf == Shelf::Music {
            "MusicBrainz"
        } else {
            "TMDB"
        }
        .into(),
        id: format!("{kind}-{key}"),
        title: title.into(),
        subtitle,
        description: String::new(),
        category: category.into(),
        credit: String::new(),
        shelf,
        source_url: String::new(),
        action: Action::Browse,
        preview: art.and_then(artwork),
        parent: None,
        countries: vec![],
        plan: json!({"identity":id,"year":year}),
    })
}
fn from_record(r: &CatalogRecord) -> Option<Tile> {
    let genres = r
        .genres
        .iter()
        .take(4)
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    let mut row = metadata(
        r.id,
        &r.title,
        r.year,
        &genres,
        r.artwork.as_ref().map(|a| a.url.as_str()),
    )?;
    row.description = r
        .summary
        .as_deref()
        .unwrap_or("")
        .chars()
        .take(4000)
        .collect();
    row.plan["genres"] = json!(r.genres);
    Some(row)
}
pub(super) fn credits(r: &CatalogRecord) -> Vec<Tile> {
    let mut seen = std::collections::HashSet::new();
    let mut links = r
        .credits
        .iter()
        .filter_map(|c| {
            if c.id == r.id || !seen.insert((c.id, c.role.as_str())) {
                return None;
            }
            metadata(
                c.id,
                &c.name,
                c.year,
                &c.role,
                c.artwork.as_ref().map(|a| a.url.as_str()),
            )
        })
        .collect::<Vec<_>>();
    if matches!(r.id, Id::TmdbPerson(_)) {
        links.sort_by_key(|r| std::cmp::Reverse(r.plan["year"].as_i64()));
    }
    links
}
impl Owner {
    pub(super) async fn metadata(&self, kind: &str, q: String, page: u32) -> Result<Page, String> {
        let value = match self {
            Self::Apple => {
                attached::request(json!({"op":"catalogSearch","kind":kind,"query":q,"page":page}))
                    .await?
            }
            Self::Library(s) => {
                protocol::request(
                    &s.base,
                    &s.token,
                    "GET",
                    "Bluefin/Catalog/Search",
                    &[
                        ("kind", kind.into()),
                        ("query", q),
                        ("page", page.to_string()),
                    ],
                    None,
                )
                .await?
            }
        };
        let result: CatalogPage = serde_json::from_value(value).map_err(|_| "Invalid metadata")?;
        if result.results.len() > 100
            || result
                .results
                .iter()
                .any(|r| path(r.id).is_none_or(|p| p.0 != kind))
        {
            return Err("Unexpected result type".into());
        }
        Ok((
            result.results.iter().filter_map(from_record).collect(),
            result.next_page.filter(|n| *n == page + 1 && *n <= 100),
        ))
    }
    pub(super) async fn detail(&self, id: Id) -> Result<CatalogRecord, String> {
        let (kind, key, ..) = path(id).ok_or("Missing identity")?;
        let value = match self {
            Self::Apple => attached::request(json!({"op":"catalogDetail","identity":id})).await?,
            Self::Library(s) => {
                protocol::request(
                    &s.base,
                    &s.token,
                    "GET",
                    &format!("Bluefin/Catalog/Details/{kind}/{key}"),
                    &[],
                    None,
                )
                .await?
            }
        };
        let r: CatalogRecord = serde_json::from_value(value).map_err(|_| "Invalid credits")?;
        if r.id != id || r.credits.len() > 512 {
            return Err("Unexpected credit response".into());
        }
        Ok(r)
    }
    pub(super) async fn exact_library(id: Id) -> Result<Tile, String> {
        let (kind, key, ..) = path(id).ok_or("Missing identity")?;
        let provider = if matches!(kind, "movie" | "series") {
            "tmdb"
        } else {
            "musicbrainz"
        };
        let kind = if kind == "album" {
            "releaseGroup"
        } else {
            kind
        };
        let row =
            attached::request(json!({"op":"catalogMatch","kind":kind,"source":provider,"id":key}))
                .await?;
        attached::decode(&row, &None)
            .filter(|t| identity(t) == Some(id))
            .ok_or_else(|| "No library match".into())
    }
    pub(super) async fn offers(&self, id: Id, country: String) -> Result<Vec<Offer>, String> {
        let (kind, key, ..) = path(id).ok_or("Missing identity")?;
        let value=match self{
            Self::Apple=>attached::request(json!({"op":"catalogOffers","kind":kind,"id":key,"source":"tmdb","country":country})).await?,
            Self::Library(s)=>protocol::request(&s.base,&s.token,"GET","Bluefin/Catalog/Offers",&[("kind",kind.into()),("id",key.clone()),("source","tmdb".into()),("country",country.clone())],None).await?,
        };
        Ok(destinations(&value, kind, &key, &country))
    }
}
pub(super) struct Offer {
    pub label: String,
    pub url: String,
    pub expires: u64,
}
fn destinations(response: &Value, kind: &str, key: &str, country: &str) -> Vec<Offer> {
    let matches = |r: &Value| {
        r["country"] == country
            && r["identity"]["kind"] == kind
            && r["identity"]["ids"].as_array().is_some_and(|ids| {
                ids.iter()
                    .filter(|id| id["source"] == "tmdb")
                    .map(|id| id["id"].as_str())
                    .eq([Some(key)])
            })
    };
    if response["schemaVersion"] != 1 || !matches(response) {
        return vec![];
    }
    let now = chrono::Utc::now().timestamp() as u64;
    let mut seen = BTreeSet::new();
    response["offers"]
        .as_array()
        .into_iter()
        .flatten()
        .take(300)
        .filter_map(|r| {
            if !matches(r)
                || r["evidence"]["regionVerified"] != true
                || r["evidence"]["availableSince"].as_u64().unwrap_or(0) > now
            {
                return None;
            }
            let expires = r["evidence"]["expiresAt"].as_u64().unwrap_or(u64::MAX);
            if expires <= now {
                return None;
            }
            let service = r["service"]["name"].as_str()?.trim();
            let access = match r["accessType"].as_str()? {
                "subscription" => "Subscription",
                "free" => "Free",
                "ads" => "With ads",
                "rent" => "Rent",
                "buy" => "Buy",
                _ => return None,
            };
            let label = format!("{service} · {access}");
            if label.len() > 120 || seen.contains(&label) {
                return None;
            }
            let url = r["destinations"]
                .as_array()?
                .iter()
                .filter(|d| d["kind"] == "title" || d["kind"] == "player")
                .find_map(|d| {
                    let url = bluefin_catalog::tmdb_links::exact_destination(
                        d["url"].as_str()?,
                        service,
                    )?;
                    let mut u = url::Url::parse(&url).ok()?;
                    // Retain the exact title path, excluding affiliate and tracking parameters.
                    let path = u.path();
                    if !match u.host_str()? {
                        "tv.apple.com" => path.contains("/movie/") || path.contains("/show/"),
                        "www.netflix.com" => {
                            path.starts_with("/title/") || path.starts_with("/watch/")
                        }
                        "www.disneyplus.com" => {
                            path.starts_with("/browse/")
                                || path.starts_with("/movies/")
                                || path.starts_with("/series/")
                        }
                        "www.hulu.com" => {
                            path.starts_with("/movie/")
                                || path.starts_with("/series/")
                                || path.starts_with("/watch/")
                        }
                        "play.max.com" => path.starts_with("/movie/") || path.starts_with("/show/"),
                        "www.paramountplus.com" => {
                            path.starts_with("/movies/") || path.starts_with("/shows/")
                        }
                        "www.peacocktv.com" => path.starts_with("/watch/"),
                        "tv.youtube.com" => {
                            path.starts_with("/browse/") || path.starts_with("/watch/")
                        }
                        _ => false,
                    } {
                        return None;
                    }
                    u.set_query(None);
                    u.set_fragment(None);
                    Some(u.to_string())
                })?;
            seen.insert(label.clone());
            Some(Offer {
                label,
                url,
                expires,
            })
        })
        .take(24)
        .collect()
}
impl Directory {
    pub fn allows_preview(&self, url: &str) -> bool {
        artwork(url).is_some()
            && (self.rows.iter().any(|r| r.preview.as_deref() == Some(url))
                || self.panel.as_ref().is_some_and(|p| {
                    p.preview.as_deref() == Some(url)
                        || p.backdrop.as_deref() == Some(url)
                        || p.links.iter().any(|r| r.preview.as_deref() == Some(url))
                }))
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.metadata.is_some()
    }
    pub fn more(&self) -> bool {
        !self.busy() && (self.next.is_some() || self.meta_next.is_some())
    }
    pub fn load_more(&mut self) {
        if self.busy() {
            return;
        }
        let Some(owner) = self.owner.clone() else {
            return;
        };
        self.status.clear();
        if let Some(page) = self.next.take() {
            let query = self.query.clone();
            let request = owner.clone();
            let scope = match self.scope {
                Scope::Media(Shelf::Movies) => "movies",
                Scope::Media(Shelf::Series) => "tvShows",
                Scope::Media(Shelf::Music) => "music",
                _ => "all",
            };
            self.pending = Some(instance::run(async move {
                request.search(query, page, scope).await
            }));
        }
        if let Some(page) = self.meta_next.take() {
            let kind = self.scope.catalog();
            let q = self.query.clone();
            self.metadata = Some(instance::run(async move {
                if page == 1 {
                    #[cfg(target_family = "wasm")]
                    host::delay(360).await;
                    #[cfg(not(target_family = "wasm"))]
                    tokio::time::sleep(std::time::Duration::from_millis(360)).await;
                }
                if let Some(kind) = kind {
                    return owner.metadata(kind, q, page).await;
                }
                // All has a first page from each connected metadata index.
                // A single failed index must not hide other matches or tickets.
                let (movies, series, people) = futures_util::join!(
                    owner.metadata("movie", q.clone(), 1),
                    owner.metadata("series", q.clone(), 1),
                    owner.metadata("person", q, 1)
                );
                let rows = [movies, series, people]
                    .into_iter()
                    .flatten()
                    .flat_map(|(rows, _)| rows.into_iter().take(12))
                    .collect();
                Ok((rows, None))
            }));
        }
    }
    pub(super) fn merge(&mut self, rows: Vec<Tile>) {
        for tile in rows {
            let id = identity(&tile);
            if let Some(r) = self
                .rows
                .iter_mut()
                .find(|r| r.id == tile.id || id.is_some() && identity(r) == id)
            {
                if tile.plan.get("ticket").is_some() {
                    let old = std::mem::replace(r, tile);
                    r.preview = r.preview.take().or(old.preview);
                    if r.description.is_empty() {
                        r.description = old.description
                    }
                } else {
                    if tile.preview.is_some() {
                        r.preview = tile.preview
                    }
                    if r.description.is_empty() {
                        r.description = tile.description
                    }
                }
            } else {
                self.rows.push(tile)
            }
        }
    }
    pub(super) fn begin(owner: Owner, q: &str, scope: Scope) -> Self {
        let mut state = Self {
            owner: Some(owner),
            scope,
            query: q.into(),
            next: matches!(
                scope,
                Scope::All | Scope::Media(Shelf::Movies | Shelf::Series | Shelf::Music)
            )
            .then_some(1),
            meta_next: (scope == Scope::All || scope.catalog().is_some()).then_some(1),
            ..Default::default()
        };
        state.load_more();
        state
    }
}
impl Panel {
    pub(super) fn enrich(&mut self, record: CatalogRecord) {
        self.links = credits(&record);
        if let Some(r) = from_record(&record) {
            self.backdrop = record.backdrop.as_ref().and_then(|a| artwork(&a.url));
            self.preview = r.preview.or_else(|| self.preview.take());
            if !r.description.is_empty() {
                self.overview = r.description;
            }
            let mut info = record.genres.iter().take(3).cloned().collect::<Vec<_>>();
            if let Some(year) = record.year.filter(|y| (1000..=9999).contains(y)) {
                if matches!(record.id, Id::TmdbPerson(_)) {
                    info.push(format!("Born {year}"));
                } else {
                    info.push(year.to_string());
                }
            }
            info.push(r.source_title);
            self.byline = info.join("  ·  ");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_and_tickets_merge_by_type_and_provider_in_either_order() {
        let ticket = Uuid::from_u128(100);
        let response = json!({"page":2,"totalPages":4,"results":[{"id":Uuid::from_u128(45),
            "tmdbId":604,"title":"Sequel","year":"2003","overview":"","kind":"movie",
            "availability":"unknown","actions":[{"id":ticket,"label":"Request"}]}]});
        assert!(tiles(response.clone(), 1).is_err());
        let (rows, next) = tiles(response, 2).unwrap();
        assert_eq!(next, Some(3));
        let preview = "https://image.tmdb.org/t/p/w342/film.jpg";
        let meta = metadata(Id::TmdbMovie(604), "Sequel", Some(2003), "", Some(preview)).unwrap();
        for pages in [
            [vec![meta.clone()], rows.clone()],
            [rows.clone(), vec![meta.clone()]],
        ] {
            let mut dir = Directory::default();
            for page in pages {
                dir.merge(page)
            }
            dir.merge(vec![
                metadata(Id::TmdbSeries(604), "Sequel", None, "", None).unwrap(),
            ]);
            assert_eq!(dir.rows.len(), 2);
            assert!(dir.allows_preview(preview));
            assert_eq!(dir.rows[0].plan["ticket"], json!(ticket));
            assert!(dir.rows[1].plan["ticket"].is_null());
            assert!(!dir.allows_preview("https://image.tmdb.org/t/p/w342/other.jpg"));
            assert!(dir.rows.iter().all(|r| r.action == Action::Browse));
        }
    }
    #[test]
    fn expired_wrong_region_and_unrelated_links_never_get_actions() {
        let identity = json!({"kind":"movie","ids":[{"source":"tmdb","id":"603"}]});
        let mut response = json!({"schemaVersion":1,"country":"US","identity":identity,
            "offers":[{"identity":identity,"country":"US","service":{"name":"Netflix"},"accessType":"subscription",
             "evidence":{"regionVerified":true},"destinations":[{"kind":"title","url":"https://www.netflix.com/title/601?at=tracking"}]}]});
        let check = |r: &Value| destinations(r, "movie", "603", "US");
        assert_eq!(check(&response)[0].url, "https://www.netflix.com/title/601");
        assert!(destinations(&response, "series", "603", "US").is_empty());
        assert!(destinations(&response, "movie", "603", "GB").is_empty());
        response["offers"][0]["evidence"]["expiresAt"] = json!(1);
        assert!(check(&response).is_empty());
        response["offers"][0]["evidence"]["expiresAt"] = Value::Null;
        for url in [
            "https://www.netflix.com/login",
            "https://www.netflix.com.example.org/title/1",
            "https://127.0.0.1/title/1",
        ] {
            response["offers"][0]["destinations"][0]["url"] = json!(url);
            assert!(check(&response).is_empty());
        }
    }
    #[cfg(all(target_os = "linux", feature = "render-tests"))]
    #[cfg(all(feature = "render-tests", target_os = "linux"))]
    #[test]
    #[ignore = "WGPU, anonymous local catalog and public poster downloads"]
    fn live_search_credit_navigation() {
        use std::time::{Duration, Instant};
        assert!(std::env::var_os("BLUEFIN_RENDER_PUBLISHER").is_some());
        let origin = url::Url::parse(&std::env::var("BLUEFIN_TEST_CATALOG").unwrap()).unwrap();
        assert_eq!(origin.host_str(), Some("127.0.0.1"));
        let folder = std::path::PathBuf::from(std::env::var_os("BLUEFIN_RENDER_DIR").unwrap());
        let mut app = gpui::HeadlessAppContext::with_platform(
            gpui_platform::bench_text_system(),
            std::sync::Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        for (name, width, height, tv) in [("phone", 390., 844., false), ("tv", 1280., 720., true)] {
            let handle = app
                .open_window(size(px(width), px(height)), |window, cx| {
                    cx.new(|cx| {
                        let mut ui = Bluefin::new(window, cx);
                        ui.television = tv;
                        ui.appearance = Some(WindowAppearance::Dark);
                        ui.browse(Shelf::Search);
                        ui.library.session = Some(Session {
                            user: Uuid::nil(),
                            token: String::new(),
                            base: origin.clone(),
                        });
                        ui.preferences.country = "US".into();
                        ui.finder.scope = Scope::Media(Shelf::Movies);
                        ui.query = "The Matrix".into();
                        ui.searching = false;
                        ui.changed(cx);
                        ui
                    })
                })
                .unwrap();
            for step in ["results", "movie", "person", "back"] {
                let started = Instant::now();
                loop {
                    app.run_until_parked();
                    let _ = app.capture_screenshot(handle.into()).unwrap();
                    let ready =
                        handle
                            .update(&mut app, |ui, _, cx| {
                                ui.synchronize(cx);
                                !ui.requests.busy()
                                    && !ui.previews.loading()
                                    && (step == "results"
                                        || ui.requests.panel.as_ref().is_some_and(|p| {
                                            p.detail.is_none() && p.access.is_none()
                                        }))
                            })
                            .unwrap();
                    if ready {
                        break;
                    }
                    assert!(started.elapsed() < Duration::from_secs(30), "{name} {step}");
                    std::thread::sleep(Duration::from_millis(70));
                }
                app.capture_screenshot(handle.into())
                    .unwrap()
                    .save(folder.join(format!("catalog-{name}-{step}.png")))
                    .unwrap();
                handle
                    .update(&mut app, |ui, _, cx| {
                        if step == "results" {
                            let movie = ui
                                .results()
                                .into_iter()
                                .find(|t| identity(t) == Some(Id::TmdbMovie(603)))
                                .expect("movie in results")
                                .clone();
                            assert!(ui.artwork(&movie).is_some(), "missing movie poster");
                            ui.activate(movie, cx);
                        } else {
                            let panel = ui.requests.panel.as_ref().unwrap();
                            if step == "person" {
                                assert_eq!(ui.detail.as_ref().unwrap().title, "Keanu Reeves");
                                assert!(
                                    panel
                                        .links
                                        .iter()
                                        .any(|t| identity(t) == Some(Id::TmdbMovie(603)))
                                );
                                ui.request_key("back", cx);
                            } else {
                                assert_eq!(
                                    identity(ui.detail.as_ref().unwrap()),
                                    Some(Id::TmdbMovie(603))
                                );
                                assert!(!panel.offers.is_empty());
                                let backdrop =
                                    panel.backdrop.as_ref().expect("official movie backdrop");
                                assert!(
                                    ui.previews.image_url(backdrop).is_some(),
                                    "decoded wide artwork"
                                );
                                if step == "movie" {
                                    let index = panel
                                        .controls()
                                        .iter()
                                        .position(|s| s.starts_with("Keanu Reeves "))
                                        .expect("actor");
                                    for _ in 0..index {
                                        ui.request_key("down", cx);
                                    }
                                    ui.request_key("enter", cx);
                                }
                            }
                        }
                        ui.changed(cx);
                    })
                    .unwrap();
            }
        }
    }

    #[test]
    #[ignore = "anonymous catalog requests to an explicit local test origin"]
    fn live_film_person_film() {
        let origin = url::Url::parse(&std::env::var("BLUEFIN_TEST_CATALOG").unwrap()).unwrap();
        assert_eq!(origin.host_str(), Some("127.0.0.1"));
        let owner = Owner::Library(Session {
            user: Uuid::nil(),
            token: String::new(),
            base: origin,
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (rows, _) = owner
                    .metadata("movie", "The Matrix".into(), 1)
                    .await
                    .unwrap();
                let movie = rows
                    .iter()
                    .find(|r| identity(r) == Some(Id::TmdbMovie(603)))
                    .unwrap();
                assert!(movie.preview.is_some());
                let record = owner.detail(identity(movie).unwrap()).await.unwrap();
                let credits = credits(&record);
                let keanu = credits
                    .iter()
                    .find(|r| r.title == "Keanu Reeves")
                    .expect("cast member");
                assert!(keanu.subtitle.contains("Neo"));
                let person = owner.detail(identity(keanu).unwrap()).await.unwrap();
                assert!(
                    super::credits(&person)
                        .iter()
                        .any(|t| identity(t) == Some(record.id))
                );
                let offers = owner.offers(record.id, "US".into()).await.unwrap();
                assert!(!offers.is_empty());
                println!(
                    "{} titles, {} credits, {} related projects, {} exact handoffs",
                    rows.len(),
                    credits.len(),
                    person.credits.len(),
                    offers.len()
                );
            });
    }
}
