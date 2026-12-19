//! Store metadata only. Never follow a feed, sample, media or destination URL
//! from a result.
use super::{Action, Shelf, Tile, editions};
use serde_json::Value;
use url::Url;

pub(crate) const BOOKS: &str = "apple-books";
const INVALID: &str = "The store returned an invalid page.";

pub(crate) fn url(shelf: Shelf, term: &str, country: &str, limit: usize) -> Result<Url, String> {
    let media = match shelf {
        Shelf::Books => "ebook",
        Shelf::Audiobooks => "audiobook",
        _ => return Err(INVALID.into()),
    };
    let mut url = Url::parse("https://itunes.apple.com/search").map_err(|_| INVALID)?;
    url.query_pairs_mut()
        .append_pair("term", term)
        .append_pair("country", country)
        .append_pair("media", media)
        .append_pair("entity", media)
        .append_pair("explicit", "No")
        .append_pair("limit", &limit.to_string());
    Ok(url)
}

// Apple's documented limit is a result window, not a page number. Increase
// the window on More and merge by ID. The store can return slightly more or
// fewer entries than requested, including duplicate works.
pub(crate) fn page(
    shelf: Shelf,
    country: &str,
    limit: usize,
    body: &Value,
) -> Result<(Vec<Tile>, Option<usize>), String> {
    let entries = body["results"]
        .as_array()
        .filter(|entries| {
            entries.len() <= 300 && body["resultCount"].as_u64() == Some(entries.len() as u64)
        })
        .ok_or(INVALID)?;
    let rows = entries
        .iter()
        .filter_map(|e| tile(shelf, country, e))
        .take(200)
        .collect();
    let next = (limit < 200 && entries.len() * 4 >= limit * 3).then(|| (limit * 2).min(200));
    Ok((rows, next))
}

fn text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control))
}

// Descriptions may contain simple formatting. Render them as plain text.
fn summary(value: &str) -> String {
    let mut tag = false;
    let mut out = String::new();
    for c in value.chars().take(8192) {
        match c {
            '<' => {
                tag = true;
                out.push(' ');
            }
            '>' => tag = false,
            _ if !tag && (!c.is_control() || c.is_whitespace()) => out.push(c),
            _ => (),
        }
    }
    out.replace("&#xa0;", " ")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(4096)
        .collect()
}

fn artwork(raw: &str) -> Option<String> {
    // Check raw bytes before URL parsing can normalize separators, traversal,
    // ports or credentials. Only Apple thumbnail renditions are images.
    let (host, path) = raw.strip_prefix("https://")?.split_once("/image/thumb/")?;
    if !matches!(
        host,
        "is1-ssl.mzstatic.com"
            | "is2-ssl.mzstatic.com"
            | "is3-ssl.mzstatic.com"
            | "is4-ssl.mzstatic.com"
            | "is5-ssl.mzstatic.com"
    ) || path.len() > 1024
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
        || path.split('/').any(|s| matches!(s, "" | "." | ".."))
        || !matches!(path.rsplit('/').next()?, "100x100bb.jpg" | "600x600bb.jpg")
    {
        return None;
    }
    // A 100 px storefront thumbnail is visibly soft even on a phone.
    // Request the same approved cover at shelf resolution.
    Some(match raw.strip_suffix("/100x100bb.jpg") {
        Some(base) => format!("{base}/600x600bb.jpg"),
        None => raw.to_owned(),
    })
}

// The storefront returns Erotica (10043) and Erotic Romance (10056)
// even with explicit=No. Check every genre, including localized listings.
fn mature(entry: &Value) -> bool {
    let genre = |v: &Value| {
        matches!(v.as_str(), Some("10043" | "10056")) || matches!(v.as_u64(), Some(10043 | 10056))
    };
    genre(&entry["primaryGenreId"])
        || entry["genreIds"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(genre))
        || text(&entry["primaryGenreName"]).is_some_and(editions::mature_label)
        || entry["genres"]
            .as_array()
            .is_some_and(|names| names.iter().filter_map(text).any(editions::mature_label))
        || [
            "trackExplicitness",
            "collectionExplicitness",
            "contentAdvisoryRating",
        ]
        .iter()
        .any(|key| text(&entry[*key]).is_some_and(|v| v.eq_ignore_ascii_case("explicit")))
        || entry["isExplicit"] == true
}

pub(crate) fn tile(shelf: Shelf, country: &str, entry: &Value) -> Option<Tile> {
    let (id, title, path) = match shelf {
        Shelf::Books if entry["kind"] == "ebook" => {
            (&entry["trackId"], &entry["trackName"], "book")
        }
        Shelf::Audiobooks if entry["wrapperType"] == "audiobook" => (
            &entry["collectionId"],
            &entry["collectionName"],
            "audiobook",
        ),
        _ => return None,
    };
    let id = id
        .as_u64()
        .filter(|n| (1..10_000_000_000_000_000).contains(n))?;
    let title = text(title)?;
    let creator = text(&entry["artistName"])?;
    let (source, source_title, domain, key, category) = match shelf {
        Shelf::Books => (BOOKS, "Apple Books", "books", "ebook", "Text"),
        Shelf::Audiobooks => (BOOKS, "Apple Books", "books", "audiobook", "Audiobooks"),
        _ => return None,
    };
    let source_url = format!(
        "https://{domain}.apple.com/{}/{path}/id{id}",
        country.to_ascii_lowercase()
    );
    let mut metadata = vec![
        match shelf {
            Shelf::Books => "Book",
            Shelf::Audiobooks => "Audiobook",
            _ => return None,
        }
        .to_owned(),
    ];
    if let Some(genre) = text(&entry["primaryGenreName"]).or_else(|| text(&entry["genres"][0]))
        && genre != category
    {
        metadata.push(genre.to_owned());
    }
    if let Some(date) =
        text(&entry["releaseDate"]).and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    {
        metadata.push(date.format("%Y").to_string());
    }
    if let Some(currency) = entry["currency"]
        .as_str()
        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
        && let Some(amount) = entry[if shelf == Shelf::Books {
            "price"
        } else {
            "collectionPrice"
        }]
        .as_f64()
        .filter(|n| (0.0..=1000000.).contains(n))
        && let Ok(market) = bluefin_catalog::CountryCode::parse(country)
    {
        metadata.push(format!("{market} · {currency} {amount}"));
    }
    let mut description = metadata.join(" · ");
    let body = summary(entry["description"].as_str().unwrap_or_default());
    if !body.is_empty() {
        description.push_str("\n\n");
        description.push_str(&body);
    }
    Some(Tile {
        id: format!("{key}-{id}"),
        shelf,
        title: title.into(),
        subtitle: creator.into(),
        description,
        source: source.into(),
        source_title: source_title.into(),
        category: if mature(entry) || editions::mature_copy(title, &body) {
            editions::MATURE
        } else {
            category
        }
        .into(),
        credit: format!("{creator} · Listed on {source_title}"),
        source_url,
        preview: ["artworkUrl600", "artworkUrl100"]
            .into_iter()
            .find_map(|key| artwork(entry[key].as_str()?)),
        parent: None,
        action: Action::Open,
        countries: vec![],
        plan: Value::Null,
    })
}
