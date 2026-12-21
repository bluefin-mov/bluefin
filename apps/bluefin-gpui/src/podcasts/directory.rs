//! Bounded, anonymous publisher reads and separate book-store requests.
use super::{Episode, LIMIT, Listing, UNAVAILABLE};

const MAX_BYTES: usize = 1024 * 1024;

pub(crate) async fn search(url: url::Url) -> Result<serde_json::Value, String> {
    if !url.as_str().starts_with("https://itunes.apple.com/search?") {
        return Err(UNAVAILABLE.into());
    }
    let bytes = read(url.as_str()).await?;
    serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE.into())
}

pub(crate) async fn store_item(
    id: u64,
    country: &bluefin_catalog::CountryCode,
) -> Result<serde_json::Value, String> {
    let bytes = read(&format!(
        "https://itunes.apple.com/lookup?id={id}&country={country}"
    ))
    .await?;
    serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE.into())
}

// RSS is read only from the configured publisher. Some publishers allow
// browsers to play media but prohibit cross-origin reads of the feed. Their
// reviewed snapshot uses exactly the same enclosure checks as live RSS.
fn entry(show: &Listing, title: &str, file: &str, date: &str, seconds: u64) -> serde_json::Value {
    let directory = show.publisher.map_or("", |show| show.directory);
    let media = if matches!(show.format(), super::Format::Mp3) {
        "audio"
    } else {
        "video"
    };
    let id = file
        .bytes()
        .fold(1u64, |n, c| n.wrapping_mul(1099511628211) ^ u64::from(c))
        % 9_000_000_000_000_000
        + 1;
    serde_json::json!({"kind":"podcast-episode","trackId":id,"trackName":title,"collectionId":show.id,
        "episodeContentType":media,"episodeUrl":format!("{}{file}",directory),
        "releaseDate":date,"trackTimeMillis":seconds.saturating_mul(1000)})
}
fn parse(show: &Listing, bytes: &[u8]) -> Result<Vec<Episode>, String> {
    // Large publisher feeds can span years. On bounded reads keep only
    // complete RSS items. Never interpret a partial enclosure.
    let repaired;
    let bytes = if show.publisher.is_none() && bytes.len() == MAX_BYTES {
        let end = bytes
            .windows(7)
            .rposition(|w| w == b"</item>")
            .ok_or(UNAVAILABLE)?;
        repaired = [&bytes[..end + 7], b"</channel></rss>"].concat();
        &repaired
    } else {
        bytes
    };
    let text = std::str::from_utf8(bytes).map_err(|_| UNAVAILABLE)?;
    let doc = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            nodes_limit: 50000,
            ..Default::default()
        },
    )
    .map_err(|_| UNAVAILABLE)?;
    let mut rows = Vec::new();
    for item in doc.descendants().filter(|n| n.has_tag_name("item")) {
        let child = |name: &str| {
            item.children()
                .find(|n| n.is_element() && n.tag_name().name() == name)
        };
        let field = |name: &str| child(name).and_then(|n| n.text()).unwrap_or("").trim();
        let Some(file) = child("enclosure")
            .and_then(|n| n.attribute("url"))
            .and_then(|url| url.strip_prefix(show.publisher.map_or("", |p| p.directory)))
        else {
            continue;
        };
        let date = chrono::DateTime::parse_from_rfc2822(field("pubDate"))
            .map(|d| d.to_rfc3339())
            .unwrap_or_default();
        let seconds = field("duration")
            .split(':')
            .try_fold(0u64, |s, n| s.checked_mul(60)?.checked_add(n.parse().ok()?))
            .unwrap_or(0);
        let value = entry(show, field("title"), file, &date, seconds);
        if show.episode(&value).is_some() {
            rows.push(value);
        }
        if rows.len() == LIMIT {
            break;
        }
    }
    page(show, rows)
}
fn page(show: &Listing, mut entries: Vec<serde_json::Value>) -> Result<Vec<Episode>, String> {
    entries.insert(
        0,
        serde_json::json!({"kind":"podcast","collectionId":show.id}),
    );
    show.episodes(&serde_json::json!({"results":entries}))
}
#[cfg(not(all(target_family="wasm",feature="static-site")))]
fn cached(show: &Listing) -> Result<Vec<Episode>, String> {
    type Feed = Vec<(String, String, String, u64)>;
    let mut feeds: std::collections::BTreeMap<u64, Feed> =
        serde_json::from_str(include_str!("../../assets/episodes.json"))
            .map_err(|_| UNAVAILABLE)?;
    let records = feeds.remove(&show.id).ok_or(UNAVAILABLE)?;
    page(
        show,
        records
            .iter()
            .map(|(title, path, date, seconds)| entry(show, title, path, date, *seconds))
            .collect(),
    )
}
pub(super) async fn load(show: Listing) -> Result<Vec<Episode>, String> {
    if (show.publisher.is_none()
        || !cfg!(target_family = "wasm")
        || show.feed().starts_with("https://www3.nhk.or.jp/"))
        && let Ok(bytes) = read(show.feed()).await
        && let Ok(rows) = parse(&show, &bytes)
    {
        return Ok(rows);
    }
    #[cfg(all(target_family="wasm",feature="static-site"))]
    { super::open_feeds::episodes(&show) }
    #[cfg(not(all(target_family="wasm",feature="static-site")))]
    { cached(&show) }
}

#[test]
fn every_snapshot_is_playable_and_an_untrusted_feed_cannot_switch_hosts() {
    for publisher in super::SHOWS {
        let rows = cached(&publisher.selected()).unwrap();
        assert!(
            rows.iter()
                .all(|ep| publisher.allows_media(ep.tile.plan["streamUrl"].as_str().unwrap()))
        );
    }
    let show = super::SHOWS[1].selected();
    let xml=br#"<rss><channel><item><title>Wrong</title><enclosure url="https://example.org/outside.mp3"/></item><item><title>Episode</title><enclosure url="https://media.podcasts.ox.ac.uk/dpag/cortexcast/audio-test.mp3"/></item></channel></rss>"#;
    let rows = parse(&show, xml).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tile.title, "Episode");
}

#[cfg(not(target_family = "wasm"))]
pub(super) async fn read(url: &str) -> Result<Vec<u8>, String> {
    let mut response = bluefin_universal::protocol::client()
        .get(url)
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    // Apple also serves JSON with the text/javascript content type.
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|n| n > MAX_BYTES as u64)
        || !matches!(
            response
                .headers()
                .get("Content-Type")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.split(';').next()),
            Some(
                "text/xml"
                    | "application/xml"
                    | "application/rss+xml"
                    | "application/json"
                    | "text/javascript"
                    | "application/javascript"
            )
        )
    {
        return Err(UNAVAILABLE.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if chunk.len() > MAX_BYTES - body.len() {
            return Err(UNAVAILABLE.into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(target_family = "wasm")]
pub(super) async fn read(url: &str) -> Result<Vec<u8>, String> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = r#"
        export async function podcastDirectory(url, limit, controller) {
            const timer = setTimeout(() => controller.abort(), 10000)
            try {
                const response = await fetch(url, {credentials:'omit', referrerPolicy:'no-referrer', cache:'no-store',
                    redirect:'error', signal:controller.signal})
                const mime = response.headers.get('Content-Type')?.split(';')[0]
                const rss = ['application/rss+xml','text/xml','application/xml'].includes(mime)
                if (!response.ok || !['text/xml','application/xml','application/rss+xml','application/json','text/javascript','application/javascript'].includes(mime)
                    || (!rss && Number(response.headers.get('Content-Length')) > limit)) throw Error()
                const reader = response.body.getReader()
                const result = new Uint8Array(limit)
                let length = 0
                for (;;) {
                    const {value,done} = await reader.read()
                    if (done) return result.subarray(0, length)
                    if (rss && value.length >= limit - length) {
                        result.set(value.subarray(0, limit-length),length)
                        return result
                    }
                    if (value.length > limit - length) throw Error()
                    result.set(value, length)
                    length += value.length
                }
            } finally { clearTimeout(timer); controller.abort() }
        }
    "#)]
    extern "C" {
        #[wasm_bindgen(catch, js_name = podcastDirectory)]
        async fn fetch(
            url: &str,
            limit: usize,
            controller: &web_sys::AbortController,
        ) -> Result<JsValue, JsValue>;
    }
    struct Guard(web_sys::AbortController);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.abort();
        }
    }
    let guard = Guard(web_sys::AbortController::new().map_err(|_| UNAVAILABLE)?);
    let bytes = fetch(url, MAX_BYTES, &guard.0)
        .await
        .map_err(|_| UNAVAILABLE)?;
    Ok(js_sys::Uint8Array::new(&bytes).to_vec())
}
