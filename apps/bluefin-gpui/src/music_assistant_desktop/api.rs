//! Only the explicitly entered HTTPS base and the fixed MA HTTP routes below
//! can receive requests. No Bluefin session, media resolver or generic RPC.
use bluefin_contract::music_services::{Track, export_playlist};
use reqwest::{Client, RequestBuilder, header, redirect, retry};
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use url::Url;
use zeroize::Zeroizing;

pub(super) const PAGE: usize = 25;
const LAST: usize = 100_000;
const MAX_PLAYLIST: usize = 200;
const LIST_SIZE: &str = "Choose a playlist with up to 200 entries.";
const CHANGED: &str = "The playlist changed while loading. Refresh and choose it again.";
const MAX_BYTES: usize = 8 * 1024 * 1024;
const INVALID: &str = "Music Assistant sent an unexpected response.";
const UNAVAILABLE: &str = "Check the server address, HTTPS certificate and network connection.";
const UNSUPPORTED: &str = "This Music Assistant version does not support that action.";
const TOO_LARGE: &str = "The response is too large. Try a smaller selection.";
pub(super) const SIGN_IN: &str = "The account or server changed. Connect again to continue.";
const UNCERTAIN: &str = "Playback may have changed. Refresh the queue before trying again.";
pub(super) type Result<T> = std::result::Result<T, &'static str>;

fn endpoint(input: &str) -> Result<Url> {
    const MSG: &str = "Enter an HTTPS address without credentials, query or fragment.";
    let raw = input.trim();
    let tail = raw.strip_prefix("https://").ok_or(MSG)?;
    if raw.len() > 1024
        || !raw.is_ascii()
        || tail.starts_with('/')
        || tail.contains(['@', '%', '\\', '?', '#'])
        || tail
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        || tail.split('/').any(|part| matches!(part, "." | ".."))
    {
        return Err(MSG);
    }
    let base = bluefin_universal::protocol::server(raw).map_err(|_| MSG)?;
    if base.port() == Some(0) {
        return Err(MSG);
    }
    Ok(base)
}

fn http() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(redirect::Policy::none())
        .retry(retry::never())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| UNAVAILABLE)
}

pub(super) fn valid_token(token: &str) -> bool {
    (8..=4096).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
}

async fn read(request: RequestBuilder, token: Option<&str>) -> Result<Value> {
    let request = match token {
        Some(secret) => request.bearer_auth(secret),
        None => request,
    };
    let mut response = request.send().await.map_err(|_| UNAVAILABLE)?;
    match response.status().as_u16() {
        200 => (),
        401 => return Err(SIGN_IN),
        403 => return Err("Music Assistant denied access. Check your profile permissions."),
        404 => return Err(UNSUPPORTED),
        429 => return Err("Music Assistant is busy. Try again later."),
        300..=399 => return Err("Redirect refused. Enter the final HTTPS address directly."),
        _ => return Err("Music Assistant could not complete the request."),
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(TOO_LARGE);
    }
    let mut body = Vec::new();
    while let Some(bytes) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if bytes.len() > MAX_BYTES - body.len() {
            return Err(TOO_LARGE);
        }
        body.extend_from_slice(&bytes);
    }
    let data: Value = serde_json::from_slice(&body).map_err(|_| INVALID)?;
    // Do not display or forward a reflected bearer value, even in a name.
    if data.get("error").is_some()
        || data.get("error_code").is_some()
        || token.is_some_and(|secret| includes_secret(&data, secret))
    {
        return Err(INVALID);
    }
    Ok(data)
}

fn includes_secret(value: &Value, secret: &str) -> bool {
    match value {
        Value::String(s) => s.contains(secret),
        Value::Array(a) => a.iter().any(|v| includes_secret(v, secret)),
        Value::Object(o) => o.values().any(|v| includes_secret(v, secret)),
        _ => false,
    }
}

fn identifier(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|id| {
            (1..=256).contains(&id.len())
                && !id.eq_ignore_ascii_case("all")
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._:".contains(&b))
                && id.bytes().any(|b| b.is_ascii_alphanumeric())
        })
        .ok_or(INVALID)
}

fn label(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| {
        !s.is_empty()
            && s.len() <= 1024
            && !s.contains("://")
            && !s.chars().any(|c| {
                c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
    })
}

#[derive(Clone)]
pub(super) struct Server {
    base: Url,
    client: Client,
    id: String,
    pub name: String,
}

impl Server {
    pub async fn probe(input: String) -> Result<Self> {
        let base = endpoint(&input)?;
        let client = http()?;
        let info = read(client.get(base.join("info").map_err(|_| INVALID)?), None).await?;
        let id = identifier(&info["server_id"])?.to_owned();
        let name = label(&info["name"]).unwrap_or("Music Assistant").to_owned();
        Ok(Self {
            base,
            client,
            id,
            name,
        })
    }

    pub fn address(&self) -> &str {
        self.base.as_str()
    }

    async fn identity(&self, token: &str) -> Result<(String, String)> {
        let info = read(
            self.client
                .get(self.base.join("info").map_err(|_| INVALID)?),
            None,
        )
        .await?;
        if identifier(&info["server_id"])? != self.id {
            return Err(SIGN_IN);
        }
        let me = read(
            self.client
                .get(self.base.join("auth/me").map_err(|_| INVALID)?),
            Some(token),
        )
        .await?;
        if me["enabled"] != true {
            return Err(SIGN_IN);
        }
        let id = identifier(&me["user_id"])?.to_owned();
        let name = label(&me["display_name"])
            .or_else(|| label(&me["username"]))
            .ok_or(INVALID)?;
        Ok((id, name.to_owned()))
    }

    pub async fn connect(self, token: Zeroizing<String>) -> Result<Account> {
        if !valid_token(&token) {
            return Err("Paste the access token from your Music Assistant profile.");
        }
        let (user_id, user) = self.identity(&token).await?;
        let schema = read(
            self.client.get(
                self.base
                    .join("api-docs/commands.json")
                    .map_err(|_| INVALID)?,
            ),
            Some(&token),
        )
        .await?;
        let supported = capabilities(&schema)?;
        Ok(Account {
            server: self,
            token,
            user_id,
            user,
            supported,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Command {
    Players,
    Tracks,
    Search,
    Playlists,
    Entries,
    FullEntries,
    Queue,
    Items,
    Media,
    Previous,
    Pause,
    Resume,
    Next,
    Stop,
    Up,
    Down,
    Jump,
    MoveNext,
    Remove,
    Favorites,
    Like,
    Unlike,
}
use Command::*;

impl Command {
    pub const CONTROLS: [(Self, &'static str); 5] = [
        (Previous, "Previous"),
        (Pause, "Pause"),
        (Resume, "Resume"),
        (Next, "Next"),
        (Stop, "Stop"),
    ];

    fn spec(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Players => ("players/all", &["return_unavailable", "return_disabled"]),
            Tracks => ("music/tracks/library_items", &["limit", "offset"]),
            Search => (
                "music/search",
                &["search_query", "media_types", "limit", "library_only"],
            ),
            Playlists => ("music/playlists/library_items", &["limit", "offset"]),
            FullEntries => (
                "music/playlists/playlist_tracks",
                &["provider_instance_id_or_domain", "item_id"],
            ),
            Entries => (
                "music/playlists/playlist_tracks",
                &[
                    "provider_instance_id_or_domain",
                    "item_id",
                    "limit",
                    "offset",
                ],
            ),
            Queue => ("player_queues/get_active_queue", &["player_id"]),
            Items => ("player_queues/items", &["queue_id", "limit", "offset"]),
            Media => ("player_queues/play_media", &["queue_id", "media", "option"]),
            Previous => ("player_queues/previous", &["queue_id"]),
            Pause => ("player_queues/pause", &["queue_id"]),
            Resume => ("player_queues/play", &["queue_id"]),
            Next => ("player_queues/next", &["queue_id"]),
            Stop => ("player_queues/stop", &["queue_id"]),
            Up => ("players/cmd/volume_up", &["player_id"]),
            Down => ("players/cmd/volume_down", &["player_id"]),
            Jump => ("player_queues/play_index", &["queue_id", "index"]),
            MoveNext => (
                "player_queues/move_item",
                &["queue_id", "queue_item_id", "pos_shift"],
            ),
            Remove => (
                "player_queues/delete_item",
                &["queue_id", "item_id_or_index"],
            ),
            Favorites => (
                "music/tracks/library_items",
                &["limit", "offset", "favorite"],
            ),
            Like => ("music/favorites/add_item", &["item"]),
            Unlike => (
                "music/favorites/remove_item",
                &["media_type", "library_item_id"],
            ),
        }
    }
}

fn capabilities(schema: &Value) -> Result<HashSet<Command>> {
    let rows = schema
        .as_array()
        .filter(|rows| rows.len() <= 2048)
        .ok_or(INVALID)?;
    let mut supported = HashSet::new();
    for op in [
        Players,
        Tracks,
        Search,
        Playlists,
        Entries,
        FullEntries,
        Queue,
        Items,
        Media,
        Up,
        Down,
        Jump,
        MoveNext,
        Remove,
        Favorites,
        Like,
        Unlike,
    ]
    .into_iter()
    .chain(Command::CONTROLS.map(|(op, _)| op))
    {
        let (name, args) = op.spec();
        let mut found = rows.iter().filter(|row| row["command"] == name);
        let Some(params) = found.next().and_then(|row| row["parameters"].as_array()) else {
            continue;
        };
        if found.next().is_some() || params.len() > 64 {
            continue;
        }
        let mut seen = HashSet::new();
        if params.iter().all(|p| {
            let Some(key) = p["name"].as_str() else {
                return false;
            };
            // MA 2.10.8 describes Python **kwargs as a required Any argument.
            // It is not a wire parameter. Never transmit kwargs or user.
            let variadic = matches!(op, Tracks | Favorites | Playlists)
                && key == "kwargs"
                && p["type"] == "Any";
            seen.insert(key)
                && (p["required"] == false
                    || (p["required"] == true && (args.contains(&key) || variadic)))
        }) && args.iter().all(|arg| seen.contains(arg))
            && (op != FullEntries || (!seen.contains("offset") && !seen.contains("limit")))
        {
            supported.insert(op);
        }
    }
    if !supported.contains(&Players) || !supported.contains(&Tracks) {
        return Err(UNSUPPORTED);
    }
    Ok(supported)
}

pub(super) struct Account {
    pub server: Server,
    token: Zeroizing<String>,
    user_id: String,
    pub user: String,
    supported: HashSet<Command>,
}

#[derive(Clone)]
pub(super) struct Player {
    pub volume: Option<u64>,
    id: String,
    pub name: String,
}
#[derive(Clone)]
pub(super) struct Entry {
    id: String,
    pub title: String,
    pub current: bool,
}
impl Entry {
    // The queue methods accept either an index or an ID. Refuse IDs
    // that the server could interpret as a numeric position.
    pub fn editable(&self) -> bool {
        !self.current
            && self.id.parse::<i64>().is_err()
            && !self.id.bytes().all(|b| b.is_ascii_digit())
    }
}
pub(super) struct Now {
    pub volume: Option<u64>,
    pub current: String,
    pub state: &'static str,
    pub items: Vec<Entry>,
    pub active: bool,
}

#[derive(Clone)]
pub(super) struct Song {
    id: u64,
    pub name: String,
    pub artist: String,
    pub available: bool,
    pub favorite: bool,
}

#[derive(Clone)]
pub(super) struct Playlist {
    id: u64,
    pub name: String,
}

pub(super) struct Page<T> {
    pub rows: Vec<T>,
    pub offset: usize,
    pub more: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Mode {
    Play,
    Next,
    Add,
}
impl Mode {
    fn option(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Next => "next",
            Self::Add => "add",
        }
    }
}

pub(super) enum Change {
    Track(Song, Mode),
    Item(Entry, Command),
    Control(Command),
}

impl Account {
    pub fn supports(&self, op: Command) -> bool {
        self.supported.contains(&op)
    }

    pub fn contains_token(&self, text: &str) -> bool {
        text.contains(self.token.as_str())
    }

    async fn verify(&self) -> Result<()> {
        if self.server.identity(&self.token).await?.0 != self.user_id {
            return Err(SIGN_IN);
        }
        Ok(())
    }

    async fn command(&self, op: Command, args: Value) -> Result<Value> {
        let (name, keys) = op.spec();
        if !self.supports(op)
            || !args.as_object().is_some_and(|obj| {
                obj.len() == keys.len() && keys.iter().all(|k| obj.contains_key(*k))
            })
        {
            return Err(UNSUPPORTED);
        }
        let body = json!({"message_id":"bluefin","command":name,"args":args});
        let request = self
            .server
            .client
            .post(self.server.base.join("api").map_err(|_| INVALID)?)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.to_string());
        read(request, Some(&self.token)).await
    }

    pub async fn players(&self) -> Result<Vec<Player>> {
        let rows = self
            .command(
                Players,
                json!({"return_unavailable":false,"return_disabled":false}),
            )
            .await?;
        parse_players(&rows)
    }

    pub async fn songs(&self, offset: usize, query: &str, favorites: bool) -> Result<Page<Song>> {
        if offset > LAST || query.len() > 512 || query.contains("://") || self.contains_token(query)
        {
            return Err("Search by title or artist, up to 512 bytes.");
        }
        let results = if favorites {
            self.command(
                Favorites,
                json!({"limit":PAGE,"offset":offset,"favorite":true}),
            )
            .await?
        } else if query.is_empty() {
            self.command(Tracks, json!({"limit":PAGE,"offset":offset}))
                .await?
        } else {
            let mut response = self
                .command(
                    Search,
                    json!({
                        "search_query": query,
                        "media_types": ["track"],
                        "limit": PAGE,
                        "library_only": true
                    }),
                )
                .await?;
            response.get_mut("tracks").ok_or(INVALID)?.take()
        };
        let rows = results.as_array().ok_or(INVALID)?;
        Ok(Page {
            offset,
            more: query.is_empty() && rows.len() >= PAGE && offset < LAST,
            rows: rows.iter().take(PAGE).map(song).collect::<Result<_>>()?,
        })
    }

    pub async fn favorite(&self, song: &Song) -> Result<()> {
        self.verify().await?;
        let (op, args) = if song.favorite {
            (
                Unlike,
                json!({"media_type":"track","library_item_id":song.id.to_string()}),
            )
        } else {
            (Like, json!({"item":format!("library://track/{}", song.id)}))
        };
        match self.command(op, args).await {
            Ok(Value::Null) => Ok(()),
            Err(SIGN_IN) => Err(SIGN_IN),
            _ => Err("Could not confirm the favorite. Refresh your library before retrying."),
        }
    }

    pub fn can_import(&self) -> bool {
        self.supports(Playlists) && (self.supports(Entries) || self.supports(FullEntries))
    }

    pub async fn playlists(&self, offset: usize) -> Result<Page<Playlist>> {
        if offset > LAST || !self.can_import() {
            return Err(UNSUPPORTED);
        }
        let response = self
            .command(Playlists, json!({"limit":PAGE,"offset":offset}))
            .await?;
        let rows = response.as_array().ok_or(INVALID)?;
        Ok(Page {
            offset,
            more: rows.len() >= PAGE && offset < LAST,
            rows: rows
                .iter()
                .take(PAGE)
                .map(|v| {
                    Ok(Playlist {
                        id: library_id(v, "playlist")?,
                        name: label(&v["name"]).ok_or(INVALID)?.to_owned(),
                    })
                })
                .collect::<Result<_>>()?,
        })
    }

    // Retain metadata only. A short page is not an end marker. The extra
    // probe also catches an ignored offset at the 200-entry boundary.
    async fn snapshot(&self, id: u64, page_size: usize) -> Result<Vec<Option<Track>>> {
        let paged = self.supports(Entries);
        let mut entries = Vec::new();
        loop {
            let offset = entries.len();
            let limit = page_size.min(MAX_PLAYLIST + 1 - offset);
            let mut args =
                json!({"item_id":id.to_string(),"provider_instance_id_or_domain":"library"});
            let op = if paged {
                args["offset"] = json!(offset);
                args["limit"] = json!(limit);
                Entries
            } else {
                FullEntries
            };
            let response = self.command(op, args).await?;
            let rows = response.as_array().ok_or(INVALID)?;
            if rows.len() > MAX_PLAYLIST - offset {
                return Err(LIST_SIZE);
            }
            if paged && rows.len() > limit {
                return Err(INVALID);
            }
            for row in rows {
                // Some providers omit positions. When present, a one-based
                // position catches pages repeated at a different offset.
                if paged
                    && row["position"]
                        .as_u64()
                        .is_some_and(|n| n > 0 && n != entries.len() as u64 + 1)
                {
                    return Err(CHANGED);
                }
                entries.push(metadata(row));
            }
            if !paged || rows.is_empty() {
                return Ok(entries);
            }
        }
    }

    pub async fn import(&self, list: Playlist) -> Result<String> {
        if !self.can_import() {
            return Err(UNSUPPORTED);
        }
        self.verify().await?;
        // A 2.10.8 HTTP reply is one complete list. For paged versions,
        // check an independent traversal with different page boundaries.
        // Comparing occurrences in order allows legitimate repeated songs.
        tokio::time::timeout(Duration::from_secs(60), async {
            let entries = self.snapshot(list.id, 50).await?;
            if self.supports(Entries) && entries != self.snapshot(list.id, 25).await? {
                return Err(CHANGED);
            }
            project(&list.name, entries)
        })
        .await
        .map_err(|_| "The playlist took too long to load. Try again.")?
    }

    async fn active(&self, player: &Player) -> Result<Value> {
        let value = self.command(Queue, json!({"player_id":player.id})).await?;
        if !value.is_null() && identifier(&value["queue_id"])? != player.id {
            return Err("This player follows another queue. Select its group or leader.");
        }
        Ok(value)
    }

    async fn current_player(&self, player: &Player) -> Result<Player> {
        self.players()
            .await?
            .into_iter()
            .find(|p| p.id == player.id && p.name == player.name)
            .ok_or("That player changed. Choose an available player again.")
    }

    pub async fn now(&self, player: &Player) -> Result<Now> {
        let volume = self.current_player(player).await?.volume;
        let state = self.active(player).await?;
        if state.is_null() {
            return Ok(Now {
                volume,
                current: "No active queue".into(),
                state: "Idle",
                items: vec![],
                active: false,
            });
        }
        let items = self
            .command(Items, json!({"queue_id":player.id,"limit":50,"offset":0}))
            .await?;
        queue(&state, &items, volume)
    }

    pub async fn change(&self, player: &Player, change: Change) -> Result<Now> {
        let (op, args) = match &change {
            Change::Track(song, mode) if song.available => (
                Media,
                json!({
                    "queue_id":player.id, "media":format!("library://track/{}",song.id), "option":mode.option()
                }),
            ),
            Change::Item(entry, op) if entry.editable() => {
                let args = match op {
                    Jump => json!({"queue_id":player.id,"index":entry.id}),
                    MoveNext => {
                        json!({"queue_id":player.id,"queue_item_id":entry.id,"pos_shift":0})
                    }
                    Remove => json!({"queue_id":player.id,"item_id_or_index":entry.id}),
                    _ => return Err(UNSUPPORTED),
                };
                (*op, args)
            }
            Change::Control(op @ (Up | Down)) => (*op, json!({"player_id":player.id})),
            Change::Control(op) if Command::CONTROLS.iter().any(|(c, _)| c == op) => {
                (*op, json!({"queue_id":player.id}))
            }
            _ => return Err(UNSUPPORTED),
        };
        if !self.supports(op) || !self.supports(Items) {
            return Err(UNSUPPORTED);
        }
        self.verify().await?;
        if let Change::Item(entry, _) = change {
            if !self
                .now(player)
                .await?
                .items
                .iter()
                .any(|row| row.editable() && row.id == entry.id && row.title == entry.title)
            {
                return Err("The queue changed. Refresh it before selecting another item.");
            }
        } else {
            self.current_player(player).await?;
            if self.active(player).await?.is_null() && !matches!(op, Media | Up | Down) {
                return Err("No active queue. Choose a song to start playback.");
            }
        }
        // No retry on an ambiguous acknowledgement, including a failed queue refresh.
        match self.command(op, args).await {
            Ok(Value::Null) => self
                .now(player)
                .await
                .map_err(|error| if error == SIGN_IN { SIGN_IN } else { UNCERTAIN }),
            Err(SIGN_IN) => Err(SIGN_IN),
            _ => Err(UNCERTAIN),
        }
    }
}

fn parse_players(data: &Value) -> Result<Vec<Player>> {
    let rows = data
        .as_array()
        .filter(|rows| rows.len() <= 200)
        .ok_or(INVALID)?;
    let mut seen = HashSet::new();
    let mut players = Vec::new();
    for row in rows {
        if row["available"] != true
            || row.get("enabled").is_some_and(|v| v != true)
            || row.get("hide_in_ui").is_some_and(|v| v != false)
            || row.get("private").is_some_and(|v| v != false)
        {
            continue;
        }
        let id = identifier(&row["player_id"])?;
        if !seen.insert(id) {
            return Err(INVALID);
        }
        let mut name = label(&row["name"]).unwrap_or("Unnamed player").to_owned();
        if row["group_members"].as_array().is_some_and(|m| m.len() > 1)
            || row["active_group"].is_string()
            || row["synced_to"].is_string()
        {
            name.push_str(" · Grouped");
        }
        players.push(Player {
            id: id.to_owned(),
            name,
            volume: row["volume_level"].as_u64().filter(|n| *n <= 100),
        });
    }
    Ok(players)
}

// A library identifier is numeric. Never relay a provider URI, even one
// embedded in a library-looking prefix, back to play_media.
fn library_id(value: &Value, kind: &str) -> Result<u64> {
    if value["media_type"] != kind || value.get("provider").is_some_and(|v| v != "library") {
        return Err(INVALID);
    }
    let prefix = format!("library://{kind}/");
    let raw = match &value["uri"] {
        Value::String(uri) => uri.strip_prefix(&prefix),
        Value::Null if value["provider"] == "library" => value["item_id"].as_str(),
        _ => None,
    }
    .ok_or(INVALID)?;
    let id = raw.parse::<u64>().map_err(|_| INVALID)?;
    if id == 0 || raw != id.to_string() || value.get("item_id").is_some_and(|v| v != raw) {
        return Err(INVALID);
    }
    Ok(id)
}

fn artists(item: &Value) -> Option<Vec<String>> {
    let names = item["artists"].as_array()?;
    if names.is_empty() || names.len() > 16 {
        return None;
    }
    names
        .iter()
        .map(|artist| label(&artist["name"]).map(str::to_owned))
        .collect()
}

fn song(value: &Value) -> Result<Song> {
    Ok(Song {
        id: library_id(value, "track")?,
        name: label(&value["name"]).ok_or(INVALID)?.to_owned(),
        artist: artists(value).unwrap_or_default().join(", "),
        available: value["available"] != false,
        favorite: value["favorite"] == true,
    })
}

fn queue(state: &Value, items: &Value, volume: Option<u64>) -> Result<Now> {
    let current = &state["current_item"];
    let current_id = if current.is_null() {
        None
    } else {
        Some(identifier(&current["queue_item_id"])?)
    };
    let title = |row: &Value| {
        label(&row["name"])
            .or_else(|| label(&row["media_item"]["name"]))
            .unwrap_or("Queue item")
            .to_owned()
    };
    let mut seen = HashSet::new();
    let items = items
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .take(50)
        .map(|row| {
            let id = identifier(&row["queue_item_id"])?;
            if !seen.insert(id)
                || row
                    .get("queue_id")
                    .is_some_and(|queue| queue != &state["queue_id"])
            {
                return Err(INVALID);
            }
            Ok(Entry {
                title: title(row),
                current: Some(id) == current_id,
                id: id.to_owned(),
            })
        })
        .collect::<Result<_>>()?;
    Ok(Now {
        volume,
        current: if current_id.is_some() {
            title(current)
        } else {
            "No current track".into()
        },
        state: match state["state"].as_str() {
            Some("playing") => "Playing",
            Some("paused") => "Paused",
            Some("buffering") => "Buffering",
            Some("idle") => "Idle",
            _ => "Queue",
        },
        items,
        active: true,
    })
}

fn metadata(row: &Value) -> Option<Track> {
    if row["media_type"] != "track" || row["available"] == false {
        return None;
    }
    let duration_ms = row["duration"]
        .as_f64()
        .filter(|seconds| *seconds > 0.)
        .map(|seconds| (seconds * 1000.).round() as u64);
    let mut codes = row["external_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry[0] == "isrc")
        .filter_map(|entry| entry[1].as_str());
    let isrc = codes
        .next()
        .filter(|first| codes.all(|code| code == *first))
        .map(str::to_owned);
    Some(Track {
        id: String::new(), // export_playlist assigns an occurrence ID.
        title: label(&row["name"])?.to_owned(),
        artists: artists(row)?,
        album: label(&row["album"]["name"]).map(str::to_owned),
        version: label(&row["version"]).map(str::to_owned),
        duration_ms,
        explicit: row["metadata"]["explicit"].as_bool(),
        isrc,
        playable: None,
    })
}

fn project(name: &str, rows: Vec<Option<Track>>) -> Result<String> {
    if rows.len() > MAX_PLAYLIST {
        return Err(LIST_SIZE);
    }
    if name.chars().count() > 200 || name.len() > 256 {
        return Err("Choose a playlist with a shorter name.");
    }
    let result = export_playlist(name, rows)?;
    if result.tracks.is_empty() {
        return Err("This playlist has no songs with both title and artist.");
    }
    let raw = serde_json::to_string(&result).map_err(|_| INVALID)?;
    if raw.len() > 1_000_000 {
        return Err(TOO_LARGE);
    }
    Ok(raw)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
