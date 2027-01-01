//! A paired app owns its session. GPUI receives a presentation of each page,
//! and can only address items that the host has issued in the current account.
use super::{Action, Bluefin, Context, Shelf, Tile, instance};
use serde_json::{Value, json};
use std::collections::HashSet;

pub const SOURCE: &str = "bluefin-attached";
pub(super) const ART: &str = "bluefin-thumbnail:";
pub(super) const WIDE: &str = "bluefin-wide:";
pub(super) const LOGO: &str = "bluefin-title-logo:";
pub(super) const BACKDROP: &str = "bluefin-backdrop:";

pub(super) fn large_art(key: &str) -> bool {
    key.starts_with(BACKDROP)
}
pub(super) fn backdrop(t: &Tile) -> Option<String> {
    (t.source == SOURCE
        && matches!(
            t.category.as_str(),
            "Movie" | "Episode" | "Series" | "Season" | "Video"
        ))
    .then(|| format!("{BACKDROP}{}", t.id))
}

pub(super) fn logo(t: &Tile) -> Option<String> {
    (t.source == SOURCE
        && matches!(
            t.category.as_str(),
            "Movie" | "Episode" | "Series" | "Season"
        ))
    .then(|| format!("{LOGO}{}", t.id))
}

/// Only an attached iOS host that implements the full Music tab accepts
/// this event. Older hosts continue through the portable Library page.
#[cfg(target_family = "wasm")]
pub(super) fn open_music_library() -> bool {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = r#"
        export function openNativeMusicLibrary() {
            return !window.dispatchEvent(new Event('bluefin-music-library', {cancelable:true}))
        }
    "#)]
    extern "C" {
        #[wasm_bindgen(js_name = openNativeMusicLibrary)]
        fn open() -> bool;
    }
    available() && open()
}

pub fn available() -> bool {
    #[cfg(target_family = "wasm")]
    {
        return web_sys::window()
            .is_some_and(|w| w.location().protocol().as_deref() == Ok("bluefin-gpui:"));
    }
    #[cfg(not(target_family = "wasm"))]
    {
        cfg!(target_os = "tvos")
    }
}

// The attached app owns protected playback. The browser owns the tab bar,
// including whether it is present above the safe-area inset.
#[cfg(target_family = "wasm")]
pub(super) fn native_dock(bottom: f32) -> f32 {
    use js_sys::Reflect;
    let Some(window) = web_sys::window().filter(|_| available()) else {
        return 0.;
    };
    let value = |name: &str| {
        Reflect::get(&window, &name.into()).ok()?.as_f64().map(|v| v as f32)
    };
    let key = "__bluefinNativeDockBottom";
    if value(key) != Some(bottom)
        && Reflect::set(&window, &key.into(), &bottom.into()).unwrap_or(false)
    {
        super::host::notify_host("bluefin-dock-placement");
    }
    if bottom < 0. {
        return 0.;
    }
    value("__bluefinNativeDockHeight")
        .filter(|v| v.is_finite() && *v > 0.)
        .map_or(0., |height| height + 8.)
}

#[cfg(target_family = "wasm")]
async fn send(request: Value) -> Result<Vec<u8>, String> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = r#"
        export async function applePage(text, maxBytes) {
            if (location.protocol !== "bluefin-gpui:") throw Error();
            const data = await window.webkit.messageHandlers.bluefinPage.postMessage(text);
            if (typeof data !== 'string' || data.length > maxBytes) throw Error();
            if (data.startsWith("image:")) {
                const b = atob(data.slice(6)), out = new Uint8Array(b.length);
                for(let i=0;i<b.length;i++) out[i]=b.charCodeAt(i);
                return out;
            }
            return new TextEncoder().encode(data);
        }
    "#)]
    extern "C" {
        #[wasm_bindgen(catch, js_name = applePage)]
        async fn read(s: &str, max_bytes: usize) -> Result<JsValue, JsValue>;
    }
    let limit = if request["op"] == "public"
        && request["input"]["operation"] == "freeLibraryResource"
        && request["input"]["action"] == "read"
    {
        bluefin_catalog::public_resources::MAX_RESPONSE_BYTES
    } else {
        4 * 1024 * 1024
    };
    let bytes = read(&request.to_string(), limit)
        .await
        .map_err(|_| "The app could not load this item.")?;
    Ok(js_sys::Uint8Array::new(&bytes).to_vec())
}

#[cfg(target_os = "tvos")]
async fn send(request: Value) -> Result<Vec<u8>, String> {
    use std::ffi::c_void;
    type Reply = futures_channel::oneshot::Sender<Vec<u8>>;
    unsafe extern "C" {
        fn bluefin_tv_request(
            bytes: *const u8,
            size: usize,
            context: *mut c_void,
            finish: extern "C" fn(*mut c_void, *const u8, usize),
        );
    }
    extern "C" fn finish(context: *mut c_void, bytes: *const u8, size: usize) {
        // The host resolves exactly once, including failure/cancellation. The
        // sender remains valid even if the user has left the requesting page.
        let tx = unsafe { Box::from_raw(context.cast::<Reply>()) };
        if !bytes.is_null()
            && (1..=bluefin_catalog::public_resources::MAX_RESPONSE_BYTES).contains(&size)
        {
            let _ = tx.send(unsafe { std::slice::from_raw_parts(bytes, size) }.to_vec());
        }
    }
    let bytes = request.to_string();
    let (tx, rx) = futures_channel::oneshot::channel::<Vec<u8>>();
    // The host copies bytes before returning. The pointer belongs to finish.
    unsafe {
        bluefin_tv_request(
            bytes.as_ptr(),
            bytes.len(),
            Box::into_raw(Box::new(tx)).cast(),
            finish,
        )
    };
    rx.await
        .map_err(|_| "The app could not load this item.".to_owned())
}

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
async fn send(_: Value) -> Result<Vec<u8>, String> {
    Err("No attached library".into())
}

pub(super) async fn jacket(source: &str, id: &str) -> Result<Vec<u8>, String> {
    send(json!({"op":"jacket","input":{"sourceId":source,"itemId":id,
          "enabled":true,"freeLibrariesEnabled":true}}))
    .await
}

pub async fn request(input: Value) -> Result<Value, String> {
    serde_json::from_slice(&send(input).await?).map_err(|_| "Invalid library response.".to_owned())
}

fn artwork_request(key: &str) -> Option<Value> {
    let (id, variant) = if let Some(id) = key.strip_prefix(BACKDROP) {
        (id, "backdrop")
    } else if let Some(id) = key.strip_prefix(LOGO) {
        (id, "logo")
    } else if let Some(id) = key.strip_prefix(WIDE) {
        (id, "wide")
    } else {
        (key.strip_prefix(ART)?, "thumbnail")
    };
    let id = uuid::Uuid::parse_str(id).ok()?.to_string();
    Some(json!({"op":"art","key":id,"variant":variant}))
}

pub async fn image(key: &str) -> Option<Result<Vec<u8>, String>> {
    Some(send(artwork_request(key)?).await)
}

#[derive(Default)]
pub struct Library {
    pub rows: Vec<Tile>,
    pub schedule: super::guide::Schedule,
    pub favorites: HashSet<String>,
    pub connected: bool,
    settling: bool,
    pub error: String,
    view: Option<(Shelf, String, Option<String>, Option<i64>)>,
    loading: Option<instance::Job<Value>>,
    playing: Option<instance::Job<Value>>,
    song_change: Option<(String, String, bool, instance::Job<Value>)>,
    play_keys: Vec<String>,
    tuning_channel: bool,
    next: Option<usize>,
    start: usize,
}

pub(super) fn decode(row: &Value, parent: &Option<String>) -> Option<Tile> {
    let field = |name: &str| row[name].as_str().unwrap_or_default().to_owned();
    let id = uuid::Uuid::parse_str(row["key"].as_str()?)
        .ok()
        .filter(|id| !id.is_nil())?
        .to_string();
    let kind = field("kind");
    let (shelf, action) = match kind.as_str() {
        "Movie" | "Video" | "Trailer" => (Shelf::Movies, Action::Play),
        "Series" | "Season" => (Shelf::Series, Action::Browse),
        "Episode" => (Shelf::Series, Action::Play),
        "Audio" | "MusicVideo" => (Shelf::Music, Action::Play),
        "MusicAlbum" | "MusicArtist" | "Playlist" => (Shelf::Music, Action::Browse),
        "TvChannel" => (Shelf::Live, Action::Play),
        "Program" => (Shelf::Sports, Action::Play),
        "BoxSet" | "Folder" | "CollectionFolder" => (Shelf::Collections, Action::Browse),
        _ => return None,
    };
    Some(Tile {
        preview: Some(format!("{ART}{id}")),
        id,
        title: field("title"),
        subtitle: field("subtitle"),
        description: field("summary"),
        source: SOURCE.into(),
        source_title: field("section"),
        source_url: String::new(),
        category: kind.clone(),
        credit: String::new(),
        shelf,
        action,
        parent: parent.clone(),
        plan: {
            let mut plan = Value::Null;
            if let Some(until) = row["verifiedUntil"].as_i64().or_else(|| row["verifiedUntil"].as_str()?.parse().ok()) {
                plan["verifiedUntil"] = until.into();
            }
            if let Some(state) = row["signalState"].as_str().filter(|s| !s.is_empty()).or_else(|| row["BluefinSignalState"].as_str()) {
                plan["signalState"] = json!(state);
            }
            if kind == "Program" {
                plan["canRecord"] = json!(row["canRecord"] == "true");
            }
            if kind == "Audio" {
                if field("download") == "audio" {
                    plan["audioDownload"] = json!(true);
                }
                if let Some(flag) = row["favorite"]
                    .as_bool()
                    .or_else(|| field("favorite").parse().ok())
                {
                    plan["favorite"] = flag.into();
                }
                if let Ok(at) = chrono::DateTime::parse_from_rfc3339(&field("playedAt")) {
                    plan["playedAt"] = at.timestamp_millis().into();
                }
                let music_id = field("musicId");
                if row["source"] == "personalLibrary"
                    && music_id.len() == 64
                    && music_id.bytes().all(|c| c.is_ascii_hexdigit())
                {
                    plan["musicId"] = music_id.into();
                    plan["source"] = "personalLibrary".into();
                    let apple = field("appleMusicId");
                    if apple.bytes().all(|c| c.is_ascii_digit())
                        && apple.parse::<u64>().is_ok_and(|id| id > 0)
                    {
                        plan["appleMusicId"] = apple.into();
                    }
                }
                plan["album"] = json!(field("album"));
                plan["genres"] = json!(field("genres").split('|').collect::<Vec<_>>());
            }
            if let Ok(p @ 1..=999) = field("progress").parse::<u16>() {
                plan["progress"] = json!(p)
            }
            if let Some(id) = crate::requests::catalog::library_id(
                &field("providerKind"),
                &field("provider"),
                &field("providerId"),
            ) {
                plan["identity"] = json!(id)
            }
            if let Ok(year) = field("year").parse::<u16>() {
                plan["year"] = json!(year)
            }
            plan
        },
        countries: vec![],
    })
}
impl Library {
    // The final Home projection may have late rows before the shelf the
    // viewer already selected. Keep surviving cards in place, retire removed
    // items and let the normal page merge append the remaining work.
    fn reconcile_home(&mut self, items: &[Value]) {
        let mut fresh: std::collections::HashMap<_, _> = items
            .iter()
            .take(160)
            .filter_map(|r| decode(r, &None))
            .map(|t| (t.id.clone(), t))
            .collect();
        self.rows.retain_mut(|t| {
            let Some(updated) = fresh.remove(&t.id) else {
                return false;
            };
            *t = updated;
            true
        });
    }

    pub(super) fn toggle_song_favorite(&mut self, tile: &Tile) -> Result<bool, ()> {
        if !available() || !self.connected || self.song_change.is_some() || tile.source != SOURCE {
            return Err(());
        }
        let row = self
            .rows
            .iter()
            .find(|r| r.id == tile.id && r.plan == tile.plan && super::shuffle::song(r))
            .ok_or(())?;
        let music_id = row.plan["musicId"].as_str().ok_or(())?.to_owned();
        let value = !row.plan["favorite"].as_bool().ok_or(())?;
        let input = json!({"op":"favorite", "key":row.id, "value":value});
        self.error.clear();
        self.song_change = Some((
            row.id.clone(),
            music_id,
            value,
            instance::run(request(input)),
        ));
        Ok(value)
    }

    fn finish_song_change(
        &mut self,
        key: &str,
        music_id: &str,
        value: bool,
        reply: Result<Value, String>,
    ) {
        // A host handle belongs to one presentation. Repeated playlist
        // occurrences have distinct handles but one scoped recording ID.
        if !self.connected
            || !self
                .rows
                .iter()
                .any(|r| r.id == key && r.plan["musicId"] == music_id)
        {
            return;
        }
        if !reply.is_ok_and(|r| r["favorite"] == value) {
            self.error = "Could not confirm the favorite change.".into();
            return;
        }
        for row in &mut self.rows {
            if row.plan["musicId"] == music_id {
                row.plan["favorite"] = value.into();
            }
        }
    }

    pub fn has_more(&self) -> bool {
        self.next.is_some() && self.loading.is_none()
    }
    pub fn allows_preview(&self, key: &str) -> bool {
        if let Some(id) = key.strip_prefix(LOGO) {
            return self.rows.iter().any(|t| t.id == id && logo(t).is_some());
        }
        if let Some(id) = key.strip_prefix(WIDE) {
            return self
                .rows
                .iter()
                .any(|t| t.id == id && matches!(t.category.as_str(), "Movie" | "Series"));
        }
        if let Some(id) = key.strip_prefix(BACKDROP) {
            return self
                .rows
                .iter()
                .any(|t| t.id == id && backdrop(t).is_some());
        }
        key.starts_with(ART) && self.rows.iter().any(|t| t.preview.as_deref() == Some(key))
    }
    pub fn loading_page(&self) -> bool {
        self.loading.is_some()
    }
    pub fn starting(&self) -> bool {
        self.playing.is_some()
    }
    pub fn play(&mut self, item: &Tile) {
        self.start_playback(item, false);
    }
    pub fn start_playback(&mut self, item: &Tile, tune_channel: bool) {
        if let Some(reason) = self.rows.iter().find(|row| row.id == item.id)
            .and_then(super::sports::watch::unavailable)
        {
            self.error = reason.into();
            return;
        }
        if self.playing.is_none()
            && self
                .rows
                .iter()
                .any(|t| t.id == item.id && t.action == Action::Play)
        {
            self.error.clear();
            self.play_keys = vec![item.id.clone()];
            self.tuning_channel = tune_channel;
            let mut input = json!({"op":"play","key":item.id});
            if tune_channel {
                input["tuneChannel"] = json!(true);
            }
            self.playing = Some(instance::run(request(input)));
        }
    }
    pub fn shuffle(&mut self, keys: Vec<String>) {
        if self.playing.is_none()
            && !keys.is_empty()
            && keys.len() <= super::shuffle::LIMIT
            && keys.iter().all(|id| {
                self.rows.iter().any(|row| {
                    &row.id == id && row.category == "Audio" && row.action == Action::Play
                })
            })
        {
            self.error.clear();
            let input = json!({"op":"play", "key":keys[0], "shuffle":keys});
            self.play_keys = keys;
            self.playing = Some(instance::run(request(input)));
        }
    }
    pub fn next(&mut self) {
        if let Some(start) = self.next.take() {
            self.load(start);
        }
    }
    // A manual Retry is a new user gesture. Never replay a selection on
    // background refresh, after changing views, or after access is revoked.
    pub fn retry_action(&mut self) {
        if self.playing.is_some() {
            return;
        }
        let keys = std::mem::take(&mut self.play_keys);
        if self.connected && !keys.is_empty() {
            if keys.len() > 1 {
                self.shuffle(keys);
            } else if let Some(item) = self.rows.iter().find(|t| t.id == keys[0]).cloned() {
                self.start_playback(&item, self.tuning_channel);
            }
            if self.playing.is_some() {
                return;
            }
        }
        self.retry();
    }
    pub fn retry(&mut self) {
        self.play_keys.clear();
        self.song_change = None;
        self.loading = None;
        self.view = None;
        self.rows.clear();
        self.next = None;
        self.schedule.clear_rows();
        self.favorites.clear();
        self.error.clear();
    }
    fn load(&mut self, start: usize) {
        self.load_page(start, false)
    }
    fn load_page(&mut self, start: usize, settled: bool) {
        let Some((shelf, term, parent, sports_at)) = &self.view else {
            return;
        };
        let mut input =
            json!({"op":"page","shelf":shelf.title(),"query":term,"parent":parent,"start":start});
        if let Some(at) = sports_at {
            input["sportsAt"] = json!(at);
        }
        if settled {
            input["settled"] = Value::Bool(true);
        }
        self.settling = settled;
        let debounce = !term.is_empty() && start == 0 && parent.is_none();
        self.start = start;
        self.loading = Some(instance::run(async move {
            if debounce {
                #[cfg(target_family = "wasm")]
                super::host::delay(190).await;
                #[cfg(not(target_family = "wasm"))]
                tokio::time::sleep(std::time::Duration::from_millis(190)).await;
            }
            request(input).await
        }));
    }
    pub fn update(
        &mut self,
        shelf: Shelf,
        query: &str,
        parent: Option<&Tile>,
        sports_at: Option<i64>,
        cx: &mut Context<Bluefin>,
    ) {
        if !available() {
            return;
        }
        let supported = matches!(
            shelf,
            Shelf::Home
                | Shelf::Series
                | Shelf::Movies
                | Shelf::Music
                | Shelf::Collections
                | Shelf::Search
                | Shelf::Guide
                | Shelf::Live
                | Shelf::Sports
        ) && (shelf != Shelf::Search || !query.trim().is_empty())
            && parent.is_none_or(|t| t.source == SOURCE);
        let view = supported.then(|| {
            (
                shelf,
                query.trim().to_owned(),
                parent.map(|p| p.id.clone()),
                sports_at,
            )
        });
        if view != self.view {
            self.play_keys.clear();
            self.loading = None;
            self.rows.clear();
            self.schedule.clear_rows();
            self.favorites.clear();
            self.error.clear();
            self.next = None;
            self.view = view;
            self.load(0);
        }
        if let Some(value) = self.playing.as_ref().and_then(instance::Job::poll) {
            self.playing = None;
            match value {
                Ok(reply) if reply["playing"] == true => self.play_keys.clear(),
                _ if self.play_keys.is_empty() => {}
                Ok(reply) if reply["reason"] == "input" => self.error = "Tap to play.".into(),
                Ok(reply) if reply["reason"] == "network" => self.error = "Offline.".into(),
                Ok(reply) if reply["reason"] == "source" => self.error = "No stream.".into(),
                Ok(_) => self.error = "Playback failed.".into(),
                Err(_) => self.error = "Link expired.".into(),
            }
        }
        if let Some(value) = self.loading.as_ref().and_then(instance::Job::poll) {
            self.loading = None;
            if let Ok(page) = value
                && let Some(items) = page["items"].as_array()
            {
                self.connected = page["connected"] == true;
                if !self.connected {
                    self.play_keys.clear();
                    self.song_change = None;
                    self.rows.clear();
                } else {
                    if self.settling {
                        self.reconcile_home(items);
                    }
                    let mut known: HashSet<_> = self.rows.iter().map(|t| t.id.clone()).collect();
                    let playlist = parent.is_some_and(|p| p.category == "Playlist");
                    let parent = self.view.as_ref().and_then(|v| v.2.clone());
                    let music = shelf == Shelf::Music && parent.is_none();
                    for item in items {
                        if item["kind"] == "TvChannel"
                            && item["favorite"] == "true"
                            && let Some(key) = item["key"].as_str()
                        {
                            self.favorites.insert(key.to_owned());
                        }
                        if item["kind"] == "Program" {
                            self.schedule.add_program(item);
                        }
                    }
                    self.rows.extend(
                        items
                            .iter()
                            .take(if shelf == Shelf::Sports { 400 } else { 160 })
                            .filter_map(|r| {
                                let mut t = decode(r, &parent)?;
                                if music
                                    && t.category == "Audio"
                                    && t.plan["playedAt"].is_null()
                                    && query.starts_with("music:Recently played|")
                                {
                                    // Older hosts return an already filtered IsPlayed page.
                                    t.plan["playedAt"] = 0.into();
                                }
                                Some(t)
                            })
                            .filter(|t| {
                                if playlist {
                                    t.category == "Audio"
                                } else {
                                    known.insert(t.id.clone())
                                }
                            }),
                    );
                    self.next = page["next"]
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| *n > self.start && *n <= 100_000);
                    if !self.settling && shelf == Shelf::Home && page["refreshing"] == true {
                        self.load_page(0, true);
                    }
                }
            } else if self.play_keys.is_empty() {
                self.error = "Refresh failed.".into();
            }
        }
        if let Some((_, _, _, job)) = &mut self.song_change {
            job.notify_on_completion(cx);
            if let Some(reply) = job.poll()
                && let Some((key, music_id, value, _)) = self.song_change.take()
            {
                self.finish_song_change(&key, &music_id, value, reply);
            }
        }
        for job in [&mut self.loading, &mut self.playing].into_iter().flatten() {
            job.notify_on_completion(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn music_favorite_requires_current_host_confirmation_and_updates_repeated_occurrences() {
        let music_id = "a".repeat(64);
        let song = |music_id: &str| {
            decode(
                &json!({
                    "key":uuid::Uuid::new_v4(), "kind":"Audio", "source":"personalLibrary",
                    "musicId":music_id, "favorite":"false", "appleMusicId":"12345",
                    "playedAt":"2026-04-12T11:20:30Z"
                }),
                &None,
            )
            .unwrap()
        };
        let mut page = Library::default();
        page.connected = true;
        page.rows = vec![song(&music_id), song(&music_id), song(&"b".repeat(64))];
        let key = page.rows[0].id.clone();
        assert_eq!(page.rows[0].plan["appleMusicId"], "12345");
        assert!(page.rows[0].plan["playedAt"].as_i64().is_some());
        page.finish_song_change(&key, &music_id, true, Ok(json!({"favorite":false})));
        assert!(page.rows.iter().all(|r| r.plan["favorite"] == false));
        page.finish_song_change(&key, &music_id, true, Ok(json!({"favorite":true})));
        assert!(
            page.rows[..2]
                .iter()
                .all(|t| crate::progress::is_favorite(t))
        );
        assert!(!crate::progress::is_favorite(&page.rows[2]));
        page.rows[0].plan["musicId"] = "c".repeat(64).into();
        page.finish_song_change(&key, &music_id, false, Ok(json!({"favorite":false})));
        assert!(crate::progress::is_favorite(&page.rows[1]));
        page.connected = false;
        assert!(page.toggle_song_favorite(&page.rows[1].clone()).is_err());
    }

    #[test]
    fn retry_drops_revoked_playback_and_background_refresh_never_replays() {
        let mut page = Library::default();
        page.play_keys.push("unissued".into());
        page.connected = true;
        page.retry_action();
        assert!(page.play_keys.is_empty() && !page.starting());
        page.play_keys.push("unissued".into());
        page.retry();
        assert!(page.play_keys.is_empty() && !page.starting());
    }
    #[test]
    fn hero_thumbnail_and_resume_art_reach_the_native_bridge_for_the_same_movie() {
        let id = uuid::Uuid::new_v4().to_string();
        let movie = decode(&json!({"kind":"Movie","key":id}), &None).unwrap();
        let mut page = Library::default();
        page.rows.push(movie.clone());
        for (key, variant) in [
            (backdrop(&movie).unwrap(), "backdrop"),
            (logo(&movie).unwrap(), "logo"),
            (movie.preview.unwrap(), "thumbnail"),
            (format!("{WIDE}{id}"), "wide"),
        ] {
            assert!(page.allows_preview(&key));
            assert_eq!(
                artwork_request(&key).unwrap(),
                json!({"op":"art","key":id,"variant":variant})
            );
            assert!(!Library::default().allows_preview(&key));
        }
        assert!(artwork_request("bluefin-backdrop:https://example.org").is_none());
        assert!(artwork_request("https://example.org").is_none());
    }
    #[test]
    fn final_home_preserves_visible_identity_and_removes_retired_cards() {
        let record = |title: &str| json!({"kind":"Episode","key":uuid::Uuid::new_v4().to_string(),"title":title});
        let mut first = record("One");
        let last = record("Two");
        let mut page = Library::default();
        page.rows = [&first, &record("Removed"), &last]
            .into_iter()
            .filter_map(|r| decode(r, &None))
            .collect();
        first["title"] = json!("Updated");
        page.reconcile_home(&[record("Late"), last, first]);
        assert_eq!(
            page.rows
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>(),
            ["Updated", "Two"]
        );
    }
    #[test]
    fn native_items_have_opaque_identity_and_no_playback_credentials() {
        let id = uuid::Uuid::new_v4().to_string();
        let mut row = json!({"kind":"Episode","key":id,"title":"Show","subtitle":"S1 E2","token":"ignored","url":"https://example.org/"});
        let t = decode(&row, &None).unwrap();
        assert_eq!((t.action, t.shelf), (Action::Play, Shelf::Series));
        assert!(t.source_url.is_empty() && t.plan.is_null());
        assert_eq!(t.preview.unwrap(), format!("{ART}{id}"));
        row["kind"] = json!("Series");
        assert_eq!(decode(&row, &None).unwrap().action, Action::Browse);
        row["key"] = json!("https://example.org");
        assert!(decode(&row, &None).is_none());
    }
}
