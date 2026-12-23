//! Search the catalog configured by the library owner. A discovery result
//! never has playback authority. Only its issuing account may fetch a form.
use super::*;
mod art;
pub(super) mod catalog;
mod comparison;
mod franchises;
mod listings;
mod open;
mod radio;
mod status;
mod world;
use crate::availability::{Kind, Link};
use bluefin_catalog::CountryCode;
use bluefin_contract::discovery::{ActionForm, ActionReceipt, DiscoveryPage, SubmitAction};
use bluefin_contract::public_catalog::{CatalogId, CatalogRecord};
use bluefin_universal::protocol::{self, Session};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;
pub(super) use world::{HomePicks, first_page};

pub const SOURCE: &str = "bluefin-discovery";

fn numeric(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 16
        && !raw.starts_with('0')
        && raw.bytes().all(|b| b.is_ascii_digit())
}
fn spotify_id(raw: &str) -> bool {
    raw.len() == 22 && raw.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[derive(Clone)]
enum Owner {
    Library(Session),
    Apple,
}
impl Owner {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Apple, Self::Apple) => true,
            (Self::Library(a), Self::Library(b)) => {
                a.user == b.user && a.base == b.base && a.token == b.token
            }
            _ => false,
        }
    }
    async fn search(
        &self,
        query: String,
        number: u32,
        scope: &str,
    ) -> Result<catalog::Page, String> {
        #[cfg(target_family = "wasm")]
        host::delay(360).await;
        #[cfg(not(target_family = "wasm"))]
        tokio::time::sleep(std::time::Duration::from_millis(360)).await;
        let value = match self {
            Self::Apple => {
                attached::request(
                    json!({"op":"discover","query":query,"page":number,"scope":scope}),
                )
                .await?
            }
            Self::Library(s) => {
                let Ok(caps) =
                    protocol::request(&s.base, &s.token, "GET", "Bluefin/Capabilities", &[], None)
                        .await
                else {
                    return Ok((vec![], None));
                };
                if caps["protocolVersion"] != 1 || caps["discovery"]["search"] != true {
                    return Ok((vec![], None));
                }
                let mut page = protocol::request(
                    &s.base,
                    &s.token,
                    "GET",
                    "Bluefin/Discovery/Search",
                    &[
                        ("query", query),
                        ("page", number.to_string()),
                        ("scope", scope.into()),
                    ],
                    None,
                )
                .await?;
                if caps["discovery"]["requests"] != true {
                    for row in page["results"].as_array_mut().into_iter().flatten() {
                        if let Some(obj) = row.as_object_mut() {
                            obj.insert("actions".into(), json!([]));
                        }
                    }
                }
                page
            }
        };
        tiles(value, number)
    }
    async fn form(&self, id: Uuid) -> Result<ActionForm, String> {
        let value = match self {
            Self::Apple => attached::request(json!({"op":"requestForm","key":id})).await?,
            Self::Library(s) => {
                protocol::request(
                    &s.base,
                    &s.token,
                    "GET",
                    &format!("Bluefin/Discovery/Actions/{id}"),
                    &[],
                    None,
                )
                .await?
            }
        };
        let form: ActionForm = serde_json::from_value(value).map_err(|_| "Invalid form")?;
        if id != form.id
            || form.choices.len() > 256
            || form.notice.len() > 16384
            || form
                .choices
                .iter()
                .any(|c| c.id.is_empty() || c.id.len() > 64 || c.label.len() > 512)
        {
            return Err("Invalid request options".into());
        }
        Ok(form)
    }
    async fn submit(&self, input: SubmitAction) -> Result<ActionReceipt, String> {
        let value=match self {
            Self::Apple=>attached::request(json!({"op":"sendRequest","key":input.action_id,"selections":input.selections,"confirmed":input.authorized_use_confirmed})).await?,
            Self::Library(s)=>protocol::request(&s.base,&s.token,"POST","Bluefin/Discovery/Requests",&[],Some(json!(input))).await?,
        };
        serde_json::from_value(value).map_err(|_| "Invalid receipt".into())
    }
}

fn tiles(value: Value, number: u32) -> Result<catalog::Page, String> {
    let page: DiscoveryPage = serde_json::from_value(value).map_err(|_| "Invalid catalog")?;
    if page.results.len() > 100 || page.page != number || !(1..=100).contains(&number) {
        return Err("Invalid catalog page".into());
    }
    let mut unique = BTreeSet::new();
    let next = (number < page.total_pages.min(100)).then_some(number + 1);
    Ok((
        page.results
            .into_iter()
            .filter_map(|item| {
                if item.id.is_nil()
                    || !unique.insert(item.id)
                    || item.title.trim().is_empty()
                    || item.title.chars().count() > 256
                    || item.overview.chars().count() > 4000
                {
                    return None;
                }
                let shelf = match item.kind.as_str() {
                    "movie" => Shelf::Movies,
                    "series" => Shelf::Series,
                    "person" => Shelf::Collections,
                    "album" | "artist" | "track" => Shelf::Music,
                    _ => return None,
                };
                let label = match item.availability.as_str() {
                    "available" => "Available",
                    _ if item.kind == "person" => "Person",
                    "requested" => "Already requested",
                    "partiallyAvailable" => "Partially available",
                    _ if !item.actions.is_empty() => "Available to request",
                    _ => "Catalog",
                };
                let ticket = item.actions.first().map(|a| a.id).filter(|id| {
                    !id.is_nil()
                        && !matches!(item.availability.as_str(), "requested" | "available")
                        && matches!(shelf, Shelf::Movies | Shelf::Series)
                });
                let identity = item
                    .tmdb_id
                    .filter(|n| *n > 0 && shelf != Shelf::Music)
                    .map(|n| match shelf {
                        Shelf::Movies => CatalogId::TmdbMovie(n),
                        Shelf::Series => CatalogId::TmdbSeries(n),
                        _ => CatalogId::TmdbPerson(n),
                    });
                let year = item
                    .year
                    .as_deref()
                    .and_then(|y| y.parse::<u16>().ok())
                    .filter(|y| (1000..=9999).contains(y));
                Some(Tile {
                    source: SOURCE.into(),
                    source_title: "Connected catalog".into(),
                    id: item.id.to_string(),
                    title: item.title,
                    description: item.overview,
                    subtitle: year.map_or_else(|| label.into(), |y| format!("{label} · {y}")),
                    category: match item.kind.as_str() {
                        "person" => "People",
                        "album" => "Albums",
                        "artist" => "Artists",
                        "track" => "Songs",
                        _ => shelf.title(),
                    }
                    .into(),
                    credit: String::new(),
                    shelf,
                    source_url: String::new(),
                    action: Action::Browse,
                    preview: None,
                    parent: None,
                    countries: Vec::new(),
                    plan: json!({"ticket":ticket,"identity":identity,"year":year}),
                })
            })
            .collect(),
        next,
    ))
}

fn ticket_for(rows: &[Tile], item: &Tile) -> Option<Uuid> {
    if let Some(id) = catalog::identity(item) {
        return exact_ticket(rows, id);
    }
    let row = rows
        .iter()
        .find(|r| r.id == item.id && r.shelf == item.shelf)?;
    Uuid::parse_str(row.plan["ticket"].as_str()?)
        .ok()
        .filter(|id| !id.is_nil())
}

fn exact_ticket(rows: &[Tile], id: CatalogId) -> Option<Uuid> {
    let mut rows = rows.iter().filter(|r| catalog::identity(r) == Some(id));
    let ticket = Uuid::parse_str(rows.next()?.plan["ticket"].as_str()?).ok()?;
    (!ticket.is_nil() && rows.next().is_none()).then_some(ticket)
}

#[derive(Default)]
pub struct Directory {
    world: Option<world::Browse>,
    franchise: Option<franchises::Franchise>,
    index: Option<Box<franchises::Index>>,
    sections: Vec<world::Section>,
    market: Option<CountryCode>,
    owner: Option<Owner>,
    query: String,
    pub rows: Vec<Tile>,
    pub status: String,
    pending: Option<instance::Job<catalog::Page>>,
    metadata: Option<instance::Job<catalog::Page>>,
    next: Option<u32>,
    meta_next: Option<u32>,
    open_next: Option<u32>,
    scope: search::Scope,
    history: Vec<Tile>,
    panel: Option<Panel>,
}
impl Directory {
    pub(super) fn download_note(&mut self, source: &str, id: &str, note: &str) {
        if let Some(panel) = &mut self.panel
            && panel.local.as_ref().is_some_and(|tile| tile.source == source && tile.id == id)
        {
            panel.access_note = note.to_owned();
        }
    }

    pub(super) fn loading_title(&self) -> bool {
        self.panel.as_ref().is_none_or(|p| {
            p.owned.is_some()
                || p.matching.is_some()
                || p.detail.is_some()
                || p.access.is_some()
                || p.regional.is_some()
                || p.article.is_some()
                || p.related.is_some()
                || p.loading.is_some()
                || p.sending.is_some()
        })
    }
}

#[derive(Default)]
struct Panel {
    art: art::TitleArt,
    comparison: comparison::Regions,
    id: String,
    detail: Option<instance::Job<CatalogRecord>>,
    article: Option<instance::Job<String>>,
    related: Option<instance::Job<Vec<Tile>>>,
    country: Option<CountryCode>,
    listings: Option<instance::Job<listings::Lookup>>,
    resolved: Option<CatalogId>,
    owned: Option<instance::Job<protocol::Item>>,
    regional: Option<instance::Job<Vec<Link>>>,
    access: Option<instance::Job<Vec<Link>>>,
    offers: Vec<Link>,
    all_offers: bool,
    access_note: String,
    links: Vec<Tile>,
    local: Option<Tile>,
    matching: Option<instance::Job<Tile>>,
    preview: Option<String>,
    backdrop: Option<String>,
    expanded: bool,
    byline: String,
    overview: String,
    limit: usize,
    form: Option<ActionForm>,
    loading: Option<instance::Job<ActionForm>>,
    ticket: Option<Uuid>,
    sending: Option<instance::Job<ActionReceipt>>,
    progress: status::Status,
    choosing: bool,
    confirmed: bool,
    selections: BTreeSet<String>,
    note: String,
    cursor: usize,
    scroll: ScrollHandle,
}
impl Panel {
    fn submission(&self) -> Option<SubmitAction> {
        let form = self.form.as_ref()?;
        if !self.confirmed
            || self.sending.is_some()
            || (form.requires_selection && self.selections.is_empty())
            || !self
                .selections
                .iter()
                .all(|s| form.choices.iter().any(|c| &c.id == s))
        {
            return None;
        }
        Some(SubmitAction {
            action_id: form.id,
            selections: self.selections.iter().cloned().collect(),
            authorized_use_confirmed: true,
        })
    }
    fn collapsible(&self) -> bool {
        self.overview.chars().nth(212).is_some()
    }
    fn synopsis(&self) -> String {
        if self.expanded || !self.collapsible() {
            return self.overview.clone();
        }
        let text = self.overview.chars().take(212).collect::<String>();
        let excerpt = text
            .rsplit_once(char::is_whitespace)
            .map(|(s, _)| s)
            .filter(|s| s.len() >= text.len() / 2)
            .unwrap_or(&text);
        format!("{}…", excerpt.trim_end_matches([' ', '.', ',']))
    }
    fn visible_offers(&self) -> &[Link] {
        if self.all_offers {
            &self.offers
        } else {
            &self.offers[..self.offers.len().min(3)]
        }
    }
    fn offer_controls(&self) -> usize {
        self.visible_offers().len() + usize::from(self.offers.len() > 3)
    }
    fn poll_access(&mut self, before: &mut [String], cx: &mut Context<Bluefin>) {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        self.art.update(self.comparison.video, cx);
        self.comparison.poll(cx);
        let Some(job) = &mut self.access else {
            return;
        };
        job.notify_on_completion(cx);
        let Some(reply) = job.poll() else {
            return;
        };
        self.access = None;
        let results = reply.unwrap_or_default();
        if let Some(check) = self
            .offers
            .iter()
            .find(|l| matches!(l.kind, Kind::Prices(..)))
        {
            if results.is_empty() {
                self.access_note = "Apple couldn’t confirm a price in this store.".into();
                return;
            }
            // When the button is replaced, keep remote focus in this section.
            if let Some(focused) = before.get_mut(self.cursor)
                && *focused == check.label()
            {
                *focused = results[0].label();
            }
            self.offers
                .retain(|l| !matches!(l.kind, Kind::Prices(..)) && l.name != "Apple TV");
        }
        self.merge_offers(results);
    }
    fn merge_offers(&mut self, mut results: Vec<Link>) {
        for link in &results {
            if let Kind::Prices(id, kind) = link.kind {
                self.comparison.price = Some((id, kind));
            }
        }
        // Keep real offers and in-app checks above directory links.
        results.sort_by_key(|l| match l.kind {
            Kind::Offer => 0,
            Kind::Prices(..) => 1,
            _ => 2,
        });

        // Retain useful fallbacks, but prefer an exact destination over a
        // keyword search for the same provider.
        self.offers.retain(|l| {
            !results.iter().any(|r| {
                r.name == l.name || (l.name == "JustWatch" && r.name == "TMDB · JustWatch")
            })
        });
        results.append(&mut self.offers);
        results.sort_by_key(|l| match l.kind {
            Kind::Download => 0,
            Kind::Offer => 1,
            Kind::Prices(..) => 2,
            Kind::Search => 4,
            _ => 3,
        });
        self.offers = results;
    }
    fn retain_focus(&mut self, before: &[String]) {
        if self.cursor == 0 {
            return;
        }
        let after = self.controls();
        if before != after {
            self.cursor = before
                .get(self.cursor)
                .and_then(|v| after.iter().position(|s| s == v))
                .unwrap_or(0);
            self.scroll.scroll_to_item(self.cursor);
        }
    }
    fn controls(&self) -> Vec<String> {
        let mut labels = vec!["Back".to_owned()];
        if !self.choosing {
            if self.collapsible() {
                labels.push(
                    if self.expanded {
                        "Show less"
                    } else {
                        "Read more"
                    }
                    .into(),
                );
            }
            if let Some(local) = &self.local {
                labels.push(format!(
                    "{} in Bluefin · Connected library",
                    local.action.label()
                ));
            }
            if self.form.is_some() {
                labels.push("Request from connected library".into());
            }
            labels.extend(self.visible_offers().iter().map(Link::label));
            if self.offers.len() > 3 {
                labels.push(if self.all_offers {
                    "Fewer options".into()
                } else {
                    format!("{} more options", self.offers.len() - 3)
                });
            }
            labels.extend(
                self.links
                    .iter()
                    .take(self.limit)
                    .map(|t| format!("{}  ·  {}", t.title, t.subtitle)),
            );
            if self.links.len() > self.limit {
                labels.push("More credits".into());
            }
            labels.push("Search this title".into());
            return labels;
        }
        if let Some(form) = &self.form
            && self.sending.is_none()
        {
            for choice in &form.choices {
                labels.push(format!(
                    "{} {}",
                    if self.selections.contains(&choice.id) {
                        "✓"
                    } else {
                        "○"
                    },
                    choice.label
                ))
            }
            if cfg!(target_os = "tvos") {
                if !form.requires_selection || !self.selections.is_empty() {
                    labels.push("Confirm authorized use and submit request".into());
                }
                return labels;
            }
            labels.push(format!(
                "{} I’m authorized to request this title",
                if self.confirmed { "✓" } else { "○" }
            ));
            if self.submission().is_some() {
                labels.push("Submit request".into());
            }
        }
        labels
    }
}

impl Bluefin {
    pub(super) fn request_tick(&mut self, cx: &mut Context<Self>) {
        self.home_picks_tick(cx);
        let world = self.world_shelf();
        #[cfg(all(feature = "static-site", target_family = "wasm"))]
        if self.market_hint.update(
            self.preferences.country.is_empty()
                && (self.shelf == Shelf::Sports
                    || world.is_some()
                    || (matches!(self.shelf, Shelf::Home | Shelf::Search)
                        && self.detail.is_some())
                    || (self.preferences.live
                        && self.preferences.directory
                        && matches!(self.shelf, Shelf::Guide | Shelf::Live))),
            cx,
        ) {
            // Do not reset the selected topic or close an open title when
            // a network suggestion arrives after the initial render.
            if self.requests.world.is_some() {
                self.requests.market = self.market_hint.country(&self.preferences.country);
            }
        }
        let query = self.query.trim();
        let home_catalog = self.home_root()
            && self.preferences.source_enabled("wikimedia")
            && self
                .detail
                .as_ref()
                .is_some_and(|t| t.source == SOURCE && t.plan["wikidata"].is_u64());
        let owner = if !home_catalog
            && world.is_none()
            && (self.shelf != Shelf::Search
                || self.parent.is_some()
                || !(2..=160).contains(&query.chars().count())
                || query.chars().any(char::is_control))
        {
            None
        } else if attached::available() && self.attached.connected {
            Some(Owner::Apple)
        } else {
            self.library
                .session
                .as_ref()
                .or(self.on_device.session.as_ref())
                .cloned()
                .map(Owner::Library)
        };
        if home_catalog {
            let state = &mut self.requests;
            let unchanged = match (&owner, &state.owner) {
                (Some(a), Some(b)) => a.same(b),
                (None, None) => true,
                _ => false,
            };
            if !unchanged || state.world.is_some() || !state.query.is_empty() {
                *state = Directory {
                    owner,
                    ..Default::default()
                };
            }
            state.update_public(
                self.detail.as_ref(),
                self.market_hint.country(&self.preferences.country),
                cx,
            );
            self.poll_request_panel(cx);
            return;
        }
        if let Some(shelf) = world {
            self.begin_world(shelf, owner, cx);
            self.poll_request_panel(cx);
            return;
        }
        let state = &mut self.requests;
        let Some(owner) = owner else {
            self.anonymous_tick(cx);
            return;
        };
        if state.world.is_some()
            || state.scope != self.finder.scope
            || state.query != query
            || !state.owner.as_ref().is_some_and(|o| o.same(&owner))
        {
            if self.detail.as_ref().is_some_and(|t| t.source == SOURCE) {
                self.detail = None;
            }
            *state = Directory::begin(owner.clone(), query, self.finder.scope);
        }
        if let Some(job) = &mut state.metadata {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                state.metadata = None;
                match reply {
                    Ok((rows, next)) => {
                        state.meta_next = next;
                        state.merge(rows);
                    }
                    Err(_) => state.status = "Additional metadata is unavailable right now.".into(),
                }
            }
        }
        if let Some(job) = &mut state.pending {
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                state.pending = None;
                match result {
                    Ok((rows, next)) => {
                        state.next = next;
                        state.merge(rows);
                    }
                    Err(_) => state.status = "The connected catalog couldn’t be searched.".into(),
                }
            }
        }
        let Some(item) = self.detail.as_ref().filter(|t| t.source == SOURCE) else {
            state.panel = None;
            state.history.clear();
            return;
        };
        let country = self.market_hint.country(&self.preferences.country);
        // Metadata and the connected discovery page can arrive in either
        // order, even after the user has already opened the title.
        let id = catalog::identity(item);
        let ticket = ticket_for(&state.rows, item);
        if state
            .panel
            .as_ref()
            .is_none_or(|p| p.id != item.id || p.country != country)
        {
            let local = id
                .and_then(|id| {
                    self.attached
                        .rows
                        .iter()
                        .chain(&self.library.rows)
                        .chain(&self.on_device.rows)
                        .find(|t| catalog::identity(t) == Some(id))
                })
                .cloned();
            let access = id
                .filter(|id| {
                    !matches!(id, CatalogId::TmdbPerson(_))
                        && (item.shelf == Shelf::Music || country.is_some())
                })
                .map(|id| {
                    let o = owner.clone();
                    let region = country.clone();
                    instance::run(async move { o.offers(id, region).await })
                });
            let owned = match (&owner, id, availability::public_title(item)) {
                (Owner::Library(session), Some(id), Some(title))
                    if local.is_none() && !matches!(id, CatalogId::TmdbPerson(_)) =>
                {
                    Some(instance::run(instance::lookup(
                        session.clone(),
                        title.into(),
                        id,
                    )))
                }
                _ => None,
            };
            state.panel = Some(Panel {
                owned,
                matching: id
                    .filter(|id| {
                        local.is_none()
                            && matches!(owner, Owner::Apple)
                            && !matches!(id, CatalogId::TmdbPerson(_))
                    })
                    .map(|id| instance::run(Owner::exact_library(id))),
                comparison: comparison::Regions::for_title(id),
                access,
                offers: availability::options(item, country.as_ref()),
                country,
                local,
                limit: 16,
                preview: item.preview.clone(),
                overview: item.description.clone(),
                detail: id.map(|id| {
                    let o = owner.clone();
                    instance::run(async move { o.detail(id).await })
                }),
                id: item.id.clone(),
                ..Default::default()
            });
        }
        if let Some(p) = &mut state.panel
            && p.ticket != ticket
            && p.sending.is_none()
        {
            p.ticket = ticket;
            p.choosing = false;
            p.confirmed = false;
            p.selections.clear();
            p.form = None;
            p.loading = ticket.map(|key| instance::run(async move { owner.form(key).await }));
        }
        self.poll_request_panel(cx);
    }

    fn poll_request_panel(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.requests;
        let Some(p) = &mut state.panel else { return };
        let mut before = if p.cursor == 0 { vec![] } else { p.controls() };
        if let Some(id) = p.resolved.take()
            && let Some(owner) = state.owner.as_ref()
            && let Some(item) = self.detail.as_ref()
            && let Some(name) = availability::public_title(item)
        {
            p.local = self
                .attached
                .rows
                .iter()
                .chain(&self.library.rows)
                .chain(&self.on_device.rows)
                .find(|t| catalog::identity(t) == Some(id))
                .cloned();
            if p.local.is_none() {
                match owner {
                    Owner::Apple => p.matching = Some(instance::run(Owner::exact_library(id))),
                    Owner::Library(session) => {
                        p.owned = Some(instance::run(instance::lookup(
                            session.clone(),
                            name.to_owned(),
                            id,
                        )));
                    }
                }
                if item.shelf.cinema() && (2..=160).contains(&name.chars().count()) {
                    let service = owner.clone();
                    let name = name.to_owned();
                    p.loading = Some(instance::run(async move {
                        let kind = if matches!(id, CatalogId::TmdbMovie(_)) {
                            "movies"
                        } else {
                            "tvShows"
                        };
                        let (rows, _) = service.search(name, 1, kind).await?;
                        let ticket = exact_ticket(&rows, id).ok_or("No request options")?;
                        service.form(ticket).await
                    }));
                }
            }
            let service = owner.clone();
            let country = p.country.clone();
            p.regional = Some(instance::run(
                async move { service.offers(id, country).await },
            ));
        }
        if let Some(job) = &mut p.regional {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.regional = None;
                if let Ok(offers) = reply {
                    p.merge_offers(offers);
                }
            }
        }
        if let Some(job) = &mut p.owned {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.owned = None;
                if let Ok(item) = reply
                    && let Some(Owner::Library(session)) = state.owner.as_ref()
                    && let Some(library) = [&mut self.library, &mut self.on_device]
                        .into_iter()
                        .find(|s| {
                            s.session.as_ref().is_some_and(|s| {
                                s.user == session.user
                                    && s.base == session.base
                                    && s.token == session.token
                            })
                        })
                {
                    p.local = library.retain_match(item, self.shelf);
                }
            }
        }
        if let Some(job) = &mut p.matching {
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                p.matching = None;
                if let Ok(row) = result {
                    // A match comes from a fresh authenticated lookup and the host issued
                    // its handle for this account. Retain it only on this search page.
                    if !self.attached.rows.iter().any(|r| r.id == row.id) {
                        self.attached.rows.push(row.clone());
                    }
                    p.local = Some(row);
                }
            }
        }
        if let Some(job) = &mut p.detail {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.detail = None;
                match reply {
                    Ok(record) => p.enrich(record),
                    Err(_) => p.note = "Credits are unavailable right now.".into(),
                }
            }
        }
        p.poll_access(&mut before, cx);
        if p.owned.is_none()
            && p.matching.is_none()
            && let Some(job) = &mut p.loading
        {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.loading = None;
                match reply {
                    Ok(form) => p.form = Some(form),
                    Err(_) if state.world.is_some() => (),
                    Err(_) => {
                        p.note = "Request options unavailable. Search again to refresh.".into()
                    }
                }
            }
        }
        if p.local
            .as_ref()
            .is_some_and(|tile| tile.action == Action::Play || state.world.is_some())
            && p.sending.is_none()
        {
            p.form = None;
            p.choosing = false;
        }
        if let Some(tile) = p.local.as_ref()
            && !p.offers.iter().any(|l| l.kind == Kind::Download)
            && let Some(link) = availability::library_download(&self.library, &self.on_device, tile)
        {
            p.offers.insert(0, link);
        }
        p.retain_focus(&before);
        if let Some(job) = &mut p.sending {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.sending = None;
                p.choosing = false;
                p.form = None;
                p.cursor = 0;
                p.scroll.scroll_to_item(0);
                match reply {
                    Ok(r) if matches!(r.status.as_str(), "submitted" | "alreadyRequested") => {
                        p.progress.submitted(r.status == "alreadyRequested");
                        p.note.clear();
                        if let Some(row) = state.rows.iter_mut().find(|r| {
                            r.id == p.id
                                || p.ticket
                                    .is_some_and(|id| r.plan["ticket"] == id.to_string())
                        }) {
                            row.subtitle = "Already requested".into();
                            row.plan["ticket"] = Value::Null;
                        }
                    }
                    _ => {
                        p.note = "Couldn’t confirm the request. Check the library before retrying."
                            .into()
                    }
                }
            }
        }
        if let Some(owner) = &state.owner
            && let Some(item) = &self.detail
            && let Some(id) = catalog::identity(item).or(p.comparison.video)
            && !p.choosing
            && p.sending.is_none()
        {
            // The connected catalog supplies a ticket key even for a title
            // already requested. Public metadata alone has no such key.
            if p.progress.visible()
                || state.rows.iter().any(|row| {
                    catalog::identity(row) == Some(id) && row.plan.get("ticket").is_some()
                })
            {
                p.progress.poll(id, owner, cx);
            }
        }
    }
    fn request_action(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == 0 {
            if let Some(panel) = &mut self.requests.panel
                && panel.choosing
            {
                if panel.sending.is_none() {
                    panel.choosing = false;
                    panel.confirmed = false;
                    panel.cursor = 0;
                    panel.scroll.set_offset(Default::default());
                }
                return;
            }
            self.detail = self.requests.history.pop();
            self.requests.panel = None;
            return;
        }
        let state = &mut self.requests;
        let Some(panel) = &mut state.panel else {
            return;
        };
        if panel.sending.is_some() {
            return;
        }
        if !panel.choosing {
            let mut offset = index - 1;
            if panel.collapsible() {
                if offset == 0 {
                    panel.expanded = !panel.expanded;
                    panel.cursor = 1;
                    panel.scroll.set_offset(Default::default());
                    return;
                }
                offset -= 1;
            }
            if let Some(local) = &panel.local {
                if offset == 0 {
                    let local = local.clone();
                    self.detail = None;
                    self.activate(local, cx);
                    return;
                }
                offset -= 1;
            }
            if panel.form.is_some() {
                if offset == 0 {
                    panel.choosing = true;
                    panel.cursor = 0;
                    panel.scroll.set_offset(Default::default());
                    return;
                }
                offset -= 1;
            }
            if let Some(offer) = panel.visible_offers().get(offset) {
                if offer.kind == Kind::Download {
                    if let Some(tile) = panel.local.clone()
                        && let Err(message) = self.download_action(&tile, Kind::Download, cx)
                        && let Some(panel) = self.requests.panel.as_mut()
                    {
                        panel.access_note = message.into();
                    }
                    return;
                }
                if let Kind::Prices(id, media) = offer.kind {
                    if panel.access.is_none() {
                        panel.access_note.clear();
                        panel.access = Some(instance::run(listings::prices(
                            id,
                            media,
                            panel.country.clone(),
                        )));
                    }
                } else if let Err(message) = offer.open(cx) {
                    panel.access_note = message.into();
                }
                return;
            }
            if offset < panel.offer_controls() {
                panel.all_offers = !panel.all_offers;
                panel.cursor = if panel.all_offers {
                    index
                } else {
                    index - (panel.offers.len() - 3)
                };
                panel.scroll.scroll_to_item(panel.cursor);
                return;
            }
            offset -= panel.offer_controls();
            let count = panel.links.len().min(panel.limit);
            if offset < count {
                let mut next = panel.links[offset].clone();
                if let Some(id) = catalog::identity(&next)
                    && let Some(owned) =
                        state.rows.iter().find(|t| catalog::identity(t) == Some(id))
                {
                    next = owned.clone()
                }
                if let Some(old) = self.detail.replace(next) {
                    if state.history.len() == 32 {
                        state.history.remove(0);
                    }
                    state.history.push(old)
                }
                state.panel = None;
                return;
            }
            offset -= count;
            if panel.links.len() > count {
                if offset == 0 {
                    panel.limit += 16;
                    return;
                }
                offset -= 1;
            }
            if offset == 0 {
                let Some(item) = self.detail.take() else {
                    return;
                };
                self.browse(Shelf::Search);
                self.searching = false;
                if matches!(
                    item.shelf,
                    Shelf::Movies | Shelf::Series | Shelf::Music | Shelf::Podcasts
                ) {
                    self.finder.scope = search::Scope::Media(item.shelf);
                }
                self.query = availability::public_title(&item)
                    .unwrap_or(&item.title)
                    .to_owned();
                let end = self.query.encode_utf16().count();
                self.text_selection = end..end;
                return;
            }
            return;
        }
        let Some(form) = &panel.form else { return };
        if panel.sending.is_some() {
            return;
        }
        if let Some(choice) = form.choices.get(index - 1) {
            if !panel.selections.remove(&choice.id) {
                panel.selections.insert(choice.id.clone());
            }
            panel.confirmed = false;
        } else if !cfg!(target_os = "tvos") && index == form.choices.len() + 1 {
            panel.confirmed = !panel.confirmed;
        } else if index == form.choices.len() + if cfg!(target_os = "tvos") { 1 } else { 2 } {
            if cfg!(target_os = "tvos") {
                panel.confirmed = true;
            }
            if let Some(input) = panel.submission()
                && let Some(owner) = state.owner.clone()
            {
                panel.sending = Some(instance::run(async move { owner.submit(input).await }));
                panel.cursor = 0;
            }
            panel.confirmed = false;
        }
    }
    pub(super) fn request_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.requests.panel else {
            self.detail = None;
            return;
        };
        match key {
            "back" | "escape" | "left" => self.request_action(0, cx),
            "up" | "down" => {
                if panel.expanded && !panel.choosing && panel.cursor == 1 {
                    let mut offset = panel.scroll.offset();
                    let bottom = -panel.scroll.max_offset().y;
                    if key == "down" && offset.y > bottom || key == "up" && offset.y < px(0.) {
                        offset.y = (offset.y + px(if key == "up" { 160. } else { -160. }))
                            .clamp(bottom, px(0.));
                        panel.scroll.set_offset(offset);
                        return;
                    }
                }
                let end = panel.controls().len() - 1;
                panel.cursor = if key == "up" {
                    panel.cursor.saturating_sub(1)
                } else {
                    (panel.cursor + 1).min(end)
                };
                panel.scroll.scroll_to_item(panel.cursor);
            }
            "space" | "enter" => {
                let i = panel.cursor;
                self.request_action(i, cx)
            }
            _ => {}
        }
    }
    pub(super) fn request_page(
        &self,
        width: f32,
        bleed: f32,
        insets: Option<(gpui::Pixels, gpui::Pixels)>,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut view = div()
            .id("request-form")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .gap_2()
            .px(px(bleed.max(8.)))
            .pb_5()
            .when_some(insets, |d, (start, end)| d.pt(start).pb(end))
            .children(self.page_progress(ink, cx));
        let (Some(item), Some(p)) = (&self.detail, &self.requests.panel) else {
            return view.child("Opening details…");
        };
        view = view.track_scroll(&p.scroll);
        let compact = width < 680.;
        let person = item.category == "People"
            || matches!(catalog::identity(item), Some(CatalogId::TmdbPerson(_)));
        let wide = p
            .backdrop
            .iter()
            .chain(&p.art.still)
            .find(|url| !self.previews.failed(url));
        let art = wide
            .or(p.preview.as_ref())
            .filter(|url| !p.choosing && !self.previews.failed(url));
        let image = art.and_then(|url| self.previews.image_url(url));
        let ratio = image.as_deref().map(cinema::aspect).unwrap_or_else(|| {
            if wide.is_some() {
                16. / 9.
            } else if item.shelf == Shelf::Music {
                1.
            } else {
                2. / 3.
            }
        });
        let landscape = !person && art.is_some() && ratio > 1.12;
        let art_width = if landscape {
            width + 2. * bleed
        } else {
            (width * 0.36)
                .clamp(74., if compact { 174. } else { 254. })
                .min(ratio * if compact { 268. } else { 400. })
        };
        let art_height = art_width / ratio;
        let logo = p.art.logo.as_ref().filter(|_| !p.choosing);
        let mark = logo.and_then(|url| self.previews.image_url(url));
        let byline = if p.byline.is_empty() {
            item.subtitle.clone()
        } else {
            p.byline.clone()
        };
        let synopsis = p.synopsis();
        let mut title = div()
            .flex()
            .flex_none()
            .min_w_0()
            .w_full()
            .items_center()
            .when(landscape, |d| d.flex_col().items_start())
            .gap(px(if compact || landscape { 12. } else { 24. }));
        let mut description = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .when(!landscape, |d| d.flex_1());
        let mut show_synopsis = !p.choosing && !synopsis.is_empty();
        // A result's availability label predates the live request status.
        let mut show_byline = !byline.is_empty() && (!p.byline.is_empty() || !p.progress.visible());
        if let Some(url) = art {
            let mut frame = div()
                .relative()
                .flex_none()
                .w(px(art_width))
                .h(px(art_height))
                .when(landscape, |d| d.mx(px(-bleed)).bg(rgb(NAVY)))
                .when(!landscape, |d| d.bg(rgba((ink << 8) | 16)))
                .when(!landscape || bleed == 0., |d| d.rounded_xl())
                .overflow_hidden()
                .when_some(self.previews.visible_url(url.clone(), cx), |d, l| {
                    d.child(l)
                })
                .when_some(image.clone(), |d, image| {
                    d.child(cinema::fitted(image, art_width, art_height, 0.))
                });
            if landscape {
                let pad = (art_width * 0.045).clamp(14., 72.);
                let room = (art_width - pad * 2.).max(1.);
                let size = (room * 0.034).clamp(14., 21.);
                let mut layer = cinema::banner(art_width, art_height, pad);
                if let Some(art) = mark.clone() {
                    layer = layer.child(cinema::wordmark(
                        art,
                        room * 0.66,
                        (art_height * 0.33).min(165.),
                        image.as_deref(),
                    ));
                } else {
                    let font = (width * 0.079).clamp(22., 58.).min(art_height * 0.20);
                    layer = layer.child(cinema::overlay_text(
                        item.title.clone(),
                        font,
                        font * 1.1,
                        2,
                        FontWeight::BOLD,
                        true,
                    ));
                }
                if art_height >= 172. {
                    let excerpt = cinema::synopsis_copy(&synopsis, room, size, 2, cx);
                    if show_synopsis && !p.expanded && (p.collapsible() || excerpt == synopsis) {
                        layer = layer.child(cinema::overlay_text(
                            excerpt,
                            size,
                            size * 1.3,
                            2,
                            FontWeight::MEDIUM,
                            true,
                        ));
                        show_synopsis = false;
                    } else if show_byline && byline.chars().count() < 96 {
                        layer = layer.child(cinema::overlay_text(
                            byline.clone(),
                            size,
                            size * 1.3,
                            2,
                            FontWeight::MEDIUM,
                            true,
                        ));
                        show_byline = false;
                    }
                }
                frame = frame.child(layer);
            }
            title = title.child(frame);
        }
        if !landscape {
            if let Some(logo) = mark.clone() {
                description = description.child(cinema::wordmark(
                    logo,
                    (width - art_width - 20.).max(64.).min(400.),
                    art_height.min(88.),
                    None,
                ));
            }
        }
        if !landscape || mark.is_some() {
            let size = if mark.is_some() {
                18.
            } else if compact {
                26.
            } else {
                (width * 0.037).clamp(30., 54.)
            };
            description = description.child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(size))
                    .child(item.title.clone()),
            );
        }
        if show_byline {
            description = description.child(div().text_sm().child(byline));
        }
        if !compact && !landscape && show_synopsis {
            description = description.child(div().mt_2().child(synopsis.clone()));
            show_synopsis = false;
        }
        if !landscape || mark.is_some() || show_byline {
            title = title.child(description);
        }
        let mut intro = Some(
            div()
                .flex()
                .flex_col()
                .w(px(width))
                .gap_3()
                .flex_none()
                .child(title)
                .when_some(
                    logo.and_then(|url| self.previews.visible_url(url.clone(), cx)),
                    |d, l| d.child(l),
                )
                .when(show_synopsis, |d| d.child(div().child(synopsis)))
                .when_some(p.form.as_ref().filter(|_| p.choosing), |d, f| {
                    d.child(f.notice.clone())
                })
                .when(p.article.is_some(), |d| d.child("Loading overview…"))
                .when(p.detail.is_some() || p.related.is_some(), |d| {
                    d.child("Loading credits…")
                })
                .when(item.plan["article"].is_u64(), |d| {
                    let url = item.source_url.clone();
                    d.child(
                        div()
                            .id("wiki-source")
                            .text_xs()
                            .cursor_pointer()
                            .child(item.credit.clone())
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                })
                .when(
                    p.listings.is_some()
                        || p.loading.is_some()
                        || p.owned.is_some()
                        || p.matching.is_some()
                        || p.regional.is_some(),
                    |d| d.child("Checking availability…"),
                )
                .when(p.sending.is_some(), |d| d.child("Sending request…"))
                .when(!p.note.is_empty(), |d| d.child(p.note.clone())),
        );
        let access_start = 1 + usize::from(p.collapsible());
        let offer_start =
            access_start + usize::from(p.local.is_some()) + usize::from(p.form.is_some());
        let credits_start = offer_start + p.offer_controls();
        for (i, label) in p.controls().into_iter().enumerate() {
            let id = p.id.clone();
            let expected = label.clone();
            let credit = i
                .checked_sub(credits_start)
                .filter(|&j| j < p.limit && !p.choosing)
                .and_then(|j| p.links.get(j));
            let offer = i
                .checked_sub(offer_start)
                .filter(|_| !p.choosing)
                .and_then(|j| p.visible_offers().get(j));
            let secondary = i == 0 || (i == 1 && p.collapsible() && !p.choosing);
            let focused = p.cursor == i && (self.television || i > 0);
            let mut button = div()
                .id(("catalog-action", i))
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .min_h(px(44.))
                .px_4()
                .py_2()
                .rounded_xl()
                .when(secondary, |d| d.rounded_full().text_sm())
                .bg(rgba((ink << 8) | if credit.is_some() { 12 } else { 22 }))
                .when(focused, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                .when(!focused, |d| d.hover(|d| d.bg(rgba((ink << 8) | 38))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this
                        .requests
                        .panel
                        .as_ref()
                        .is_some_and(|p| p.id == id && p.controls().get(i) == Some(&expected))
                    {
                        this.request_action(i, cx);
                        this.changed(cx);
                    }
                }));
            if let Some(t) = credit {
                button = button
                    .when(t.preview.is_some(), |d| {
                        d.child(
                            div()
                                .relative()
                                .flex_none()
                                .rounded_md()
                                .overflow_hidden()
                                .w(px(46.))
                                .h(px(if t.shelf == Shelf::Music { 46. } else { 69. }))
                                .bg(rgba((ink << 8) | 18))
                                .when_some(self.previews.visible(t, cx), |d, l| d.child(l))
                                .when_some(self.artwork(t), |d, a| {
                                    d.child(cinema::fitted(
                                        a,
                                        46.,
                                        if t.shelf == Shelf::Music { 46. } else { 69. },
                                        6.,
                                    ))
                                }),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t.title.clone()),
                            )
                            .child(div().text_sm().child(t.subtitle.clone())),
                    )
                    .child("›");
            } else if let Some(link) = offer {
                let check = matches!(link.kind, Kind::Prices(..));
                button = button
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(link.name.clone()),
                    )
                    .child(div().text_sm().child(if check && p.access.is_some() {
                        "Checking…".to_owned()
                    } else {
                        link.action.clone()
                    }))
                    .child(if check { "›" } else { "↗" });
            } else {
                button = button.child(if i == 0 {
                    "‹  Back".to_string()
                } else {
                    label
                });
            }
            let heading = if !p.choosing && i == access_start && access_start < credits_start {
                Some(availability::heading(item, p.country.as_ref()))
            } else if credit.is_some() && i == credits_start {
                Some(
                    if person {
                        "Filmography"
                    } else if item.category == "Franchises" {
                        "In this collection"
                    } else if item.shelf == Shelf::Music {
                        "Related music"
                    } else {
                        "Cast & crew"
                    }
                    .to_owned(),
                )
            } else {
                None
            };
            // One direct child per action keeps remote focus and scroll indexes aligned.
            let mut row = div()
                .flex_none()
                .flex()
                .flex_col()
                .gap_2()
                .when(secondary, |d| d.items_start())
                .when_some(heading, |d, h| {
                    d.child(
                        div()
                            .mt_3()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .child(h),
                    )
                });
            if offer.is_some() && i == offer_start && p.comparison.enabled() {
                row = row.child(self.comparison_view(p, ink, cx));
            }
            if offer.is_some() && i == offer_start && p.offers.iter().any(|l| l.kind == Kind::Offer)
            {
                let source = match catalog::identity(item).or(p.comparison.video) {
                    Some(CatalogId::TmdbMovie(_) | CatalogId::TmdbSeries(_)) => {
                        "Availability from TMDB and JustWatch"
                    }
                    _ if item.shelf == Shelf::Music => "iTunes Store prices may change",
                    _ => "Apple TV prices may change",
                };
                row = row.child(div().text_xs().child(source));
            }
            if offer.is_some() && i == offer_start && !p.access_note.is_empty() {
                row = row.child(div().text_sm().child(p.access_note.clone()));
            }
            row = row.child(button);
            if i == 0 {
                if !p.choosing {
                    row = row.children(p.progress.view(ink));
                }
                row = row.child(intro.take().unwrap().w_full());
            }
            view = view.child(row);
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bluefin_contract::discovery::ActionChoice;
    #[test]
    fn search_links_use_the_public_title_as_one_parameter_and_do_not_export_private_fields() {
        let mut tile = tiles(
            json!({"page":1,"totalPages":1,"results":[{"id":Uuid::from_u128(8),
                "title":"Été / A&B?query=outside","kind":"movie","overview":"hidden summary",
                "availability":"unknown","actions":[]}]}),
            1,
        )
        .unwrap()
        .0
        .remove(0);
        tile.subtitle = "secret token".into();
        tile.source_url = "https://private.invalid/?key=secret".into();
        assert!(
            availability::options(&tile, None)
                .iter()
                .all(|l| !l.url.contains("decider.com"))
        );
        let gb = CountryCode::parse("GB").unwrap();
        let links = availability::options(&tile, Some(&gb));
        assert_eq!(links.len(), 3);
        assert!(
            links[0]
                .url
                .starts_with("https://www.justwatch.com/uk/search?")
        );
        for link in links {
            assert_eq!(link.kind, Kind::Search);
            let url = url::Url::parse(&link.url).unwrap();
            assert_eq!(url.query_pairs().count(), 1);
            assert_eq!(url.query_pairs().next().unwrap().1, tile.title);
        }
        for shelf in [
            Shelf::Music,
            Shelf::Books,
            Shelf::Audiobooks,
            Shelf::Podcasts,
            Shelf::YouTube,
            Shelf::Live,
        ] {
            tile.shelf = shelf;
            assert!(!availability::options(&tile, None).is_empty());
        }
        tile.shelf = Shelf::Movies;
        for source in [
            instance::LIBRARY,
            instance::DEVICE,
            attached::SOURCE,
            plex_source::SOURCE,
            "browser-files",
            "unknown",
        ] {
            tile.source = source.into();
            assert!(availability::options(&tile, None).is_empty());
        }
        tile.source = instance::LIBRARY.into();
        tile.plan["identity"] = json!(CatalogId::TmdbMovie(603));
        let links = availability::options(&tile, None);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].url, "https://www.themoviedb.org/movie/603/watch");
    }

    #[test]
    fn access_rows_are_collapsed_and_never_enter_request_confirmation() {
        let mut panel = Panel {
            offers: (0..5)
                .map(|i| {
                    Link::listing(&format!("Service {i}"), "Check availability", String::new())
                })
                .collect(),
            ..Default::default()
        };
        assert_eq!(panel.controls()[4], "2 more options");
        assert_eq!(panel.offer_controls(), 4);
        panel.all_offers = true;
        assert_eq!(panel.offer_controls(), 6);
        assert_eq!(panel.controls()[6], "Fewer options");
        panel.choosing = true;
        assert_eq!(panel.controls(), ["Back"]);
        assert!(panel.submission().is_none());
    }

    #[cfg(all(target_os = "linux", feature = "render-tests"))]
    #[test]
    fn remote_focus_reaches_ordinary_links_and_credits_after_the_offer_list_expands() {
        let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app.open_window(size(px(390.), px(844.)), |w,cx| cx.new(|cx| {
            let mut ui = Bluefin::new(w,cx);
            ui.preferences = Availability { enabled: true, country:"US".into(), ..Default::default() };
            ui.browse(Shelf::Search);
            ui.searching = false;
            let mut tile = tiles(json!({"page":1,"totalPages":1,"results":[{"id":Uuid::from_u128(91),
                "kind":"movie","title":"A title","overview":"","availability":"unknown","actions":[]}]}),1).unwrap().0.remove(0);
            tile.source = "apple-books".into();
            tile.shelf = Shelf::Books;
            tile.action = Action::Open;
            ui.detail = Some(tile);
            ui.data_pending = false;
            ui
        })).unwrap();
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        window
            .update(&mut app, |ui, _, cx| {
                assert!(ui.availability_key("right", cx));
                assert_eq!(ui.detail_choice, 1);
                assert!(ui.availability_key("right", cx));
                assert_eq!(ui.detail_choice, 2);
                assert!(ui.availability_key("left", cx));
                assert!(ui.availability_key("left", cx));
                assert_eq!(ui.detail_choice, 0);
                let tile = ui.detail.as_mut().unwrap();
                tile.source = SOURCE.into();
                tile.shelf = Shelf::Movies;
                tile.action = Action::Browse;
                let mut cast = tile.clone();
                cast.id = "person-1".into();
                cast.category = "People".into();
                cast.title = "Performer".into();
                ui.requests.panel = Some(Panel {
                    id: tile.id.clone(),
                    limit: 16,
                    links: vec![cast],
                    offers: (0..5)
                        .map(|n| {
                            Link::listing(&format!("Service {n}"), "Title page", String::new())
                        })
                        .collect(),
                    ..Default::default()
                });
            })
            .unwrap();
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        window
            .update(&mut app, |ui, _, cx| {
                for _ in 0..4 {
                    ui.request_key("down", cx);
                }
                ui.request_key("enter", cx);
                assert!(ui.requests.panel.as_ref().unwrap().all_offers);
                for _ in 0..3 {
                    ui.request_key("down", cx);
                }
                ui.request_key("enter", cx);
                assert_eq!(ui.detail.as_ref().unwrap().title, "Performer");
                ui.request_action(0, cx);
                assert_eq!(ui.detail.as_ref().unwrap().title, "A title");
            })
            .unwrap();
    }

    #[test]
    fn long_synopses_are_bounded_and_do_not_change_request_choices() {
        let mut panel = Panel {
            overview: "映画 ".repeat(120),
            ..Default::default()
        };
        assert!(panel.synopsis().chars().count() <= 213);
        assert_eq!(panel.controls()[1], "Read more");
        panel.expanded = true;
        assert_eq!(panel.synopsis(), panel.overview);
        assert_eq!(panel.controls()[1], "Show less");
        panel.choosing = true;
        assert_eq!(panel.controls(), vec!["Back"]);
    }
    #[test]
    fn requests_are_scoped_to_the_issuing_session() {
        let session = Session {
            base: url::Url::parse("https://bluefin.invalid/").unwrap(),
            user: Uuid::from_u128(1),
            token: "fixture".into(),
        };
        let owner = Owner::Library(session.clone());
        assert!(owner.same(&Owner::Library(session.clone())));
        assert!(!owner.same(&Owner::Apple));
        assert!(!owner.same(&Owner::Library(Session {
            user: Uuid::from_u128(2),
            ..session.clone()
        })));
        assert!(!owner.same(&Owner::Library(Session {
            token: "rotated".into(),
            ..session
        })));
    }
    #[test]
    fn only_unavailable_titles_with_live_tickets_offer_requests() {
        let item = |n, status| {
            json!({"id":Uuid::from_u128(n),"title":"Film","overview":"Overview",
            "kind":"movie","availability":status,"actions":[{"id":Uuid::from_u128(12),"label":"Request"}]})
        };
        let rows=tiles(json!({"results":[item(1,"available"),item(2,"requested"),item(3,"unknown"),item(3,"unknown")],"page":1,"totalPages":1}),1).unwrap().0;
        assert_eq!(rows.len(), 3);
        assert!(rows[0].plan["ticket"].is_null());
        assert!(rows[1].plan["ticket"].is_null());
        assert_eq!(rows[2].plan["ticket"], Uuid::from_u128(12).to_string());
        assert!(rows.iter().all(|r| r.action != Action::Play));
    }
    #[test]
    fn an_issued_season_and_an_explicit_confirmation_are_both_required() {
        let mut panel = Panel {
            form: Some(ActionForm {
                id: Uuid::from_u128(2),
                title: "Series".into(),
                notice: "Rights".into(),
                choices: vec![ActionChoice {
                    id: "3".into(),
                    label: "Season 3".into(),
                }],
                requires_selection: true,
            }),
            ..Default::default()
        };
        panel.selections.insert("3".into());
        assert!(panel.submission().is_none());
        panel.confirmed = true;
        assert_eq!(
            json!(panel.submission().unwrap()),
            json!({"actionId":Uuid::from_u128(2),"selections":["3"],"authorizedUseConfirmed":true})
        );
        panel.selections.clear();
        assert!(panel.submission().is_none());
        panel.selections.insert("9".into());
        assert!(panel.submission().is_none());
    }
}
