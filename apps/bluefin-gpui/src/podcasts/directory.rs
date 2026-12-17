//! Anonymous, bounded Apple directory transport. Episode lookup takes only
//! an Apple collection ID and optional storefront. Search uses the same limits.
use super::{Episode, LIMIT, Listing, Origin, UNAVAILABLE};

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

pub(super) fn lookup(show: &Listing) -> String {
    let suffix = match &show.origin {
        Origin::Reviewed(_) => String::new(),
        #[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
        Origin::Directory(country) => format!("&country={country}"),
    };
    format!(
        "https://itunes.apple.com/lookup?id={}&entity=podcastEpisode&limit={LIMIT}{suffix}",
        show.id
    )
}

pub(super) async fn load(show: Listing) -> Result<Vec<Episode>, String> {
    let bytes = read(&lookup(&show)).await?;
    let data = serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)?;
    show.episodes(&data)
}

#[cfg(not(target_family = "wasm"))]
async fn read(url: &str) -> Result<Vec<u8>, String> {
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
            Some("application/json" | "text/javascript" | "application/javascript")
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
async fn read(url: &str) -> Result<Vec<u8>, String> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = r#"
        export async function podcastDirectory(url, limit, controller) {
            const timer = setTimeout(() => controller.abort(), 10000)
            try {
                const response = await fetch(url, {credentials:'omit', referrerPolicy:'no-referrer', cache:'no-store',
                    redirect:'error', signal:controller.signal})
                const mime = response.headers.get('Content-Type')?.split(';')[0]
                if (!response.ok || !['application/json','text/javascript','application/javascript'].includes(mime)
                    || Number(response.headers.get('Content-Length')) > limit) throw Error()
                const reader = response.body.getReader()
                const result = new Uint8Array(limit)
                let length = 0
                for (;;) {
                    const {value,done} = await reader.read()
                    if (done) return result.subarray(0, length)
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
