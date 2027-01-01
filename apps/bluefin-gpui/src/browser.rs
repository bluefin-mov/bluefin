use super::catalog::{Availability, RoomMode, Shelf, Tile};
use serde_json::Value;
use wasm_bindgen::JsCast;
use web_sys::HtmlVideoElement;

// Focus transfers must never move the page that carries the room and app canvas.
pub(super) fn focus_in_place(element: &web_sys::HtmlElement) {
    let options = web_sys::FocusOptions::new();
    options.set_prevent_scroll(true);
    let _ = element.focus_with_options(&options);
}

// Only cross the Wasm boundary when entering or leaving an idle Home
// screen. The release scheduler separately checks browser-owned activity.
#[cfg(feature = "static-site")]
pub(super) fn release_home(ready: bool) {
    thread_local! {
        static READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if READY.with(|state| state.replace(ready)) != ready
        && let Some(root) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element())
    {
        television::flag(&root, "data-release-home", ready);
    }
}

const ROOMS: &str = "bluefin.gpui.rooms";
const DIRECT: &str = "data-bluefin-direct";

// The Android host sets this before loading the player. A user's choice of
// top bar or sidebar must never change the device's available controls.
pub(super) fn android_tv() -> bool {
    thread_local! {
        static TV: bool = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|doc| doc.document_element())
            .is_some_and(|root| root.has_attribute("data-bluefin-tv"));
    }
    TV.with(|value| *value)
}

#[wasm_bindgen::prelude::wasm_bindgen(module = "/room-policy.js")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = roomsReady, catch)]
    fn rooms_ready() -> Result<bool, wasm_bindgen::JsValue>;
}

pub(super) fn room_mode() -> RoomMode {
    RoomMode::parse(
        store()
            .ok()
            .and_then(|s| s.get_item(ROOMS).ok().flatten())
            .as_deref(),
    )
}

pub(super) fn save_rooms(mode: RoomMode) -> Result<(), String> {
    remember(ROOMS, mode.key(), "Could not save the 3D Rooms setting.")
}

pub(super) fn apply_room_preference(media: &HtmlVideoElement, mode: RoomMode) -> Result<bool, String> {
    save_rooms(mode)?;
    // A declined device-fullscreen request can leave an inline presentation
    // marker. Explicit room choices retire that marker on this same decoder.
    if !television::native(media) { presentation::cancel(media); }
    let enabled = mode.use_rooms(|| rooms_ready().unwrap_or(false));
    television::flag(media, DIRECT, !enabled);
    television::flag(media, "data-plain-player", !enabled);
    if enabled {
        let _ = media.style().set_property("touch-action", "none");
    } else {
        // The fixed seat can cover the entire viewport while the room loads.
        // Restore the decoder's original safe-area and gesture rules before
        // the direct toolbar measures it, even when playback is paused.
        clear_tube(media);
        if let Some(style) = media.get_attribute("data-before-set") {
            let _ = media.set_attribute("style", &style);
        }
    }
    media.set_controls(false);
    Ok(enabled)
}

pub(super) fn direct(media: &HtmlVideoElement) -> bool {
    media.has_attribute(DIRECT)
}

// Latch the route before assigning src or starting the library service.
// This is independent of transient system fullscreen / PiP attributes.
pub(super) fn prepare_player(media: &HtmlVideoElement, tile: &Tile) -> bool {
    // The music queue publishes verified credits once its decoder is admitted.
    #[cfg(feature = "static-site")]
    television::flag(media, "data-bluefin-song", super::shuffle::song(tile));
    let direct = (tile.screen_media() || tile.shelf == Shelf::Radio)
        && !room_mode().use_rooms(|| rooms_ready().unwrap_or(false));
    if direct {
        let _ = media.set_attribute(DIRECT, "");
        media.set_controls(false);
    } else {
        let _ = media.remove_attribute(DIRECT);
    }
    direct
}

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
    #[cfg(feature = "static-site")]
    {
        // Only public television is controlled here. Connected guides have their own sessions.
        prefs.directory = false;
        for source in bluefin_catalog::free_libraries::sources(Some(&prefs.country)) {
            if !super::catalog::web_source(&source.id) {
                prefs.sources.insert(source.id, false);
            }
        }
        for id in ["apple-books", "internet-archive", "radio-browser"] {
            prefs.sources.insert(id.into(), false);
        }
    }
    prefs.rooms = room_mode();
    prefs.skip_holidays = store
        .get_item("bluefin.gpui.skipHolidays")
        .ok()
        .flatten()
        .as_deref()
        == Some("true");
    prefs.glass = sync_glass(
        store
            .get_item("bluefin.gpui.glass")
            .ok()
            .flatten()
            .as_deref()
            != Some("false"),
    );
    prefs.top_bar = match store
        .get_item("bluefin.gpui.topBar")
        .ok()
        .flatten()
        .as_deref()
    {
        Some("true") => true,
        Some("false") => false,
        _ => android_tv(),
    };
    Ok(prefs)
}

#[cfg(feature = "static-site")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = bluefinHomeProgress)]
    pub fn home_progress(waiting: bool, done: u8, total: u8, rate: f64) -> bool;
    #[wasm_bindgen(js_name = bluefinUseHls)]
    fn use_hls(video: &HtmlVideoElement) -> bool;
    #[wasm_bindgen(js_name = bluefinStartStream)]
    fn start_stream(video: &HtmlVideoElement, url: &str);
    #[wasm_bindgen(js_name = bluefinStopStream)]
    fn stop_stream(video: &HtmlVideoElement);
    #[wasm_bindgen(js_name = bluefinPlaying)]
    pub fn playing(video: &web_sys::Element, title: &str, artist: &str, shareable: bool);
    #[wasm_bindgen(js_name = bluefinCredits)]
    fn credits(video:&web_sys::Element, record:&str);
    #[wasm_bindgen(js_name = bluefinStopped)]
    pub fn stopped(video: &web_sys::Element);
    #[wasm_bindgen(js_name = bluefinDocked)]
    pub fn docked(compact: bool) -> bool;
    #[wasm_bindgen(js_name = bluefinCanRoute)]
    pub fn can_route() -> bool;
    #[wasm_bindgen(js_name = bluefinRoute)]
    pub fn route();
    #[wasm_bindgen(js_name = bluefinCanShare)]
    pub fn can_share() -> bool;
    #[wasm_bindgen(js_name = bluefinShare)]
    pub fn share();
}
// A remembered browser may resume signed shares. Direct account
// invitations belong to the separate user-verified profile.
#[cfg(feature = "static-site")]
pub(super) fn accepts_account_invitation() -> bool {
    use js_sys::Reflect;
    persistent_connect()
        && Reflect::get(&js_sys::global(), &"bluefinConnectStorage".into())
            .and_then(|profile| Reflect::get(&profile, &"passkeyProfile".into()))
            .is_ok_and(|flag| flag.as_bool() == Some(true))
}

// A missing binding must never select an unscoped IndexedDB vault.
pub(super) fn persistent_connect() -> bool {
    use js_sys::Reflect;
    cfg!(feature = "static-site")
        && Reflect::get(&js_sys::global(), &"bluefinConnectStorage".into())
            .ok()
            .is_some_and(|profile| {
                ["deviceKey", "libraryKey"].iter().all(|key| {
                    Reflect::get(&profile, &(*key).into()).is_ok_and(|value| value.is_object())
                })
            })
}
#[cfg(feature = "static-site")]
pub fn restore_connect() -> bool {
    store()
        .ok()
        .and_then(|s| s.get_item("bluefin.gpui.rememberLinks").ok().flatten())
        .as_deref()
        == Some("true")
}
#[cfg(feature = "static-site")]
pub fn find_library() -> Result<(), String> {
    remember(
        "bluefin.gpui.findLibrary",
        "true",
        "Could not start library discovery.",
    )
}
#[cfg(feature = "static-site")]
pub fn remember_connect(value: bool) -> Result<(), String> {
    if !persistent_connect() {
        return Ok(());
    }
    remember(
        "bluefin.gpui.findLibrary",
        "false",
        "Could not finish library discovery.",
    )?;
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
#[path = "captions.rs"]
mod captions;
#[path = "presentation.rs"]
pub(crate) mod presentation;
#[path = "tv_controls.rs"]
pub(crate) mod television;

enum Update {
    Guide(String),
    #[cfg(feature = "static-site")]
    Tracks,
    Room,
    Rooms(RoomMode),
    Light(crate::room::Light),
    Turn(f32, f32),
    Move,
    Zoom(f32),
    Reset,
    Curve,
    Lines,
    State,
    Exit,
    Gesture(super::dismiss::Drag),
}

// HLS owns recovery while attached. A decoder reset can emit native errors
// before the next fragment arrives. Only its final failure ends playback.
pub(super) fn playback_failed(video: &HtmlVideoElement) -> bool {
    video.has_attribute("data-stream-failed")
        || (!video.has_attribute("data-hls-managed")
            && video
                .error()
                .is_some_and(|e| e.code() != web_sys::MediaError::MEDIA_ERR_ABORTED))
}

struct Checkpoint {
    _controls: Option<television::Controls>,
    _captions: Option<captions::Captions>,
    #[cfg(not(feature = "static-site"))]
    output: std::rc::Rc<std::cell::Cell<f32>>,
    key: Option<super::progress::Key>,
    updates: std::cell::RefCell<Option<futures_channel::mpsc::UnboundedReceiver<Update>>>,
    listener: wasm_bindgen::closure::Closure<dyn Fn(web_sys::Event)>,
}
impl Checkpoint {
    const EVENTS: &'static [&'static str] = &[
        "bluefin-tracks",
        "bluefin-playback-state",
        "loadedmetadata",
        "resize",
        "waiting",
        "volumechange",
        "timeupdate",
        "seeked",
        "pause",
        "ended",
        "playing",
        "error",
        "fullscreenchange",
        "webkitfullscreenchange",
        "webkitbeginfullscreen",
        "webkitendfullscreen",
        "webkitpresentationmodechanged",
        "enterpictureinpicture",
        "leavepictureinpicture",
        "play",
        "emptied",
        "keydown",
        "pointerdown",
        "pointermove",
        "pointerup",
        "pointercancel",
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
        // Closing or backgrounding during startup must not erase a bookmark.
        if value != 0 {
            key.save(value.min(total), total);
        }
    }
    fn attach(media: &HtmlVideoElement, tile: &Tile) -> Option<Self> {
        presentation::inline_only(media);
        let live = matches!(tile.shelf, Shelf::Live | Shelf::Radio) || media.id() == "media";
        let key = super::progress::Key::new(tile);
        let target = key.clone();
        let video = media.clone();
        let last = std::cell::Cell::new(0u64);
        let (tx, rx) = futures_channel::mpsc::unbounded();
        let radio = tile.shelf == Shelf::Radio;
        #[cfg(not(feature = "static-site"))]
        let output = std::rc::Rc::new(std::cell::Cell::new(1.0));
        #[cfg(not(feature = "static-site"))]
        let volume = output.clone();
        let television = tile.screen_media();
        if television {
            // Snapshot once per decoder attachment, before any room projection.
            let _ = media.set_attribute("data-before-set", &media.style().css_text());
            if !direct(media) {
                let _ = media.style().set_property("touch-action", "none");
            }
        }
        let captions = if television {
            captions::Captions::attach(media, tx.clone())
        } else {
            None
        };
        let controls = television
            .then(|| television::Controls::new(media, &tile.title, tx.clone()))
            .flatten();
        let swipe = std::cell::RefCell::new(super::dismiss::Pull::default());
        let origin = std::cell::Cell::new((0., 0., 0., 0.));
        let listener =
            wasm_bindgen::closure::Closure::wrap(Box::new(move |event: web_sys::Event| {
                let position = video.current_time() as u64;
                let kind = event.type_();
                #[cfg(feature = "static-site")]
                if kind == "bluefin-tracks" {
                    let _ = tx.unbounded_send(Update::Tracks);
                    return;
                }
                presentation::pip_event(&video, &kind);
                // Packaged hosts publish a local output scalar only on volume
                // changes. Never poll the device or read it on the public web.
                #[cfg(not(feature = "static-site"))]
                if radio && matches!(kind.as_str(), "playing" | "volumechange") {
                    volume.set(
                        video
                            .owner_document()
                            .and_then(|d| d.document_element())
                            .and_then(|e| e.get_attribute("data-bluefin-output"))
                            .and_then(|s| s.parse::<f32>().ok())
                            .filter(|v| (0.0..=1.0).contains(v))
                            .unwrap_or(1.),
                    );
                }
                // Some broadcasters disallow sampling but permit their media
                // to play. Retry once without an analyser or credentials flag.
                if (radio || television)
                    && !direct(&video)
                    && kind == "error"
                    && playback_failed(&video)
                    && video.cross_origin().is_some()
                    && video.get_attribute("data-bluefin-sampled").is_none()
                {
                    video.set_cross_origin(None);
                    video.load();
                    Player::play(&video);
                    return;
                }
                if (radio || television)
                    && !direct(&video)
                    && kind == "playing"
                    && video.cross_origin().is_some()
                {
                    let _ = video.set_attribute("data-bluefin-sampled", "");
                }
                if television {
                    if matches!(
                        kind.as_str(),
                        "loadedmetadata" | "playing" | "webkitbeginfullscreen"
                    ) {
                        captions::sync(&video, false);
                    }
                    presentation::event(&video, &kind);
                }
                if let Some(event) = event.dyn_ref::<web_sys::PointerEvent>() {
                    if !direct(&video)
                        && event.pointer_type() == "touch"
                        && !video.hidden()
                        && !video.owner_document().is_some_and(|d| {
                            d.fullscreen_element().as_ref().is_some_and(|e| {
                                e == <HtmlVideoElement as AsRef<web_sys::Element>>::as_ref(&video)
                            })
                        })
                    {
                        let x = event.client_x() as f32;
                        let y = event.client_y() as f32;
                        // Local offsets move with the translated video. Freeze its
                        // bounds at touch-down, then track in viewport coordinates.
                        if kind == "pointerdown" {
                            origin.set((
                                x - event.offset_x() as f32,
                                y - event.offset_y() as f32,
                                video.client_width() as f32,
                                video.client_height() as f32,
                            ));
                        }
                        let (left, top, width, height) = origin.get();
                        if let Some(drag) = swipe.borrow_mut().player(
                            i64::from(event.pointer_id()) as u64,
                            &kind,
                            x - left,
                            y - top,
                            width,
                            height,
                        ) {
                            let _ = tx.unbounded_send(Update::Gesture(drag));
                        }
                    }
                    return;
                }
                let dismiss = kind == "keydown"
                    && js_sys::Reflect::get(&event, &"key".into())
                        .ok()
                        .and_then(|k| k.as_string())
                        .as_deref()
                        == Some("Escape")
                    && video
                        .owner_document()
                        .is_none_or(|d| d.fullscreen_element().is_none());
                if dismiss
                    || (television && kind == "seeked")
                    || (radio && kind == "volumechange")
                    || matches!(
                        kind.as_str(),
                        "pause"
                            | "bluefin-playback-state"
                            | "loadedmetadata"
                            | "resize"
                            | "waiting"
                            | "playing"
                            | "ended"
                            | "error"
                            | "fullscreenchange"
                            | "webkitfullscreenchange"
                            | "webkitendfullscreen"
                            | "webkitbeginfullscreen"
                            | "webkitpresentationmodechanged"
                    )
                {
                    let _ = tx.unbounded_send(if dismiss { Update::Exit } else { Update::State });
                }
                if live {
                    return;
                }
                // WebKit sends resize with HAVE_METADATA and currentTime=0
                // before loadedmetadata. Only playback events may write the
                // playhead, otherwise the old position is gone before we seek.
                match kind.as_str() {
                    "loadedmetadata" => {
                        let start = target.position() as f64 / 1000.;
                        if start > 0. && start < video.duration() && video.current_time() < 1. {
                            video.set_current_time(start);
                        }
                    }
                    event if super::progress::records_position(event, last.get(), position) => {
                        last.set(position);
                        Self::save(&target, &video);
                    }
                    _ => (),
                }
            }) as Box<dyn Fn(web_sys::Event)>);
        for kind in Self::EVENTS {
            let _ = media.add_event_listener_with_callback(kind, listener.as_ref().unchecked_ref());
        }
        if let Some(w) = web_sys::window() {
            for kind in ["pagehide", "pageshow"] {
                let _ = w.add_event_listener_with_callback(kind, listener.as_ref().unchecked_ref());
            }
        }
        if let Some(doc) = media.owner_document() {
            let _ = doc.add_event_listener_with_callback(
                "visibilitychange", listener.as_ref().unchecked_ref(),
            );
        }
        Some(Self {
            _controls: controls,
            _captions: captions,
            #[cfg(not(feature = "static-site"))]
            output,
            key: (!live).then_some(key),
            listener,
            updates: std::cell::RefCell::new(Some(rx)),
        })
    }
    fn detach(&self, media: &HtmlVideoElement) {
        presentation::inline_only(media);
        if let Some(key) = &self.key {
            Self::save(key, media);
        }
        for attr in [
            DIRECT,
            "data-cc-choice",
            "data-cc-available",
            "data-cc-active",
        ] {
            let _ = media.remove_attribute(attr);
        }
        presentation::cancel(media);
        television::collapse(media);
        media.set_controls(true);
        clear_tube(media);
        reset_presentation(media);
        for kind in Self::EVENTS {
            let _ = media
                .remove_event_listener_with_callback(kind, self.listener.as_ref().unchecked_ref());
        }
        if let Some(w) = web_sys::window() {
            for kind in ["pagehide", "pageshow"] {
                let _ = w.remove_event_listener_with_callback(
                    kind,
                    self.listener.as_ref().unchecked_ref(),
                );
            }
        }
        if let Some(doc) = media.owner_document() {
            let _ = doc.remove_event_listener_with_callback(
                "visibilitychange",
                self.listener.as_ref().unchecked_ref(),
            );
        }
    }
}
pub struct Player(
    pub(super) HtmlVideoElement,
    Option<Checkpoint>,
    Option<web_sys::HtmlElement>,
    pub(crate) Option<std::rc::Rc<super::radio_audio::RadioAudio>>,
);
impl Player {
    #[cfg(not(feature = "static-site"))]
    pub fn output_volume(&self) -> f32 {
        self.1.as_ref().map_or(1., |c| c.output.get())
    }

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
        if let Some(checkpoint) = &self.1 {
            checkpoint.observe(self.0.clone(), false, cx);
        }
    }
    pub fn new(item: &Tile) -> Result<Self, String> {
        #[cfg(feature = "static-site")]
        if item.source == super::browser_files::CARD {
            let handle = item.plan["libraryHandle"].as_str().ok_or("Choose this title again.")?;
            let url = super::browser_files::library_media(handle)
                .map_err(|_| "Library access ended. Check your loan.")?;
            let player = Self::with_source(item, &url)?;
            super::browser_files::attach_library(handle, &player.0)
                .map_err(|_| "This library session has ended.")?;
            return Ok(player);
        }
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
        let src = if item.source == "broadcasters" && item.shelf == Shelf::Live {
            #[cfg(feature = "static-site")]
            { super::starter::program(&item.id) }
            #[cfg(not(feature = "static-site"))]
            { None }
        } else if item.source == "iptv-org" {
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
        let playlist = item.plan["mimeType"] == "application/vnd.apple.mpegurl"
            || src
                .split('?')
                .next()
                .is_some_and(|s| s.to_ascii_lowercase().ends_with(".m3u8"));
        let needs_hls = playlist
            && video
                .can_play_type("application/vnd.apple.mpegurl")
                .is_empty();
        // A tentative HLS capability in Chromium can play the picture while
        // dropping WebVTT renditions. Use MSE for tracks when available,
        // preserving Apple’s native AirPlay and caption pipeline.
        #[cfg(feature = "static-site")]
        let needs_hls = needs_hls || (playlist && use_hls(&video));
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
        video.set_attribute("playsinline", "").map_err(|_| err)?;
        let _ = video
            .style()
            .set_property("touch-action", "pan-x pinch-zoom");
        let native = prepare_player(&video, item);
        let checkpoint = Checkpoint::attach(&video, item);
        video.set_controls(!item.screen_media() || checkpoint.is_none());
        video.set_autoplay(true);
        video
            .set_attribute("referrerpolicy", "no-referrer")
            .map_err(|_| err)?;
        if native && item.shelf == Shelf::Radio {
            let _ = video.style().set_property("height", "64px");
        } else if matches!(item.shelf, Shelf::Music | Shelf::Audiobooks)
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
            !needs_hls && item.source != super::browser_files::CARD && src.starts_with("https://"),
        );
        #[cfg(feature="static-site")]
        if item.plan.get("creditLinks").is_some() {
            credits(&video,&serde_json::json!({"title":item.title,"text":item.credit,"url":item.source_url,
                "license":item.plan["item"]["license"]["url"],"links":item.plan["creditLinks"]}).to_string());
        }
        let radio = (item.shelf == Shelf::Radio && !native)
            .then(super::radio_audio::RadioAudio::open)
            .flatten()
            .map(std::rc::Rc::new);
        #[cfg(feature = "static-site")]
        if needs_hls {
            start_stream(&video, src);
            if item.screen_media() {
                television::launch(&video);
            }
            return Ok(Self(video, checkpoint, return_focus, radio));
        }
        // Give native HLS the same opportunity to feed the GPU as direct
        // files. Checkpoint retries an initial CORS failure once without
        // the attribute, keeping the native decoder and compositor spill.
        if (radio.is_some() && !playlist)
            || (!native && item.screen_media() && src.starts_with("https://"))
        {
            video.set_cross_origin(Some("anonymous"));
        }
        video.set_src(src);
        if cinema || item.shelf == Shelf::Radio {
            // Keep the native decoder and caption controls in Bluefin.
            // The viewer can still explicitly present the video fullscreen.
            Self::play(&video);
        }
        if item.screen_media() && !video.hidden() {
            television::launch(&video);
        }
        Ok(Self(video, checkpoint, return_focus, radio))
    }
    pub fn toggle(&self) {
        if self.0.paused() {
            if let Some(audio) = &self.3 {
                audio.resume();
            }
            Self::play(&self.0);
        } else {
            let _ = self.0.pause();
        }
    }
    pub fn state(&self) -> (bool, bool, String) {
        let failed = playback_failed(&self.0);
        (
            self.0.paused(),
            self.0.ended() || failed,
            if failed {
                "Playback unavailable".into()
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
            focus_in_place(&receiver);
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

const CHECKS: &str = "bluefin.gpui.liveChecks.v1";
pub(super) fn saved_checks() -> u8 {
    store()
        .ok()
        .and_then(|s| s.get_item(CHECKS).ok().flatten())
        .and_then(|s| s.parse().ok())
        .filter(|&n| n <= 7)
        .unwrap_or(0)
}
pub(super) fn save_checks(mask: u8) -> Result<(), String> {
    remember(CHECKS, &mask.to_string(), "Could not save channel options.")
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
const SHELVES: &str = "bluefin.gpui.shelves.v1";
pub fn shelf_layout() -> Vec<String> {
    store()
        .ok()
        .and_then(|s| s.get_item(SHELVES).ok().flatten())
        .filter(|s| s.len() <= 12288)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
pub fn save_shelves(order: &[String]) -> Result<(), String> {
    remember(
        SHELVES,
        &serde_json::json!(order).to_string(),
        "Shelf layout could not be saved",
    )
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
    async fn fetch(
        url: &str,
        limit: usize,
        signal: &AbortSignal,
        prefix: bool,
    ) -> Result<js_sys::Array, JsValue>;
    #[cfg(feature = "static-site")]
    #[wasm_bindgen(js_name = jpegText)]
    fn encode(bytes: &[u8]) -> String;
}

async fn bytes(url: &str, limit: usize, signal: &AbortSignal) -> Result<(Vec<u8>, String), String> {
    let pair = fetch(url, limit, signal, false)
        .await
        .map_err(|_| "The publisher did not allow this browser to load the item.")?;
    Ok((
        js_sys::Uint8Array::new(&pair.get(0)).to_vec(),
        pair.get(1).as_string().unwrap_or_default(),
    ))
}

pub(super) async fn playable_stream(source: String) -> Result<bool, String> {
    use super::live_probe::{self, Target};
    let guard = RequestGuard(web_sys::AbortController::new().map_err(|_| "Unavailable")?);
    let signal = guard.0.signal();
    let check = async {
        let mut url = bluefin_catalog::external_sources::public_url(&source).ok()?;
        for _ in 0..3 {
            let (manifest, _) = bytes(url.as_str(), 256 * 1024, &signal).await.ok()?;
            match live_probe::next(&url, &manifest)? {
                Target::Playlist(child) => url = child,
                Target::Media(segment) => {
                    let pair = fetch(segment.as_str(), 2048, &signal, true).await.ok()?;
                    return Some(live_probe::media_prefix(
                        &js_sys::Uint8Array::new(&pair.get(0)).to_vec(),
                    ));
                }
            }
        }
        None
    };
    use futures_util::future::{Either, select};
    Ok(matches!(
        select(std::pin::pin!(check), std::pin::pin!(delay(5000))).await,
        Either::Left((Some(true), _))
    ))
}

async fn read_json(url: &str, limit: usize, signal: &AbortSignal) -> Result<Value, String> {
    let (data, _) = bytes(url, limit, signal).await?;
    serde_json::from_slice(&data).map_err(|_| "Invalid provider response".into())
}

pub(super) async fn open_record(url: &str) -> Result<Value, String> {
    if !(url.starts_with("https://en.wikipedia.org/w/api.php?")
        || url.starts_with("https://all.api.radio-browser.info/json/stations/search?")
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
    #[cfg(feature = "static-site")]
    if item.source == super::browser_files::SOURCE {
        let id = item.id.clone();
        return Ok(super::instance::run(async move {
            let text = super::browser_files::read_text_file(&id).await.ok()
                .and_then(|s| s.as_string()).filter(|t| !t.trim().is_empty())
                .ok_or("Unable to read the selected UTF-8 text file.")?;
            Ok(Value::String(text))
        }));
    }
    #[cfg(feature = "static-site")]
    if item.source == "stories" && item.shelf == Shelf::Books && preferences()?.permits(item) {
        let text = super::starter::book(&item.id).ok_or("Unknown book")?;
        return Ok(super::instance::run(async move { Ok(Value::String(text.to_owned())) }));
    }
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

fn sync_glass(enabled: bool) -> bool {
    let Some(window) = web_sys::window() else {
        return enabled;
    };
    let glass = enabled
        && !window
            .match_media("(prefers-reduced-transparency: reduce), (prefers-contrast: more)")
            .ok()
            .flatten()
            .is_some_and(|m| m.matches());
    if let Some(body) = window.document().and_then(|d| d.body()) {
        if glass {
            let _ = body.remove_attribute("data-opaque");
            television::shell_lenses(&body);
        } else {
            let _ = body.set_attribute("data-opaque", "");
        }
    }
    glass
}

pub fn save_glass(enabled: bool) -> Result<(), String> {
    remember(
        "bluefin.gpui.glass",
        if enabled { "true" } else { "false" },
        "Couldn’t save the glass preference.",
    )?;
    sync_glass(enabled);
    Ok(())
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

// The connected-library service owns its media element and records its own
// position. Share the inline controls and back gesture without changing it.
pub(super) fn library_decoder() -> Option<HtmlVideoElement> {
    let doc = web_sys::window()?.document()?;
    if let Some(element) = doc.get_element_by_id("media") {
        return element.dyn_into().ok();
    }
    let video = doc
        .create_element("video")
        .ok()?
        .dyn_into::<HtmlVideoElement>()
        .ok()?;
    video.set_id("media");
    video.set_hidden(true);
    video.set_controls(true);
    video.set_attribute("playsinline", "").ok()?;
    presentation::inline_only(&video);
    doc.body()?.append_child(&video).ok()?;
    Some(video)
}

pub(super) struct LibraryVideo(HtmlVideoElement, Checkpoint);
impl LibraryVideo {
    pub(super) fn attach(tile: &Tile, cx: &mut gpui::Context<super::Bluefin>) -> Option<Self> {
        let media = web_sys::window()?
            .document()?
            .get_element_by_id("media")?
            .dyn_into::<HtmlVideoElement>()
            .ok()?;
        if media.hidden() {
            return None;
        }
        let _ = media
            .style()
            .set_property("touch-action", "pan-x pinch-zoom");
        let checkpoint = Checkpoint::attach(&media, tile)?;
        checkpoint.observe(media.clone(), true, cx);
        Some(Self(media, checkpoint))
    }
}
impl Drop for LibraryVideo {
    fn drop(&mut self) {
        reset_presentation(&self.0);
        if let Some(style) = self.0.get_attribute("data-before-set") {
            let _ = self.0.set_attribute("style", &style);
            let _ = self.0.remove_attribute("data-before-set");
        }
        self.1.detach(&self.0);
    }
}
impl Checkpoint {
    fn observe(
        &self,
        media: HtmlVideoElement,
        library: bool,
        cx: &mut gpui::Context<super::Bluefin>,
    ) {
        use futures_util::StreamExt;
        let Some(mut rx) = self.updates.borrow_mut().take() else {
            return;
        };

        cx.spawn(async move |owner, cx| {
            while let Some(update) = rx.next().await {
                if owner
                    .update(cx, |ui, cx| {
                        let active = match &ui.player {
                            Some(super::instance::Player::Public(current)) => {
                                !library && current.0 == media
                            }
                            Some(super::instance::Player::Library(..)) => library,
                            None => ui.video_element().is_some_and(|v| v == media),
                        };
                        if active {
                            // A lost connection is local to this attempt. Keep the
                            // verified channel available for a subsequent retry.
                            if playback_failed(&media)
                                && media.error().is_some_and(|e| {
                                    e.code() == web_sys::MediaError::MEDIA_ERR_SRC_NOT_SUPPORTED
                                })
                                && let Some(t) =
                                    ui.playing.as_ref().filter(|t| t.shelf == Shelf::Live)
                            {
                                ui.guide.directory.reject(&t.id);
                            }
                            match update {
                                #[cfg(feature = "static-site")]
                                Update::Tracks => ui.video_tracks(cx),
                                Update::Guide(action) => ui.queue_video_guide(action),
                                Update::State => (),
                                Update::Room => ui.enter_room(cx),
                                Update::Rooms(mode) => ui.choose_room_mode(mode, cx),
                                Update::Light(key) => ui.room.adjust(key),
                                Update::Zoom(step) => ui.room.studio.zoom_by(step),
                                Update::Move => ui.room.studio.pan = !ui.room.studio.pan,
                                Update::Reset => ui.room.studio.reset(),
                                Update::Lines => ui.room.lines = !ui.room.lines,
                                Update::Curve => ui.room.curved = !ui.room.curved,
                                Update::Turn(dx, dy) => ui.room.studio.turn(dx, dy),
                                Update::Exit => ui.dismiss_video = true,
                                Update::Gesture(drag) => ui.slide.input(drag, super::motion::now()),
                            }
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
}

pub(super) fn native_surface(video: &HtmlVideoElement) {
    if video.has_attribute("data-bluefin-surface") {
        let _ = video.remove_attribute("data-bluefin-surface");
        let _ = video.style().remove_property("opacity");
        let _ = video.style().remove_property("pointer-events");
    }
}
pub(super) fn mesh_surface(video: &HtmlVideoElement) {
    if !video.has_attribute("data-bluefin-surface") {
        clear_tube(video);
        let _ = video.style().set_property("opacity", "0");
        let _ = video.style().set_property("pointer-events", "none");
        let _ = video.set_attribute("data-bluefin-surface", "phosphor");
    }
}
pub(super) fn clear_tube(video: &HtmlVideoElement) {
    native_surface(video);
    if video.has_attribute("data-bluefin-tube") {
        let _ = video.remove_attribute("data-bluefin-tube");
        let _ = video.style().remove_property("clip-path");
        let _ = video.style().remove_property("pointer-events");
        let _ = video.style().remove_property("background-color");
        let _ = video.style().remove_property("filter");
        if let Some(e) = video
            .owner_document()
            .and_then(|d| d.get_element_by_id("bluefin-tube-glass"))
        {
            e.remove();
        }
    }
}
pub(super) fn set_tube(
    video: &HtmlVideoElement,
    raster: Option<super::room::Raster>,
    curved: bool,
    heritage: bool,
    lamp: [f32; 4],
) {
    let Some(doc) = video.owner_document() else {
        return;
    };
    native_surface(video);
    let style = video.style();
    if television::native(video) {
        clear_tube(video);
        return;
    }
    let glass = doc.get_element_by_id("bluefin-tube-glass").or_else(|| {
        let e = doc.create_element("div").ok()?;
        e.set_id("bluefin-tube-glass");
        // Fixed local SVG with a small displacement map. No station or
        // user data enters this markup and there is no canvas pixel readback.
        e.set_inner_html(include_str!("../assets/tube.svg"));
        e.set_attribute("aria-hidden", "true").ok()?;
        doc.body()?.append_child(&e).ok()?;
        Some(e)
    });
    let Some(glass) = glass.and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) else {
        return;
    };
    let _ = video.set_attribute("data-bluefin-tube", "");
    if heritage {
        let _ = style.set_property("pointer-events", "none");
    } else {
        let _ = style.remove_property("pointer-events");
    }
    // The ring is a separate casting in the cabinet render. Clip at
    // its inner contact surface, including with the optical effect off.
    let clip = if heritage {
        include_str!("../assets/aperture.css").trim()
    } else {
        "inset(0 round 7% / 10%)"
    };
    let _ = style.set_property("clip-path", clip);
    let _ = style.set_property("background-color", "#05080a");
    let filter = if heritage {
        "url(#bluefin-phosphor)"
    } else {
        "url(#bluefin-bow)"
    };
    if curved {
        let _ = style.set_property("filter", filter);
    } else {
        let _ = style.remove_property("filter");
    }
    // Piecewise cosine over one pitch. The browser tiles this layer, so
    // no CPU loop runs over frames or reads a single pixel of video.
    let lines = raster.map_or_else(String::new, |r| {
        let pitch=r.pitch;
        let half=pitch*0.5;
        let a=r.shade;
        let q=a*0.5;
        format!("repeating-linear-gradient(180deg,rgba(0,0,0,{a:.4}) 0,rgba(0,0,0,{q:.4}) {:.4}px,transparent {half:.4}px,rgba(0,0,0,{q:.4}) {:.4}px,rgba(0,0,0,{a:.4}) {pitch:.4}px),",pitch*0.25,pitch*0.75)
    });
    let css = glass.style();
    let _ = css.set_property("position", "absolute");
    let _ = css.remove_property("transform");
    let _ = css.set_property("pointer-events", "none");
    let _ = css.set_property("z-index", "11");
    let _ = css.set_property("clip-path", clip);
    // The raster and video use the same deflection coordinates. Keep
    // the edge shadow even if a platform only supports planar playback.
    if heritage && curved && raster.is_some_and(|r| r.shade > 0.) {
        let _ = css.set_property("filter", filter);
    } else {
        let _ = css.remove_property("filter");
    }
    let _ = css.set_property("background", &format!("{lines}radial-gradient(ellipse 75% 78% at 50% 51%,transparent 45%,rgba(8,15,21,.09) 76%,rgba(3,6,9,.50) 94%),radial-gradient(ellipse 74% 32% at 26% -6%,rgba({:.0},{:.0},{:.0},{:.3}),transparent 97%)",255.*lamp[0],255.*lamp[1],255.*lamp[2],0.21*lamp[3]));
    if heritage {
        let _ = css.set_property(
            "box-shadow",
            "inset 0 1px 5px #02040599, inset 0 0 2px #04070a80",
        );
    } else {
        let _ = css.remove_property("box-shadow");
    }
    for key in ["left", "top", "width", "height"] {
        if let Ok(value) = style.get_property_value(key) {
            let _ = css.set_property(key, &value);
        }
    }
}

pub(super) fn turn_tube(video: &HtmlVideoElement, cosine: f32) {
    let transform = format!("scaleX({})", if cosine < 0.13 { 0. } else { cosine });
    let _ = video.style().set_property("transform", &transform);
    if let Some(glass) = video
        .owner_document()
        .and_then(|d| d.get_element_by_id("bluefin-tube-glass"))
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = glass.style().set_property("transform", &transform);
    }
}

fn reset_presentation(video: &HtmlVideoElement) {
    let css = video.style();
    let _ = css.remove_property("pointer-events");
    let _ = css.remove_property("border-radius");
}
impl super::Bluefin {
    pub(super) fn video_element(&self) -> Option<HtmlVideoElement> {
        let element = match self.player.as_ref().or_else(|| self.docked_player())? {
            super::instance::Player::Public(p) => &p.0,
            _ => &self.library_video.as_ref()?.0,
        };
        (!element.hidden()).then(|| element.clone())
    }
}

// GPUI reports bounds in canvas CSS pixels. The canvas starts at the document
// origin, including when Safari scrolls it behind the browser bars. Keep the
// decoder and glass in that same space. A fixed layer would add scrollY twice.
pub(super) fn place_video(video: &HtmlVideoElement, b: gpui::Bounds<gpui::Pixels>, radius: f32) {
    // GPUI can paint a frame queued before the native presentation began.
    // The system owns this decoder's geometry until it returns inline.
    if matches!(
        video.get_attribute("data-native-player").as_deref(),
        Some("fullscreen" | "video" | "pip")
    )
        || television::native(video)
    {
        return;
    }
    // A previously scheduled seat paint must not stretch a decoder that
    // already switched back to direct playback. Mini previews still move.
    if direct(video) && radius == 0. {
        television::place_direct(video);
        return;
    }
    let css = video.style();
    let _ = css.set_property("position", "absolute");
    let _ = css.set_property("transform", "none");
    let _ = css.set_property("max-height", "none");
    let _ = css.set_property("object-fit", "contain");
    for (key, value) in [
        ("left", b.left()),
        ("top", b.top()),
        ("width", b.size.width),
        ("height", b.size.height),
        ("border-radius", gpui::px(radius)),
    ] {
        let _ = css.set_property(key, &format!("{:.2}px", f32::from(value)));
    }
    if radius > 0. {
        let _ = css.set_property("pointer-events", "none");
    } else if !video.has_attribute("data-bluefin-tube") {
        let _ = css.remove_property("pointer-events");
    }
}

const PUZZLES: &str = "bluefin.gpui.puzzles.v1";
pub(super) fn game_save() -> Option<serde_json::Value> {
    serde_json::from_str(&store().ok()?.get_item(PUZZLES).ok()??).ok()
}
pub(super) fn save_game(value: serde_json::Value) -> bool {
    remember(PUZZLES, &value.to_string(), "Couldn’t save puzzle.").is_ok()
}

pub(super) fn game_battery_read(key: &str) -> Option<String> {
    store().ok()?.get_item(key).ok().flatten()
}
pub(super) fn game_battery_write(key: &str, expected: Option<&str>, value: &str) -> bool {
    let Ok(storage) = store() else { return false };
    let Ok(current) = storage.get_item(key) else { return false };
    if current.as_deref() != expected || storage.set_item(key, value).is_err() {
        return false;
    }
    notify_host("bluefin-preferences");
    true
}
