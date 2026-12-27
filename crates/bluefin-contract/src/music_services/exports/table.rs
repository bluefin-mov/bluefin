use super::*;
use crate::music_services::import::records;
use std::collections::HashMap;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Field {
    Title,
    Artist,
    Album,
    Version,
    Isrc,
    Milliseconds,
    Seconds,
    Explicit,
    Playlist,
}

fn header(label: &str) -> Option<Field> {
    let key = label
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    Some(match key.as_str() {
        "name" | "title" | "trackname" | "tracktitle" | "song" | "songname" | "songtitle" => {
            Field::Title
        }
        "artist" | "artists" | "artistname" | "artistnames" | "trackartist" | "trackartists"
        | "songartist" => Field::Artist,
        "album" | "albumname" | "albumtitle" => Field::Album,
        "version" | "versionname" | "trackversion" => Field::Version,
        "isrc" | "trackisrc" => Field::Isrc,
        "durationms" | "trackdurationms" | "durationinmillis" | "durationmilliseconds" => {
            Field::Milliseconds
        }
        "duration" | "durationseconds" | "time" | "length" | "trackduration" => Field::Seconds,
        "explicit" | "isexplicit" => Field::Explicit,
        "playlist" | "playlistname" | "playlisttitle" => Field::Playlist,
        _ => return None,
    })
}

pub(super) fn parse(text: &str, fallback: &str) -> Result<Vec<ImportResult>, &'static str> {
    let first = text.split(['\n', '\r']).next().unwrap_or_default();
    let delimiter = if first.contains('\t') {
        '\t'
    } else if first.contains(';') && !first.contains(',') {
        ';'
    } else {
        ','
    };
    if first.contains(" - ") && !first.contains(delimiter) {
        return Ok(vec![export_playlist(
            fallback,
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(|line| labeled_song(line, None)),
        )?]);
    }
    let rows = records(text, delimiter, 128, MAX_EXPORT_ROWS + 1)?;
    let mut fields = HashMap::new();
    let columns = rows.first().ok_or(NO_TRACKS)?;
    for (index, label) in columns.iter().enumerate() {
        if let Some(field) = header(label)
            && fields.insert(field, index).is_some()
        {
            return Err("The playlist has duplicate column headings.");
        }
    }
    // "Track" can also be a track number in an Apple Music export. A
    // dedicated name column, when present, always wins.
    if !fields.contains_key(&Field::Title)
        && let Some(index) = columns
            .iter()
            .position(|s| s.trim().eq_ignore_ascii_case("track"))
    {
        fields.insert(Field::Title, index);
    }
    if !fields.contains_key(&Field::Title) || !fields.contains_key(&Field::Artist) {
        return Err(
            "Include title and artist columns in your playlist export. Links or IDs alone cannot be matched.",
        );
    }
    let mut groups: Vec<(&str, Vec<Option<Track>>)> = Vec::new();
    let mut playlist_indices = HashMap::new();
    for row in rows.iter().skip(1) {
        let get = |field| clean(row.get(*fields.get(&field)?)?);
        let name = get(Field::Playlist).unwrap_or(fallback);
        let index = *playlist_indices.entry(name).or_insert_with(|| {
            groups.push((name, Vec::new()));
            groups.len() - 1
        });
        if groups.len() > MAX_EXPORT_LISTS {
            return Err(TOO_MANY);
        }
        let song = || {
            if row.len() != columns.len() {
                return None;
            }
            let artists = get(Field::Artist)?
                .split(';')
                .map(str::trim)
                .map(str::to_owned)
                .take(crate::music_services::MAX_ARTISTS + 1)
                .collect();
            Some(Track {
                id: String::new(),
                title: get(Field::Title)?.into(),
                artists,
                album: get(Field::Album).map(str::to_owned),
                version: get(Field::Version).map(str::to_owned),
                isrc: get(Field::Isrc).map(str::to_owned),
                duration_ms: match (get(Field::Milliseconds), get(Field::Seconds)) {
                    (Some(ms), _) => Some(ms.parse().ok()?),
                    (_, Some(time)) => Some(seconds(time)?),
                    _ => None,
                },
                explicit: match get(Field::Explicit).map(str::to_ascii_lowercase).as_deref() {
                    Some("true" | "yes" | "1" | "explicit") => Some(true),
                    Some("false" | "no" | "0" | "clean") => Some(false),
                    Some(_) => return None,
                    None => None,
                },
                playable: None,
            })
        };
        groups[index].1.push(song());
    }
    groups
        .into_iter()
        .map(|(name, rows)| export_playlist(name, rows))
        .collect()
}
