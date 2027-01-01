use super::*;

// Resolve guide identity once per source and page. Attached projections do
// not have an Item in the ordinary library object store.
#[derive(Clone, Copy)]
struct BroadcastAiring<'a> {
    start: i64,
    end: i64,
    station: Option<uuid::Uuid>,
    channel: &'a str,
}

struct BroadcastGuide<'a> {
    programmes: HashMap<uuid::Uuid, BroadcastAiring<'a>>,
    channels: HashMap<uuid::Uuid, &'a str>,
    objects: Option<&'a HashMap<uuid::Uuid, bluefin_universal::protocol::Item>>,
}

fn broadcast_bounds(start: &str, end: &str) -> Option<(i64, i64)> {
    let start = DateTime::parse_from_rfc3339(start).ok()?.timestamp();
    let end = DateTime::parse_from_rfc3339(end).ok()?.timestamp();
    (start < end).then_some((start, end))
}

impl<'a> BroadcastGuide<'a> {
    fn new(
        schedule: &'a guide::Schedule,
        rows: &'a [Tile],
        objects: Option<&'a HashMap<uuid::Uuid, bluefin_universal::protocol::Item>>,
    ) -> Self {
        let channels: HashMap<_, _> = rows
            .iter()
            .filter(|t| matches!(t.category.as_str(), "TvChannel" | "LiveTvChannel"))
            .filter_map(|t| Some((uuid::Uuid::parse_str(&t.id).ok()?, t.title.as_str())))
            .collect();
        let mut programmes = HashMap::new();
        for p in schedule.programmes() {
            let Some(id) = p.id else { continue };
            let Some((start, end)) = broadcast_bounds(&p.start, &p.end) else {
                continue;
            };
            let station = uuid::Uuid::parse_str(&p.channel_id)
                .ok()
                .filter(|id| !id.is_nil());
            let channel = station
                .and_then(|id| {
                    channels.get(&id).copied().or_else(|| {
                        objects
                            .and_then(|items| items.get(&id))
                            .filter(|i| matches!(i.kind.as_str(), "TvChannel" | "LiveTvChannel"))
                            .map(|i| i.name.as_str())
                    })
                })
                .unwrap_or("");
            // Keep the guide's established first match for a programme ID.
            programmes.entry(id).or_insert(BroadcastAiring {
                start,
                end,
                station,
                channel,
            });
        }
        Self {
            programmes,
            channels,
            objects,
        }
    }

    fn airing(&self, id: &str) -> Option<BroadcastAiring<'a>> {
        let id = uuid::Uuid::parse_str(id).ok()?;
        if let Some(i) = self
            .objects
            .and_then(|objects| objects.get(&id))
            .filter(|i| matches!(i.kind.as_str(), "Program" | "LiveTvProgram"))
        {
            // The ordinary library's direct Item takes precedence, matching
            // guide activation. An invalid direct Item cannot inherit a row.
            if i.name.trim().is_empty() {
                return None;
            }
            let station = i.channel_id.filter(|id| !id.is_nil())?;
            let (start, end) = broadcast_bounds(i.start_date.as_deref()?, i.end_date.as_deref()?)?;
            let channel = i
                .channel_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| self.channels.get(&station).copied())
                .or_else(|| {
                    self.objects
                        .and_then(|items| items.get(&station))
                        .filter(|i| matches!(i.kind.as_str(), "TvChannel" | "LiveTvChannel"))
                        .map(|i| i.name.as_str())
                })
                .unwrap_or("");
            return Some(BroadcastAiring {
                start,
                end,
                station: Some(station),
                channel,
            });
        }
        self.programmes.get(&id).copied()
    }
}

struct BroadcastRow<'a> {
    tile: &'a Tile,
    airing: BroadcastAiring<'a>,
    live: bool,
}

fn broadcast_rows<'a>(
    tiles: impl Iterator<Item = &'a Tile>,
    guides: &HashMap<&str, BroadcastGuide<'a>>,
    now: i64,
) -> Vec<BroadcastRow<'a>> {
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::new();
    for tile in tiles {
        if tile.shelf != Shelf::Sports || watch::unavailable(tile).is_some() {
            continue;
        }
        let Some(airing) = guides
            .get(tile.source.as_str())
            .and_then(|g| g.airing(&tile.id))
        else {
            continue;
        };
        let live = airing.start <= now && now < airing.end;
        if !(live && watch::verified(tile, now)
            || airing.start > now && matches!(tile.category.as_str(), "Program" | "LiveTvProgram"))
        {
            continue;
        }
        // A title is not an airing. Keep other stations, times and source
        // libraries. Only collapse duplicate projections of the same airing.
        let unknown_station = if airing.station.is_none() {
            tile.id.as_str()
        } else {
            ""
        };
        if seen.insert((
            tile.source.as_str(),
            airing.station,
            unknown_station,
            airing.start,
            airing.end,
            tile.title.as_str(),
        )) {
            rows.push(BroadcastRow { tile, airing, live });
        }
    }
    rows.sort_by(|a, b| {
        (
            !a.live,
            a.airing.start,
            a.airing.end,
            a.airing.channel,
            &a.tile.title,
            &a.tile.source,
            &a.tile.id,
        )
            .cmp(&(
                !b.live,
                b.airing.start,
                b.airing.end,
                b.airing.channel,
                &b.tile.title,
                &b.tile.source,
                &b.tile.id,
            ))
    });
    rows
}

impl BroadcastRow<'_> {
    fn labels(&self) -> String {
        let mut labels = Vec::new();
        if self.live {
            labels.push("Watch live".to_string());
        }
        if let Some(date) = chrono::DateTime::from_timestamp(self.airing.start, 0) {
            labels.push(
                date.with_timezone(&Local)
                    .format("%a, %b %-d · %-I:%M %p")
                    .to_string(),
            );
        }
        if !self.airing.channel.trim().is_empty() {
            labels.push(self.airing.channel.to_string());
        }
        if !self.tile.source_title.is_empty()
            && self.tile.source_title != self.airing.channel
            && self.tile.source_title != self.tile.title
        {
            labels.push(self.tile.source_title.clone());
        }
        labels.join("  ·  ")
    }
}

impl View<'_, '_> {
    fn round_view(&mut self) {
        if self.app.preferences.source_enabled("open-scores") {
            let s = &self.app.sports;
            let board = &s.page.base;
            let mut tabs = div().flex().flex_none().flex_wrap().gap_2();
            for &(code, name) in ROUNDS {
                let label = if s.page.request["league"] == code { format!("✓ {name}") } else { name.into() };
                tabs = tabs.child(self.pill(Command::Round(code), label));
            }
            tabs = tabs.child(self.pill(Command::Refresh, "Refresh"));
            self.heading("Matchday");
            self.add(tabs);
            let credit = self.pill(Command::Publisher("https://www.openligadb.de/en/license"),
                "Data from OpenLigaDB · ODbL 1.0 ↗");
            self.add(credit);
            if s.failed || board["stale"] == true {
                self.message(if board.is_null() { "Scores unavailable. Use the league links below." }
                    else { "Update unavailable. Scores may be out of date." });
            } else if board.is_null() {
                self.message("Checking scores…");
            }
            if let Some(time) = local_time(text(board, "fetchedAt"), "%b %-d · %-I:%M %p") {
                self.message(format!("Last checked {time}"));
            }
            for game in list(board, "matches") {
                let date = local_time(text(game, "matchDateTimeUTC"), "%a, %b %-d · %-I:%M %p").unwrap_or_default();
                let (score, goals) = rounds::result(game);
                let mut card = div().flex().flex_col().gap_1().pl_2().py_2()
                    .child(div().text_sm().child(date))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(score));
                for play in goals {
                    card = card.child(div().text_sm().child(play));
                }
                self.read(card);
            }
        }
        let mut actions = div().flex().flex_none().flex_wrap().gap_2()
            .child(self.pill(Command::Search, "Search sports"));
        for &(name, url) in rounds::OFFICIAL {
            actions = actions.child(self.pill(Command::Publisher(url), name));
        }
        self.broadcasts();
        self.heading("League sites");
        self.add(actions);
        // Hosted scores have a separate provider catalog. Opening an official
        // channel must never label a particular match as verified.
        self.heading("Broadcasters");
        let prime = self.pill(Command::Publisher(watch::PRIME_TWITCH), "Try the Twitch player");
        self.add(prime);
        self.message("Some broadcasts only play on Twitch. Use the game’s broadcaster link to open the provider directly.");
    }
}

fn local_time(stamp: &str, fmt: &str) -> Option<String> {
    DateTime::parse_from_rfc3339(stamp)
        .ok()
        .map(|t| t.with_timezone(&Local).format(fmt).to_string())
}
fn status(row: &Value) -> String {
    let s = &row["status"];
    let detail = text(s, "detail");
    match text(s, "state") {
        "in" => {
            let mut parts = vec!["Live".to_string()];
            if !detail.is_empty() && detail != "In Progress" {
                parts.push(detail.to_string());
            } else if let Some(period) = s["period"].as_u64() {
                parts.push(format!("Period {period}"));
            }
            if let Some(clock) = s["clock"].as_str().filter(|v| !detail.contains(v)) {
                parts.push(clock.into());
            }
            parts.join("  ·  ")
        }
        "pre"
            if ["postponed", "delayed", "cancel", "suspend"]
                .iter()
                .any(|v| detail.to_ascii_lowercase().contains(v)) =>
        {
            detail.into()
        }
        "pre" => local_time(text(row, "date"), "%a, %b %-d  ·  %-I:%M %p").unwrap_or_else(|| {
            if detail.is_empty() {
                "Scheduled"
            } else {
                detail
            }
            .to_owned()
        }),
        "post" if detail.is_empty() => "Final".into(),
        _ if detail.is_empty() => local_time(text(row, "date"), "%a, %b %-d  ·  %-I:%M %p")
            .unwrap_or_else(|| "Status unavailable".into()),
        _ => detail.to_owned(),
    }
}
// Broadcast networks schedule multiple games on the same day. Never use
// a network name alone to tune or present a recording action.
fn covers_game(c: &Value, title: &str, (start, end): (i64, i64)) -> bool {
    let status = &c["status"];
    let detail = text(status, "detail").to_ascii_lowercase();
    if status["state"] == "post" || status["completed"] == true
        || ["postponed", "cancel", "suspend"].iter().any(|word| detail.contains(word))
    {
        return false;
    }
    let Ok(at) = chrono::DateTime::parse_from_rfc3339(text(c, "date")) else {
        return false;
    };
    let at = at.timestamp();
    if !(start..end).contains(&at) || start.abs_diff(at) > 3600 {
        return false;
    }
    let words = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
    };
    let title = words(title);
    let people = list(c, "participants");
    if c["participantCount"]
        .as_u64()
        .unwrap_or(people.len() as u64)
        != 2
    {
        let name = words(text(c, "name"));
        return name.len() >= 3 && title.windows(name.len()).any(|part| part == name);
    }
    let [first, second] = people else {
        return false;
    };
    let names = [first, second].map(|p| words(text(p, "name")));
    names[0] != names[1]
        && names
            .iter()
            .all(|name| !name.is_empty() && title.windows(name.len()).any(|part| part == name))
}

#[test]
fn broadcast_requires_two_teams_and_the_scheduled_start() {
    let game = serde_json::json!({"date":"2026-01-01T00:00:00Z",
        "participants":[{"name":"Red City"},{"name":"Blue Lake"}]});
    let time = (1767225600, 1767232800);
    assert!(covers_game(&game, "Live · Blue Lake at Red City", time));
    assert!(!covers_game(&game, "Red City v Blue Lakes", time));
    assert!(!covers_game(
        &game,
        "Blue Lake at Red City",
        (time.1, time.1 + 7200)
    ));
    assert!(!covers_game(&game, "Game day · Red City", time));
    let mut cancelled = game;
    cancelled["status"] = serde_json::json!({"state":"pre","detail":"Canceled"});
    assert!(!covers_game(&cancelled, "Blue Lake at Red City", time));
}

fn team(c: &Value, side: &str) -> String {
    let Some(p) = list(c, "participants").iter().find(|p| p["side"] == side) else {
        return String::new();
    };
    p["abbreviation"]
        .as_str()
        .unwrap_or_else(|| text(p, "name"))
        .to_owned()
}
fn segment_line(p: &Value) -> String {
    list(p, "segments")
        .iter()
        .map(|s| {
            let mut value = text(s, "value").to_owned();
            if let Some(tie) = s["tiebreak"].as_str() {
                value.push_str(&format!(" ({tie})"));
            }
            if let Some(label) = s["label"].as_str() {
                format!("{label}  {value}")
            } else if let Some(period) = s["period"].as_u64() {
                format!("P{period}  {value}")
            } else {
                value
            }
        })
        .collect::<Vec<_>>()
        .join("  ·  ")
}
fn play_line(play: &Value, away: &str, home: &str) -> String {
    let mut parts = Vec::new();
    if let Some(n) = play["period"].as_u64() {
        parts.push(format!("P{n}"));
    }
    if let Some(clock) = play["clock"].as_str() {
        parts.push(clock.to_owned());
    }
    if let (Some(a), Some(h)) = (play["awayScore"].as_str(), play["homeScore"].as_str()) {
        parts.push(format!("{away} {a}  –  {home} {h}"));
    }
    parts.join("  ·  ")
}

// The same rows supply click targets and directional focus, even as a refresh
// changes the number of games or a tournament advances to the next page.
struct View<'a, 'cx> {
    app: &'a Bluefin,
    cx: &'a mut Context<'cx, Bluefin>,
    ink: u32,
    wide: bool,
    width: f32,
    rows: Vec<gpui::AnyElement>,
    commands: Vec<Vec<Command>>,
    current: Vec<Command>,
}
impl View<'_, '_> {
    fn button(&mut self, command: Command) -> gpui::Stateful<gpui::Div> {
        let focus = (self.rows.len(), self.current.len());
        let selected = !cfg!(target_os = "tvos")
            && !self.app.in_menu
            && self.app.sports.page.focus == focus;
        let ink = self.ink;
        self.current.push(command.clone());
        div()
            .id(gpui::SharedString::from(format!(
                "sports-{}-{command:?}",
                focus.0
            )))
            .flex()
            .items_center()
            .min_h(px(44.))
            .min_w(px(44.))
            .gap_2()
            .rounded(px(17.))
            .border_2()
            .border_color(if selected { rgb(ink) } else { rgba(0) })
            .bg(rgba((ink << 8) | 17))
            .hover(move |d| d.bg(rgba((ink << 8) | 32)))
            .cursor_pointer()
            .px_3()
            .py_2()
            .on_click(self.cx.listener(move |app, _, _, cx| {
                app.in_menu = false;
                app.sports.page.focus = focus;
                app.sports_action(command.clone(), cx)
            }))
    }
    fn pill(
        &mut self,
        command: Command,
        label: impl Into<gpui::SharedString>,
    ) -> gpui::Stateful<gpui::Div> {
        self.button(command)
            .flex_none()
            .justify_center()
            .rounded_full()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .child(label.into())
    }
    fn add(&mut self, content: impl IntoElement) {
        self.rows.push(content.into_any_element());
        self.commands.push(std::mem::take(&mut self.current));
    }
    fn read(&mut self, content: gpui::Div) {
        let selected = !cfg!(target_os = "tvos")
            && !self.app.in_menu
            && self.app.sports.page.focus.0 == self.rows.len();
        self.current.push(Command::Read);
        self.add(content.flex_none().border_l_2().border_color(if selected {
            rgb(self.ink)
        } else {
            rgba(0)
        }));
    }
    fn heading(&mut self, title: impl Into<gpui::SharedString>) {
        self.add(
            div()
                .flex_none()
                .pt_2()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        );
    }
    fn message(&mut self, message: impl Into<gpui::SharedString>) {
        self.add(div().flex_none().text_sm().text_color(rgb(material::secondary(self.ink))).child(message.into()));
    }
    fn toolbar(&mut self) {
        let s = &self.app.sports;
        let page = &s.page;
        let id = text(&page.request, "competitionId");
        let bar = div().flex().items_center().gap_2().flex_none();
        if page.operation() == BOARD {
            let mut tabs = div()
                .id("sports-tabs")
                .min_w_0()
                .flex_1()
                .flex()
                .gap_2()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&page.tabs);
            for key in &s.favorites {
                let tab = self
                    .pill(Command::League(key.clone()), s.label(key))
                    .max_w_full()
                    .text_center()
                    .when(key == id, |d| {
                        d.bg(rgb(material::LILAC)).text_color(rgb(NAVY))
                    });
                tabs = tabs.child(tab);
            }
            // Keep the league strip wide enough to reveal the focused pill
            // without changing the order of the remote's focus targets.
            let mut action = |command, label: &'static str, icon| {
                if self.width < 480. {
                    self.button(command)
                        .flex_none()
                        .w(px(44.))
                        .px_0()
                        .justify_center()
                        .rounded_full()
                        .child(nav_icon(icon).size(px(20.)).text_color(rgb(self.ink)))
                } else {
                    self.pill(command, label)
                }
            };
            let search = action(Command::Search, "Search", Shelf::Search);
            let more = action(Command::More, "More…", Shelf::More);
            self.add(bar.child(tabs).child(search).child(more));
            let today = s.day().format("%a, %b %-d").to_string();
            let date = div()
                .flex()
                .items_center()
                .flex_none()
                .gap_2()
                .child(self.pill(Command::Date(-1), "‹"))
                .child(
                    div()
                        .flex_1()
                        .text_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(today),
                )
                .child(self.pill(Command::Date(1), "›"))
                .child(self.pill(Command::Date(0), "Today"));
            self.add(date);
            let title = page.base["competition"]["name"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| s.label(id));
            let fav = if s.favorites.iter().any(|v| v == id) {
                "Unpin"
            } else {
                "Pin"
            };
            let row = div()
                .flex()
                .items_center()
                .gap_2()
                .flex_none()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(self.pill(Command::Favorite(id.to_owned()), fav))
                .child(self.pill(Command::Refresh, if s.failed { "Retry" } else { "Refresh" }));
            self.add(row);
        } else {
            let title = match page.operation() {
                DIRECTORY => page.request["sport"]
                    .as_str()
                    .map(sport_name)
                    .unwrap_or_else(|| "More sports".into()),
                _ => s.label(id),
            };
            let row = bar
                .child(self.pill(Command::Back, "‹ Back"))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(self.pill(Command::Refresh, if s.failed { "Retry" } else { "Refresh" }));
            self.add(row);
        }
    }
    fn directory(&mut self) {
        let s = &self.app.sports;
        let p = &s.page;
        let root = p.request["sport"].is_null();
        if root {
            if !s.favorites.is_empty() {
                let edit = self.pill(Command::Edit, if p.editing { "Done" } else { "Edit" });
                self.add(div().flex().flex_none().items_center().justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Favorites"))
                    .child(edit));
                if !p.editing {
                    let columns = (self.width / 116.).floor().clamp(2., 6.) as usize;
                    for group in s.favorites.chunks(columns) {
                        let mut row = div().flex().flex_none().gap_2();
                        for id in group {
                            let label = match id.as_str() {
                                "espn:soccer:eng.1" => "EPL".to_owned(),
                                "espn:football:college-football" => "NCAAF".to_owned(),
                                "espn:basketball:mens-college-basketball" => "Men’s CBB".to_owned(),
                                "espn:basketball:womens-college-basketball" => "Women’s CBB".to_owned(),
                                _ => s.label(id),
                            };
                            row = row.child(self.button(Command::League(id.clone()))
                                .flex_1().min_w_0().px_1().justify_center().text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .bg(rgba((PERIWINKLE << 8) | 46))
                                .role(gpui::Role::Button)
                                .aria_label(s.label(id))
                                .child(div().min_w_0().truncate().child(label)));
                        }
                        for _ in group.len()..columns {
                            row = row.child(div().min_w_0().flex_1());
                        }
                        self.add(row);
                    }
                }
            }
            if p.editing {
                for (i, id) in s.favorites.iter().enumerate() {
                    let row = div()
                        .flex()
                        .gap_1()
                        .flex_none()
                        .items_center()
                        .child(
                            self.button(Command::League(id.clone()))
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .overflow_hidden()
                                        .child(s.label(id)),
                                ),
                        )
                        .when(i > 0, |d| {
                            d.child(self.pill(Command::Move(id.clone(), -1), "↑"))
                        })
                        .when(i + 1 < s.favorites.len(), |d| {
                            d.child(self.pill(Command::Move(id.clone(), 1), "↓"))
                        })
                        .child(self.pill(Command::Favorite(id.clone()), "Unpin"));
                    self.add(row);
                }
            }
            self.heading("Browse by sport");
            let columns = (self.width / 160.).floor().clamp(1., 4.) as usize;
            for group in list(&p.base, "items").chunks(columns) {
                let mut row = div().flex().flex_none().gap_2();
                for sport in group {
                    row = row.child(
                        self.button(Command::Sport(text(sport, "sport").into()))
                            .flex_1().min_w_0().text_sm().rounded(px(12.))
                            .child(div().min_w_0().flex_1().child(sport_name(text(sport, "name"))))
                            .child(material::chevron(self.ink)),
                    );
                }
                for _ in group.len()..columns {
                    row = row.child(div().min_w_0().flex_1());
                }
                self.add(row);
            }
        } else {
            for row in list(&p.base, "items") {
                let id = text(row, "id");
                let fav = if s.favorites.iter().any(|v| v == id) {
                    "Unpin"
                } else {
                    "Pin"
                };
                let title = s.label(id);
                let row = div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .gap_2()
                    .child(
                        self.button(Command::League(id.into()))
                            .flex_1()
                            .min_w_0()
                            .child(div().min_w_0().flex_1().overflow_hidden().child(title)),
                    )
                    .child(self.pill(Command::Favorite(id.into()), fav));
                self.add(row);
            }
        }
    }
    fn participant(&self, person: &Value, started: bool, detail: bool) -> gpui::Div {
        let mut crest = div()
            .relative()
            .flex_none()
            .size(px(40.))
            .flex()
            .items_center()
            .justify_center();
        let url = text(person, "logo");
        let allowed = !url.is_empty() && self.app.sports.allows_preview(url);
        if allowed && let Some(image) = self.app.previews.image_url(url) {
            crest = crest
                .rounded_full()
                .bg(rgb(crate::cinema::marks::background(&image)))
                .child(img(image).size(px(31.)).object_fit(ObjectFit::Contain));
        } else {
            let initials = person["abbreviation"]
                .as_str()
                .filter(|s| s.chars().count() <= 4)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    text(person, "name")
                        .split_whitespace()
                        .take(2)
                        .filter_map(|name| name.chars().next())
                        .collect()
                });
            crest = crest
                .rounded_full()
                .bg(rgba((self.ink << 8) | 21))
                .text_xs()
                .child(initials);
            if allowed && let Some(view) = self.app.previews.visible_url(url.to_owned(), self.cx) {
                crest = crest.child(view);
            }
        }
        let name = text(person, "name").to_owned();
        let mut line = div().flex().items_center().gap_3().child(crest).child(
            div()
                .min_w_0()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        );
        if started && let Some(score) = person["score"].as_str() {
            line = line.child(
                div()
                    .flex_none()
                    .text_size(px(if detail { 28. } else { 23. }))
                    .font_weight(FontWeight::BOLD)
                    .child(score.to_owned()),
            );
        }
        let mut row = div().flex().flex_col().gap_1().child(line);
        if detail {
            let segments = segment_line(person);
            if !segments.is_empty() {
                row = row.child(div().text_sm().child(segments));
            }
        }
        row
    }
    fn score(&self, game: &Value, detail: bool) -> gpui::Div {
        let live = game["status"]["state"] == "in";
        let mut panel = div().flex().flex_col().flex_1().min_w_0().gap_2().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(live, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .size(px(9.))
                            .rounded_full()
                            .bg(rgb(if self.ink == NAVY { 0xb12d20 } else { 0xff8f72 })),
                    )
                })
                .child(
                    div()
                        .text_sm()
                        .when(self.app.television, |d| d.text_size(px(17.)))
                        .text_color(rgb(if live {
                            self.ink
                        } else {
                            material::secondary(self.ink)
                        }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(status(game)),
                ),
        );
        let people = list(game, "participants");
        if game["kind"] == "teamMatch" || game["kind"] == "athleteMatch" {
            if let Some(group) = game["grouping"]["name"]
                .as_str()
                .or_else(|| game["round"].as_str())
            {
                panel = panel.child(div().text_sm().child(group.to_string()));
            }
            let started = game["status"]["state"] != "pre";
            // A compact head-to-head card keeps both scores on the same
            // baseline. The detail view retains full names and segment scores.
            if !detail && people.len() == 2 && game["kind"] == "teamMatch" {
                let (away, home) = if people[0]["side"] == "home" {
                    (&people[1], &people[0])
                } else {
                    (&people[0], &people[1])
                };
                let side = |p: &Value, right: bool| {
                    let mut short = p.clone();
                    if let Some(abbr) = p["abbreviation"]
                        .as_str()
                        .filter(|s| !s.is_empty() && s.chars().count() <= 5)
                    {
                        short["name"] = abbr.into();
                    }
                    let score = if started {
                        text(p, "score").to_owned()
                    } else {
                        String::new()
                    };
                    let badge = self.participant(&short, false, false);
                    let points = div()
                        .flex_none()
                        .text_size(px(if self.app.television { 32. } else { 25. }))
                        .font_weight(FontWeight::BOLD)
                        .child(score);
                    let cell = div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .justify_between()
                        .items_center()
                        .gap_1();
                    if right {
                        cell.child(points).child(badge)
                    } else {
                        cell.child(badge).child(points)
                    }
                };
                return panel.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(side(away, false))
                        .child(
                            div()
                                .text_color(rgb(material::secondary(self.ink)))
                                .text_xs()
                                .child(if started { "–" } else { "at" }),
                        )
                        .child(side(home, true)),
                );
            }
            for p in people
                .iter()
                .filter(|p| p["side"] != "home")
                .chain(people.iter().filter(|p| p["side"] == "home"))
            {
                panel = panel.child(self.participant(p, started, detail));
            }
        } else {
            panel = panel.child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text(game, "name").to_owned()),
            );
            let count = if let Some(n) = game["participantCount"].as_u64() {
                format!("{n} participants")
            } else if let Some(n) = game["contestCount"].as_u64() {
                format!("{n} contests")
            } else {
                String::new()
            };
            if !count.is_empty() {
                panel = panel.child(div().text_sm().child(count));
            }
        }
        panel
    }
    fn games(&mut self) {
        let page = &self.app.sports.page;
        let event = page.operation() == EVENT;
        if event && page.base["event"]["name"].is_string() {
            self.heading(text(&page.base["event"], "name").to_owned());
        }
        let games = list(&page.base, if event { "contests" } else { "events" });
        // Score changes move events into their current section. A click still
        // captures the provider's event ID, never the previous row number.
        let mut groups = vec![
            ("Live now", Vec::new()),
            ("Upcoming", Vec::new()),
            ("Final scores", Vec::new()),
            ("Other events", Vec::new()),
        ];
        for game in games {
            let group = match text(&game["status"], "state") {
                "in" => 0,
                "pre" => 1,
                "post" => 2,
                _ => 3,
            };
            groups[group].1.push(game);
        }
        groups.retain(|g| !g.1.is_empty());
        self.app.shelves.sort(Shelf::Sports, &mut groups, |g| g.0);
        let deck = shelves::Deck::new(groups.iter().map(|g| g.0), &page.scroll);
        for (index, (label, games)) in groups.into_iter().enumerate() {
            let mode = if self.app.television {
                self.heading(label);
                3
            } else {
                let header = self
                    .app
                    .shelf_header(&deck, index, label.into(), self.ink, self.cx);
                self.add(header);
                self.app.shelves.mode(Shelf::Sports, label)
            };
            if mode == 0 {
                continue;
            }
            let full = mode == 3;
            let columns = if full {
                if self.wide { 2 } else { 1 }
            } else {
                games.len()
            };
            for (n, group) in games.chunks(columns).enumerate() {
                let mut row = div()
                    .id(format!("score-{label}-{n}"))
                    .flex()
                    .flex_none()
                    .gap_3()
                    .min_w_0()
                    .w_full()
                    .when(!full, |d| d.overflow_x_scroll().restrict_scroll_to_axis());
                for pair in group.chunks(if mode == 2 { 2 } else { 1 }) {
                    let mut column = div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .min_w_0()
                        .when(full, |d| d.flex_1())
                        .when(!full, |d| {
                            d.flex_none()
                                .w(px(if self.wide { 410. } else { 305. }))
                                .max_w_full()
                        });
                    for game in pair {
                        let id = text(game, "id").to_owned();
                        let panel = self.score(game, false);
                        if game["kind"] == "unsupported" {
                            column = column.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .p_3()
                                    .child(panel)
                                    .child("Scores unavailable for this format."),
                            );
                        } else {
                            let card = self
                                .button(if event {
                                    Command::Contest(id)
                                } else {
                                    Command::Event(id)
                                })
                                .min_w_0()
                                .flex_1()
                                .py_3()
                                .rounded(px(20.))
                                .bg(linear_gradient(
                                    113.,
                                    linear_color_stop(
                                        rgba(
                                            (PERIWINKLE << 8)
                                                | if game["status"]["state"] == "in" {
                                                    91
                                                } else {
                                                    53
                                                },
                                        ),
                                        0.,
                                    ),
                                    linear_color_stop(rgba((self.ink << 8) | 15), 1.),
                                ))
                                .child(panel)
                                .when(!self.app.television, |d| d.child(material::chevron(self.ink)));
                            column = column.child(card);
                        }
                    }
                    row = row.child(column);
                }
                if full && group.len() < columns && games.len() > 1 {
                    row = row.child(div().flex_1());
                }
                let block = div().flex().min_w_0().flex_none().child(row);
                if self.current.is_empty() {
                    self.read(block);
                } else {
                    self.add(block);
                }
            }
        }
    }
    fn detail(&mut self) {
        let p = &self.app.sports.page;
        let value = p.displayed();
        let c = &value["contest"];
        if !c.is_object() {
            return;
        }
        let sport = text(&value["competition"], "sport");
        let reduced = crate::motion::reduced(self.cx);
        let mapped = field::render(sport, c, reduced).or_else(|| {
            // A team summary may omit the live scoreboard's situation.
            // Only show that separate observation alongside its own time.
            if c["status"]["state"] != "in" || !matches!(sport, "football" | "baseball") {
                return None;
            }
            let field = field::render(sport, &p.base["contest"], reduced)?;
            let at = local_time(text(&p.base, "fetchedAt"), "%-I:%M:%S %p")?;
            Some(field.child(div().text_sm().child(format!("Scoreboard at {at}"))))
        });
        let score = div()
            .flex()
            .p_3()
            .rounded_lg()
            .bg(rgba((self.ink << 8) | 18))
            .child(self.score(c, true));
        self.read(score);
        self.watch_options(c, &p.base);
        if let Some(mapped) = mapped {
            self.read(mapped);
        }
        let away = team(c, "away");
        let home = team(c, "home");
        let earlier = c["detailCapabilities"]["source"] != "summary" && !p.summary.is_null();
        let plays = if earlier {
            list(&p.summary["contest"], "plays")
        } else {
            list(c, "plays")
        };
        if !plays.is_empty() {
            self.heading("Play-by-play");
            if earlier && let Some(at) = local_time(text(&p.summary, "fetchedAt"), "%-I:%M:%S %p") {
                self.message(format!("Plays through {at}"));
            }
            let start = p.play_page * PLAYS_PER_PAGE;
            for play in plays.iter().rev().skip(start).take(PLAYS_PER_PAGE) {
                let stamp = play_line(play, &away, &home);
                let row = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .rounded_lg()
                    .bg(rgba(
                        (self.ink << 8) | if play["scoring"] == true { 32 } else { 11 },
                    ))
                    .when(!stamp.is_empty(), |d| {
                        d.child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(stamp),
                        )
                    })
                    .child(text(play, "text").to_owned());
                self.read(row);
            }
            if plays.len() > PLAYS_PER_PAGE {
                let buttons = div()
                    .flex()
                    .flex_none()
                    .gap_2()
                    .when(start > 0, |d| {
                        d.child(self.pill(Command::Plays(-1), "Newer plays"))
                    })
                    .when(start + PLAYS_PER_PAGE < plays.len(), |d| {
                        d.child(self.pill(Command::Plays(1), "Older plays"))
                    });
                self.add(buttons);
            }
        } else if c["detailCapabilities"]["summary"] == true && c["status"]["state"] != "pre" {
            self.message(if self.app.sports.pending.is_some() {
                "Loading play-by-play…"
            } else {
                "No play-by-play reported."
            });
        }
        if !list(c, "stats").is_empty() {
            self.heading("Team statistics");
            self.message(format!("{away}  /  {home}"));
            for stat in list(c, "stats") {
                self.read(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .p_2()
                        .child(div().flex_1().child(text(stat, "label").to_owned()))
                        .child(format!(
                            "{}   /   {}",
                            stat["away"].as_str().unwrap_or("—"),
                            stat["home"].as_str().unwrap_or("—")
                        )),
                );
            }
        }
        let leaderboard = c["kind"] == "leaderboard";
        for person in list(&p.base["contest"], "participants") {
            let metrics = list(person, "metrics");
            if !leaderboard && metrics.is_empty() {
                continue;
            }
            let mut row = div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_lg()
                .bg(rgba((self.ink << 8) | 15))
                .child(self.participant(person, c["status"]["state"] != "pre", leaderboard));
            if !metrics.is_empty() {
                let info = metrics
                    .iter()
                    .map(|m| format!("{}  {}", text(m, "label"), text(m, "value")))
                    .collect::<Vec<_>>()
                    .join("  ·  ");
                row = row.child(div().text_sm().child(info));
            }
            self.read(row);
        }
    }
    fn watch_options(&mut self, c: &Value, base: &Value) {
        if c["status"]["state"] == "post" {
            return;
        }
        let app = self.app;
        let region = app.market_hint.country(&app.preferences.country);
        let providers = watch::links(base, region.as_ref().map(|code| code.as_str()));
        let connected = app.attached.connected
            || app.library.session.is_some()
            || app.on_device.session.is_some();
        let mut matched = false;
        for t in app.sports_programs() {
            let Some(time) = app.programme_time(t) else {
                continue;
            };
            if !covers_game(c, &t.title, time) {
                continue;
            }
            let live = app.airing_now(t);
            if watch::unavailable(t).is_some() || (live && !watch::verified(t, chrono::Utc::now().timestamp())) {
                continue;
            }
            let action = if live {
                "Watch now"
            } else if app.future_show(t) {
                if app.recording_scheduled(t) {
                    "Recording scheduled"
                } else if app.recording_allowed(t) {
                    "Recording options"
                } else {
                    "Program details"
                }
            } else {
                continue;
            };
            if !matched {
                self.heading(if live { "Where to watch" } else { "Scheduled coverage" });
                matched = true;
            }
            let name = match t.subtitle.trim() {
                "" | "Program" | "LiveTvProgram" => t.title.as_str(),
                name => name,
            };
            let state = if live { "Signal verified" } else { "Upcoming" };
            let button = self
                .button(Command::Broadcast(t.source.clone(), t.id.clone()))
                .flex_none()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_sm().child(format!("In Bluefin · {state}")))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(name.to_owned()),
                        ),
                )
                .child(div().text_sm().child(action));
            self.add(button);
            if name != t.title && t.title.contains(name) {
                self.message(t.title.clone());
            }
            if !t.description.is_empty() {
                self.message(t.description.chars().take(220).collect::<String>());
            }
        }
        if !matched && (connected || !providers.is_empty()) {
            self.heading("Where to watch");
        }
        if connected && !matched {
            self.message(
                if app.attached.loading_page() || app.library.busy() || app.on_device.busy() {
                    "Checking your connected guide…"
                } else if !app.attached.error.is_empty()
                    || !app.library.error.is_empty()
                    || !app.on_device.error.is_empty()
                {
                    "Couldn’t check every connected guide. Bluefin will retry."
                } else {
                    "No verified live feed yet. Bluefin will keep checking your guide."
                },
            );
        }
        if !app.error.is_empty() {
            self.message(app.error.clone());
        }
        if matched {
            for error in [&app.attached.error, &app.library.error, &app.on_device.error] {
                if !error.is_empty() {
                    self.message(error.clone());
                }
            }
        }
        if !providers.is_empty() {
            self.heading(region.map_or_else(
                || "Broadcasters".to_string(),
                |c| format!("Broadcasters · {c}"),
            ));
            self.message("Provider listings only. Coverage and subscription requirements vary.");
            for link in providers {
                let button = self
                    .button(Command::Provider(link.clone()))
                    .flex_none()
                    .child(div().flex_1().min_w_0().child(link.name))
                    .child(div().text_sm().child(format!("{} ↗", link.action)));
                self.add(button);
            }
        }
    }
    fn broadcasts(&mut self) {
        let app = self.app;
        let guides = HashMap::from([
            (attached::SOURCE, BroadcastGuide::new(&app.attached.schedule, &app.attached.rows, None)),
            (instance::LIBRARY, BroadcastGuide::new(&app.library.schedule, &app.library.rows, Some(&app.library.objects))),
            (instance::DEVICE, BroadcastGuide::new(&app.on_device.schedule, &app.on_device.rows, Some(&app.on_device.objects))),
        ]);
        let rows = broadcast_rows(app.sports_programs(), &guides, chrono::Utc::now().timestamp());
        if rows.is_empty() { return; }
        self.heading("Broadcasts in your library");
        for row in rows {
            let t = row.tile;
            let card = self
                .button(Command::Broadcast(t.source.clone(), t.id.clone()))
                .flex_none()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(t.title.clone())
                        .child(div().text_sm().child(row.labels())),
                )
                .child("›");
            self.add(card);
        }
    }
    fn render(&mut self) {
        if HOSTED {
            self.round_view();
            return;
        }
        let s = &self.app.sports;
        let page = &s.page;
        let v = page.displayed();
        self.toolbar();
        if !s.notice.is_empty() {
            self.message(s.notice.clone());
        }
        if s.failed {
            self.message(if v.is_null() {
                "Couldn’t load sports data. Try again."
            } else {
                "Update unavailable. Showing the last reported data."
            });
            if !page.cursors.is_empty() {
                let reset = self.pill(Command::Page(0), "Refresh from first page");
                self.add(reset);
            }
        } else if v.is_null() {
            self.message("Loading…");
        }
        if let Some(time) = local_time(text(v, "fetchedAt"), "%-I:%M:%S %p") {
            self.message(format!("ESPN  ·  Updated {time}"));
        }
        match text(v, "availability") {
            "empty" => self.message(match page.operation() {
                DIRECTORY => "No competitions reported for this sport.",
                EVENT => "No contests reported for this event.",
                _ => "No games reported for this date.",
            }),
            "unsupported" => {
                self.message("The provider doesn’t supply scores in a supported format.")
            }
            "partial" => self.message("Some results are unavailable for this competition."),
            _ => (),
        }
        match page.operation() {
            DIRECTORY => self.directory(),
            BOARD | EVENT => self.games(),
            CONTEST => self.detail(),
            _ => (),
        }
        if !page.cursors.is_empty() || v["nextCursor"].is_string() {
            let row = div()
                .flex()
                .items_center()
                .gap_2()
                .flex_none()
                .when(!page.cursors.is_empty(), |d| {
                    d.child(self.pill(Command::Page(-1), "Previous"))
                })
                .child(format!("Page {}", page.cursors.len() + 1))
                .when(v["nextCursor"].is_string(), |d| {
                    d.child(self.pill(Command::Page(1), "Next"))
                });
            self.add(row);
        }
        if page.operation() == BOARD {
            if !self.app.error.is_empty() {
                self.message(self.app.error.clone());
            }
            self.broadcasts();
        }
    }
}
fn sport_name(s: &str) -> String {
    if s == "mma" {
        return "MMA".into();
    }
    let s = s.replace('-', " ");
    let mut chars = s.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}
impl Bluefin {
    pub(crate) fn sports_page(
        &mut self,
        width: f32,
        insets: Option<(gpui::Pixels, gpui::Pixels)>,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // GPUI sets the scroll viewport during prepaint. The first frame of
        // a new board has no viewport yet, so reveal its tab after layout.
        let page = &self.sports.page;
        if page.operation() == BOARD
            && page.tabs.bounds().size.width == px(0.)
            && let Some(index) = self
                .sports
                .favorites
                .iter()
                .position(|id| *id == page.request["competitionId"])
            && index > 0
        {
            let tabs = page.tabs.clone();
            let owner = cx.weak_entity();
            cx.defer(move |cx| {
                tabs.scroll_to_item(index);
                let _ = owner.update(cx, |_, cx| cx.notify());
            });
        }
        let mut view = View {
            app: self,
            cx,
            ink,
            wide: width >= 940.,
            width,
            rows: vec![],
            commands: vec![],
            current: vec![],
        };
        view.render();
        let View { rows, commands, .. } = view;
        let progress = self.page_progress(ink, cx);
        let s = &mut self.sports;
        // Keep remote focus on the same game when an update changes ordering
        // or a resize changes the number of cards in a row.
        let (old_row, old_col) = s.page.focus;
        if let Some(
            target @ (Command::Event(_)
            | Command::Contest(_)
            | Command::Broadcast(_, _)
            | Command::Provider(_)
            | Command::Sport(_)),
        ) = s.commands.get(old_row).and_then(|row| row.get(old_col))
            && commands.get(old_row).and_then(|row| row.get(old_col)) != Some(target)
        {
            s.page.focus = commands
                .iter()
                .enumerate()
                .find_map(|(i, row)| row.iter().position(|c| c == target).map(|j| (i, j)))
                .unwrap_or((0, 0));
            s.page.scroll.scroll_to_item(s.page.focus.0);
            cx.notify();
        }
        s.commands = commands;
        let (row, col) = s.page.focus;
        if s.commands.get(row).is_none_or(Vec::is_empty) {
            s.page.focus = (0, 0);
        } else {
            s.page.focus.1 = col.min(s.commands[row].len() - 1);
        }
        div()
            .id("sports-scoreboard")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .px_2()
            .pb_4()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .when_some(insets, |d, (start, end)| d.pt(start).pb(end))
            .track_scroll(&s.page.scroll)
            .children(progress)
            .children(rows)
    }
}

#[cfg(test)]
mod broadcast_tests {
    use super::*;
    fn key(n: u128) -> uuid::Uuid {
        uuid::Uuid::from_u128(n)
    }
    fn tile(n: u128, source: &str, title: &str, channel: bool) -> Tile {
        let mut t = attached::decode(
            &json!({"kind":if channel {"TvChannel"} else {"Program"},
            "key":key(n).to_string(),"title":title}),
            &None,
        )
        .unwrap();
        t.source = source.to_string();
        t
    }
    fn add(s: &mut guide::Schedule, n: u128, station: u128, start: i64, end: i64) {
        s.add_program(&json!({"key":key(n).to_string(),"channel":key(station).to_string(),
            "title":"Same show", "start":chrono::DateTime::from_timestamp(start,0).unwrap().to_rfc3339(),
            "end":chrono::DateTime::from_timestamp(end,0).unwrap().to_rfc3339()}));
    }
    #[test]
    fn attached_airings_have_time_and_channel_and_keep_other_times_and_sources() {
        let now = 1767225600;
        let mut schedule = guide::Schedule::default();
        add(&mut schedule, 1, 10, now + 3600, now + 7200);
        add(&mut schedule, 2, 10, now + 7200, now + 10800);
        // Alias projection of the first airing, not a different start/station.
        add(&mut schedule, 3, 10, now + 3600, now + 7200);
        add(&mut schedule, 4, 11, now + 3600, now + 7200);
        let rows = vec![
            tile(10, attached::SOURCE, "Local Sport", true),
            tile(11, attached::SOURCE, "Other Sport", true),
            tile(1, attached::SOURCE, "Same show", false),
            tile(2, attached::SOURCE, "Same show", false),
            tile(3, attached::SOURCE, "Same show", false),
            tile(4, attached::SOURCE, "Same show", false),
            tile(1, instance::LIBRARY, "Same show", false),
        ];
        let guides = HashMap::from([
            (
                attached::SOURCE,
                BroadcastGuide::new(&schedule, &rows, None),
            ),
            (
                instance::LIBRARY,
                BroadcastGuide::new(&schedule, &rows, None),
            ),
        ]);
        let selected = broadcast_rows(rows.iter(), &guides, now);
        assert_eq!(selected.len(), 4);
        assert_eq!(
            selected
                .iter()
                .filter(|r| r.tile.source == attached::SOURCE)
                .count(),
            3
        );
        assert_eq!(
            selected
                .iter()
                .filter(|r| r.airing.station == Some(key(10)))
                .count(),
            3
        );
        assert!(selected.iter().all(|r| {
            let date = chrono::DateTime::from_timestamp(r.airing.start, 0)
                .unwrap()
                .with_timezone(&Local)
                .format("%b %-d")
                .to_string();
            r.labels().contains(&date) && r.labels().contains("Sport")
        }));
        assert!(
            selected
                .windows(2)
                .all(|r| r[0].airing.start <= r[1].airing.start)
        );
    }
    #[test]
    fn only_fresh_verified_live_broadcasts_precede_future_airings() {
        let now = 1767225600;
        let mut s = guide::Schedule::default();
        add(&mut s, 1, 10, now + 3600, now + 7200);
        for n in 2..=6 {
            add(&mut s, n, 10, now - 900, now + 900);
        }
        add(&mut s, 7, 10, now - 1800, now);
        let mut rows: Vec<_> = (1..=7)
            .map(|n| tile(n, attached::SOURCE, &format!("Show {n}"), false))
            .collect();
        rows[1].plan = json!({"verifiedUntil":now+60});
        rows[2].plan = json!({"verifiedUntil":now});
        rows[3].plan = json!({"verifiedUntil":now+181});
        rows[4].plan = json!({"verifiedUntil":now+60,"signalState":"offline"});
        let guides = HashMap::from([(attached::SOURCE, BroadcastGuide::new(&s, &rows, None))]);
        let chosen = broadcast_rows(rows.iter(), &guides, now);
        assert_eq!(chosen.len(), 2);
        assert_eq!(chosen[0].tile.id, key(2).to_string());
        assert!(chosen[0].labels().starts_with("Watch live"));
        assert_eq!(chosen[1].tile.id, key(1).to_string());
    }
    #[test]
    fn programme_ids_are_scoped_to_their_original_schedule() {
        let now = 1767225600;
        let mut attached = guide::Schedule::default();
        let mut other = guide::Schedule::default();
        add(&mut attached, 1, 10, now + 3600, now + 7200);
        add(&mut other, 1, 11, now + 10800, now + 14400);
        let rows = vec![
            tile(1, attached::SOURCE, "Shared ID", false),
            tile(1, instance::DEVICE, "Shared ID", false),
            tile(10, attached::SOURCE, "A", true),
            tile(11, instance::DEVICE, "B", true),
        ];
        let guides = HashMap::from([
            (
                attached::SOURCE,
                BroadcastGuide::new(&attached, &rows, None),
            ),
            (instance::DEVICE, BroadcastGuide::new(&other, &rows, None)),
        ]);
        let selected = broadcast_rows(rows.iter(), &guides, now);
        assert_eq!(selected.len(), 2);
        assert_eq!(
            (selected[0].airing.start, selected[0].airing.channel),
            (now + 3600, "A")
        );
        assert_eq!(
            (selected[1].airing.start, selected[1].airing.channel),
            (now + 10800, "B")
        );
    }
    #[test]
    fn a_large_schedule_is_indexed_once_for_all_broadcast_rows() {
        let now = 1767225600;
        let mut s = guide::Schedule::default();
        let rows: Vec<_> = (1..=10000)
            .map(|n| {
                add(
                    &mut s,
                    n,
                    20000,
                    now + (n as i64) * 60,
                    now + (n as i64) * 60 + 60,
                );
                tile(n, attached::SOURCE, "Repeated title", false)
            })
            .collect();
        let index = BroadcastGuide::new(&s, &rows, None);
        assert_eq!(index.programmes.len(), 10000);
        let guides = HashMap::from([(attached::SOURCE, index)]);
        let selected = broadcast_rows(rows.iter(), &guides, now);
        assert_eq!(selected.len(), 10000);
        assert_eq!(selected.first().unwrap().tile.id, key(1).to_string());
        assert_eq!(selected.last().unwrap().tile.id, key(10000).to_string());
    }
    #[test]
    fn native_item_metadata_overrides_schedule_and_uses_its_channel_object() {
        use bluefin_universal::protocol::Item;
        let now = 1767225600;
        let mut s = guide::Schedule::default();
        add(&mut s, 1, 10, now + 3600, now + 7200);
        let rows = vec![tile(1, instance::LIBRARY, "Airing", false)];
        let objects = HashMap::from([
            (
                key(10),
                Item {
                    id: key(10),
                    name: "Native channel".into(),
                    kind: "TvChannel".into(),
                    ..Default::default()
                },
            ),
            (
                key(1),
                Item {
                    id: key(1),
                    name: "Airing".into(),
                    kind: "Program".into(),
                    channel_id: Some(key(10)),
                    start_date: Some(
                        chrono::DateTime::from_timestamp(now + 10800, 0)
                            .unwrap()
                            .to_rfc3339(),
                    ),
                    end_date: Some(
                        chrono::DateTime::from_timestamp(now + 14400, 0)
                            .unwrap()
                            .to_rfc3339(),
                    ),
                    ..Default::default()
                },
            ),
        ]);
        let index = BroadcastGuide::new(&s, &rows, Some(&objects));
        let airing = index.airing(&key(1).to_string()).unwrap();
        assert_eq!(
            (airing.start, airing.channel),
            (now + 10800, "Native channel")
        );
        let mut broken = objects.clone();
        broken.get_mut(&key(1)).unwrap().end_date = None;
        assert!(
            BroadcastGuide::new(&s, &rows, Some(&broken))
                .airing(&key(1).to_string())
                .is_none()
        );
    }
}
