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

mod explore;
mod view;
pub(super) use explore::region_name;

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
    // Consumers that join many tiles to the guide must index this iterator
    // once, instead of searching every channel's schedule for every tile.
    pub(super) fn programmes(&self) -> impl Iterator<Item = &Programme> {
        self.rows.values().flatten()
    }

    /// Channel pages already carry the current broadcast. A wider window
    /// replaces this preview as soon as that channel's listings arrive.
    pub(super) fn seed_channel(&mut self, channel: &mut Item) {
        if channel.kind == "TvChannel"
            && let Some(raw) = channel.current_program.take()
            && let Ok(item) = serde_json::from_value::<Item>(raw)
            && item.channel_id == Some(channel.id)
            && item.name.len() <= 4096
            && item.overview.len() <= 65536
            && let Some(program) = convert(&item)
        {
            self.rows
                .entry(program.channel_id.clone())
                .or_insert_with(|| vec![program]);
        }
    }

    pub(super) fn page_loading(&self) -> bool {
        self.pending.is_some()
    }

    pub fn add_program(&mut self, input: &Value) {
        if let Some(program) = projected_program(input) {
            if (input["scheduled"] == true || input["scheduled"] == "true")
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
            Ok(Change::Opened) => String::new(),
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
    // Keep the encoded request and the response inside the protocol bounds.
    const PAGE: usize = 180;
    for chunk in channels.chunks(18) {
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
                ("Limit", PAGE.to_string()),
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
                || total.map_or(count < PAGE, |n| n <= next as u64)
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
    requested: usize,
    completed: usize,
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
    Opened,
}
impl Schedule {
    pub fn clear_rows(&mut self) {
        self.pending = None;
        self.channels.clear();
        self.requested = 0;
        self.completed = 0;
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
        let reset = start < self.range.start
            || start + 4 * STEP > self.range.end
            || !channels.starts_with(&self.channels);
        if !self.channels.is_empty() && (reset || (s.is_none() && self.channels != channels)) {
            self.clear_rows();
        }
        self.channels = channels;
        if s.is_some() && self.requested == 0 {
            // At most four half-hour slots fit, even on a television.
            self.range = (start - STEP)..(start + 5 * STEP);
        }
        if s.is_none() && self.requested == 0 {
            self.requested = self.channels.len();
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
        if let Some(job) = &mut self.pending {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll() {
                self.pending = None;
                self.completed = self.requested;
                match reply {
                    Ok((rows, scheduled)) => {
                        self.rows.extend(rows);
                        self.recorded.extend(scheduled);
                    }
                    Err(_) => self.error = "Some listings unavailable. Refresh to retry.".into(),
                }
            }
        }
        // Publish the first screen independently. Paged channel appends
        // keep completed rows and never restart a request in flight.
        if let Some(session) = s
            && self.pending.is_none()
            && self.requested < self.channels.len()
        {
            let count = if self.requested == 0 { 10 } else { 18 };
            let end = (self.requested + count).min(self.channels.len());
            let load = window(
                session.clone(),
                self.channels[self.requested..end].to_vec(),
                self.range.start,
                self.range.end,
            );
            self.requested = end;
            let mut job = instance::run(async move { Ok((load.await?, HashSet::new())) });
            job.notify_on_completion(cx);
            self.pending = Some(job);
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
                self.invalidate_channels();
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
            Ok(Change::Opened) => String::new(),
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
    pub expanded: bool,
    pub genre: Option<String>,
    pub edit_checks: Option<u8>,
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
    pub genres: ScrollHandle,
    // The row pitch is updated on layout so keyboard navigation can reveal
    // rows that are outside the currently materialized window.
    pitch: std::cell::Cell<f32>,
    insets: std::cell::Cell<f32>,
    last_slot: Option<i64>,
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
                "guide-recordings",
            ]
            .get(n)
            .copied()
        }) == Some(id)
    }
    fn start(&self, now: i64) -> i64 {
        self.cursor.unwrap_or_else(|| slot(now))
    }
    fn advance(&mut self, delta: i64) {
        let now = Utc::now().timestamp();
        if delta == 0 {
            self.cursor = None;
            return;
        }
        let from = self.start(now);
        let next = if delta < 0 {
            slot(from - 1)
        } else {
            slot(from) + STEP
        };
        self.seek(next, now);
    }
    fn seek(&mut self, target: i64, now: i64) {
        let home = slot(now);
        let end = self.last_slot.unwrap_or(home + 7 * 86400).max(home);
        let target = target.clamp(home - STEP, end);
        self.cursor = (target != home).then_some(target);
    }
    fn reveal(&self, index: usize) {
        let pitch = self.pitch.get();
        let height = f32::from(self.scroll.bounds().size.height) - self.insets.get();
        if pitch <= 0. || height < pitch {
            return;
        }
        let top = pitch * index as f32;
        let y = (-f32::from(self.scroll.offset().y)).clamp(top + pitch - height, top);
        self.scroll.set_offset(gpui::point(px(0.), px(-y)));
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
        // Private servers provide a sliding window. Public schedules have a
        // finite end, which can move as more directories finish loading.
        if self.library.session.is_some()
            || self.on_device.session.is_some()
            || self.attached.connected
        {
            self.guide.last_slot = None;
        } else {
            self.guide.last_slot = self
                .guide
                .directory
                .programs
                .values()
                .flat_map(|row| row.last())
                .chain(self.guide.programs.iter())
                .filter_map(|p| stamp(&p.end))
                .max()
                .map(|end| slot(end - 1));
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
        // Do not put public stations under the pointer and then replace
        // them with a different lineup while the first owned page arrives.
        let awaiting_owned = self.guide.genre.is_none()
            && [&self.library, &self.on_device]
                .iter()
                .any(|lib| lib.session.is_some() && lib.busy() && lib.rows.is_empty());
        // Leave owned stations first. The optional directory has a curated
        // lineup, while the two built-in EC feeds often run only during events.
        self.live_channels()
            .filter(|t| t.source != "public-live")
            .chain(
                self.items
                    .iter()
                    .filter(|t| t.source == "public-live" && t.category == "Television"),
            )
            .filter(move |t| {
                !awaiting_owned || matches!(t.source.as_str(), DEVICE | LIBRARY | attached::SOURCE)
            })
            .filter(|t| {
                t.source == "iptv-org"
                    || (self.guide.genre.is_none() && catalog::matches(t, Shelf::Live, &self.query)
                        || self
                            .listings(t)
                            .any(|p| p.title.to_lowercase().contains(&self.query.to_lowercase())))
            })
            .filter(|t| self.guide.directory.ready(t))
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
    pub(super) fn programme_time(&self, t: &Tile) -> Option<(i64, i64)> {
        bounds(&self.listing_for(t)?)
    }
    pub(super) fn airing_now(&self, t: &Tile) -> bool {
        self.programme_time(t)
            .is_some_and(|(a, b)| (a..b).contains(&Utc::now().timestamp()))
    }
    pub(super) fn future_show(&self, t: &Tile) -> bool {
        self.tv_details(t)
            && self
                .listing_for(t)
                .and_then(|p| stamp(&p.start))
                .is_some_and(|a| a > Utc::now().timestamp())
    }
    pub(super) fn recording_allowed(&self, t: &Tile) -> bool {
        t.shelf != Shelf::Sports
            || (t.source == attached::SOURCE && t.plan["canRecord"] == true)
            || self
                .owner(&t.source)
                .is_some_and(|lib| lib.recording == Some(true))
    }
    pub(super) fn recording_scheduled(&self, t: &Tile) -> bool {
        let schedule = if t.source == attached::SOURCE {
            Some(&self.attached.schedule)
        } else {
            self.owner(&t.source).map(|lib| &lib.schedule)
        };
        schedule.is_some_and(|s| Uuid::parse_str(&t.id).is_ok_and(|id| s.recorded.contains(&id)))
    }
    pub(super) fn record_detail(&mut self) {
        if let Some(t) = self.detail.clone()
            && self.future_show(&t)
            && self.recording_allowed(&t)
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
            return bar.child("This broadcaster does not provide recording through bluefin.");
        };
        if Uuid::parse_str(&t.id).is_ok_and(|id| schedule.recorded.contains(&id)) {
            return bar.child("Recording scheduled.");
        }
        if !self.future_show(t) {
            return bar.child(
                "This listing is no longer upcoming. Check Live TV for the current schedule.",
            );
        }
        if !self.recording_allowed(t) {
            return bar.child("Check this channel again when coverage begins.");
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
    fn can_open_recordings(&self) -> bool {
        cfg!(target_os = "tvos") && self.attached.connected
    }
    fn open_recordings(&mut self) {
        if !self.can_open_recordings() || self.attached.schedule.action.is_some() {
            return;
        }
        self.attached.schedule.action = Some(instance::run(async {
            let reply = attached::request(serde_json::json!({"op":"recordings"})).await?;
            if reply["opened"] != true {
                return Err("Recordings unavailable".into());
            }
            Ok(Change::Opened)
        }));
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
    pub(super) fn guide_key(&mut self, key: &str, _portrait: bool, cx: &mut Context<Self>) {
        if self.guide.expanded && matches!(key, "back" | "escape") {
            self.close_expanded_guide();
            self.guide.toolbar = None;
            return;
        }
        if let Some(index) = self.guide.toolbar {
            match key {
                "left" => self.guide.toolbar = Some(index.saturating_sub(1)),
                "right" => {
                    self.guide.toolbar =
                        Some((index + 1).min(if self.can_open_recordings() { 7 } else { 6 }))
                }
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
                    7 => self.open_recordings(),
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
                    if self.guide.directory.more() && !self.guide.directory.checking() {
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
            self.guide.reveal(self.selected)
        }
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
    #[test]
    fn current_broadcast_previews_are_scoped_and_do_not_replace_a_full_window() {
        let id = Uuid::new_v4();
        let station = |owner, title| {
            serde_json::from_value::<Item>(json!({
                "Id": id, "Type":"TvChannel", "CurrentProgram":{
                    "Id":Uuid::new_v4(), "Name":title, "Type":"Program", "ChannelId":owner,
                    "StartDate":utc(3600), "EndDate":utc(5400)
                }
            }))
            .unwrap()
        };
        let mut schedule = Schedule::default();
        schedule.seed_channel(&mut station(Uuid::new_v4(), "Unrelated"));
        assert!(schedule.rows.is_empty());
        let mut channel = station(id, "Live now");
        assert!(
            serde_json::to_value(&channel)
                .unwrap()
                .get("CurrentProgram")
                .is_none()
        );
        schedule.seed_channel(&mut channel);
        schedule.seed_channel(&mut station(id, "Older preview"));
        assert_eq!(schedule.rows[&id.to_string()][0].title, "Live now");
        schedule.clear_rows();
        assert!(schedule.rows.is_empty());
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn guide_reads_large_windows_through_the_bounded_protocol() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let session = Session {
            base: url::Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap(),
            user: Uuid::new_v4(),
            token: "guide-fixture".into(),
        };
        let channel = Uuid::new_v4();
        let server = std::thread::spawn(move || {
            // A provider may enforce a smaller page size than we request.
            for first in [0, 125, 250] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                assert!(request.starts_with("GET /LiveTv/Programs?"));
                assert!(request.contains("Limit=180"));
                assert!(
                    request.contains(&format!("StartIndex={first}&"))
                        || request.contains(&format!("StartIndex={first} "))
                );
                while request != "\r\n" {
                    request.clear();
                    assert!(reader.read_line(&mut request).unwrap() > 0);
                }
                let page: Vec<_> = (first..(first + 125).min(251))
                    .map(|n| {
                        json!({
                            "Id": Uuid::new_v4(), "ChannelId": channel,
                            "Name": format!("Programme {n}"), "Type": "Program",
                            "StartDate": utc(n * 60), "EndDate": utc(n * 60 + 60)
                        })
                    })
                    .collect();
                let body = json!({"Items":page,"TotalRecordCount":251}).to_string();
                write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
            }
        });
        let job = instance::run(window(session, vec![channel], 0, 5 * 3600));
        for _ in 0..500 {
            if let Some(result) = job.poll() {
                let rows = result.unwrap();
                let row = &rows[&channel.to_string()];
                assert_eq!(row.len(), 251);
                assert_eq!(row.last().unwrap().title, "Programme 250");
                server.join().unwrap();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("Timed out waiting for the schedule");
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
