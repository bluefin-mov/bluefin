use super::catalog::{Availability, Shelf, Tile};
use serde_json::Value;
use wasm_bindgen::JsCast;
use web_sys::HtmlVideoElement;
pub fn preferences() -> Result<Availability, String> {
    let err = "Can't read source preferences";
    let store = store()?;
    let raw = store
        .get_item("bluefin.freeLibraries.v1")
        .map_err(|_| err)?;
    let live = store.get_item("bluefin.freeTV.enabled").map_err(|_| err)?;
    let order = store
        .get_item("bluefin.gpui.navigation.v1")
        .map_err(|_| err)?;
    let mut prefs =
        super::catalog::browser_preferences(raw.as_deref(), live.as_deref(), order.as_deref())?;
    if let Ok(Some(raw)) = store.get_item("bluefin.gpui.favoriteChannels")
        && raw.len() <= 65536
        && let Ok(ids) = serde_json::from_str::<std::collections::BTreeSet<String>>(&raw)
    {
        prefs.favorites = ids
            .into_iter()
            .filter(|id| super::channels::is_public(id))
            .collect();
    }
    match store.get_item("bluefin.publicLiveDirectory.v1") {
        Ok(None) => prefs.directory = true,
        Ok(Some(text)) if text.len() <= 1024 => {
            if let Ok(v) = serde_json::from_str::<Value>(&text)
                && let Some(region) = v["country"].as_str()
                && (region.is_empty() || bluefin_catalog::CountryCode::parse(region).is_ok())
            {
                prefs.directory = v["enabled"] == true;
                prefs.region = region.into();
            }
        }
        _ => {}
    }
    if let Ok(Some(raw)) = store.get_item("bluefin.gpui.shows")
        && raw.len() <= 4096
        && let Ok(shows) = serde_json::from_str::<std::collections::BTreeSet<String>>(&raw)
    {
        prefs.podcast_follows = shows
            .into_iter()
            .filter(|s| {
                s.strip_prefix("show-").is_some_and(|id| {
                    !id.is_empty() && id.len() <= 12 && id.bytes().all(|b| b.is_ascii_digit())
                })
            })
            .collect();
    }
    prefs.skip_holidays = store
        .get_item("bluefin.gpui.skipHolidays")
        .ok()
        .flatten()
        .as_deref()
        == Some("true");
    prefs.glass = store
        .get_item("bluefin.gpui.glass")
        .ok()
        .flatten()
        .as_deref()
        != Some("false");
    prefs.top_bar = match store
        .get_item("bluefin.gpui.topBar")
        .ok()
        .flatten()
        .as_deref()
    {
        Some("true") => true,
        Some("false") => false,
        _ => web_sys::window()
            .and_then(|w| w.document())
            .and_then(|doc| doc.document_element())
            .is_some_and(|root| root.has_attribute("data-bluefin-tv")),
    };
    Ok(prefs)
}

#[cfg(feature = "static-site")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = bluefinStartStream)]
    fn start_stream(video: &HtmlVideoElement, url: &str);
    #[wasm_bindgen(js_name = bluefinStopStream)]
    fn stop_stream(video: &HtmlVideoElement);
    #[wasm_bindgen(js_name = bluefinPlaying)]
    pub fn playing(video: &web_sys::Element, title: &str, artist: &str, shareable: bool);
    #[wasm_bindgen(js_name = bluefinStopped)]
    pub fn stopped(video: &web_sys::Element);
    #[wasm_bindgen(js_name = bluefinCanRoute)]
    pub fn can_route() -> bool;
    #[wasm_bindgen(js_name = bluefinRoute)]
    pub fn route();
    #[wasm_bindgen(js_name = bluefinCanShare)]
    pub fn can_share() -> bool;
    #[wasm_bindgen(js_name = bluefinShare)]
    pub fn share();
}
// No viewing record or per-title data. Advance once per successful unlock.
#[cfg(feature = "static-site")]
pub fn restore_connect() -> bool {
    store()
        .ok()
        .and_then(|s| s.get_item("bluefin.gpui.rememberLinks").ok().flatten())
        .as_deref()
        == Some("true")
}
#[cfg(feature = "static-site")]
pub fn remember_connect(value: bool) -> Result<(), String> {
    remember(
        "bluefin.gpui.rememberLinks",
        if value { "true" } else { "false" },
        "Could not remember this connection.",
    )
}
#[cfg(feature = "static-site")]
pub fn home_turn() -> usize {
    let key = "bluefin.gpui.feature";
    let index = store()
        .ok()
        .and_then(|s| s.get_item(key).ok().flatten())
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or_else(|| (js_sys::Math::random() * 65536.) as u32);
    let _ = remember(
        key,
        &index.wrapping_add(1).to_string(),
        "Could not remember Home position",
    );
    index as usize
}
// Own the listeners for exactly one player lifetime. Browser media events
// continue while the canvas is idle or a native fullscreen controller is up.
struct Checkpoint {
    key: super::progress::Key,
    updates: std::cell::RefCell<Option<futures_channel::mpsc::UnboundedReceiver<bool>>>,
    listener: wasm_bindgen::closure::Closure<dyn Fn(web_sys::Event)>,
}
impl Checkpoint {
    const EVENTS: &'static [&'static str] = &[
        "loadedmetadata",
        "timeupdate",
        "seeked",
        "pause",
        "ended",
        "playing",
        "error",
        "fullscreenchange",
        "webkitendfullscreen",
        "keydown",
    ];
    fn save(key: &super::progress::Key, media: &HtmlVideoElement) {
        let duration = media.duration();
        let position = media.current_time();
        if media.ready_state() < 1
            || !duration.is_finite()
            || duration <= 0.
            || !position.is_finite()
            || media.error().is_some()
        {
            return;
        }
        let total = (duration * 1000.).round() as u64;
        let value = if media.ended() {
            total
        } else {
            (position * 1000.).round() as u64
        };
        key.save(value.min(total), total);
    }
    fn attach(media: &HtmlVideoElement, tile: &Tile) -> Option<Self> {
        if tile.shelf == Shelf::Live {
            return None;
        }
        let key = super::progress::Key::new(tile);
        let target = key.clone();
        let video = media.clone();
        let last = std::cell::Cell::new(0u64);
        let (tx, rx) = futures_channel::mpsc::unbounded();
        let cinema = matches!(tile.shelf, Shelf::Series | Shelf::Movies);
        let listener =
            wasm_bindgen::closure::Closure::wrap(Box::new(move |event: web_sys::Event| {
                let position = video.current_time() as u64;
                let kind = event.type_();
                if kind == "fullscreenchange"
                    && video
                        .owner_document()
                        .is_some_and(|d| d.fullscreen_element().is_some())
                {
                    let _ = video.focus();
                }
                if cinema {
                    let dismiss = match kind.as_str() {
                        "webkitendfullscreen" => true,
                        "fullscreenchange" => video
                            .owner_document()
                            .is_some_and(|d| d.fullscreen_element().is_none()),
                        "keydown" => {
                            js_sys::Reflect::get(&event, &"key".into())
                                .ok()
                                .and_then(|k| k.as_string())
                                .as_deref()
                                == Some("Escape")
                        }
                        _ => false,
                    };
                    if dismiss || matches!(kind.as_str(), "pause" | "playing" | "ended" | "error") {
                        let _ = tx.unbounded_send(dismiss);
                    }
                }
                match kind.as_str() {
                    "error"
                    | "playing"
                    | "fullscreenchange"
                    | "webkitendfullscreen"
                    | "keydown" => (),
                    "loadedmetadata" => {
                        let start = target.position() as f64 / 1000.;
                        if start > 0. && start < video.duration() && video.current_time() < 1. {
                            video.set_current_time(start);
                        }
                    }
                    "timeupdate" if position.abs_diff(last.get()) < 5 => (),
                    _ => {
                        last.set(position);
                        Self::save(&target, &video);
                    }
                }
            }) as Box<dyn Fn(web_sys::Event)>);
        for kind in Self::EVENTS {
            let _ = media.add_event_listener_with_callback(kind, listener.as_ref().unchecked_ref());
        }
        if let Some(w) = web_sys::window() {
            let _ =
                w.add_event_listener_with_callback("pagehide", listener.as_ref().unchecked_ref());
        }
        Some(Self {
            key,
            listener,
            updates: std::cell::RefCell::new(Some(rx)),
        })
    }
    fn detach(&self, media: &HtmlVideoElement) {
        Self::save(&self.key, media);
        for kind in Self::EVENTS {
            let _ = media
                .remove_event_listener_with_callback(kind, self.listener.as_ref().unchecked_ref());
        }
        if let Some(w) = web_sys::window() {
            let _ = w.remove_event_listener_with_callback(
                "pagehide",
                self.listener.as_ref().unchecked_ref(),
            );
        }
    }
}
pub struct Player(
    pub(super) HtmlVideoElement,
    Option<Checkpoint>,
    Option<web_sys::HtmlElement>,
);
impl Player {
    fn play(media: &HtmlVideoElement) {
        // Start within the user gesture. Exiting fullscreen or tapping
        // Pause during buffering can cancel this promise before it settles.
        // Media events and state() still surface actual stream failures.
        if let Ok(started) = media.play() {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = wasm_bindgen_futures::JsFuture::from(started).await;
            });
        }
    }
    pub fn observe_video(&self, cx: &mut gpui::Context<super::Bluefin>) {
        use futures_util::StreamExt;
        let Some(mut rx) = self.1.as_ref().and_then(|c| c.updates.borrow_mut().take()) else {
            return;
        };
        let media = self.0.clone();
        cx.spawn(async move |owner, cx| {
            while let Some(exit) = rx.next().await {
                if owner
                    .update(cx, |ui, cx| {
                        if let Some(super::instance::Player::Public(current)) = &ui.player
                            && current.0 == media
                        {
                            ui.dismiss_video |= exit;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
    pub fn new(item: &Tile) -> Result<Self, String> {
        #[cfg(feature = "static-site")]
        if item.source == super::browser_files::SOURCE {
            let url = super::browser_files::open_file(&item.id)
                .map_err(|_| "Choose this file again to play it.")?;
            let player = Self::with_source(item, &url);
            if player.is_err() {
                super::browser_files::release_file(&url);
            }
            return player;
        }
        let src = if item.source == "iptv-org" {
            item.plan["streamUrl"].as_str()
        } else if item.shelf == Shelf::Live {
            bluefin_catalog::public_live::channel(&item.id).map(|s| s.stream_url)
        } else {
            item.plan["streamUrl"].as_str()
        }
        .filter(|s| s.starts_with("https://"))
        .ok_or("No playable stream")?;
        Self::with_source(item, src)
    }
    fn with_source(item: &Tile, src: &str) -> Result<Self, String> {
        let err = "Video playback unavailable";
        let doc = web_sys::window().and_then(|w| w.document()).ok_or(err)?;
        let video: HtmlVideoElement = doc
            .create_element("video")
            .map_err(|_| err)?
            .dyn_into()
            .map_err(|_| err)?;
        let needs_hls = src.split('?').next().is_some_and(|s| s.ends_with(".m3u8"))
            && video
                .can_play_type("application/vnd.apple.mpegurl")
                .is_empty();
        #[cfg(not(feature = "static-site"))]
        if needs_hls {
            return Err("This browser needs native HLS playback for this channel.".into());
        }
        video
            .set_attribute(
                "style",
                "position:fixed;left:0;top:calc(50% + (env(safe-area-inset-top,0px) - env(safe-area-inset-bottom,0px)) / 2);transform:translateY(-50%);width:100%;height:auto;max-height:calc(100% - 136px - env(safe-area-inset-top,0px) - env(safe-area-inset-bottom,0px));z-index:10;object-fit:contain",
            )
            .map_err(|_| err)?;
        let cinema = item.shelf.cinema();
        // Native controls take keyboard focus. Keep the original GPUI input
        // receiver so Back and remote navigation work after fullscreen exits.
        let return_focus = doc
            .active_element()
            .filter(|e| cinema && e.tag_name() == "TEXTAREA")
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok());
        if !cinema {
            video.set_attribute("playsinline", "").map_err(|_| err)?;
        }
        let checkpoint = Checkpoint::attach(&video, item);
        video.set_controls(true);
        video.set_autoplay(true);
        video
            .set_attribute("referrerpolicy", "no-referrer")
            .map_err(|_| err)?;
        if matches!(item.shelf, Shelf::Music | Shelf::Audiobooks)
            || item.plan["item"]["kind"] == "audio"
        {
            video.set_attribute("hidden", "").map_err(|_| err)?;
        }
        doc.body()
            .ok_or(err)?
            .append_child(&video)
            .map_err(|_| err)?;
        #[cfg(feature = "static-site")]
        playing(
            &video,
            &item.title,
            &item.subtitle,
            !needs_hls && src.starts_with("https://"),
        );
        #[cfg(feature = "static-site")]
        if needs_hls {
            start_stream(&video, src);
            return Ok(Self(video, checkpoint, return_focus));
        }
        video.set_src(src);
        if cinema {
            // iOS opens its system player on play without playsinline. Other
            // browsers require a fullscreen request inside the original gesture.
            Self::play(&video);
            let _ = video.request_fullscreen();
            let _ = video.focus();
        }
        Ok(Self(video, checkpoint, return_focus))
    }
    pub fn toggle(&self) {
        if self.0.paused() {
            Self::play(&self.0);
        } else {
            let _ = self.0.pause();
        }
    }
    pub fn state(&self) -> (bool, bool, String) {
        let failed = self.0.error().is_some();
        (
            self.0.paused(),
            self.0.ended() || failed,
            if failed {
                "This stream is unavailable. Go back to choose another title.".into()
            } else {
                String::new()
            },
        )
    }
    pub fn frame(&self) -> Option<image::RgbaImage> {
        None
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        if let Some(checkpoint) = self.1.take() {
            checkpoint.detach(&self.0);
        }
        let _ = self.0.pause();
        #[cfg(feature = "static-site")]
        {
            stopped(&self.0);
            stop_stream(&self.0);
            super::browser_files::release_file(&self.0.src());
        }
        let _ = self.0.remove_attribute("src");
        self.0.load();
        self.0.remove();
        if let Some(receiver) = self.2.take()
            && receiver.is_connected()
            && receiver
                .owner_document()
                .and_then(|d| d.active_element())
                .is_none_or(|active| active.tag_name() == "BODY")
        {
            let _ = receiver.focus();
        }
    }
}

#[cfg(feature = "static-site")]
pub(super) fn store() -> Result<web_sys::Storage, String> {
    // The site provides the synchronous Storage methods over an unlocked, encrypted profile.
    js_sys::Reflect::get(&js_sys::global(), &"bluefinPreferences".into())
        .ok()
        .filter(|v| v.is_object())
        .map(JsCast::unchecked_into)
        .ok_or_else(|| "Unlock your bluefin profile first.".into())
}

#[cfg(not(feature = "static-site"))]
pub(super) fn store() -> Result<web_sys::Storage, String> {
    web_sys::window()
        .ok_or("Browser unavailable")?
        .local_storage()
        .map_err(|_| "Can't access source preferences")?
        .ok_or_else(|| "Can't access source preferences".into())
}
pub fn notify_host(name: &str) {
    if super::attached::available()
        && let (Some(w), Ok(event)) = (web_sys::window(), web_sys::Event::new(name))
    {
        let _ = w.dispatch_event(&event);
    }
}

fn remember(key: &str, value: &str, error: &str) -> Result<(), String> {
    store()?
        .set_item(key, value)
        .map_err(|_| error.to_owned())?;
    notify_host("bluefin-preferences");
    Ok(())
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
    notify_host("bluefin-preferences");
    Ok(())
}
pub fn save_order(order: &[String]) -> Result<(), String> {
    remember(
        "bluefin.gpui.navigation.v1",
        &serde_json::json!(order).to_string(),
        "Navigation order could not be saved",
    )
}
pub type Pending = super::instance::Job<Value>;

// Dropping the Rust future must also cancel the underlying browser request.
struct RequestGuard(web_sys::AbortController);
impl Drop for RequestGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}
#[cfg(feature = "static-site")]
#[path = "static_catalog.rs"]
mod standalone;
#[cfg(feature = "static-site")]
pub(super) use standalone::public_read;

use wasm_bindgen::prelude::*;
use web_sys::AbortSignal;
#[wasm_bindgen(module = "/provider.js")]
extern "C" {
    #[cfg(feature = "static-site")]
    #[wasm_bindgen(catch, js_name = marketHint)]
    pub async fn market_hint() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = canSaveMedia)]
    pub fn can_save_media() -> bool;
    #[wasm_bindgen(js_name = saveMedia)]
    pub fn save_media(url: &str, authorization: &str, name: &str);
    #[wasm_bindgen(catch, js_name = providerBytes)]
    async fn fetch(url: &str, limit: usize, signal: &AbortSignal)
    -> Result<js_sys::Array, JsValue>;
    #[cfg(feature = "static-site")]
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

pub(super) async fn open_record(url: &str) -> Result<Value, String> {
    if !(url.starts_with("https://en.wikipedia.org/w/api.php?")
        || url.starts_with("https://query.wikidata.org/sparql?"))
    {
        return Err("Invalid catalog".into());
    }
    let guard = RequestGuard(web_sys::AbortController::new().map_err(|_| "Search unavailable")?);
    read_json(url, 1024 * 1024, &guard.0.signal()).await
}

#[cfg(not(feature = "static-site"))]
pub(super) async fn public_read(
    input: &Value,
    signal: &web_sys::AbortSignal,
) -> Result<Value, String> {
    if super::attached::available() {
        return super::attached::request(serde_json::json!({"op":"public","input":input})).await;
    }
    if super::pairing::native_handoff() {
        use wasm_bindgen::prelude::*;
        #[wasm_bindgen(inline_js = r#"
            export async function androidCatalog(json, signal) {
                return typeof window.bluefinPublicRead === 'function'
                  ? await window.bluefinPublicRead(json, signal) : null
            }
        "#)]
        extern "C" {
            #[wasm_bindgen(catch, js_name = androidCatalog)]
            async fn read(s: &str, signal: &web_sys::AbortSignal) -> Result<JsValue, JsValue>;
        }
        let value = read(&input.to_string(), signal)
            .await
            .map_err(|_| "The app could not load this source.")?;
        if !value.is_null() {
            let json = value
                .as_string()
                .filter(|s| s.len() <= 2 * 1024 * 1024)
                .ok_or("Invalid source response.")?;
            return serde_json::from_str(&json).map_err(|_| "Invalid source response.".into());
        }
    }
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
            "This source needs bluefin's public service. Use Open source to visit the publisher."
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
    let limit = if input["operation"] == "freeLibraryResource" {
        bluefin_catalog::public_resources::MAX_RESPONSE_BYTES
    } else {
        2 * 1024 * 1024
    };
    if bytes.length() as usize > limit {
        return Err("The source response is too large".into());
    }
    serde_json::from_slice(&bytes.to_vec())
        .map_err(|_| "The source returned an invalid response".into())
}
pub fn read_book(item: &Tile) -> Result<Pending, String> {
    let input = preferences()?.book_request(item)?;
    if (cfg!(feature = "static-site") || super::pairing::native_handoff())
        && input["operation"] == "freeLibraryReadText"
    {
        return edition(super::catalog::book_resource(input));
    }
    edition(input)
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
    let guard = RequestGuard(
        web_sys::AbortController::new().map_err(|_| "Can't prepare the source request")?,
    );
    Ok(super::instance::run(async move {
        let result = public_read(&input, &guard.0.signal()).await;
        drop(guard);
        result
    }))
}

pub async fn delay(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if web_sys::window()
            .and_then(|w| {
                w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
                    .ok()
            })
            .is_none()
        {
            let _ = resolve.call0(&wasm_bindgen::JsValue::UNDEFINED);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

pub fn save_podcast_follows(shows: &std::collections::BTreeSet<String>) -> Result<(), String> {
    let data = serde_json::to_string(shows).map_err(|_| "Invalid show list.")?;
    remember("bluefin.gpui.shows", &data, "Couldn’t save followed shows.")
}

pub fn save_skip_holidays(enabled: bool) -> Result<(), String> {
    remember(
        "bluefin.gpui.skipHolidays",
        if enabled { "true" } else { "false" },
        "Couldn’t save the shuffle preference.",
    )
}

pub fn save_glass(enabled: bool) -> Result<(), String> {
    remember(
        "bluefin.gpui.glass",
        if enabled { "true" } else { "false" },
        "Couldn’t save the glass preference.",
    )
}

pub fn save_top_bar(top: bool) -> Result<(), String> {
    remember(
        "bluefin.gpui.topBar",
        if top { "true" } else { "false" },
        "Navigation style could not be saved.",
    )
}

pub fn save_favorites(favorites: &std::collections::BTreeSet<String>) -> Result<(), String> {
    let err = "Unable to save favorite channels on this device.";
    let value = serde_json::to_string(favorites).map_err(|_| err)?;
    remember("bluefin.gpui.favoriteChannels", &value, err)
}

pub fn directory(input: Value) -> Result<Pending, String> {
    edition(input)
}

pub fn sports(input: Value) -> Result<Pending, String> {
    edition(input)
}

const SPORTS_ORDER: &str = "bluefin.gpui.sports.v1";

pub fn sports_order() -> Result<Option<Vec<String>>, String> {
    let Some(raw) = store()?
        .get_item(SPORTS_ORDER)
        .map_err(|_| "Cannot read your sports")?
    else {
        return Ok(None);
    };
    if raw.len() > 65536 {
        return Err("Sports preferences are too large.".into());
    }
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|_| "Cannot read your sports".into())
}

pub fn save_sports_order(order: &[String]) -> Result<(), String> {
    remember(
        SPORTS_ORDER,
        &serde_json::json!(order).to_string(),
        "Cannot save your sports",
    )
}

pub(super) async fn watch_page(path: &str) -> Result<(String, String), String> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(module = "/provider.js")]
    extern "C" {
        #[wasm_bindgen(catch,js_name=watchPage)]
        async fn page(path: &str, signal: &web_sys::AbortSignal) -> Result<js_sys::Array, JsValue>;
    }
    let guard =
        RequestGuard(web_sys::AbortController::new().map_err(|_| "Watch index unavailable")?);
    let data = page(path, &guard.0.signal())
        .await
        .map_err(|_| "Watch index unavailable")?;
    Ok((
        data.get(0).as_string().ok_or("Missing page identity")?,
        data.get(1)
            .as_string()
            .filter(|s| s.len() <= 2_500_000)
            .ok_or("Invalid watch page")?,
    ))
}
