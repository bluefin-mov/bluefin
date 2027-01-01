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

// Only the decoder, during an explicit user request, may become a system
// player. In particular, a canvas capture stops producing frames when the
// page is hidden. It must never be offered to the OS for automatic PiP.
const PIP: &str = "data-bluefin-pip";
const DISABLE_PIP: &str = "disablepictureinpicture";
const FLOATING: &str = "picture-in-picture";
const PIP_RETURN: &str = "data-pip-return";

pub(crate) fn inline_only(video: &HtmlVideoElement) {
    let _ = video.remove_attribute(PIP);
    if video.get_attribute(NATIVE).as_deref() == Some("pip") {
        let _ = video.remove_attribute(NATIVE);
        // The platform may notify us from inside the controls' own gesture.
        // Let the handler unwind before relaying a layout event to controls.
        let decoder = video.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if decoder.is_connected() && !decoder.has_attribute(NATIVE)
                && let Ok(event) = web_sys::Event::new("resize")
            {
                let _ = decoder.dispatch_event(&event);
            }
        });
    }
    let _ = video.remove_attribute("autopictureinpicture");
    let _ = video.set_attribute(DISABLE_PIP, "");
}

fn method(target: &wasm_bindgen::JsValue, name: &str) -> Option<js_sys::Function> {
    js_sys::Reflect::get(target, &name.into())
        .ok()?
        .dyn_into()
        .ok()
}

fn can_pop_out(video: &HtmlVideoElement) -> bool {
    video.is_connected()
        && !video.hidden()
        && !video.ended()
        && video.error().is_none()
        && video.ready_state() >= 2
        && video.video_width() > 0
        && video.video_height() > 0
        && video.owner_document().is_some_and(|d| !d.hidden())
}

pub(crate) fn request_pip(video: &HtmlVideoElement, failed: impl FnOnce() + 'static) {
    if video.has_attribute(PIP) {
        return;
    }
    if !can_pop_out(video) {
        return failed();
    }
    cancel(video);
    let ticket = now().to_string();
    let _ = video.set_attribute(PIP, &ticket);
    let _ = video.remove_attribute(DISABLE_PIP);
    // Remove the square room projection before asking the OS to snapshot
    // the decoder. The native surface owns its real media aspect throughout
    // PiP, including while the page is suspended in the background.
    super::television::hide(video);
    clear_tube(video);
    let _ = video.set_attribute(NATIVE, "pip");
    // Safari's presentation API must run in this gesture. Falling back to it
    // after a rejected Promise can lose the browser's user activation.
    let webkit = mode(video).is_some()
        && method(video, "webkitSetPresentationMode")
            .is_some_and(|set| set.call1(video, &FLOATING.into()).is_ok());
    // Keep the initial call in the original user activation handler.
    let standard = if webkit { None } else {
        method(video, "requestPictureInPicture").and_then(|f| f.call0(video).ok())
    };
    // Both APIs can silently decline the request or never settle.
    let pending = video.clone();
    let token = ticket.clone();
    wasm_bindgen_futures::spawn_local(async move {
        delay(3000).await;
        if pending.get_attribute(PIP).as_deref() == Some(token.as_str()) {
            inline_only(&pending);
        }
    });
    if webkit {
        return;
    }
    let video = video.clone();
    let fallback = move || {
        if video.get_attribute(PIP).as_deref() != Some(ticket.as_str()) {
            return;
        }
        if !can_pop_out(&video)
            || method(&video, "webkitSetPresentationMode")
                .is_none_or(|f| f.call1(&video, &FLOATING.into()).is_err())
        {
            inline_only(&video);
            failed();
        }
    };
    if let Some(result) = standard {
        wasm_bindgen_futures::spawn_local(async move {
            if wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&result))
                .await
                .is_err()
            {
                fallback();
            }
        });
    } else {
        fallback();
    }
}

pub(crate) fn pip_event(video: &HtmlVideoElement, kind: &str) {
    match kind {
        "leavepictureinpicture" | "emptied" | "ended" | "error" => return inline_only(video),
        "enterpictureinpicture" => (),
        "webkitpresentationmodechanged" if mode(video).as_deref() == Some(FLOATING) => (),
        // Safari can restore its PiP window as native fullscreen when the
        // application is selected again. Restore the mounted room instead.
        "webkitpresentationmodechanged"
            if mode(video).as_deref() == Some("fullscreen")
                && video.get_attribute(NATIVE).as_deref() == Some("pip") =>
        {
            let _ = video.set_attribute(PIP_RETURN, "");
            inline_only(video);
            let _ = method(video, "webkitSetPresentationMode")
                .and_then(|set| set.call1(video, &"inline".into()).ok());
            return;
        }
        "webkitpresentationmodechanged"
            if video.get_attribute(PIP).as_deref() == Some("active") =>
        {
            return inline_only(video);
        }
        _ => return,
    }
    if video.has_attribute(PIP)
        && video.ready_state() >= 2
        && video.video_width() > 0
        && video.video_height() > 0
        && !video.ended()
        && video.error().is_none()
    {
        let _ = video.set_attribute(PIP, "active");
        return;
    }
    inline_only(video);
    // Some hosts ignore disablepictureinpicture. Dismiss only this
    // element's unsolicited presentation, without pausing or reloading it.
    if mode(video).as_deref() == Some(FLOATING)
        && method(video, "webkitSetPresentationMode")
            .is_some_and(|f| f.call1(video, &"inline".into()).is_ok())
    {
        return;
    }
    if let Some(doc) = video.owner_document()
        && js_sys::Reflect::get(&doc, &"pictureInPictureElement".into())
            .ok()
            .as_ref()
            == Some(video.as_ref())
        && let Some(exit) = method(&doc, "exitPictureInPicture")
        && let Ok(promise) = exit.call0(&doc)
    {
        wasm_bindgen_futures::spawn_local(async move {
            let _ = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&promise)).await;
        });
    }
}

pub(super) fn cancel(video: &HtmlVideoElement) {
    for name in [NATIVE, INTENT, RETURN, REQUEST, PIP_RETURN] {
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
    if video.has_attribute(PIP_RETURN) {
        if mode(video).as_deref() == Some("inline")
            || matches!(kind, "ended" | "error" | "emptied")
        {
            let _ = video.remove_attribute(PIP_RETURN);
        }
        return;
    }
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
            Some(FLOATING) if video.has_attribute(PIP) => return,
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
