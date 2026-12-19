//! Directory responses supply public feed identifiers only. The publisher's
//! own RSS is the sole source of enclosures. Never follow an arbitrary feed
//! URL from a directory entry or restore one without checking it again.
use super::*;

fn path(feed: &str) -> Option<String> {
    if feed.len() > 200
        || !feed.is_ascii()
        || feed.contains(['?', '#', '@', '%', '\\'])
        || feed.contains("..")
    {
        return None;
    }
    let feed = feed
        .strip_prefix("https://")
        .or_else(|| feed.strip_prefix("http://"))?;
    let (host, path) = feed.split_once('/')?;
    let key = |s: &str| {
        (3..=96).contains(&s.len())
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    };
    match host {
        "feeds.simplecast.com"
        | "feeds.megaphone.fm"
        | "feeds.transistor.fm"
        | "feeds.buzzsprout.com"
            if key(path) => {}
        "feeds.libsyn.com" if path.strip_suffix("/rss").is_some_and(key) => {}
        "feed.syntax.fm" if path == "rss" => {
            return Some("https://feeds.megaphone.fm/FSI1483080183".into());
        }
        "darknetdiaries.com" if matches!(path, "podcast.xml" | "podcast") => {
            return Some("https://podcast.darknetdiaries.com/".into());
        }
        "podcast.darknetdiaries.com" if path.is_empty() => {}
        _ => return None,
    }
    Some(format!("https://{feed}"))
}

fn text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && value.len() <= 200 && !value.chars().any(char::is_control))
        .then(|| value.into())
}
pub(super) fn listing(feed: &str, title: &str, author: &str) -> Option<Listing> {
    let feed = path(feed)?;
    let title = text(title)?;
    let author = text(author).unwrap_or_else(|| "Publisher feed".into());
    let id = 100_000_000_000
        + feed
            .bytes()
            .fold(1u64, |n, c| n.wrapping_mul(1099511628211) ^ u64::from(c))
            % 900_000_000_000;
    let tile = Tile {
        id: format!("show-{id}"),
        shelf: Shelf::Podcasts,
        title,
        subtitle: author.clone(),
        description: String::new(),
        source: SOURCE.into(),
        source_title: author.clone(),
        category: "Publisher feeds".into(),
        credit: author,
        source_url: feed,
        preview: None,
        parent: None,
        action: Action::Browse,
        countries: vec![],
        plan: Value::Null,
    };
    Some(Listing {
        id,
        tile,
        publisher: None,
    })
}
pub(super) fn resolve(key: &str, search: &crate::public_search::Directory) -> Option<Listing> {
    let row = search
        .rows
        .iter()
        .find(|t| t.id == key && t.source == SOURCE)
        .cloned()
        .or_else(|| saved().into_iter().find(|r| r.id == key))?;
    listing(&row.source_url, &row.title, &row.credit).filter(|s| s.tile.id == key)
}

pub(crate) async fn search(term: String) -> Result<Value, String> {
    let mut url = url::Url::parse("https://gpodder.net/search.json").unwrap();
    url.query_pairs_mut().append_pair("q", &term);
    let bytes = directory::read(url.as_str()).await?;
    serde_json::from_slice(&bytes).map_err(|_| "Podcast directory unavailable".into())
}

pub(crate) fn rows(data: &Value) -> Result<Vec<Tile>, String> {
    let mut seen = HashSet::new();
    Ok(data
        .as_array()
        .ok_or("Podcast directory unavailable")?
        .iter()
        .take(60)
        .filter_map(|v| {
            listing(
                v["url"].as_str()?,
                v["title"].as_str()?,
                v["author"].as_str().unwrap_or(""),
            )
        })
        .filter(|l| seen.insert(l.id))
        .map(|l| l.tile)
        .collect())
}

// Only credential-free publisher CDN endpoints may supply audio. Keep the
// enclosure out of preferences and never use it as an authenticated URL.
pub(super) fn media(value: &str) -> bool {
    if value.len() > 2048
        || !value.starts_with("https://")
        || value.contains(['\\', '#', '@'])
        || value.chars().any(char::is_control)
    {
        return false;
    }
    let Ok(u) = url::Url::parse(value) else {
        return false;
    };
    u.username().is_empty()
        && u.password().is_none()
        && u.port().is_none()
        && matches!(
            u.host_str(),
            Some(
                "traffic.megaphone.fm"
                    | "media.transistor.fm"
                    | "audio.simplecast.com"
                    | "cdn.simplecast.com"
                    | "dts.podtrac.com"
                    | "www.podtrac.com"
                    | "traffic.libsyn.com"
                    | "dovetail.prxu.org"
                    | "www.buzzsprout.com"
                    | "chrt.fm"
                    | "pdst.fm"
            )
        )
        && u.path().to_ascii_lowercase().ends_with(".mp3")
}

#[cfg(target_family = "wasm")]
const KEY: &str = "bluefin.gpui.publisherFeeds.v1";

pub(super) fn saved() -> Vec<Tile> {
    #[cfg(target_family = "wasm")]
    if let Ok(store) = host::store()
        && let Ok(Some(raw)) = store.get_item(KEY)
        && raw.len() <= 65536
        && let Ok(rows) = serde_json::from_str::<Value>(&raw)
    {
        return self::rows(&rows).unwrap_or_default();
    }
    vec![]
}

#[cfg(target_family = "wasm")]
pub(super) fn remember(parent: &Tile, following: bool) -> Result<(), String> {
    if parent.source_url.is_empty() {
        return Ok(());
    }
    let mut rows = saved();
    rows.retain(|row| row.id != parent.id);
    if following {
        if rows.len() >= 60 {
            return Err("Unfollow a publisher feed before adding another.".into());
        }
        rows.push(parent.clone());
    }
    let records = rows
        .into_iter()
        .map(|t| json!({"url":t.source_url,"title":t.title,"author":t.credit}))
        .collect::<Vec<_>>();
    host::store()?
        .set_item(KEY, &json!(records).to_string())
        .map_err(|_| "Couldn’t save this show.".into())
}

#[test]
fn directory_rejects_private_destinations_and_duplicate_feeds() {
    let rows = rows(&json!([
        {"title":"Example","url":"https://feeds.simplecast.com/abc"},
        {"title":"Copy","url":"http://feeds.simplecast.com/abc"},
        {"title":"Other","url":"https://feeds.simplecast.com/?auth=no"},
        {"title":"Other","url":"https://feeds.simplecast.com/private/rss"},
        {"title":"Other","url":"https://example.org/feed"}
    ]))
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert!(media("https://cdn.simplecast.com/episode.mp3"));
    assert!(!media("https://cdn.simplecast.com.example.org/episode.mp3"));
    assert!(!media("https://x@cdn.simplecast.com/episode.mp3"));
}
