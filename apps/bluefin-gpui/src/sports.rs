//! One competition selection drives the scoreboard, sessions and live play log.
//! Each selection owns its requests. Dropping it aborts its network and timer jobs.
use super::*;
use bluefin_catalog::sports::discovery::CompetitionKey;
use chrono::{DateTime, Local, NaiveDate};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

mod feed;
mod field;
mod view;
mod rounds;
pub(crate) use rounds::ROUNDS;
const HOSTED: bool = cfg!(all(target_family = "wasm", feature = "static-site"));
mod watch;
use feed::*;

const STARTERS: &[(&str, &str)] = &[
    ("espn:hockey:nhl", "NHL"),
    ("espn:football:nfl", "NFL"),
    ("espn:basketball:nba", "NBA"),
    ("espn:football:college-football", "College football"),
    (
        "espn:basketball:mens-college-basketball",
        "Men’s college basketball",
    ),
    (
        "espn:basketball:womens-college-basketball",
        "Women’s college basketball",
    ),
    ("espn:baseball:mlb", "MLB"),
    ("espn:basketball:wnba", "WNBA"),
    ("espn:soccer:eng.1", "Premier League"),
    ("espn:soccer:usa.1", "MLS"),
];
const MAX_FAVORITES: usize = 64;
const PLAYS_PER_PAGE: usize = 24;

fn order(saved: Option<Vec<String>>) -> Vec<String> {
    let mut ids = Vec::new();
    for raw in saved.unwrap_or_else(|| STARTERS.iter().map(|(id, _)| id.to_string()).collect()) {
        if let Ok(key) = CompetitionKey::parse(&raw) {
            let id = key.id();
            if !ids.contains(&id) {
                ids.push(id);
                if ids.len() == MAX_FAVORITES {
                    break;
                }
            }
        }
    }
    ids
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Command {
    Publisher(&'static str),
    Round(&'static str),
    League(String),
    More,
    Search,
    Edit,
    Sport(String),
    Favorite(String),
    Move(String, isize),
    Date(i64),
    Event(String),
    Contest(String),
    Back,
    Refresh,
    Page(isize),
    Plays(isize),
    Broadcast(String, String),
    Provider(availability::Link),
    Tune(String, String),
    Read,
}

#[derive(Default)]
struct Page {
    request: Value,
    base: Value,
    summary: Value,
    cursors: Vec<String>,
    play_page: usize,
    editing: bool,
    focus: (usize, usize),
    scroll: ScrollHandle,
    tabs: ScrollHandle,
}
impl Page {
    fn new(request: Value) -> Self {
        Self {
            request,
            ..Default::default()
        }
    }
    fn operation(&self) -> &str {
        text(&self.request, "operation")
    }
    fn input(&self, detail: bool) -> Value {
        let mut request = self.request.clone();
        if detail {
            request["detail"] = json!(true);
        } else if let Some(cursor) = self.cursors.last() {
            request["cursor"] = json!(cursor);
        }
        request
    }
    fn displayed(&self) -> &Value {
        if self.summary.is_null() || !current_enough(&self.base, &self.summary) {
            &self.base
        } else {
            &self.summary
        }
    }
    fn page(&mut self, delta: isize) -> bool {
        match delta {
            1 => {
                let cursor = text(&self.base, "nextCursor");
                if cursor.is_empty()
                    || self.cursors.len() >= 5000
                    || self.cursors.iter().any(|c| c == cursor)
                {
                    return false;
                }
                self.cursors.push(cursor.into());
            }
            -1 => {
                if self.cursors.pop().is_none() {
                    return false;
                }
            }
            _ => self.cursors.clear(),
        }
        self.base = Value::Null;
        self.summary = Value::Null;
        self.scroll = ScrollHandle::new();
        self.focus = (0, 0);
        true
    }
    fn accept(&mut self, mut v: Value, detail: bool) -> bool {
        if !matches_selection(&self.input(detail), &v)
            || !current_enough(if detail { self.displayed() } else { &self.base }, &v)
        {
            return false;
        }
        if detail {
            // A summary can omit the logo from the scoreboard. Reuse only the
            // same team's image from the exact game selected on this page.
            if v["contest"]["kind"] == "teamMatch"
                && v["identity"] == self.base["identity"]
                && let Some(teams) = v["contest"]["participants"].as_array_mut()
            {
                let base = list(&self.base["contest"], "participants");
                for team in teams {
                    if text(team, "logo").is_empty()
                        && let Some(old) = base
                            .iter()
                            .find(|old| old["id"] == team["id"] && old["side"] == team["side"])
                    {
                        team["logo"] = old["logo"].clone();
                    }
                }
            }
            self.summary = v;
        } else {
            self.base = v;
        }
        let pages = list(&self.summary["contest"], "plays")
            .len()
            .saturating_sub(1)
            / PLAYS_PER_PAGE;
        self.play_page = self.play_page.min(pages);
        true
    }
}

#[derive(Default)]
pub(super) struct Sports {
    favorites: Vec<String>,
    names: HashMap<String, String>,
    resolve: VecDeque<String>,
    resolving: Vec<(String, host::Pending)>,
    day: Option<NaiveDate>,
    page: Page,
    history: Vec<Page>,
    commands: Vec<Vec<Command>>,
    pending: Option<(bool, host::Pending)>,
    timer: Option<instance::Job<()>>,
    guide_timer: Option<instance::Job<()>>,
    active: bool,
    load: bool,
    failed: bool,
    notice: String,
}

impl Sports {
    pub(super) fn scroll_offset(&self) -> f32 {
        -f32::from(self.page.scroll.offset().y)
    }

    pub(super) fn page_loading(&self) -> bool {
        self.load || self.pending.is_some()
    }

    fn start(&mut self, saved: Result<Option<Vec<String>>, String>) {
        self.favorites = order(saved.unwrap_or_else(|e| {
            self.notice = e;
            None
        }));
        if let Some(id) = self.favorites.first().cloned() {
            self.select(&id);
        } else {
            self.switch(Page::new(directory(None)));
        }
    }
    fn day(&self) -> NaiveDate {
        self.day.unwrap_or_else(|| Local::now().date_naive())
    }
    fn label(&self, id: &str) -> String {
        if let Some((_, title)) = STARTERS.iter().find(|(key, _)| *key == id) {
            return (*title).into();
        }
        self.names
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.rsplit(':').next().unwrap_or(id).replace('-', " "))
    }
    fn select(&mut self, id: &str) {
        self.history.clear();
        let mut page = Page::new(board(id, self.day()));
        page.focus.1 = self
            .favorites
            .iter()
            .position(|v| v == id)
            .unwrap_or(self.favorites.len());
        page.tabs.scroll_to_item(page.focus.1);
        self.switch(page);
    }
    fn switch(&mut self, page: Page) {
        self.pending = None;
        self.timer = None;
        self.resolve.clear();
        self.resolving.clear();
        self.page = page;
        self.commands.clear();
        self.load = true;
        self.failed = false;
    }
    fn push(&mut self, input: Value) {
        self.history.push(std::mem::take(&mut self.page));
        self.switch(Page::new(input));
    }
    #[cfg(target_os = "tvos")]
    pub(super) fn depth(&self) -> usize {
        self.history.len()
    }
    fn back(&mut self) -> bool {
        let Some(mut page) = self.history.pop() else {
            return false;
        };
        if page.operation() == BOARD && self.page.operation() == DIRECTORY {
            page.focus = (0, self.favorites.len());
        }
        page.scroll.scroll_to_item(page.focus.0);
        self.switch(page);
        true
    }
    fn save(&mut self, command: &Command, persist: impl FnOnce(&[String]) -> Result<(), String>) {
        let mut ids = self.favorites.clone();
        match command {
            Command::Favorite(id) => {
                if let Some(i) = ids.iter().position(|v| v == id) {
                    ids.remove(i);
                } else if ids.len() >= MAX_FAVORITES {
                    self.notice = format!("You can pin up to {MAX_FAVORITES} competitions.");
                    return;
                } else if CompetitionKey::parse(id).is_ok_and(|k| k.id() == *id) {
                    ids.push(id.clone());
                } else {
                    return;
                }
            }
            Command::Move(id, delta) => {
                let Some(i) = ids.iter().position(|v| v == id) else {
                    return;
                };
                let next = i.saturating_add_signed(*delta);
                if next >= ids.len() || next == i {
                    return;
                }
                ids.swap(i, next);
            }
            _ => return,
        }
        if let Err(e) = persist(&ids) {
            self.notice = e;
            return;
        }
        self.favorites = ids;
        if let Command::Move(id, delta) = command {
            self.page.focus.0 = self.page.focus.0.saturating_add_signed(*delta);
            if let Some(i) = self.favorites.iter().position(|v| v == id) {
                self.page.focus.1 = if *delta < 0 && i > 0 {
                    1
                } else if *delta > 0 && i + 1 < self.favorites.len() {
                    2
                } else {
                    0
                };
            }
            self.page.scroll.scroll_to_item(self.page.focus.0);
        }
    }
    fn request(&mut self, detail: bool) {
        self.timer = None;
        self.pending = None;
        self.load = false;
        let input = self.page.input(detail);
        match bluefin_catalog::sports::prepare(&input).and_then(|_| host::sports(input)) {
            Ok(job) => self.pending = Some((detail, job)),
            Err(_) => self.failed = true,
        }
    }
    fn resolve_names(&mut self, cx: &mut Context<Bluefin>) {
        self.resolving.retain_mut(|(id, job)| {
            let Some(reply) = job.poll() else {
                return true;
            };
            if let Ok(v) = reply
                && matches_selection(&json!({"operation":INFO,"competitionId":id}), &v)
            {
                self.names
                    .insert(id.clone(), text(&v["competition"], "name").into());
            }
            false
        });
        while self.resolving.len() < 2 {
            let Some(id) = self.resolve.pop_front() else {
                break;
            };
            if let Ok(mut job) = host::sports(json!({"operation":INFO,"competitionId":id})) {
                job.notify_on_completion(cx);
                self.resolving.push((id, job));
            }
        }
    }
    // A single-contest event takes one tap. We still obtain its exact contest
    // identity from EventContests, including provider order and roster IDs.
    fn open_contest(&mut self, id: &str, single: bool) {
        let Some(row) = list(&self.page.base, "contests")
            .iter()
            .find(|r| r["id"] == id)
        else {
            return;
        };
        let input = contest(&self.page.request, row);
        if bluefin_catalog::sports::prepare(&input).is_err() {
            self.failed = true;
            return;
        }
        if single {
            self.switch(Page::new(input));
        } else {
            self.push(input);
        }
    }
    fn receive(&mut self, detail: bool, result: Result<Value, String>) {
        self.failed = !result.is_ok_and(|v| self.page.accept(v, detail));
        if self.failed || detail {
            return;
        }
        let base = &self.page.base;
        if self.names.len() >= 256 {
            self.names.retain(|id, _| self.favorites.contains(id));
        }
        if let Some(name) = base["competition"]["name"].as_str() {
            self.names
                .insert(text(&base["competition"], "id").to_owned(), name.to_owned());
        }
        match self.page.operation() {
            DIRECTORY if base["kind"] == "competitions" => {
                self.resolve.clear();
                self.resolving.clear();
                for item in list(base, "items") {
                    let id = text(item, "id");
                    if item["nameStatus"] == "publisherName" {
                        self.names.insert(id.into(), text(item, "name").into());
                    } else if !self.names.contains_key(id) {
                        self.resolve.push_back(id.into());
                    }
                }
            }
            EVENT
                if base["total"] == 1
                    && list(base, "contests").len() == 1
                    && base["contests"][0]["kind"] != "unsupported" =>
            {
                let id = text(&base["contests"][0], "id").to_owned();
                self.open_contest(&id, true);
            }
            CONTEST
                if base["contest"]["detailCapabilities"]["summary"] == true
                    && base["contest"]["status"]["state"] != "pre" =>
            {
                self.request(true)
            }
            _ => (),
        }
    }
    fn tick(&mut self, cx: &mut Context<Bluefin>) {
        if !self.active {
            self.active = true;
            if self.page.request.is_null() {
                self.start(host::sports_order());
            }
            self.load = true;
        }
        if self.timer.as_ref().is_some_and(|t| t.poll().is_some()) {
            self.load = true;
        }
        if self.page.operation() == BOARD
            && self.day.is_none()
            && self.page.request["date"] != self.day().to_string()
        {
            self.select(&text(&self.page.request, "competitionId").to_string());
        }
        if let Some((detail, job)) = &self.pending
            && let Some(result) = job.poll()
        {
            let detail = *detail;
            self.pending = None;
            self.receive(detail, result);
        }
        if self.load {
            // A live summary carries the current score too. Refresh that exact
            // selection directly so a slower board never blanks the play log.
            let sport = text(&self.page.base["competition"], "sport");
            let board_state = matches!(sport, "football" | "baseball")
                && self.page.base["contest"]["state"].is_object();
            self.request(!self.page.summary.is_null() && !self.failed && !board_state);
        }
        if let Some((_, job)) = &mut self.pending {
            job.notify_on_completion(cx);
        } else if self.timer.is_none()
            && self.page.operation() != DIRECTORY
            && let Some(seconds) = refresh_interval(self.page.displayed(), self.failed)
        {
            let mut timer = instance::run(async move {
                #[cfg(not(target_family = "wasm"))]
                tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
                #[cfg(target_family = "wasm")]
                host::delay((seconds * 1000) as i32).await;
                Ok(())
            });
            timer.notify_on_completion(cx);
            self.timer = Some(timer);
        }
        self.resolve_names(cx);
    }
    fn pause(&mut self) {
        self.pending = None;
        self.timer = None;
        self.resolving.clear();
        self.resolve.clear();
        self.active = false;
        self.guide_timer = None;
    }
}

impl Bluefin {
    pub(super) fn sports_start(&self) -> Option<DateTime<chrono::Utc>> {
        let page = &self.sports.page;
        let contest = &page.displayed()["contest"];
        if self.shelf != Shelf::Sports
            || page.operation() != CONTEST
            || contest["status"]["state"] == "post"
        {
            return None;
        }
        DateTime::parse_from_rfc3339(text(contest, "date"))
            .ok()
            .map(|t| t.to_utc())
    }

    // A browse filter must not hide an exact guide match in the selected game.
    fn sports_programs(&self) -> impl Iterator<Item = &Tile> {
        self.attached
            .rows
            .iter()
            .chain(&self.library.rows)
            .chain(&self.on_device.rows)
            .filter(|t| t.shelf == Shelf::Sports)
    }

    pub(super) fn sports_tick(&mut self, cx: &mut Context<Self>) {
        if self.shelf == Shelf::Sports && self.player.is_none() && self.detail.is_none() {
            if HOSTED {
                if self.preferences.source_enabled("open-scores") {
                    self.sports.round_tick(cx);
                } else {
                    self.sports.pause();
                    self.sports.load = false;
                    self.sports.page = Page::default();
                }
            } else {
                self.sports.tick(cx);
            }
            if self.library.session.is_some()
                || self.on_device.session.is_some()
                || self.attached.connected
            {
                if self
                    .sports
                    .guide_timer
                    .as_ref()
                    .is_some_and(|job| job.poll().is_some())
                {
                    self.sports.guide_timer = None;
                    self.library.refresh();
                    self.on_device.refresh();
                    self.attached.retry();
                }
                if self.sports.guide_timer.is_none() {
                    let mut timer = instance::run(async move {
                        #[cfg(not(target_family = "wasm"))]
                        tokio::time::sleep(std::time::Duration::from_secs(90)).await;
                        #[cfg(target_family = "wasm")]
                        host::delay(90_000).await;
                        Ok(())
                    });
                    timer.notify_on_completion(cx);
                    self.sports.guide_timer = Some(timer);
                }
            }
        } else if self.sports.active {
            self.sports.pause();
        }
    }
    fn sports_action(&mut self, action: Command, cx: &mut Context<Self>) {
        let s = &mut self.sports;
        s.notice.clear();
        match action {
            Command::Publisher(url) => cx.open_url(url),
            Command::Round(code) => s.open_round(code),
            Command::Refresh if HOSTED => s.load = true,
            Command::League(id) => s.select(&id),
            Command::More => s.push(directory(None)),
            Command::Search => {
                self.browse(Shelf::Search);
                self.finder.scope = search::Scope::Media(Shelf::Sports);
                self.searching = true;
            }
            Command::Edit => s.page.editing = !s.page.editing,
            Command::Sport(id) => s.push(directory(Some(&id))),
            Command::Favorite(_) | Command::Move(_, _) => s.save(&action, host::save_sports_order),
            Command::Date(delta) => {
                let date = s.day().checked_add_signed(chrono::Duration::days(delta));
                if delta == 0 {
                    s.day = None;
                } else if let Some(day) = date
                    && bluefin_catalog::sports::valid_date(&day.to_string())
                {
                    s.day = Some(day);
                }
                let id = text(&s.page.request, "competitionId").to_owned();
                let col = s.page.focus.1;
                s.select(&id);
                s.page.focus = (1, col);
            }
            Command::Event(id) => s.push(event(&s.page.request, &id)),
            Command::Contest(id) => s.open_contest(&id, false),
            Command::Back => {
                if !s.back() {
                    self.in_menu = true;
                }
            }
            Command::Refresh => {
                s.load = true;
                self.library.refresh();
                self.on_device.refresh();
                self.attached.retry();
            }
            Command::Page(delta) => {
                if s.page.page(delta) {
                    s.pending = None;
                    s.load = true;
                    s.failed = false;
                    s.resolve.clear();
                    s.resolving.clear();
                } else {
                    s.failed = true;
                }
            }
            Command::Plays(delta) => {
                s.page.play_page = s.page.play_page.saturating_add_signed(delta);
                s.page.focus = (0, 0);
                s.page.scroll.scroll_to_item(0);
            }
            Command::Tune(source, id) => {
                let selected = self
                    .sports_programs()
                    .find(|t| t.source == source && t.id == id && self.future_show(t))
                    .cloned();
                if let Some(mut t) = selected {
                    self.error.clear();
                    if source == attached::SOURCE {
                        self.attached.start_playback(&t, true);
                    } else {
                        let owner = if source == instance::DEVICE {
                            &self.on_device
                        } else {
                            &self.library
                        };
                        t.title = t.subtitle.clone();
                        match owner.start_playback(&t, true) {
                            Ok(player) => {
                                self.player = Some(player);
                                self.playing = Some(t);
                            }
                            Err(e) => self.error = e,
                        }
                    }
                }
            }
            Command::Provider(link) => {
                let region = self.market_hint.country(&self.preferences.country);
                if watch::links(&s.page.base, region.as_ref().map(|c| c.as_str())).contains(&link)
                    && let Err(error) = link.open(cx)
                {
                    s.notice = error.into();
                }
            }
            Command::Broadcast(source, id) => {
                let selected = self
                    .sports_programs()
                    .find(|t| t.source == source && t.id == id)
                    .cloned();
                if let Some(tile) = selected {
                    self.activate(tile, cx);
                }
            }
            Command::Read => (),
        }
        self.changed(cx);
    }
    pub(super) fn sports_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let s = &mut self.sports;
        let (mut row, mut col) = s.page.focus;
        match key {
            "escape" | "back" => return self.sports_action(Command::Back, cx),
            "tab" => self.in_menu = true,
            "up" if row == 0 => self.in_menu = true,
            "up" => {
                row = (0..row)
                    .rev()
                    .find(|&i| s.commands.get(i).is_some_and(|cells| !cells.is_empty()))
                    .unwrap_or(0)
            }
            "down" => {
                row = (row + 1..s.commands.len())
                    .find(|&i| s.commands.get(i).is_some_and(|cells| !cells.is_empty()))
                    .unwrap_or(row)
            }
            "left" if col == 0 => return self.sports_action(Command::Back, cx),
            "left" => col = col.saturating_sub(1),
            "right" => col += 1,
            "enter" | "space" => {
                if let Some(action) = s.commands.get(row).and_then(|v| v.get(col)).cloned() {
                    self.sports_action(action, cx);
                }
                return;
            }
            _ => return,
        }
        if row != s.page.focus.0 {
            let grid_row = |index: usize| {
                matches!(
                    s.commands.get(index).and_then(|v| v.first()),
                    Some(Command::Event(_) | Command::Contest(_) | Command::Sport(_))
                )
            };
            col = if row == 0 && s.page.operation() == BOARD {
                s.favorites
                    .iter()
                    .position(|id| *id == s.page.request["competitionId"])
                    .unwrap_or(s.favorites.len())
            } else if grid_row(row) && grid_row(s.page.focus.0) {
                col
            } else {
                0
            };
        }
        col = col.min(s.commands.get(row).map_or(0, |v| v.len().saturating_sub(1)));
        s.page.focus = (row, col);
        s.page.scroll.scroll_to_item(row);
        if row == 0 {
            s.page.tabs.scroll_to_item(col);
        }
    }
}

impl Sports {
    pub(super) fn allows_preview(&self, url: &str) -> bool {
        let Some(path) = url.strip_prefix("https://a.espncdn.com/i/teamlogos/") else {
            return false;
        };
        if !self.active
            || url.len() > 256
            || !path.ends_with(".png")
            || path.contains("..")
            || path.contains("//")
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
        {
            return false;
        }
        let v = self.page.displayed();
        list(v, "events")
            .iter()
            .chain(list(v, "contests"))
            .chain(v.get("contest"))
            .flat_map(|game| list(game, "participants"))
            .any(|p| p["logo"] == url)
    }
}

#[cfg(test)]
mod tests;
