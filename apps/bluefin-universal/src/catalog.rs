//! Account-owned catalog queries shared by the canvas and semantic browser UI.
use crate::protocol::{self, Item, Result, Session};
use serde_json::{Value, json};
use uuid::Uuid;

pub const PAGE_SIZE: usize = 60;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchScope {
    #[default]
    All,
    TvShows,
    Movies,
    Music,
    LiveTv,
}
impl SearchScope {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::TvShows,
        Self::Movies,
        Self::Music,
        Self::LiveTv,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::All => "All Media",
            Self::TvShows => "TV Shows",
            Self::Movies => "Movies",
            Self::Music => "Music",
            Self::LiveTv => "Live TV",
        }
    }
    pub fn types(self) -> &'static str {
        match self {
            Self::All => "",
            Self::TvShows => "Series,Season,Episode",
            Self::Movies => "Movie",
            Self::Music => "Audio,MusicAlbum,MusicArtist,MusicVideo,Playlist",
            Self::LiveTv => "TvChannel,LiveTvProgram",
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchFilters {
    pub scope: SearchScope,
    pub studio: Option<Uuid>,
    pub tag: String,
    pub collection: Option<Uuid>,
}
impl SearchFilters {
    pub fn active(&self) -> bool {
        self.studio.is_some() || !self.tag.is_empty() || self.collection.is_some()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facet {
    pub id: Uuid,
    pub name: String,
}
#[derive(Clone, Debug, Default)]
pub struct Facets {
    pub studios: Vec<Facet>,
    pub tags: Vec<String>,
    pub collections: Vec<Facet>,
    pub truncated: bool,
    pub warning: String,
}
#[derive(Clone, Debug)]
pub struct Request {
    pub path: String,
    pub query: Vec<(&'static str, String)>,
    pub canonical_season: Option<Uuid>,
}
impl Request {
    pub fn items(user: Uuid, types: &str, parent: Option<Uuid>) -> Self {
        let mut query = vec![
            ("UserId", user.to_string()),
            ("Recursive", "true".into()),
            (
                "Fields",
                "Overview,RunTimeTicks,SeriesName,SeriesId,SeasonId,ParentId,ProviderIds,CanDownload".into(),
            ),
        ];
        if types.split(',').any(|kind| matches!(kind, "Audio" | "MusicAlbum" | "MusicArtist" | "Playlist")) {
            if let Some((_, fields)) = query.iter_mut().find(|(key, _)| *key == "Fields") {
                fields.push_str(",Genres");
            }
        }
        if !types.is_empty() {
            query.push(("IncludeItemTypes", types.into()));
        }
        if let Some(parent) = parent {
            query.push(("ParentId", parent.to_string()));
        }
        Self {
            path: "Items".into(),
            query,
            canonical_season: None,
        }
    }
    pub fn children(user: Uuid, item: &Item) -> Self {
        if matches!(item.kind.as_str(), "Series" | "Season") {
            Self {
                path: format!(
                    "Shows/{}/{}",
                    item.id,
                    if item.kind == "Series" {
                        "Seasons"
                    } else {
                        "Episodes"
                    }
                ),
                query: vec![
                    ("UserId", user.to_string()),
                    (
                        "Fields",
                        "Overview,SeriesName,SeriesId,SeasonId,ParentId,ProviderIds,CanDownload"
                            .into(),
                    ),
                ],
                canonical_season: (item.kind == "Season").then_some(item.id),
            }
        } else if item.kind == "MusicArtist" {
            let mut request = Self::items(user, "MusicAlbum,Audio,MusicVideo", None);
            request.query.push(("ArtistIds", item.id.to_string()));
            request
        } else {
            let mut request = Self::items(
                user,
                match item.kind.as_str() {
                    "MusicAlbum" | "Playlist" => "Audio",
                    "BoxSet" => "Movie",
                    _ => "",
                },
                Some(item.id),
            );
            if item.kind == "BoxSet" {
                request
                    .query
                    .retain(|(key, _)| !matches!(*key, "SortBy" | "SortOrder"));
                request.query.extend([
                    ("SortBy", "PremiereDate,SortName".into()),
                    ("SortOrder", "Ascending".into()),
                ]);
            }
            request
        }
    }
    pub fn page_query(&self, start: usize) -> Vec<(&'static str, String)> {
        let mut query = self.query.clone();
        query.retain(|(key, _)| !matches!(*key, "Limit" | "StartIndex"));
        query.extend([
            ("Limit", PAGE_SIZE.to_string()),
            ("StartIndex", start.to_string()),
        ]);
        query
    }
}
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub items: Vec<Item>,
    pub next: usize,
    pub total: usize,
}
impl Page {
    pub fn more(&self) -> bool {
        self.next < self.total
    }
    pub fn append(&mut self, page: Self) {
        let mut seen: std::collections::HashSet<_> =
            self.items.iter().map(|item| item.id).collect();
        self.items
            .extend(page.items.into_iter().filter(|item| seen.insert(item.id)));
        self.next = page.next;
        self.total = page.total;
    }
    pub fn decode(value: Value, start: usize) -> Result<Self> {
        let total = value.get("TotalRecordCount").and_then(Value::as_u64);
        let items = protocol::items(value)?;
        let next = start.saturating_add(items.len());
        // Advance by rows consumed, not unique IDs. An empty page terminates a
        // stale total so the user cannot get stuck requesting the same page.
        let total = if items.is_empty() {
            next
        } else {
            total.map_or(next, |n| (n as usize).max(next))
        };
        Ok(Self { items, next, total })
    }
}
pub async fn page(session: &Session, request: &Request, start: usize) -> Result<Page> {
    let mut path = request.path.clone();
    let mut query = request.page_query(start);
    if let Some(season) = request.canonical_season {
        let series = crate::relationships::series(session, season)
            .await?
            .ok_or("This season has no visible series.")?;
        path = format!("Shows/{}/Episodes", series.id);
        query.push(("SeasonId", season.to_string()));
    }
    let mut value =
        protocol::request(&session.base, &session.token, "GET", &path, &query, None).await?;
    if path.starts_with("Shows/") && path.ends_with("/Seasons") {
        let rows = value["Items"]
            .as_array()
            .filter(|rows| rows.len() <= 4096)
            .ok_or("Invalid series seasons.")?;
        if value["TotalRecordCount"].as_u64() != Some(rows.len() as u64)
            || rows.iter().any(|row| row["Type"] != "Season")
        {
            return Err("The library did not return every ordered season.".into());
        }
        value = json!({"Items":rows.iter().skip(start).take(PAGE_SIZE).collect::<Vec<_>>(),"TotalRecordCount":rows.len()});
    }
    if path.starts_with("Shows/")
        || path.ends_with("/Collections")
        || request
            .query
            .iter()
            .any(|(key, _)| *key == "AnyProviderIdEquals")
    {
        let rows = value["Items"]
            .as_array()
            .ok_or("Invalid relationship page.")?;
        let total = value["TotalRecordCount"]
            .as_u64()
            .filter(|total| *total <= 1_000_000)
            .ok_or("Invalid relationship count.")?;
        if rows.len() > PAGE_SIZE
            || (rows.is_empty() && (start as u64) < total)
            || (!rows.is_empty() && (start + rows.len()) as u64 > total)
        {
            return Err("The library returned an incomplete relationship page.".into());
        }
    }
    Page::decode(value, start)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Library,
    Artists,
    Programs,
    Channels,
}
impl Lane {
    pub fn title(self) -> &'static str {
        match self {
            Self::Library => "Your library",
            Self::Artists => "Artists",
            Self::Programs => "On now and upcoming",
            Self::Channels => "Channels",
        }
    }
}
pub fn search_requests(user: Uuid, term: &str, filters: &SearchFilters) -> Vec<(Lane, Request)> {
    let mut lanes = vec![Lane::Library];
    if !filters.active() {
        match filters.scope {
            SearchScope::All => lanes.extend([Lane::Artists, Lane::Programs, Lane::Channels]),
            SearchScope::Music => lanes.push(Lane::Artists),
            SearchScope::LiveTv => lanes = vec![Lane::Programs, Lane::Channels],
            _ => {}
        }
    }
    lanes
        .into_iter()
        .map(|lane| {
            let mut request = Request::items(user, filters.scope.types(), filters.collection);
            if lane != Lane::Library {
                request.path = match lane {
                    Lane::Artists => "Artists",
                    Lane::Programs => "LiveTv/Programs",
                    Lane::Channels => "LiveTv/Channels",
                    _ => unreachable!(),
                }
                .into();
                request
                    .query
                    .retain(|(key, _)| !matches!(*key, "IncludeItemTypes" | "ParentId"));
                if lane == Lane::Programs {
                    request
                        .query
                        .push(("MinEndDate", chrono::Utc::now().to_rfc3339()));
                    request.query.push(("SortBy", "StartDate".into()));
                    request.query.push(("SortOrder", "Ascending".into()));
                    if let Some((_, fields)) =
                        request.query.iter_mut().find(|(key, _)| *key == "Fields")
                    {
                        fields.push_str(",ChannelInfo,Genres");
                    }
                }
            } else {
                if let Some(studio) = filters.studio {
                    request.query.push(("StudioIds", studio.to_string()));
                }
                if !filters.tag.is_empty() {
                    request.query.push(("Tags", filters.tag.clone()));
                }
            }
            if !term.trim().is_empty() {
                request
                    .query
                    .push(("SearchTerm", term.trim().chars().take(256).collect()));
            }
            (lane, request)
        })
        .collect()
}
#[derive(Clone, Debug)]
pub struct SearchShelf {
    pub lane: Lane,
    pub request: Request,
    pub page: Page,
    pub warning: String,
}
#[derive(Clone, Debug, Default)]
pub struct SearchResults {
    pub shelves: Vec<SearchShelf>,
}
pub async fn search(
    session: &Session,
    term: &str,
    filters: &SearchFilters,
) -> Result<SearchResults> {
    if term.trim().is_empty() && filters.scope == SearchScope::All && !filters.active() {
        return Ok(SearchResults::default());
    }
    let requests = search_requests(session.user, term, filters);
    let pages = futures_util::future::join_all(
        requests
            .iter()
            .map(|(_, request)| page(session, request, 0)),
    )
    .await;
    let mut shelves = vec![];
    for ((lane, request), result) in requests.into_iter().zip(pages) {
        let (page, warning) = match result {
            Ok(page) => (page, String::new()),
            Err(error) if access_denied(&error) => return Err(error),
            Err(_) => (Page::default(), "This source could not refresh.".into()),
        };
        shelves.push(SearchShelf {
            lane,
            request,
            page,
            warning,
        });
    }
    Ok(SearchResults { shelves })
}
fn access_denied(error: &str) -> bool {
    error.starts_with("Account access denied")
        || matches!(
            error,
            "The NAS did not authorize this request."
                | "This account does not have permission for this action."
        )
}
fn missing(error: &str) -> bool {
    matches!(
        error,
        "Server returned HTTP 404" | "The peer returned HTTP 404."
    )
}
fn facets_from_items(value: Value) -> Result<(Vec<Facet>, bool)> {
    let total = value["TotalRecordCount"].as_u64().unwrap_or(0);
    let items = protocol::items(value)?;
    let truncated = total > items.len() as u64;
    Ok((
        items
            .into_iter()
            .map(|item| Facet {
                id: item.id,
                name: item.name,
            })
            .collect(),
        truncated,
    ))
}
pub async fn facets(session: &Session) -> Result<Facets> {
    let user = session.user.to_string();
    let studio_query = [("UserId", user.clone()), ("Limit", "200".into())];
    let tags_query = [("UserId", user.clone())];
    let collection_query = [
        ("UserId", user),
        ("Recursive", "true".into()),
        ("IncludeItemTypes", "BoxSet".into()),
        ("Limit", "200".into()),
    ];
    let (studios, tags, collections) = futures_util::join!(
        protocol::request(
            &session.base,
            &session.token,
            "GET",
            "Studios",
            &studio_query,
            None
        ),
        protocol::request(
            &session.base,
            &session.token,
            "GET",
            "Items/Filters2",
            &tags_query,
            None
        ),
        protocol::request(
            &session.base,
            &session.token,
            "GET",
            "Items",
            &collection_query,
            None
        )
    );
    let mut result = Facets::default();
    for error in [&studios, &tags, &collections]
        .into_iter()
        .filter_map(|result| result.as_ref().err())
    {
        if access_denied(error) {
            return Err(error.clone());
        }
        result.warning = "Some refinement choices could not refresh.".into();
    }
    if let Ok(value) = studios {
        let (items, truncated) = facets_from_items(value)?;
        result.studios = items;
        result.truncated |= truncated;
    }
    if let Ok(value) = collections {
        let (items, truncated) = facets_from_items(value)?;
        result.collections = items;
        result.truncated |= truncated;
    }
    if let Ok(value) = tags {
        if let Some(tags) = value["Tags"].as_array() {
            result.truncated |= tags.len() > 512;
            result.tags = tags
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 512)
                .take(512)
                .map(str::to_owned)
                .collect();
        }
    }
    Ok(result)
}
#[derive(Clone, Debug, Default)]
pub struct Shelf {
    pub title: String,
    pub reason: String,
    pub items: Vec<Item>,
}
#[derive(Clone, Debug, Default)]
pub struct Home {
    pub shelves: Vec<Shelf>,
    pub featured: Option<Item>,
    pub history_generation: Option<u64>,
    pub warning: String,
}
fn new_recommendations(value: Value) -> Result<(Vec<Shelf>, Option<u64>)> {
    let generation = (value["searchHistorySupported"] == true)
        .then(|| value["searchHistoryGeneration"].as_u64())
        .flatten();
    let mut shelves = vec![];
    for shelf in value["recommendations"]
        .as_array()
        .ok_or("Invalid Home recommendations")?
        .iter()
        .take(4)
    {
        let title = shelf["title"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 720)
            .ok_or("Invalid Home section")?;
        shelves.push(Shelf {
            title: title.into(),
            reason: shelf["reason"].as_str().unwrap_or("").into(),
            items: protocol::items(shelf["items"].clone())?,
        });
    }
    Ok((shelves, generation))
}
fn legacy_recommendations(value: Value) -> Result<(Vec<Shelf>, Option<u64>)> {
    let mut shelves = vec![];
    for shelf in value
        .as_array()
        .ok_or("Invalid recommendations")?
        .iter()
        .take(4)
    {
        let prefix = match shelf["RecommendationType"].as_str().unwrap_or("") {
            "SimilarToRecentlyPlayed" => "Because you watched",
            "SimilarToLikedItem" => "Because you like",
            "HasDirectorFromRecentlyPlayed" => "More from",
            "HasActorFromRecentlyPlayed" => "More with",
            "HasLikedDirector" => "From a director you like:",
            "HasLikedActor" => "With an actor you like:",
            _ => continue,
        };
        let baseline = shelf["BaselineItemName"].as_str().unwrap_or("");
        if baseline.is_empty() {
            continue;
        }
        shelves.push(Shelf {
            title: format!(
                "{prefix} {}",
                baseline.chars().take(128).collect::<String>()
            ),
            reason: "watching".into(),
            items: protocol::items(shelf["Items"].clone())?,
        });
    }
    Ok((shelves, None))
}
async fn recommendations(session: &Session) -> Result<(Vec<Shelf>, Option<u64>)> {
    match protocol::request(
        &session.base,
        &session.token,
        "GET",
        "Bluefin/Home/Recommendations",
        &[],
        None,
    )
    .await
    {
        Ok(value) => new_recommendations(value),
        Err(error) if missing(&error) => legacy_recommendations(
            protocol::request(
                &session.base,
                &session.token,
                "GET",
                "Movies/Recommendations",
                &[
                    ("UserId", session.user.to_string()),
                    ("CategoryLimit", "4".into()),
                    ("ItemLimit", "12".into()),
                    (
                        "Fields",
                        "Overview,RunTimeTicks,SeriesName,SeriesId,SeasonId,ParentId,ProviderIds,CanDownload"
                            .into(),
                    ),
                ],
                None,
            )
            .await?,
        ),
        Err(error) => Err(error),
    }
}
pub async fn home(session: &Session) -> Result<Home> {
    home_with_progress(session, |_, _| {}).await
}

/// Deliver completed sections without waiting for the recommendation service.
/// The final response retains the canonical order, regardless of response time.
pub async fn home_with_progress(session: &Session, ready: impl Fn(&str, &[Item])) -> Result<Home> {
    async fn section(
        session: &Session,
        path: &str,
        query: &[(&str, String)],
        title: &str,
        ready: &impl Fn(&str, &[Item]),
    ) -> Result<Vec<Item>> {
        let read = || async {
            protocol::items(
                protocol::request(&session.base, &session.token, "GET", path, query, None).await?,
            )
        };
        let result = read().await;
        // A slow section used to disappear for the whole session if any
        // other request succeeded. Retry just that read, never a refusal.
        #[cfg(target_arch = "wasm32")]
        let result = if crate::mesh::is_mesh(&session.token)
            && result
                .as_ref()
                .is_err_and(|e| !access_denied(e) && !missing(e))
        {
            n0_future::time::sleep(std::time::Duration::from_millis(800)).await;
            read().await
        } else {
            result
        };
        // Even a section with no matches has finished. A retry belongs
        // to the same section and must not advance the count twice.
        if result.as_ref().is_err_and(|e| access_denied(e)) {
            return result;
        }
        ready(title, result.as_deref().unwrap_or(&[]));
        result
    }
    let user = session.user.to_string();
    let query = [
        ("Limit", "18".into()),
        (
            "Fields",
            "Overview,RunTimeTicks,SeriesName,SeriesId,SeasonId,ParentId,ProviderIds,CanDownload"
                .into(),
        ),
    ];
    let resume_path = format!("Users/{user}/Items/Resume");
    let latest_path = format!("Users/{user}/Items/Latest");
    let next_query = [
        ("UserId", user.clone()),
        ("Limit", "18".into()),
        (
            "Fields",
            "Overview,RunTimeTicks,SeriesName,SeriesId,SeasonId,ParentId,ProviderIds,CanDownload"
                .into(),
        ),
    ];
    let resume = section(session, &resume_path, &query, "Continue watching", &ready);
    let next = section(session, "Shows/NextUp", &next_query, "Up next", &ready);
    let latest = section(session, &latest_path, &query, "Recently added", &ready);
    let suggestions = recommendations(session);
    // The browser already has a warm authenticated connection from Users/Me.
    // Use it for the first visible shelf. Bound concurrent relay handshakes
    // and let the other reads reuse these connections.
    let (resume, next, latest, recommendations) =
        if cfg!(target_arch = "wasm32") && crate::mesh::is_mesh(&session.token) {
            // Start recommendations beside the first visible shelf, then
            // overlap the other two shelves. At most three catalog reads run,
            // leaving one ordinary slot for visible art and two for media.
            let shelves = async {
                let resume = resume.await;
                if let Err(e) = &resume
                    && access_denied(e)
                {
                    return Err(e.clone());
                }
                let (next, latest) = futures_util::join!(next, latest);
                Ok((resume, next, latest))
            };
            let (shelves, recommendations) = futures_util::try_join!(
                shelves, async { Ok::<_, String>(suggestions.await) }
            )?;
            let (resume, next, latest) = shelves;
            (resume, next, latest, recommendations)
        } else {
            futures_util::join!(resume, next, latest, suggestions)
        };
    let mut result = Home::default();
    for (title, value) in [
        ("Continue watching", resume),
        ("Up next", next),
        ("Recently added", latest),
    ] {
        match value {
            Ok(items) => result.shelves.push(Shelf {
                title: title.into(),
                items,
                ..Default::default()
            }),
            Err(error) if access_denied(&error) => return Err(error),
            Err(_) => result.warning = "Some Home sections could not refresh.".into(),
        }
    }
    match recommendations {
        Ok((shelves, generation)) => {
            result.history_generation = generation;
            let insert = result
                .shelves
                .iter()
                .position(|s| s.title == "Recently added")
                .unwrap_or(result.shelves.len());
            result.shelves.splice(insert..insert, shelves);
        }
        Err(error) if access_denied(&error) => return Err(error),
        Err(_) => result.warning = "Some Home sections could not refresh.".into(),
    }
    result.shelves.retain(|shelf| !shelf.items.is_empty());
    result.featured = result
        .shelves
        .iter()
        .find_map(|shelf| shelf.items.first())
        .cloned();
    Ok(result)
}
fn upcoming_program(item: &Item, now: chrono::DateTime<chrono::Utc>) -> bool {
    let instant = |value: &Option<String>| {
        value
            .as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    };
    matches!(item.kind.as_str(), "Program" | "LiveTvProgram")
        && !item.id.is_nil()
        && item
            .channel_id
            .is_some_and(|id| !id.is_nil() && id != item.id)
        && !item.name.trim().is_empty()
        && matches!((instant(&item.start_date),instant(&item.end_date)), (Some(a),Some(b)) if a<b && b>now)
}

// A broadcast is an airing, not a station. Several games can use the same
// station. Preserve the program ID for the DVR and the channel ID for tuning.
fn broadcast(entry: &Value) -> Option<Item> {
    let id = |key: &str| Uuid::parse_str(entry[key].as_str()?).ok();
    let field = |key: &str| {
        entry[key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.chars().take(512).collect::<String>())
    };
    Some(Item {
        id: id("item_id")?,
        channel_id: Some(id("channel_id")?),
        name: field("native_title")
            .or_else(|| field("title"))
            .or_else(|| {
                entry["event"]["name"]
                    .as_str()
                    .map(|s| s.chars().take(512).collect())
            })?,
        kind: "Program".into(),
        start_date: field("native_start").or_else(|| field("start")),
        end_date: field("native_end").or_else(|| field("end")),
        channel_name: field("channel_name"),
        signal_state: field("signal_state"),
        verified_until: entry["verified_until"].as_i64().filter(|_| entry["playback_verified"] == true),
        is_sports: Some(true),
        ..Default::default()
    })
}

pub async fn sports(session: &Session) -> Result<Page> {
    sports_at(session, None).await
}

fn sports_guide_request(
    user: Uuid,
    at: Option<chrono::DateTime<chrono::Utc>>,
    now: chrono::DateTime<chrono::Utc>,
) -> Request {
    let mut req = Request {
        path: "LiveTv/Programs".into(),
        canonical_season: None,
        query: vec![
            ("UserId", user.to_string()),
            ("MinEndDate", at.unwrap_or(now).max(now).to_rfc3339()),
            ("SortBy", "StartDate".into()),
            ("SortOrder", "Ascending".into()),
            ("Fields", "ChannelInfo,Overview,Genres".into()),
        ],
    };
    if let Some(at) = at {
        req.query.push((
            "MinStartDate",
            (at - chrono::Duration::hours(1)).to_rfc3339(),
        ));
        req.query.push((
            "MaxStartDate",
            (at + chrono::Duration::seconds(1)).to_rfc3339(),
        ));
    }
    // Exact game identity is matched by the caller. Local OTA guide entries
    // need not carry a sports category, so scan all channels in that window.
    if at.is_none() {
        req.query.push(("IsSports", "true".into()));
    }
    req
}

/// A game's guide window is independent of the first page of Sports.
pub async fn sports_at(
    session: &Session,
    at: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Page> {
    let now = chrono::Utc::now();
    let feed = protocol::request(
        &session.base,
        &session.token,
        "GET",
        "sports/api/v1/home",
        &[],
        None,
    )
    .await;
    let feed = match feed {
        Ok(v) => Some(v),
        Err(error) if access_denied(&error) => return Err(error),
        Err(_) => None,
    };
    // The guide includes episode titles (often the team names) and can page
    // beyond the Sports home window. Always keep the viewer on the request.
    let req = sports_guide_request(session.user, at, now);
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    let mut start = 0;
    let page_limit = if at.is_some() { 64 } else { 8 };
    for page_index in 0..page_limit {
        let part = match page(session, &req, start).await {
            Ok(p) => p,
            Err(error) if access_denied(&error) || feed.is_none() || at.is_some() => return Err(error),
            Err(_) => break,
        };
        let more = part.more();
        let previous = seen.len();
        start = part.next;
        for mut item in part.items {
            if (at.is_some() || item.is_sports != Some(false)) && upcoming_program(&item, now) && seen.insert(item.id)
            {
                item.is_sports = Some(true);
                items.push(item);
            }
        }
        if !more || previous == seen.len() {
            break;
        }
        if at.is_some() && page_index + 1 == page_limit {
            return Err("Could not check every connected guide listing. Refresh this game to try again.".into());
        }
    }
    if let Some(v) = feed.filter(|v| v["schema"] == 1 && v["presentation_only"] == true) {
        for entry in ["games", "local_broadcasts"]
            .into_iter()
            .flat_map(|key| v[key].as_array().into_iter().flatten())
            .take(400)
        {
            if let Some(item) = broadcast(entry) {
                if upcoming_program(&item, now) {
                    if seen.insert(item.id) {
                        items.push(item);
                    } else if item.signal_state.is_some()
                        && let Some(existing) = items.iter_mut().find(|existing| {
                            existing.id == item.id && existing.channel_id == item.channel_id
                        })
                    {
                        existing.signal_state = item.signal_state;
                        existing.verified_until = None;
                    }
                }
            }
        }
    }
    let total = items.len();
    Ok(Page {
        items,
        next: total,
        total,
    })
}

pub async fn record_search(
    session: &Session,
    generation: u64,
    query: &str,
    selected: Option<Uuid>,
) {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if !(2..=128).contains(&query.chars().count()) || query.chars().any(char::is_control) {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let occurred = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64);
    #[cfg(target_arch = "wasm32")]
    let occurred = js_sys::Date::now() as u64;
    let mut event = json!({"generation":generation, "query":query, "eventId":Uuid::new_v4(), "occurredAtUnixMs":occurred});
    if let Some(item) = selected {
        event["selectedItemId"] = json!(item);
    }
    // A stale generation is deliberately not retried after history is cleared.
    let _ = protocol::request(
        &session.base,
        &session.token,
        "POST",
        "Bluefin/Home/Searches",
        &[],
        Some(event),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn game_lookup_includes_ota_without_sports_tags_and_keeps_the_viewer_window() {
        let user = Uuid::from_u128(1);
        let now = chrono::Utc::now();
        let at = now + chrono::Duration::hours(3);
        let request = sports_guide_request(user, Some(at), now);
        assert_eq!(request.path, "LiveTv/Programs");
        assert!(!request.query.iter().any(|(key, _)| *key == "IsSports"));
        let fields: std::collections::HashMap<_, _> = request.query.into_iter().collect();
        assert_eq!(fields["UserId"], user.to_string());
        assert_eq!(fields["MinStartDate"], (at - chrono::Duration::hours(1)).to_rfc3339());
        assert_eq!(fields["MaxStartDate"], (at + chrono::Duration::seconds(1)).to_rfc3339());
        assert_eq!(fields["MinEndDate"], at.to_rfc3339());
        assert!(sports_guide_request(user, None, now).query.iter()
            .any(|(key, value)| *key == "IsSports" && value == "true"));
    }
    #[test]
    fn sports_signal_state_survives_the_home_bridge() {
        let value = json!({"item_id":Uuid::from_u128(1), "channel_id":Uuid::from_u128(2),
            "native_title":"Cup final", "kind":"UNKNOWN", "signal_state":"pending"});
        let row = broadcast(&value).unwrap();
        assert_eq!(row.signal_state.as_deref(), Some("pending"));
        assert_eq!(row.channel_id, Some(Uuid::from_u128(2)));
    }
    #[test]
    fn sports_airings_keep_separate_programs_on_one_channel() {
        let now = chrono::Utc::now();
        let row = |n| {
            serde_json::json!({"item_id":Uuid::from_u128(n).to_string(),"channel_id":Uuid::from_u128(8).to_string(),
            "native_title":"Cup final","channel_name":"Arena","native_start":now.to_rfc3339(),
            "native_end":(now+chrono::Duration::hours(1)).to_rfc3339()})
        };
        let first = broadcast(&row(1)).unwrap();
        let next = broadcast(&row(2)).unwrap();
        assert_ne!(first.id, next.id);
        assert_eq!(first.channel_id, next.channel_id);
        assert_eq!(first.channel_name.as_deref(), Some("Arena"));
        assert!(upcoming_program(&first, now));
        assert!(!upcoming_program(&first, now + chrono::Duration::hours(1)));
        assert!(!upcoming_program(&broadcast(&row(8)).unwrap(), now));
        let mut bad = row(3);
        bad["native_start"] = Value::Null;
        assert!(!upcoming_program(&broadcast(&bad).unwrap(), now));
        bad["channel_id"] = Value::Null;
        assert!(broadcast(&bad).is_none());
    }
    #[test]
    fn scopes_and_facets_are_applied_to_every_server_page() {
        let user = Uuid::from_u128(1);
        let studio = Uuid::from_u128(2);
        let collection = Uuid::from_u128(3);
        let filters = SearchFilters {
            scope: SearchScope::TvShows,
            studio: Some(studio),
            tag: "My service / favorites".into(),
            collection: Some(collection),
        };
        let requests = search_requests(user, "harbor", &filters);
        assert_eq!(requests.len(), 1);
        for offset in [0, 60, 120] {
            let query = requests[0].1.page_query(offset);
            for (key, value) in [
                ("SearchTerm", "harbor".to_owned()),
                ("IncludeItemTypes", "Series,Season,Episode".into()),
                ("StudioIds", studio.to_string()),
                ("ParentId", collection.to_string()),
                ("Tags", filters.tag.clone()),
                ("StartIndex", offset.to_string()),
            ] {
                assert!(query.contains(&(key, value)));
            }
        }
        let broad = search_requests(user, "harbor", &SearchFilters::default());
        assert_eq!(
            broad.iter().map(|(lane, _)| *lane).collect::<Vec<_>>(),
            [Lane::Library, Lane::Artists, Lane::Programs, Lane::Channels]
        );
        assert!(
            !broad[0]
                .1
                .query
                .iter()
                .any(|(key, _)| *key == "IncludeItemTypes")
        );
    }
    #[test]
    fn artist_navigation_uses_credits_and_preserves_them_across_pages() {
        let item = Item {
            id: Uuid::from_u128(7),
            kind: "MusicArtist".into(),
            ..Default::default()
        };
        let request = Request::children(Uuid::from_u128(1), &item);
        for start in [0, 60] {
            let query = request.page_query(start);
            assert!(query.contains(&("ArtistIds", item.id.to_string())));
            assert!(!query.iter().any(|(key, _)| *key == "ParentId"));
            assert!(query.contains(&("StartIndex", start.to_string())));
        }
    }
    #[test]
    fn duplicate_rows_advance_cursor_and_an_empty_page_stops() {
        let item = json!({"Id": Uuid::from_u128(1), "Name":"Real item", "Type":"Movie"});
        let mut page =
            Page::decode(json!({"Items":[item.clone()],"TotalRecordCount":3}), 0).unwrap();
        page.append(
            Page::decode(json!({"Items":[item.clone(),item],"TotalRecordCount":4}), 1).unwrap(),
        );
        assert_eq!((page.items.len(), page.next, page.total), (1, 3, 4));
        page.append(Page::decode(json!({"Items":[],"TotalRecordCount":4}), 3).unwrap());
        assert!(!page.more());
    }
    #[test]
    fn fallback_is_only_for_an_absent_extension() {
        assert!(missing("Server returned HTTP 404"));
        assert!(missing("The peer returned HTTP 404."));
        for error in [
            "Server returned HTTP 403",
            "Server returned HTTP 500",
            "Account access denied. Sign in again.",
            "Connection failed",
        ] {
            assert!(!missing(error));
        }
        let (shelves, generation) = new_recommendations(
            json!({"recommendations":[],"searchHistorySupported":true,"searchHistoryGeneration":7}),
        )
        .unwrap();
        assert!(shelves.is_empty());
        assert_eq!(generation, Some(7));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod http_tests {
    use super::*;
    #[test]
    fn home_publishes_a_real_shelf_before_recommendations_finish() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = url::Url::parse(&format!("http://{}/", server.server_addr())).unwrap();
        let (progress, published) = std::sync::mpsc::channel::<(String, usize)>();
        let worker = std::thread::spawn(move || {
            let mut suggestions = None;
            for _ in 0..4 {
                let request = server.recv_timeout(std::time::Duration::from_secs(5)).unwrap().unwrap();
                if request.url().starts_with("/Bluefin/Home/Recommendations") {
                    suggestions = Some(request);
                } else {
                    let row = json!({"Id":Uuid::from_u128(1),"Name":"Disposable movie","Type":"Movie"});
                    request.respond(tiny_http::Response::from_string(json!({"Items":[row]}).to_string())).unwrap();
                }
            }
            // Completion of a slow recommendation read cannot gate real cards.
            let (title, count) = published.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
            assert!(!title.is_empty());
            assert_eq!(count, 1);
            suggestions.unwrap().respond(tiny_http::Response::from_string(
                json!({"recommendations":[],"searchHistorySupported":false}).to_string())).unwrap();
        });
        let session = Session { base, token:"catalog-test".into(), user:Uuid::from_u128(1) };
        let result = tokio::runtime::Runtime::new().unwrap().block_on(home_with_progress(&session,
            move |title,items| { let _ = progress.send((title.to_owned(),items.len())); }));
        assert_eq!(result.unwrap().shelves.len(), 3);
        worker.join().unwrap();
    }

    #[test]
    fn only_http_404_retries_the_legacy_recommendation_route() {
        for status in [404, 403, 503] {
            let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
            let base = url::Url::parse(&format!("http://{}/", server.server_addr())).unwrap();
            let worker = std::thread::spawn(move || {
                let first = server
                    .recv_timeout(std::time::Duration::from_secs(3))
                    .unwrap()
                    .unwrap();
                assert_eq!(first.url(), "/Bluefin/Home/Recommendations");
                first.respond(tiny_http::Response::empty(status)).unwrap();
                if status == 404 {
                    let second = server
                        .recv_timeout(std::time::Duration::from_secs(3))
                        .unwrap()
                        .unwrap();
                    assert!(second.url().starts_with("/Movies/Recommendations?"));
                    assert!(
                        second
                            .headers()
                            .iter()
                            .any(|header| header.field.equiv("Authorization")
                                && header.value.as_str().contains(r#"Token="catalog-test""#))
                    );
                    second
                        .respond(tiny_http::Response::from_string("[]"))
                        .unwrap();
                }
            });
            let session = Session {
                base,
                token: "catalog-test".into(),
                user: Uuid::from_u128(1),
            };
            let result = tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(recommendations(&session));
            assert_eq!(result.is_ok(), status == 404);
            worker.join().unwrap();
        }
    }
}

#[cfg(test)]
mod public_live_asset_tests {
    #[test]
    fn browser_catalog_is_the_exact_released_portable_catalog() {
        let asset: serde_json::Value =
            serde_json::from_str(include_str!("../assets/public-live.json")).unwrap();
        assert_eq!(
            asset,
            bluefin_catalog::public_live::dispatch(
                &serde_json::json!({"operation": "publicLiveChannels"})
            )
            .unwrap()
        );
    }
}
