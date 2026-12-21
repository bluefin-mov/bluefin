//! Public library editions use the same book, turn gestures, layout and
//! checkpoints as the other readers. Fetch only the visible scan spread.
use super::*;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_name = bluefinLibraryPage)]
    async fn fetch_scan(handle: &str, index: usize) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = bluefinCancelPage)]
    fn cancel_page(handle: &str, index: usize);
}

pub(super) struct Edition {
    handle: String,
    pages: usize,
    loading: HashMap<usize, instance::Job<image::RgbaImage>>,
    images: HashMap<usize, Option<Arc<RenderImage>>>,
}

impl Drop for Edition {
    fn drop(&mut self) {
        crate::browser_files::release_library(&self.handle);
    }
}

async fn raster(handle: String, index: usize) -> Result<image::RgbaImage, String> {
    let bytes = fetch_scan(&handle, index)
        .await
        .map_err(|_| "Missing page")?;
    let array = js_sys::Uint8Array::new(&bytes);
    if !(12..=8 + 4 * 2048 * 2048).contains(&array.length()) {
        return Err("Invalid page size".into());
    }
    let mut header = [0u8; 8];
    array.subarray(0, 8).copy_to(&mut header);
    let width = u32::from_le_bytes(header[..4].try_into().unwrap());
    let height = u32::from_le_bytes(header[4..].try_into().unwrap());
    if !(1..=2048).contains(&width)
        || !(1..=2048).contains(&height)
        || array.length() != 8 + width * height * 4
    {
        return Err("Invalid page".into());
    }
    image::RgbaImage::from_raw(width, height, array.subarray(8, array.length()).to_vec())
        .ok_or_else(|| "Invalid page".into())
}

impl Bluefin {
    pub(crate) fn open_library_edition(&mut self, tile: Tile, pages: usize) -> Result<(), String> {
        let handle = tile.plan["libraryHandle"]
            .as_str()
            .ok_or("Missing library edition")?
            .to_owned();
        let mut reader = Reader::new(tile, None, None, String::new());
        if pages == 0 {
            reader.text = crate::browser_files::take_text(&handle)
                .map_err(|_| "Reopen this book from your library.")?;
            if reader.text.trim().is_empty() {
                return Err("No readable text. Try the original reader.".into());
            }
        } else if pages <= 4000 {
            reader.pages = (0..pages).map(|n| n..n + 1).collect();
            reader.closed = false;
        } else {
            return Err("Open this large edition at the library.".into());
        }
        reader.edition = Some(Edition {
            handle,
            pages,
            loading: HashMap::new(),
            images: HashMap::new(),
        });
        self.reader = Some(reader);
        Ok(())
    }
}

impl Reader {
    pub(crate) fn library_handle(&self) -> Option<&str> {
        self.edition.as_ref().map(|e| e.handle.as_str())
    }

    pub(super) fn release_scans(&mut self, window: &mut Window) {
        if let Some(edition) = &mut self.edition {
            for image in edition.images.drain().filter_map(|(_, image)| image) {
                let _ = window.drop_image(image);
            }
        }
    }

    pub(super) fn is_scan(&self) -> bool {
        self.edition.as_ref().is_some_and(|e| e.pages > 0)
    }

    pub(super) fn update_scans(
        &mut self,
        layout: PageLayout,
        w: &mut Window,
        cx: &mut Context<Bluefin>,
    ) {
        let Some(book) = self.edition.as_mut() else {
            return;
        };
        let visible = self.page..(self.page + layout.columns).min(book.pages);
        book.loading.retain(|&i, _| {
            if visible.contains(&i) {
                return true;
            }
            cancel_page(&book.handle, i);
            false
        });
        // Keep a neighboring spread for the animation, then retire GPU copies.
        book.images.retain(|&i, page| {
            if visible.contains(&i) || page.is_some() && i.abs_diff(self.page) <= 2 {
                return true;
            }
            if let Some(image) = page.take() {
                let _ = w.drop_image(image);
            }
            false
        });
        for i in visible {
            if book.images.contains_key(&i) {
                continue;
            }
            let job = book
                .loading
                .entry(i)
                .or_insert_with(|| instance::run(raster(book.handle.clone(), i)));
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                book.loading.remove(&i);
                book.images.insert(i, result.ok().map(image_for));
            }
        }
    }

    pub(super) fn scan_leaf(
        &self,
        layout: PageLayout,
        index: usize,
        handle: &ScrollHandle,
        live: bool,
    ) -> gpui::Div {
        let Some(Some(page)) = self.edition.as_ref().and_then(|e| e.images.get(&index)) else {
            let failed = self
                .edition
                .as_ref()
                .is_some_and(|e| e.images.contains_key(&index));
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .child(if failed {
                    "Page unavailable. Open the source in Info."
                } else {
                    "Loading page…"
                });
        };
        let size = page.size(0);
        let (width, height) = (size.width.0 as f32, size.height.0 as f32);
        let zoom = self.touch.scale.or(self.touch.wheel).unwrap_or(self.zoom);
        let scale = (f32::from(layout.leaf) / width).min(f32::from(layout.height) / height) * zoom;
        let image = img(page.clone())
            .flex_none()
            .w(px(width * scale))
            .h(px(height * scale));
        let mut viewport = div().id(("library-page", index)).size_full();
        if live {
            viewport = viewport
                .overflow_scroll()
                .track_scroll(handle)
                .aria_label(format!("Page {}", index + 1));
        }
        div().absolute().inset_0().child(
            viewport.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(layout.leaf.max(px(width * scale)))
                    .h(layout.height.max(px(height * scale)))
                    .child(image),
            ),
        )
    }
}
