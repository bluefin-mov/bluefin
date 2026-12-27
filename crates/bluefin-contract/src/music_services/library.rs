//! Projection of personal library rows into recording evidence. Neither a file
//! path nor a provider's opaque playback ID is a cross-library recording ID.
use super::decision::{Evidence, Selection, evidence, preferred, select};
use super::{MAX_ARTISTS, Track, artists, isrc, name, validate};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryMatch {
    Matched(Uuid),
    Ambiguous,
    Missing,
}

/// Conservative equality key for combining sources in a library view. Keeping
/// the complete evidence avoids bridging conflicting editions via missing data.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecordingKey {
    codes: Codes,
    title: String,
    artists: BTreeSet<String>,
    album: Option<String>,
    version: Option<String>,
    explicit: Option<bool>,
    duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Codes {
    isrc: Option<String>,
    recording: Option<Uuid>,
    apple: Option<u64>,
}

fn codes(row: &Value) -> Option<Codes> {
    let mut codes = Codes::default();
    if !row["ProviderIds"].is_null() {
        for (key, value) in row["ProviderIds"].as_object()? {
            if key.eq_ignore_ascii_case("isrc") {
                if codes.isrc.replace(isrc(value.as_str()?)?).is_some() {
                    return None;
                }
            } else if key.eq_ignore_ascii_case("MusicBrainzRecording") {
                let id = Uuid::parse_str(value.as_str()?).ok()?;
                if id.is_nil() || codes.recording.replace(id).is_some() {
                    return None;
                }
            } else if key.eq_ignore_ascii_case("AppleMusic") {
                let raw = value.as_str()?;
                if raw.starts_with('0')
                    || !raw.bytes().all(|b| b.is_ascii_digit())
                    || codes.apple.replace(raw.parse().ok()?).is_some()
                {
                    return None;
                }
            }
        }
    }
    Some(codes)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Artist<'a> {
    name: &'a str,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Audio<'a> {
    name: &'a str,
    artists: Option<Vec<&'a str>>,
    #[serde(borrow)]
    artist_items: Option<Vec<Artist<'a>>>,
    album: Option<&'a str>,
    version_name: Option<&'a str>,
    run_time_ticks: Option<u64>,
    is_explicit: Option<bool>,
    is_missing: Option<bool>,
    is_place_holder: Option<bool>,
    can_play: Option<bool>,
    play_access: Option<&'a str>,
}

fn library_track(row: &Value) -> Option<(Track, Codes)> {
    if row["Type"] != "Audio" {
        return None;
    }
    let raw = Audio::deserialize(row).ok()?;
    if raw.is_missing == Some(true)
        || raw.is_place_holder == Some(true)
        || raw.can_play == Some(false)
        || raw.play_access.is_some_and(|access| access != "Full")
    {
        return None;
    }
    let mut names = raw.artists.unwrap_or_default();
    let items = raw.artist_items.unwrap_or_default();
    if names.len() > MAX_ARTISTS || items.len() > MAX_ARTISTS {
        return None;
    }
    if names.is_empty() {
        names.extend(items.iter().map(|item| item.name));
    } else if !items.is_empty()
        && names.iter().map(|s| name(s)).collect::<BTreeSet<_>>()
            != items.iter().map(|item| name(item.name)).collect()
    {
        return None;
    }
    let codes = codes(row)?;
    let track = Track {
        id: row["Id"].as_str()?.to_owned(),
        title: raw.name.to_owned(),
        artists: names.into_iter().map(str::to_owned).collect(),
        album: raw.album.filter(|s| !s.is_empty()).map(str::to_owned),
        version: raw
            .version_name
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        isrc: codes.isrc.clone(),
        duration_ms: raw.run_time_ticks.map(|ticks| ticks / 10_000),
        explicit: raw.is_explicit,
        playable: Some(true),
    };
    validate(&track).ok()?;
    Some((track, codes))
}

pub fn recording_key(row: &Value) -> Option<RecordingKey> {
    let (track, codes) = library_track(row)?;
    if codes == Codes::default() {
        return None;
    }
    Some(RecordingKey {
        codes,
        title: name(&track.title),
        artists: artists(&track),
        album: track.album.as_deref().map(name),
        version: track.version.as_deref().map(name),
        explicit: track.explicit,
        duration_ms: track.duration_ms,
    })
}

pub(super) fn compare(source: &Track, candidate: &Track) -> Evidence {
    let code = source
        .isrc
        .as_deref()
        .zip(candidate.isrc.as_deref())
        .map(|(a, b)| isrc(a) == isrc(b));
    let album = source
        .album
        .as_deref()
        .zip(candidate.album.as_deref())
        .is_none_or(|(a, b)| name(a) == name(b));
    evidence(
        name(&source.title) == name(&candidate.title),
        artists(source) == artists(candidate),
        album && source.version.as_deref().map(name) == candidate.version.as_deref().map(name),
        !matches!((source.explicit, candidate.explicit), (Some(a), Some(b)) if a != b),
        !matches!((source.duration_ms, candidate.duration_ms), (Some(a), Some(b)) if a.abs_diff(b) > 2000),
        code,
    )
}

/// Match against a complete page of personal audio. The caller must reject
/// truncated searches. Unique metadata matches still require playlist preview.
pub fn library_match(source: &Track, rows: &[Value]) -> LibraryMatch {
    if validate(source).is_err() {
        return LibraryMatch::Missing;
    }
    let mut recording = Selection::Missing;
    let mut metadata = Selection::Missing;
    for (index, row) in rows.iter().enumerate() {
        let Some((candidate, _)) = library_track(row) else {
            continue;
        };
        let result = compare(source, &candidate);
        recording = select(recording, index, result == Evidence::Recording);
        metadata = select(metadata, index, result == Evidence::Metadata);
    }
    match preferred(recording, metadata) {
        Selection::Missing => LibraryMatch::Missing,
        Selection::Ambiguous => LibraryMatch::Ambiguous,
        Selection::Unique(index) => rows[index]["Id"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .filter(|id| !id.is_nil())
            .map_or(LibraryMatch::Missing, LibraryMatch::Matched),
    }
}
