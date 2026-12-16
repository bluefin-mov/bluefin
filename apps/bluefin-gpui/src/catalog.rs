//! Source identities and permissions remain shared with every production host.
use bluefin_catalog::{
    free_libraries::{self as free, Request},
    public_live,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    Home,
    Movies,
    Music,
    Books,
    Audiobooks,
    Live,
    Guide,
    Search,
    Sources,
    Series,
    Collections,
    Sports,
    YouTube,
    Podcasts,
    Settings,
    More,
}
impl Shelf {
    pub fn title(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Movies => "Movies",
            Self::Music => "Music",
            Self::Books => "Books",
            Self::Audiobooks => "Audiobooks",
            Self::Live => "Explore live",
            Self::Guide => "Live TV",
            Self::Search => "Search",
            Self::Sources => "Sources",
            Self::Series => "TV Shows",
            Self::Collections => "Collections",
            Self::Settings => "Settings",
            Self::Sports => "Sports",
            Self::YouTube => "YouTube",
            Self::Podcasts => "Podcasts",
            Self::More => "More…",
        }
    }
}
pub const TABS: [Shelf; 14] = [
    Shelf::Home,
    Shelf::Movies,
    Shelf::Series,
    Shelf::Guide,
    Shelf::Music,
    Shelf::Sports,
    Shelf::Books,
    Shelf::Audiobooks,
    Shelf::Collections,
    Shelf::YouTube,
    Shelf::Podcasts,
    Shelf::Search,
    Shelf::Sources,
    Shelf::Settings,
];
pub fn ordered(saved: &[String]) -> Vec<Shelf> {
    let mut order = Vec::new();
    for tab in saved
        .iter()
        .filter_map(|name| match name.as_str() {
            // Previous releases kept the guide and channel browser in two tabs.
            "Guide" => Some(Shelf::Guide),
            _ => TABS.into_iter().find(|s| s.title() == name),
        })
        .chain(TABS)
    {
        if !order.contains(&tab) {
            order.push(tab);
        }
    }
    order
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    Read,
    Browse,
    Chapters,
    Open,
}
impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Read => "Read",
            Self::Browse => "Browse",
            Self::Chapters => "Chapters",
            Self::Open => "Open source",
        }
    }
}
#[derive(Clone)]
pub struct Tile {
    pub preview: Option<String>,
    pub id: String,
    pub title: String,
    pub credit: String,
    pub subtitle: String,
    pub description: String,
    pub source: String,
    pub source_title: String,
    pub source_url: String,
    pub category: String,
    pub parent: Option<String>,
    pub action: Action,
    pub shelf: Shelf,
    pub plan: Value,
    pub countries: Vec<String>,
}
#[derive(Clone, Default)]
pub struct Availability {
    pub enabled: bool,
    pub live: bool,
    pub directory: bool,
    pub region: String,
    pub country: String,
    pub sources: BTreeMap<String, bool>,
    pub hidden: Vec<String>,
    pub order: Vec<String>,
    pub top_bar: bool,
    pub favorites: BTreeSet<String>,
}
impl Availability {
    pub fn source_enabled(&self, id: &str) -> bool {
        self.enabled && self.sources.get(id).copied().unwrap_or(true)
    }
    pub fn permits(&self, t: &Tile) -> bool {
        (if t.shelf == Shelf::Live {
            self.live
        } else {
            self.source_enabled(&t.source)
        }) && (t.countries.is_empty() || t.countries.contains(&self.country))
            && !self.hidden.contains(&t.id)
            && !self.hidden.contains(&format!("{}|{}", t.source, t.id))
            && t.parent.as_ref().is_none_or(|parent| {
                !self.hidden.contains(parent)
                    && !self.hidden.contains(&format!("{}|{}", t.source, parent))
            })
    }
    pub fn book_request(&self, t: &Tile) -> Result<Value, String> {
        if t.action != Action::Read || !self.permits(t) {
            return Err("This book is unavailable with the current source choices.".into());
        }
        let input = json!({"operation":"freeLibraryReadText","sourceId":t.source,"itemId":t.id,"country":self.country,"enabled":true,"freeLibrariesEnabled":true});
        bluefin_catalog::free_books::prepare(&input).map_err(str::to_owned)?;
        Ok(input)
    }
}
pub fn load(settings: &Availability) -> Vec<Tile> {
    let mut items = vec![];
    for source in free::sources(Some(&settings.country)) {
        if !settings.source_enabled(&source.id) || !source.eligibility.eligible {
            continue;
        }
        let mut seen = BTreeSet::new();
        for record in free::reviewed_records(&source.id).unwrap_or_default() {
            let item = &record.item;
            let shelf = match item.kind.as_str() {
                "movie" | "episode" | "musicVideo" => Shelf::Movies,
                "audio" => Shelf::Music,
                "book" => Shelf::Books,
                "audiobook" => Shelf::Audiobooks,
                _ => continue,
            };
            // Complete text aliases share a publisher work; keep the reviewed edition first.
            if item.kind == "book" && !seen.insert(item.source_url.clone()) {
                continue;
            }
            let request = |action: &str| {
                Request::parse(
                    &json!({"operation":"freeLibraryPlan","sourceId":source.id,"itemId":item.id,"country":settings.country,"enabled":true,"freeLibrariesEnabled":true,"action":action}),
                )
            };
            let play = request("play")
                .ok()
                .and_then(|r| free::playback_plan(&r, &record).ok());
            let read = request("read")
                .ok()
                .and_then(|r| free::playback_plan(&r, &record).ok());
            let (action, plan) = if item.has_children {
                (Action::Chapters, Value::Null)
            } else if let Some(plan) = play.filter(|_| matches!(item.kind.as_str(), "movie" | "audio" | "audiobook" | "tvChannel")) {
                (Action::Play, json!(plan))
            } else if let Some(plan) = read.filter(|_| bluefin_catalog::free_books::prepare(&json!({"operation":"freeLibraryReadText","sourceId":source.id,"itemId":item.id,"country":settings.country,"enabled":true,"freeLibrariesEnabled":true})).is_ok()) {
                (Action::Read, json!(plan))
            } else if item.permitted_actions.iter().any(|a| a == "openSource") {
                (Action::Open, Value::Null)
            } else {
                continue;
            };
            let tile = Tile {
                preview: super::previews::approved(
                    &source.id,
                    &item.id,
                    item.artwork.as_ref().map(|art| art.url.as_str()),
                ),
                id: item.id.clone(),
                title: item.title.clone(),
                credit: item.artwork.as_ref().map_or_else(
                    || item.attribution.clone(),
                    |art| {
                        format!(
                            "{}\nArtwork: {} {}",
                            item.attribution, art.attribution, art.license_url
                        )
                    },
                ),
                subtitle: item.creator.clone(),
                description: item.description.clone(),
                source: source.id.clone(),
                source_title: source.title.clone(),
                source_url: item.source_url.clone(),
                category: match item.kind.as_str() {
                    "book" => "Text",
                    "audiobook" => "Audiobooks",
                    "audio" => "Tracks",
                    "episode" => "Episodes",
                    "musicVideo" => "Music videos",
                    _ => "Films",
                }
                .into(),
                parent: record.parent_id.clone(),
                action,
                shelf,
                plan,
                countries: item.allowed_countries.clone(),
            };
            if settings.permits(&tile) {
                items.push(tile);
            }
        }
    }
    if settings.live {
        for s in public_live::CHANNELS {
            let tile = Tile {
                preview: None,
                id: s.id.into(),
                title: s.name.into(),
                credit: s.credit.into(),
                subtitle: s.description.into(),
                description: s.description.into(),
                source: "public-live".into(),
                source_title: "Public broadcasters".into(),
                source_url: s.source_url.into(),
                category: if s.id.starts_with("public-live-rp") {
                    "Radio"
                } else {
                    "Television"
                }
                .into(),
                parent: None,
                action: Action::Play,
                shelf: Shelf::Live,
                plan: Value::Null,
                countries: vec![],
            };
            if settings.permits(&tile) {
                items.push(tile);
            }
        }
    }
    items.sort_by_key(|t| match t.shelf {
        Shelf::Movies => 0,
        Shelf::Music => 1,
        Shelf::Books => 2,
        Shelf::Audiobooks => 3,
        Shelf::Live => 4,
        _ => 5,
    });
    items
}
pub fn matches(tile: &Tile, shelf: Shelf, term: &str) -> bool {
    (shelf == Shelf::Home || shelf == Shelf::Search || shelf == tile.shelf)
        && term.split_whitespace().all(|part| {
            let needle = part.to_lowercase();
            [
                &tile.title,
                &tile.subtitle,
                &tile.source_title,
                &tile.category,
                &tile.description,
            ]
            .into_iter()
            .any(|s| s.to_lowercase().contains(&needle))
        })
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Featured,
    Title,
    Creator,
}
impl Sort {
    pub fn next(self) -> Self {
        match self {
            Self::Featured => Self::Title,
            Self::Title => Self::Creator,
            Self::Creator => Self::Featured,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Featured => "Featured",
            Self::Title => "Title A–Z",
            Self::Creator => "Creator A–Z",
        }
    }
}
pub fn results<'a>(
    items: &'a [Tile],
    shelf: Shelf,
    query: &str,
    category: &str,
    source: &str,
    parent: Option<(&str, &str)>,
    sort: Sort,
) -> Vec<&'a Tile> {
    let mut out: Vec<_> = items
        .iter()
        .filter(|t| {
            if let Some((provider, id)) = parent {
                return t.source == provider && t.parent.as_deref() == Some(id);
            }
            t.parent.is_none()
                && matches(t, shelf, query)
                && (category.is_empty() || t.category == category)
                && (source.is_empty() || t.source == source)
        })
        .collect();
    match sort {
        Sort::Featured => {}
        Sort::Title => out.sort_by_cached_key(|t| t.title.to_lowercase()),
        Sort::Creator => {
            out.sort_by_cached_key(|t| (t.subtitle.to_lowercase(), t.title.to_lowercase()))
        }
    }
    out
}
/// Split at UTF-8 boundaries, preserving every byte of the verified complete edition.
pub fn book_pages(text: &str) -> Vec<String> {
    let mut pages = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = rest.len().min(6000);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        if end < rest.len() {
            if let Some(line) = rest[..end].rfind('\n').filter(|p| *p > 3000) {
                end = line + 1;
            }
        }
        pages.push(rest[..end].into());
        rest = &rest[end..];
    }
    pages
}
#[cfg(test)]
mod tests {
    use super::*;
    fn available() -> Availability {
        Availability {
            enabled: true,
            live: true,
            country: "US".into(),
            ..Default::default()
        }
    }
    #[test]
    fn never_reveal_removed_disabled_or_wrong_territory() {
        assert!(load(&Availability::default()).is_empty());
        let mut p = available();
        p.hidden.push("blender|sample-bunny".into());
        p.sources.insert("incompetech".into(), false);
        p.hidden.push("librivox|book-253".into());
        let a = load(&p);
        assert!(a.iter().any(|t| t.id == "sintel"));
        assert!(a.iter().all(|t| t.source != "librivox"
            || t.id != "book-253" && t.parent.as_deref() != Some("book-253")));
        assert!(
            a.iter()
                .all(|t| t.id != "sample-bunny" && t.source != "incompetech")
        );
        p.country = "unselected".into();
        assert!(load(&p).iter().all(|t| t.countries.is_empty()));
    }
    #[test]
    fn search_sort_and_complete_books_keep_real_identities() {
        let p = available();
        let a = load(&p);
        let hits = results(
            &a,
            Shelf::Search,
            "bUnNy blender",
            "",
            "",
            None,
            Sort::Title,
        );
        let bunny = hits.iter().find(|t| t.id == "sample-bunny").unwrap();
        assert_eq!(bunny.plan["itemId"], "sample-bunny");
        assert!(
            hits.windows(2)
                .all(|w| w[0].title.to_lowercase() <= w[1].title.to_lowercase())
        );
        let books = results(&a, Shelf::Books, "", "Text", "", None, Sort::Title);
        assert!(books.len() >= 2);
        assert!(books.iter().filter(|t| t.action == Action::Read).count() >= 2);
        for book in books.iter().filter(|t| t.action == Action::Read) {
            assert!(p.book_request(book).is_ok());
        }
        let audio = a.iter().find(|t| t.action == Action::Chapters).unwrap();
        let chapters = results(
            &a,
            Shelf::Audiobooks,
            "",
            "",
            "",
            Some((&audio.source, &audio.id)),
            Sort::Featured,
        );
        assert!(!chapters.is_empty());
        assert!(
            chapters
                .iter()
                .all(|t| t.action == Action::Play && t.source == audio.source)
        );
        assert!(
            a.iter()
                .filter(|t| t.shelf != Shelf::Live && t.action == Action::Play)
                .all(|t| t.plan["streamUrl"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("https://")))
        );
    }
    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn every_play_button_has_a_native_playback_source() {
        for tile in load(&available())
            .iter()
            .filter(|t| t.action == Action::Play)
        {
            let source = if tile.shelf == Shelf::Live {
                bluefin_universal::public_playback::Source::live(&tile.id)
            } else {
                bluefin_universal::public_playback::Source::library(&tile.plan)
            };
            assert!(source.is_ok(), "{}: {:?}", tile.id, source.err());
        }
    }
    #[test]
    fn live_tv_opens_the_guide_and_migrates_old_tabs_once() {
        assert_eq!(ordered(&[])[3], Shelf::Guide);
        let order = ordered(&["Guide".into(), "Books".into(), "Live TV".into()]);
        assert_eq!(&order[..2], &[Shelf::Guide, Shelf::Books]);
        assert_eq!(order.iter().filter(|s| s.title() == "Live TV").count(), 1);
        assert!(order.contains(&Shelf::Audiobooks));
        assert_eq!(
            order,
            ordered(
                &order
                    .iter()
                    .map(|t| t.title().to_owned())
                    .collect::<Vec<_>>()
            )
        );
    }
    #[test]
    fn navigation_repairs_saved_order_and_complete_text_has_no_loss() {
        let order = ordered(&[
            "Books".into(),
            "Books".into(),
            "unknown".into(),
            "Search".into(),
        ]);
        assert_eq!(&order[..2], &[Shelf::Books, Shelf::Search]);
        assert_eq!(order.len(), TABS.len());
        let text = "🌊 été 日本語\n".repeat(2000);
        let pages = book_pages(&text);
        assert!(pages.len() > 1);
        assert_eq!(pages.concat(), text);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Programme {
    pub id: Option<uuid::Uuid>,
    pub channel_id: String,
    pub title: String,
    pub start: String,
    pub end: String,
    pub description: String,
}
/// Guide metadata can never supply a new channel or playback URL.
pub fn guide_response(value: &Value) -> Result<(Vec<Programme>, bool), String> {
    directory_guide(
        value,
        &["public-live-ebs".into(), "public-live-ebsplus".into()],
    )
}
pub fn directory_guide(
    value: &Value,
    allowed: &[String],
) -> Result<(Vec<Programme>, bool), String> {
    let err = "The broadcaster returned an invalid programme schedule.";
    if allowed.len() > 40 || allowed.iter().any(|id| !super::channels::is_public(id)) {
        return Err(err.into());
    }
    let rows = value["programs"]
        .as_array()
        .filter(|a| a.len() <= allowed.len() * 32)
        .ok_or(err)?;
    let unavailable = value["unavailableChannelIds"]
        .as_array()
        .filter(|a| a.len() <= allowed.len())
        .ok_or(err)?;
    if unavailable
        .iter()
        .any(|v| v.as_str().is_none_or(|id| !allowed.iter().any(|k| k == id)))
    {
        return Err(err.into());
    }
    let mut programs = Vec::new();
    let stamp = |v: &Value| -> Option<String> {
        let s = v.as_str()?;
        (s.len() == 24
            && s.is_ascii()
            && s.bytes().enumerate().all(|(i, c)| match i {
                4 | 7 => c == b'-',
                10 => c == b'T',
                13 | 16 => c == b':',
                19 => c == b'.',
                23 => c == b'Z',
                _ => c.is_ascii_digit(),
            }))
        .then(|| s.into())
    };
    for row in rows {
        let id = row["channelId"]
            .as_str()
            .filter(|id| allowed.iter().any(|k| k == id))
            .ok_or(err)?;
        let text = |key: &str, max: usize| {
            row[key]
                .as_str()
                .filter(|s| s.len() <= max && !s.chars().any(|c| c.is_control() && c != '\n'))
                .map(str::to_owned)
                .ok_or(err)
        };
        let start = stamp(&row["start"]).ok_or(err)?;
        let end = stamp(&row["end"]).ok_or(err)?;
        if end <= start
            || chrono::DateTime::parse_from_rfc3339(&start).is_err()
            || chrono::DateTime::parse_from_rfc3339(&end).is_err()
        {
            return Err(err.into());
        }
        let title = text("title", 880)?;
        if title.trim().is_empty() {
            return Err(err.into());
        }
        let description = text("description", 2600)?;
        programs.push(Programme {
            id: None,
            channel_id: id.into(),
            title,
            start,
            end,
            description,
        });
    }
    programs.sort_by(|a, b| (&a.channel_id, &a.start).cmp(&(&b.channel_id, &b.start)));
    Ok((programs, !unavailable.is_empty()))
}
#[cfg(test)]
#[test]
fn guide_accepts_only_known_channel_identities_and_safe_times() {
    let mut response = json!({"programs":[{"channelId":"public-live-ebs","title":"Press briefing","description":"Live from Brussels","start":"2026-12-15T10:00:00.000Z","end":"2026-12-15T11:00:00.000Z"}],"unavailableChannelIds":[]});
    assert_eq!(guide_response(&response).unwrap().0.len(), 1);
    response["programs"][0]["channelId"] = json!("https://other.invalid/stream");
    assert!(guide_response(&response).is_err());
    response["programs"][0]["channelId"] = json!("public-live-ebs");
    response["programs"][0]["start"] = json!("éééééééééééé");
    assert!(guide_response(&response).is_err());
}

/// Read the production web preference schema, rejecting damaged data before browsing.
#[cfg(any(target_family = "wasm", test))]
pub fn browser_preferences(
    raw: Option<&str>,
    live: Option<&str>,
    navigation: Option<&str>,
) -> Result<Availability, String> {
    let err = "Saved source preferences could not be read. Public libraries remain off.";
    let mut p = Availability {
        enabled: true,
        live: live != Some("false"),
        country: "unselected".into(),
        ..Default::default()
    };
    if let Some(raw) = raw {
        if raw.len() > 65536 {
            return Err(err.into());
        }
        let value: Value = serde_json::from_str(raw).map_err(|_| err)?;
        let object = value.as_object().ok_or(err)?;
        p.enabled = object
            .get("enabled")
            .map(|v| v.as_bool().ok_or(err))
            .transpose()?
            .unwrap_or(true);
        if let Some(country) = object.get("country").filter(|v| !v.is_null()) {
            let s = country.as_str().ok_or(err)?;
            if s != "unselected" && bluefin_catalog::CountryCode::parse(s).is_err() {
                return Err(err.into());
            }
            p.country = s.into();
        }
        if let Some(sources) = object.get("sourceOverrides") {
            let sources = sources.as_object().filter(|s| s.len() <= 128).ok_or(err)?;
            for (id, value) in sources {
                if id.is_empty()
                    || id.len() > 80
                    || !id
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                {
                    return Err(err.into());
                }
                p.sources.insert(id.clone(), value.as_bool().ok_or(err)?);
            }
        }
        if let Some(hidden) = object.get("removedItemIds") {
            for id in hidden.as_array().filter(|a| a.len() <= 2000).ok_or(err)? {
                let id = id
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 320 && !s.chars().any(char::is_control))
                    .ok_or(err)?;
                p.hidden.push(id.into());
            }
        }
    }
    // Navigation has no authority over content and can be safely repaired independently.
    p.order = navigation
        .filter(|raw| raw.len() <= 4096)
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    Ok(p)
}
#[cfg(test)]
#[test]
fn malformed_browser_preferences_never_enable_sources_or_forget_removals() {
    assert!(browser_preferences(Some("[]"), None, None).is_err());
    assert!(
        browser_preferences(
            Some(r#"{"sourceOverrides":{"gutenberg":"false"}}"#),
            None,
            None
        )
        .is_err()
    );
    assert!(browser_preferences(Some(r#"{"removedItemIds":[null]}"#), None, None).is_err());
    let p = browser_preferences(Some(r#"{"enabled":true,"country":"US","sourceOverrides":{"gutenberg":false},"removedItemIds":["blender|sample-bunny"]}"#), Some("false"), Some("broken")).unwrap();
    assert!(!p.live);
    assert!(!p.source_enabled("gutenberg"));
    assert!(
        load(&p)
            .iter()
            .all(|t| t.id != "sample-bunny" && t.source != "gutenberg")
    );
}

// Curate the reviewed editions by work. The IDs are publisher
// identities, including both spellings of the complete-text editions.
fn reading_shelf(t: &Tile) -> &'static str {
    if t.source == "gutenberg" {
        match t.id.split_once('-').map(|(_, id)| id) {
            Some("11" | "2701" | "1184" | "1259" | "1727" | "2160") => "Adventure & fantasy",
            Some("84" | "345" | "43" | "174" | "1952") => "Gothic & supernatural",
            Some("1661" | "2554" | "65238") => "Crime & mystery",
            Some("1513" | "100" | "49297") => "Shakespeare on stage",
            Some("1342" | "67979" | "1260" | "2641" | "64317" | "394") => "Love & society",
            Some("145" | "37106" | "98" | "2600") => "Family & historical fiction",
            Some("37683" | "2680" | "62383" | "78027" | "1232") => "Ideas & reference",
            _ => "More to read",
        }
    } else if t.source == "librivox" {
        "Unabridged classics"
    } else if t.shelf == Shelf::Audiobooks {
        "More to listen to"
    } else {
        "More to read"
    }
}

/// Work-level shelves never flatten audiobook children into unrelated titles.
pub fn shelves<'a>(tiles: &[&'a Tile], shelf: Shelf) -> Vec<(String, Vec<&'a Tile>)> {
    let mut groups: Vec<(String, Vec<&Tile>)> = Vec::new();
    for tile in tiles.iter().filter(|t| t.parent.is_none()) {
        let label = match shelf {
            Shelf::Home
                if matches!(
                    tile.source.as_str(),
                    super::instance::LIBRARY
                        | super::instance::DEVICE
                        | super::plex_source::SOURCE
                        | super::attached::SOURCE
                ) =>
            {
                tile.source_title.clone()
            }
            Shelf::Home if tile.shelf == Shelf::Live => "Live TV & radio".into(),
            Shelf::Home => tile.shelf.title().to_owned(),
            Shelf::Books | Shelf::Audiobooks => reading_shelf(tile).into(),
            Shelf::Live | Shelf::YouTube | Shelf::Podcasts => tile.category.clone(),
            _ => tile.source_title.clone(),
        };
        if let Some((_, rows)) = groups.iter_mut().find(|(name, _)| *name == label) {
            rows.push(tile);
        } else {
            groups.push((label, vec![tile]));
        }
    }
    groups
}
#[cfg(test)]
#[test]
fn shelves_group_works_and_keep_chapters_with_their_parent() {
    let items = load(&Availability {
        enabled: true,
        live: true,
        country: "US".into(),
        ..Default::default()
    });
    let tiles = results(&items, Shelf::Home, "", "", "", None, Sort::Featured);
    let groups = shelves(&tiles, Shelf::Home);
    assert_eq!(
        groups.iter().map(|(_, rows)| rows.len()).sum::<usize>(),
        tiles.len()
    );
    assert!(
        groups
            .iter()
            .all(|(_, rows)| rows.iter().all(|t| t.parent.is_none()))
    );
    let books = results(&items, Shelf::Books, "", "", "", None, Sort::Featured);
    let groups = shelves(&books, Shelf::Books);
    assert!(groups.len() >= 6);
    assert_eq!(
        groups.iter().map(|(_, rows)| rows.len()).sum::<usize>(),
        books.len()
    );
    assert!(groups.iter().any(|(name, rows)| name == "Crime & mystery"
        && rows.iter().any(|t| t.title.contains("Sherlock Holmes"))));
    assert!(books.iter().all(|t| t.category == "Text"));
    let audiobooks = results(&items, Shelf::Audiobooks, "", "", "", None, Sort::Featured);
    assert!(audiobooks.iter().all(|t| t.category == "Audiobooks"));
    let groups = shelves(&audiobooks, Shelf::Audiobooks);
    assert!(
        groups
            .iter()
            .any(|(name, rows)| name == "Unabridged classics"
                && rows.iter().all(|t| t.action == Action::Chapters))
    );
}

#[cfg(all(test, not(target_family = "wasm")))]
#[test]
#[ignore = "requires the reviewed publisher network"]
fn publisher_complete_edition_round_trip() {
    let p = Availability {
        enabled: true,
        country: "US".into(),
        ..Default::default()
    };
    let tile = load(&p)
        .into_iter()
        .find(|t| t.source == "gutenberg" && t.id == "book-11")
        .unwrap();
    let input = p.book_request(&tile).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let response = runtime
        .block_on(bluefin_catalog::free_books_http::FreeBookClient::new().read(&input))
        .unwrap();
    let complete = bluefin_catalog::free_books::complete_response(&input, &response).unwrap();
    let text = complete["text"].as_str().unwrap();
    assert_eq!(book_pages(text).concat(), text);
    assert!(text.contains("*** START OF THE PROJECT GUTENBERG EBOOK 11 ***"));
    assert!(text.contains("*** END OF THE PROJECT GUTENBERG EBOOK 11 ***"));
    eprintln!("Verified complete reviewed edition: {} bytes", text.len());
}
