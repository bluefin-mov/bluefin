//! Source identities and permissions remain shared with every production host.
use bluefin_catalog::{
    free_libraries::{self as free, Request},
    public_live, public_resources,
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
    Games,
    YouTube,
    Podcasts,
    Radio,
    Settings,
    Remote,
    More,
}
impl Shelf {
    pub fn cinema(self) -> bool {
        matches!(self, Self::Movies | Self::Series)
    }

    // Only full titles belong on the two cinema landing pages. Standalone
    // episodes, clips and trailers remain available in Home and Search.
    pub fn accepts_title(self, tile: &Tile) -> bool {
        match self {
            Self::Movies => {
                tile.shelf == self
                    && matches!(
                        tile.category.as_str(),
                        "Film" | "Films" | "Movie" | "movie" | "Movies"
                    )
            }
            Self::Series => {
                tile.shelf == self
                    && (super::series::direct(tile)
                        || matches!(
                            tile.category.as_str(),
                            "Series" | "series" | "show" | "TV Shows"
                        ))
            }
            Self::Search | Self::Home => true,
            _ => self == tile.shelf,
        }
    }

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
            Self::Remote => "Remote",
            Self::Settings => "Settings",
            Self::Sports => "Sports",
            Self::Games => "Games",
            Self::YouTube => "YouTube",
            Self::Podcasts => "Podcasts",
            Self::Radio => "Radio",
            Self::More => "More…",
        }
    }
}
pub const TABS: [Shelf; 17] = [
    Shelf::Home,
    Shelf::Movies,
    Shelf::Series,
    Shelf::Guide,
    Shelf::Music,
    Shelf::Sports,
    Shelf::Games,
    Shelf::Books,
    Shelf::Audiobooks,
    Shelf::Collections,
    Shelf::YouTube,
    Shelf::Podcasts,
    Shelf::Radio,
    Shelf::Search,
    Shelf::Sources,
    Shelf::Remote,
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
    // Prior profiles saved the complete section list. New destinations
    // would otherwise land below Settings, invisible on an upgraded TV.
    // Keep every existing pair in order and respect an explicit Games move.
    if !saved.iter().any(|name| name == Shelf::Games.title()) {
        order.retain(|s| *s != Shelf::Games);
        let after_sports = order.iter().position(|s| *s == Shelf::Sports).unwrap() + 1;
        order.insert(after_sports.min(6), Shelf::Games);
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
/// A preference for the next playback. Automatic decisions are never persisted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RoomMode {
    #[default]
    Auto,
    On,
    Off,
}

impl RoomMode {
    pub const MODES: [Self; 3] = [Self::Auto, Self::On, Self::Off];

    pub fn parse(value: Option<&str>) -> Self {
        match value {
            Some("on") => Self::On,
            Some("off") => Self::Off,
            _ => Self::Auto,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::On => "on",
            Self::Off => "off",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::On => "Always On",
            Self::Off => "Off",
        }
    }

    pub fn use_rooms(self, ready: impl FnOnce() -> bool) -> bool {
        match self {
            Self::Auto => ready(),
            Self::On => true,
            Self::Off => false,
        }
    }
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
    pub glass: bool,
    pub(crate) rooms: RoomMode,
    pub skip_holidays: bool,
    pub podcast_follows: BTreeSet<String>,
    pub favorites: BTreeSet<String>,
}
// Public web defaults are separate from signed-in libraries and personal files.
// A new feed or a saved preference must never expand the starter catalog.
pub(super) fn web_source(id: &str) -> bool {
    matches!(id, "blender" | "commons" | "incompetech" | "ccmixter" | "loc" | "librivox" | "gutenberg")
}

fn web_starter(source: &str, item: &str, license: &str, country: &str) -> bool {
    match source {
        "blender" => matches!(item, "sample-bunny" | "sintel") && license == "CC BY 3.0",
        "commons" => item == "commons-spring" && license == "CC BY 4.0",
        "incompetech" => license == "CC BY 4.0",
        "ccmixter" => license.starts_with("CC BY "),
        "loc" => country == "US" && matches!(item, "film-2023602025" | "film-00694220"),
        "librivox" | "gutenberg" => country == "US",
        _ => false,
    }
}

impl Availability {
    pub fn source_enabled(&self, id: &str) -> bool {
        self.enabled && self.sources.get(id).copied().unwrap_or(true)
    }
    pub fn permits(&self, t: &Tile) -> bool {
        (if t.shelf == Shelf::Live {
            self.live && (t.source != "broadcasters" || (self.source_enabled(&t.source)
                && (t.id != "retro-tv" || self.country == "US")))
        } else {
            self.source_enabled(&t.source)
        }) && (t.countries.is_empty() || t.countries.contains(&self.country))
            && (self.hidden.is_empty() || {
                let visible = |id: &str| {
                    !self.hidden.iter().any(|key| {
                        key == id || key.strip_prefix(&t.source).and_then(|s| s.strip_prefix('|')) == Some(id)
                    })
                };
                visible(&t.id) && t.parent.as_deref().is_none_or(visible)
            })
    }
    #[cfg(any(test, target_family = "wasm"))]
    pub(super) fn download(&self, t: &Tile) -> Option<free::Plan> {
        if !self.permits(t) || !matches!(t.action, Action::Play | Action::Read) {
            return None;
        }
        let request = Request::parse(&json!({"operation":"freeLibraryPlan", "action":"download",
            "sourceId":t.source,"itemId":t.id,"country":self.country,"enabled":true,"freeLibrariesEnabled":true})).ok()?;
        let record = free::reviewed_records(&t.source)
            .ok()?
            .into_iter()
            .find(|r| r.item.id == t.id)?;
        let plan = free::playback_plan(&request, &record).ok()?;
        (plan.stream_url.starts_with("https://") && t.plan["streamUrl"] == plan.stream_url)
            .then_some(plan)
    }

    pub fn book_request(&self, t: &Tile) -> Result<Value, String> {
        if t.action != Action::Read
            || t.shelf != Shelf::Books
            || !self.permits(t)
            || !fits_reader(&t.id)
        {
            return Err("This book is unavailable with the current source choices.".into());
        }
        let mut input = json!({"operation":"freeLibraryReadText","sourceId":t.source,"itemId":t.id,"country":self.country,"enabled":true,"freeLibrariesEnabled":true});
        match (t.source.as_str(), t.parent.as_deref()) {
            ("gutenberg", None) if t.id.starts_with("book-") => {
                bluefin_catalog::free_books::prepare(&input)?;
            }
            ("gutenberg", None) => {
                input = book_resource(input);
                let request = public_resources::Request::parse(&input)?;
                let selection = public_resources::Selection::from_plan(request, &t.plan)?;
                if selection.mime() != "text/plain" {
                    return Err("This edition needs its publisher’s reader.".into());
                }
            }
            (super::editions::ARCHIVE, None) => {
                input = json!({"operation":"freeLibraryBrowse","sourceId":t.source,
                    "parentItemId":t.id,"country":self.country,"enabled":true,"freeLibrariesEnabled":true});
                Request::parse(&input)?;
            }
            (super::editions::ARCHIVE, Some(parent))
                if t.id.split_once(':').is_some_and(|(work, _)| work == parent) =>
            {
                input = book_resource(input);
                public_resources::Request::parse(&input)?;
            }
            _ => return Err("Choose an available text edition.".into()),
        }
        Ok(input)
    }

    pub fn book_text(&self, tile: &Tile, response: &Value) -> Result<String, String> {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if tile.source == super::browser_files::SOURCE && tile.shelf == Shelf::Books {
            return response.as_str().map(str::to_owned).ok_or_else(|| "Missing local text.".into());
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if tile.source == "stories" && tile.shelf == Shelf::Books && self.permits(tile)
            && let Some(text) = super::starter::book(&tile.id) && response.as_str() == Some(text) {
            return Ok(format!("{}\n\n{}\n{}\n\n{}",tile.title,tile.credit,tile.source_url,text));
        }
        let input = self.book_request(tile)?;
        // Even when a native bridge transported a fixed edition as a resource,
        // reverify its catalog digest, length and publisher markers here.
        let mut verified = if input["operation"] == "freeLibraryReadText" {
            bluefin_catalog::free_books::complete_response(&input, response)?
        } else {
            public_resources::complete_response(&input, response)?
        };
        if verified["mimeType"] != "text/plain" || verified["item"] != tile.plan["item"] {
            return Err("The publisher returned a different edition.".into());
        }
        let Value::String(text) = verified["text"].take() else {
            return Err("The complete book text is missing.".into());
        };
        if text.trim().is_empty()
            || tile
                .id
                .strip_prefix("ebook-")
                .is_some_and(|number| !complete_gutenberg_text(&text, number))
        {
            return Err("The publisher did not return the complete selected book.".into());
        }
        Ok(text)
    }
}

// Older editions (including Sherlock Holmes) put the ID in the preamble
// and repeat the title, sometimes over two lines, in their start/end markers.
fn complete_gutenberg_text(text: &str, number: &str) -> bool {
    let Some((preamble, rest)) = text.split_once("*** START OF THE PROJECT GUTENBERG EBOOK ")
    else {
        return false;
    };
    let Some((marker, rest)) = rest.split_once(" ***") else {
        return false;
    };
    !marker.is_empty()
        && marker.len() <= 512
        && (marker == number
            || (marker.chars().any(char::is_alphabetic)
                && preamble.contains(&format!("[eBook #{number}]"))))
        && rest
            .rsplit_once(&format!(
                "*** END OF THE PROJECT GUTENBERG EBOOK {marker} ***"
            ))
            .is_some_and(|(body, _)| !body.trim().is_empty())
}

/// The native WebKit and Android bridges accept anonymous public document
/// reads for both types of Gutenberg ID. They never take a caller-supplied URL.
pub(super) fn book_resource(mut input: Value) -> Value {
    input["operation"] = "freeLibraryResource".into();
    input["action"] = "read".into();
    input
}

// The largest texts in the bundled Gutenberg page, measured on the publisher
// mirror. Don't advertise a reader action for a known oversize book. Actual
// lengths are always checked again by the transport and decoder.
fn fits_reader(id: &str) -> bool {
    let bytes = match id {
        "ebook-100" => 5_422_721,
        "ebook-62383" => 5_141_779,
        "ebook-2600" => 3_359_405,
        "ebook-1184" => 2_704_417,
        "ebook-37683" => 2_231_277,
        _ => return true,
    };
    let limit = if cfg!(target_family = "wasm")
        && super::pairing::native_handoff()
        && !super::attached::available()
    {
        2 * 1024 * 1024
    } else {
        public_resources::MAX_TEXT_BYTES
    };
    bytes <= limit
}

fn public_shelf(kind: &str) -> Option<Shelf> {
    Some(match kind {
        "movie" => Shelf::Movies,
        "episode" => Shelf::Series,
        "audio" | "musicVideo" => Shelf::Music,
        "book" => Shelf::Books,
        "audiobook" => Shelf::Audiobooks,
        _ => return None,
    })
}

// The reviewed channel labels its entire feed as movies. Keep the teaser,
// production diaries and drawing showcase in Home and Search by exact ID.
// Never infer the type of a viewer's media from its filename.
fn film_extra(source: &str, id: &str) -> bool {
    source == "blender"
        && matches!(
            id,
            "video-7ad3cbee-fe5f-41c2-93ea-b108986939f4"
                | "video-6a12c7a4-6c0f-46db-a5fd-e212a83661f8"
                | "video-515fa4ff-7038-42a3-9e1b-ef7154bd7398"
                | "video-3eb93cab-79a2-4fd5-a636-d42e5c59ddea"
                | "video-c163ae1a-0bb4-4a91-bd66-e14e131e07bb"
                | "video-d06afb85-ecea-4df6-be75-005a7954a93c"
        )
}

#[test]
fn public_videos_are_sorted_by_media_kind() {
    assert_eq!(public_shelf("movie"), Some(Shelf::Movies));
    assert_eq!(public_shelf("episode"), Some(Shelf::Series));
    assert_eq!(public_shelf("musicVideo"), Some(Shelf::Music));
    assert_eq!(public_shelf("unknown"), None);
}

#[test]
fn browser_starter_is_closed_to_unreviewed_feeds_and_countries() {
    let mut sources = BTreeSet::new();
    for source in free::sources(Some("US")) {
        for record in free::reviewed_records(&source.id).unwrap_or_default() {
            let item = &record.item;
            let allowed = |country| web_starter(&source.id, &item.id, &item.license.name, country);
            if allowed("US") {
                assert!(web_source(&source.id));
                sources.insert(source.id.clone());
                if matches!(source.id.as_str(), "librivox" | "gutenberg" | "loc") {
                    assert!(!allowed("") && !allowed("DE"));
                }
            }
        }
    }
    assert_eq!(sources, ["blender", "commons", "incompetech", "ccmixter", "loc",
        "librivox", "gutenberg"].map(str::to_owned).into());
    assert!(!web_starter("unknown", "sintel", "CC BY 3.0", "US"));
    assert!(!web_starter("blender", "sintel", "unverified", "US"));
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
            if cfg!(all(target_family = "wasm", feature = "static-site"))
                && !web_starter(&source.id, &item.id, &item.license.name, &settings.country)
            {
                continue;
            }
            let Some(shelf) = public_shelf(&item.kind) else {
                continue;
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
            } else if let Some(plan) = play.filter(|_| {
                matches!(
                    item.kind.as_str(),
                    "movie" | "audio" | "audiobook" | "tvChannel"
                )
            }) {
                (Action::Play, json!(plan))
            } else if let Some(plan) = read.filter(|plan| {
                shelf == Shelf::Books
                    && source.id == "gutenberg"
                    && plan.mime_type.as_deref() == Some("text/plain")
                    && fits_reader(&item.id)
            }) {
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
                credit: if !cfg!(all(target_family = "wasm", feature = "static-site")) && item.source_id == "loc" && item.id == "film-2023602025" {
                    format!(
                        "{}\nTheatrical poster © 1953 RKO Radio Pictures Inc. U.S. public domain. Scan via Wikimedia Commons.",
                        item.attribution
                    )
                } else {
                    item.artwork.as_ref().map_or_else(
                        || item.attribution.clone(),
                        |art| {
                            format!(
                                "{}\nArtwork: {} {}",
                                item.attribution, art.attribution, art.license_url
                            )
                        },
                    )
                },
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
                    _ if film_extra(&source.id, &item.id) => "Film extras",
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
    if settings.live && !cfg!(all(target_family = "wasm", feature = "static-site")) {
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
    #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
    super::series::extend(&mut items, settings);
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    super::starter::extend(&mut items, settings);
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
    shelf.accepts_title(tile)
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
        let mut counts = (0, 0);
        for book in books.iter().filter(|t| t.action == Action::Read) {
            let input = p.book_request(book).unwrap();
            match input["operation"].as_str() {
                Some("freeLibraryReadText") => counts.0 += 1,
                Some("freeLibraryResource") => counts.1 += 1,
                _ => panic!("invalid book operation"),
            }
            let bridge = book_resource(input);
            assert_eq!(bridge["action"], "read");
            assert!(public_resources::Request::parse(&bridge).is_ok());
        }
        assert_eq!(counts, (2, 28));
        for id in ["ebook-100", "ebook-62383"] {
            let book = books.iter().find(|t| t.id == id).unwrap();
            assert_eq!(book.action, Action::Open);
            assert!(p.book_request(book).is_err());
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
    #[test]
    fn book_completion_checks_current_rights_identity_and_integrity() {
        let mut p = available();
        let items = load(&p);
        let book = |id| {
            items
                .iter()
                .find(|t| t.id == id && t.source == "gutenberg")
                .unwrap()
        };
        let response = |tile: &Tile, number: &str| {
            let input = book_resource(p.book_request(tile).unwrap());
            let selected = public_resources::Selection::from_plan(
                public_resources::Request::parse(&input).unwrap(),
                &tile.plan,
            )
            .unwrap();
            let text = format!(
                "*** START OF THE PROJECT GUTENBERG EBOOK {number} ***\nTest page.\n*** END OF THE PROJECT GUTENBERG EBOOK {number} ***"
            );
            selected.complete(text.as_bytes(), "text/plain").unwrap()
        };
        let tile = book("ebook-84");
        let good = response(tile, "84");
        assert!(p.book_text(tile, &good).unwrap().contains("Test page."));
        assert!(p.book_text(tile, &response(tile, "11")).is_err());
        assert!(p.book_text(book("ebook-345"), &good).is_err());
        let fixed = book("book-11");
        assert!(p.book_text(fixed, &response(fixed, "11")).is_err());
        for (field, value) in [
            ("text", json!("partial")),
            ("byteCount", json!(1)),
            ("contentSha256", json!("changed")),
        ] {
            let mut altered = good.clone();
            altered[field] = value;
            assert!(p.book_text(tile, &altered).is_err());
        }
        let mut altered = good.clone();
        altered["item"]["title"] = json!("Another edition");
        assert!(p.book_text(tile, &altered).is_err());
        p.hidden.push("gutenberg|ebook-84".into());
        assert!(p.book_text(tile, &good).is_err());
        p.hidden.clear();
        p.sources.insert("gutenberg".into(), false);
        assert!(p.book_text(tile, &good).is_err());
        p.sources.clear();
        p.country = "unselected".into();
        assert!(p.book_text(tile, &good).is_err());
        p.country = "US".into();
        p.enabled = false;
        assert!(p.book_text(tile, &good).is_err());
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
    fn games_reaches_existing_tv_layouts_and_respects_reordering() {
        let mut old: Vec<_> = TABS.into_iter().filter(|s| *s != Shelf::Games).collect();
        old.rotate_right(3);
        let names = |tabs: &[Shelf]| tabs.iter().map(|s| s.title().to_owned()).collect::<Vec<_>>();
        let mut updated = ordered(&names(&old));
        assert_eq!(updated.remove(6), Shelf::Games);
        assert_eq!(updated, old);
        old.push(Shelf::Games);
        assert_eq!(ordered(&names(&old)), old);
    }
    #[test]
    fn navigation_repairs_saved_order() {
        let order = ordered(&[
            "Books".into(),
            "Books".into(),
            "unknown".into(),
            "Search".into(),
        ]);
        assert_eq!(&order[..2], &[Shelf::Books, Shelf::Search]);
        assert_eq!(order.len(), TABS.len());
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
    } else if t.shelf == Shelf::Books && t.action == Action::Read {
        "Read in Bluefin"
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
    let mut positions = std::collections::HashMap::new();
    for tile in tiles.iter().filter(|t| t.parent.is_none()) {
        let label: &str = match shelf {
            _ if matches!(
                tile.source.as_str(),
                super::requests::SOURCE | "apple-books"
            ) =>
            {
                &tile.source_title
            }
            Shelf::Home
                if matches!(
                    tile.source.as_str(),
                    super::instance::LIBRARY
                        | super::instance::DEVICE
                        | super::plex_source::SOURCE
                        | super::attached::SOURCE
                ) =>
            {
                &tile.source_title
            }
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Shelf::Home if tile.source == super::browser_files::SOURCE => &tile.source_title,
            Shelf::Home if tile.shelf == Shelf::Live => "Live TV & radio",
            Shelf::Movies | Shelf::Series
                if (tile.category == "Films" && tile.action == Action::Play)
                    || super::series::direct(tile) =>
            {
                shelf.title()
            }
            Shelf::Home if tile.shelf == Shelf::Movies && tile.action == Action::Open => {
                "Film extras"
            }
            Shelf::Home => tile.shelf.title(),
            Shelf::Music => match tile.category.as_str() {
                "MusicArtist" => "Artists",
                "MusicAlbum" => "Albums",
                "MusicVideo" => "Music videos",
                "Playlist" => "Playlists",
                _ => &tile.source_title,
            },
            Shelf::Books | Shelf::Audiobooks => reading_shelf(tile),
            Shelf::Live | Shelf::YouTube | Shelf::Podcasts => &tile.category,
            _ => &tile.source_title,
        };
        let index = *positions.entry(label).or_insert_with(|| {
            groups.push((label.to_owned(), Vec::new()));
            groups.len() - 1
        });
        groups[index].1.push(tile);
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
    assert_eq!(p.book_text(&tile, &response).unwrap(), text);
    assert!(text.contains("*** START OF THE PROJECT GUTENBERG EBOOK 11 ***"));
    assert!(text.contains("*** END OF THE PROJECT GUTENBERG EBOOK 11 ***"));
    eprintln!("Verified complete reviewed edition: {} bytes", text.len());
}

#[cfg(all(test, not(target_family = "wasm")))]
#[test]
#[ignore = "downloads every readable edition with the phone bridge’s public document operation"]
fn publisher_complete_books_as_public_resources() {
    let p = Availability {
        enabled: true,
        country: "US".into(),
        ..Default::default()
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let client = bluefin_catalog::public_resources_http::PublicResourceClient::new();
    let mut count = 0;
    for tile in load(&p).iter().filter(|t| t.action == Action::Read) {
        let input = book_resource(p.book_request(tile).unwrap());
        let response = runtime
            .block_on(client.read(&input))
            .unwrap_or_else(|e| panic!("{} {e}", tile.id));
        let text = p
            .book_text(tile, &response)
            .unwrap_or_else(|e| panic!("{} {e}", tile.id));
        assert_eq!(text.len(), response["byteCount"].as_u64().unwrap() as usize);
        eprintln!("{} verified {} bytes", tile.id, text.len());
        count += 1;
    }
    assert_eq!(count, 30);
}

#[test]
fn downloads_require_a_fresh_publisher_grant_and_the_original_resource() {
    let mut p = Availability {
        enabled: true,
        country: "US".into(),
        ..Default::default()
    };
    let mut item = load(&p)
        .into_iter()
        .find(|t| t.shelf == Shelf::Movies && p.download(t).is_some())
        .unwrap();
    let url = p.download(&item).unwrap().stream_url;
    assert_eq!(item.plan["streamUrl"], url);
    p.hidden.push(item.id.clone());
    assert!(p.download(&item).is_none());
    p.hidden.clear();
    item.plan["streamUrl"] = json!("https://example.org/other");
    assert!(p.download(&item).is_none());
}
