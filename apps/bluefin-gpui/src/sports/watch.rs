//! Provider listings never authorize playback or recording. Only the current
//! account's guide can supply those actions. No viewer data goes into links.
use super::*;
use crate::availability::Link;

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
        "prime video" | "amazon prime video" => Some("https://www.primevideo.com/"),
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
        if let Some(url) = provider {
            result.push(Link::listing(&title, "Open provider", url.into()));
        } else if let Some(url) = source {
            result.push(Link::listing(&title, "View game listing", url.into()));
        }
    }
    if nfl {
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
