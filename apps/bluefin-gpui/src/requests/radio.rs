//! Public AM/FM simulcasts. Only the directory is read while browsing.
//! Audio connects on Play and always goes through the shared plan validator.
use super::*;
use bluefin_catalog::free_libraries::{self as free, Request};
use url::Url;

pub(super) const SOURCE: &str = "radio-browser";
pub(super) const TOPICS: &[&str] = &[
    "FM radio",
    "AM radio",
    "Regional stations",
    "Around the world",
    "News",
    "Sports",
    "Talk",
    "Rock",
    "Pop",
    "Jazz",
    "Classical",
    "Country",
    "Electronic",
    "Community",
    "Public radio",
];
const LIMIT: usize = 100;

fn band(name: &str, band: &str) -> bool {
    // Don't treat “Amsterdam”, “Miami”, or a .fm domain as a broadcast band.
    let name = name.to_ascii_uppercase();
    let unit = if band == "FM" { "MHZ" } else { "KHZ" };
    name.split(|ch: char| !ch.is_alphanumeric() && ch != '.')
        .map(|s| s.trim_end_matches('.'))
        .any(|word| {
            word == band
                || word == unit
                || word
                    .strip_suffix(band)
                    .or_else(|| word.strip_suffix(unit))
                    .is_some_and(|n| n.parse::<f32>().is_ok())
                || word
                    .strip_prefix(band)
                    .is_some_and(|n| n.parse::<f32>().is_ok())
        })
}

fn decode(body: &Value, name: &str, offset: u32) -> Result<catalog::Page, String> {
    let rows = body
        .as_array()
        .filter(|rows| rows.len() <= LIMIT)
        .ok_or(open::OFFLINE)?;
    let mut seen = BTreeSet::new();
    let mut stations = Vec::new();
    for row in rows {
        let Some(title) = row["name"].as_str() else {
            continue;
        };
        if (name == "AM radio" && !band(title, "AM")) || (name == "FM radio" && !band(title, "FM"))
        {
            continue;
        }
        let Some(uuid) = row["stationuuid"].as_str() else {
            continue;
        };
        let id = format!("station-{uuid}");
        let Ok(request) = Request::parse(
            &json!({"operation":"freeLibraryPlan","sourceId":SOURCE,"itemId":id,
            "enabled":true,"freeLibrariesEnabled":true,"action":"play"}),
        ) else {
            continue;
        };
        let Ok(plan) = free::remote_response(&request, &Value::Array(vec![row.clone()])) else {
            continue;
        };
        let item = &plan["item"];
        let Some(stream) = plan["streamUrl"].as_str() else {
            continue;
        };
        if bluefin_catalog::external_sources::public_url(stream).is_err()
            || !seen.insert(stream.to_owned())
        {
            continue;
        }
        let field = |k: &str| item[k].as_str().unwrap_or_default().to_owned();
        let mut subtitle = Vec::new();
        for key in ["countrycode", "state", "codec"] {
            if let Some(value) = row[key]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 48 && !s.chars().any(char::is_control))
            {
                subtitle.push(value);
            }
        }
        stations.push(Tile {
            id,
            title: field("title"),
            credit: field("attribution"),
            subtitle: subtitle.join(" · "),
            description: field("description"),
            source: SOURCE.into(),
            source_title: "Radio Browser".into(),
            source_url: field("sourceUrl"),
            category: name.into(),
            preview: None,
            parent: None,
            action: Action::Play,
            shelf: Shelf::Radio,
            plan,
            countries: vec![],
        });
    }
    if matches!(name, "AM radio" | "FM radio") {
        // Put actual carrier frequencies in dial order before directory
        // entries whose name identifies only the band.
        stations.sort_by_cached_key(|t| {
            crate::receiver::frequency(&t.title, name)
                .and_then(|s| s.split_whitespace().next()?.parse::<f32>().ok())
                .map_or(u32::MAX, |v| (v * 100.).round() as u32)
        });
    }
    Ok((
        stations,
        (rows.len() == LIMIT)
            .then(|| offset.checked_add(LIMIT as u32))
            .flatten(),
    ))
}

pub(super) async fn fetch(
    name: &'static str,
    offset: u32,
    country: Option<CountryCode>,
    term: String,
) -> Result<catalog::Page, String> {
    let mut url = Url::parse("https://all.api.radio-browser.info/json/stations/search").unwrap();
    {
        let mut q = url.query_pairs_mut();
        q.extend_pairs([
            ("hidebroken", "true"),
            ("limit", &LIMIT.to_string()),
            ("offset", &offset.to_string()),
            ("order", "votes"),
            ("reverse", "true"),
        ]);
        match name {
            "Station results" => {
                q.append_pair("name", &term);
            }
            "AM radio" | "FM radio" => {
                q.append_pair("name", &name[..2]);
            }
            "Regional stations" => {
                if let Some(code) = country {
                    q.append_pair("countrycode", &code.to_string());
                } else {
                    q.append_pair("tag", "local");
                }
            }
            "Around the world" => {}
            tag => {
                q.append_pair("tag", &tag.to_ascii_lowercase());
            }
        }
    }
    decode(&open::read(url).await?, name, offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broadcast_bands_and_stream_authority() {
        for s in ["WABC-AM", "News 770 AM", "AM910", "980kHz"] {
            assert!(band(s, "AM"));
        }
        for s in ["Amsterdam", "Miami", "Gaming"] {
            assert!(!band(s, "AM"));
        }
        assert!(band("89.1FM", "FM"));
        assert!(!band("Online.fm", "FM"));
        let mut row = json!({"stationuuid":"595687e1-9fa0-49d7-8cb7-d6ed63f6d8b3","name":"AM 790",
            "url_resolved":"https://stream.example.org/live.mp3","codec":"MP3","lastcheckok":1,"countrycode":"US"});
        let (page, next) = decode(&json!([row, row]), "AM radio", 0).unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].action, Action::Play);
        assert_eq!(
            page[0].plan["item"]["permittedActions"],
            json!(["play", "openSource"])
        );
        assert!(next.is_none());
        assert!(decode(&json!([row]), "FM radio", 0).unwrap().0.is_empty());
        for url in [
            "http://stream.example.org/a",
            "https://localhost/a",
            "https://127.0.0.1/a",
            "https://station.example.org/a?token=secret",
        ] {
            row["url_resolved"] = json!(url);
            assert!(decode(&json!([row]), "AM radio", 0).unwrap().0.is_empty());
        }
    }
}
