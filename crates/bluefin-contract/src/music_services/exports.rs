//! Local file adapters for third-party exports. Unlike the strict service API,
//! these accept unrelated columns but only project searchable song metadata.
//! No provider ID, locator, path, account field or playback flag is forwarded.
use super::{ImportResult, MAX_IMPORT_ITEMS, MAX_TITLE_BYTES, Track, isrc, valid_name, validate};
use serde_json::Value;

mod json;
mod table;

pub const MAX_EXPORT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_EXPORT_LISTS: usize = 256;
pub const MAX_EXPORT_ROWS: usize = 10_000;
const TOO_MANY: &str = "Choose a smaller playlist export.";
const NO_TRACKS: &str =
    "No songs with both title and artist. Export song metadata instead of links or IDs.";

// Location-bearing playlist formats are never resolved. Also reject a locator
// embedded in a title so it cannot become a library search query.
fn metadata(text: &str) -> bool {
    let text = text.trim();
    !text.contains("://")
        && !text.contains('\\')
        && !text.starts_with(['/', '~'])
        && !text.starts_with("../")
        && !text.starts_with("./")
        && !["file:", "data:", "spotify:", "javascript:"]
            .iter()
            .any(|prefix| {
                text.get(..prefix.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
            })
}

fn clean(value: &str) -> Option<&str> {
    let s = value.trim();
    (!s.is_empty()).then_some(s)
}

/// Used by the XML adapters as well as text exports. Regenerate IDs by source
/// position. Missing entries count against bounds and never reorder valid ones.
pub fn export_playlist(
    title: &str,
    rows: impl IntoIterator<Item = Option<Track>>,
) -> Result<ImportResult, &'static str> {
    let name = clean(title)
        .filter(|s| valid_name(s, 256) && metadata(s))
        .unwrap_or("Imported playlist")
        .to_owned();
    let mut tracks = Vec::new();
    let mut skipped = 0;
    for (index, row) in rows.into_iter().enumerate() {
        if index >= MAX_IMPORT_ITEMS {
            return Err(TOO_MANY);
        }
        let Some(mut song) = row else {
            skipped += 1;
            continue;
        };
        song.id = format!("import-{index}");
        song.playable = None;
        if validate(&song).is_err()
            || !metadata(&song.title)
            || !song.artists.iter().all(|s| metadata(s))
            || song.album.iter().chain(&song.version).any(|s| !metadata(s))
        {
            skipped += 1;
            continue;
        }
        song.isrc = song.isrc.as_deref().and_then(isrc);
        tracks.push(song);
    }
    Ok(ImportResult {
        name,
        tracks,
        skipped,
    })
}

/// Parse a local metadata export. XML formats are handled by the host's bounded
/// XML reader, then pass through the same export_playlist validation.
pub fn read_playlist_export(text: &str, fallback: &str) -> Result<Vec<ImportResult>, &'static str> {
    if text.len() > MAX_EXPORT_BYTES {
        return Err(TOO_MANY);
    }
    let text = text
        .trim_start_matches('\u{feff}')
        .trim_start_matches(['\r', '\n']);
    let start = text.trim_start();
    let mut lists = if start.starts_with("[playlist]") || start.starts_with("[Playlist]") {
        vec![pls(start, fallback)?]
    } else if start.starts_with(['[', '{']) {
        json::parse(start, fallback)?
    } else if start.starts_with("#EXT") || start.starts_with("#PLAYLIST:") {
        vec![m3u(start, fallback)?]
    } else {
        table::parse(text, fallback)?
    };
    lists.retain(|list| !list.tracks.is_empty());
    if lists.is_empty() {
        Err(NO_TRACKS)
    } else {
        Ok(lists)
    }
}

fn seconds(text: &str) -> Option<u64> {
    let mut total = 0_u64;
    for (index, value) in text.split(':').enumerate() {
        let n: u64 = value.parse().ok()?;
        if index > 2 || (index > 0 && n >= 60) {
            return None;
        }
        total = total.checked_mul(60)?.checked_add(n)?;
    }
    total.checked_mul(1000)
}

fn labeled_song(label: &str, duration: Option<&str>) -> Option<Track> {
    let (artist, title) = label.split_once(" - ")?;
    if label.len() > MAX_TITLE_BYTES + super::MAX_ARTIST_BYTES + 3 {
        return None;
    }
    Some(Track {
        id: String::new(),
        title: clean(title)?.into(),
        artists: vec![clean(artist)?.into()],
        isrc: None,
        duration_ms: match duration.map(str::trim) {
            None | Some("-1" | "0" | "") => None,
            Some(s) => Some(seconds(s)?),
        },
        album: None,
        version: None,
        explicit: None,
        playable: None,
    })
}

fn m3u(text: &str, fallback: &str) -> Result<ImportResult, &'static str> {
    let mut title = fallback;
    let mut rows = Vec::new();
    let mut pending = None;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(name) = line.strip_prefix("#PLAYLIST:") {
            title = name;
        } else if let Some(info) = line.strip_prefix("#EXTINF:") {
            if pending.is_some() {
                rows.push(None);
            }
            pending = Some(info);
        } else if !line.starts_with('#') {
            rows.push(pending.take().and_then(|info| {
                let (duration, label) = info.split_once(',')?;
                labeled_song(label, Some(duration))
            }));
        }
        if rows.len() > MAX_IMPORT_ITEMS {
            return Err(TOO_MANY);
        }
    }
    if pending.is_some() {
        rows.push(None);
    }
    export_playlist(title, rows)
}

fn pls(text: &str, fallback: &str) -> Result<ImportResult, &'static str> {
    let mut rows = Vec::<(Option<&str>, Option<&str>)>::new();
    for line in text.lines().skip(1) {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let (field, index) =
            key.split_at(key.find(|c: char| c.is_ascii_digit()).unwrap_or(key.len()));
        if !matches!(field, "title" | "length" | "file" | "numberofentries") {
            continue;
        }
        let index = if field == "numberofentries" {
            value.trim()
        } else {
            index
        };
        let n = index
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=MAX_IMPORT_ITEMS).contains(n))
            .ok_or("Invalid PLS playlist index.")?;
        if n > rows.len() {
            rows.resize(n, (None, None));
        }
        let row = &mut rows[n - 1];
        match field {
            "title" if row.0.replace(value).is_some() => return Err("Duplicate PLS title."),
            "length" if row.1.replace(value).is_some() => return Err("Duplicate PLS duration."),
            _ => (),
        }
    }
    export_playlist(
        fallback,
        rows.into_iter()
            .map(|(title, length)| labeled_song(title?, length)),
    )
}
