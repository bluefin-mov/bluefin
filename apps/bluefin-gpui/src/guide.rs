//! A channel list is usable before its schedule arrives. Each signed-in library
//! owns its own sliding programme window, even when two libraries use the same IDs.
use super::{
    catalog::Programme,
    instance::{DEVICE, Job, LIBRARY, Library},
    *,
};
use bluefin_universal::protocol::{self, Item, Session};
use chrono::{DateTime, Local, Utc};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

const STEP: i64 = 30 * 60;
fn stamp(text: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.timestamp())
}
fn label(t: i64, fmt: &str) -> String {
    DateTime::from_timestamp(t, 0)
        .map(|v| v.with_timezone(&Local).format(fmt).to_string())
        .unwrap_or_default()
}
fn utc(t: i64) -> String {
    DateTime::from_timestamp(t, 0)
        .unwrap()
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}
fn slot(t: i64) -> i64 {
    t.div_euclid(STEP) * STEP
}
fn bounds(p: &Programme) -> Option<(i64, i64)> {
    let (a, b) = (stamp(&p.start)?, stamp(&p.end)?);
    (a < b).then_some((a, b))
}
fn convert(item: &Item) -> Option<Programme> {
    if item.id.is_nil() || item.name.trim().is_empty() {
        return None;
    }
    let p = Programme {
        id: Some(item.id),
        channel_id: item.channel_id.filter(|id| !id.is_nil())?.to_string(),
        title: item.name.clone(),
        start: item.start_date.clone()?,
        end: item.end_date.clone()?,
        description: item.overview.clone(),
    };
    bounds(&p)?;
    Some(p)
}

fn projected_program(v: &Value) -> Option<Programme> {
    let id = Uuid::parse_str(v["key"].as_str()?).ok()?;
    if id.is_nil() || v["title"].as_str()?.trim().is_empty() {
        return None;
    }
    let program = Programme {
        id: Some(id),
        channel_id: v["channel"].as_str().unwrap_or("").to_owned(),
        title: v["title"].as_str()?.to_owned(),
        start: v["start"].as_str()?.to_owned(),
        end: v["end"].as_str()?.to_owned(),
        description: v["summary"].as_str().unwrap_or("").to_owned(),
    };
    bounds(&program)?;
    Some(program)
}

impl Schedule {
    pub fn add_program(&mut self, input: &Value) {
        if let Some(program) = projected_program(input) {
            if input["scheduled"] == true
                && let Some(id) = program.id
            {
                self.recorded.insert(id);
            }
            self.rows.entry(String::new()).or_default().push(program);
        }
    }
}
impl attached::Library {
    fn action_tick(&mut self, cx: &mut Context<Bluefin>) {
        let Some(job) = &mut self.schedule.action else {
            return;
        };
        job.notify_on_completion(cx);
        let Some(reply) = job.poll() else { return };
        self.schedule.action = None;
        self.schedule.message = match reply {
            Ok(Change::Recorded(id)) => {
                self.schedule.recorded.insert(id);
                "Recording scheduled.".into()
            }
            Ok(Change::Favorite(id, value)) => {
                if value {
                    self.favorites.insert(id.to_string());
                } else {
                    self.favorites.remove(&id.to_string());
                }
                String::new()
            }
            Err(_) => "Couldn’t confirm the change. Check the guide before retrying.".into(),
        };
    }
    fn toggle_favorite(&mut self, id: &str) {
        let Ok(key) = Uuid::parse_str(id) else { return };
        if self.schedule.action.is_some() {
            return;
        }
        let value = !self.favorites.contains(id);
        self.schedule.action = Some(instance::run(async move {
            let reply = attached::request(
                serde_json::json!({"op":"favorite","key":key.to_string(),"value":value}),
            )
            .await?;
            if reply["favorite"] != value {
                return Err("Favorite unavailable".into());
            }
            Ok(Change::Favorite(key, value))
        }));
    }
    fn record(&mut self, id: &str) {
        let Ok(key) = Uuid::parse_str(id) else { return };
        if self.schedule.action.is_some() || self.schedule.recorded.contains(&key) {
            return;
        }
        self.schedule.message = "Scheduling…".into();
        self.schedule.action = Some(instance::run(async move {
            let reply =
                attached::request(serde_json::json!({"op":"record","key":key.to_string()})).await?;
            if reply["scheduled"] != true {
                return Err("Not scheduled".into());
            }
            Ok(Change::Recorded(key))
        }));
    }
}
type Rows = HashMap<String, Vec<Programme>>;
async fn window(s: Session, channels: Vec<Uuid>, start: i64, end: i64) -> Result<Rows, String> {
    let mut rows = Rows::new();
    let mut seen = HashSet::new();
    for chunk in channels.chunks(60) {
        let names = chunk
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
            .join(",");
        // Some servers cap pages below the requested limit. Advance using
        // actual results, and stop if an old server repeats a page.
        let mut next = 0;
        for _ in 0..8 {
            let args = [
                ("ChannelIds", names.clone()),
                ("UserId", s.user.to_string()),
                ("MinEndDate", utc(start)),
                ("MaxStartDate", utc(end)),
                ("Fields", "Overview".into()),
                ("Limit", "250".into()),
                ("StartIndex", next.to_string()),
            ];
            let value =
                protocol::request(&s.base, &s.token, "GET", "LiveTv/Programs", &args, None).await?;
            let total = value["TotalRecordCount"].as_u64();
            let page = protocol::items(value)?;
            let count = page.len();
            let previous = seen.len();
            for item in page {
                if !item.channel_id.is_some_and(|id| chunk.contains(&id)) {
                    continue;
                }
                if let Some(p) = convert(&item)
                    && seen.insert(item.id)
                    && bounds(&p).is_some_and(|(a, b)| b > start && a < end)
                {
                    rows.entry(p.channel_id.clone()).or_default().push(p);
                }
            }
            next += count;
            if seen.len() == previous
                || count == 0
                || total.map_or(count < 250, |n| n <= next as u64)
            {
                break;
            }
        }
    }
    for list in rows.values_mut() {
        list.sort_by_key(|p| stamp(&p.start));
    }
    Ok(rows)
}

#[derive(Default)]
pub(super) struct Schedule {
    channels: Vec<Uuid>,
    range: Range<i64>,
    rows: Rows,
    pending: Option<Job<(Rows, HashSet<Uuid>)>>,
    action: Option<Job<Change>>,
    recorded: HashSet<Uuid>,
    message: String,
    error: String,
}
enum Change {
    Favorite(Uuid, bool),
    Recorded(Uuid),
}
impl Schedule {
    pub fn clear_rows(&mut self) {
        self.pending = None;
        self.channels.clear();
        self.rows.clear();
        self.error.clear();
        // A submitted recording or favorite mutation belongs to the session,
        // so switching pages must not cancel it or submit it again.
    }
    fn load(
        &mut self,
        s: Option<&Session>,
        channels: Vec<Uuid>,
        start: i64,
        cx: &mut Context<Bluefin>,
    ) {
        if channels.is_empty() {
            return;
        }
        if self.channels != channels
            || start < self.range.start
            || start + 4 * STEP > self.range.end
        {
            self.channels = channels;
            if let Some(session) = s {
                self.range = (start - 2 * STEP)..(start + 8 * STEP);
                let load = window(
                    session.clone(),
                    self.channels.clone(),
                    self.range.start,
                    self.range.end,
                );
                self.pending = Some(instance::run(
                    async move { Ok((load.await?, HashSet::new())) },
                ));
            } else {
                self.range = (start - STEP)..(start + 5 * STEP);
                let keys = self.channels.clone();
                let beginning = self.range.start;
                self.pending = Some(instance::run(async move {
                    let mut rows = Rows::new();
                    let mut scheduled = HashSet::new();
                    for group in keys.chunks(48) {
                        let ids: Vec<_> = group.iter().map(Uuid::to_string).collect();
                        let reply = attached::request(
                            serde_json::json!({"op":"guide","channels":ids,"start":beginning}),
                        )
                        .await?;
                        for value in reply["programs"].as_array().ok_or("No schedule")? {
                            if let Some(row) = projected_program(value)
                                && ids.contains(&row.channel_id)
                            {
                                if value["scheduled"] == true
                                    && let Some(id) = row.id
                                {
                                    scheduled.insert(id);
                                }
                                rows.entry(row.channel_id.clone()).or_default().push(row);
                            }
                        }
                    }
                    for group in rows.values_mut() {
                        group.sort_by_key(|p| stamp(&p.start));
                    }
                    Ok((rows, scheduled))
                }));
            }
            self.error.clear();
        }
        if let Some(job) = &mut self.pending {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                self.pending = None;
                match reply {
                    Ok((rows, scheduled)) => {
                        self.rows = rows;
                        self.recorded.extend(scheduled);
                    }
                    Err(_) => {
                        self.error = "Couldn’t load this schedule. Select Refresh to retry.".into()
                    }
                }
            }
        }
    }
}
impl Library {
    fn channel_is_favorite(&self, id: &str) -> bool {
        Uuid::parse_str(id)
            .ok()
            .and_then(|k| self.objects.get(&k))
            .and_then(|v| v.user_data.as_ref())
            .is_some_and(|v| v.is_favorite)
    }
    fn tv_action(&mut self, cx: &mut Context<Bluefin>) {
        let Some(job) = &mut self.schedule.action else {
            return;
        };
        job.notify_on_completion(cx);
        let Some(result) = job.poll() else { return };
        self.schedule.action = None;
        self.schedule.message = match result {
            Ok(Change::Favorite(id, on)) => {
                if let Some(item) = self.objects.get_mut(&id) {
                    item.user_data.get_or_insert_default().is_favorite = on;
                }
                if on {
                    "Channel added to favorites."
                } else {
                    "Channel removed from favorites."
                }
                .into()
            }
            Ok(Change::Recorded(id)) => {
                self.schedule.recorded.insert(id);
                "Recording scheduled.".into()
            }
            Err(e) => e,
        };
    }
    fn favorite(&mut self, id: &str) {
        if self.schedule.action.is_some() {
            return;
        }
        let (Some(s), Ok(id)) = (self.session.clone(), Uuid::parse_str(id)) else {
            return;
        };
        if !self.objects.get(&id).is_some_and(|v| v.kind == "TvChannel") {
            return;
        }
        let on = !self.channel_is_favorite(&id.to_string());
        self.schedule.message = "Saving…".into();
        self.schedule.action = Some(instance::run(async move {
            let path = format!("Users/{}/FavoriteItems/{id}", s.user);
            let reply = protocol::request(
                &s.base,
                &s.token,
                if on { "POST" } else { "DELETE" },
                &path,
                &[],
                None,
            )
            .await
            .map_err(|_| "Couldn’t save favorites for this account.")?;
            if reply["IsFavorite"].as_bool().is_some_and(|v| v != on) {
                return Err("Favorite was not saved.".into());
            }
            Ok(Change::Favorite(id, on))
        }))
    }
    fn airing(&self, id: &str) -> Option<Programme> {
        let id = Uuid::parse_str(id).ok()?;
        if let Some(i) = self
            .objects
            .get(&id)
            .filter(|v| matches!(v.kind.as_str(), "Program" | "LiveTvProgram"))
        {
            return convert(i);
        }
        self.schedule
            .rows
            .values()
            .flatten()
            .find(|p| p.id == Some(id))
            .cloned()
    }
    fn record(&mut self, id: &str) {
        if self.schedule.action.is_some() {
            return;
        }
        let (Some(s), Some(p)) = (self.session.clone(), self.airing(id)) else {
            return;
        };
        let Some(id) = p.id else { return };
        if self.schedule.recorded.contains(&id) {
            return;
        }
        self.schedule.message = "Scheduling…".into();
        self.schedule.action = Some(instance::run(async move {
            let timer = protocol::request(
                &s.base,
                &s.token,
                "GET",
                "LiveTv/Timers/Defaults",
                &[("programId", id.to_string())],
                None,
            )
            .await
            .map_err(|_| "Recording options are unavailable for this library.")?;
            if !matches_timer(&timer, &p, Utc::now().timestamp()) {
                return Err("This listing has changed. Refresh the guide before recording.".into());
            }
            protocol::request(&s.base, &s.token, "POST", "LiveTv/Timers", &[], Some(timer))
                .await
                .map_err(|_| "Couldn’t confirm the recording. Check the DVR before retrying.")?;
            Ok(Change::Recorded(id))
        }));
    }
}
fn matches_timer(timer: &Value, p: &Programme, now: i64) -> bool {
    let id = |key: &str| {
        timer[key]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .filter(|v| !v.is_nil())
    };
    let Some((a, b)) = bounds(p) else {
        return false;
    };
    a > now
        && p.id.is_some()
        && id("ProgramId") == p.id
        && id("ChannelId").is_some_and(|v| v.to_string() == p.channel_id)
        && timer["StartDate"].as_str().and_then(stamp) == Some(a)
        && timer["EndDate"].as_str().and_then(stamp) == Some(b)
}

#[derive(Default)]
pub(super) struct Guide {
    pub directory: channels::Directory,
    pub pending: Option<host::Pending>,
    pub programs: Vec<Programme>,
    pub error: String,
    pub loaded: bool,
    pub cursor: Option<i64>,
    favorites: bool,
    pub toolbar: Option<usize>,
    pub star: bool,
    tick: Option<Job<()>>,
    pub scroll: ScrollHandle,
}
impl Guide {
    pub fn focused(&self, id: &str) -> bool {
        self.toolbar.and_then(|n| {
            [
                "earlier",
                "now",
                "later",
                "guide-favorites",
                "guide-explore",
                "search-field",
                "guide-refresh",
            ]
            .get(n)
            .copied()
        }) == Some(id)
    }
    fn start(&self, now: i64) -> i64 {
        slot(self.cursor.unwrap_or(now))
    }
    fn advance(&mut self, delta: i64) {
        let now = Utc::now().timestamp();
        let next = self.start(now) + delta * STEP;
        self.cursor = (delta != 0 && next != slot(now)).then_some(next);
    }
}
impl Bluefin {
    fn owner(&self, source: &str) -> Option<&Library> {
        match source {
            DEVICE => Some(&self.on_device),
            LIBRARY => Some(&self.library),
            _ => None,
        }
    }
    fn owner_mut(&mut self, source: &str) -> Option<&mut Library> {
        match source {
            DEVICE => Some(&mut self.on_device),
            LIBRARY => Some(&mut self.library),
            _ => None,
        }
    }
    pub(super) fn guide_tick(&mut self, cx: &mut Context<Self>) {
        let start = self.guide.start(Utc::now().timestamp());
        for lib in [&mut self.library, &mut self.on_device] {
            lib.tv_action(cx);
            if self.shelf == Shelf::Guide
                && let Some(s) = &lib.session
            {
                let channels = lib
                    .rows
                    .iter()
                    .filter(|v| v.category == "TvChannel")
                    .filter_map(|v| Uuid::parse_str(&v.id).ok())
                    .collect();
                lib.schedule.load(Some(s), channels, start, cx);
            }
        }
        self.attached.action_tick(cx);
        if self.shelf == Shelf::Guide && self.attached.connected {
            let ids = self
                .attached
                .rows
                .iter()
                .filter_map(|t| Uuid::parse_str(&t.id).ok())
                .collect();
            self.attached.schedule.load(None, ids, start, cx);
        }
        if self.shelf != Shelf::Guide {
            self.guide.tick = None;
            return;
        }
        if self
            .guide
            .tick
            .as_ref()
            .is_none_or(|job| job.poll().is_some())
        {
            let mut tick = instance::run(async {
                #[cfg(not(target_family = "wasm"))]
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                #[cfg(target_family = "wasm")]
                host::delay(30000).await;
                Ok(())
            });
            tick.notify_on_completion(cx);
            self.guide.tick = Some(tick);
        }
    }
    fn is_favorite(&self, t: &Tile) -> bool {
        if t.source == attached::SOURCE {
            return self.attached.favorites.contains(&t.id);
        }
        self.owner(&t.source).map_or_else(
            || self.preferences.favorites.contains(&t.id),
            |lib| lib.channel_is_favorite(&t.id),
        )
    }
    fn toggle_favorite(&mut self, t: &Tile) {
        if t.source == attached::SOURCE {
            self.attached.toggle_favorite(&t.id);
            return;
        }
        if let Some(lib) = self.owner_mut(&t.source) {
            lib.favorite(&t.id)
        } else if channels::is_public(&t.id) {
            let mut ids = self.preferences.favorites.clone();
            if !ids.remove(&t.id) {
                ids.insert(t.id.clone());
            }
            match host::save_favorites(&ids) {
                Ok(()) => self.preferences.favorites = ids,
                Err(e) => self.guide.error = e,
            }
        }
    }
    fn channels(&self) -> impl Iterator<Item = &Tile> {
        self.live_channels()
            .filter(|t| {
                t.source == "iptv-org"
                    || catalog::matches(t, Shelf::Live, &self.query)
                    || self
                        .listings(t)
                        .any(|p| p.title.to_lowercase().contains(&self.query.to_lowercase()))
            })
            .filter(|t| !self.guide.favorites || self.is_favorite(t))
    }
    fn listings<'a>(&'a self, t: &'a Tile) -> impl Iterator<Item = &'a Programme> {
        // Ownership is determined by the selected channel, never a schedule field.
        let rows = match self.owner(&t.source) {
            Some(lib) => lib
                .schedule
                .rows
                .get(&t.id)
                .map(Vec::as_slice)
                .unwrap_or_default(),
            None if t.source == attached::SOURCE => self
                .attached
                .schedule
                .rows
                .get(&t.id)
                .map(Vec::as_slice)
                .unwrap_or_default(),
            None if t.source == "iptv-org" => self
                .guide
                .directory
                .programs
                .get(&t.id)
                .map(Vec::as_slice)
                .unwrap_or_default(),
            None => self.guide.programs.as_slice(),
        };
        rows.iter().filter(|v| v.channel_id == t.id)
    }
    fn open_listing(&mut self, mut channel: Tile, p: Programme, cx: &mut Context<Self>) {
        let now = Utc::now().timestamp();
        if bounds(&p).is_some_and(|(a, b)| a <= now && now < b) {
            self.activate(channel, cx);
            return;
        }
        if let Some(id) = p.id {
            channel.id = id.to_string();
        }
        channel.category = "Program".into();
        channel.source_title = channel.title;
        channel.title = p.title;
        channel.subtitle = label(stamp(&p.start).unwrap_or(now), "%a, %b %-d · %-I:%M %p");
        channel.description = p.description;
        self.detail = Some(channel);
    }
    pub(super) fn tv_details(&self, t: &Tile) -> bool {
        matches!(t.category.as_str(), "Program" | "LiveTvProgram")
    }
    fn listing_for(&self, t: &Tile) -> Option<Programme> {
        if t.source == attached::SOURCE {
            let key = Uuid::parse_str(&t.id).ok()?;
            self.attached
                .schedule
                .rows
                .values()
                .flatten()
                .find(|p| p.id == Some(key))
                .cloned()
        } else {
            self.owner(&t.source).and_then(|lib| lib.airing(&t.id))
        }
    }
    pub(super) fn airing_now(&self, t: &Tile) -> bool {
        self.listing_for(t)
            .and_then(|p| bounds(&p))
            .is_some_and(|(a, b)| (a..b).contains(&Utc::now().timestamp()))
    }
    pub(super) fn future_show(&self, t: &Tile) -> bool {
        self.tv_details(t)
            && self
                .listing_for(t)
                .and_then(|p| stamp(&p.start))
                .is_some_and(|a| a > Utc::now().timestamp())
    }
    pub(super) fn record_detail(&mut self) {
        if let Some(t) = self.detail.clone()
            && self.future_show(&t)
        {
            if t.source == attached::SOURCE {
                self.attached.record(&t.id);
            } else if let Some(lib) = self.owner_mut(&t.source) {
                lib.record(&t.id);
            }
        }
    }
    pub(super) fn recording_controls(
        &self,
        t: &Tile,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut bar = div().flex().flex_col().gap_2();
        let Some(schedule) = (if t.source == attached::SOURCE {
            Some(&self.attached.schedule)
        } else {
            self.owner(&t.source).map(|owner| &owner.schedule)
        }) else {
            return bar.child("This broadcaster does not provide recording through Bluefin.");
        };
        if Uuid::parse_str(&t.id).is_ok_and(|id| schedule.recorded.contains(&id)) {
            return bar.child("Recording scheduled.");
        }
        if !self.future_show(t) {
            return bar.child(
                "This listing is no longer upcoming. Check Live TV for the current schedule.",
            );
        }
        if schedule.action.is_none() {
            bar = bar.child(
                self.button("record", "Record this program", ink)
                    .bg(rgb(PERIWINKLE))
                    .text_color(rgb(NAVY))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.record_detail();
                        this.changed(cx);
                    })),
            );
        }
        bar.child(schedule.message.clone())
    }
    fn guide_enabled(&self) -> bool {
        self.preferences.live
            || self.attached.connected
            || self.library.session.is_some()
            || self.on_device.session.is_some()
    }
    fn flip_favorites(&mut self) {
        self.guide.favorites = !self.guide.favorites;
        self.selected = 0;
        self.guide.scroll = ScrollHandle::new();
    }
    fn refresh_guide(&mut self) {
        self.guide.directory = Default::default();
        self.error.clear();
        if self.preferences.live {
            self.request_guide();
        }
        self.attached.retry();
        self.library.refresh();
        self.on_device.refresh();
    }
    pub(super) fn guide_key(&mut self, key: &str, portrait: bool, cx: &mut Context<Self>) {
        if let Some(index) = self.guide.toolbar {
            match key {
                "left" => self.guide.toolbar = Some(index.saturating_sub(1)),
                "right" => self.guide.toolbar = Some((index + 1).min(if portrait { 5 } else { 6 })),
                "up" | "tab" | "back" | "escape" => {
                    self.guide.toolbar = None;
                    self.in_menu = true
                }
                "down" => self.guide.toolbar = None,
                "enter" | "space" => match index {
                    0..=2 => self.guide.advance(index as i64 - 1),
                    3 => self.flip_favorites(),
                    4 => self.browse(Shelf::Live),
                    5 => {
                        self.searching = true;
                        self.guide.toolbar = None;
                    }
                    _ => self.refresh_guide(),
                },
                _ => {}
            }
            return;
        }
        let count = self.channels().count();
        self.selected = self.selected.min(count.saturating_sub(1));
        let tile = self.channels().nth(self.selected).cloned();
        match key {
            "tab" | "escape" | "back" => self.in_menu = true,
            "up" if self.selected == 0 && self.guide_enabled() => {
                self.guide.toolbar = Some(1);
                self.guide.star = false
            }
            "up" if self.selected == 0 => self.in_menu = true,
            "up" => self.selected -= 1,
            "down" => {
                self.selected = (self.selected + 1).min(count.saturating_sub(1));
                if self.selected + 3 >= count {
                    if self.guide.directory.more() {
                        self.guide.directory.load(&self.preferences);
                    }
                    self.attached.next();
                    self.on_device.next();
                    self.library.next();
                }
            }
            "right" | "enter" if !self.guide_enabled() => self.browse(Shelf::Sources),
            "s" => self.searching = true,
            "left" if self.guide.cursor.is_none() && !self.guide.star && tile.is_some() => {
                self.guide.star = true
            }
            "right" if self.guide.star => self.guide.star = false,
            "left" if self.guide.star => {
                self.guide.star = false;
                self.guide.advance(-1)
            }
            "enter" | "space" if self.guide.star => {
                if let Some(t) = tile {
                    self.toggle_favorite(&t)
                }
            }
            "right" => self.guide.advance(1),
            "left" => self.guide.advance(-1),
            "home" | "n" => {
                self.guide.star = false;
                self.guide.advance(0)
            }
            "r" => self.refresh_guide(),
            "e" => self.browse(Shelf::Live),
            "f" | "i" | "info" => {
                if let Some(t) = tile {
                    self.toggle_favorite(&t)
                }
            }
            "enter" | "space" => {
                if let Some(t) = tile {
                    let at = self.guide.cursor.unwrap_or_else(|| Utc::now().timestamp());
                    let listing = self
                        .listings(&t)
                        .find(|p| bounds(p).is_some_and(|(a, b)| a <= at && at < b))
                        .cloned();
                    if let Some(p) = listing {
                        self.open_listing(t, p, cx)
                    } else if self.guide.cursor.is_none() {
                        self.activate(t, cx)
                    }
                }
            }
            _ => return,
        }
        if matches!(key, "up" | "down") {
            self.guide.scroll.scroll_to_item(self.selected)
        }
    }
    pub(super) fn guide_view(
        &self,
        portrait: bool,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut page = div().flex().flex_col().flex_1().min_h_0().gap_2().px_2();
        if !self.guide_enabled() {
            return page
                .child("Turn on public live TV in Sources to see the guide.")
                .child(
                    self.button("live-settings", "Sources", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.browse(Shelf::Sources);
                            this.changed(cx)
                        })),
                );
        }
        let now = Utc::now().timestamp();
        let start = self.guide.start(now);
        let slots = if portrait { 2 } else { 4 };
        let span = slots * STEP;
        let name_width = if portrait { 125. } else { 210. };
        let wash = rgba((ink << 8) | 18);
        let forward = |delta| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                this.guide.advance(delta);
                this.changed(cx)
            })
        };
        let controls = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .items_center()
            .child(self.button("earlier", "‹", ink).on_click(forward(-1)))
            .child(self.button("now", "Now", ink).on_click(forward(0)))
            .child(self.button("later", "›", ink).on_click(forward(1)))
            .child(
                self.button(
                    "guide-favorites",
                    if self.guide.favorites {
                        "All channels"
                    } else {
                        "Favorites"
                    },
                    ink,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.flip_favorites();
                    this.changed(cx)
                })),
            )
            .child(
                self.button("guide-explore", "Explore", ink)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.browse(Shelf::Live);
                        this.changed(cx)
                    })),
            )
            .when(!portrait, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_w(px(205.))
                        .child(self.search_field(ink, cx)),
                )
            })
            .when(
                !portrait
                    || !self.guide.error.is_empty()
                    || !self.guide.directory.message.is_empty(),
                |d| {
                    d.child(
                        self.button("guide-refresh", "Refresh", ink)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_guide();
                                this.changed(cx)
                            })),
                    )
                },
            );
        page = page.child(controls);
        if portrait {
            page = page.child(self.search_field(ink, cx));
        }
        let mut messages = Vec::new();
        for lib in [&self.on_device, &self.library] {
            for text in [&lib.error, &lib.schedule.error, &lib.schedule.message] {
                if !text.is_empty() {
                    messages.push(text.as_str());
                }
            }
        }
        for text in [
            &self.attached.error,
            &self.attached.schedule.message,
            &self.attached.schedule.error,
        ] {
            if !text.is_empty() {
                messages.push(text.as_str());
            }
        }
        if !self.guide.error.is_empty() {
            messages.push(&self.guide.error);
        }
        if !self.guide.directory.message.is_empty() {
            messages.push(&self.guide.directory.message)
        }
        if self.guide.directory.loading() {
            messages.push("Loading public channels…")
        }
        if !self.error.is_empty() {
            messages.push(&self.error)
        }
        if let Some(msg) = messages.last() {
            page = page.child(div().text_sm().child(msg.to_string()))
        }
        let mut ruler = div().flex().flex_1().min_w_0();
        for i in 0..slots {
            ruler = ruler.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_1()
                    .child(label(start + i * STEP, "%-I:%M %p")),
            );
        }
        page = page.child(
            div()
                .flex()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    div()
                        .flex_none()
                        .w(px(name_width))
                        .child(label(start, "%a, %b %-d")),
                )
                .child(ruler),
        );
        let mut list = div()
            .id("guide-rows")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.guide.scroll)
            .gap_1();
        let progress = ((now - start) as f32 / span as f32).clamp(0., 1.);
        let mut empty = true;
        for (i, channel) in self.channels().enumerate() {
            empty = false;
            let favorite = self.is_favorite(channel);
            let tile = channel.clone();
            let watch = channel.clone();
            let active = i == self.selected
                && !self.in_menu
                && self.guide.toolbar.is_none()
                && !self.searching;
            let name = div()
                .w(px(name_width))
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .pr_1()
                .child(
                    div()
                        .id("star")
                        .flex_none()
                        .cursor_pointer()
                        .text_xl()
                        .text_color(rgb(if favorite { PERIWINKLE } else { ink }))
                        .p_1()
                        .when(active && self.guide.star, |d| {
                            d.rounded_full().bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                        })
                        .child(if favorite { "★" } else { "☆" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_favorite(&tile);
                            this.changed(cx)
                        })),
                )
                .child(
                    div()
                        .id("channel")
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .overflow_hidden()
                        .max_h(px(62.))
                        .child(channel.title.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.activate(watch.clone(), cx);
                            this.changed(cx)
                        })),
                );
            let mut lane = div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded_lg()
                .overflow_hidden()
                .bg(wash);
            if progress > 0. && now < start + span {
                lane = lane.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(gpui::relative(progress))
                        .bg(rgba((PERIWINKLE << 8) | 112)),
                );
            }
            let mut covered = start;
            let mut any = false;
            for (j, p) in self.listings(channel).enumerate() {
                let Some((a, b)) = bounds(p) else { continue };
                let Some((left, width)) = segment(start, span, covered, a, b) else {
                    continue;
                };
                covered = b;
                any = true;
                let tile = channel.clone();
                let listing = p.clone();
                let selected = active
                    && !self.guide.star
                    && (a..b).contains(&self.guide.cursor.unwrap_or(now));
                lane = lane.child(
                    div()
                        .absolute()
                        .h_full()
                        .left(gpui::relative(left))
                        .w(gpui::relative(width))
                        .pr_1()
                        .child(
                            div()
                                .id(("program", j))
                                .size_full()
                                .cursor_pointer()
                                .rounded_lg()
                                .px_2()
                                .py_1()
                                .overflow_hidden()
                                .bg(wash)
                                .hover(|d| d.bg(rgba((PERIWINKLE << 8) | 105)))
                                .when(selected, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(p.title.clone()),
                                )
                                .child(div().text_xs().truncate().child(format!(
                                    "{} – {}",
                                    label(a, "%-I:%M"),
                                    label(b, "%-I:%M %p")
                                )))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.selected = i;
                                    this.open_listing(tile.clone(), listing.clone(), cx);
                                    this.changed(cx)
                                })),
                        ),
                );
            }
            if !any {
                let pending = self.owner(&channel.source).map_or(
                    if channel.source == "iptv-org" {
                        self.guide.directory.schedule.is_some()
                    } else {
                        self.guide.pending.is_some()
                    },
                    |lib| lib.schedule.pending.is_some(),
                );
                let t = channel.clone();
                let live = self.guide.cursor.is_none();
                lane = lane.child(
                    div()
                        .id("no-program")
                        .relative()
                        .size_full()
                        .flex()
                        .items_center()
                        .px_2()
                        .text_sm()
                        .child(if pending {
                            "Loading schedule…"
                        } else if live {
                            "Watch live · No listing"
                        } else {
                            "No listing at this time"
                        })
                        .when(live, |d| {
                            d.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.activate(t.clone(), cx);
                                    this.changed(cx)
                                }))
                        }),
                );
            }
            list = list.child(
                div()
                    .id(("guide-channel", i))
                    .flex()
                    .items_center()
                    .h(px(70.))
                    .flex_none()
                    .when(active, |d| d.rounded_lg().bg(rgba((PERIWINKLE << 8) | 55)))
                    .child(name)
                    .child(lane),
            );
        }
        if empty {
            list = list.child(div().py_3().child(
                if self.library.busy() || self.on_device.busy() {
                    "Loading channels…"
                } else if self.guide.favorites {
                    "Select the star next to a channel to add it to Favorites."
                } else if !self.query.is_empty() {
                    "No matching channels."
                } else {
                    "No channels here yet. Add live TV in Sources."
                },
            ));
        }
        if self.guide.directory.more() {
            list = list.child(
                self.button(
                    "more-public",
                    format!(
                        "More public channels · {} of {}",
                        self.guide.directory.rows.len(),
                        self.guide.directory.total
                    ),
                    ink,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.guide.directory.load(&this.preferences);
                    this.changed(cx)
                })),
            );
        }
        if self.library.has_more() || self.on_device.has_more() || self.attached.has_more() {
            list = list.child(
                self.button("more-guide", "Load more channels", ink)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.attached.next();
                        this.library.next();
                        this.on_device.next();
                        this.changed(cx)
                    })),
            );
        }
        page.child(list)
    }
}

fn segment(start: i64, span: i64, covered: i64, a: i64, b: i64) -> Option<(f32, f32)> {
    let left = a.max(start).max(covered);
    let end = b.min(start + span);
    if left >= end {
        return None;
    }
    Some((
        (left - start) as f32 / span as f32,
        (end - left) as f32 / span as f32,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn clips_overlap_and_never_invents_coverage() {
        assert_eq!(segment(100, 100, 100, 0, 125), Some((0., 0.25)));
        assert_eq!(segment(100, 100, 125, 120, 250), Some((0.25, 0.75)));
        assert_eq!(segment(100, 100, 125, 150, 200), Some((0.5, 0.5)));
        for (start, end) in [(200, 201), (30, 100), (99, 100), (99, 124), (155, 150)] {
            assert!(segment(100, 100, 125, start, end).is_none())
        }
        assert_eq!(
            stamp("2026-04-04T23:45:00-07:00"),
            stamp("2026-04-05T06:45:00Z")
        );
        assert!(stamp("2026-02-31T00:00:00Z").is_none());
    }
    #[test]
    fn projected_schedule_preserves_timers_and_rejects_unusable_entries() {
        let key = Uuid::from_u128(20);
        let mut input = serde_json::json!({"key":key.to_string(),"title":"Match", "scheduled":true,
            "start":utc(1800), "end":utc(3600)});
        let mut schedule = Schedule::default();
        schedule.add_program(&input);
        assert!(schedule.recorded.contains(&key));
        for (field, value) in [
            ("key", Uuid::nil().to_string()),
            ("end", utc(1800)),
            ("title", " ".into()),
        ] {
            let original = input[field].take();
            input[field] = value.into();
            assert!(projected_program(&input).is_none());
            input[field] = original;
        }
    }

    #[test]
    fn recording_requires_a_matching_future_program_on_the_selected_channel() {
        let id = Uuid::new_v4();
        let channel = Uuid::new_v4();
        let p = Programme {
            id: Some(id),
            channel_id: channel.to_string(),
            title: "News".into(),
            description: String::new(),
            start: utc(3600),
            end: utc(5400),
        };
        let mut defaults = json!({"ProgramId":id.simple().to_string(),"ChannelId":channel.simple().to_string(),"StartDate":utc(3600),"EndDate":utc(5400)});
        assert!(matches_timer(&defaults, &p, 3500));
        assert!(!matches_timer(&defaults, &p, 3600));
        assert!(!matches_timer(&Value::Null, &p, 3500));
        for (key, changed) in [
            ("ChannelId", Uuid::new_v4().to_string()),
            ("ProgramId", Uuid::new_v4().to_string()),
            ("EndDate", utc(5410)),
            ("StartDate", utc(3599)),
        ] {
            let old = defaults[key].take();
            defaults[key] = Value::String(changed);
            assert!(!matches_timer(&defaults, &p, 3500));
            defaults[key] = old;
        }
    }
    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn guide_uses_authenticated_windows_and_submits_one_confirmed_timer() {
        use std::io::{BufRead, BufReader, Read, Write};
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let s = Session {
            base: url::Url::parse(&format!("http://{}/", server.local_addr().unwrap())).unwrap(),
            user: Uuid::new_v4(),
            token: "guide-fixture".into(),
        };
        let id = Uuid::new_v4();
        let channel = Uuid::new_v4();
        let start = slot(Utc::now().timestamp()) + STEP * 2;
        let handle = std::thread::spawn(move || {
            let defaults = json!({"ProgramId":id,"ChannelId":channel,"StartDate":utc(start),"EndDate":utc(start+STEP),"PrePaddingSeconds":40,"Name":"The Interview"});
            for i in 0..4 {
                let (mut socket, _) = server.accept().unwrap();
                socket
                    .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                    .unwrap();
                let mut read = BufReader::new(&socket);
                let mut line = String::new();
                read.read_line(&mut line).unwrap();
                let mut auth = false;
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    assert!(read.read_line(&mut header).unwrap() > 0);
                    if header == "\r\n" {
                        break;
                    }
                    let header = header.to_ascii_lowercase();
                    if header.starts_with("authorization:") {
                        auth = header.contains("guide-fixture");
                    }
                    if let Some(n) = header.strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                }
                assert!(auth && !line.contains("guide-fixture"));
                let body = match i {
                    0 => {
                        assert!(line.starts_with("GET /LiveTv/Programs?"));
                        assert!(
                            line.contains("MinEndDate=")
                                && line.contains("MaxStartDate=")
                                && line.contains(&channel.to_string())
                        );
                        json!({"Items":[{"Id":id,"Type":"Program","Name":"The Interview","ChannelId":channel,"StartDate":utc(start),"EndDate":utc(start+STEP)},{"Id":Uuid::new_v4(),"Name":"Unrelated","ChannelId":Uuid::new_v4(),"StartDate":utc(start),"EndDate":utc(start+STEP)}],"TotalRecordCount":2}).to_string()
                    }
                    1 => {
                        assert!(
                            line.starts_with(&format!(
                                "GET /LiveTv/Timers/Defaults?programId={id} "
                            ))
                        );
                        defaults.to_string()
                    }
                    2 => {
                        assert!(line.starts_with("POST /LiveTv/Timers "));
                        let mut b = vec![0; length];
                        read.read_exact(&mut b).unwrap();
                        assert_eq!(serde_json::from_slice::<Value>(&b).unwrap(), defaults);
                        String::new()
                    }
                    _ => {
                        assert!(
                            line.starts_with("POST /Users/")
                                && line.contains(&format!("/FavoriteItems/{channel} "))
                        );
                        json!({"IsFavorite":true}).to_string()
                    }
                };
                write!(&mut socket,"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",body.len(),body).unwrap();
            }
        });
        fn wait<T>(job: Job<T>) -> T {
            for _ in 0..500 {
                if let Some(reply) = job.poll() {
                    return reply.unwrap();
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("Fixture timed out");
        }
        let rows = wait(instance::run(window(
            s.clone(),
            vec![channel],
            start - STEP,
            start + STEP * 2,
        )));
        assert_eq!(rows.len(), 1);
        let mut lib = Library::default();
        lib.session = Some(s);
        lib.objects.insert(
            channel,
            Item {
                id: channel,
                kind: "TvChannel".into(),
                ..Default::default()
            },
        );
        lib.schedule.rows = rows;
        lib.record(&id.to_string());
        lib.record(&id.to_string());
        assert!(matches!(wait(lib.schedule.action.take().unwrap()),Change::Recorded(v) if v==id));
        lib.favorite(&channel.to_string());
        assert!(
            matches!(wait(lib.schedule.action.take().unwrap()),Change::Favorite(v,true) if v==channel)
        );
        handle.join().unwrap();
    }
}
