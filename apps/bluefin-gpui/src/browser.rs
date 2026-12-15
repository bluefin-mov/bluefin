use super::catalog::{Availability, Shelf, Tile};
use serde_json::Value;
use wasm_bindgen::JsCast;
use web_sys::HtmlVideoElement;
pub fn preferences() -> Result<Availability, String> {
    let err = "Can't read source preferences";
    let store = web_sys::window()
        .ok_or(err)?
        .local_storage()
        .map_err(|_| err)?
        .ok_or(err)?;
    let raw = store
        .get_item("bluefin.freeLibraries.v1")
        .map_err(|_| err)?;
    let live = store.get_item("bluefin.freeTV.enabled").map_err(|_| err)?;
    let order = store
        .get_item("bluefin.gpui.navigation.v1")
        .map_err(|_| err)?;
    super::catalog::browser_preferences(raw.as_deref(), live.as_deref(), order.as_deref())
}

pub struct Player(HtmlVideoElement);
impl Player {
    pub fn new(item: &Tile) -> Result<Self, String> {
        let src = if item.shelf == Shelf::Live {
            bluefin_catalog::public_live::channel(&item.id).map(|s| s.stream_url)
        } else {
            item.plan["streamUrl"].as_str()
        }
        .filter(|s| s.starts_with("https://"))
        .ok_or("No playable stream")?;
        let err = "Video playback unavailable";
        let doc = web_sys::window().and_then(|w| w.document()).ok_or(err)?;
        let video: HtmlVideoElement = doc
            .create_element("video")
            .map_err(|_| err)?
            .dyn_into()
            .map_err(|_| err)?;
        if src.contains(".m3u8")
            && video
                .can_play_type("application/vnd.apple.mpegurl")
                .is_empty()
        {
            return Err("This browser needs native HLS playback for this channel.".into());
        }
        video
            .set_attribute(
                "style",
                "position:fixed;inset:80px 2% auto;width:96%;height:calc(100% - 168px);z-index:10",
            )
            .map_err(|_| err)?;
        video.set_attribute("playsinline", "").map_err(|_| err)?;
        video.set_controls(true);
        video.set_autoplay(true);
        video.set_src(src);
        doc.body()
            .ok_or(err)?
            .append_child(&video)
            .map_err(|_| err)?;
        Ok(Self(video))
    }
    pub fn toggle(&self) {
        if self.0.paused() {
            let _ = self.0.play();
        } else {
            let _ = self.0.pause();
        }
    }
    pub fn state(&self) -> (bool, bool, String) {
        (self.0.paused(), self.0.ended(), String::new())
    }
    pub fn frame(&self) -> Option<image::RgbaImage> {
        None
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.pause();
        let _ = self.0.remove_attribute("src");
        self.0.load();
        self.0.remove();
    }
}

fn store() -> Result<web_sys::Storage, String> {
    web_sys::window()
        .ok_or("Browser unavailable")?
        .local_storage()
        .map_err(|_| "Can't access source preferences")?
        .ok_or_else(|| "Can't access source preferences".into())
}
pub fn save_sources(
    enabled: bool,
    live: bool,
    country: &str,
    sources: &std::collections::BTreeMap<String, bool>,
) -> Result<(), String> {
    let store = store()?;
    let raw = store
        .get_item("bluefin.freeLibraries.v1")
        .map_err(|_| "Can't read source preferences")?
        .unwrap_or_else(|| "{}".into());
    let mut prefs: Value =
        serde_json::from_str(&raw).map_err(|_| "Can't read source preferences")?;
    if !prefs.is_object() {
        return Err("Can't read source preferences".into());
    }
    prefs["enabled"] = enabled.into();
    prefs["country"] = if country == "unselected" {
        Value::Null
    } else {
        country.into()
    };
    prefs["sourceOverrides"] = serde_json::json!(sources);
    if prefs.get("removedItemIds").is_none() {
        prefs["removedItemIds"] = serde_json::json!([]);
    }
    if prefs.get("customSources").is_none() {
        prefs["customSources"] = serde_json::json!([]);
    }
    store
        .set_item("bluefin.freeLibraries.v1", &prefs.to_string())
        .map_err(|_| "Source choices could not be saved")?;
    store
        .set_item(
            "bluefin.freeTV.enabled",
            if live { "true" } else { "false" },
        )
        .map_err(|_| "Live TV choice could not be saved")?;
    Ok(())
}
pub fn save_order(order: &[String]) -> Result<(), String> {
    store()?
        .set_item(
            "bluefin.gpui.navigation.v1",
            &serde_json::json!(order).to_string(),
        )
        .map_err(|_| "Navigation order could not be saved".into())
}
pub struct Pending {
    result: std::rc::Rc<std::cell::RefCell<Option<Result<Value, String>>>>,
    controller: web_sys::AbortController,
}
impl Pending {
    pub fn poll(&self) -> Option<Result<Value, String>> {
        self.result.borrow_mut().take()
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.controller.abort();
    }
}
async fn public_read(input: &Value, signal: &web_sys::AbortSignal) -> Result<Value, String> {
    let options = web_sys::RequestInit::new();
    options.set_method("POST");
    options.set_signal(Some(signal));
    options.set_body(&wasm_bindgen::JsValue::from_str(&input.to_string()));
    options.set_credentials(web_sys::RequestCredentials::Omit);
    options.set_redirect(web_sys::RequestRedirect::Error);
    options.set_mode(web_sys::RequestMode::SameOrigin);
    let request = web_sys::Request::new_with_str_and_init("/Bluefin/Public/v1/read", &options)
        .map_err(|_| "Can't prepare the public source request")?;
    request
        .headers()
        .set("Content-Type", "application/json")
        .map_err(|_| "Can't prepare the public source request")?;
    let response = wasm_bindgen_futures::JsFuture::from(
        web_sys::window()
            .ok_or("Browser unavailable")?
            .fetch_with_request(&request),
    )
    .await
    .map_err(|_| "The public source service could not be reached.")?;
    let response: web_sys::Response = response
        .dyn_into()
        .map_err(|_| "The source returned an invalid response")?;
    if !response.ok() {
        return Err(
            "This source needs Bluefin's public service. Use Open source to visit the publisher."
                .into(),
        );
    }
    let mime = response
        .headers()
        .get("content-type")
        .map_err(|_| "Missing source media type")?
        .ok_or("Missing source media type")?;
    if mime.split(';').next().unwrap_or("").trim() != "application/json" {
        return Err("The source returned an invalid media type".into());
    }
    let value = wasm_bindgen_futures::JsFuture::from(
        response
            .array_buffer()
            .map_err(|_| "Can't read the source response")?,
    )
    .await
    .map_err(|_| "Can't read the source response")?;
    let bytes = js_sys::Uint8Array::new(&value);
    if bytes.length() > 2 * 1024 * 1024 {
        return Err("The source response is too large".into());
    }
    serde_json::from_slice(&bytes.to_vec())
        .map_err(|_| "The source returned an invalid response".into())
}
pub fn read_book(item: &Tile) -> Result<Pending, String> {
    let input = preferences()?.book_request(item)?;
    let state = std::rc::Rc::new(std::cell::RefCell::new(None));
    let controller =
        web_sys::AbortController::new().map_err(|_| "Can't prepare the source request")?;
    let signal = controller.signal();
    let pending = Pending {
        result: state.clone(),
        controller,
    };
    wasm_bindgen_futures::spawn_local(async move {
        let result = public_read(&input, &signal).await.and_then(|response| {
            bluefin_catalog::free_books::complete_response(&input, &response).map_err(str::to_owned)
        });
        *state.borrow_mut() = Some(result);
    });
    Ok(pending)
}
pub fn guide() -> Result<Pending, String> {
    if !preferences()?.live {
        return Err("Enable free live TV & radio in Sources to load schedules.".into());
    }
    edition(
        serde_json::json!({"operation":"publicLiveGuide","channelIds":["public-live-ebs","public-live-ebsplus"]}),
    )
}
pub fn edition(input: Value) -> Result<Pending, String> {
    let state = std::rc::Rc::new(std::cell::RefCell::new(None));
    let controller =
        web_sys::AbortController::new().map_err(|_| "Can't prepare the source request")?;
    let signal = controller.signal();
    let pending = Pending {
        result: state.clone(),
        controller,
    };
    wasm_bindgen_futures::spawn_local(async move {
        *state.borrow_mut() = Some(public_read(&input, &signal).await);
    });
    Ok(pending)
}
