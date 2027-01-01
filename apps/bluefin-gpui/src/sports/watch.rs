//! Provider listings never authorize playback or recording. Only the current
//! account's guide can supply those actions. No viewer data goes into links.
use super::*;
use crate::availability::Link;

/// A schedule is not reception evidence. Honor explicit health metadata and
/// retain the legacy signal marker until all connected guide hosts send it.
pub(crate) fn unavailable(tile: &Tile) -> Option<&'static str> {
    if !matches!(tile.category.as_str(), "Program" | "LiveTvProgram" | "TvChannel" | "LiveTvChannel") {
        return None;
    }
    signal_notice(tile.plan["signalState"].as_str(), [tile.title.as_str(), tile.subtitle.as_str()])
}

pub(crate) fn signal_notice<'a>(
    state: Option<&str>,
    labels: impl IntoIterator<Item = &'a str>,
) -> Option<&'static str> {
    match state.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "pending" | "checking" => return Some("Checking for signal · Playback is not available yet."),
        "unavailable" | "offline" | "failed" => return Some("Signal unavailable · Playback is not available."),
        _ => {}
    }
    bluefin_contract::sports::SignalState::from_labels(labels)
        .map(|state| match state {
            bluefin_contract::sports::SignalState::Pending => "Checking for signal · Playback is not available yet.",
            bluefin_contract::sports::SignalState::Unavailable => "Signal unavailable · Playback is not available.",
        })
}

pub(super) const PRIME_TWITCH: &str = "https://www.twitch.tv/primevideo";

pub(super) fn verified(tile: &Tile, now: i64) -> bool {
    tile.plan["verifiedUntil"].as_i64().is_some_and(|until| {
        until > now && until <= now.saturating_add(180) && unavailable(tile).is_none()
    })
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/site/sports-player.js")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(catch, js_name = openPrimeFootball)]
    fn open_prime_football() -> std::result::Result<bool, wasm_bindgen::JsValue>;
}

pub(super) fn open_embedded(_url: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    if _url == PRIME_TWITCH {
        return open_prime_football().unwrap_or(false);
    }
    false
}

const NFL_GUIDE: &str = "https://www.nfl.com/ways-to-watch";

fn destination(name: &str, nfl: bool) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "nfl net" | "nfl network" => Some("https://www.nfl.com/network/watch/how-to-watch"),
        "fox" | "fox sports" | "fs1" | "fs2" | "fox deportes" => {
            Some("https://www.foxsports.com/live")
        }
        "cbs" if nfl => Some("https://www.paramountplus.com/shows/nfl-on-cbs/"),
        "nbc" | "nbc sports" => Some("https://www.nbcsports.com/watch"),
        "abc" | "espn" | "espn2" | "espnu" | "espn+" | "espn deportes" | "espnews"
        | "sec network" | "acc network" => Some("https://www.espn.com/watch/"),
        "netflix" => Some("https://www.netflix.com/"),
        "prime video" | "amazon prime video" | "amazon prime" | "primevideo" if nfl => {
            Some("https://www.amazon.com/salp/tnf")
        }
        "prime video" | "amazon prime video" | "amazon prime" | "primevideo" => Some("https://www.primevideo.com/"),
        "peacock" => Some("https://www.peacocktv.com/sports"),
        "paramount+" => Some("https://www.paramountplus.com/live-tv/"),
        "apple tv" | "apple tv+" | "mls season pass" => Some("https://tv.apple.com/"),
        _ => None,
    }
}

// The adapter has already checked the event link. Recheck the identity
// and path here as the same renderer can also receive a detached response.
fn listing(base: &Value) -> Option<&str> {
    let event = &base["event"];
    let id = text(event, "id");
    let link = text(event, "sourceUrl");
    let path = link.strip_prefix("https://www.espn.com/")?;
    if id.is_empty()
        || id.len() > 20
        || !id.bytes().all(|b| b.is_ascii_digit())
        || link.len() > 1024
    {
        return None;
    }
    if path == format!("golf/leaderboard?tournamentId={id}") {
        return Some(link);
    }
    if path.contains("..")
        || path.contains("//")
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b))
    {
        return None;
    }
    let segments: Vec<_> = path.split('/').collect();
    segments
        .windows(2)
        .any(|pair| matches!(pair[0], "gameId" | "eventId" | "id") && pair[1] == id)
        .then_some(link)
}

pub(super) fn links(base: &Value, country: Option<&str>) -> Vec<Link> {
    let nfl = base["competition"]["id"] == "espn:football:nfl";
    let source = listing(base);
    let mut result = Vec::new();
    let offers = list(&base["coverage"], "offers");
    let mut seen = std::collections::HashSet::new();
    let mut us_prime = false;
    // Prefer the detailed listing to the duplicate name in the TV summary.
    let mut sorted: Vec<_> = offers.iter().collect();
    sorted.sort_by_key(|o| {
        let code = text(o, "reportedCountry");
        (
            match country {
                Some(c) if code == c => 0,
                _ if code.is_empty() => 1,
                _ => 2,
            },
            text(o, "medium") == "unknown",
        )
    });
    for offer in sorted {
        let name = text(offer, "broadcaster").trim();
        let code = text(offer, "reportedCountry");
        let medium = text(offer, "medium");
        if name.is_empty()
            || (code.is_empty()
                && medium == "unknown"
                && offers.iter().any(|other| {
                    text(other, "broadcaster").eq_ignore_ascii_case(name)
                        && (!text(other, "reportedCountry").is_empty()
                            || text(other, "medium") != "unknown")
                }))
        {
            continue;
        }
        let market = text(offer, "market");
        let language = text(offer, "language");
        if !seen.insert((name.to_ascii_lowercase(), code, market, medium, language)) {
            continue;
        }
        let outside = !code.is_empty() && country.is_some_and(|c| c != code);
        let mut labels = vec![name];
        if outside {
            labels.push("Other region");
        }
        for detail in [code, market, medium, language] {
            if !detail.is_empty() && detail != "unknown" {
                labels.push(detail);
            }
        }
        let title = labels.join(" · ");
        let provider = if code.is_empty() || code == "US" {
            destination(name, nfl)
        } else {
            None
        };
        // Reconstruct the destination from the event. A detached response
        // cannot redirect the viewer with a URL copied from a different game.
        if nfl && code == "US" && provider == Some("https://www.amazon.com/salp/tnf") {
            us_prime = true;
            if let Some(url) = bluefin_catalog::sports::provider_event_page(
                "nfl", text(&base["event"], "id"), name, Some(code)
            ) {
                if !result.iter().any(|row: &Link| row.url == url) {
                    result.push(Link::listing(&title, "Open game on Prime Video", url));
                }
                continue;
            }
        }
        if let Some(url) = provider {
            result.push(Link::listing(&title, "Open provider", url.into()));
        } else if let Some(url) = source {
            result.push(Link::listing(&title, "View game listing", url.into()));
        }
    }
    if nfl {
        if country.is_none_or(|c| c == "US")
            && us_prime
            && base["stale"] != true
            && matches!(base["contest"]["status"]["state"].as_str()
                .or_else(|| base["event"]["status"]["state"].as_str()), Some("in" | "live" | "in_progress"))
        {
            result.push(Link::listing("Prime Video on Twitch", "Open on Twitch", PRIME_TWITCH.into()));
        }
        result.push(Link::listing(
            "NFL local TV & streaming",
            "Check by ZIP code",
            NFL_GUIDE.into(),
        ));
    }
    if let Some(url) = source
        && !result.iter().any(|row| row.url == url)
    {
        result.push(Link::listing("ESPN", "View game listing", url.into()));
    }
    result
}

#[test]
fn provider_and_event_links_are_distinct_and_never_export_private_urls() {
    let event = "https://www.espn.com/nfl/game/_/gameId/123";
    let mut b = json!({"event":{"id":"123","sourceUrl":event},"competition":{"id":"espn:football:nfl"},
        "coverage":{"offers":[{"broadcaster":"FOX","medium":"unknown"},
        {"broadcaster":"Local","reportedCountry":"CA","sourceUrl":"https://invalid.example/"},
        {"broadcaster":"FOX","reportedCountry":"US","medium":"television","market":"Regional"}]}});
    let rows = links(&b, Some("US"));
    assert_eq!(rows.len(), 3);
    assert!(rows[0].name.contains("US · Regional"));
    assert_eq!(rows[0].action, "Open provider");
    assert!(rows[1].name.contains("Other region"));
    assert_eq!(rows[1].url, event);
    assert_eq!(rows[2].url, NFL_GUIDE);
    for invalid in [
        "https://www.espn.com/nfl/game/_/gameId/124",
        "https://www.espn.com/nfl/game/_/gameId/123?token=a",
        "https://www.espn.com.invalid.example/nfl/game/_/gameId/123",
    ] {
        b["event"]["sourceUrl"] = json!(invalid);
        assert!(listing(&b).is_none());
    }
}

#[test]
fn signal_state_blocks_placeholders_without_requiring_playback_verification() {
    let item = bluefin_universal::protocol::Item {
        id: uuid::Uuid::from_u128(80), kind: "Program".into(),
        name: "Blue Lake at Red City".into(),
        channel_id: Some(uuid::Uuid::from_u128(81)),
        ..Default::default()
    };
    let mut tile = instance::tile(&item, String::new(), Shelf::Sports, None).unwrap();
    assert!(unavailable(&tile).is_none());
    assert!(!verified(&tile, 100));
    tile.plan["verifiedUntil"] = json!(200);
    assert!(verified(&tile, 100));
    assert!(!verified(&tile, 200));
    assert!(!verified(&tile, 19));
    for state in ["pending", "checking", "unavailable", "offline", "failed"] {
        tile.plan["signalState"] = json!(state);
        assert!(unavailable(&tile).is_some(), "{state}");
        assert!(!verified(&tile, 100));
    }
    tile.plan = Value::Null;
    tile.subtitle = "Local channel · Checking for signal".into();
    assert!(unavailable(&tile).is_some());
    tile.subtitle = "Local channel · Signal unavailable".into();
    assert!(unavailable(&tile).is_some());
    tile.plan["signalState"] = json!("available");
    assert!(unavailable(&tile).is_some());
    tile.subtitle = "Regional".into();
    assert!(unavailable(&tile).is_none());
    tile.plan["signalState"] = json!("unknown");
    tile.subtitle = "Local channel".into();
    assert!(unavailable(&tile).is_none());
}

#[test]
fn prime_football_is_a_provider_option_and_cannot_attest_tuner_playback() {
    let mut data = json!({"competition":{"id":"espn:football:nfl"},
        "coverage":{"offers":[{"broadcaster":"Prime Video","reportedCountry":"US"}]}});
    let count = |base: &Value, country| links(base, Some(country)).iter()
        .filter(|l| l.url == PRIME_TWITCH).count();
    assert_eq!(count(&data, "US"), 0);
    data["event"] = json!({"id":"401873156"});
    data["coverage"]["offers"][0]["watchUrl"] = json!("https://example.test/other");
    data["contest"]["status"]["state"] = json!("in");
    let rows = links(&data, Some("US"));
    assert_eq!(rows[0].url, "https://www.amazon.com/gp/video/detail/B0GYHYM912");
    assert_eq!(count(&data, "US"), 1);
    data["stale"] = json!(true);
    assert_eq!(count(&data, "US"), 0);
    data["stale"] = json!(false);
    assert_eq!(count(&data, "CA"), 0);
    data["contest"]["status"]["state"] = json!("post");
    assert_eq!(count(&data, "US"), 0);
    data["contest"]["status"]["state"] = json!("in");
    data["competition"]["id"] = json!("espn:basketball:nba");
    assert_eq!(count(&data, "US"), 0);
}
