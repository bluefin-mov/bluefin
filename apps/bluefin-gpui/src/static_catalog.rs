//! Static-host public reads. Use the same admission, territory, resource and
//! normalization rules as the server, with browser CORS and no credential relay.
use bluefin_catalog::{
    archive_cover, free_libraries as free, public_live_directory as directory, public_resources,
    sports,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;
use web_sys::AbortSignal;

#[wasm_bindgen(module = "/site/provider.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = providerBytes)]
    async fn fetch(url: &str, limit: usize, signal: &AbortSignal)
    -> Result<js_sys::Array, JsValue>;
    #[wasm_bindgen(js_name = jpegText)]
    fn encode(bytes: &[u8]) -> String;
}

async fn bytes(url: &str, limit: usize, signal: &AbortSignal) -> Result<(Vec<u8>, String), String> {
    let pair = fetch(url, limit, signal)
        .await
        .map_err(|_| "The publisher did not allow this browser to load the item.")?;
    Ok((
        js_sys::Uint8Array::new(&pair.get(0)).to_vec(),
        pair.get(1).as_string().unwrap_or_default(),
    ))
}

async fn read_json(url: &str, limit: usize, signal: &AbortSignal) -> Result<Value, String> {
    let (data, _) = bytes(url, limit, signal).await?;
    serde_json::from_slice(&data).map_err(|_| "Invalid provider response".into())
}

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
    static DIRECTORY: RefCell<Option<(f64, directory::Catalog)>> = const { RefCell::new(None) };
}

async fn channels(input: &Value, signal: &AbortSignal) -> Result<Value, String> {
    let request = directory::Request::parse(input)?;
    let now = js_sys::Date::now();
    if let Some(reply) = DIRECTORY.with_borrow(|cache| {
        cache
            .as_ref()
            .filter(|(at, _)| (0.0..300_000.0).contains(&(now - at)))
            .map(|(_, catalog)| catalog.respond(&request))
    }) {
        return Ok(reply?);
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
    let reply = catalog.respond(&request)?;
    DIRECTORY.set(Some((now, catalog)));
    Ok(reply)
}

pub(crate) async fn public_read(input: &Value, signal: &AbortSignal) -> Result<Value, String> {
    match input["operation"].as_str().unwrap_or_default() {
        "freeLibraryResource" => {
            let request = public_resources::Request::parse(input)?;
            let plan = library(request.plan_input(), signal).await?;
            let selection = public_resources::Selection::from_plan(request, &plan)?;
            let (body, mime) = bytes(selection.url(), selection.max_bytes(), signal).await?;
            Ok(selection.complete(&body, &mime)?)
        }
        "freeLibraryCover" => {
            let id = archive_cover::work(input)?;
            let url = if input["sourceId"] == "gutenberg" {
                format!("https://www.gutenberg.org/cache/epub/{id}/pg{id}.cover.medium.jpg")
            } else {
                format!("https://archive.org/services/img/{id}")
            };
            let (data, _) = bytes(&url, 256 * 1024, signal).await?;
            let result = json!({"schema":1, "itemId":input["itemId"], "jpeg":encode(&data)});
            archive_cover::decode(input, &result)?;
            Ok(result)
        }
        "publicLiveDirectoryBrowse" | "publicLiveDirectoryPlan" => channels(input, signal).await,
        operation if operation.starts_with("publicSports") => {
            let route = sports::prepare(input)?;
            let (data, _) = bytes(
                route["url"].as_str().ok_or("Invalid sports route")?,
                route["maxBytes"].as_u64().ok_or("Invalid sports limit")? as usize,
                signal,
            )
            .await?;
            sports::complete(input, &data, (js_sys::Date::now() / 1000.) as u64)
        }
        operation if operation.starts_with("freeLibrary") => library(input, signal).await,
        _ => Err("Connect a Bluefin library to use this feature.".into()),
    }
}
