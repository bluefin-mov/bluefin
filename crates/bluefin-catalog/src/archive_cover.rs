//! Display-only thumbnails for exact Archive and Project Gutenberg works. No arbitrary file paths.
use crate::free_libraries as catalog;
#[cfg(any(feature = "http", test))]
use alloc::format;
use alloc::vec::Vec;
use base64_022::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;

const LIMIT: usize = 256 * 1024;

pub fn work(input: &Value) -> Result<&str, &'static str> {
    let error = "Choose an enabled publisher work";
    if input["operation"] != "freeLibraryCover"
        || input["enabled"] != true
        || input["freeLibrariesEnabled"] != true
        || input.as_object().is_none_or(|o| o.len() != 5)
    {
        return Err(error);
    }
    let id = input["itemId"].as_str().ok_or(error)?;
    if input["sourceId"] == "gutenberg" {
        let n = id.strip_prefix("ebook-").ok_or(error)?;
        return (!n.is_empty()
            && n.len() <= 9
            && !n.starts_with('0')
            && n.bytes().all(|b| b.is_ascii_digit()))
        .then_some(n)
        .ok_or(error);
    }
    if input["sourceId"] != "internet-archive" {
        return Err(error);
    }
    let slug = id.strip_prefix("archive-").ok_or(error)?;
    if !catalog::valid_item_id("internet-archive", id) || slug == "." || slug.contains(':') {
        return Err(error);
    }
    Ok(slug)
}

pub fn decode(input: &Value, response: &Value) -> Result<Vec<u8>, &'static str> {
    work(input)?;
    let error = "This cover is unavailable";
    if response["schema"] != 1 || response["itemId"] != input["itemId"] {
        return Err(error);
    }
    let encoded = response["jpeg"]
        .as_str()
        .filter(|s| s.len() <= LIMIT.div_ceil(3) * 4)
        .ok_or(error)?;
    let bytes = STANDARD.decode(encoded).map_err(|_| error)?;
    if bytes.len() > LIMIT || !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Err(error);
    }
    Ok(bytes)
}

#[cfg(feature = "http")]
pub async fn fetch(input: &Value) -> Result<Value, &'static str> {
    use reqwest::{Client, Url};
    use std::time::Duration;
    let slug = work(input)?;
    let err = "The publisher cover is unavailable";
    let (domain, path) = if input["sourceId"] == "gutenberg" {
        (
            "www.gutenberg.org",
            format!("cache/epub/{slug}/pg{slug}.cover.medium.jpg"),
        )
    } else {
        ("archive.org", format!("services/img/{slug}"))
    };
    let url = Url::parse(&format!("https://{domain}/{path}")).map_err(|_| err)?;
    let addresses = crate::external_sources_http::resolve_public(&url).await?;
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(domain, &addresses)
        .user_agent("BluefinCatalog/0.1 (https://github.com/glopyglerky/bluefin)")
        .timeout(Duration::from_secs(7))
        .build()
        .map_err(|_| err)?;
    let mut response = client.get(url).send().await.map_err(|_| err)?;
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n > LIMIT as u64)
        || response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .map(str::trim)
            != Some("image/jpeg")
    {
        return Err(err);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| err)? {
        if chunk.len() > LIMIT - bytes.len() {
            return Err(err);
        }
        bytes.extend_from_slice(&chunk);
    }
    if !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Err(err);
    }
    Ok(serde_json::json!({"schema":1,"itemId":input["itemId"],"jpeg":STANDARD.encode(bytes)}))
}

#[cfg(test)]
#[test]
fn covers_reject_other_sources_files_and_mismatched_responses() {
    use serde_json::json;
    let input = json!({"operation":"freeLibraryCover","itemId":"archive-example","sourceId":"internet-archive",
                     "enabled":true,"freeLibrariesEnabled":true});
    assert_eq!(work(&input), Ok("example"));
    let mut text = input.clone();
    text["sourceId"] = json!("gutenberg");
    text["itemId"] = json!("ebook-11");
    assert_eq!(work(&text), Ok("11"));
    for id in [
        "archive-11",
        "ebook-1/",
        "ebook-001",
        "ebook-",
        "ebook-0",
        "ebook-9999999999",
        "ebook-12?key=x",
    ] {
        text["itemId"] = json!(id);
        assert!(work(&text).is_err());
    }
    let response = json!({"schema":1,"itemId":"archive-example","jpeg":"/9j/"});
    assert_eq!(decode(&input, &response).unwrap(), [255, 216, 255]);
    for (k, v) in [
        ("itemId", json!("archive-.")),
        ("itemId", json!("archive-foo/bar")),
        ("itemId", json!(format!("archive-book:{}", "a".repeat(64)))),
        ("sourceId", json!("blender")),
        ("enabled", json!(false)),
        ("url", json!("https://example.org")),
    ] {
        let mut changed = input.clone();
        changed[k] = v;
        assert!(work(&changed).is_err());
    }
    let mut changed = input.clone();
    changed["itemId"] = json!("archive-other");
    assert!(decode(&changed, &response).is_err());
}
