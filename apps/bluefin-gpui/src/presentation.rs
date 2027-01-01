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
// WebKit can transition directly from the system player to PiP on app
// switch. Only a user-opened native decoder may carry this permission.
const FROM_FULLSCREEN: &str = "fullscreen";
const PIP_EXIT: &str = "data-pip-exit";
const PIP_RETURN: &str = "data-pip-return";

pub(crate) fn inline_only(video: &HtmlVideoElement) {
    let _ = video.remove_attribute(PIP_EXIT);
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
    // Done can arrive before the final inline mode notification. An
    // explicit tap supersedes the short automatic handoff window.
    if video.get_attribute(PIP).is_some_and(|ticket| !ticket.starts_with("handoff-")) {
        return;
    }
    if !can_pop_out(video) {
        return failed();
    }
    cancel(video);
    let ticket = now().to_string();
    let _ = video.set_attribute(PIP, &ticket);
    let _ = video.remove_attribute(DISABLE_PIP);
    // This is an explicit PiP request. An automatic request on app
    // switch can contend with the presentation that is already running.
    let _ = video.remove_attribute("autopictureinpicture");
    // Remove the square room projection before asking the OS to snapshot
    // the decoder. The native surface owns its real media aspect throughout
    // PiP, including while the page is suspended in the background.
    super::television::hide(video);
    clear_tube(video);
    let _ = video.set_attribute(NATIVE, "pip");
    // Commit the intrinsic video box before WebKit snapshots the layer.
    // This one layout read stays inside the gesture, never on the frame loop.
    let _ = video.offset_width();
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
            // WebKit can expose the mode before delivering the entry
            // notification, especially when the app is being suspended.
            if mode(&pending).as_deref() == Some(FLOATING)
                || pending.owner_document().is_some_and(|doc| {
                    js_sys::Reflect::get(&doc, &"pictureInPictureElement".into()).ok().as_ref()
                        == Some(pending.as_ref())
                })
            {
                pip_event(&pending, "enterpictureinpicture");
            } else {
                inline_only(&pending);
            }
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

fn finish_pip(video: &HtmlVideoElement) {
    inline_only(video);
    // On a real restore WebKit may offer the fullscreen surface. Return
    // to the mounted room only after the page is in the foreground.
    if mode(video).as_deref() == Some("fullscreen") {
        let _ = video.set_attribute(PIP_RETURN, "");
        let _ = method(video, "webkitSetPresentationMode")
            .and_then(|set| set.call1(video, &"inline".into()).ok());
    }
}

fn check_pip_exit(video: &HtmlVideoElement) {
    // The leave, beginfullscreen and mode events can straddle a switch
    // to another app. Do not project the decoder back onto a hidden room.
    let token = now().to_string();
    let _ = video.set_attribute(PIP_EXIT, &token);
    if video.owner_document().is_none_or(|doc| doc.hidden()) {
        return;
    }
    let video = video.clone();
    wasm_bindgen_futures::spawn_local(async move {
        delay(180).await;
        if video.get_attribute(PIP_EXIT) == Some(token)
            && video.is_connected()
            && video.owner_document().is_some_and(|doc| !doc.hidden())
        {
            finish_pip(&video);
        }
    });
}

pub(crate) fn pip_event(video: &HtmlVideoElement, kind: &str) {
    match kind {
        "emptied" | "ended" | "error" => return inline_only(video),
        "visibilitychange" | "pageshow" if video.has_attribute(PIP_EXIT) => {
            if mode(video).as_deref() == Some(FLOATING) {
                let _ = video.remove_attribute(PIP_EXIT);
            } else {
                check_pip_exit(video);
            }
            return;
        }
        "enterpictureinpicture" => (),
        "webkitpresentationmodechanged" if mode(video).as_deref() == Some(FLOATING) => (),
        "leavepictureinpicture" | "webkitpresentationmodechanged"
            if video.get_attribute(NATIVE).as_deref() == Some("pip") =>
        {
            let state = mode(video);
            if state.is_none() {
                return inline_only(video);
            }
            // A temporary pause and a fullscreen mode change can precede
            // visibilitychange. Neither is proof that the user closed PiP.
            if kind == "leavepictureinpicture"
                && video.owner_document().is_some_and(|doc| !doc.hidden())
                && video.paused() && state.as_deref() == Some("inline")
            {
                return finish_pip(video);
            }
            return check_pip_exit(video);
        }
        "leavepictureinpicture" => return inline_only(video),
        _ => return,
    }
    let _ = video.remove_attribute(PIP_EXIT);
    if video.has_attribute(PIP)
        && video.ready_state() >= 2
        && video.video_width() > 0
        && video.video_height() > 0
        && !video.ended()
        && video.error().is_none()
    {
        // Promote the ticket before retiring fullscreen so cancel does
        // not restore the inline opt-out during an active native handoff.
        let _ = video.set_attribute(PIP, "active");
        if video.get_attribute(NATIVE).as_deref() != Some("pip") {
            cancel(video);
            let _ = video.set_attribute(NATIVE, "pip");
        }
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
    if video.get_attribute(PIP).as_deref() == Some(FROM_FULLSCREEN) {
        inline_only(video);
    }
    for name in [NATIVE, INTENT, RETURN, REQUEST, PIP_RETURN, PIP_EXIT] {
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
        // A Bluefin pause is explicit even during the native transition.
        let _ = video.remove_attribute(INTENT);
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
        } else {
            let _ = video.remove_attribute(INTENT);
        }
    }
}

pub(super) fn event(video: &HtmlVideoElement, kind: &str) {
    // A PiP restore can also send beginfullscreen first. Let pip_event
    // settle the transition before allowing fullscreen to own the video.
    if matches!(kind, "webkitbeginfullscreen" | "fullscreenchange" | "webkitfullscreenchange"
        | "webkitpresentationmodechanged")
        && video.get_attribute(NATIVE).as_deref() == Some("pip")
    {
        return;
    }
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
        "visibilitychange" if video.owner_document().is_some_and(|d| d.hidden()) => {
            let _ = video.remove_attribute(RETURN);
            return;
        }
        "play" => {
            let _ = video.remove_attribute(RETURN);
            if video.get_attribute(NATIVE).as_deref() == Some("fullscreen") {
                let _ = video.set_attribute(INTENT, "playing");
            }
            return;
        }
        "pointerdown" | "keydown" | "seeked" => {
            let _ = video.remove_attribute(RETURN);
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
                super::focus_in_place(video);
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
    // A video-specific WebKit session may send fullscreenchange first.
    // A plain standards-based fullscreen exit still needs no repair.
    let webkit = video.get_attribute(PIP).as_deref() == Some(FROM_FULLSCREEN);
    let resume = (kind != "fullscreenchange" || webkit)
        && video.owner_document().is_some_and(|d| !d.hidden())
        && video.get_attribute(INTENT).is_some_and(|intent| {
            intent == "playing" || intent.parse::<f64>().is_ok_and(|at| now() - at <= 450.)
        });
    // WebKit may send endfullscreen before the PiP notification. Keep
    // permission briefly while the mode is changing or the tab is hidden.
    if video.get_attribute(PIP).as_deref() == Some(FROM_FULLSCREEN)
        && (mode(video).as_deref() != Some("inline")
            || video.owner_document().is_some_and(|d| d.hidden()))
    {
        let token = format!("handoff-{}", now());
        let _ = video.set_attribute(PIP, &token);
        let pending = video.clone();
        wasm_bindgen_futures::spawn_local(async move {
            delay(1200).await;
            if pending.get_attribute(PIP) == Some(token) {
                inline_only(&pending);
            }
        });
    }
    cancel(video);
    inline(video);
    if !resume {
        return;
    }
    let start = now();
    let ticket = start.to_string();
    let _ = video.set_attribute(RETURN, &ticket);
    let source = video.current_src();
    let video = video.clone();
    wasm_bindgen_futures::spawn_local(async move {
        // A swipe can report the exit before either the automatic pause
        // or the inline mode change. Keep one short-lived return intent
        // through the animation. Never issue a second play request.
        for wait in [120, 160, 180, 240, 320] {
            delay(wait).await;
            if video.get_attribute(RETURN).as_deref() != Some(ticket.as_str()) {
                return;
            }
            if now() - start > 1200.
                || !video.is_connected()
                || video.current_src() != source
                || video.ended()
                || video.error().is_some()
                || video.has_attribute(NATIVE)
                || video.owner_document().is_none_or(|d| d.hidden())
            {
                break;
            }
            if video.paused()
                && !super::television::native(&video)
                && mode(&video).is_none_or(|state| state == "inline")
            {
                let _ = video.remove_attribute(RETURN);
                Player::play(&video);
                return;
            }
        }
        let _ = video.remove_attribute(RETURN);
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
    if can_pop_out(video) && mode(video).is_some() {
        let _ = video.set_attribute(PIP, FROM_FULLSCREEN);
        let _ = video.remove_attribute(DISABLE_PIP);
    }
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
