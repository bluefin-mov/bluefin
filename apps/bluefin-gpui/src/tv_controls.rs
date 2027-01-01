//! A small set of real buttons above both the GPU pass and the browser's
//! video plane. All button geometry comes from the same cabinet projection.
use super::{Update, presentation};
use crate::{dismiss::Pull, room::Light};
use futures_channel::mpsc::UnboundedSender;
use gpui::{Bounds, Pixels};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{HtmlElement, HtmlVideoElement};

const EXPANDED: &str = "data-tv-expanded";
const OWNER: &str = "data-tv-fullscreen";
const EVENTS: &[&str] = &[
    "reveal",
    "click",
    "input",
    "change",
    "focusin",
    "keydown",
    "pointerdown",
    "pointermove",
    "pointerup",
    "pointercancel",
];

pub(crate) fn expanded(v: &HtmlVideoElement) -> bool {
    v.has_attribute(EXPANDED)
}

pub(crate) fn native(v: &HtmlVideoElement) -> bool {
    v.owner_document()
        .and_then(|d| current(&d))
        .is_some_and(|el| &el == <HtmlVideoElement as AsRef<web_sys::Element>>::as_ref(v))
}

// Track only fullscreen sessions started by this player. An already
// fullscreen Bluefin window belongs to its user, even after TV is closed.
// REQUEST records intent. PENDING belongs to the outstanding browser
// promise, which can resolve after a swipe, dismissal or decoder removal.
const REQUEST: &str = "data-tv-request";
const PENDING: &str = "data-tv-pending";
const FULLSCREEN_EVENTS: [&str; 4] = [
    "fullscreenchange",
    "webkitfullscreenchange",
    "fullscreenerror",
    "webkitfullscreenerror",
];

fn current(d: &web_sys::Document) -> Option<web_sys::Element> {
    d.fullscreen_element().or_else(|| {
        js_sys::Reflect::get(d, &"webkitFullscreenElement".into())
            .ok()?
            .dyn_into()
            .ok()
    })
}

fn settle(value: wasm_bindgen::JsValue, video: Option<HtmlVideoElement>) {
    if let Ok(promise) = value.dyn_into::<js_sys::Promise>() {
        if let Some(v) = &video {
            let _ = v.set_attribute(PENDING, "");
        }
        wasm_bindgen_futures::spawn_local(async move {
            let result = wasm_bindgen_futures::JsFuture::from(promise).await;
            let Some(v) = video else { return };
            let _ = v.remove_attribute(PENDING);
            if result.is_err() {
                // Retain in-page framing when fullscreen is unavailable or denied.
                let _ = v.remove_attribute(REQUEST);
                return;
            }
            let Some(d) = v.owner_document() else { return };
            if current(&d).is_none() || current(&d) != d.document_element() {
                let _ = v.remove_attribute(REQUEST);
                return;
            }
            // fullscreenchange can arrive on either side of the promise.
            // Only undo this player's cancelled entry, never native video
            // or a document that was already fullscreen before the request.
            if v.has_attribute(REQUEST) {
                let _ = v.remove_attribute(REQUEST);
                let _ = v.set_attribute(OWNER, "");
            } else if !v.has_attribute(OWNER) {
                exit_page(&d);
            }
        });
    }
}

pub(crate) fn collapse(video: &HtmlVideoElement) {
    let _ = video.remove_attribute(EXPANDED);
    let _ = video.remove_attribute(REQUEST);
    if video.has_attribute(OWNER) {
        let _ = video.remove_attribute(OWNER);
        if let Some(d) = video.owner_document()
            && current(&d).is_some()
            && current(&d) == d.document_element()
        {
            exit_page(&d);
        }
    }
}

fn exit_page(d: &web_sys::Document) {
    for name in ["exitFullscreen", "webkitExitFullscreen"] {
        if let Ok(method) = js_sys::Reflect::get(&d, &name.into())
            && let Some(f) = method.dyn_ref::<js_sys::Function>()
            && let Ok(result) = f.call0(&d)
        {
            settle(result, None);
            break;
        }
    }
}

// The room is the document, never a second canvas-backed movie. Safari on
// devices with video-only presentation can open the standalone app guide.
pub(crate) enum RoomScreen {
    Enter,
    Exit,
    Guide,
}

impl RoomScreen {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Enter => "Full screen room",
            Self::Exit => "Exit full screen room",
            Self::Guide => "How to hide browser bars",
        }
    }
}

pub(crate) fn room_screen(d: &web_sys::Document) -> Option<RoomScreen> {
    if let Some(element) = current(d) {
        return (Some(element) == d.document_element()).then_some(RoomScreen::Exit);
    }
    let window = d.default_view()?;
    if window.match_media("(display-mode: standalone), (display-mode: fullscreen)")
        .ok().flatten().is_some_and(|m| m.matches()) {
        return None;
    }
    let root = d.document_element()?;
    for (enabled, method) in [
        ("fullscreenEnabled", "requestFullscreen"),
        ("webkitFullscreenEnabled", "webkitRequestFullscreen"),
    ] {
        if js_sys::Reflect::get(d, &enabled.into()).ok().and_then(|v| v.as_bool()) != Some(false)
            && js_sys::Reflect::get(&root, &method.into()).is_ok_and(|v| v.is_function())
        {
            return Some(RoomScreen::Enter);
        }
    }
    d.get_element_by_id("install-guide").map(|_| RoomScreen::Guide)
}

pub(crate) fn toggle_room_screen(video: &HtmlVideoElement) {
    let Some(d) = video.owner_document() else { return };
    match room_screen(&d) {
        Some(RoomScreen::Exit) => exit_page(&d),
        Some(RoomScreen::Enter) => request_screen(video),
        Some(RoomScreen::Guide) => {
            if let Some(w) = d.default_view()
                && let Ok(event) = web_sys::Event::new("bluefin-install")
            {
                let _ = w.dispatch_event(&event);
            }
        }
        None => {}
    }
}

fn request_screen(video: &HtmlVideoElement) {
    let Some(d) = video.owner_document() else {
        return;
    };
    if current(&d).is_some() || video.has_attribute(REQUEST) {
        return;
    }
    let _ = video.set_attribute(REQUEST, "");
    // A rapid reopen can adopt the original request. Issuing a second
    // request could instead consume a new gesture or race the first one.
    if video.has_attribute(PENDING) {
        return;
    }
    if let Some(result) = request_page(&d, true) {
        settle(result, Some(video.clone()));
    } else {
        let _ = video.remove_attribute(REQUEST);
    }
}

fn request_page(d: &web_sys::Document, legacy: bool) -> Option<wasm_bindgen::JsValue> {
    let root = d.document_element()?;
    let options = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&options, &"navigationUI".into(), &"hide".into());
    for name in ["requestFullscreen", "webkitRequestFullscreen"] {
        if let Ok(method) = js_sys::Reflect::get(&root, &name.into())
            && let Some(f) = method.dyn_ref::<js_sys::Function>()
        {
            let result = if name == "requestFullscreen" {
                f.call1(&root, &options)
            } else if legacy {
                f.call0(&root)
            } else {
                continue;
            };
            if let Ok(result) = result {
                return Some(result);
            }
        }
    }
    None
}

// A live channel needs an asynchronous playback grant. Keep ownership of
// the fullscreen request with that grant until the decoder takes it over.
// Dropping a failed or cancelled tune also handles a late browser reply.
pub(crate) struct ChannelLaunch(Option<wasm_bindgen_futures::JsFuture>);
impl ChannelLaunch {
    pub(crate) fn request() -> Option<Self> {
        let d = web_sys::window()?.document()?;
        if !launch_activation(&d, !super::room_mode().use_rooms(|| super::rooms_ready().unwrap_or(false))) {
            return None;
        }
        let reply = request_page(&d, true)?
            .dyn_into::<js_sys::Promise>()
            .ok()?;
        Some(Self(Some(reply.into())))
    }
    pub(crate) fn attach(mut self, v: &HtmlVideoElement) {
        self.finish(Some(v.clone()));
    }
    fn finish(&mut self, v: Option<HtmlVideoElement>) {
        let Some(reply) = self.0.take() else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            if reply.await.is_err() {
                return;
            }
            let Some(d) = web_sys::window().and_then(|w| w.document()) else {
                return;
            };
            if current(&d).is_none() || current(&d) != d.document_element() {
                return;
            }
            if let Some(video) = v.filter(|v| v.is_connected()) {
                let _ = video.set_attribute(OWNER, "");
            } else {
                exit_page(&d);
            }
        });
    }
}
impl Drop for ChannelLaunch {
    fn drop(&mut self) {
        self.finish(None);
    }
}

// Request the document during Play, before media authorization and the
// asynchronous room load spend the gesture. Flat desktop playback keeps
// its existing size. Never take over native presentation or PiP.
pub(crate) fn launch(video: &HtmlVideoElement) {
    if !video.has_attribute("data-native-player")
        && let Some(d) = video.owner_document()
        && launch_activation(&d, super::direct(video))
    {
        request_screen(video);
    }
}

fn launch_activation(d: &web_sys::Document, flat: bool) -> bool {
    let Some(w) = d.default_view() else { return false };
    if !matches!(room_screen(d), Some(RoomScreen::Enter)) {
        return false;
    }
    if flat && !w.match_media("(any-pointer: coarse)").ok().flatten().is_some_and(|m| m.matches()) {
        return false;
    }
    // Older prefixed implementations enforce activation internally.
    js_sys::Reflect::get(&w.navigator(), &"userActivation".into())
        .and_then(|u| js_sys::Reflect::get(&u, &"isActive".into()))
        .ok().and_then(|v| v.as_bool()).unwrap_or(true)
}

// Keep a fullscreen room fullscreen when the movie returns. A new
// request may already own the page before fullscreenchange is delivered.
pub(crate) fn full_video(video: &HtmlVideoElement, enter: bool) {
    const KEEP: &str = "data-keep-room-fullscreen";
    if enter {
        let keep = video.has_attribute(REQUEST)
            || video.owner_document().is_some_and(|d| current(&d).is_some());
        flag(video, KEEP, keep);
        if !expanded(video) {
            expand(video);
        }
    } else if video.has_attribute(KEEP) {
        let _ = video.remove_attribute(KEEP);
        let _ = video.remove_attribute(EXPANDED);
    } else {
        if video.has_attribute(REQUEST)
            && video.owner_document().is_some_and(|d| {
                current(&d).is_some() && current(&d) == d.document_element()
            })
        {
            let _ = video.set_attribute(OWNER, "");
        }
        collapse(video);
    }
}

pub(crate) fn expand(video: &HtmlVideoElement) {
    if expanded(video) {
        collapse(video);
    } else {
        let _ = video.set_attribute(EXPANDED, "");
        request_screen(video);
    }
}

struct Contact {
    id: i32,
    start: (f32, f32),
    last: (f32, f32),
    size: (f32, f32),
    turn: Option<bool>,
}

fn method(video: &HtmlVideoElement, name: &str) -> Option<js_sys::Function> {
    js_sys::Reflect::get(video, &name.into())
        .ok()?
        .dyn_into()
        .ok()
}

fn notice(root: &HtmlElement, message: &str) {
    if let Ok(Some(text)) = root.query_selector(".notice") {
        text.set_text_content(Some(message));
        flag(&text, "hidden", message.is_empty());
    }
}

pub(crate) fn preference_error(video: &HtmlVideoElement, message: &str) {
    if let Some(root) = panel(video) {
        notice(&root, message);
    }
}

pub(crate) fn airplay(v: &HtmlVideoElement, panel: &HtmlElement) {
    #[cfg(feature = "static-site")]
    if super::can_route() {
        super::route();
        return;
    }
    if method(v, "webkitShowPlaybackTargetPicker").is_none_or(|f| f.call0(v).is_err()) {
        notice(panel, "Use your device’s output selector for AirPlay.");
    }
}

pub(crate) fn room_failed(video: &HtmlVideoElement) {
    if let Some(root) = panel(video) {
        notice(&root, "Room unavailable. Tap Rooms to try again.");
    }
}

pub(crate) fn pip(v: &HtmlVideoElement, root: &HtmlElement) {
    let panel = root.clone();
    presentation::request_pip(v, move || {
        notice(&panel, "Picture in Picture is unavailable for this video.");
    });
}

pub(crate) fn captions(v: &HtmlVideoElement) {
    super::captions::toggle(v);
}

// Place the press highlight in button-local pixels. No layout read or
// pointer tracking while the user is looking around the room.
pub(crate) fn highlight(event: &web_sys::Event) {
    if let Some(touch) = event.dyn_ref::<web_sys::PointerEvent>()
        && let Some(button) = touch
            .target()
            .and_then(|t| t.dyn_into::<HtmlElement>().ok())
        && button.tag_name() == "BUTTON"
    {
        let spot = format!("{}px {}px", touch.offset_x(), touch.offset_y());
        let _ = button.style().set_property("--press", &spot);
    }
}

// Small optical maps are generated once, on the first surface that needs
// glass. They contain no frame data, network URLs, or per-frame work.
fn lens_map(width: u32, height: u32, radius: f32) -> Option<String> {
    let canvas = web_sys::window()?
        .document()?
        .create_element("canvas")
        .ok()?
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .ok()?;
    canvas.set_width(width);
    canvas.set_height(height);
    let context = canvas
        .get_context("2d")
        .ok()??
        .dyn_into::<web_sys::CanvasRenderingContext2d>()
        .ok()?;
    let pixels = crate::material::displacement(width, height, radius);
    let data = web_sys::ImageData::new_with_u8_clamped_array_and_sh(
        wasm_bindgen::Clamped(&pixels),
        width,
        height,
    )
    .ok()?;
    context.put_image_data(&data, 0., 0.).ok()?;
    canvas
        .to_data_url()
        .ok()
        .filter(|s| s.starts_with("data:image/png;base64,"))
}

fn dock_lenses(root: &HtmlElement, prefix: &str) -> String {
    thread_local! {
        static MAPS: std::cell::OnceCell<[Option<String>;2]> = const {std::cell::OnceCell::new()};
    }
    let mut defs = String::from(
        r#"<svg aria-hidden="true" style="position:absolute;width:0;height:0;pointer-events:none"><defs>"#,
    );
    MAPS.with(|maps| {
        let maps = maps.get_or_init(|| [lens_map(192,76,14.), lens_map(52,24,12.)]);
        for (map, name, scale) in [(&maps[0], "deck", 44), (&maps[1], "pill", 38)] {
            if let Some(map) = map {
                let id = format!("bf-{prefix}-lens-{name}");
                defs.push_str(&format!(r#"<filter id="{id}" x="0" y="0" width="100%" height="100%" color-interpolation-filters="sRGB">
                    <feImage href="{map}" preserveAspectRatio="none" x="0" y="0" width="100%" height="100%" result="normal"/>
                    <feDisplacementMap in="SourceGraphic" in2="normal" scale="{scale}" xChannelSelector="R" yChannelSelector="G"/>
                </filter>"#));
                let _ = root.style().set_property(&format!("--bf-lens-{name}"), &format!("url(#{id})"));
            }
        }
    });
    defs.push_str("</defs></svg>");
    defs
}

// Notices may appear before a decoder has a room or transport. Keep their
// filters outside that transient subtree so a room switch cannot remove them.
pub(crate) fn shell_lenses(body: &HtmlElement) {
    if let Some(doc) = body.owner_document()
        && let Some(host) = doc.get_element_by_id("shell-lenses")
        && host.first_child().is_none()
    {
        host.set_inner_html(&dock_lenses(body, "shell"));
    }
}

#[wasm_bindgen::prelude::wasm_bindgen(module = "/jump-controls.js")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(js_name = bindJumpControls)]
    fn bind_jumps(root: &HtmlElement, store: Option<web_sys::Storage>);
}

/// Each button owns its effective duration, updated when either dock saves.
pub(crate) fn jump_seconds(root: &HtmlElement, action: &str) -> f64 {
    let (selector, sign) = if action == "forward" {
        ("[data-jump=forward]", 1.)
    } else {
        ("[data-jump=back]", -1.)
    };
    let seconds = root.query_selector(selector).ok().flatten()
        .and_then(|b| b.get_attribute("data-seconds"))
        .and_then(|s| s.parse::<std::num::NonZeroU32>().ok());
    sign * seconds.map_or(10., |s| f64::from(s.get()))
}

pub(crate) fn dock(root: &HtmlElement, markup: &str, room: bool) {
    let glass = super::store()
        .ok()
        .and_then(|s| s.get_item("bluefin.gpui.glass").ok().flatten())
        .as_deref()
        != Some("false");
    let glass = glass
        && !root
            .owner_document()
            .and_then(|d| d.body())
            .is_some_and(|b| b.has_attribute("data-opaque"));
    flag(root, "data-glass", glass);
    let mut transport = include_str!("../assets/transport.html").to_owned();
    if room {
        transport = transport
            .replace("data-action", "data-key")
            .replace("bf-playback", "room-playback")
            .replace("data-key=\"guide:", "data-action=\"guide:");
    }
    let lenses = if glass {
        dock_lenses(root, if room { "room" } else { "tv" })
    } else {
        String::new()
    };
    let content = markup.replace("<!--transport-->", &transport);
    root.set_inner_html(&format!(
        "<style>{}</style>{content}{lenses}",
        include_str!("../assets/media-dock.css")
    ));
    bind_jumps(root, super::store().ok());
}

fn tray(root: &HtmlElement, selected: &str) {
    sync_room_mode(root);
    for name in ["playback", "picture", "lighting", "rooms"] {
        let active = selected == name;
        if let Ok(Some(group)) = root.query_selector(&format!("#bf-{name}")) {
            flag(&group, "hidden", !active);
        }
        if name != "playback"
            && let Ok(Some(b)) = root.query_selector(&format!("[data-action={name}]"))
        {
            let _ = b.set_attribute("aria-expanded", if active { "true" } else { "false" });
        }
    }
    flag(root, "data-edit", selected != "playback");
}

pub(crate) fn sync_room_mode(root: &HtmlElement) {
    let mode = super::room_mode().key();
    for choice in ["on", "off", "auto"] {
        if let Ok(buttons) = root.query_selector_all(&format!(
            "[data-key=rooms-{choice}],[data-action=rooms-{choice}]"
        )) {
            for i in 0..buttons.length() {
                if let Some(button) = buttons
                    .item(i)
                    .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
                {
                    let _ = button.set_attribute(
                        "aria-pressed",
                        if choice == mode { "true" } else { "false" },
                    );
                }
            }
        }
    }
}

// Reflect the decoder state immediately, including changes initiated by
// system controls, before the next GPUI layout or video frame.
fn playback_state(root: &HtmlElement, video: &HtmlVideoElement) {
    let paused = video.paused();
    flag(root, "data-paused", paused);
    if let Ok(Some(button)) = root.query_selector("[data-action=play]") {
        let label = if paused { "Play" } else { "Pause" };
        if button.get_attribute("aria-label").as_deref() != Some(label) {
            let _ = button.set_attribute("aria-label", label);
            let _ = button.set_attribute("title", label);
        }
    }
}

pub(crate) fn update_time(root: &HtmlElement, v: &HtmlVideoElement) {
    if root.hidden()
        || root.has_attribute("data-away")
        || root.has_attribute("data-idle")
        || root.has_attribute("data-seek")
    {
        return;
    }
    // A room's header names the interior. For local playback reuse the
    // decoder title until library artwork and the episode guide arrive.
    if !root.has_attribute("data-guide-model")
        && let Ok(Some(title)) = root.query_selector(".media-title")
        && title.text_content().is_none_or(|s| s.is_empty())
        && let Some(name) = panel(v).and_then(|p| p.query_selector(".head .name").ok().flatten())
        && let Some(text) = name.text_content().filter(|s| !s.is_empty())
    {
        title.set_text_content(Some(&text));
    }
    let total = v.duration();
    let current = v.current_time();
    let finite = total.is_finite() && total > 0.;
    flag(root, "data-seekable", finite);
    if let Ok(Some(group)) = root.query_selector(".seek") {
        flag(&group, "hidden", !finite);
    }
    if let Ok(Some(badge)) = root.query_selector(".live-badge") {
        flag(&badge, "hidden", finite || v.ready_state() < 1);
    }
    if let Ok(Some(label)) = root.query_selector(".ends-at") {
        if finite && total > current {
            let end = js_sys::Date::now() + (total - current) * 1000. / v.playback_rate().max(0.25);
            let minute = ((end / 60_000.).floor() as u64).to_string();
            if label.get_attribute("data-minute").as_deref() != Some(&minute) {
                let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(end));
                let options = js_sys::Object::new();
                let _ = js_sys::Reflect::set(&options, &"hour".into(), &"numeric".into());
                let _ = js_sys::Reflect::set(&options, &"minute".into(), &"2-digit".into());
                if let Ok(f) = js_sys::Reflect::get(&date, &"toLocaleTimeString".into())
                    && let Some(f) = f.dyn_ref::<js_sys::Function>()
                    && let Ok(time) = f.call2(&date, &wasm_bindgen::JsValue::UNDEFINED, &options)
                    && let Some(time) = time.as_string()
                {
                    label.set_text_content(Some(&format!("Ends at {time}")));
                    let _ = label.set_attribute("data-minute", &minute);
                }
            }
        } else if label.has_attribute("data-minute") {
            let _ = label.remove_attribute("data-minute");
            label.set_text_content(None);
        }
    }
    if !finite {
        return;
    }
    display_time(root, current, total);
    if let Ok(Some(element)) = root.query_selector(".seek input[type=range]")
        && let Some(seek) = element.dyn_ref::<web_sys::HtmlInputElement>()
    {
        seek.set_value_as_number(current * 1000. / total);
    }
}

pub(crate) fn display_time(root: &HtmlElement, current: f64, total: f64) {
    let stamp = |seconds: f64| {
        let n = seconds.max(0.) as u32;
        if n >= 3600 {
            format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
        } else {
            format!("{}:{:02}", n / 60, n % 60)
        }
    };
    for (selector, text) in [
        (".elapsed", stamp(current)),
        (".remaining", format!("−{}", stamp(total - current))),
    ] {
        if let Ok(Some(label)) = root.query_selector(selector)
            && label.text_content().as_deref() != Some(&text)
        {
            label.set_text_content(Some(&text));
        }
    }
}

struct Idle {
    timer: Cell<Option<i32>>,
    fade: Closure<dyn FnMut()>,
}
impl Idle {
    fn new(root: &HtmlElement, tx: UnboundedSender<Update>) -> Self {
        let root = root.clone();
        Self {
            timer: Cell::new(None),
            fade: Closure::wrap(Box::new(move || {
                if !root.has_attribute("data-seek") && !root.has_attribute("data-grip") && !root.has_attribute("data-jump-edit") {
                    flag(&root, "data-away", true);
                    if root
                        .query_selector("#bf-guide:not([hidden])")
                        .ok()
                        .flatten()
                        .is_some()
                    {
                        let _ = tx.unbounded_send(Update::Guide("close".to_owned()));
                    }
                }
            })),
        }
    }
    fn cancel(&self) {
        if let Some(id) = self.timer.take()
            && let Some(w) = web_sys::window()
        {
            w.clear_timeout_with_handle(id);
        }
    }
    fn reveal(&self, root: &HtmlElement, video: &HtmlVideoElement) {
        self.cancel();
        flag(root, "data-away", false);
        update_time(root, video);
        if let Some(w) = web_sys::window() {
            self.timer.set(
                w.set_timeout_with_callback_and_timeout_and_arguments_0(
                    self.fade.as_ref().unchecked_ref(),
                    if root.has_attribute("data-edit") || root.has_attribute("data-guide-open") {
                        12_000
                    } else {
                        4_000
                    },
                )
                .ok(),
            );
        }
    }
}
impl Drop for Idle {
    fn drop(&mut self) {
        self.cancel();
    }
}
const MEDIA: &[&str] = &[
    "pointerdown",
    "pointermove",
    "loadedmetadata",
    "resize",
    "timeupdate",
    "playing",
    "pause",
    "durationchange",
    "webkitendfullscreen",
    "leavepictureinpicture",
];
pub(super) struct Controls {
    root: HtmlElement,
    video: HtmlVideoElement,
    listener: Closure<dyn FnMut(web_sys::Event)>,
    room_guide: Closure<dyn FnMut(web_sys::Event)>,
}
impl Controls {
    pub(super) fn new(
        video: &HtmlVideoElement,
        title: &str,
        tx: UnboundedSender<Update>,
    ) -> Option<Self> {
        let doc = video.owner_document()?;
        let root: HtmlElement = doc.create_element("div").ok()?.dyn_into().ok()?;
        root.set_id("bf-tv");
        root.set_hidden(true);
        dock(&root, include_str!("../assets/television.html"), false);
        doc.body()?.append_child(&root).ok()?;
        if super::direct(video) {
            place_direct(video);
        }
        for selector in [".name", ".media-title"] {
            if let Ok(Some(name)) = root.query_selector(selector) {
                name.set_text_content(Some(title));
            }
        }
        #[cfg(feature = "static-site")]
        if super::can_share()
            && let Ok(Some(button)) = root.query_selector("[data-action=share]")
        {
            flag(&button, "hidden", false);
            flag(&root, "data-share", true);
        }
        let idle = Rc::new(Idle::new(&root, tx.clone()));
        let panel = root.clone();
        let v = video.clone();
        let guide_sender = tx.clone();
        let room_video = video.clone();
        let room_guide = Closure::wrap(Box::new(move |event: web_sys::Event| {
            let Some(target) = event
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            else {
                return;
            };
            if let Ok(Some(button)) = target.closest("#bf-room [data-key=speed],#bf-room [data-key=more-local],#bf-room [data-key=local-done],#bf-room [data-action^='level:'],#bf-room [data-key=restart],#bf-room [data-action^='rate:']") {
                if let Some(root) = room_video.owner_document().and_then(|d| d.get_element_by_id("bf-room")).and_then(|r| r.dyn_into::<HtmlElement>().ok()) {
                    if let Some(level) = button.get_attribute("data-action").and_then(|v| v.strip_prefix("level:").map(str::to_owned)) { set_level(&root, &room_video, &level); return; }
                    if let Some(rate) = button.get_attribute("data-action").and_then(|v| v.strip_prefix("rate:").map(str::to_owned)) {
                        set_rate(&root, &room_video, &rate);
                    } else if button.get_attribute("data-key").as_deref() == Some("restart") { room_video.set_current_time(0.); } else if matches!(button.get_attribute("data-key").as_deref(), Some("more-local" | "local-done")) { local_information(&root, &room_video); } else { speed_menu(&root, &room_video); }
                }
                return;
            }
            if let Ok(Some(button)) = target.closest("#bf-room [data-action^='guide:']") {
                if let Some(action) = button
                    .get_attribute("data-action")
                    .and_then(|a| a.strip_prefix("guide:").map(str::to_owned))
                {
                    let _ = guide_sender.unbounded_send(Update::Guide(action));
                }
            }
        }) as Box<dyn FnMut(web_sys::Event)>);
        video
            .owner_document()?
            .add_event_listener_with_callback("click", room_guide.as_ref().unchecked_ref())
            .ok()?;
        let mut pull = Pull::default();
        let mut drag: Option<Contact> = None;
        let mut suppress = false;
        let listener = Closure::wrap(Box::new(move |event: web_sys::Event| {
            let kind = event.type_();
            if matches!(kind.as_str(), "pointerdown" | "pointermove")
                && event
                    .target()
                    .as_ref()
                    .is_some_and(|t| t == v.unchecked_ref::<web_sys::EventTarget>())
            {
                if super::direct(&v) {
                    idle.reveal(&panel, &v);
                }
                return;
            }
            if super::direct(&v) && kind != "timeupdate" {
                place_direct(&v);
            }
            if kind == "resize" || kind == "scroll" {
                return;
            }
            if kind == "timeupdate" || kind == "durationchange" {
                update_time(&panel, &v);
                return;
            }
            if kind == "reveal"
                || kind == "playing"
                || kind == "pause"
                || kind == "webkitendfullscreen"
                || kind == "leavepictureinpicture"
            {
                playback_state(&panel, &v);
                idle.reveal(&panel, &v);
                return;
            }
            if FULLSCREEN_EVENTS.contains(&kind.as_str()) {
                if kind.ends_with("error") {
                    let _ = v.remove_attribute(REQUEST);
                    return;
                }
                idle.reveal(&panel, &v);
                // Entry and exit can be queued in a single paint. Both
                // notifications then see an empty fullscreen element.
                let active = current(&doc);
                if v.has_attribute(REQUEST) && active.is_some() && active == doc.document_element()
                {
                    let _ = v.remove_attribute(REQUEST);
                    let _ = v.set_attribute(OWNER, "");
                } else if active.is_none()
                    && (v.has_attribute(OWNER)
                        || (v.has_attribute(REQUEST) && v.has_attribute("data-full-video")))
                    && !v.has_attribute("data-native-player")
                {
                    collapse(&v);
                }
                let _ = tx.unbounded_send(Update::State);
                return;
            }
            let Some(target) = event
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            else {
                return;
            };
            if kind == "keydown" {
                idle.reveal(&panel, &v);
                return;
            }
            if kind == "pointermove"
                && event
                    .dyn_ref::<web_sys::PointerEvent>()
                    .is_some_and(|e| e.pointer_type() == "mouse")
            {
                flag(
                    &panel,
                    "data-hover",
                    target.closest(".deck,.head").ok().flatten().is_some(),
                );
            }
            if let Some(input) = target.dyn_ref::<web_sys::HtmlInputElement>() {
                match kind.as_str() {
                    "pointerdown" | "input" => {
                        idle.cancel();
                        flag(&panel, "data-seek", true);
                        if kind == "input" && v.duration().is_finite() {
                            let time = input.value_as_number() / 1000. * v.duration();
                            display_time(&panel, time, v.duration());
                        }
                    }
                    // Arm the fade timer without overwriting a pending change.
                    "pointerup" => {
                        idle.reveal(&panel, &v);
                        flag(&panel, "data-seek", false);
                    }
                    "change" | "pointercancel" => {
                        if kind == "change" && v.duration().is_finite() {
                            v.set_current_time(input.value_as_number() / 1000. * v.duration());
                        }
                        flag(&panel, "data-seek", false);
                        idle.reveal(&panel, &v);
                    }
                    _ => (),
                }
                return;
            }
            let Some(action) = target.get_attribute("data-action") else {
                return;
            };
            if kind == "pointerdown" && action != "show" {
                highlight(&event);
                idle.reveal(&panel, &v);
                return;
            }
            if matches!(kind.as_str(), "pointerup" | "pointercancel") && action != "show" {
                idle.reveal(&panel, &v);
                return;
            }
            if kind == "focusin" {
                if action != "show" {
                    idle.reveal(&panel, &v);
                }
                return;
            }
            if kind == "pointermove"
                && let Some(ev) = event.dyn_ref::<web_sys::PointerEvent>()
                && ev.pointer_type() == "mouse"
                && ev.buttons() == 0
            {
                idle.reveal(&panel, &v);
                return;
            }
            if kind == "click" {
                if std::mem::take(&mut suppress) && action == "show" {
                    return;
                }
                if action == "show" {
                    if panel.has_attribute("data-guide-open") {
                        let _ = tx.unbounded_send(Update::Guide("close".to_owned()));
                        idle.reveal(&panel, &v);
                    } else if panel.has_attribute("data-edit") {
                        tray(&panel, "playback");
                        idle.reveal(&panel, &v);
                    } else if !super::direct(&v)
                        && v.has_attribute("data-fixed-tv")
                        && event.dyn_ref::<web_sys::MouseEvent>().is_some_and(|click| {
                            // The fallback's transparent button covers the entire
                            // room. Only the actual TV should open the decoder.
                            let screen = v.get_bounding_client_rect();
                            let x = f64::from(click.client_x());
                            let y = f64::from(click.client_y());
                            x >= screen.left() && x < screen.right()
                                && y >= screen.top() && y < screen.bottom()
                        })
                    {
                        presentation::open(&v);
                        let _ = tx.unbounded_send(Update::State);
                    } else if panel.has_attribute("data-away") {
                        idle.reveal(&panel, &v);
                    } else {
                        flag(&panel, "data-away", true);
                    }
                    return;
                }
                idle.reveal(&panel, &v);
                notice(&panel, "");
                if let Some(level) = action.strip_prefix("level:") {
                    set_level(&panel, &v, level);
                    return;
                }
                if let Some(fit) = action.strip_prefix("fit:") {
                    if ["contain", "cover", "fill"].contains(&fit) {
                        let _ = v.set_attribute("data-picture-fit", fit);
                        for choice in ["contain", "cover", "fill"] {
                            if let Ok(Some(button)) =
                                panel.query_selector(&format!("[data-action='fit:{choice}']"))
                            {
                                let _ = button.set_attribute(
                                    "aria-pressed",
                                    if choice == fit { "true" } else { "false" },
                                );
                            }
                        }
                    }
                    return;
                }
                if let Some(rate) = action.strip_prefix("rate:") {
                    set_rate(&panel, &v, rate);
                    return;
                }
                if let Some(action) = action.strip_prefix("guide:") {
                    tray(&panel, "playback");
                    let _ = tx.unbounded_send(Update::Guide(action.to_owned()));
                    return;
                }
                if matches!(action.as_str(), "picture" | "lighting" | "rooms") {
                    let open = target.get_attribute("aria-expanded").as_deref() == Some("true");
                    tray(&panel, if open { "playback" } else { &action });
                    idle.reveal(&panel, &v);
                    return;
                }
                if matches!(
                    action.as_str(),
                    "minimize" | "collapse" | "room" | "expand" | "native" | "pip" | "rotate" | "move"
                ) {
                    tray(&panel, "playback");
                }
                if matches!(action.as_str(), "reset" | "move" | "skin" | "previous") {
                    flag(&panel, "data-rotate", false);
                    if let Ok(Some(button)) = panel.query_selector("[data-action=rotate]") {
                        let _ = button.set_attribute("aria-pressed", "false");
                    }
                }
                let update = match action.as_str() {
                    "rooms-on" | "rooms-off" | "rooms-auto" => Update::Rooms(
                        crate::catalog::RoomMode::parse(action.strip_prefix("rooms-")),
                    ),
                    "exit" => {
                        collapse(&v);
                        Update::Exit
                    }
                    "minimize" | "collapse" => {
                        collapse(&v);
                        Update::Gesture(crate::dismiss::Drag::Release(true))
                    }
                    "pip" => {
                        pip(&v, &panel);
                        return;
                    }
                    #[cfg(feature = "static-site")]
                    "share" => {
                        super::share();
                        return;
                    }
                    "airplay" => {
                        airplay(&v, &panel);
                        return;
                    }
                    "restart" => {
                        if v.duration().is_finite() {
                            v.set_current_time(0.);
                        }
                        return;
                    }
                    "more-local" | "local-done" => {
                        local_information(&panel, &v);
                        return;
                    }
                    "speed" => {
                        speed_menu(&panel, &v);
                        return;
                    }
                    "rewind" | "forward" => {
                        let end = v.duration();
                        if end.is_finite() && end > 0. {
                            let step = jump_seconds(&panel, &action);
                            v.set_current_time((v.current_time() + step).clamp(0., end));
                            update_time(&panel, &v);
                        }
                        return;
                    }
                    "done" => {
                        flag(&panel, "data-rotate", false);
                        if let Ok(Some(b)) = panel.query_selector("[data-action=rotate]") {
                            let _ = b.set_attribute("aria-pressed", "false");
                        }
                        if !panel.has_attribute("data-adjust") {
                            return;
                        }
                        Update::Move
                    }
                    "room" => Update::Room,
                    "power" => Update::Light(Light::Power),
                    "dim" => Update::Light(Light::Dim),
                    "bright" => Update::Light(Light::Brighter),
                    "hue" => Update::Light(Light::Color),
                    "auto" => Update::Light(Light::Auto),
                    "rotate" => {
                        let rotate = !panel.has_attribute("data-rotate");
                        flag(&panel, "data-rotate", rotate);
                        let _ = target
                            .set_attribute("aria-pressed", if rotate { "true" } else { "false" });
                        if panel.has_attribute("data-adjust") {
                            Update::Move
                        } else {
                            Update::State
                        }
                    }
                    "expand" | "native" => {
                        presentation::open(&v);
                        Update::State
                    }
                    "play" => {
                        presentation::toggle(&v);
                        playback_state(&panel, &v);
                        Update::State
                    }
                    #[cfg(feature = "static-site")]
                    "tracks" => Update::Tracks,
                    "cc" => {
                        super::captions::toggle(&v);
                        Update::State
                    }
                    "move" => Update::Move,
                    "lines" => Update::Lines,
                    "curve" => Update::Curve,
                    "reset" => Update::Reset,
                    "in" => Update::Zoom(0.16),
                    "out" => Update::Zoom(-0.16),
                    _ => return,
                };
                let _ = tx.unbounded_send(update);
                return;
            }
            if !target.class_name().contains("target") {
                return;
            }
            let Some(e) = event.dyn_ref::<web_sys::PointerEvent>() else {
                return;
            };
            let id = e.pointer_id();
            let (x, y) = (e.client_x() as f32, e.client_y() as f32);
            if kind == "pointerdown" && e.button() == 0 && drag.is_none() {
                suppress = false;
                flag(&panel, "data-grip", true);
                let _ = target.set_pointer_capture(id);
                let width = panel.client_width().max(1) as f32;
                let height = panel.client_height().max(1) as f32;
                drag = Some(Contact {
                    id,
                    start: (x, y),
                    last: (x, y),
                    size: (width, height),
                    turn: None,
                });
                pull = Pull::default();
                pull.player(id as u64, &kind, width * 0.5, height * 0.5, width, height);
                return;
            }
            let Some(contact) = drag.as_mut() else {
                return;
            };
            if id != contact.id {
                return;
            }
            let (ax, ay) = contact.start;
            let (w, h) = contact.size;
            let (last_x, last_y) = contact.last;
            let (dx, dy) = (x - ax, y - ay);
            if contact.turn.is_none() && dx.abs().max(dy.abs()) >= 6. {
                contact.turn = Some(dx.abs() > dy.abs() || panel.has_attribute("data-adjust"));
                suppress = true;
            }
            if contact.turn == Some(true) && kind == "pointermove" {
                if panel.has_attribute("data-rotate") || panel.has_attribute("data-adjust") {
                    let _ = tx.unbounded_send(Update::Turn((x - last_x) / w, (y - last_y) / h));
                }
            } else if contact.turn == Some(false)
                && let Some(action) =
                    pull.player(id as u64, &kind, w * 0.5 + dx, h * 0.5 + dy, w, h)
            {
                if matches!(action, crate::dismiss::Drag::Release(true)) {
                    collapse(&v);
                }
                let _ = tx.unbounded_send(Update::Gesture(action));
            }
            if kind == "pointermove" {
                contact.last = (x, y);
            } else {
                flag(&panel, "data-grip", false);
                if suppress && !panel.has_attribute("data-away") {
                    idle.reveal(&panel, &v);
                }
                drag = None;
            }
        }) as Box<dyn FnMut(web_sys::Event)>);
        for name in EVENTS {
            root.add_event_listener_with_callback(name, listener.as_ref().unchecked_ref())
                .ok()?;
        }
        for name in FULLSCREEN_EVENTS {
            video
                .owner_document()?
                .add_event_listener_with_callback(name, listener.as_ref().unchecked_ref())
                .ok()?;
        }
        for name in MEDIA {
            video
                .add_event_listener_with_callback(name, listener.as_ref().unchecked_ref())
                .ok()?;
        }
        if let Some(window) = web_sys::window() {
            for name in ["resize", "scroll"] {
                let _ = window
                    .add_event_listener_with_callback(name, listener.as_ref().unchecked_ref());
            }
        }
        Some(Self {
            root,
            listener,
            room_guide,
            video: video.clone(),
        })
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        if let Some(doc) = self.video.owner_document() {
            let _ = doc.remove_event_listener_with_callback(
                "click",
                self.room_guide.as_ref().unchecked_ref(),
            );
        }
        if let Some(window) = web_sys::window() {
            for name in ["resize", "scroll"] {
                let _ = window.remove_event_listener_with_callback(
                    name,
                    self.listener.as_ref().unchecked_ref(),
                );
            }
        }
        if let Some(d) = self.root.owner_document() {
            for name in FULLSCREEN_EVENTS {
                let _ = d.remove_event_listener_with_callback(
                    name,
                    self.listener.as_ref().unchecked_ref(),
                );
            }
        }
        for name in MEDIA {
            let _ = self
                .video
                .remove_event_listener_with_callback(name, self.listener.as_ref().unchecked_ref());
        }
        for name in EVENTS {
            let _ = self
                .root
                .remove_event_listener_with_callback(name, self.listener.as_ref().unchecked_ref());
        }
        self.root.remove();
    }
}

fn panel(v: &HtmlVideoElement) -> Option<HtmlElement> {
    v.owner_document()?
        .get_element_by_id("bf-tv")?
        .dyn_into()
        .ok()
}
pub(crate) fn hide(video: &HtmlVideoElement) {
    if let Some(root) = panel(video)
        && !root.hidden()
    {
        root.set_hidden(true);
    }
}

/// Keep presentation choices reachable over the existing flat decoder.
/// Use the same Bluefin transport with the direct decoder and room view.
pub(crate) fn place_direct(video: &HtmlVideoElement) {
    let Some(root) = panel(video) else { return };
    if matches!(
        video.get_attribute("data-native-player").as_deref(),
        Some("fullscreen" | "video" | "pip")
    ) || native(video)
    {
        hide(video);
        return;
    }
    let area = video.get_bounding_client_rect();
    let docked = video
        .owner_document()
        .and_then(|d| d.body())
        .is_some_and(|body| body.has_attribute("data-player-docked"));
    if docked || video.hidden() || area.width() < 80. || area.height() < 80. {
        root.set_hidden(true);
        return;
    }
    let first = !root.has_attribute("data-flat") || root.hidden();
    flag(&root, "data-flat", true);
    if video.controls() {
        video.set_controls(false);
    }
    playback_state(&root, video);
    update_time(&root, video);
    // Anchor controls to the player viewport, not the letterboxed image.
    // In portrait the image alone may only be 180 points high.
    // Library videos get their position from a stylesheet. Reading only
    // the inline style anchored the dock to the letterboxed picture.
    const VIEWPORT: &str = "position:fixed;inset:0";
    if root.get_attribute("style").as_deref() != Some(VIEWPORT) {
        let _ = root.set_attribute("style", VIEWPORT);
    }
    root.set_hidden(false);
    if first {
        sync_room_mode(&root);
    }
}

pub(crate) fn reveal_direct(video: &HtmlVideoElement) {
    place_direct(video);
    let Some(root) = panel(video) else { return };
    let video = video.clone();
    // A switch may have left a tray open on the hidden flat toolbar.
    // Return to the two shortcuts and restart the normal idle timer.
    tray(&root, "playback");
    if let Ok(event) = web_sys::Event::new("reveal") {
        let _ = root.dispatch_event(&event);
    }
    // Reposition after the room removes its projected decoder plane. This
    // also runs for paused playback, which has no future timeupdate to help.
    let next = Closure::once_into_js(move || {
        if root.is_connected() && video.is_connected() && super::direct(&video) {
            place_direct(&video);
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(next.unchecked_ref());
    }
}

pub(crate) fn flag(e: &web_sys::Element, key: &str, enabled: bool) {
    if e.has_attribute(key) == enabled {
        return;
    }
    if enabled {
        let _ = e.set_attribute(key, "");
    } else {
        let _ = e.remove_attribute(key);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Options {
    pub lines: bool,
    pub curved: bool,
    pub tube: bool,
    pub model: bool,
    pub pan: bool,
    pub lamp: u32,
    pub level: u8,
    pub auto: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Placement {
    area: Bounds<Pixels>,
    options: Options,
    settings: [bool; 4],
}
thread_local! {
    static LAST:Cell<Option<Placement>>=const {Cell::new(None)};
}
pub(crate) fn place(video: &HtmlVideoElement, area: Bounds<Pixels>, options: Options) {
    let Some(root) = panel(video) else { return };
    flag(&root, "data-flat", false);
    let paused = video.paused();
    let active = video.has_attribute("data-cc-active");
    let available = video.has_attribute("data-cc-available");
    let full = expanded(video);
    let placement = Placement {
        area,
        options,
        settings: [paused, active, available, full],
    };
    let first = root.hidden();
    if LAST.replace(Some(placement)) == Some(placement) && !first {
        return;
    }
    let (left, top, width, height) = (
        f32::from(area.left()),
        f32::from(area.top()),
        f32::from(area.size.width),
        f32::from(area.size.height),
    );
    root.set_hidden(false);
    if video.controls() {
        video.set_controls(false);
    }
    for (name, on) in [
        ("data-light", true),
        ("data-side", width > height),
        ("data-wide", width > height && width >= 520.),
        ("data-expanded", full),
        ("data-model", options.model),
        ("data-tube", options.tube),
        ("data-adjust", options.pan),
        ("data-small", width < 426.),
        ("data-tiny", width < 367.),
        ("data-short", width > height && width < 700.),
    ] {
        flag(&root, name, on);
    }
    let _ = root.set_attribute(
        "style",
        &format!(
            "left:{left}px;top:{top}px;width:{width}px;height:{height}px;--hue:#{:06x}",
            options.lamp
        ),
    );
    let button = |name: &str| {
        root.query_selector(&format!("[data-action={name}]"))
            .ok()
            .flatten()
    };
    if let Some(e) = button("cc") {
        flag(&e, "disabled", !available);
    }
    playback_state(&root, video);
    for (name, on) in [
        ("auto", options.auto),
        ("lines", options.lines),
        ("curve", options.curved),
        ("move", options.pan),
        ("cc", active),
    ] {
        if let Some(e) = button(name) {
            let _ = e.set_attribute("aria-pressed", if on { "true" } else { "false" });
        }
    }
    for (name, text) in [(
        "power",
        if options.level == 0 {
            "Lights on"
        } else {
            "Lights off"
        },
    )] {
        if let Some(e) = button(name) {
            e.set_text_content(Some(text));
        }
    }
    if let Ok(Some(e)) = root.query_selector(".brightness") {
        e.set_text_content(Some(&format!("Brightness {}%", options.level * 20)));
    }
    for (key, disabled) in [("dim", options.level == 0), ("bright", options.level == 5)] {
        if let Some(e) = button(key) {
            flag(&e, "disabled", disabled);
        }
    }
    if first && let Ok(event) = web_sys::Event::new("reveal") {
        let _ = root.dispatch_event(&event);
    }
}

/// The shared Rust guide owns all item lookups and actions. Only its current
/// view is copied into the decoder's glass layer, keeping it above native video.
pub(crate) fn guide(video: &HtmlVideoElement, model: &serde_json::Value) -> bool {
    let root = if super::direct(video) {
        panel(video)
    } else {
        video
            .owner_document()
            .and_then(|d| d.get_element_by_id("bf-room"))
            .and_then(|r| r.dyn_into::<HtmlElement>().ok())
            .or_else(|| panel(video))
    };
    let Some(root) = root else { return false };
    let Some(doc) = root.owner_document() else {
        return false;
    };
    let Some(deck) = root.query_selector(".deck").ok().flatten() else {
        return false;
    };
    // The guide is offered on every redraw. Return before touching text,
    // resetting the logo image or invalidating the button layout.
    let json = model.to_string();
    if root.get_attribute("data-guide-model").as_deref() == Some(json.as_str()) {
        return true;
    }
    let _ = root.set_attribute("data-guide-model", &json);
    if let Ok(Some(identity)) = root.query_selector(".player-identity") {
        for (selector, value) in [
            (".media-title", model["title"].as_str()),
            (".media-subtitle", model["subtitle"].as_str()),
        ] {
            if let Ok(Some(label)) = identity.query_selector(selector) {
                label.set_text_content(value);
                flag(&label, "hidden", value.is_none_or(str::is_empty));
            }
        }
        if let Ok(Some(logo)) = identity.query_selector(".title-logo") {
            let source = model["logoSrc"]
                .as_str()
                .filter(|v| v.starts_with("data:image/") || v.starts_with("blob:"));
            if let Some(source) = source {
                let _ = logo.set_attribute("src", source);
            } else {
                let _ = logo.remove_attribute("src");
            }
            flag(&logo, "hidden", source.is_none());
            if let Ok(Some(title)) = identity.query_selector(".media-title") {
                flag(&title, "hidden", source.is_some());
            }
        }
    }
    for key in ["audio", "subtitles", "favorite", "previous", "next", "more"] {
        if let Ok(Some(button)) = root.query_selector(&format!("[data-guide={key}]")) {
            let enabled = match key {
                "favorite" => model["canFavorite"] == true,
                "previous" | "next" => model[key] == true,
                "audio" | "subtitles" => model["tracks"] == true,
                _ => true,
            };
            // Keep the five transport slots stable while the guide resolves,
            // including for a movie or the last episode in a season.
            if key == "previous" {
                // For standalone media the first slot restarts the current item.
                let (action, label) = if enabled {
                    ("guide:previous", "Previous episode")
                } else {
                    ("restart", "Restart")
                };
                let _ = button.remove_attribute("data-key");
                let _ = button.remove_attribute("data-action");
                let key = if !enabled && root.id() == "bf-room" { "data-key" } else { "data-action" };
                let _ = button.set_attribute(key, action);
                let _ = button.set_attribute("aria-label", label);
                let _ = button.set_attribute("title", label);
            } else {
                flag(&button, if key == "next" { "disabled" } else { "hidden" }, !enabled);
            }
            if key == "favorite" {
                let _ = button.set_attribute(
                    "aria-pressed",
                    if model["favorite"] == true {
                        "true"
                    } else {
                        "false"
                    },
                );
            }
        }
    }
    if let Ok(Some(tracks)) = root.query_selector("[data-action=tracks],[data-key=tracks]") {
        flag(&tracks, "hidden", model["tracks"] == true);
    }
    if let Ok(Some(captions)) = root.query_selector("[data-action=cc],[data-key=cc]") {
        flag(&captions, "hidden", true);
    }
    if let Ok(Some(local)) = root.query_selector("[data-action=more-local],[data-key=more-local]") {
        flag(&local, "hidden", true);
    }
    if let Ok(Some(old)) = root.query_selector(".favorite-error") {
        old.remove();
    }
    if let Some(message) = model["favoriteError"].as_str().filter(|s| !s.is_empty())
        && let Ok(error) = doc.create_element("div")
    {
        error.set_class_name("favorite-error");
        let _ = error.set_attribute("role", "alert");
        error.set_text_content(Some(message));
        let _ = deck.append_child(&error);
    }
    let element = |tag: &str| doc.create_element(tag).ok();
    if let Some(old) = root.query_selector(".guide-actions").ok().flatten() {
        old.remove();
    }
    let Some(actions) = element("div") else {
        return false;
    };
    actions.set_class_name("row guide-actions");
    let add = |parent: &web_sys::Element, label: &str, action: &str| {
        if let Some(button) = element("button") {
            button.set_text_content(Some(label));
            let _ = button.set_attribute("data-action", &format!("guide:{action}"));
            let _ = parent.append_child(&button);
        }
    };
    let retired = model["retired"] == true;
    flag(&root, "data-retired", retired);
    if retired {
        add(&actions, if model["completed"] == true { "Replay" } else { "Retry" }, "replay");
        if model["next"] == true {
            add(&actions, "Next episode", "next");
        }
    } else if let Some(skip) = model["skip"].as_str() {
        add(&actions, skip, "skip");
    }

    let _ = deck.append_child(&actions);
    if let Some(old) = root.query_selector("#bf-guide").ok().flatten() {
        old.remove();
    }
    let open = model["open"] == true;
    flag(&root, "data-guide-open", open);
    if super::direct(video) {
        flag(&root, "data-edit", open);
    }
    if open {
        let Some(menu) = element("section") else {
            return false;
        };
        menu.set_id("bf-guide");
        let _ = menu.set_attribute("role", "group");
        let _ = menu.set_attribute("aria-label", "Playback menu");
        if let Some(title) = element("strong") {
            title.set_text_content(model["title"].as_str());
            let _ = menu.append_child(&title);
        }
        add(&menu, "Close", "close");
        if let Some(rows) = model["rows"].as_array() {
            for row in rows {
                if let (Some(label), Some(action)) = (row[0].as_str(), row[1].as_str()) {
                    if action.is_empty() {
                        if let Some(text) = element("div") {
                            text.set_class_name("guide-detail");
                            text.set_text_content(Some(label));
                            let _ = menu.append_child(&text);
                        }
                    } else {
                        add(&menu, label, action);
                    }
                }
            }
        }
        let _ = deck.append_child(&menu);
        if let Ok(event) = web_sys::Event::new("reveal") {
            let _ = root.dispatch_event(&event);
        }
    }
    if retired && let Ok(event) = web_sys::Event::new("reveal") {
        let _ = root.dispatch_event(&event);
    }
    // The room samples the scene under the dock. Its geometry changes
    // after the asynchronous guide update, after the original click.
    if !super::direct(video)
        && let Ok(event) = web_sys::Event::new("guidechange")
    {
        let _ = root.dispatch_event(&event);
    }
    true
}

fn set_rate(root: &HtmlElement, video: &HtmlVideoElement, rate: &str) {
    if let Ok(rate) = rate.parse::<f64>()
        && [0.5, 0.75, 1., 1.25, 1.5, 2.].contains(&rate)
    {
        video.set_playback_rate(rate);
    }
    if let Ok(Some(menu)) = root.query_selector(".rate-choices") {
        menu.remove();
    }
}
fn speed_menu(root: &HtmlElement, video: &HtmlVideoElement) {
    if let Ok(Some(menu)) = root.query_selector(".rate-choices") {
        menu.remove();
        return;
    }
    let Some(doc) = root.owner_document() else {
        return;
    };
    let Ok(menu) = doc.create_element("div") else {
        return;
    };
    menu.set_class_name("rate-choices");
    let _ = menu.set_attribute("role", "group");
    let _ = menu.set_attribute("aria-label", "Playback speed");
    for rate in [0.5, 0.75, 1., 1.25, 1.5, 2.] {
        if let Ok(button) = doc.create_element("button") {
            button.set_text_content(Some(&format!("{rate}×")));
            let _ = button.set_attribute("data-action", &format!("rate:{rate}"));
            let _ = button.set_attribute(
                "aria-pressed",
                if (video.playback_rate() - rate).abs() < 0.01 {
                    "true"
                } else {
                    "false"
                },
            );
            let _ = menu.append_child(&button);
        }
    }
    if let Ok(Some(deck)) = root.query_selector(".deck") {
        let _ = deck.append_child(&menu);
    }
}

fn local_information(root: &HtmlElement, video: &HtmlVideoElement) {
    if let Ok(Some(menu)) = root.query_selector(".local-information") {
        menu.remove();
        return;
    }
    let Some(doc) = root.owner_document() else {
        return;
    };
    let Ok(menu) = doc.create_element("section") else {
        return;
    };
    menu.set_class_name("local-information");
    let _ = menu.set_attribute("aria-label", "Playback information");
    for text in [
        "Playback information".to_owned(),
        format!(
            "Resolution · {} × {}",
            video.video_width(),
            video.video_height()
        ),
        format!("Playback speed · {}×", video.playback_rate()),
    ] {
        if let Ok(row) = doc.create_element("div") {
            row.set_text_content(Some(&text));
            let _ = menu.append_child(&row);
        }
    }
    if let Ok(hls) = js_sys::Reflect::get(video, &"__bluefinHls".into())
        && let Ok(levels) = js_sys::Reflect::get(&hls, &"levels".into())
        && js_sys::Array::is_array(&levels)
    {
        let levels = js_sys::Array::from(&levels);
        for index in -1..(levels.length().min(24) as i32) {
            let label = if index < 0 {
                "Quality · Automatic".to_owned()
            } else {
                let level = levels.get(index as u32);
                let height = js_sys::Reflect::get(&level, &"height".into())
                    .ok()
                    .and_then(|n| n.as_f64())
                    .unwrap_or(0.);
                let bitrate = js_sys::Reflect::get(&level, &"bitrate".into())
                    .ok()
                    .and_then(|n| n.as_f64())
                    .unwrap_or(0.);
                if height > 0. {
                    format!("Quality · {height}p · {:.1} Mbps", bitrate / 1e6)
                } else {
                    format!("Quality · {:.1} Mbps", bitrate / 1e6)
                }
            };
            if let Ok(button) = doc.create_element("button") {
                button.set_text_content(Some(&label));
                let _ = button.set_attribute("data-action", &format!("level:{index}"));
                let _ = menu.append_child(&button);
            }
        }
    }
    if let Ok(close) = doc.create_element("button") {
        close.set_text_content(Some("Done"));
        let _ = close.set_attribute(
            if root.id() == "bf-room" {
                "data-key"
            } else {
                "data-action"
            },
            "local-done",
        );
        let _ = menu.append_child(&close);
    }
    if let Ok(Some(deck)) = root.query_selector(".deck") {
        let _ = deck.append_child(&menu);
    }
}

fn set_level(root: &HtmlElement, video: &HtmlVideoElement, value: &str) {
    let Ok(level) = value.parse::<i32>() else {
        return;
    };
    if let Ok(hls) = js_sys::Reflect::get(video, &"__bluefinHls".into())
        && let Ok(levels) = js_sys::Reflect::get(&hls, &"levels".into())
        && js_sys::Array::is_array(&levels)
        && level >= -1
        && level < js_sys::Array::from(&levels).length() as i32
    {
        let _ = js_sys::Reflect::set(
            &hls,
            &"nextLevel".into(),
            &wasm_bindgen::JsValue::from_f64(level as f64),
        );
    }
    if let Ok(Some(menu)) = root.query_selector(".local-information") {
        menu.remove();
    }
}
