use super::*;
use crate::music_services::MAX_ARTISTS;

fn field<'a>(obj: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .find_map(|key| obj.get(*key).filter(|value| !value.is_null()))
}

fn label(value: &Value) -> Option<&str> {
    clean(
        value
            .as_str()
            .or_else(|| field(value, &["name", "title", "Name"])?.as_str())?,
    )
}

fn artists(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::Array(array) if array.len() <= MAX_ARTISTS => {
            array.iter().map(|v| Some(label(v)?.to_owned())).collect()
        }
        _ => Some(vec![label(value)?.to_owned()]),
    }
}

fn song(row: &Value) -> Option<Track> {
    if row.get("episode").is_some_and(|v| !v.is_null()) {
        return None;
    }
    let item = match row.get("track").or_else(|| row.get("item")) {
        Some(Value::Null) => return None,
        Some(value) if value.is_object() => value,
        _ => row,
    };
    if matches!(
        item["type"].as_str(),
        Some("episode" | "podcast" | "video" | "music-videos")
    ) {
        return None;
    }
    let data = item.get("attributes").unwrap_or(item);
    let artist = field(
        data,
        &[
            "artists",
            "artistName",
            "artist",
            "Artist",
            "performer",
            "ART_NAME",
        ],
    )
    .or_else(|| data.pointer("/publisher_metadata/artist"))?;
    let duration_ms = if let Some(ms) = field(
        data,
        &[
            "durationMs",
            "duration_ms",
            "durationInMillis",
            "durationMillis",
        ],
    ) {
        Some(ms.as_u64()?)
    } else if let Some(duration) = field(
        data,
        &[
            "durationSeconds",
            "duration_seconds",
            "duration",
            "DURATION",
        ],
    ) {
        if data.get("publisher_metadata").is_some() {
            Some(duration.as_u64()?)
        } else if let Some(n) = duration.as_u64() {
            Some(n.checked_mul(1000)?)
        } else {
            Some(seconds(duration.as_str()?)?)
        }
    } else {
        None
    };
    let explicit = match field(
        data,
        &["explicit", "isExplicit", "explicit_lyrics", "contentRating"],
    ) {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(s)) if s == "clean" => Some(false),
        Some(Value::String(s)) if s == "explicit" => Some(true),
        Some(_) => return None,
        None => None,
    };
    // A malformed or conflicting recording code must never turn into a
    // weaker metadata-only match. Some exports include the same code twice.
    let mut recording = None;
    for value in [
        data.get("isrc"),
        data.get("ISRC"),
        data.pointer("/external_ids/isrc"),
        data.pointer("/publisher_metadata/isrc"),
    ]
    .into_iter()
    .flatten()
    .filter(|v| !v.is_null())
    {
        let Some(raw) = clean(value.as_str()?) else {
            continue;
        };
        let code = isrc(raw)?;
        if recording.as_ref().is_some_and(|old| old != &code) {
            return None;
        }
        recording = Some(code);
    }
    let version = match field(data, &["version", "versionName", "VERSION"]) {
        Some(value) => clean(value.as_str()?).map(str::to_owned),
        None => None,
    };
    Some(Track {
        id: String::new(),
        title: label(field(
            data,
            &[
                "trackName",
                "title",
                "track",
                "name",
                "Name",
                "songTitle",
                "SNG_TITLE",
            ],
        )?)?
        .into(),
        artists: artists(artist)?,
        album: field(data, &["albumName", "album", "Album", "ALB_TITLE"])
            .and_then(label)
            .map(str::to_owned),
        version,
        isrc: recording,
        duration_ms,
        explicit,
        playable: None,
    })
}

fn rows(entry: &Value) -> Option<&Vec<Value>> {
    let items = field(entry, &["tracks", "items", "songs"])
        .or_else(|| entry.pointer("/relationships/tracks/data"))
        .or_else(|| entry.get("data"))
        .unwrap_or(entry);
    items
        .as_array()
        .or_else(|| field(items, &["items", "data"])?.as_array())
}

fn contains_lists(array: &[Value]) -> bool {
    array.iter().any(|item| {
        item.get("tracks").is_some()
            || item.get("items").is_some()
            || item.pointer("/relationships/tracks").is_some()
    })
}

pub(super) fn parse(text: &str, fallback: &str) -> Result<Vec<ImportResult>, &'static str> {
    // Bound allocation for dense JSON arrays even before the row limits apply.
    if text
        .bytes()
        .filter(|b| matches!(b, b',' | b'[' | b'{'))
        .count()
        > 300_000
    {
        return Err(TOO_MANY);
    }
    let data: Value = serde_json::from_str(text).map_err(|_| "Invalid playlist JSON.")?;
    let lists: &[Value] = if let Some(entries) = data.get("playlists") {
        entries.as_array().ok_or("Invalid playlists collection.")?
    } else if let Some(array) = data.as_array().or_else(|| data["data"].as_array())
        && contains_lists(array)
    {
        array
    } else {
        std::slice::from_ref(&data)
    };
    if lists.len() > MAX_EXPORT_LISTS {
        return Err(TOO_MANY);
    }
    let mut total = 0;
    let mut results = Vec::new();
    for list in lists {
        let Some(items) = rows(list) else { continue };
        total += items.len();
        if total > MAX_EXPORT_ROWS {
            return Err(TOO_MANY);
        }
        let name = label(list)
            .or_else(|| list.get("attributes").and_then(label))
            .unwrap_or(fallback);
        results.push(export_playlist(name, items.iter().map(song))?);
    }
    Ok(results)
}
