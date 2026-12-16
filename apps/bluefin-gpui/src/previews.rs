//! Only approved public catalog entries can enqueue publisher images.
//! The private library and Plex use separate, authenticated image loaders.
use super::{
    Bluefin,
    catalog::Tile,
    image_for,
    instance::{self, Job},
};
use gpui::{Context, IntoElement, RenderImage, Styled};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};
const BLENDER: &str = "https://video.blender.org/lazy-static/thumbnails/";
const LIMIT: usize = 1024 * 1024;

pub fn approved(source: &str, id: &str, art: Option<&str>) -> Option<String> {
    if source == "blender" && id.starts_with("video-") {
        let url = art?;
        let key = url.strip_prefix(BLENDER)?.strip_suffix(".jpg")?;
        if uuid::Uuid::try_parse(key).ok()?.to_string() == key {
            return Some(url.into());
        }
    }
    if source == "gutenberg" {
        let n = id
            .strip_prefix("ebook-")
            .or_else(|| id.strip_prefix("book-"))?;
        let number = n.parse::<u32>().ok()?;
        if (1..=999_999_999).contains(&number) && number.to_string() == n {
            // The browser needs the anonymous read bridge for non-CORS covers.
            #[cfg(target_family = "wasm")]
            return Some(format!("bluefin-gutenberg:ebook-{n}"));
            #[cfg(not(target_family = "wasm"))]
            return Some(format!(
                "https://www.gutenberg.org/cache/epub/{n}/pg{n}.cover.medium.jpg"
            ));
        }
    }
    None
}
#[cfg(not(target_family = "wasm"))]
async fn read(url: String) -> Result<Vec<u8>, String> {
    let mut res = bluefin_universal::protocol::client()
        .get(url)
        .header(
            "User-Agent",
            "Bluefin/1.0 (https://github.com/bluefin-mov/bluefin)",
        )
        .timeout(std::time::Duration::from_secs(7))
        .send()
        .await
        .map_err(|_| "Preview unavailable")?;
    if !res.status().is_success()
        || res.content_length().is_some_and(|n| n > LIMIT as u64)
        || !matches!(
            res.headers()
                .get("Content-Type")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.split(';').next()),
            Some("image/jpeg" | "image/png")
        )
    {
        return Err("Invalid preview".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| "Preview interrupted")? {
        if chunk.len() > LIMIT - bytes.len() {
            return Err("Oversized preview".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
#[cfg(target_family = "wasm")]
async fn read(url: String) -> Result<Vec<u8>, String> {
    use wasm_bindgen::prelude::*;
    if let Some(id) = url.strip_prefix("bluefin-gutenberg:") {
        let input = serde_json::json!({"operation":"freeLibraryCover","sourceId":"gutenberg","itemId":id,"enabled":true,"freeLibrariesEnabled":true});
        bluefin_catalog::archive_cover::work(&input)?;
        let controller = web_sys::AbortController::new().map_err(|_| "Browser unavailable")?;
        let response = super::host::public_read(&input, &controller.signal()).await?;
        return bluefin_catalog::archive_cover::decode(&input, &response).map_err(str::to_owned);
    }
    #[wasm_bindgen(inline_js = r#"
        export async function publicPreview(url, limit) {
            const controller = new AbortController()
            const timer = setTimeout(() => controller.abort(), 7000)
            try {
                const response = await fetch(url, {credentials:'omit',referrerPolicy:'no-referrer',redirect:'error',signal:controller.signal})
                if (!response.ok || !['image/jpeg', 'image/png'].includes(response.headers.get('Content-Type')?.split(';')[0]) ||
                    Number(response.headers.get('Content-Length')) > limit) throw Error('Invalid preview')
                const reader = response.body.getReader()
                const chunks = []
                let length = 0
                for (;;) {
                    const {value,done} = await reader.read()
                    if (done) break
                    length += value.length
                    if (length > limit) throw Error('Oversized preview')
                    chunks.push(value)
                }
                const bytes = new Uint8Array(length)
                let offset = 0
                for (const chunk of chunks) { bytes.set(chunk,offset); offset += chunk.length }
                return bytes
            } finally {clearTimeout(timer);controller.abort()}
        }
    "#)]
    extern "C" {
        #[wasm_bindgen(catch,js_name=publicPreview)]
        async fn preview(url: &str, limit: usize) -> Result<JsValue, JsValue>;
    }
    let bytes = preview(&url, LIMIT)
        .await
        .map_err(|_| "Preview unavailable")?;
    Ok(js_sys::Uint8Array::new(&bytes).to_vec())
}

#[derive(Default)]
pub struct Cache {
    // One entry per approved, bundled public title. Missing artwork is
    // remembered for this browse session to avoid loops on unavailable hosts.
    recency: VecDeque<String>,
    backdrops: VecDeque<String>,
    images: HashMap<String, Option<Arc<RenderImage>>>,
    pending: Vec<(String, Job<image::RgbaImage>)>,
    queue: VecDeque<String>,
}
fn catalog_backdrop(url: &str) -> bool {
    url.starts_with("https://image.tmdb.org/t/p/w780/")
        || url.starts_with("https://image.tmdb.org/t/p/w1280/")
}
impl Cache {
    #[cfg(all(test, feature = "render-tests"))]
    pub fn loading(&self) -> bool {
        !self.pending.is_empty() || !self.queue.is_empty()
    }
    pub fn image(&self, tile: &Tile) -> Option<Arc<RenderImage>> {
        self.image_url(tile.preview.as_deref()?)
    }
    pub fn failed(&self, key: &str) -> bool {
        matches!(self.images.get(key), Some(None))
    }
    pub fn image_url(&self, url: &str) -> Option<Arc<RenderImage>> {
        self.images.get(url)?.clone()
    }
    pub fn leave(&mut self) {
        self.queue.clear();
        self.pending.clear();
    }
    fn pump(&mut self, cx: &mut Context<Bluefin>) {
        while self.pending.len() < 4 {
            let Some(url) = self.queue.pop_front() else {
                break;
            };
            let key = url.clone();
            let mut job = instance::run(async move {
                let backdrop = super::attached::large_art(&url);
                let wide = catalog_backdrop(&url);

                let logo = url.starts_with(super::attached::LOGO);
                let library_thumbnail = url.starts_with(super::attached::ART);
                let bytes = match super::attached::image(&url).await {
                    Some(result) => result?,
                    None => read(url).await?,
                };
                if logo {
                    super::cinema::decode_logo(bytes)
                } else if backdrop {
                    instance::decode_artwork(bytes, (1920, 1080))
                } else if wide {
                    instance::decode_artwork(bytes, (1280, 720))
                } else if library_thumbnail {
                    instance::decode_artwork(bytes, (480, 520))
                } else {
                    instance::thumbnail(bytes)
                }
            });
            job.notify_on_completion(cx);
            self.pending.push((key, job));
        }
    }
    pub fn update(&mut self, cx: &mut Context<Bluefin>) {
        self.pending.retain(|(key, job)| {
            let Some(result) = job.poll() else {
                return true;
            };
            // Keep large art out of the thumbnail budget. Only the current
            // and previous detail/feature image need to survive navigation.
            let (recent, limit) = if super::attached::large_art(key) || catalog_backdrop(key) {
                (&mut self.backdrops, 2)
            } else {
                (&mut self.recency, 96)
            };
            if recent.len() >= limit
                && let Some(old) = recent.pop_front()
            {
                self.images.remove(&old);
            }
            recent.push_back(key.clone());
            self.images.insert(key.clone(), result.ok().map(image_for));
            false
        });
        self.pump(cx)
    }
    fn known(&self, key: &str) -> bool {
        self.images.contains_key(key)
            || self.queue.iter().any(|k| k == key)
            || self.pending.iter().any(|(k, _)| k == key)
    }
    // Offscreen shelves can contain hundreds of rows. Start requests only
    // when an actual placeholder intersects the window's current clip.
    pub fn visible(&self, tile: &Tile, cx: &Context<Bluefin>) -> Option<impl IntoElement + use<>> {
        self.visible_url(tile.preview.clone()?, cx)
    }
    pub fn visible_url(
        &self,
        url: String,
        cx: &Context<Bluefin>,
    ) -> Option<impl IntoElement + use<>> {
        if self.known(&url) {
            return None;
        }
        #[cfg(test)]
        if std::env::var_os("BLUEFIN_RENDER_PUBLISHER").is_none() {
            return None;
        }
        let this = cx.weak_entity();
        Some(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    if !bounds.intersects(&window.content_mask().bounds) {
                        return;
                    }
                    cx.defer(move |cx| {
                        let _ = this.update(cx, move |view, cx| {
                            if view.previews.known(&url) || view.previews.queue.len() >= 12 {
                                return;
                            }
                            if !view.sports.allows_preview(&url)
                                && !view.allows_channel_preview(&url)
                                && !view.attached.allows_preview(&url)
                                && !view.youtube.allows_preview(&url)
                                && !view.podcasts.allows_preview(&url)
                                && !view.public_search.allows_preview(&url)
                                && !view.requests.allows_preview(&url)
                                && !view.requests.allows_public_image(&url)
                                && !view.items.iter().any(|t| {
                                    t.preview.as_ref() == Some(&url) && view.preferences.permits(t)
                                })
                            {
                                return;
                            }
                            if super::attached::large_art(&url) {
                                view.previews
                                    .queue
                                    .retain(|entry| !super::attached::large_art(entry));
                                view.previews.queue.push_front(url);
                            } else {
                                view.previews.queue.push_back(url);
                            }
                            view.previews.pump(cx);
                        });
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_accept_arbitrary_image_origins_or_paths() {
        let url = format!("{BLENDER}2059efac-4400-42d6-be93-71668ed4751f.jpg");
        assert_eq!(
            approved("blender", "video-1", Some(&url)).as_ref(),
            Some(&url)
        );
        for candidate in [
            format!("{url}?key=x"),
            format!("{BLENDER}../a.jpg"),
            url.replace("video.blender.org", "example.com"),
        ] {
            assert!(approved("blender", "video-1", Some(&candidate)).is_none());
        }
        assert!(approved("other", "video-1", Some(&url)).is_none());
        assert!(approved("gutenberg", "book-../123", None).is_none());
    }
    #[test]
    #[ignore = "publisher connectivity"]
    fn reviewed_catalog_previews_decode() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let p = crate::catalog::Availability {
                    enabled: true,
                    country: "US".into(),
                    ..Default::default()
                };
                let tiles = crate::catalog::load(&p);
                let entries: Vec<_> = tiles
                    .iter()
                    .filter(|t| t.source == "blender" && t.id.starts_with("video-"))
                    .collect();
                assert!(!entries.is_empty());
                assert!(entries.iter().all(|t| t.preview.is_some()));
                for item in [
                    entries[0],
                    tiles
                        .iter()
                        .find(|t| t.source == "gutenberg" && t.preview.is_some())
                        .unwrap(),
                ] {
                    let bytes = read(item.preview.clone().unwrap()).await.unwrap();
                    let image = instance::thumbnail(bytes).unwrap();
                    assert!(image.width() > 32 && image.height() > 32);
                }
            });
    }
}
