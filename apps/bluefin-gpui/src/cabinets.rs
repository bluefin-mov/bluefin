//! Only the selected cabinet is requested. Native packages map read-only
//! assets from the executable. Browser hosts use fixed local routes.
use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Cabinet {
    Walnut,
    Amplifier,
    Heritage,
    Den,
    Parlor,
    Loft,
    Cinema,
    Nocturne,
}
#[derive(Default)]
pub(crate) struct Cabinets {
    images: [Option<Arc<gpui::Image>>; 8],
    #[cfg(target_family = "wasm")]
    requested: [bool; 8],
}

impl Cabinets {
    pub fn image(&self, cabinet: Cabinet) -> Option<Arc<gpui::Image>> {
        self.images[cabinet as usize].clone()
    }
    pub fn load(&mut self, cabinet: Cabinet, _cx: &mut Context<Bluefin>) {
        let i = cabinet as usize;
        if self.images[i].is_some() {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let bytes: &[u8] = match cabinet {
                Cabinet::Walnut => include_bytes!("../assets/cabinets/walnut.webp"),
                Cabinet::Amplifier => include_bytes!("../assets/cabinets/amplifier.webp"),
                Cabinet::Den => include_bytes!("../assets/cabinets/den.webp"),
                Cabinet::Parlor => include_bytes!("../assets/cabinets/parlor.webp"),
                Cabinet::Loft => include_bytes!("../assets/cabinets/loft.webp"),
                Cabinet::Cinema => include_bytes!("../assets/cabinets/cinema.webp"),
                Cabinet::Nocturne => include_bytes!("../assets/cabinets/nocturne.webp"),
                Cabinet::Heritage => include_bytes!("../assets/cabinets/heritage.webp"),
            };
            self.images[i] = Some(Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Webp,
                bytes.to_vec(),
            )));
        }
        #[cfg(target_family = "wasm")]
        if !std::mem::replace(&mut self.requested[i], true) {
            _cx.spawn(async move |owner, cx| {
                if let Some(bytes) = read(cabinet).await {
                    let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Webp, bytes));
                    let _ = owner.update(cx, |this, cx| {
                        this.cabinets.images[i] = Some(image);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }
    #[cfg(target_family = "wasm")]
    pub fn allow_retry(&mut self) {
        self.requested = [false; 8];
    }
}

#[cfg(target_family = "wasm")]
async fn read(cabinet: Cabinet) -> Option<Vec<u8>> {
    let file = match cabinet {
        Cabinet::Walnut => "walnut.webp",
        Cabinet::Amplifier => "amplifier.webp",
        Cabinet::Heritage => "heritage.webp",
        Cabinet::Nocturne => "nocturne.webp",
        Cabinet::Den => "den.webp",
        Cabinet::Parlor => "parlor.webp",
        Cabinet::Loft => "loft.webp",
        Cabinet::Cinema => "cinema.webp",
    };
    let data = resource(file).await?;
    (data.starts_with(b"RIFF") && &data[8..12] == b"WEBP").then_some(data)
}

#[cfg(target_family = "wasm")]
pub(super) async fn model() -> Option<Vec<u8>> {
    resource("heritage.bin").await
}

#[cfg(target_family = "wasm")]
pub(super) async fn resource(file: &str) -> Option<Vec<u8>> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let window = web_sys::window()?;
    #[cfg(feature = "static-site")]
    let path = {
        let css = window
            .document()?
            .get_element_by_id("bluefin-theme")?
            .get_attribute("href")?;
        let id = css.strip_prefix("/assets/")?.strip_suffix("/style.css")?;
        if id.len() != 24 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        format!("/assets/{id}/{file}")
    };
    #[cfg(not(feature = "static-site"))]
    let path = format!("./{file}");
    let init = web_sys::RequestInit::new();
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_redirect(web_sys::RequestRedirect::Error);
    init.set_mode(web_sys::RequestMode::SameOrigin);
    let response = JsFuture::from(window.fetch_with_str_and_init(&path, &init))
        .await
        .ok()?
        .dyn_into::<web_sys::Response>()
        .ok()?;
    if !response.ok() {
        return None;
    }
    let buffer = JsFuture::from(response.array_buffer().ok()?).await.ok()?;
    let bytes = js_sys::Uint8Array::new(&buffer);
    let maximum = if file == "furnishings.bin" {
        1048576
    } else {
        524288
    };
    if !(12..=maximum).contains(&bytes.length()) {
        return None;
    }
    let data = bytes.to_vec();
    Some(data)
}
