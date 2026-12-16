//! Search the catalog configured by the library owner. A discovery result
//! never has playback authority. Only its issuing account may fetch a form.
use super::*;
pub(super) mod catalog;
mod open;
use bluefin_contract::discovery::{ActionForm, ActionReceipt, DiscoveryPage, SubmitAction};
use bluefin_contract::public_catalog::{CatalogId, CatalogRecord};
use bluefin_universal::protocol::{self, Session};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub const SOURCE: &str = "bluefin-discovery";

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

#[derive(Default)]
pub struct Directory {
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
#[derive(Default)]
struct Panel {
    id: String,
    detail: Option<instance::Job<CatalogRecord>>,
    article: Option<instance::Job<String>>,
    related: Option<instance::Job<Vec<Tile>>>,
    access: Option<instance::Job<Vec<catalog::Offer>>>,
    offers: Vec<catalog::Offer>,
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
    sending: Option<instance::Job<ActionReceipt>>,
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
                labels.push(format!("{} in my library", local.action.label()));
            }
            if self.form.is_some() {
                labels.push("Request options".into());
            }
            labels.extend(self.offers.iter().map(|o| o.label.clone()));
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
        let query = self.query.trim();
        let owner = if self.shelf != Shelf::Search
            || self.parent.is_some()
            || !(2..=160).contains(&query.chars().count())
            || query.chars().any(char::is_control)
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
        let state = &mut self.requests;
        let Some(owner) = owner else {
            self.anonymous_tick(cx);
            return;
        };
        if state.scope != self.finder.scope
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
        if state.panel.as_ref().is_none_or(|p| p.id != item.id) {
            let ticket = state
                .rows
                .iter()
                .find(|r| r.id == item.id)
                .and_then(|t| t.plan["ticket"].as_str())
                .and_then(|id| Uuid::parse_str(id).ok());
            let id = catalog::identity(item);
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
            let country = self.preferences.country.clone();
            let access = id
                .filter(|id| {
                    matches!(id, CatalogId::TmdbMovie(_) | CatalogId::TmdbSeries(_))
                        && country.len() == 2
                })
                .map(|id| {
                    let o = owner.clone();
                    instance::run(async move { o.offers(id, country).await })
                });
            state.panel = Some(Panel {
                matching: id
                    .filter(|id| {
                        local.is_none()
                            && matches!(owner, Owner::Apple)
                            && !matches!(id, CatalogId::TmdbPerson(_))
                    })
                    .map(|id| instance::run(Owner::exact_library(id))),
                access,
                local,
                limit: 16,
                preview: item.preview.clone(),
                overview: item.description.clone(),
                detail: id.map(|id| {
                    let o = owner.clone();
                    instance::run(async move { o.detail(id).await })
                }),
                id: item.id.clone(),
                loading: ticket.map(|id| instance::run(async move { owner.form(id).await })),
                ..Default::default()
            });
        }
        let Some(p) = &mut state.panel else { return };
        let before = p.controls();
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
        if let Some(job) = &mut p.access {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.access = None;
                p.offers = reply.unwrap_or_default();
            }
        }
        if let Some(job) = &mut p.loading {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.loading = None;
                match reply {
                    Ok(form) => p.form = Some(form),
                    Err(_) => {
                        p.note = "Request options unavailable. Search again to refresh.".into()
                    }
                }
            }
        }
        let after = p.controls();
        if before != after && p.cursor > 0 {
            p.cursor = before
                .get(p.cursor)
                .and_then(|v| after.iter().position(|s| s == v))
                .unwrap_or(0);
            p.scroll.scroll_to_item(p.cursor);
        }
        if let Some(job) = &mut p.sending {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.sending = None;
                p.choosing = false;
                p.form = None;
                p.cursor = 0;
                p.scroll.scroll_to_item(0);
                match reply {
                    Ok(r) if r.status == "submitted" => {
                        p.note = r.message.chars().take(800).collect();
                        if let Some(row) = state.rows.iter_mut().find(|r| r.id == p.id) {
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
            if let Some(offer) = panel.offers.get(offset) {
                if (chrono::Utc::now().timestamp() as u64) < offer.expires {
                    #[cfg(target_os = "tvos")]
                    if !crate::television::publisher(&offer.url) {
                        panel.note = "The provider couldn’t open on this TV.".into();
                    }
                    #[cfg(not(target_os = "tvos"))]
                    cx.open_url(&offer.url)
                }
                return;
            }
            offset -= panel.offers.len();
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
                self.query = item.title;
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
        } else if index == form.choices.len() + 1 {
            panel.confirmed = !panel.confirmed;
        } else if index == form.choices.len() + 2
            && let Some(input) = panel.submission()
            && let Some(owner) = state.owner.clone()
        {
            panel.sending = Some(instance::run(async move { owner.submit(input).await }));
            panel.confirmed = false;
            panel.cursor = 0;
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
            .px_2()
            .pb_5();
        let (Some(item), Some(p)) = (&self.detail, &self.requests.panel) else {
            return view.child("Opening details…");
        };
        view = view.track_scroll(&p.scroll);
        let compact = width < 680.;
        let person = item.category == "People"
            || matches!(catalog::identity(item), Some(CatalogId::TmdbPerson(_)));
        let wide = p.backdrop.as_ref().filter(|url| !self.previews.failed(url));
        let art = wide.or(p.preview.as_ref());
        let square = item.shelf == Shelf::Music;
        let art_width = if wide.is_some() {
            if compact {
                width
            } else {
                (width * 0.48).min(740.)
            }
        } else {
            (width * 0.31).clamp(78., if compact { 140. } else { 206. })
        };
        let art_height = if wide.is_some() {
            art_width * 9. / 16.
        } else if square {
            art_width
        } else {
            art_width * 1.5
        };
        let mut description = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .when(!compact, |d| d.flex_1())
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(if compact {
                        29.
                    } else {
                        (width * 0.037).clamp(30., 54.)
                    }))
                    .child(item.title.clone()),
            )
            .child(div().text_sm().child(if p.byline.is_empty() {
                item.subtitle.clone()
            } else {
                p.byline.clone()
            }));
        let synopsis = p.synopsis();
        if !compact && !p.choosing && !synopsis.is_empty() {
            description = description.child(div().mt_2().child(synopsis.clone()));
        }
        let stacked = compact && wide.is_some();
        let mut title = div()
            .flex()
            .flex_none()
            .min_w_0()
            .items_center()
            .when(stacked, |d| d.flex_col().items_start())
            .when(compact, |d| d.gap_3())
            .when(!compact, |d| d.gap_6());
        if let Some(url) = art.filter(|_| !p.choosing) {
            title = title.child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(art_width))
                    .h(px(art_height))
                    .rounded_xl()
                    .overflow_hidden()
                    .bg(rgba((ink << 8) | 16))
                    .when_some(self.previews.visible_url(url.clone(), cx), |d, l| {
                        d.child(l)
                    })
                    .when_some(self.previews.image_url(url), |d, image| {
                        d.child(img(image).size_full().object_fit(ObjectFit::Contain))
                    }),
            );
        }
        title = title.child(description.when(compact && !stacked, |d| d.flex_1()));
        let mut intro = Some(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .flex_none()
                .child(title)
                .when(compact && !synopsis.is_empty() && !p.choosing, |d| {
                    d.child(div().child(synopsis))
                })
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
                .when(p.loading.is_some(), |d| d.child("Loading options…"))
                .when(p.sending.is_some(), |d| d.child("Sending request…"))
                .when(!p.note.is_empty(), |d| d.child(p.note.clone())),
        );
        let offer_start = 1
            + usize::from(p.collapsible())
            + usize::from(p.local.is_some())
            + usize::from(p.form.is_some());
        let credits_start = offer_start + p.offers.len();
        for (i, label) in p.controls().into_iter().enumerate() {
            let id = p.id.clone();
            let expected = label.clone();
            let credit = i
                .checked_sub(credits_start)
                .filter(|&j| j < p.limit && !p.choosing)
                .and_then(|j| p.links.get(j));
            let offer = !p.choosing && (offer_start..credits_start).contains(&i);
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
                                    d.child(img(a).size_full().object_fit(ObjectFit::Contain))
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
            } else if offer && let Some((name, access)) = label.rsplit_once(" · ") {
                button = button
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.to_owned()),
                    )
                    .child(div().text_sm().child(access.to_owned()))
                    .child("↗");
            } else {
                button = button.child(if i == 0 {
                    "‹  Back".to_string()
                } else {
                    label
                });
            }
            let heading = if offer && i == offer_start {
                Some("Where to watch")
            } else if credit.is_some() && i == credits_start {
                Some(if person {
                    "Filmography"
                } else if item.category == "Franchises" {
                    "In this collection"
                } else if item.shelf == Shelf::Music {
                    "Related music"
                } else {
                    "Cast & crew"
                })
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
            row = row.child(button);
            if i == 0 {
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
