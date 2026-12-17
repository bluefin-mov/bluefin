//! This transport only accepts a checked track signature. Never send a library
//! request, playback URL, browser filename or account headers to the provider.
use bluefin_catalog::lyrics::{self, LyricsRequest, LyricsResponse, LyricsStatus, RESPONSE_LIMIT};
use url::Url;
use uuid::Uuid;

const UNAVAILABLE: &str = "Couldn’t reach LRCLIB. Try again later.";
const BUSY: &str = "LRCLIB is busy. Try again later.";
const INVALID: &str = "LRCLIB returned unreadable lyrics.";

pub(super) fn signature(
    title: &str,
    artist: &str,
    album: &str,
    duration: f64,
) -> Option<LyricsRequest> {
    let track = LyricsRequest {
        title: title.trim().into(),
        artist: artist.trim().into(),
        album: (!album.trim().is_empty()).then(|| album.trim().into()),
        duration_seconds: Some(duration),
    };
    track.validate().ok()?;
    for field in [&track.title, &track.artist]
        .into_iter()
        .chain(&track.album)
    {
        if !field.chars().any(char::is_alphanumeric)
            || field.contains(['\\', '\0'])
            || field.starts_with('/')
            || field.contains("://")
            || field.contains("api_key=")
        {
            return None;
        }
    }
    if [
        "unknown artist",
        "various artists",
        "unknown",
        "on this device",
        "audio",
    ]
    .iter()
    .any(|v| track.artist.eq_ignore_ascii_case(v))
        || ["unknown", "untitled", "unknown title"]
            .iter()
            .any(|v| track.title.eq_ignore_ascii_case(v))
    {
        return None;
    }
    Some(track)
}

fn endpoint(track: &LyricsRequest) -> Option<Url> {
    let mut url = Url::parse("https://lrclib.net/api/get").ok()?;
    url.query_pairs_mut()
        .append_pair("track_name", &track.title)
        .append_pair("artist_name", &track.artist)
        .append_pair("duration", &track.duration_seconds?.to_string());
    if let Some(album) = &track.album {
        url.query_pairs_mut().append_pair("album_name", album);
    }
    Some(url)
}

enum Reply {
    Missing,
    Busy(String),
    Record(Vec<u8>),
}

fn cooldown(header: &str, now: i64, random: u8) -> i64 {
    let header = header.trim();
    let delay = header
        .parse::<i64>()
        .ok()
        .map(|s| s.saturating_mul(1000))
        .or_else(|| {
            chrono::DateTime::parse_from_rfc2822(header)
                .ok()
                .map(|t| t.timestamp_millis().saturating_sub(now))
        })
        .unwrap_or(60_000)
        .max(1000);
    let jitter = delay.min(60_000) * i64::from(random) / 1024;
    now.saturating_add(delay).saturating_add(jitter)
}

pub(super) async fn lookup(track: LyricsRequest) -> Result<LyricsResponse, String> {
    // Across all windows, allow one in flight and respect Retry-After even
    // when the user skips tracks. Never queue a background catalog scan.
    static NEXT: futures_util::lock::Mutex<i64> = futures_util::lock::Mutex::new(0);
    let mut next = NEXT.try_lock().ok_or(BUSY)?;
    let now = chrono::Utc::now().timestamp_millis();
    if now < *next {
        return Err(BUSY.into());
    }
    *next = now + 750;
    match fetch(endpoint(&track).ok_or(INVALID)?).await? {
        Reply::Missing => Ok(LyricsResponse::absent(LyricsStatus::NotFound)),
        Reply::Busy(retry) => {
            *next = cooldown(
                &retry,
                chrono::Utc::now().timestamp_millis(),
                Uuid::new_v4().as_bytes()[0],
            );
            Err(BUSY.into())
        }
        Reply::Record(bytes) => lyrics::parse_response(&track, &bytes).map_err(|_| INVALID.into()),
    }
}

#[cfg(not(target_family = "wasm"))]
async fn fetch(url: Url) -> Result<Reply, &'static str> {
    // The shared HTTP client disables proxies and redirects. Credentials
    // are only attached by protocol::request, which is deliberately bypassed.
    let mut response = bluefin_universal::protocol::client()
        .get(url)
        .timeout(std::time::Duration::from_secs(12))
        .header("User-Agent", "Bluefin/0.1.0 (https://bluefin.mov)")
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    let header = |name| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
    };
    match response.status().as_u16() {
        404 => return Ok(Reply::Missing),
        429 | 503 => return Ok(Reply::Busy(header("Retry-After").into())),
        200 => (),
        _ => return Err(UNAVAILABLE),
    }
    if !header("Content-Type")
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .eq_ignore_ascii_case("application/json")
        || response
            .content_length()
            .is_some_and(|size| size > RESPONSE_LIMIT as u64)
    {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if chunk.len() > RESPONSE_LIMIT - bytes.len() {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Reply::Record(bytes))
}

#[cfg(target_family = "wasm")]
async fn fetch(url: Url) -> Result<Reply, &'static str> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(module = "/lyrics.js")]
    extern "C" {
        #[wasm_bindgen(catch, js_name = fetchLyrics)]
        async fn read(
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
    let result = read(url.as_str(), RESPONSE_LIMIT, &guard.0)
        .await
        .map_err(|_| UNAVAILABLE)?;
    if result.is_null() {
        Ok(Reply::Missing)
    } else if let Some(retry) = result.as_string() {
        Ok(Reply::Busy(retry))
    } else {
        Ok(Reply::Record(js_sys::Uint8Array::new(&result).to_vec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_recording_metadata_enters_the_fixed_provider_query() {
        let track = signature("A & B", "AC/DC", "Live", 100.25).unwrap();
        assert_eq!(
            endpoint(&track).unwrap().as_str(),
            "https://lrclib.net/api/get?track_name=A+%26+B&artist_name=AC%2FDC&duration=100.25&album_name=Live"
        );
        for (title, artist, duration) in [
            ("Demo", "On this device", 120.),
            ("/private/audio", "Artist", 120.),
            ("https://example.invalid/title", "Artist", 120.),
            (r"C:\private", "Artist", 120.),
            ("Demo", "", 120.),
            ("Demo", "Artist", 0.),
            ("Demo", "Artist", f64::NAN),
        ] {
            assert!(signature(title, artist, "", duration).is_none());
        }
    }

    #[test]
    fn retry_dates_and_delays_are_respected() {
        assert_eq!(cooldown("120", 10, 0), 120010);
        assert_eq!(cooldown("Thu, 01 Jan 1970 00:01:00 GMT", 10, 0), 60000);
        assert_eq!(cooldown("", 10, 0), 60010);
        assert!((60010..75010).contains(&cooldown("60", 10, 255)));
    }
}
