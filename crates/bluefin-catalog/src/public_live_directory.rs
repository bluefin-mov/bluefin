//! Browsing and exact identity resolution for a public upstream channel directory.
//! The directory's open data license is not a license to redistribute broadcasts.
use crate::{
    external_sources::{clean, digest, public_url},
    free_libraries::Result,
};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec::Vec,
};
use serde::Serialize;
use serde_json::{Value, json};

/// The upstream directory whose public API this adapter understands.
pub const PROVIDER_ID: &str = "iptv-org";
/// Public documentation and channel discovery.
pub const SOURCE_URL: &str = "https://iptv-org.github.io/";
/// Upstream removal policy and broadcast-rights notice.
pub const RIGHTS_URL: &str = "https://github.com/iptv-org/iptv#legal";
/// Maximum number of channel records returned in one native/network response.
pub const PAGE_SIZE: usize = 40;
const MAX_ROWS: usize = 50_000;
const PREFIX: &str = "public-live-iptv-";
const NOTICE: &str = "Public stream links supplied by IPTV.org. Broadcast rights remain with each broadcaster. Regional restrictions, schedules and availability apply; this is not a public-domain media license.";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
/// A public channel/feed selected from the current upstream metadata and blocklist.
pub struct DirectoryChannel {
    /// Stable opaque identifier; callers cannot submit their own playback URL.
    pub id: String,
    /// Broadcaster or feed name.
    pub name: String,
    /// Upstream country, categories and availability notes.
    pub description: String,
    #[serde(skip)]
    guide_key: String,
    /// Station logo published by the directory, when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artwork_url: Option<String>,
    /// Public HTTPS HLS address currently published by the directory.
    pub stream_url: String,
    /// Other currently listed public HLS addresses for this exact station and feed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alternate_urls: Vec<String>,
    // Keep per-rendition consent private to the catalog. Only a filtered
    // copy of a record can leave respond(), including for exact plans.
    #[serde(skip)]
    variants: Vec<(u8, String)>,
    /// Broadcaster's public website, or the directory if none is supplied.
    pub source_url: String,
    /// Rights/removal information, not a blanket license for the broadcast.
    pub license_url: String,
    /// Visible source and rights attribution.
    pub credit: String,
    /// Country of the broadcaster, not an assertion of viewing permission there.
    pub country: String,
    /// Upstream category identifiers.
    pub categories: Vec<String>,
}

/// Validated explicit public request, independent of a media-server account.
pub struct Request {
    pub(crate) channel_id: Option<String>,
    country: Option<String>,
    preferred: Option<String>,
    checks: u8,
    query: String,
    offset: usize,
    cursor_scope: Option<String>,
}

fn optional_text(input: &Value, key: &str, limit: usize) -> Result<Option<String>> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value))
            if value.len() <= limit && !value.chars().any(char::is_control) =>
        {
            Ok(Some(value.trim().to_string()))
        }
        _ => Err("Invalid public channel directory request"),
    }
}

/// Whether a channel ID belongs to this directory, with exact bounded syntax.
pub fn valid_id(id: &str) -> bool {
    id.strip_prefix(PREFIX).is_some_and(|suffix| {
        suffix.len() == 24
            && suffix
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

impl Request {
    /// Validate switches and the operation before accessing either cache or network.
    pub fn parse(input: &Value) -> Result<Self> {
        let fields = input
            .as_object()
            .ok_or("Invalid public channel directory request")?;
        if fields.keys().any(|key| {
            !matches!(
                key.as_str(),
                "operation"
                    | "providerId"
                    | "enabled"
                    | "freeTVEnabled"
                    | "country"
                    | "preferredCountry"
                    | "extraChecks"
                    | "query"
                    | "cursor"
                    | "channelId"
                    | "clientPlatform"
                    | "relayAllowlist"
            )
        }) {
            return Err(
                "Public channels do not accept accounts, credentials or caller stream URLs",
            );
        }
        if fields
            .get("relayAllowlist")
            .is_some_and(|value| value.as_array().is_none_or(|list| !list.is_empty()))
        {
            return Err("Public channels do not accept relay configuration");
        }
        let operation = input["operation"]
            .as_str()
            .ok_or("Choose a public channel operation")?;
        if !matches!(
            operation,
            "publicLiveDirectoryBrowse" | "publicLiveDirectoryPlan"
        ) || input["providerId"] != PROVIDER_ID
        {
            return Err("Choose a supported public channel directory");
        }
        if input["enabled"] != true || input["freeTVEnabled"] != true {
            return Err("This public channel directory is turned off");
        }
        let country = match optional_text(input, "country", 16)?.as_deref() {
            None | Some("" | "unselected") => None,
            Some(value) => Some(
                crate::CountryCode::parse(value)
                    .map_err(|_| "Choose a valid broadcaster country")?
                    .as_str()
                    .to_string(),
            ),
        };
        let preferred = optional_text(input, "preferredCountry", 2)?
            .map(|s| {
                crate::CountryCode::parse(&s)
                    .map(|v| v.as_str().to_string())
                    .map_err(|_| "Invalid suggested region")
            })
            .transpose()?;
        let query = optional_text(input, "query", 256)?
            .unwrap_or_default()
            .to_lowercase();
        let cursor = optional_text(input, "cursor", 96)?.filter(|s| !s.is_empty());
        let channel_id = optional_text(input, "channelId", 64)?;
        if operation == "publicLiveDirectoryPlan" {
            if !channel_id.as_deref().is_some_and(valid_id)
                || fields.contains_key("preferredCountry")
                || fields.contains_key("query")
                || fields.contains_key("cursor")
            {
                return Err("Choose an exact public channel identity");
            }
        } else if channel_id.is_some() {
            return Err("Channel browsing does not accept a playback identity");
        }
        let (offset, cursor_scope) = match cursor {
            None => (0, None),
            Some(cursor) => {
                let mut parts = cursor.split(':');
                if parts.next() != Some("iptv") {
                    return Err("Invalid public channel page");
                }
                let offset = parts
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|n| *n > 0 && *n <= MAX_ROWS && *n % PAGE_SIZE == 0)
                    .ok_or("Invalid public channel page")?;
                let scope = parts
                    .next()
                    .filter(|s| {
                        s.len() == 16
                            && s.bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    })
                    .ok_or("Invalid public channel page")?;
                if parts.next().is_some() {
                    return Err("Invalid public channel page");
                }
                (offset, Some(scope.to_string()))
            }
        };
        let checks = match input.get("extraChecks") {
            None => 0,
            Some(value) => value
                .as_u64()
                .filter(|n| *n <= 7)
                .ok_or("Unknown public broadcast options")? as u8,
        };
        Ok(Self {
            checks,
            channel_id,
            country,
            preferred,
            query,
            offset,
            cursor_scope,
        })
    }
}

/// Normalized, bounded upstream snapshot shared by browse and plan.
pub struct Catalog {
    channels: Vec<DirectoryChannel>,
    revision: String,
}

fn rows(value: &Value) -> Result<&[Value]> {
    value
        .as_array()
        .filter(|rows| rows.len() <= MAX_ROWS)
        .map(Vec::as_slice)
        .ok_or("The public channel directory returned an invalid catalog")
}
fn text<'a>(value: &'a Value, key: &str, limit: usize) -> Option<&'a str> {
    value
        .get(key)?
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= limit && !s.chars().any(char::is_control))
}
fn credential_query(url: &url::Url) -> bool {
    url.query_pairs().any(|(key, _)| {
        matches!(
            key.to_ascii_lowercase().as_str(),
            "token"
                | "access_token"
                | "auth"
                | "authorization"
                | "api_key"
                | "apikey"
                | "password"
                | "passwd"
                | "secret"
                | "key"
                | "hdnea"
                | "hdnts"
                | "signature"
                | "sig"
        )
    })
}
fn public_stream(raw: &str) -> Option<String> {
    let url = public_url(raw).ok()?;
    // This adapter does not manufacture signed URLs, headers, user identities or
    // player contexts. Preserve the upstream HLS URL including ordinary parameters.
    if credential_query(&url) || !url.path().to_ascii_lowercase().ends_with(".m3u8") {
        return None;
    }
    Some(url.to_string())
}
fn requires_header(value: &Value, field: &str) -> bool {
    !matches!(value.get(field), None | Some(Value::Null))
        && value[field].as_str().is_none_or(|s| !s.trim().is_empty())
}
fn quality(value: &Value) -> u32 {
    value["quality"]
        .as_str()
        .unwrap_or("")
        .trim_end_matches(['p', 'i'])
        .parse()
        .unwrap_or(0)
}
fn strings(value: &Value, key: &str, limit: usize) -> Vec<String> {
    value[key]
        .as_array()
        .map(|values| {
            values
                .iter()
                .take(16)
                .filter_map(Value::as_str)
                .map(|s| clean(s, limit))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

// Two US feeds currently ship without a station key. Bind only exact
// provider records while listed. Never guess a schedule from a title.
fn reviewed_feed(stream: &Value) -> Option<&'static str> {
    if !stream["channel"].is_null() || !stream["feed"].is_null() {
        return None;
    }
    let url = public_url(stream["url"].as_str()?).ok()?;
    if url.path() != "/playlist.m3u8" || url.query().is_some() {
        return None;
    }
    match (stream["title"].as_str()?, url.host_str()?) {
        ("Sesame Street", "amg00722-amg00722c6-amgplt0022.playout.now3.amagi.tv") => {
            Some("SesameStreet.us")
        }
        ("WBTV: MythBusters", "amg00136-wbd-amg00136c44-vizio-us-9172.playouts.now.amagi.tv") => {
            Some("Mythbusters.us")
        }
        _ => None,
    }
}

const FEATURED: &str = include_str!("public_live_featured.txt");

/// Join the provider's channel metadata, stream list and mandatory removal list.
/// Entries requiring credentials or a forged player context are never playable.
pub fn from_upstream(channels: &Value, streams: &Value, blocklist: &Value) -> Result<Catalog> {
    from_upstream_with_metadata(channels, streams, blocklist, &Value::Null, &Value::Null)
}

/// Join optional directory artwork by channel and feed. Missing artwork does not hide the station.
pub fn from_upstream_with_metadata(
    channels: &Value,
    streams: &Value,
    blocklist: &Value,
    logos: &Value,
    countries: &Value,
) -> Result<Catalog> {
    let country_names: BTreeMap<_, _> = rows(countries)
        .unwrap_or(&[])
        .iter()
        .filter_map(|row| Some((text(row, "code", 2)?, text(row, "name", 128)?)))
        .collect();
    let mut artwork = BTreeMap::new();
    if let Ok(entries) = rows(logos) {
        for row in entries {
            if row["in_use"] != true
                || !matches!(
                    row["format"].as_str(),
                    Some("PNG" | "JPEG" | "JPG" | "WebP")
                )
            {
                continue;
            }
            let Some(id) = text(row, "channel", 256) else {
                continue;
            };
            let feed = text(row, "feed", 256).unwrap_or("");
            let Some(url) = text(row, "url", 3072)
                .and_then(|s| public_url(s).ok())
                .filter(|u| !credential_query(u))
            else {
                continue;
            };
            artwork.entry((id, feed)).or_insert_with(|| url.to_string());
        }
    }
    let mut blocked = BTreeSet::new();
    for row in rows(blocklist)? {
        blocked
            .insert(text(row, "channel", 256).ok_or("The upstream channel blocklist is invalid")?);
    }
    let mut metadata = BTreeMap::new();
    let sesame = json!({"id":"SesameStreet.us","name":"Sesame Street","country":"US",
        "is_nsfw":false,"categories":["kids"],"website":"https://www.sesamestreet.org/"});
    let supplement = !blocked.contains("SesameStreet.us")
        && !rows(channels)?.iter().any(|c| c["id"] == "SesameStreet.us");
    for row in rows(channels)? {
        let Some(id) = text(row, "id", 256) else {
            continue;
        };
        if blocked.contains(id)
            || row["is_nsfw"] != false
            || row.get("closed").is_some_and(|v| !v.is_null())
            || row.get("replaced_by").is_some_and(|v| !v.is_null())
        {
            continue;
        }
        if text(row, "name", 512).is_some()
            && text(row, "country", 2)
                .is_some_and(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase()))
        {
            metadata.insert(id, row);
        }
    }
    type Rank = (core::cmp::Reverse<u32>, u32, bool);
    let mut selected: BTreeMap<String, (Rank, DirectoryChannel)> = BTreeMap::new();
    let mut renditions: BTreeMap<String, Vec<(Rank, u8, String)>> = BTreeMap::new();
    for stream in rows(streams)? {
        // Only relax discovery. Never send a fabricated referring site,
        // imitate another player, use clear text, or bypass a removal.
        let mut needed = if requires_header(stream, "referrer") {
            2u8
        } else {
            0
        };
        if requires_header(stream, "user_agent") {
            needed |= 4;
        }
        let reviewed = reviewed_feed(stream);
        let Some(channel_id) = text(stream, "channel", 256).or(reviewed) else {
            continue;
        };
        let Some(row) = metadata
            .get(channel_id)
            .copied()
            .or_else(|| (supplement && reviewed == Some("SesameStreet.us")).then_some(&sesame))
        else {
            continue;
        };
        let Some(raw) = text(stream, "url", 3072) else {
            continue;
        };
        let secure;
        let raw = if let Some(path) = raw.strip_prefix("http://") {
            needed |= 1;
            secure = format!("https://{path}");
            secure.as_str()
        } else {
            raw
        };
        let Some(stream_url) = public_stream(raw) else {
            continue;
        };
        let feed = match stream.get("feed") {
            _ if reviewed.is_some() => "US",
            None | Some(Value::Null) => "",
            Some(Value::String(s)) if s.len() <= 256 && !s.chars().any(char::is_control) => s,
            _ => continue,
        };
        let id = digest(PREFIX, &format!("{channel_id}\n{feed}"), 12);
        // Prefer the working US rendition when the provider lists multiple
        // equal-resolution copies. The host never admits a missing stream.
        let preferred = matches!(
            (
                channel_id,
                feed,
                url::Url::parse(&stream_url)
                    .ok()
                    .as_ref()
                    .and_then(url::Url::host_str)
            ),
            (
                "WorldPokerTour.us",
                "US",
                Some("pb-41uwb26l8gvwx.akamaized.net")
            ) | (
                "TheDesignNetwork.us",
                "SD",
                Some("amg00441-amg00441c1-rakuten-us-6050.playouts.now.amagi.tv")
            )
        );
        let rank = (
            core::cmp::Reverse(needed.count_ones()),
            quality(stream),
            preferred,
        );
        renditions
            .entry(id.clone())
            .or_default()
            .push((rank, needed, stream_url.clone()));
        if selected
            .get(&id)
            .is_some_and(|(previous, _)| *previous >= rank)
        {
            continue;
        }
        let name = clean(
            text(stream, "title", 512)
                .unwrap_or_else(|| row["name"].as_str().unwrap_or("Public channel")),
            200,
        );
        let country = row["country"].as_str().unwrap_or("").to_string();
        let categories = strings(row, "categories", 64);
        let labels = strings(stream, "labels", 80);
        let country_name = country_names
            .get(country.as_str())
            .copied()
            .unwrap_or(&country);
        let station_name = clean(row["name"].as_str().unwrap_or(&name), 160);
        let mut description = if categories.is_empty() {
            format!("{station_name} broadcasts from {country_name}.")
        } else {
            format!(
                "{station_name} carries {} programming from {country_name}.",
                categories.join(", ")
            )
        };
        if let Some(network) = text(row, "network", 256)
            .map(|s| clean(s, 128))
            .filter(|s| !s.is_empty() && s != &station_name)
        {
            description.push_str(&format!(" Network: {network}."));
        }
        if !labels.is_empty() {
            description.push_str(&format!(" {}.", labels.join(", ")));
        }
        let artwork_url = artwork
            .get(&(channel_id, feed))
            .or_else(|| artwork.get(&(channel_id, "")))
            .cloned();
        let source_url = text(row, "website", 3072)
            .and_then(|s| public_url(s).ok())
            .filter(|u| !credential_query(u))
            .map(|u| u.to_string())
            .unwrap_or_else(|| SOURCE_URL.into());
        selected.insert(id.clone(), (rank, DirectoryChannel {
            id, name, description, artwork_url, alternate_urls:Vec::new(), variants:Vec::new(), guide_key: if feed.is_empty() {channel_id.to_string()} else {format!("{channel_id}@{feed}")}, stream_url, source_url, license_url: RIGHTS_URL.into(),
            credit: "Directory: IPTV.org. Broadcast rights remain with the broadcaster; public availability is not a public-domain license.".into(),
            country, categories,
        }));
    }
    let mut channels: Vec<_> = selected
        .into_values()
        .map(|(_, mut channel)| {
            if let Some(mut urls) = renditions.remove(&channel.id) {
                urls.sort_by_key(|(rank, _, _)| core::cmp::Reverse(*rank));
                let mut seen = BTreeSet::new();
                for (_, needed, url) in urls {
                    if seen.insert((needed, url.clone())) {
                        channel.variants.push((needed, url));
                    }
                }
            }
            channel
        })
        .collect();
    // Rank only surviving records. Closed, removed and blocked feeds cannot
    // be reintroduced by their position in the default guide.
    let priority: BTreeMap<_, _> = FEATURED
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .enumerate()
        .map(|(rank, key)| (key, rank))
        .collect();
    channels.sort_by_cached_key(|channel| {
        (
            priority
                .get(channel.guide_key.as_str())
                .copied()
                .unwrap_or(usize::MAX),
            channel.name.to_lowercase(),
            channel.id.clone(),
        )
    });
    let mut scope = String::new();
    for channel in &channels {
        scope.push_str(&channel.id);
        scope.push('\n');
        scope.push_str(&channel.stream_url);
        scope.push('\n');
        for (flags, url) in &channel.variants {
            scope.push(char::from(b'0' + flags));
            scope.push_str(url);
            scope.push('\n');
        }
        scope.push_str(&channel.name);
        scope.push('\n');
        scope.push_str(&channel.country);
        scope.push('\n');
        scope.push_str(
            &serde_json::to_string(&channel.categories)
                .map_err(|_| "The public channel categories could not be encoded")?,
        );
        scope.push('\n');
    }
    let revision = digest("", &scope, 12);
    Ok(Catalog { channels, revision })
}

impl DirectoryChannel {
    fn available(&self, allowed: u8) -> bool {
        self.variants.iter().any(|(need, _)| need & !allowed == 0)
    }
    fn allowed_value(&self, allowed: u8) -> Result<Value> {
        let mut urls = self
            .variants
            .iter()
            .filter(|(need, _)| need & !allowed == 0)
            .map(|(_, s)| s);
        let first = urls
            .next()
            .ok_or("This broadcast requires additional options")?;
        let mut value =
            serde_json::to_value(self).map_err(|_| "The public channel could not be encoded")?;
        value["streamUrl"] = json!(first);
        let mut others = Vec::new();
        for url in urls {
            if url != first && !others.contains(&url) {
                others.push(url);
                if others.len() == 3 {
                    break;
                }
            }
        }
        if !others.is_empty() {
            value["alternateUrls"] = json!(others);
        }
        Ok(value)
    }
}

impl Catalog {
    #[cfg(feature = "guide")]
    pub(crate) fn guide_key(&self, id: &str) -> Option<&str> {
        self.channels
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.guide_key.as_str())
    }

    /// Return one page or resolve an exact current-upstream playback identity.
    pub fn respond(&self, request: &Request) -> Result<Value> {
        if let Some(id) = request.channel_id.as_deref() {
            let channel = self
                .channels
                .iter()
                .find(|channel| {
                    channel.id == id
                        && request
                            .country
                            .as_ref()
                            .is_none_or(|country| country == &channel.country)
                })
                .ok_or("This channel is no longer available in the public directory")?;
            return channel.allowed_value(request.checks);
        }
        let scope = digest(
            "",
            &format!(
                "{}\n{}\n{}\n{}\n{}",
                self.revision,
                request.checks,
                request.preferred.as_deref().unwrap_or(""),
                request.country.as_deref().unwrap_or(""),
                request.query
            ),
            8,
        );
        if request
            .cursor_scope
            .as_ref()
            .is_some_and(|cursor| cursor != &scope)
        {
            return Err("The channel directory or filter changed; start browsing again");
        }
        let (filter, term) =
            if request.query.starts_with("genre:") || request.query.starts_with("region:") {
                request
                    .query
                    .split_once('|')
                    .unwrap_or((&request.query, ""))
            } else {
                ("", request.query.as_str())
            };
        let mut filtered: Vec<_> = self
            .channels
            .iter()
            .filter(|channel| {
                if !channel.available(request.checks) {
                    return false;
                }
                let within = if let Some(topic) = filter.strip_prefix("genre:") {
                    channel
                        .categories
                        .iter()
                        .any(|v| v.eq_ignore_ascii_case(topic))
                } else if let Some(region) = filter.strip_prefix("region:") {
                    channel.country.eq_ignore_ascii_case(region)
                } else {
                    true
                };
                within
                    && request
                        .country
                        .as_ref()
                        .is_none_or(|country| country == &channel.country)
                    && (term.is_empty()
                        || channel.name.to_lowercase().contains(term)
                        || channel
                            .categories
                            .iter()
                            .any(|category| category.to_lowercase().contains(term)))
            })
            .collect();
        // Stable partition keeps featured order in both groups and preserves
        // access to every other country with the same pagination controls.
        if let Some(code) = &request.preferred {
            filtered.sort_by_key(|channel| &channel.country != code);
        }
        // Summarize the entire admitted region before taking the first page.
        // Category totals describe candidates, never a playback guarantee.
        let mut topics = BTreeMap::new();
        let mut regions = BTreeMap::new();
        if request.offset == 0 && request.query.is_empty() {
            for channel in &filtered {
                *regions.entry(&channel.country).or_insert(0usize) += 1;
                for name in &channel.categories {
                    if name.len() <= 40
                        && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                        && (topics.len() < 64 || topics.contains_key(name))
                    {
                        *topics.entry(name).or_insert(0usize) += 1;
                    }
                }
            }
        }
        let total = filtered.len();
        if request.offset > total {
            return Err("The public channel page is no longer available");
        }
        let end = request.offset.saturating_add(PAGE_SIZE).min(total);
        let next = (end < total).then(|| format!("iptv:{end}:{scope}"));
        let items = filtered[request.offset..end]
            .iter()
            .map(|channel| channel.allowed_value(request.checks))
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({"schema":1,"providerId":PROVIDER_ID,"items":items,
            "nextCursor":next,"total":total,"topics":topics,"regions":regions,"sourceUrl":SOURCE_URL,"notice":NOTICE}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_feed_art_and_station_metadata_survive_browse() {
        let mut station = metadata("PublicNews.us");
        station["network"] = json!("Public News Network");
        let mut feed = stream("PublicNews.us");
        feed["feed"] = json!("East");
        let catalog=from_upstream_with_metadata(&json!([station]), &json!([feed]), &json!([]),
            &json!([
                {"channel":"PublicNews.us","feed":null,"format":"PNG","in_use":true,"url":"https://art.example.org/channel.png"},
                {"channel":"PublicNews.us","feed":"East","format":"PNG","in_use":true,"url":"https://art.example.org/east.png"}
            ]), &json!([{"code":"US","name":"United States"}])).unwrap();
        let values = catalog
            .respond(&Request::parse(&request()).unwrap())
            .unwrap();
        let row = &values["items"][0];
        assert_eq!(row["artworkUrl"], "https://art.example.org/east.png");
        assert!(
            row["description"]
                .as_str()
                .unwrap()
                .contains("United States")
        );
        assert!(
            row["description"]
                .as_str()
                .unwrap()
                .contains("Public News Network")
        );
    }
    fn request() -> Value {
        json!({"operation":"publicLiveDirectoryBrowse","providerId":"iptv-org","enabled":true,"freeTVEnabled":true})
    }
    fn metadata(id: &str) -> Value {
        json!({"id":id,"name":id,"country":"US","categories":["news"],"is_nsfw":false,
            "website":"https://broadcaster.example.org/","closed":null,"replaced_by":null})
    }
    fn stream(id: &str) -> Value {
        json!({"channel":id,"feed":null,"title":id,"url":format!("https://media.example.org/{id}/master.m3u8"),
            "quality":"720p","referrer":null,"user_agent":null,"labels":[]})
    }
    #[test]
    fn featured_channels_still_require_current_eligible_feeds() {
        let keys: Vec<_> = FEATURED.lines().filter(|s| !s.starts_with('#')).collect();
        assert!(
            keys.iter()
                .all(|key| key.contains('@') && !key.contains('/'))
        );
        assert_eq!(keys.len(), keys.iter().collect::<BTreeSet<_>>().len());
        let mut news = stream("NBCNewsNOW.us");
        news["feed"] = json!("SD");
        let channels = json!([metadata("A.us"), metadata("NBCNewsNOW.us")]);
        let streams = json!([stream("A.us"), news]);
        let request = Request::parse(&request()).unwrap();
        let results = |block: Value| {
            from_upstream(&channels, &streams, &block)
                .unwrap()
                .respond(&request)
                .unwrap()
        };
        let first = results(json!([]));
        assert_eq!(first["items"][0]["name"], "NBCNewsNOW.us");
        assert_eq!(first["items"][1]["name"], "A.us");
        let removed = results(json!([{"channel":"NBCNewsNOW.us"}]));
        assert_eq!(removed["total"], 1);
        assert_eq!(removed["items"][0]["name"], "A.us");
    }

    #[test]
    fn anonymous_us_feeds_require_a_current_exact_listing() {
        let mut entry = json!({"channel":null,"feed":null,"title":"Sesame Street",
            "url":"https://amg00722-amg00722c6-amgplt0022.playout.now3.amagi.tv/playlist.m3u8"});
        let rows = |v: &Value, block: Value| {
            from_upstream(&json!([]), &json!([v]), &block)
                .unwrap()
                .channels
                .len()
        };
        assert_eq!(rows(&entry, json!([])), 1);
        assert_eq!(rows(&entry, json!([{"channel":"SesameStreet.us"}])), 0);
        entry["url"] = json!("https://other.example.org/playlist.m3u8");
        assert_eq!(rows(&entry, json!([])), 0);
    }

    #[test]
    fn switches_and_account_rejection_precede_all_upstream_work() {
        for field in ["enabled", "freeTVEnabled"] {
            let mut input = request();
            input[field] = json!(false);
            assert!(Request::parse(&input).is_err());
        }
        for field in ["token", "server", "streamUrl", "headers", "source"] {
            let mut input = request();
            input[field] = json!("private");
            assert!(Request::parse(&input).is_err());
        }
        let mut input = request();
        input["relayAllowlist"] = json!(["private"]);
        assert!(Request::parse(&input).is_err());
        input["relayAllowlist"] = json!([]);
        input["clientPlatform"] = json!("android");
        assert!(Request::parse(&input).is_ok());
    }
    #[test]
    fn blocked_private_header_gated_and_adult_streams_never_become_channels() {
        let names = [
            "good", "blocked", "adult", "private", "header", "token", "closed", "http",
        ];
        let channels: Vec<_> = names
            .iter()
            .map(|id| {
                let mut row = metadata(id);
                if *id == "adult" {
                    row["is_nsfw"] = json!(true);
                }
                if *id == "closed" {
                    row["closed"] = json!("2026-01-01");
                }
                row
            })
            .collect();
        let streams: Vec<_> = names
            .iter()
            .map(|id| {
                let mut row = stream(id);
                match *id {
                    "private" => row["url"] = json!("https://192.168.1.1/live.m3u8"),
                    "header" => row["referrer"] = json!("https://required.example.org/"),
                    "token" => {
                        row["url"] = json!("https://media.example.org/live.m3u8?token=private")
                    }
                    "http" => row["url"] = json!("http://media.example.org/live.m3u8"),
                    _ => {}
                }
                row
            })
            .collect();
        let catalog = from_upstream(
            &json!(channels),
            &json!(streams),
            &json!([{"channel":"blocked"}]),
        )
        .unwrap();
        let response = catalog
            .respond(&Request::parse(&request()).unwrap())
            .unwrap();
        assert_eq!(response["total"], 1);
        assert_eq!(response["items"][0]["name"], "good");
        assert!(
            from_upstream(
                &json!(channels),
                &json!(streams),
                &json!([{"wrong":"blocked"}])
            )
            .is_err()
        );
    }
    #[test]
    fn exact_current_identity_survives_stream_updates_but_not_removal() {
        let mut source = stream("news");
        let catalog =
            from_upstream(&json!([metadata("news")]), &json!([source]), &json!([])).unwrap();
        let page = catalog
            .respond(&Request::parse(&request()).unwrap())
            .unwrap();
        let id = page["items"][0]["id"].as_str().unwrap();
        assert!(valid_id(id));
        let plan = json!({"operation":"publicLiveDirectoryPlan","providerId":"iptv-org",
            "enabled":true,"freeTVEnabled":true,"channelId":id});
        source["url"] = json!("https://newmedia.example.org/news/live.m3u8");
        let refreshed =
            from_upstream(&json!([metadata("news")]), &json!([source]), &json!([])).unwrap();
        assert_eq!(
            refreshed.respond(&Request::parse(&plan).unwrap()).unwrap()["streamUrl"],
            "https://newmedia.example.org/news/live.m3u8"
        );
        let blocked = from_upstream(
            &json!([metadata("news")]),
            &json!([source]),
            &json!([{"channel":"news"}]),
        )
        .unwrap();
        assert!(blocked.respond(&Request::parse(&plan).unwrap()).is_err());
        for invalid in [
            "public-live-iptv-../x",
            "public-live-iptv-123",
            "https://media.example.org/live.m3u8",
        ] {
            let mut forged = plan.clone();
            forged["channelId"] = json!(invalid);
            assert!(Request::parse(&forged).is_err());
        }
    }
    #[test]
    fn pages_cover_whole_catalog_and_bind_filters_and_upstream_revision() {
        let channels: Vec<_> = (0..85).map(|i| metadata(&format!("News {i:03}"))).collect();
        let streams: Vec<_> = (0..85).map(|i| stream(&format!("News {i:03}"))).collect();
        let catalog = from_upstream(&json!(channels), &json!(streams), &json!([])).unwrap();
        let mut input = request();
        let first = catalog.respond(&Request::parse(&input).unwrap()).unwrap();
        assert_eq!(first["total"], 85);
        assert_eq!(first["items"].as_array().unwrap().len(), 40);
        input["cursor"] = first["nextCursor"].clone();
        let mut changed_streams = streams.clone();
        changed_streams[0]["url"] = json!("https://media.example.org/replaced.m3u8");
        let changed = from_upstream(&json!(channels), &json!(changed_streams), &json!([])).unwrap();
        assert!(changed.respond(&Request::parse(&input).unwrap()).is_err());
        let second = catalog.respond(&Request::parse(&input).unwrap()).unwrap();
        assert_eq!(first["topics"]["news"], 85);
        let mut genre = request();
        genre["query"] = json!("genre:news");
        assert_eq!(
            catalog.respond(&Request::parse(&genre).unwrap()).unwrap()["total"],
            85
        );
        genre["query"] = json!("genre:new");
        assert_eq!(
            catalog.respond(&Request::parse(&genre).unwrap()).unwrap()["total"],
            0
        );
        assert_ne!(first["items"][0]["id"], second["items"][0]["id"]);
        input["cursor"] = second["nextCursor"].clone();
        let third = catalog.respond(&Request::parse(&input).unwrap()).unwrap();
        assert_eq!(third["items"].as_array().unwrap().len(), 5);
        assert!(third["nextCursor"].is_null());
        input["country"] = json!("GB");
        assert!(catalog.respond(&Request::parse(&input).unwrap()).is_err());
        input.as_object_mut().unwrap().remove("cursor");
        assert_eq!(
            catalog.respond(&Request::parse(&input).unwrap()).unwrap()["total"],
            0
        );
        input["country"] = json!("US");
        input["query"] = json!("News 084");
        assert_eq!(
            catalog.respond(&Request::parse(&input).unwrap()).unwrap()["total"],
            1
        );
    }
    #[test]
    fn category_edits_invalidate_search_page_cursors() {
        let rows: Vec<_> = (0..45)
            .map(|i| metadata(&format!("Channel {i:03}")))
            .collect();
        let streams: Vec<_> = (0..45)
            .map(|i| stream(&format!("Channel {i:03}")))
            .collect();
        let catalog = from_upstream(&json!(rows), &json!(streams), &json!([])).unwrap();
        let mut input = request();
        input["query"] = json!("news");
        let first = catalog.respond(&Request::parse(&input).unwrap()).unwrap();
        input["cursor"] = first["nextCursor"].clone();
        let mut changed = rows.clone();
        changed[0]["categories"] = json!(["music"]);
        let refreshed = from_upstream(&json!(changed), &json!(streams), &json!([])).unwrap();
        assert!(refreshed.respond(&Request::parse(&input).unwrap()).is_err());
    }
    #[test]
    fn feed_identity_deduplicates_qualities_and_retains_distinct_feeds() {
        let mut hd = stream("news");
        hd["quality"] = json!("1080p");
        hd["url"] = json!("https://media.example.org/hd.m3u8");
        let mut other = stream("news");
        other["feed"] = json!("Spanish");
        other["title"] = json!("News Spanish");
        let catalog = from_upstream(
            &json!([metadata("news")]),
            &json!([stream("news"), hd, other]),
            &json!([]),
        )
        .unwrap();
        let response = catalog
            .respond(&Request::parse(&request()).unwrap())
            .unwrap();
        assert_eq!(response["total"], 2);
        assert!(
            response["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["streamUrl"] == "https://media.example.org/hd.m3u8")
        );
        let high = response["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["streamUrl"] == "https://media.example.org/hd.m3u8")
            .unwrap();
        assert_eq!(
            high["alternateUrls"],
            json!(["https://media.example.org/news/master.m3u8"])
        );
        assert_eq!(response["items"][0]["licenseUrl"], RIGHTS_URL);
        assert!(!response.to_string().contains("CC BY"));
    }
    #[test]
    fn supplemental_checks_are_default_off_and_apply_to_plans_and_alternates() {
        let mut other = stream("regional");
        other["url"] = json!("http://media.example.org/live.m3u8");
        other["referrer"] = json!("https://website.example.org/");
        let mut app = stream("app");
        app["user_agent"] = json!("Some other app");
        let mut signed = stream("signed");
        signed["url"] = json!("http://media.example.org/live.m3u8?token=blocked");
        let catalog = from_upstream(
            &json!([metadata("regional"), metadata("app"), metadata("signed")]),
            &json!([other, app, signed]),
            &json!([]),
        )
        .unwrap();
        let mut input = request();
        for (mask, count) in [(0, 0), (1, 0), (2, 0), (3, 1), (4, 1), (7, 2)] {
            input["extraChecks"] = json!(mask);
            let page = catalog.respond(&Request::parse(&input).unwrap()).unwrap();
            assert_eq!(page["total"], count);
            assert!(!page.to_string().contains("http://"));
            if mask == 3 {
                let mut plan = request();
                plan["operation"] = json!("publicLiveDirectoryPlan");
                plan["channelId"] = page["items"][0]["id"].clone();
                assert!(catalog.respond(&Request::parse(&plan).unwrap()).is_err());
                plan["extraChecks"] = json!(3);
                assert_eq!(
                    catalog.respond(&Request::parse(&plan).unwrap()).unwrap()["streamUrl"],
                    "https://media.example.org/live.m3u8"
                );
            }
        }
        input["extraChecks"] = json!(8);
        assert!(Request::parse(&input).is_err());
    }
    #[test]
    fn region_first_order_retains_global_results_and_can_be_narrowed() {
        let mut uk = metadata("UK News");
        uk["country"] = json!("GB");
        let catalog = from_upstream(
            &json!([metadata("ABC"), uk]),
            &json!([stream("ABC"), stream("UK News")]),
            &json!([]),
        )
        .unwrap();
        let mut input = request();
        input["preferredCountry"] = json!("GB");
        let first = catalog.respond(&Request::parse(&input).unwrap()).unwrap();
        assert_eq!(first["total"], 2);
        assert_eq!(first["items"][0]["country"], "GB");
        assert_eq!(first["regions"]["US"], 1);
        input["query"] = json!("region:GB|news");
        assert_eq!(
            catalog.respond(&Request::parse(&input).unwrap()).unwrap()["total"],
            1
        );
        input["query"] = json!("region:GB|abc");
        assert_eq!(
            catalog.respond(&Request::parse(&input).unwrap()).unwrap()["total"],
            0
        );
    }
    #[test]
    fn exact_channel_plan_keeps_the_requested_broadcaster_country_filter() {
        let catalog = from_upstream(
            &json!([metadata("Fixture.us")]),
            &json!([stream("Fixture.us")]),
            &json!([]),
        )
        .unwrap();
        let page = catalog
            .respond(&Request::parse(&request()).unwrap())
            .unwrap();
        let id = page["items"][0]["id"].clone();
        let mut plan = json!({"operation":"publicLiveDirectoryPlan","providerId":"iptv-org",
            "enabled":true,"freeTVEnabled":true,"country":"US","channelId":id});
        assert_eq!(
            catalog.respond(&Request::parse(&plan).unwrap()).unwrap()["country"],
            "US"
        );
        plan["country"] = json!("CA");
        assert!(catalog.respond(&Request::parse(&plan).unwrap()).is_err());
        plan["country"] = json!("unselected");
        assert_eq!(
            catalog.respond(&Request::parse(&plan).unwrap()).unwrap()["id"],
            id
        );
    }
}
