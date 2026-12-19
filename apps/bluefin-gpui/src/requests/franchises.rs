//! The first rails use public Wikipedia page identifiers and thumbnail
//! metadata. Further pages come from the index, never from a user's library.
use super::*;
use crate::public_search::apple;
use url::Url;

pub(super) const TOPICS: &[&str] = &[
    "Science fiction",
    "Fantasy",
    "Animation",
    "More franchises",
    "Film series",
    "Book series",
];
pub(super) const FORMATS: &[&str] = &["Movies", "TV shows", "Books", "Audiobooks", "Podcasts"];

pub(super) fn enabled(name: &str, prefs: &Availability) -> bool {
    match name {
        "Books" | "Audiobooks" => prefs.source_enabled(apple::BOOKS),
        "Podcasts" => prefs.source_enabled(podcasts::SOURCE),
        _ => true,
    }
}

fn card(page: &Value) -> Option<Tile> {
    let mut t = open::title_page(page, Some((Shelf::Collections, "Franchises")))?;
    if t.title.starts_with("List of ") || t.subtitle.contains("disambiguation") {
        return None;
    }
    if let Some((name, _)) = t.title.rsplit_once(" (") {
        t.title = name.to_owned();
    }
    t.source_title = "Franchises".into();
    Some(t)
}

pub(super) fn featured() -> Vec<Vec<Tile>> {
    let shelves: Vec<Vec<Value>> = serde_json::from_str(include_str!("franchises.json")).unwrap();
    shelves
        .into_iter()
        .map(|pages| pages.iter().filter_map(card).collect())
        .collect()
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Franchise {
    id: u64,
    title: String,
}

impl Franchise {
    pub(super) fn from_tile(t: &Tile) -> Option<Self> {
        if t.source != SOURCE
            || t.shelf != Shelf::Collections
            || t.category != "Franchises"
            || t.action != Action::Browse
        {
            return None;
        }
        let id = t.plan["wikidata"].as_u64()?;
        let title = t.title.split(" (").next()?.trim();
        (id > 0
            && t.id == format!("wiki-{id}")
            && t.plan["article"].is_u64()
            && !title.is_empty()
            && !title.chars().any(char::is_control))
        .then(|| Self {
            id,
            title: title.into(),
        })
    }
}

// Restore the directory including extra pages and rail positions on Back.
// It belongs only to this navigation path and is dropped on tab changes.
pub(super) struct Index {
    directory: Directory,
    scroll: ScrollHandle,
    rails: surface::Rails,
    focus: Option<surface::Target>,
    selected: usize,
}

impl Bluefin {
    pub(crate) fn restore_franchises(&mut self) -> bool {
        if !self.in_franchise() {
            return false;
        }
        let Some(view) = self.requests.index.take() else {
            return false;
        };
        self.parent = None;
        self.requests = view.directory;
        self.reset_scroll();
        self.scroll = view.scroll;
        self.rails = view.rails;
        self.rail_focus = view.focus;
        self.selected = view.selected;
        true
    }

    pub(crate) fn in_franchise(&self) -> bool {
        self.shelf == Shelf::Collections
            && self
                .parent
                .as_ref()
                .is_some_and(|t| t.source == SOURCE && t.category == "Franchises")
    }

    pub(crate) fn open_franchise(&mut self, t: &Tile) -> bool {
        if Franchise::from_tile(t).is_none()
            || !self.preferences.source_enabled("wikimedia")
            || !self.preferences.permits(t)
        {
            return false;
        }
        if self.shelf != Shelf::Collections {
            self.browse(Shelf::Collections);
        }
        if self.parent.is_none()
            && self.requests.world.is_some()
            && self.world_shelf() == Some(Shelf::Collections)
        {
            let directory = std::mem::take(&mut self.requests);
            self.requests.index = Some(Box::new(Index {
                directory,
                scroll: std::mem::take(&mut self.scroll),
                rails: std::mem::take(&mut self.rails),
                focus: self.rail_focus.take(),
                selected: self.selected,
            }));
        }
        self.browse_children(t.clone());
        true
    }
}

fn search_page(
    body: &Value,
    offset: u32,
    mut convert: impl FnMut(&Value) -> Option<Tile>,
) -> Result<catalog::Page, String> {
    if body.get("error").is_some()
        || body.get("batchcomplete").is_none() && body.get("query").is_none()
    {
        return Err(open::OFFLINE.into());
    }
    let mut pages: Vec<_> = body["query"]["pages"]
        .as_array()
        .into_iter()
        .flatten()
        .take(open::BATCH as usize)
        .collect();
    pages.sort_by_key(|p| p["index"].as_u64());
    let next = body["continue"]["gsroffset"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| Some(*n) == offset.checked_add(open::BATCH));
    Ok((pages.into_iter().filter_map(|p| convert(p)).collect(), next))
}

async fn search(term: &str, offset: u32) -> Result<Value, String> {
    let mut url = open::pages();
    url.query_pairs_mut().extend_pairs([
        ("generator", "search"),
        ("gsrsearch", term),
        ("gsrlimit", &open::BATCH.to_string()),
        ("gsroffset", &offset.to_string()),
    ]);
    open::read(url).await
}

pub(super) async fn directory(name: &str, offset: u32) -> Result<catalog::Page, String> {
    let query = match name {
        "More franchises" => r#"hastemplate:"Infobox media franchise""#,
        "Book series" => r#"hastemplate:"Infobox book series""#,
        "Film series" => r#"intitle:"film series""#,
        _ => return Err(open::OFFLINE.into()),
    };
    let data = search(query, offset).await?;
    search_page(&data, offset, |p| {
        if name == "Film series" && !p["title"].as_str()?.ends_with("(film series)") {
            return None;
        }
        card(p)
    })
}

// Follow the series and franchise edges first. A title match alone would
// miss works with their own names, such as Rogue One and Andor.
fn membership(id: u64, shelf: Shelf, offset: u32) -> Url {
    let kinds = if shelf == Shelf::Series {
        "wd:Q5398426 wd:Q506240 wd:Q1259759"
    } else {
        "wd:Q11424 wd:Q24862"
    };
    let query = format!(
        r#"SELECT DISTINCT ?item ?title WHERE {{
 VALUES ?kind {{ {kinds} }}
 ?item (wdt:P179|wdt:P8345|^wdt:P527|wdt:P179/wdt:P8345|wdt:P179/wdt:P179|wdt:P144|wdt:P179/wdt:P144) wd:Q{id}; wdt:P31/wdt:P279? ?kind.
 OPTIONAL {{ ?item wdt:P577 ?date. }}
 ?page schema:about ?item; schema:isPartOf <https://en.wikipedia.org/>; schema:name ?title.
}} GROUP BY ?title ?item ORDER BY (COALESCE(YEAR(MIN(?date)),9999)) (MIN(?date)) ?title ?item LIMIT {} OFFSET {offset}"#,
        open::BATCH
    );
    let mut url = Url::parse(open::QUERY).unwrap();
    url.query_pairs_mut()
        .extend_pairs([("format", "json"), ("query", &query)]);
    url
}

fn members(data: &Value) -> Result<Vec<(u64, String)>, String> {
    let bindings = data["results"]["bindings"]
        .as_array()
        .ok_or(open::OFFLINE)?;
    bindings
        .iter()
        .take(open::BATCH as usize)
        .map(|b| {
            let id = b["item"]["value"]
                .as_str()
                .and_then(|s| s.strip_prefix("http://www.wikidata.org/entity/"))
                .and_then(open::number)
                .ok_or(open::OFFLINE)?;
            let title = b["title"]["value"]
                .as_str()
                .filter(|t| {
                    !t.is_empty()
                        && t.len() <= 300
                        && !t.contains('|')
                        && !t.chars().any(char::is_control)
                })
                .ok_or(open::OFFLINE)?;
            Ok((id, title.to_owned()))
        })
        .collect()
}

fn verified(pages: &Value, ids: &[(u64, String)], shelf: Shelf) -> Result<Vec<Tile>, String> {
    let pages = pages["query"]["pages"].as_array().ok_or(open::OFFLINE)?;
    let category = if shelf == Shelf::Series {
        "TV Shows"
    } else {
        "Movies"
    };
    Ok(ids
        .iter()
        .filter_map(|(id, _)| {
            let page = pages.iter().find(|p| {
                p["pageprops"]["wikibase_item"]
                    .as_str()
                    .and_then(open::number)
                    == Some(*id)
            })?;
            open::title_page(page, Some((shelf, category)))
        })
        .collect())
}

async fn works(id: u64, shelf: Shelf, offset: u32) -> Result<catalog::Page, String> {
    let items = members(&open::read(membership(id, shelf, offset)).await?)?;
    if items.is_empty() {
        return Ok((vec![], None));
    }
    let mut url = open::pages();
    url.query_pairs_mut().append_pair(
        "titles",
        &items
            .iter()
            .map(|(_, title)| title.as_str())
            .collect::<Vec<_>>()
            .join("|"),
    );
    let rows = verified(&open::read(url).await?, &items, shelf)?;
    Ok((
        rows,
        (items.len() == open::BATCH as usize).then(|| offset + open::BATCH),
    ))
}

fn words(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl Franchise {
    fn about(&self, tile: &Tile) -> bool {
        let key = words(&self.title);
        if key.is_empty() {
            return false;
        }
        let needle = format!(" {key} ");
        [&tile.title, &tile.subtitle, &tile.description]
            .iter()
            .any(|v| format!(" {} ", words(v)).contains(&needle))
    }

    async fn related(&self, shelf: Shelf, offset: u32) -> Result<catalog::Page, String> {
        let kind = match shelf {
            Shelf::Movies => "film",
            Shelf::Series => "television",
            _ => "podcast",
        };
        let query = format!(r#"hastemplate:"Infobox {kind}" "{}""#, words(&self.title));
        let data = search(&query, offset).await?;
        search_page(&data, offset, |p| {
            let mut t = open::title_page(p, None)?;
            if t.shelf != shelf || !self.about(&t) {
                return None;
            }
            t.subtitle = format!("Related · {}", t.subtitle);
            Some(t)
        })
    }

    pub(super) async fn fetch(
        self,
        name: &'static str,
        offset: u32,
        country: Option<CountryCode>,
    ) -> Result<catalog::Page, String> {
        match name {
            "Movies" | "TV shows" => {
                let shelf = if name == "Movies" {
                    Shelf::Movies
                } else {
                    Shelf::Series
                };
                // Keep fallback pagination on its original index even when
                // the graph becomes reachable again between requests.
                const RELATED: u32 = 1 << 31;
                if offset < RELATED {
                    match works(self.id, shelf, offset).await {
                        Ok(page) if !page.0.is_empty() || offset > 0 => return Ok(page),
                        Err(e) if offset > 0 => return Err(e),
                        _ => {}
                    }
                }
                let (rows, next) = self.related(shelf, offset.saturating_sub(RELATED)).await?;
                Ok((rows, next.and_then(|n| n.checked_add(RELATED))))
            }
            "Books" | "Audiobooks" => {
                let shelf = if name == "Books" {
                    Shelf::Books
                } else {
                    Shelf::Audiobooks
                };
                let market = country.map_or_else(|| "US".into(), |c| c.to_string());
                let limit = (offset as usize + open::BATCH as usize).min(200);
                let url = apple::url(shelf, &self.title, &market, limit)?;
                let data = podcasts::directory::search(url).await?;
                let (rows, more) = apple::page(shelf, &market, limit, &data)?;
                // Store pages are expanding windows. Merge by provider ID.
                Ok((
                    rows.into_iter()
                        .filter(|t| editions::recommendable(t) && self.about(t))
                        .collect(),
                    more.map(|_| limit as u32),
                ))
            }
            "Podcasts" => {
                if offset == 0
                    && let Ok(data) = podcasts::index::search(self.title.clone()).await
                    && let Ok(mut shows) = podcasts::index::rows(&data)
                {
                    shows.retain(|t| self.about(t));
                    if !shows.is_empty() {
                        return Ok((shows, None));
                    }
                }
                self.related(Shelf::Podcasts, offset).await
            }
            _ => Err(open::OFFLINE.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_shelves_are_distinct_public_franchises_without_grants() {
        let rails = featured();
        assert_eq!(rails.len(), 3);
        let mut ids = BTreeSet::new();
        for t in rails.iter().flatten() {
            assert!(ids.insert(&t.id));
            assert!(Franchise::from_tile(t).is_some());
            assert!(t.preview.is_some() && t.plan["ticket"].is_null());
        }
        assert_eq!(ids.len(), 18);
        let mut private = rails[0][0].clone();
        private.source = instance::LIBRARY.into();
        assert!(Franchise::from_tile(&private).is_none());
    }

    #[test]
    fn explicit_membership_survives_title_changes_but_rejects_a_wrong_identity() {
        let ids=members(&json!({"results":{"bindings":[{"item":{"value":"http://www.wikidata.org/entity/Q42"},"title":{"value":"A film"}}]}})).unwrap();
        let pages = json!({"query":{"pages":[
            {"title":"A film","pageid":7,"pageprops":{"wikibase_item":"Q43"}},
            {"title":"Another name","pageid":8,"pageprops":{"wikibase_item":"Q42"}}
        ]}});
        let rows = verified(&pages, &ids, Shelf::Movies).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Another name");
        assert!(Shelf::Movies.accepts_title(&rows[0]));
        assert!(!Shelf::Series.accepts_title(&rows[0]));
        assert!(members(&json!({"results":{"bindings":[{"item":{"value":"http://www.wikidata.org/entity/Q42"},"title":{"value":"A|B"}}]}})).is_err());
    }

    #[test]
    fn a_directory_page_uses_the_publisher_cursor_and_drops_lists() {
        let page = |id: u64, title: &str| json!({"title":title,"pageid":id,"pageprops":{"wikibase_item":format!("Q{id}")}});
        let mut body = json!({"query":{"pages":[page(1,"List of characters"),page(2,"Dune (franchise)")]},"continue":{"gsroffset":open::BATCH}});
        let (rows, next) = search_page(&body, 0, card).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Dune");
        assert_eq!(next, Some(open::BATCH));
        body["continue"]["gsroffset"] = json!(400);
        assert!(search_page(&body, 0, card).unwrap().1.is_none());
        assert!(search_page(&json!({"error":"offline"}), 0, card).is_err());
        let mut book = rows[0].clone();
        let franchise = Franchise::from_tile(&rows[0]).unwrap();
        book.title = "Sandunes".into();
        assert!(!franchise.about(&book));
        book.title = "DUNE: A prequel".into();
        assert!(franchise.about(&book));
    }
}
