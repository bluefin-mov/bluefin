//! Search the catalog configured by the library owner. A discovery result
//! never has playback authority. Only its issuing account may fetch a form.
use super::*;
use bluefin_contract::discovery::{ActionForm, ActionReceipt, DiscoveryPage, SubmitAction};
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
    async fn search(&self, query: String) -> Result<Vec<Tile>, String> {
        #[cfg(target_family = "wasm")]
        host::delay(360).await;
        #[cfg(not(target_family = "wasm"))]
        tokio::time::sleep(std::time::Duration::from_millis(360)).await;
        let value = match self {
            Self::Apple => attached::request(json!({"op":"discover","query":query})).await?,
            Self::Library(s) => {
                let Ok(caps) =
                    protocol::request(&s.base, &s.token, "GET", "Bluefin/Capabilities", &[], None)
                        .await
                else {
                    return Ok(vec![]);
                };
                if caps["protocolVersion"] != 1 || caps["discovery"]["search"] != true {
                    return Ok(vec![]);
                }
                let mut page = protocol::request(
                    &s.base,
                    &s.token,
                    "GET",
                    "Bluefin/Discovery/Search",
                    &[("query", query)],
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
        tiles(value)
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

fn tiles(value: Value) -> Result<Vec<Tile>, String> {
    let page: DiscoveryPage = serde_json::from_value(value).map_err(|_| "Invalid catalog")?;
    if page.results.len() > 100 || page.page != 1 {
        return Err("Invalid catalog page".into());
    }
    let mut unique = BTreeSet::new();
    Ok(page
        .results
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
                _ => return None,
            };
            let label = match item.availability.as_str() {
                "available" => return None,
                "requested" => "Already requested",
                "partiallyAvailable" => "Partially available",
                _ if !item.actions.is_empty() => "Available to request",
                _ => "Catalog",
            };
            let ticket = item
                .actions
                .first()
                .map(|a| a.id)
                .filter(|id| !id.is_nil() && item.availability != "requested");
            Some(Tile {
                source: SOURCE.into(),
                source_title: "Connected catalog".into(),
                id: item.id.to_string(),
                title: item.title,
                description: item.overview,
                subtitle: label.into(),
                category: shelf.title().into(),
                credit: String::new(),
                shelf,
                source_url: String::new(),
                action: Action::Browse,
                preview: None,
                parent: None,
                countries: Vec::new(),
                plan: json!({"ticket":ticket}),
            })
        })
        .collect())
}

#[derive(Default)]
pub struct Directory {
    owner: Option<Owner>,
    query: String,
    pub rows: Vec<Tile>,
    pub status: String,
    pending: Option<instance::Job<Vec<Tile>>>,
    panel: Option<Panel>,
}
#[derive(Default)]
struct Panel {
    id: String,
    form: Option<ActionForm>,
    loading: Option<instance::Job<ActionForm>>,
    sending: Option<instance::Job<ActionReceipt>>,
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
    fn controls(&self) -> Vec<String> {
        let mut labels = vec!["Back to results".to_owned()];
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
            if state.owner.is_some() {
                *state = Directory::default();
            }
            if self.detail.as_ref().is_some_and(|t| t.source == SOURCE) {
                self.detail = None;
            }
            return;
        };
        if state.query != query || !state.owner.as_ref().is_some_and(|o| o.same(&owner)) {
            if self.detail.as_ref().is_some_and(|t| t.source == SOURCE) {
                self.detail = None;
            }
            let search = owner.clone();
            let q = query.to_owned();
            *state = Directory {
                owner: Some(owner.clone()),
                query: query.into(),
                pending: Some(instance::run(async move { search.search(q).await })),
                ..Default::default()
            };
        }
        if let Some(job) = &mut state.pending {
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                state.pending = None;
                match result {
                    Ok(rows) => state.rows = rows,
                    Err(_) => state.status = "The connected catalog couldn’t be searched.".into(),
                }
            }
        }
        let Some(item) = self.detail.as_ref().filter(|t| t.source == SOURCE) else {
            state.panel = None;
            return;
        };
        if state.panel.as_ref().is_none_or(|p| p.id != item.id) {
            let ticket = state
                .rows
                .iter()
                .find(|r| r.id == item.id)
                .and_then(|t| t.plan["ticket"].as_str())
                .and_then(|id| Uuid::parse_str(id).ok());
            state.panel = Some(Panel {
                id: item.id.clone(),
                loading: ticket.map(|id| instance::run(async move { owner.form(id).await })),
                ..Default::default()
            });
        }
        let Some(p) = &mut state.panel else { return };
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
        if let Some(job) = &mut p.sending {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                p.sending = None;
                p.form = None;
                p.cursor = 0;
                p.scroll.scroll_to_item(0);
                match reply {
                    Ok(r) if r.status == "submitted" => {
                        p.note = r.message.chars().take(800).collect();
                        if let Some(row) = state.rows.iter_mut().find(|r| r.id == p.id) {
                            row.subtitle = "Already requested".into();
                            row.plan = Value::Null;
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
    fn request_action(&mut self, index: usize) {
        if index == 0 {
            self.detail = None;
            return;
        }
        let state = &mut self.requests;
        let Some(panel) = &mut state.panel else {
            return;
        };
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
    pub(super) fn request_key(&mut self, key: &str) {
        let Some(panel) = &mut self.requests.panel else {
            self.detail = None;
            return;
        };
        match key {
            "back" | "escape" | "left" => self.detail = None,
            "up" | "down" => {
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
                self.request_action(i)
            }
            _ => {}
        }
    }
    pub(super) fn request_page(&self, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let mut view = div()
            .id("request-form")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .gap_3()
            .p_3();
        let (Some(item), Some(p)) = (&self.detail, &self.requests.panel) else {
            return view.child("Looking up request options…");
        };
        view = view.track_scroll(&p.scroll);
        let mut intro = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_3xl()
                    .font_weight(FontWeight::BOLD)
                    .child(item.title.clone()),
            )
            .child(item.subtitle.clone())
            .child(item.description.clone());
        if let Some(form) = &p.form {
            intro = intro.child(form.notice.clone());
        }
        if p.loading.is_some() {
            intro = intro.child("Loading options…")
        }
        if p.sending.is_some() {
            intro = intro.child("Sending request…")
        }
        if !p.note.is_empty() {
            intro = intro.child(p.note.clone())
        }
        for (i, label) in p.controls().into_iter().enumerate() {
            let id = p.id.clone();
            let button = div()
                .id(("catalog-action", i))
                .cursor_pointer()
                .p_3()
                .rounded_xl()
                .bg(rgba((ink << 8) | 20))
                .when(i == p.cursor, |d| {
                    d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.requests.panel.as_ref().is_some_and(|p| p.id == id) {
                        this.request_action(i);
                        this.changed(cx);
                    }
                }));
            if i == 0 {
                view = view.child(std::mem::replace(&mut intro, div()).child(button))
            } else {
                view = view.child(div().flex_none().child(button))
            }
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bluefin_contract::discovery::ActionChoice;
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
        let rows=tiles(json!({"results":[item(1,"available"),item(2,"requested"),item(3,"unknown"),item(3,"unknown")],"page":1,"totalPages":1})).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].plan["ticket"].is_null());
        assert_eq!(rows[1].plan["ticket"], Uuid::from_u128(12).to_string());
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
