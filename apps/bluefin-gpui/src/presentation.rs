//! Return the same decoder to its inline surface after native presentation.
use super::{Player, clear_tube, delay};
use crate::motion::now;
use wasm_bindgen::JsCast;
use web_sys::HtmlVideoElement;

const NATIVE: &str = "data-native-player";
const REQUEST: &str = "data-native-request";
const INTENT: &str = "data-tv-intent";
const RETURN: &str = "data-tv-return";

fn mode(video: &HtmlVideoElement) -> Option<String> {
    js_sys::Reflect::get(video, &"webkitPresentationMode".into())
        .ok()?
        .as_string()
}

pub(super) fn cancel(video: &HtmlVideoElement) {
    for name in [NATIVE, INTENT, RETURN, REQUEST] {
        let _ = video.remove_attribute(name);
    }
}

fn inline(video: &HtmlVideoElement) {
    let _ = video.set_attribute("playsinline", "");
    let _ = video.set_attribute("webkit-playsinline", "");
}

pub(crate) fn toggle(video: &HtmlVideoElement) {
    let _ = video.remove_attribute(RETURN);
    inline(video);
    if video.paused() {
        Player::play(video);
    } else {
        let _ = video.pause();
    }
}

fn begin(video: &HtmlVideoElement) {
    let _ = video.remove_attribute(RETURN);
    let _ = video.remove_attribute(REQUEST);
    if video.get_attribute(NATIVE).as_deref() != Some("fullscreen") {
        let _ = video.set_attribute(NATIVE, "fullscreen");
        if !video.paused() {
            let _ = video.set_attribute(INTENT, "playing");
        }
    }
}

pub(super) fn event(video: &HtmlVideoElement, kind: &str) {
    match kind {
        "ended" | "error" | "pagehide" | "emptied" => {
            let _ = video.remove_attribute(RETURN);
            let _ = video.remove_attribute(INTENT);
            return;
        }
        "play" if video.has_attribute(NATIVE) => {
            let _ = video.set_attribute(INTENT, "playing");
            return;
        }
        "pause" if video.get_attribute(INTENT).as_deref() == Some("playing") => {
            let _ = video.set_attribute(INTENT, &now().to_string());
            return;
        }
        "webkitbeginfullscreen" => return begin(video),
        "fullscreenchange" | "webkitfullscreenchange" => {
            if super::television::native(video) {
                begin(video);
                let _ = video.focus();
                return;
            }
        }
        "webkitpresentationmodechanged" => match mode(video).as_deref() {
            Some("fullscreen") => return begin(video),
            Some("inline") => (),
            _ => return cancel(video),
        },
        "webkitendfullscreen" => (),
        _ => return,
    }
    if video.get_attribute(NATIVE).as_deref() != Some("fullscreen") {
        return;
    }
    // WebKit can pause on either side of Done or a swipe. Respect a pause
    // made earlier in the native controls. Standard fullscreen does not
    // need this repair. Consume the intent once even if both events fire.
    let resume = kind != "fullscreenchange"
        && video.get_attribute(INTENT).is_some_and(|intent| {
            intent == "playing" || intent.parse::<f64>().is_ok_and(|at| now() - at <= 450.)
        });
    cancel(video);
    inline(video);
    if !resume {
        return;
    }
    let ticket = now().to_string();
    let _ = video.set_attribute(RETURN, &ticket);
    let source = video.current_src();
    let video = video.clone();
    wasm_bindgen_futures::spawn_local(async move {
        delay(160).await;
        if video.get_attribute(RETURN) != Some(ticket) {
            return;
        }
        let _ = video.remove_attribute(RETURN);
        if video.is_connected()
            && video.current_src() == source
            && video.paused()
            && !video.ended()
            && video.error().is_none()
            && !video.has_attribute(NATIVE)
            && video
                .owner_document()
                .is_some_and(|d| !d.hidden() && !super::television::native(&video))
            && mode(&video).is_none_or(|state| state == "inline")
        {
            Player::play(&video);
        }
    });
}

// Called synchronously in the Native button's activation handler.
pub(crate) fn open(video: &HtmlVideoElement) {
    if video.has_attribute(NATIVE) {
        return;
    }
    super::television::hide(video);
    clear_tube(video);
    // Reveal the original decoder in the activation callback. The room
    // may be drawing video into a mesh or projecting a DOM video plane.
    begin(video);
    let ticket = now().to_string();
    let _ = video.set_attribute(REQUEST, &ticket);
    video.set_controls(true);
    let _ = video.style().remove_property("pointer-events");
    let mut attempted = false;
    for key in [
        "webkitEnterFullscreen",
        "webkitEnterFullScreen",
        "requestFullscreen",
        "webkitRequestFullscreen",
        "webkitSetPresentationMode",
    ] {
        let Ok(f) = js_sys::Reflect::get(video, &key.into()) else {
            continue;
        };
        let Some(f) = f.dyn_ref::<js_sys::Function>() else {
            continue;
        };
        let result = if key == "webkitSetPresentationMode" {
            f.call1(video, &"fullscreen".into())
        } else {
            f.call0(video)
        };
        let Ok(result) = result else { continue };
        attempted = true;
        if let Ok(promise) = result.dyn_into::<js_sys::Promise>() {
            let v = video.clone();
            let id = ticket.clone();
            wasm_bindgen_futures::spawn_local(async move {
                if wasm_bindgen_futures::JsFuture::from(promise).await.is_err() {
                    check_entry(&v, &id);
                }
            });
        }
        break;
    }
    if !attempted {
        return check_entry(video, &ticket);
    }
    // WebKit's video-specific API can return void without ever entering
    // fullscreen. A real entry/exit cancels this check, as does teardown.
    if video.has_attribute(REQUEST) {
        let video = video.clone();
        wasm_bindgen_futures::spawn_local(async move {
            delay(850).await;
            check_entry(&video, &ticket);
        });
    }
}

fn check_entry(video: &HtmlVideoElement, ticket: &str) {
    if !video.is_connected() || video.get_attribute(REQUEST).as_deref() != Some(ticket) {
        return;
    }
    if super::television::native(video)
        || mode(video).as_deref() == Some("fullscreen")
        || js_sys::Reflect::get(video, &"webkitDisplayingFullscreen".into())
            .ok()
            .and_then(|b| b.as_bool())
            == Some(true)
    {
        return begin(video);
    }
    // Keep the room mounted, with its camera and lighting intact, behind
    // a video-only native control surface if the OS denies fullscreen.
    let room = video
        .owner_document()
        .and_then(|d| d.get_element_by_id("bf-room"))
        .is_some();
    cancel(video);
    let _ = video.set_attribute(NATIVE, if room { "video" } else { "inline" });
    if let Ok(event) = web_sys::Event::new("resize") {
        let _ = video.dispatch_event(&event);
    }
}
pub(crate) fn back_to_room(video: &HtmlVideoElement) {
    if video.get_attribute(NATIVE).as_deref() == Some("video") {
        cancel(video);
        inline(video);
        video.set_controls(false);
    }
}
