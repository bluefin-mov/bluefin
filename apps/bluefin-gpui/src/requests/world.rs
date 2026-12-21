//! Public browsing is keyed by a section, a fixed topic and a page. Never use
//! a library label, a private title or a partially typed query for these reads.
use super::*;
use crate::public_search::apple;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Browse {
    shelf: Shelf,
    topic: usize,
    offset: u32,
}

fn topics(shelf: Shelf) -> &'static [&'static str] {
    match shelf {
        Shelf::Collections => franchises::TOPICS,
        Shelf::Movies => &[
            "All genres",
            "Drama",
            "Comedy",
            "Thriller",
            "Sci-fi",
            "Animation",
            "Documentary",
            "Horror",
            "Romance",
            "Action",
            "Disney",
            "Pixar",
            "Warner Bros.",
            "Universal",
            "Paramount",
            "A24",
            "Studio Ghibli",
            "Netflix",
            "Prime Video",
            "Apple TV+",
            "Disney+",
            "Hulu",
        ],
        Shelf::Series => &[
            "All genres",
            "Drama",
            "Comedy",
            "Thriller",
            "Sci-fi",
            "Animation",
            "Documentary",
            "Mystery",
            "Crime",
            "Reality",
            "BBC",
            "HBO",
            "NBC",
            "CBS",
            "ABC",
            "FX",
            "AMC",
            "Netflix",
            "Prime Video",
            "Apple TV+",
            "Disney+",
            "Hulu",
        ],
        Shelf::Music => &[
            "Albums",
            "Songs",
            "Rock",
            "Pop",
            "Jazz",
            "Classical",
            "Hip hop",
        ],
        Shelf::Books | Shelf::Audiobooks => &[
            "Fiction",
            "Mystery",
            "Fantasy",
            "Biography",
            "History",
            "Science",
            "Poetry",
            "Adventure",
            "Science Fiction",
            "Romance",
        ],
        Shelf::Radio => radio::TOPICS,
        Shelf::Podcasts => &[
            "Featured shows",
            "Comedy",
            "News",
            "History",
            "Sports",
            "Science",
        ],
        _ => &[],
    }
}

impl Browse {
    fn store(self) -> bool {
        matches!(self.shelf, Shelf::Books | Shelf::Audiobooks)
    }

    fn query(self) -> Option<String> {
        let topic = match *topics(self.shelf).get(self.topic)? {
            "All genres" | "Featured shows" | "Albums" | "Songs" => "",
            "Netflix" => "Netflix",
            "Universal" => "Universal Pictures",
            "Disney" => "Walt Disney Pictures",
            "Prime Video" if self.shelf == Shelf::Movies => "Amazon MGM Studios",
            "Prime Video" => "Amazon Prime Video",
            "Sci-fi" => "science fiction",
            name => name,
        };
        let kind = match self.shelf {
            Shelf::Movies => "film",
            Shelf::Series => "television",
            Shelf::Music if self.topic == 1 => "song",
            Shelf::Music => "album",
            Shelf::Podcasts => "podcast",
            _ => return None,
        };
        if self.shelf == Shelf::Music {
            return Some(format!(r#"hastemplate:"Infobox {kind}" {kind} -hastemplate:"Infobox film" -hastemplate:"Infobox television" {topic}"#).trim_end().into());
        }
        // Match a studio or original broadcaster on the work's own page.
        // Rights and regional offers are checked separately in its detail.
        if self.shelf.cinema() && self.topic >= 10 {
            let field = if self.shelf == Shelf::Series {
                "network"
            } else if self.topic >= 17 {
                "distributor"
            } else {
                "studio"
            };
            let term = topic.replace('+', r"\+").replace('.', r"\.");
            return Some(format!(
                r#"hastemplate:"Infobox {kind}" "{topic}" insource:/{field}[^\n=]*=[^\n]*{term}/i"#
            ));
        }
        if self.shelf.cinema() && self.topic > 0 {
            let phrase = match (self.shelf, topic) {
                (Shelf::Movies, "Animation") => "animated film".to_string(),
                (Shelf::Movies, "Romance") => "romantic".to_string(),
                (Shelf::Movies, "Documentary") => "documentary film".to_string(),
                (Shelf::Movies, t) => format!("{t} film"),
                (Shelf::Series, "Animation") => "animated television series".to_string(),
                (Shelf::Series, "Reality") => "reality television".to_string(),
                (Shelf::Series, t) => format!("{t} television series"),
                _ => unreachable!(),
            };
            return Some(
                format!(r#"hastemplate:"Infobox {kind}" "{phrase}" "#)
                    .trim_end()
                    .into(),
            );
        }
        let prefix = if self.shelf == Shelf::Podcasts {
            "podcast "
        } else {
            ""
        };
        Some(
            format!("{prefix}hastemplate:\"Infobox {kind}\" {topic}")
                .trim_end()
                .into(),
        )
    }

    fn decode(self, body: &Value) -> Result<catalog::Page, String> {
        let mut candidates: Vec<_> = body["query"]["pages"]
            .as_array()
            .filter(|_| body.get("error").is_none())
            .ok_or(open::OFFLINE)?
            .iter()
            .take(open::BATCH as usize)
            .collect();
        candidates.sort_by_key(|p| p["index"].as_u64());
        let mut seen = BTreeSet::new();
        let rows = candidates
            .into_iter()
            .filter_map(|p| open::title_page(p, None))
            .filter(|t| {
                self.shelf.accepts_title(t)
                    && (self.shelf != Shelf::Music
                        || t.category == if self.topic == 1 { "Songs" } else { "Albums" })
                    && seen.insert(t.id.clone())
            })
            .map(|mut t| {
                t.source_title = match self.shelf {
                    Shelf::Movies => "Explore movies",
                    Shelf::Series => "Explore TV shows",
                    Shelf::Podcasts => "Explore podcasts",
                    Shelf::Music if self.topic == 1 => "Explore songs",
                    _ => "Explore albums",
                }
                .into();
                t
            })
            .collect();
        let next = body["continue"]["gsroffset"]
            .as_u64()
            .filter(|&n| n == u64::from(self.offset) + u64::from(open::BATCH))
            .and_then(|n| u32::try_from(n).ok());
        Ok((rows, next))
    }

    fn store_page(self, market: &str, limit: usize, body: &Value) -> Result<catalog::Page, String> {
        let (rows, more) = apple::page(self.shelf, market, limit, body)?;
        // The storefront expands the same window on each request. Filter
        // after the offset so hidden books never skip a later visible title.
        let visible = rows
            .into_iter()
            .skip(self.offset as usize)
            .take(open::BATCH as usize)
            .filter(editions::recommendable)
            .collect();
        Ok((visible, more.map(|_| limit as u32)))
    }

    async fn fetch(self, country: Option<CountryCode>) -> Result<catalog::Page, String> {
        if self.store() {
            let market = country.map_or_else(|| "US".into(), |c| c.to_string());
            let limit = (self.offset as usize + open::BATCH as usize).min(200);
            let url = apple::url(self.shelf, topics(self.shelf)[self.topic], &market, limit)?;
            let body = podcasts::directory::search(url).await?;
            return self.store_page(&market, limit, &body);
        }
        let mut url = open::pages();
        url.query_pairs_mut().extend_pairs([
            ("generator", "search"),
            ("gsrsearch", &self.query().ok_or(open::OFFLINE)?),
            ("gsrlimit", &open::BATCH.to_string()),
            ("gsroffset", &self.offset.to_string()),
        ]);
        self.decode(&open::read(url).await?)
    }
}

// Keep one copy of each tile. The same title can belong to several topics,
// without duplicating playback plans or splitting its detail / resume state.
pub(super) struct Section {
    name: &'static str,
    members: Vec<usize>,
    next: Option<u32>,
    job: Option<instance::Job<catalog::Page>>,
    archive: Option<host::Pending>,
    cursor: Option<String>,
    failed: bool,
}
impl Section {
    fn busy(&self) -> bool {
        self.job.is_some() || self.archive.is_some()
    }
    fn new(name: &'static str) -> Self {
        Self {
            name,
            members: vec![],
            next: Some(0),
            job: None,
            archive: None,
            cursor: None,
            failed: false,
        }
    }
}
impl Directory {
    fn start(&mut self, topic: usize, prefs: &Availability) -> bool {
        let Some(mut page) = self.world else {
            return false;
        };
        if self.sections.iter().filter(|s| s.busy()).count() >= 2 {
            return false;
        }
        let Some(section) = self.sections.get_mut(topic) else {
            return false;
        };
        let Some(offset) = section.next else {
            return false;
        };
        if section.busy() {
            return false;
        }
        page.topic = topic;
        page.offset = offset;
        let market = self.market.clone();
        section.failed = false;
        if page.store()
            && prefs.source_enabled(editions::ARCHIVE)
            && editions::TOPICS.contains(&section.name)
            && (topic != 0 || !prefs.source_enabled(apple::BOOKS))
        {
            match editions::request(prefs, page.shelf, section.name, section.cursor.as_deref())
                .and_then(host::edition)
            {
                Ok(job) => section.archive = Some(job),
                Err(_) => section.failed = true,
            }
            return true;
        }
        section.job = Some(if let Some(franchise) = self.franchise.clone() {
            instance::run(franchise.fetch(section.name, offset, market))
        } else if page.shelf == Shelf::Collections {
            instance::run(franchises::directory(section.name, offset))
        } else if page.shelf == Shelf::Radio {
            instance::run(radio::fetch(
                section.name,
                offset,
                market,
                self.query.clone(),
            ))
        } else {
            instance::run(page.fetch(market))
        });
        true
    }

    fn poll_sections(&mut self, prefs: &Availability, home: &mut HomePicks, cx: &mut Context<Bluefin>) {
        for (topic, section) in self.sections.iter_mut().enumerate() {
            let reply = if let Some(job) = &mut section.archive {
                job.notify_on_completion(cx);
                let Some(result) = job.poll() else { continue };
                section.archive = None;
                result
                    .and_then(|body| {
                        editions::convert(
                            prefs,
                            self.world.unwrap().shelf,
                            section.cursor.as_deref(),
                            &body,
                        )
                    })
                    .map(|(mut rows, next)| {
                        rows.retain(editions::recommendable);
                        section.cursor = next;
                        (
                            rows,
                            section
                                .cursor
                                .as_ref()
                                .and_then(|_| section.next?.checked_add(1)),
                        )
                    })
            } else if let Some(job) = &mut section.job {
                job.notify_on_completion(cx);
                let Some(reply) = job.poll() else { continue };
                section.job = None;
                if self.franchise.is_none() && section.next == Some(0)
                    && let Some(mut page) = self.world
                    && let Ok(result) = &reply
                {
                    page.topic = topic;
                    home.keep(page, self.market.clone(), result);
                }
                reply
            } else {
                continue;
            };
            let Ok((rows, next)) = reply else {
                section.failed = true;
                continue;
            };
            section.next = next.filter(|n| Some(*n) > section.next);
            for tile in rows.into_iter().filter(|t| prefs.permits(t)) {
                if self.world.is_some_and(|w| w.shelf == Shelf::Collections)
                    && self.franchise.is_none()
                    && self.rows.iter().any(|t| t.id == tile.id)
                {
                    continue;
                }
                let idx = self
                    .rows
                    .iter()
                    .position(|t| t.id == tile.id && t.source == tile.source)
                    .unwrap_or_else(|| {
                        self.rows.push(tile);
                        self.rows.len() - 1
                    });
                if !section.members.contains(&idx) {
                    section.members.push(idx);
                }
            }
        }
    }

    pub(crate) fn reading_topics(&self) -> bool {
        self.sections.iter().any(Section::busy)
    }

    pub fn next_world(&self) -> Option<u32> {
        self.sections
            .first()
            .filter(|s| !s.busy())
            .and_then(|s| s.next)
    }
}

impl Bluefin {
    pub(crate) fn world_shelf(&self) -> Option<Shelf> {
        if cfg!(all(target_family = "wasm", feature = "static-site")) { return None; }
        let shelf = self.shelf;
        if shelf == Shelf::Radio {
            return self
                .preferences
                .source_enabled(radio::SOURCE)
                .then_some(shelf);
        }
        let source = if matches!(shelf, Shelf::Books | Shelf::Audiobooks) {
            apple::BOOKS
        } else {
            "wikimedia"
        };
        (!self.my_library()
            && !topics(shelf).is_empty()
            && self.category.is_empty()
            && self.source.is_empty()
            && (self.parent.is_none() || self.in_franchise())
            && self.query.is_empty()
            && self.marked.is_none()
            && (self.preferences.source_enabled(source)
                || (editions::index(shelf).is_some()
                    && self.preferences.source_enabled(editions::ARCHIVE)))
            && (shelf != Shelf::Podcasts || self.preferences.source_enabled(podcasts::SOURCE))
            && editions::index(shelf).is_none_or(|i| self.editions[i].topic.is_empty()))
        .then_some(shelf)
    }

    pub(super) fn begin_world(
        &mut self,
        shelf: Shelf,
        owner: Option<Owner>,
        cx: &mut Context<Self>,
    ) {
        let franchise = self
            .parent
            .as_ref()
            .and_then(franchises::Franchise::from_tile);
        let state = &mut self.requests;
        let country = self.market_hint.country(&self.preferences.country);
        if state.world.is_none_or(|page| page.shelf != shelf)
            || state.franchise != franchise
            || state.market != country
            || (shelf == Shelf::Radio && self.query.trim().is_empty() && !state.query.is_empty())
            || !match (&owner, &state.owner) {
                (Some(a), Some(b)) => a.same(b),
                (None, None) => true,
                _ => false,
            }
        {
            if self.detail.as_ref().is_some_and(|t| t.source == SOURCE) {
                self.detail = None;
            }
            let inside = franchise.is_some();
            let names = if inside {
                franchises::FORMATS
            } else {
                topics(shelf)
            };
            let index = if inside { state.index.take() } else { None };
            *state = Directory {
                index,
                franchise,
                owner,
                market: country.clone(),
                world: Some(Browse {
                    shelf,
                    topic: 0,
                    offset: 0,
                }),
                sections: names
                    .iter()
                    .filter(|name| !inside || franchises::enabled(name, &self.preferences))
                    .filter(|name| {
                        editions::index(shelf).is_none()
                            || self.preferences.source_enabled(apple::BOOKS)
                            || editions::TOPICS.contains(name)
                    })
                    .map(|name| Section::new(name))
                    .collect(),
                ..Default::default()
            };
            if shelf == Shelf::Collections && state.franchise.is_none() {
                for (section, tiles) in state.sections.iter_mut().zip(franchises::featured()) {
                    section.next = None;
                    for tile in tiles.into_iter().filter(|t| self.preferences.permits(t)) {
                        section.members.push(state.rows.len());
                        state.rows.push(tile);
                    }
                }
            } else if self.shelves.mode(shelf, names[0]) != 0 {
                // Home and Explore share public topic reads. Never reuse
                // a query, a private result or a page from another market.
                if !inside && enabled(shelf, &self.preferences) {
                    self.home.online.restore_topics(state, &self.preferences);
                }
                if state.sections.first().is_some_and(|s| s.next == Some(0)) {
                    state.start(0, &self.preferences);
                }
            }
        }
        let before = state.rows.len();
        state.poll_sections(&self.preferences, &mut self.home.online, cx);
        if state.rows.len() != before && !matches!(shelf, Shelf::Radio | Shelf::Collections) {
            // Only public topic pages can seed Home. Keep no search terms,
            // credentials or request tickets from a connected account.
            self.home.discoveries.retain(|row| row.shelf != shelf);
            self.home.discoveries.extend(
                state
                    .rows
                    .iter()
                    .filter(|t| {
                        t.parent.is_none()
                            && t.shelf == shelf
                            && ((t.source == SOURCE
                                && t.plan["wikidata"].is_u64()
                                && t.plan["ticket"].is_null())
                                || t.source == apple::BOOKS
                                || t.source == editions::ARCHIVE)
                    })
                    .take(24)
                    .cloned(),
            );
        }
        state.update_public(self.detail.as_ref(), country, cx);
    }

    pub(crate) fn search_radio(&mut self, cx: &mut Context<Self>) {
        let term = self.query.trim();
        if self.world_shelf() != Some(Shelf::Radio)
            || !(2..=100).contains(&term.chars().count())
            || term.chars().any(char::is_control)
        {
            return;
        }
        let state = &mut self.requests;
        state.query = term.to_owned();
        state.rows.clear();
        state.sections = vec![Section::new("Station results")];
        state.start(0, &self.preferences);
        self.searching = false;
        self.reset_scroll();
        self.changed(cx);
    }

    pub(crate) fn world_groups<'a>(&'a self, groups: &mut Vec<(String, Vec<&'a Tile>)>) {
        if self.world_shelf().is_none() || self.requests.world.is_none_or(|w| w.shelf != self.shelf)
        {
            return;
        }
        for (_, rows) in groups.iter_mut() {
            // The per-topic index below owns these entries. Keep locally
            // browsed editions from the same publisher in their own rows.
            let remote = self.requests.rows.as_ptr_range();
            rows.retain(|t| !remote.contains(&std::ptr::from_ref(*t)));
        }
        groups.retain(|(_, r)| !r.is_empty());
        let mut at = groups
            .iter()
            .take_while(|(n, _)| matches!(n.as_str(), "Continue" | "Following" | "Favorite songs"))
            .count();
        if self.shelf == Shelf::Podcasts && at < groups.len() {
            at += 1;
        }
        if self.shelf.cinema() && !self.television {
            let mut watch = Vec::new();
            groups.retain_mut(|(name, items)| {
                if name == "Continue"
                    || !items
                        .iter()
                        .all(|t| t.action == Action::Play || series::direct(t))
                {
                    return true;
                }
                watch.append(items);
                false
            });
            if !watch.is_empty() {
                groups.insert(at, ("Watch now".into(), watch));
            }
        }
        for (index, section) in self.requests.sections.iter().enumerate() {
            let mut items: Vec<_> = section
                .members
                .iter()
                .filter_map(|&i| self.requests.rows.get(i))
                .collect();
            if let Some(pos) = groups.iter().position(|(name, _)| name == section.name) {
                let (_, mut local) = groups.remove(pos);
                local.append(&mut items);
                items = local;
                if pos < at {
                    at -= 1;
                }
            }
            if index == 0
                || self.shelf.cinema()
                || matches!(self.shelf, Shelf::Radio | Shelf::Collections)
            {
                groups.insert(at, (section.name.into(), items));
                at += 1;
                if index == 0 && groups.get(at).is_some_and(|g| g.0 == "Watch now") {
                    at += 1;
                }
            } else {
                groups.push((section.name.into(), items));
            }
        }
    }

    pub(crate) fn world_page(&mut self, topic: Option<usize>, offset: u32, cx: &mut Context<Self>) {
        let i = topic.unwrap_or_default();
        if self.world_shelf().is_some()
            && self
                .requests
                .sections
                .get(i)
                .is_some_and(|s| s.next == Some(offset))
            && self.requests.start(i, &self.preferences)
        {
            self.changed(cx);
        }
    }

    // Paint observes the clipped viewport. Never drain the whole catalog on
    // a scroll tick. The trailing button remains available for retries and
    // continuation when a filter yields no matching titles.
    pub(crate) fn topic_footer(
        &self,
        name: &str,
        near_end: bool,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let (idx, section) = self
            .requests
            .sections
            .iter()
            .enumerate()
            .find(|(_, s)| s.name == name)?;
        let offset = section.next?;
        let mut bar = div()
            .relative()
            .flex()
            .items_center()
            .gap_2()
            .h(px(44.))
            .flex_none()
            .w_full();
        if section.busy() {
            return Some(bar.child(div().text_sm().child("Loading…")));
        }
        let label = if section.failed { "Retry" } else { "Load more" };
        let key = section.name;
        bar = bar.child(self.button("topic-more", label, ink).on_click(cx.listener(
            move |ui, _, _, cx| {
                ui.world_page(Some(idx), offset, cx);
            },
        )));
        if section.failed {
            bar = bar.child(div().text_sm().child("Couldn’t load this shelf."));
        } else if (offset == 0 || near_end)
            && self.requests.sections.iter().filter(|s| s.busy()).count() < 2
        {
            let owner = cx.weak_entity();
            let shelf = self.shelf;
            bar = bar.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| {
                        let clip = w.content_mask().bounds;
                        if b.top() > clip.bottom() + px(520.) || b.bottom() < clip.top() - px(80.) {
                            return;
                        }
                        cx.defer(move |cx| {
                            let _ = owner.update(cx, |ui, cx| {
                                if ui.shelf == shelf
                                    && ui
                                        .requests
                                        .sections
                                        .get(idx)
                                        .is_some_and(|s| s.name == key && !s.failed)
                                    && ui.shelves.mode(shelf, key) != 0
                                {
                                    ui.world_page(Some(idx), offset, cx);
                                }
                            });
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        Some(bar)
    }
    pub(crate) fn radio_presets(&self, name: &str) -> Vec<Tile> {
        self.requests
            .sections
            .iter()
            .find(|s| s.name == name)
            .into_iter()
            .flat_map(|s| &s.members)
            .filter_map(|&i| self.requests.rows.get(i))
            .filter(|t| t.shelf == Shelf::Radio)
            .cloned()
            .collect()
    }
    pub(crate) fn first_station(&self, name: &str) -> Option<&Tile> {
        let i = *self
            .requests
            .sections
            .iter()
            .find(|s| s.name == name)?
            .members
            .first()?;
        self.requests
            .rows
            .get(i)
            .filter(|t| t.shelf == Shelf::Radio)
    }
    pub(crate) fn topic_failed(&self, name: &str) -> bool {
        self.requests.sections.iter().any(|s| s.name == name && s.failed && !s.busy())
    }
    pub(crate) fn topic_name(&self, name: &str) -> bool {
        self.requests.sections.iter().any(|s| s.name == name)
    }
}

// A compact, offline first page from the same public directories as Explore.
// Keep IDs and attribution, never playback grants, prices or cached media.
// Listing a work here makes no claim about availability in the viewer's market.
const HOME: [(Shelf, &str); 6] = [
    (Shelf::Movies, "movies"),
    (Shelf::Series, "shows"),
    (Shelf::Music, "music"),
    (Shelf::Books, "books"),
    (Shelf::Audiobooks, "audiobooks"),
    (Shelf::Podcasts, "podcasts"),
];

pub(crate) fn first_page() -> Vec<Tile> {
    let data: Value = serde_json::from_str(include_str!("home.json")).unwrap_or_default();
    let mut tiles = Vec::new();
    for (shelf, key) in HOME {
        for entry in data[key].as_array().into_iter().flatten() {
            let tile = match shelf {
                Shelf::Books | Shelf::Audiobooks => apple::tile(shelf, "US", entry),
                _ => open::title_page(entry, None),
            };
            tiles.extend(tile.filter(|t| t.shelf == shelf && editions::recommendable(t)));
        }
    }
    tiles
}

struct Topic {
    page: Browse,
    market: Option<CountryCode>,
    at: f64,
    data: catalog::Page,
}

#[derive(Default)]
pub(crate) struct HomePicks {
    queue: Vec<Browse>,
    active: Vec<(Browse, Option<CountryCode>, instance::Job<catalog::Page>)>,
    topics: std::collections::VecDeque<Topic>,
    round: usize,
    received: bool,
}

fn enabled(shelf: Shelf, prefs: &Availability) -> bool {
        if cfg!(all(target_family = "wasm", feature = "static-site")) { return false; }
    if matches!(shelf, Shelf::Books | Shelf::Audiobooks) {
        prefs.source_enabled(apple::BOOKS)
    } else {
        prefs.source_enabled("wikimedia")
            && (shelf != Shelf::Podcasts || prefs.source_enabled(podcasts::SOURCE))
    }
}

impl HomePicks {
    fn keep(&mut self, page: Browse, market: Option<CountryCode>, data: &catalog::Page) {
        if !HOME.iter().any(|(s, _)| *s == page.shelf) || page.offset != 0
            || data.0.is_empty() || data.0.len() > 64
            || data.0.iter().any(|t| t.parent.is_some() || !t.plan["ticket"].is_null()
                || !matches!(t.source.as_str(), SOURCE | apple::BOOKS))
        {
            return;
        }
        self.topics.retain(|saved| saved.page != page);
        if self.topics.len() == 20 { self.topics.pop_front(); }
        self.topics.push_back(Topic { page, market, at:motion::now(), data:data.clone() });
    }

    fn restore_topics(&mut self, state: &mut Directory, prefs: &Availability) {
        let Some(mut page) = state.world else { return };
        if !HOME.iter().any(|(s, _)| *s == page.shelf) { return; }
        let now = motion::now();
        self.topics.retain(|saved| (0.0..300_000.).contains(&(now-saved.at)));
        for (topic, section) in state.sections.iter_mut().enumerate() {
            page.topic = topic;
            if topics(page.shelf).get(topic) != Some(&section.name)
                || (page.store() && (!prefs.source_enabled(apple::BOOKS)
                    || (topic != 0 && prefs.source_enabled(editions::ARCHIVE))))
            { continue; }
            if let Some(saved) = self.topics.iter().find(|s| s.market == state.market && s.page == page) {
                for row in saved.data.0.iter().filter(|t| prefs.permits(t)) {
                    let index = state.rows.iter().position(|t| t.id == row.id && t.source == row.source)
                        .unwrap_or_else(|| { state.rows.push(row.clone()); state.rows.len()-1 });
                    if !section.members.contains(&index) { section.members.push(index); }
                }
                if !section.members.is_empty() { section.next = saved.data.1.filter(|n| *n > 0); }
            } else if let Some(i) = self.active.iter().position(|(p,m,_)| *p == page && *m == state.market) {
                section.job = Some(self.active.swap_remove(i).2);
            }
        }
    }

    pub fn available(&self, p: &Availability) -> bool {
        enabled(Shelf::Movies, p) || enabled(Shelf::Books, p)
    }
    pub fn browsing(&self) -> bool {
        self.round != 0
    }
    pub fn label(&self) -> &'static str {
        if !self.active.is_empty() || !self.queue.is_empty() {
            "Updating…"
        } else if self.round == 0 || self.received {
            "New picks"
        } else {
            "Retry online"
        }
    }
}

impl Bluefin {
    pub(crate) fn more_home_picks(&mut self, cx: &mut Context<Self>) {
        if !self.home.online.active.is_empty() || !self.home.online.queue.is_empty() {
            return;
        }
        self.home.online.received = false;
        // Keep the hero pinned as each asynchronous response arrives.
        if self.home.online.browsing() && self.home.selection.is_none() {
            self.home.selection = self.feature(&self.results()).map(surface::Target::from);
        }
        let state = &mut self.home.online;
        for (shelf, _) in HOME.into_iter().rev() {
            if enabled(shelf, &self.preferences) {
                state.queue.push(Browse {
                    shelf,
                    topic: (self.feature_index.wrapping_add(state.round)) % topics(shelf).len(),
                    offset: 0,
                });
            }
        }
        state.round = state.round.wrapping_add(1);
        self.changed(cx);
    }

    pub(super) fn home_picks_tick(&mut self, cx: &mut Context<Self>) {
        let visible_home = self.home_root();
        let state = &mut self.home.online;
        let picks = &mut self.home.discoveries;
        let append = state.round == 1;
        for (page, market, job) in std::mem::take(&mut state.active) {
            let shelf = &page.shelf;
            if !enabled(*shelf, &self.preferences) { continue; }
            let Some(reply) = job.poll() else {
                state.active.push((page, market, job));
                continue;
            };
            if let Ok(result) = reply {
                state.keep(page, market, &result);
                let (rows, _) = result;
                let mut visible = rows
                    .into_iter()
                    .filter(|t| t.shelf == *shelf && self.preferences.permits(t))
                    .peekable();
                if visible.peek().is_some() {
                    // Never move a card out from under a finger as the first
                    // network page arrives. Only a requested refresh replaces it.
                    if !append {
                        picks.retain(|t| t.shelf != *shelf);
                    }
                    for tile in visible.take(20) {
                        if !picks
                            .iter()
                            .any(|t| t.source == tile.source && t.id == tile.id)
                        {
                            picks.push(tile);
                        }
                    }
                    state.received = true;
                }
            }
        }
        if !visible_home { return; }
        while state.active.len() < 2 {
            let Some(page) = state.queue.pop() else { break };
            if !enabled(page.shelf, &self.preferences) {
                continue;
            }
            let market = self.market_hint.country(&self.preferences.country);
            let mut job = instance::run(page.fetch(market.clone()));
            // The initial batch only extends existing horizontal rows.
            // Keep measured heights and skip unrelated library work.
            job.on_completion(cx, |ui, cx| {
                if ui.home.online.round == 1 && ui.home_root() {
                    ui.home_picks_tick(cx);
                    cx.notify();
                } else {
                    ui.changed(cx);
                }
            });
            state.active.push((page, market, job));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fiction_filters_every_window_without_shifting_search_offsets() {
        let batch = open::BATCH as usize;
        let page = Browse {
            shelf: Shelf::Books,
            topic: 0,
            offset: 0,
        };
        let mut books: Vec<_> = (1..=2 * batch)
            .map(|id| {
                json!({"kind":"ebook","trackId":id,"trackName":"A Novel",
                             "artistName":"A Writer","genres":["Fiction","Romance"]})
            })
            .collect();
        books[0]["genreIds"] = json!(["9031", "38", "10043"]);
        books[1]["genres"] = json!(["Fiction", "Erotic Romance"]);
        books[batch]["genreIds"] = json!([9003, 10056]);
        let body = |n| json!({"resultCount":n, "results":&books[..n]});
        let (first, next) = page.store_page("US", batch, &body(batch)).unwrap();
        assert_eq!(first.len(), batch - 2);
        assert_eq!(first[0].id, "ebook-3");
        let more = Browse {
            offset: next.unwrap(),
            ..page
        };
        let (second, _) = more.store_page("US", 2 * batch, &body(2 * batch)).unwrap();
        assert_eq!(second.len(), batch - 1);
        assert_eq!(second[0].id, format!("ebook-{}", batch + 2));
        let (search, _) = apple::page(Shelf::Books, "US", batch, &body(batch)).unwrap();
        assert_eq!(search.len(), batch);
        assert_eq!(search[0].category, editions::MATURE);
        assert_eq!(search[2].category, "Text");
    }

    #[test]
    fn offline_home_has_real_catalog_entries_without_playback_grants() {
        let page = first_page();
        let mut ids = BTreeSet::new();
        for (shelf, _) in HOME {
            let rows: Vec<_> = page.iter().filter(|t| t.shelf == shelf).collect();
            assert!(rows.len() >= 6, "{shelf:?} only had {} entries", rows.len());
            for t in rows {
                assert!(ids.insert((&t.source, &t.id)));
                assert!(t.preview.is_some(), "Missing art for {}", t.title);
                assert!(t.plan["ticket"].is_null() && t.plan["streamUrl"].is_null());
                assert!(matches!(t.action, Action::Browse | Action::Open));
            }
        }
    }

    #[test]
    fn only_the_requested_medium_survives_a_mixed_page() {
        let row = |id: u32, desc: &str| json!({"title":"Shared title","pageid":id,"index":id,"description":desc,"pageprops":{"wikibase_item":format!("Q{id}")}});
        let mut body = json!({"query":{"pages":[row(1,"1998 film directed by Some Director"),
             row(2,"2018 television series"),row(1,"1998 film directed by Some Director"),
             row(3,"2012 studio album"),row(4,"2021 song"),row(5,"Comedy podcast"),
             row(6,"Actor and film director")]},"continue":{"gsroffset":open::BATCH}});
        for (shelf, topic, id) in [
            (Shelf::Movies, 0, 1),
            (Shelf::Series, 0, 2),
            (Shelf::Music, 0, 3),
            (Shelf::Music, 1, 4),
            (Shelf::Podcasts, 0, 5),
        ] {
            let page = Browse {
                shelf,
                topic,
                offset: 0,
            };
            let (rows, next) = page.decode(&body).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].plan["wikidata"], id);
            assert_eq!(rows[0].action, Action::Browse);
            assert!(rows[0].plan.get("ticket").is_none());
            assert_eq!(next, Some(open::BATCH));
        }
        let page = Browse {
            shelf: Shelf::Movies,
            topic: 0,
            offset: 0,
        };
        body["continue"]["gsroffset"] = json!(987654321);
        assert!(page.decode(&body).unwrap().1.is_none());
        assert!(page.decode(&json!({"error":"limit"})).is_err());
        assert!(
            Browse {
                shelf: Shelf::Home,
                ..page
            }
            .query()
            .is_none()
        );
    }

    #[test]
    fn only_an_unambiguous_typed_catalog_match_may_supply_a_ticket() {
        let movie = CatalogId::TmdbMovie(7);
        let series = CatalogId::TmdbSeries(7);
        let ticket = Uuid::from_u128(42);
        let mut tile = open::title_page(&json!({"title":"Shared title","pageid":1,"description":"2020 film","pageprops":{"wikibase_item":"Q1"}}),None).unwrap();
        assert!(exact_ticket(&[tile.clone()], movie).is_none());
        tile.plan = json!({"ticket":ticket,"identity":movie});
        assert!(exact_ticket(&[tile.clone()], series).is_none());
        assert!(exact_ticket(&[tile.clone()], CatalogId::TmdbMovie(8)).is_none());
        assert!(exact_ticket(&[tile.clone(), tile.clone()], movie).is_none());
        assert_eq!(exact_ticket(&[tile], movie), Some(ticket));
    }

    #[test]
    #[ignore = "Reads six public catalog pages and their continuation from the publishers"]
    fn live_browse() {
        for shelf in [
            Shelf::Movies,
            Shelf::Series,
            Shelf::Music,
            Shelf::Books,
            Shelf::Audiobooks,
            Shelf::Podcasts,
        ] {
            let mut first = BTreeSet::new();
            let mut page = Browse {
                shelf,
                topic: 0,
                offset: 0,
            };
            for n in 0..2 {
                let job = instance::run(page.fetch(None));
                let started = std::time::Instant::now();
                let (rows, more) = loop {
                    if let Some(result) = job.poll() {
                        break result.unwrap();
                    }
                    assert!(started.elapsed().as_secs() < 25);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                };
                eprintln!("{shelf:?} page {} has {} titles", n + 1, rows.len());
                assert!(!rows.is_empty() && rows.len() <= open::BATCH as usize);
                assert!(
                    rows.iter().all(|t| shelf.accepts_title(t)
                        && matches!(t.action, Action::Browse | Action::Open))
                );
                assert!(rows.iter().any(|t| !first.contains(&t.id)));
                first.extend(rows.into_iter().map(|t| t.id));
                if n == 0 {
                    page.offset = more.unwrap();
                }
            }
        }
    }
}
