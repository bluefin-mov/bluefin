//! The same bounded file decoder runs on desktop and in the web assembly app.
use bluefin_contract::music_services::{
    ImportResult, MAX_EXPORT_BYTES, MAX_EXPORT_LISTS, MAX_EXPORT_ROWS, Track, export_playlist,
    read_playlist_export,
};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::HashMap;

const INVALID_XML: &str = "Choose an Apple Music XML or XSPF playlist.";
const TOO_MANY: &str = "Choose a smaller playlist export.";
const ENCODING: &str = "Use UTF-8 or a UTF-16 export with a byte order mark.";

pub(super) fn read(bytes: &[u8], fallback: &str) -> Result<Vec<ImportResult>, &'static str> {
    if bytes.len() > MAX_EXPORT_BYTES {
        return Err("Choose an export up to 8 MiB.");
    }
    let decoded;
    let text = if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        if !bytes.len().is_multiple_of(2) {
            return Err(ENCODING);
        }
        let read = if bytes[0] == 0xff {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        decoded = char::decode_utf16(
            bytes[2..]
                .chunks_exact(2)
                .map(|pair| read([pair[0], pair[1]])),
        )
        .collect::<Result<String, _>>()
        .map_err(|_| ENCODING)?;
        &decoded
    } else {
        std::str::from_utf8(bytes)
            .map_err(|_| ENCODING)?
            .trim_start_matches('\u{feff}')
    };
    if text.len() > MAX_EXPORT_BYTES {
        return Err(TOO_MANY);
    }
    if !text.trim_start().starts_with('<') {
        return read_playlist_export(text, fallback);
    }
    xml(text.trim_start(), fallback)
}

pub(super) fn encode(list: &ImportResult) -> Result<String, &'static str> {
    if list.tracks.is_empty() || list.tracks.len() > 3000 {
        return Err("Choose a playlist with 1–3,000 songs.");
    }
    if list.name.trim().is_empty() || list.name.len() > 256 || list.name.chars().count() > 200 {
        return Err("Choose a shorter playlist name.");
    }
    let text = serde_json::to_string(list).map_err(|_| "Could not read playlist.")?;
    if text.len() > 1_000_000 {
        return Err("Choose a smaller playlist.");
    }
    Ok(text)
}

fn xml(text: &str, fallback: &str) -> Result<Vec<ImportResult>, &'static str> {
    // Strip Apple's external declaration only. The parser still forbids DTDs
    // and external entities and never follows the referenced file locations.
    let stripped;
    let text = if let Some((before, rest)) = text.split_once("<!DOCTYPE plist PUBLIC") {
        let (declaration, after) = rest.split_once('>').ok_or(INVALID_XML)?;
        if declaration.contains(['[', '<']) || !declaration.contains("PropertyList-1.0.dtd") {
            return Err(INVALID_XML);
        }
        stripped = format!("{before}{after}");
        &stripped
    } else {
        text
    };
    let document = Document::parse_with_options(
        text,
        ParsingOptions {
            nodes_limit: 300_000,
            ..ParsingOptions::default()
        },
    )
    .map_err(|_| INVALID_XML)?;
    let root = document.root_element();
    let mut lists = match root.tag_name().name() {
        "plist" => apple(root.first_element_child().ok_or(INVALID_XML)?, fallback)?,
        "playlist" => {
            let title = child_text(root, "title").unwrap_or(fallback);
            let items = root
                .children()
                .find(|n| n.has_tag_name("trackList"))
                .ok_or(INVALID_XML)?;
            let tracks = items
                .children()
                .filter(|n| n.has_tag_name("track"))
                .map(|n| {
                    song(
                        child_text(n, "title")?,
                        child_text(n, "creator")?,
                        child_text(n, "album"),
                        child_text(n, "duration"),
                        None,
                    )
                });
            vec![export_playlist(title, tracks)?]
        }
        _ => return Err(INVALID_XML),
    };
    lists.retain(|list| !list.tracks.is_empty());
    if lists.is_empty() {
        return Err("No XML playlist contained song titles and artists.");
    }
    Ok(lists)
}

fn child_text<'a>(node: Node<'a, '_>, key: &str) -> Option<&'a str> {
    node.children().find(|n| n.has_tag_name(key))?.text()
}

fn song(
    title: &str,
    artist: &str,
    album: Option<&str>,
    duration: Option<&str>,
    isrc: Option<&str>,
) -> Option<Track> {
    // A single plist row may have thousands of references. Bound its size
    // before cloning it for each occurrence.
    if title.len() > 1024
        || artist.len() > 512
        || album.is_some_and(|s| s.len() > 1024)
        || isrc.is_some_and(|s| s.len() > 15)
    {
        return None;
    }
    Some(Track {
        id: String::new(),
        title: title.trim().into(),
        artists: vec![artist.trim().into()],
        album: album
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        version: None,
        isrc: isrc.map(str::to_owned),
        duration_ms: duration.map(str::parse).transpose().ok()?,
        explicit: None,
        playable: None,
    })
}

type Dict<'a, 'input> = HashMap<&'a str, Node<'a, 'input>>;

fn dict<'a, 'input>(node: Node<'a, 'input>) -> Result<Dict<'a, 'input>, &'static str> {
    if !node.has_tag_name("dict") {
        return Err(INVALID_XML);
    }
    let mut fields = HashMap::new();
    let mut elems = node.children().filter(Node::is_element);
    while let Some(key) = elems.next() {
        let value = elems.next().ok_or(INVALID_XML)?;
        if !key.has_tag_name("key")
            || fields
                .insert(key.text().ok_or(INVALID_XML)?, value)
                .is_some()
        {
            return Err(INVALID_XML);
        }
    }
    Ok(fields)
}

fn apple(root: Node<'_, '_>, fallback: &str) -> Result<Vec<ImportResult>, &'static str> {
    let fields = dict(root)?;
    let library = dict(*fields.get("Tracks").ok_or(INVALID_XML)?)?;
    if library.len() > MAX_EXPORT_ROWS {
        return Err(TOO_MANY);
    }
    let mut tracks = HashMap::new();
    for (id, node) in library {
        let row = dict(node)?;
        let get = |key: &str| row.get(key)?.text();
        let track = get("Name").zip(get("Artist")).and_then(|(title, artist)| {
            song(title, artist, get("Album"), get("Total Time"), get("ISRC"))
        });
        tracks.insert(id, track);
    }
    let playlists = fields.get("Playlists").ok_or(INVALID_XML)?;
    let mut lists = Vec::new();
    let mut total = 0;
    for (index, node) in playlists.children().filter(Node::is_element).enumerate() {
        if index >= MAX_EXPORT_LISTS {
            return Err(TOO_MANY);
        }
        let list = dict(node)?;
        let Some(items) = list.get("Playlist Items") else {
            continue;
        };
        let title = list.get("Name").and_then(Node::text).unwrap_or(fallback);
        let mut rows = Vec::new();
        for item in items.children().filter(Node::is_element) {
            total += 1;
            if total > MAX_EXPORT_ROWS {
                return Err(TOO_MANY);
            }
            let row = dict(item)?;
            rows.push(
                row.get("Track ID")
                    .and_then(Node::text)
                    .and_then(|id| tracks.get(id))
                    .cloned()
                    .flatten(),
            );
        }
        lists.push(export_playlist(title, rows)?);
    }
    Ok(lists)
}

#[cfg(test)]
mod tests;
