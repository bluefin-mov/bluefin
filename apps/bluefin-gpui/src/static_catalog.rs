//! Static-host public reads. Use the same admission, territory, resource and
//! normalization rules as the server, with browser CORS and no credential relay.
use bluefin_catalog::public_live_guide as guide;
use bluefin_catalog::{
    archive_cover, free_libraries as free, public_live_directory as directory, public_resources,
    sports,
};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};
use web_sys::AbortSignal;

use super::{bytes, encode, read_json};

async fn library(input: &Value, signal: &AbortSignal) -> Result<Value, String> {
    let request = free::Request::parse(input)?;
    if let Some(local) = free::local_response(&request)? {
        return Ok(local);
    }
    let url = free::provider_url(&request)?;
    let body = read_json(url.as_str(), free::MAX_BODY_BYTES, signal).await?;
    Ok(free::remote_response(&request, &body)?)
}

thread_local! {
    static DIRECTORY: RefCell<Option<(f64, Rc<directory::Catalog>)>> = const { RefCell::new(None) };
}

async fn directory_catalog(signal: &AbortSignal) -> Result<Rc<directory::Catalog>, String> {
    let now = js_sys::Date::now();
    if let Some(reply) = DIRECTORY.with_borrow(|cache| {
        cache
            .as_ref()
            .filter(|(at, _)| (0.0..300_000.0).contains(&(now - at)))
            .map(|(_, catalog)| Rc::clone(catalog))
    }) {
        return Ok(reply);
    }
    let get = |name: &'static str, limit| async move {
        read_json(
            &format!("https://iptv-org.github.io/api/{name}.json"),
            limit,
            signal,
        )
        .await
    };
    const MIB: usize = 1024 * 1024;
    let blocked = get("blocklist", MIB).await?;
    let (channels, streams, logos, countries) = futures_util::join!(
        get("channels", 12 * MIB),
        get("streams", 12 * MIB),
        get("logos", 12 * MIB),
        get("countries", MIB)
    );
    let catalog = directory::from_upstream_with_metadata(
        &channels?,
        &streams?,
        &blocked,
        &logos.unwrap_or_default(),
        &countries.unwrap_or_default(),
    )?;
    let catalog = Rc::new(catalog);
    DIRECTORY.set(Some((now, catalog.clone())));
    Ok(catalog)
}

async fn channels(input: &Value, signal: &AbortSignal) -> Result<Value, String> {
    let request = directory::Request::parse(input)?;
    Ok(directory_catalog(signal).await?.respond(&request)?)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Feed {
    Ebs,
    Plus,
    Plex,
    Pluto,
}

type CachedGuide = (f64, Option<Rc<guide::Listings>>);
thread_local! {
    static GUIDES: RefCell<[Option<CachedGuide>; 4]> = const { RefCell::new([const { None }; 4]) };
}

impl Feed {
    async fn load(self, signal: &AbortSignal) -> Result<guide::Listings, String> {
        const MIB: usize = 1024 * 1024;
        let now = Utc::now();
        let (site, service) = match self {
            Self::Ebs | Self::Plus => {
                let (code, name) = if self == Self::Ebs {
                    ("EBS", "EBS")
                } else {
                    ("EBSPLUS", "EBS+")
                };
                let from = (now - Duration::hours(12)).format("%Y%m%d");
                let to = (now + Duration::hours(24)).format("%Y%m%d");
                let url = format!(
                    "https://8hwk2cyeyb.execute-api.eu-west-1.amazonaws.com/parrotfish-prod/ebs/grid?channelName={code}&dateFrom={from}&dateTo={to}"
                );
                return Ok(guide::Listings::grid(
                    &read_json(&url, 8 * MIB, signal).await?,
                    name,
                    now,
                )?);
            }
            Self::Plex => ("plex.tv", "Plex"),
            Self::Pluto => ("pluto.tv", "PlutoTV"),
        };
        // The native aggregate does not grant browser CORS. Fetch the publishers'
        // own XMLTV files and IPTV.org's exact US feed mappings directly.
        let map = format!(
            "https://raw.githubusercontent.com/iptv-org/epg/master/sites/{site}/{site}_us.channels.xml"
        );
        let xml = format!(
            "https://raw.githubusercontent.com/matthuisman/i.mjh.nz/master/{service}/us.xml.gz"
        );
        let ((mapping, _), (data, _)) =
            futures_util::try_join!(bytes(&map, MIB, signal), bytes(&xml, 6 * MIB, signal))?;
        Ok(guide::Listings::us_xmltv(
            &mapping,
            &data,
            self == Self::Plex,
            now,
        )?)
    }

    async fn get(self, needed: bool, signal: &AbortSignal) -> Option<Rc<guide::Listings>> {
        if !needed || signal.aborted() {
            return None;
        }
        let now = js_sys::Date::now();
        if let Some(cached) = GUIDES.with_borrow(|cache| {
            cache[self as usize]
                .as_ref()
                .filter(|(at, rows)| {
                    let ttl = if rows.is_some() { 300_000.0 } else { 45_000.0 };
                    (0.0..ttl).contains(&(now - at))
                })
                .map(|(_, rows)| rows.clone())
        }) {
            return cached;
        }
        let rows = self.load(signal).await.ok().map(Rc::new);
        if !signal.aborted() {
            GUIDES.with_borrow_mut(|cache| cache[self as usize] = Some((now, rows.clone())));
        }
        rows
    }
}

async fn live_guide(input: &Value, signal: &AbortSignal) -> Result<Value, String> {
    let ids = guide::validate(input)?;
    let catalog = if ids.iter().any(|id| directory::valid_id(id)) {
        directory_catalog(signal).await.ok()
    } else {
        None
    };
    let mut unavailable = Vec::new();
    let mut keys = Vec::new();
    for id in ids {
        if let Some(key) = guide::key(&id, catalog.as_deref()) {
            keys.push((id, key));
        } else if catalog.is_none() && directory::valid_id(&id) {
            unavailable.push(id);
        }
    }
    let directory = keys.iter().any(|(_, k)| !matches!(*k, "EBS" | "EBS+"));
    let (ebs, plus, plex, pluto) = futures_util::join!(
        Feed::Ebs.get(keys.iter().any(|(_, k)| *k == "EBS"), signal),
        Feed::Plus.get(keys.iter().any(|(_, k)| *k == "EBS+"), signal),
        Feed::Plex.get(directory, signal),
        Feed::Pluto.get(directory, signal),
    );
    let now = Utc::now();
    let mut programs = Vec::new();
    for (id, key) in keys {
        let mut sources = match key {
            "EBS" => [ebs.as_deref(), None],
            "EBS+" => [plus.as_deref(), None],
            _ => [plex.as_deref(), pluto.as_deref()],
        };
        if sources.iter().all(Option::is_none) {
            unavailable.push(id);
        } else {
            // Keep a single provider's timeline, preferring one that covers now.
            sources.sort_by_key(|s| !s.is_some_and(|feed| feed.airing(key, now)));
            for source in sources.into_iter().flatten() {
                if source.append(&id, key, now, &mut programs) {
                    break;
                }
            }
        }
    }
    Ok(json!({"programs":programs, "unavailableChannelIds":unavailable}))
}

const COVER_LIMIT: usize = 256 * 1024;

// Archive's services/img and __ia_thumb.jpg omit CORS. The same item's
// public JPEGs on its named file server support anonymous browser reads.
fn archive_jpeg(id: &str, item: &Value) -> Result<String, String> {
    let unavailable = "No browser-readable cover for this edition.";
    let meta = &item["metadata"];
    let public = |row: &Value| {
        ["access-restricted-item", "is_dark", "private"]
            .iter()
            .all(|key| row.get(*key).is_none_or(|v| v == false || v == "false"))
    };
    if meta["identifier"] != id || !public(meta) || !public(item) {
        return Err(unavailable.into());
    }
    let server = item["server"]
        .as_str()
        .filter(|host| {
            host.ends_with(".archive.org")
                && host.split('.').all(|part| {
                    !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        })
        .ok_or(unavailable)?;
    let dir = item["dir"]
        .as_str()
        .filter(|path| {
            path.strip_prefix('/')
                .and_then(|s| s.strip_suffix(&format!("/items/{id}")))
                .is_some_and(|disk| !disk.is_empty() && disk.bytes().all(|b| b.is_ascii_digit()))
        })
        .ok_or(unavailable)?;
    let files = item["files"]
        .as_array()
        .filter(|xs| xs.len() <= 2000)
        .ok_or(unavailable)?;
    let librivox = meta["mediatype"] == "audio"
        && (meta["collection"] == "librivoxaudio"
            || meta["collection"]
                .as_array()
                .is_some_and(|xs| xs.iter().any(|c| c == "librivoxaudio")));
    // LibriVox normally supplies a single jacket plus a lower-quality
    // _thumb derivative. Never guess among photos in a multi-image item.
    let mut jackets = files.iter().filter(|f| f["format"] == "JPEG");
    let jacket = jackets
        .next()
        .filter(|f| librivox && public(f) && jackets.next().is_none())
        .and_then(|f| f["name"].as_str()?.rsplit_once('.').map(|(base, _)| base));
    let (_, _, name) = files
        .iter()
        .filter(|file| public(file))
        .filter_map(|file| {
            let name = file["name"].as_str()?;
            if name.len() > 180
                || name.contains("..")
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._- ".contains(&b))
            {
                return None;
            }
            let lower = name.to_ascii_lowercase();
            let stem = lower
                .strip_suffix(".jpg")
                .or_else(|| lower.strip_suffix(".jpeg"))?;
            // Last resort for public books with only an Archive item image.
            // Continue to prioritize the explicitly identified jacket.
            let book_tile = meta["mediatype"] == "texts" && stem == "__ia_thumb";
            let thumbnail = stem.ends_with("_thumb");
            let base = stem.strip_suffix("_thumb").unwrap_or(stem);
            let explicit = file["format"] == "Item Image"
                || base.eq_ignore_ascii_case(id)
                || matches!(base, "cover" | "front" | "frontcover" | "front_cover")
                || base.ends_with("_cover")
                || base.ends_with("-cover");
            if !book_tile
                && !explicit
                && !jacket.is_some_and(|stem| stem.eq_ignore_ascii_case(base))
            {
                return None;
            }
            if let Some(size) = file.get("size") {
                let bytes = size.as_u64().or_else(|| size.as_str()?.parse().ok())?;
                if !(1..=COVER_LIMIT as u64).contains(&bytes) {
                    return None;
                }
            }
            Some((!explicit, thumbnail, name))
        })
        .min()
        .ok_or(unavailable)?;
    Ok(format!(
        "https://{server}{dir}/{}",
        name.replace(' ', "%20")
    ))
}

pub(crate) async fn public_read(input: &Value, signal: &AbortSignal) -> Result<Value, String> {
    match input["operation"].as_str().unwrap_or_default() {
        "freeLibraryResource" => {
            let request = public_resources::Request::parse(input)?;
            let plan = library(request.plan_input(), signal).await?;
            let selection = public_resources::Selection::from_plan(request, &plan)?;
            let edition = (input["sourceId"] == "gutenberg"
                && input["country"] == "US"
                && selection.mime() == "text/plain"
                && web_sys::window().is_some_and(|w| {
                    matches!(
                        w.location().origin().as_deref(),
                        Ok("https://bluefin.mov" | "http://127.0.0.1:48327")
                    )
                }))
            .then_some(&input["itemId"])
            .and_then(Value::as_str)
            .and_then(|id| {
                id.strip_prefix("book-")
                    .or_else(|| id.strip_prefix("ebook-"))
            })
            .filter(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
            .map(|number| format!("https://bluefin.mov/catalog/books/{number}"));
            let url = edition.as_deref().unwrap_or_else(|| selection.url());
            let (body, mime) = bytes(url, selection.max_bytes(), signal).await?;
            Ok(selection.complete(&body, &mime)?)
        }
        "freeLibraryCover" => {
            let id = archive_cover::work(input)?;
            let url = if input["sourceId"] == "gutenberg" {
                if web_sys::window().is_some_and(|w| {
                    matches!(
                        w.location().origin().as_deref(),
                        Ok("https://bluefin.mov" | "http://127.0.0.1:48327")
                    )
                }) {
                    format!("https://bluefin.mov/catalog/books/{id}/thumbnail")
                } else {
                    format!("https://www.gutenberg.org/cache/epub/{id}/pg{id}.cover.medium.jpg")
                }
            } else {
                let meta = read_json(
                    &format!("https://archive.org/metadata/{id}"),
                    1024 * 1024,
                    signal,
                )
                .await?;
                archive_jpeg(id, &meta)?
            };
            let (data, mime) = bytes(&url, COVER_LIMIT, signal).await?;
            if mime != "image/jpeg" {
                return Err("The publisher returned an invalid cover.".into());
            }
            let result = json!({"schema":1, "itemId":input["itemId"], "jpeg":encode(&data)});
            archive_cover::decode(input, &result)?;
            Ok(result)
        }
        "publicLiveGuide" => live_guide(input, signal).await,
        "publicLiveDirectoryBrowse" | "publicLiveDirectoryPlan" => channels(input, signal).await,
        operation if operation.starts_with("publicSports") => {
            let route = sports::prepare(input)?;
            // ESPN's browser endpoint accepts anonymous CORS reads for the same
            // scoreboard and event routes. Keep Rust's admission and byte limits.
            let url = route["url"].as_str().ok_or("Invalid sports route")?;
            let web;
            let url = if let Some(path) = url.strip_prefix("https://site.api.espn.com/apis/") {
                let locale = if path.contains("/teams?") {
                    "&lang=en&region=us"
                } else {
                    ""
                };
                web = format!("https://site.web.api.espn.com/apis/{path}{locale}");
                web.as_str()
            } else {
                url
            };
            let (data, _) = bytes(
                url,
                route["maxBytes"].as_u64().ok_or("Invalid sports limit")? as usize,
                signal,
            )
            .await?;
            sports::complete(input, &data, (js_sys::Date::now() / 1000.) as u64)
        }
        operation if operation.starts_with("freeLibrary") => library(input, signal).await,
        _ => Err("Connect a bluefin library to use this feature.".into()),
    }
}

#[cfg(test)]
mod cover_tests {
    use super::*;
    #[test]
    fn public_derivative_must_match_the_work() {
        let mut v = json!({"metadata":{"identifier":"one"},"server":"ia8.us.archive.org","dir":"/12/items/one",
            "files":[{"name":"__ia_thumb.jpg"},{"name":"one_thumb.jpg","private":"true"},{"name":"cover_thumb.jpg"}]});
        assert_eq!(
            archive_jpeg("one", &v).unwrap(),
            "https://ia8.us.archive.org/12/items/one/cover_thumb.jpg"
        );
        assert!(archive_jpeg("two", &v).is_err());
        v["files"][2]["name"] = "../x_thumb.jpg".into();
        assert!(archive_jpeg("one", &v).is_err());
        v["server"] = "archive.org.evil.example".into();
        v["files"][2]["name"] = "cover_thumb.jpg".into();
        assert!(archive_jpeg("one", &v).is_err());
    }
    #[test]
    fn librivox_uses_a_bounded_original_or_the_public_thumbnail() {
        let mut v = json!({"metadata":{"identifier":"one", "mediatype":"audio", "collection":["librivoxaudio"]},
            "server":"dn801308.us.archive.org","dir":"/0/items/one",
            "files":[{"name":"__ia_thumb.jpg","format":"Item Tile"},
                {"name":"1891 collection.jpg","size":"50841","format":"JPEG"},
                {"name":"1891 collection_thumb.jpg","size":"21485","format":"JPEG Thumb"}]});
        assert_eq!(
            archive_jpeg("one", &v).unwrap(),
            "https://dn801308.us.archive.org/0/items/one/1891%20collection.jpg"
        );
        v["files"][1]["size"] = json!(COVER_LIMIT + 1);
        assert!(
            archive_jpeg("one", &v)
                .unwrap()
                .ends_with("collection_thumb.jpg")
        );
        v["files"][1]["private"] = true.into();
        assert!(archive_jpeg("one", &v).is_err());
        v["files"][1]["private"] = false.into();
        v["files"][2]["name"] = "unrelated_thumb.jpg".into();
        assert!(archive_jpeg("one", &v).is_err());
        v["files"][2]["name"] = "1891 collection_thumb.jpg".into();
        v["files"][2]["private"] = true.into();
        assert!(archive_jpeg("one", &v).is_err());
        v["files"][1]["size"] = 5000.into();
        v["metadata"]["is_dark"] = "true".into();
        assert!(archive_jpeg("one", &v).is_err());
        v["metadata"]["is_dark"] = false.into();
        v["files"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"photo.jpg","format":"JPEG"}));
        assert!(archive_jpeg("one", &v).is_err());
    }
}
