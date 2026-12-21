//! Explicit, anonymous discovery when there is no connected catalog. These rows
//! can navigate credits, but can never manufacture a library grant or a ticket.
use super::*;
use crate::search::Scope;
use url::Url;

const WIKI: &str = "https://en.wikipedia.org/w/api.php";
pub(super) const QUERY: &str = "https://query.wikidata.org/sparql";
pub(super) const OFFLINE: &str = "The public catalog is unavailable. Try again.";
pub(super) const BATCH: u32 = 24;

#[cfg(not(target_family = "wasm"))]
pub(super) async fn read(url: Url) -> Result<Value, String> {
    let mut response = protocol::client()
        .get(url)
        .header("User-Agent", "Bluefin/1.0 (https://bluefin.mov)")
        .timeout(std::time::Duration::from_secs(12))
        .send()
        .await
        .map_err(|_| OFFLINE)?;
    if !response.status().is_success() {
        return Err(OFFLINE.into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err(OFFLINE.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| OFFLINE.into())
}
#[cfg(target_family = "wasm")]
pub(super) async fn read(url: Url) -> Result<Value, String> {
    host::open_record(url.as_str()).await
}
fn wiki() -> Url {
    let mut url = Url::parse(WIKI).unwrap();
    url.query_pairs_mut().extend_pairs([
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("origin", "*"),
    ]);
    url
}
pub(super) fn pages() -> Url {
    let mut url = wiki();
    url.query_pairs_mut().extend_pairs([
        ("prop", if cfg!(all(target_family="wasm",feature="static-site")) { "pageprops|description" } else { "pageimages|pageprops|description" }),
        ("ppprop", "wikibase_item"),
        ("pithumbsize", "330"),
        ("pilimit", "50"),
        ("pilicense", "any"),
    ]);
    url
}
pub(super) fn number(id: &str) -> Option<u64> {
    let s = id.strip_prefix('Q')?;
    if s.starts_with('0') || s.len() > 12 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}
pub(super) fn image(raw: &str) -> Option<String> {
    // Encyclopedia article licenses do not cover arbitrary third-party posters.
    if cfg!(all(target_family="wasm",feature="static-site")) { return None; }
    let mut url = Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !matches!(
            url.host_str(),
            Some("upload.wikimedia.org" | "thumb.wikimedia.org")
        )
        || !(url.path().starts_with("/wikipedia/commons/")
            || url.path().starts_with("/wikipedia/en/"))
        || ![".jpg", ".jpeg", ".png"]
            .iter()
            .any(|s| url.path().to_ascii_lowercase().ends_with(s))
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}
fn classify(title: &str, desc: &str) -> Option<(Shelf, &'static str)> {
    let s = format!("{} {}", title, desc).to_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|term| s.contains(term));
    if title.starts_with("List of ")
        || has(&[
            "disambiguation",
            "topics referred",
            "filmography",
            "discography",
            "soundtrack album",
        ])
    {
        return None;
    }
    if desc.to_ascii_lowercase().ends_with("podcast") || title.ends_with("(podcast)") {
        return Some((Shelf::Podcasts, "Podcasts"));
    }
    if has(&[
        " franchise",
        "film series",
        "cinematic universe",
        "book series",
        "novel series",
    ]) || (desc.to_lowercase().starts_with("series of ")
        && desc.to_lowercase().contains("novels"))
    {
        return Some((Shelf::Collections, "Franchises"));
    }
    if has(&[
        "television series",
        "miniseries",
        "tv series",
        "television show",
        "television sitcom",
        "television program",
        "television programme",
        "tv sitcom",
        "animated series",
        "drama series",
        "web series",
        "anime series",
        "tv show",
    ]) {
        return Some((Shelf::Series, "TV Shows"));
    }
    if has(&[
        " film by",
        "(film)",
        " film directed",
        " film written",
        " film produced",
        " feature film",
        " documentary film",
        " animated film",
    ]) || desc.ends_with(" film")
        || title.ends_with(" film)")
    {
        return Some((Shelf::Movies, "Movies"));
    }
    if has(&[
        " actor",
        " actress",
        "film director",
        " director",
        "film producer",
        "screenwriter",
        " filmmaker",
        " writer",
        "cinematographer",
        " composer",
        " film editor",
        " voice artist",
        "film-maker",
        "producer (born",
    ]) {
        return Some((Shelf::Collections, "People"));
    }
    if has(&[" album", "(album)", "(ep)", " extended play"]) {
        return Some((Shelf::Music, "Albums"));
    }
    if has(&[" song", " single by", "(song)", " recording by"]) {
        return Some((Shelf::Music, "Songs"));
    }
    if has(&[
        " singer",
        " musician",
        " band",
        " rapper",
        " songwriter",
        " music group",
        " musical group",
        " rock group",
        "(band)",
    ]) {
        return Some((Shelf::Music, "Artists"));
    }
    None
}
pub(super) fn title_page(page: &Value, force: Option<(Shelf, &'static str)>) -> Option<Tile> {
    let title = page["title"].as_str()?.trim();
    let desc = page["description"].as_str().unwrap_or_default();
    let q = number(page["pageprops"]["wikibase_item"].as_str()?)?;
    let page_id = page["pageid"].as_u64().filter(|n| *n > 0)?;
    if title.is_empty() || title.len() > 420 || title.chars().any(char::is_control) {
        return None;
    }
    let (shelf, category) = force.or_else(|| classify(title, desc))?;
    // The catalog supplies these before image downloads. Reserving the row
    // from this metadata avoids shifting targets as thumbnails arrive.
    let dimensions = page["thumbnail"]["width"]
        .as_u64()
        .zip(page["thumbnail"]["height"].as_u64())
        .filter(|(w, h)| (1..=16384).contains(w) && (1..=16384).contains(h));
    let mut plan = json!({"wikidata":q,"article":page_id});
    if let Some((w, h)) = dimensions {
        plan["wideArt"] = json!(w > h);
    }
    Some(Tile {
        id: format!("wiki-{q}"),
        source: SOURCE.into(),
        source_title: "Wikipedia".into(),
        title: title.into(),
        subtitle: desc.chars().take(140).collect(),
        description: String::new(),
        category: category.into(),
        shelf,
        preview: page["thumbnail"]["source"].as_str().and_then(image),
        source_url: format!("https://en.wikipedia.org/?curid={page_id}"),
        action: Action::Browse,
        credit: "Wikipedia contributors · CC BY-SA 4.0 · Wikidata".into(),
        parent: None,
        countries: vec![],
        plan,
    })
}
fn term(query: &str, scope: Scope) -> String {
    let suffix = match scope {
        Scope::Media(Shelf::Movies) => " film",
        Scope::Media(Shelf::Collections) => " franchise",
        Scope::Media(Shelf::Series) => " television series",
        Scope::Artists => " musician",
        Scope::Albums => " album",
        Scope::Songs => " song",
        Scope::Media(Shelf::Music) => " music",
        Scope::Media(Shelf::Podcasts) => " podcast",
        Scope::Year | Scope::Genre | Scope::Studio => " films",
        _ => "",
    };
    // Search syntax is inert. In particular a title cannot turn into an API parameter.
    let clean = query.replace([':', '|', '"', '\\'], " ");
    format!("{clean}{suffix}")
}
async fn search(q: String, scope: Scope, offset: u32) -> Result<catalog::Page, String> {
    let mut url = pages();
    url.query_pairs_mut().extend_pairs([
        ("generator", "search"),
        ("gsrsearch", &term(&q, scope)),
        ("gsrlimit", &BATCH.to_string()),
        ("gsroffset", &offset.to_string()),
    ]);
    let body = read(url).await?;
    if body.get("error").is_some() {
        return Err(OFFLINE.into());
    }
    let mut candidates = body["query"]["pages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    candidates.sort_by_key(|p| p["index"].as_u64());
    let rows = candidates
        .iter()
        .take(BATCH as usize)
        .filter_map(|p| {
            if scope == Scope::Media(Shelf::Collections) {
                let t = title_page(p, None)?;
                (t.category == "Franchises").then_some(t)
            } else {
                title_page(p, None)
            }
        })
        .filter(|t| match scope {
            Scope::Year => t.subtitle.contains(&q),
            Scope::Genre | Scope::Studio => matches!(t.shelf, Shelf::Movies | Shelf::Series),
            _ => scope.matches(t),
        })
        .collect();
    Ok((
        rows,
        body["continue"]["gsroffset"]
            .as_u64()
            .filter(|o| *o == u64::from(offset + BATCH) && *o <= 480)
            .map(|o| o as u32),
    ))
}
async fn summary(page: u64) -> Result<String, String> {
    let mut url = wiki();
    url.query_pairs_mut().extend_pairs([
        ("pageids", page.to_string().as_str()),
        ("prop", "extracts"),
        ("exintro", "1"),
        ("explaintext", "1"),
        ("exchars", "1200"),
    ]);
    let body = read(url).await?;
    let v = &body["query"]["pages"][0];
    if v["pageid"] != page {
        return Err(OFFLINE.into());
    }
    Ok(v["extract"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(1200)
        .collect())
}

fn credit_query(q: u64, category: &str) -> Url {
    let people = matches!(category, "People" | "Artists");
    let relations = match category {
        "Franchises" => r#"(wdt:P179 "Series") (wdt:P8345 "Franchise")"#,
        "Albums" | "Songs" => {
            r#"(wdt:P175 "Performer") (wdt:P86 "Composer") (wdt:P676 "Lyrics") (wdt:P162 "Producer")"#
        }
        "Artists" => r#"(wdt:P175 "Performer") (wdt:P86 "Composer") (wdt:P676 "Lyrics")"#,
        _ => {
            r#"(wdt:P57 "Director") (wdt:P58 "Screenwriter") (wdt:P161 "Cast") (wdt:P170 "Creator") (wdt:P162 "Producer") (wdt:P86 "Composer") (wdt:P344 "Cinematography") (wdt:P1040 "Editor") (wdt:P50 "Writer")"#
        }
    };
    let edge = if people || category == "Franchises" {
        format!("?item ?p wd:Q{q}")
    } else {
        format!("wd:Q{q} ?p ?item")
    };
    // Only integers and fixed predicates enter the query, never a title or search string.
    let query = format!(
        r#"SELECT DISTINCT ?item ?role ?title WHERE {{ VALUES (?p ?role) {{ {relations} }} {edge} . ?page schema:about ?item; schema:isPartOf <https://en.wikipedia.org/>; schema:name ?title. }} LIMIT 240"#
    );
    let mut url = Url::parse(QUERY).unwrap();
    url.query_pairs_mut()
        .extend_pairs([("format", "json"), ("query", &query)]);
    url
}
fn credits(body: &Value) -> Vec<(u64, String, Vec<String>)> {
    let mut result: Vec<(u64, String, Vec<String>)> = vec![];
    for row in body["results"]["bindings"]
        .as_array()
        .into_iter()
        .flatten()
        .take(240)
    {
        let (Some(id), Some(title), Some(role)) = (
            row["item"]["value"]
                .as_str()
                .and_then(|s| s.strip_prefix("http://www.wikidata.org/entity/"))
                .and_then(number),
            row["title"]["value"].as_str(),
            row["role"]["value"].as_str(),
        ) else {
            continue;
        };
        if title.len() > 300 || title.is_empty() || title.contains('|') || role.len() > 40 {
            continue;
        }
        if let Some((_, _, roles)) = result.iter_mut().find(|r| r.0 == id) {
            if !roles.iter().any(|v| v == role) {
                roles.push(role.into())
            }
        } else {
            result.push((id, title.into(), vec![role.into()]))
        }
    }
    result
}
async fn links(q: u64, category: String) -> Result<Vec<Tile>, String> {
    let data = read(credit_query(q, &category)).await?;
    let mut edges = credits(&data);
    let projects = matches!(category.as_str(), "People" | "Artists" | "Franchises");
    if !projects {
        edges.sort_by_key(|v| match v.2[0].as_str() {
            "Director" | "Creator" => 0,
            "Screenwriter" | "Writer" => 1,
            "Cast" | "Performer" => 2,
            _ => 3,
        });
    }
    let mut rows = vec![];
    for chunk in edges.chunks(24) {
        let mut url = pages();
        url.query_pairs_mut().append_pair(
            "titles",
            &chunk
                .iter()
                .map(|e| e.1.as_str())
                .collect::<Vec<_>>()
                .join("|"),
        );
        let body = match read(url).await {
            Ok(body) => body,
            Err(_) if !rows.is_empty() => break,
            Err(e) => return Err(e),
        };
        let Some(pages) = body["query"]["pages"].as_array() else {
            continue;
        };
        for (id, _, roles) in chunk {
            let Some(page) = pages
                .iter()
                .find(|p| p["pageprops"]["wikibase_item"].as_str().and_then(number) == Some(*id))
            else {
                continue;
            };
            let force = if matches!(category.as_str(), "Albums" | "Songs")
                && roles.iter().any(|role| role == "Performer")
            {
                Some((Shelf::Music, "Artists"))
            } else {
                (!projects).then_some((Shelf::Collections, "People"))
            };
            if let Some(mut t) = title_page(page, force) {
                let year = t
                    .subtitle
                    .split(|c: char| !c.is_ascii_digit())
                    .find(|s| s.len() == 4)
                    .unwrap_or_default();
                t.subtitle = format!(
                    "{}{}",
                    roles.join(" · "),
                    if projects && !year.is_empty() {
                        format!(" · {year}")
                    } else {
                        String::new()
                    }
                );
                rows.push(t);
            }
        }
    }
    if projects {
        rows.sort_by_cached_key(|t| {
            std::cmp::Reverse(
                t.subtitle
                    .split(" · ")
                    .last()
                    .and_then(|s| s.parse::<u16>().ok())
                    .unwrap_or(0),
            )
        });
    }
    Ok(rows)
}

impl Directory {
    pub(crate) fn take_anonymous(&mut self) -> Self {
        if self.owner.is_none() {
            std::mem::take(self)
        } else {
            Self::default()
        }
    }
    pub fn catalog_label(&self, term: &str, scope: Scope) -> Option<&'static str> {
        if self.owner.is_some() || self.busy() || !eligible(term, scope) {
            return None;
        }
        if self.query != term || self.scope != scope {
            Some("Search Wikipedia")
        } else if self.open_next.is_some() {
            Some("More from Wikipedia")
        } else if self.status == OFFLINE {
            Some("Retry Wikipedia")
        } else {
            None
        }
    }
    pub fn allows_public_image(&self, url: &str) -> bool {
        (self.world.is_some()
            && self
                .rows
                .iter()
                .any(|t| t.source == "apple-books" && t.preview.as_deref() == Some(url)))
            || image(url).as_deref() == Some(url)
                && (self.rows.iter().any(|t| t.preview.as_deref() == Some(url))
                    || self.panel.as_ref().is_some_and(|p| {
                        p.preview.as_deref() == Some(url)
                            || p.links.iter().any(|t| t.preview.as_deref() == Some(url))
                    }))
    }
    pub(super) fn update_public(
        &mut self,
        item: Option<&Tile>,
        country: Option<CountryCode>,
        cx: &mut Context<Bluefin>,
    ) {
        if let Some(job) = &mut self.metadata {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                self.metadata = None;
                match reply {
                    Ok((rows, next)) => {
                        self.open_next = next;
                        if self.world.is_some() {
                            self.rows = rows;
                        } else {
                            self.merge(rows);
                        }
                        self.status.clear();
                    }
                    Err(_) => {
                        self.status = OFFLINE.into();
                    }
                }
            }
        }
        let Some(t) = item.filter(|t| t.source == SOURCE) else {
            self.panel = None;
            self.history.clear();
            return;
        };
        let (Some(id), Some(article)) = (t.plan["wikidata"].as_u64(), t.plan["article"].as_u64())
        else {
            return;
        };
        if self
            .panel
            .as_ref()
            .is_none_or(|p| p.id != t.id || p.country != country)
        {
            let category = t.category.clone();
            self.panel = Some(Panel {
                id: t.id.clone(),
                preview: t.preview.clone(),
                limit: 16,
                byline: t.subtitle.clone(),
                article: Some(instance::run(summary(article))),
                listings: listings::start(id, &category, country.clone()),
                offers: availability::options(t, country.as_ref()),
                country,
                related: (t.shelf != Shelf::Podcasts).then(|| instance::run(links(id, category))),
                ..Default::default()
            });
        }
        let Some(p) = &mut self.panel else { return };
        let mut before = if p.cursor == 0 { vec![] } else { p.controls() };
        if let Some(job) = &mut p.listings {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.listings = None;
                if let Ok((links, identity)) = reply {
                    p.merge_offers(links);
                    p.resolved = identity;
                    p.comparison.video = comparison::Regions::for_title(identity).video;
                    if self.owner.is_none()
                        && let Some(id) = identity
                        && let Some(country) = p.country.clone()
                    {
                        p.regional = Some(instance::run(catalog::watch(id, country)));
                    }
                }
            }
        }
        if self.owner.is_none()
            && let Some(job) = &mut p.regional
        {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.regional = None;
                if let Ok(offers) = reply {
                    p.merge_offers(offers);
                }
            }
        }
        p.poll_access(&mut before, cx);
        if let Some(job) = &mut p.article {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.article = None;
                p.overview = reply.unwrap_or_default();
            }
        }
        if let Some(job) = &mut p.related {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.related = None;
                match reply {
                    Ok(rows) => p.links = rows,
                    Err(_) => p.note = "Related credits are unavailable right now.".into(),
                }
            }
        }
        p.retain_focus(&before);
    }
}
fn eligible(term: &str, scope: Scope) -> bool {
    !term.is_empty()
        && term.len() <= 120
        && !term.chars().any(char::is_control)
        && matches!(
            scope,
            Scope::All
                | Scope::People
                | Scope::Year
                | Scope::Genre
                | Scope::Studio
                | Scope::Artists
                | Scope::Songs
                | Scope::Albums
                | Scope::Media(
                    Shelf::Movies
                        | Shelf::Series
                        | Shelf::Music
                        | Shelf::Podcasts
                        | Shelf::Collections
                )
        )
}
impl Bluefin {
    pub(crate) fn open_catalog_label(&self) -> Option<&'static str> {
        if self.shelf != Shelf::Search
            || self.parent.is_some()
            || self.marked.is_some()
            || !self.preferences.source_enabled("wikimedia")
        {
            return None;
        }
        self.requests
            .catalog_label(self.query.trim(), self.finder.scope)
    }
    pub(crate) fn start_catalog(&mut self, cx: &mut Context<Self>) {
        if self.open_catalog_label().is_none() {
            return;
        }
        self.searching = false;
        let scope = self.finder.scope;
        let q = self.query.trim().to_owned();
        if self.requests.query != q || self.requests.scope != scope {
            self.selected = 0;
            self.reset_scroll();
            self.requests = Directory {
                query: q.clone(),
                scope,
                ..Default::default()
            };
        }
        let state = &mut self.requests;
        let offset = state.open_next.unwrap_or_default();
        state.status = "Searching Wikipedia…".into();
        state.metadata = Some(instance::run(search(q, scope, offset)));
        self.changed(cx);
    }
    pub(super) fn anonymous_tick(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.requests;
        if self.shelf == Shelf::Home
            && self.parent.is_none()
            && self.preferences.source_enabled("wikimedia")
        {
            if state.world.is_some() || state.owner.is_some() || !state.query.is_empty() {
                *state = Directory::default();
            }
            state.update_public(
                self.detail.as_ref(),
                self.market_hint.country(&self.preferences.country),
                cx,
            );
            return;
        }
        if state.world.is_some()
            || state.owner.is_some()
            || self.shelf != Shelf::Search
            || self.parent.is_some()
            || self.query.trim() != state.query
            || self.finder.scope != state.scope
            || !self.preferences.source_enabled("wikimedia")
        {
            if state.world.is_some() || state.owner.is_some() || !state.query.is_empty() {
                *state = Directory::default();
            }
            if self.detail.as_ref().is_some_and(|t| t.source == SOURCE) {
                self.detail = None;
            }
            return;
        }
        state.update_public(
            self.detail.as_ref(),
            self.market_hint.country(&self.preferences.country),
            cx,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn articles_are_metadata_only_and_thumbnails_are_bounded() {
        let mut page = json!({"pageid":30007,"title":"The Matrix","description":"1999 film by the Wachowskis","pageprops":{"wikibase_item":"Q83495"},"thumbnail":{"source":"https://upload.wikimedia.org/wikipedia/en/d/db/The_Matrix.png?utm_campaign=test"}});
        let t = title_page(&page, None).unwrap();
        assert_eq!(t.shelf, Shelf::Movies);
        assert_eq!(
            t.preview.as_deref(),
            Some("https://upload.wikimedia.org/wikipedia/en/d/db/The_Matrix.png")
        );
        assert!(t.plan.get("ticket").is_none() && catalog::identity(&t).is_none());
        assert!(image("https://upload.wikimedia.org.local/wikipedia/en/a.png").is_none());
        page["pageprops"]["wikibase_item"] = json!("Q1 ?x");
        assert!(title_page(&page, None).is_none());
    }
    #[test]
    fn catalog_frame_comes_from_the_publisher_before_pixels_arrive() {
        let mut page = json!({"pageid":37,"title":"Test series","pageprops":{"wikibase_item":"Q37"},"thumbnail":{"width":640,"height":360}});
        let tile = |p: &Value| title_page(p, Some((Shelf::Series, "Series"))).unwrap();
        let landscape = tile(&page);
        page["thumbnail"]["width"] = json!(240);
        let poster = tile(&page);
        assert!(surface::landscape_row(&[&landscape]));
        assert!(!surface::landscape_row(&[&poster]));
        assert!(!surface::landscape_row(&[&poster, &landscape]));
        page["thumbnail"]["height"] = json!(0);
        assert!(!surface::landscape_row(&[&tile(&page)]));
    }
    #[test]
    fn roles_merge_by_person_id_not_by_name() {
        let row = |n: u8, role: &str| json!({"item":{"value":format!("http://www.wikidata.org/entity/Q{n}")},"role":{"value":role},"title":{"value":"Author"}});
        let data =
            json!({"results":{"bindings":[row(1,"Director"),row(1,"Writer"),row(2,"Cast")]}});
        let result = credits(&data);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].2, ["Director", "Writer"]);
    }
    #[test]
    #[ignore = "contacts Wikipedia and Wikidata"]
    fn live_title_person_projects() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (items, _) = search("The Matrix".into(), Scope::All, 0).await.unwrap();
                let film = items.iter().find(|t| t.title == "The Matrix").unwrap();
                assert!(film.preview.is_some());
                assert!(
                    summary(film.plan["article"].as_u64().unwrap())
                        .await
                        .unwrap()
                        .len()
                        > 120
                );
                let cast = links(
                    film.plan["wikidata"].as_u64().unwrap(),
                    film.category.clone(),
                )
                .await
                .unwrap();
                assert!(cast.iter().any(|p| p.subtitle.contains("Director")));
                let actor = cast.iter().find(|p| p.title == "Keanu Reeves").unwrap();
                assert!(actor.preview.is_some());
                let projects = links(
                    actor.plan["wikidata"].as_u64().unwrap(),
                    actor.category.clone(),
                )
                .await
                .unwrap();
                assert!(projects.iter().any(|p| p.id == film.id));
                assert!(projects.iter().any(|p| p.title.starts_with("John Wick")));
            });
    }
}
