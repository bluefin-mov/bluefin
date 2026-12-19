//! A local video-only presentation for WebKit devices which allow video
//! fullscreen but cannot present the document. Audio stays on the decoder.
use super::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{MediaStream, MediaStreamTrack};

const EVENTS: &[&str] = &[
    "loadedmetadata",
    "webkitbeginfullscreen",
    "webkitendfullscreen",
    "webkitpresentationmodechanged",
    "enterpictureinpicture",
    "pause",
    "play",
    "error",
];
pub(super) struct Presentation {
    output: HtmlVideoElement,
    stream: MediaStream,
    listener: Closure<dyn Fn(web_sys::Event)>,
    started: Cell<bool>,
    entered: Cell<bool>,
    pause: Cell<Option<f64>>,
}

impl Drop for Presentation {
    fn drop(&mut self) {
        for name in EVENTS {
            let _ = self
                .output
                .remove_event_listener_with_callback(name, self.listener.as_ref().unchecked_ref());
        }
        if self.entered.get() {
            let _ = xr::call(&self.output, "webkitExitFullscreen", &JsValue::UNDEFINED);
        }
        self.output.set_src_object(None);
        for track in self.stream.get_tracks() {
            track.unchecked_into::<MediaStreamTrack>().stop();
        }
        self.output.remove();
    }
}

impl Scene {
    pub(super) fn video_only_fullscreen(&self) -> bool {
        self.screen
            && self.song.is_none()
            && self.party.borrow().is_none()
            && self.xr.borrow().is_none()
            && !self.root.has_attribute("data-composite")
            && !self.root.has_attribute("data-display-only")
            && self.root.owner_document().is_some_and(|d| {
                !d.fullscreen_enabled()
                    && xr::get(&d, "webkitFullscreenEnabled").and_then(|v| v.as_bool())
                        != Some(true)
            })
            && xr::get(&self.video, "webkitEnterFullscreen").is_some_and(|f| f.is_function())
            && xr::get(&self.canvas, "captureStream").is_some_and(|f| f.is_function())
    }

    pub(super) fn present(self: &Rc<Self>) -> Option<()> {
        let document = self.root.owner_document()?;
        let output = document
            .create_element("video")
            .ok()?
            .dyn_into::<HtmlVideoElement>()
            .ok()?;
        host::presentation::inline_only(&output);
        output.set_muted(true);
        output.set_attribute("playsinline", "").ok()?;
        output.set_attribute("aria-hidden", "true").ok()?;
        output.set_id("bf-room-output");
        let weak = Rc::downgrade(self);
        // WebKit may deliver beginfullscreen inside the metadata callback.
        let listener = Closure::<dyn Fn(web_sys::Event)>::new(move |event: web_sys::Event| {
            if let Some(s) = weak.upgrade() {
                let kind = event.type_();
                if let Some(v) = event
                    .current_target()
                    .and_then(|t| t.dyn_into::<HtmlVideoElement>().ok())
                {
                    host::presentation::pip_event(&v, &kind);
                }
                s.presentation_event(&kind);
            }
        });
        // No requested frame rate. Capture only new canvas frames, with
        // no readback to Wasm, encoding, storage or network transport.
        let p = Presentation {
            stream: self.canvas.capture_stream().ok()?,
            output,
            listener,
            started: Cell::new(false),
            entered: Cell::new(false),
            pause: Cell::new(None),
        };
        for name in EVENTS {
            p.output
                .add_event_listener_with_callback(name, p.listener.as_ref().unchecked_ref())
                .ok()?;
        }
        document.body()?.append_child(&p.output).ok()?;
        p.output.set_src_object(Some(&p.stream));
        let play = p.output.play().ok()?;
        let output = p.output.clone();
        self.presentation.replace(Some(p));
        self.layout.set(None);
        self.wake();
        let weak = Rc::downgrade(self);
        spawn_local(async move {
            // A stalled video track can leave play() pending indefinitely.
            // Race initial playback with the same deadline as native entry.
            let start = async {
                if JsFuture::from(play).await.is_ok() {
                    std::future::pending::<()>().await;
                }
            };
            let timeout = host::delay(2500);
            futures_util::pin_mut!(start, timeout);
            futures_util::future::select(start, timeout).await;
            if let Some(s) = weak.upgrade()
                && s.presentation
                    .borrow()
                    .as_ref()
                    .is_some_and(|p| p.output == output && !p.entered.get())
            {
                s.stop_presentation(true);
            }
        });
        Some(())
    }

    fn presentation_event(self: &Rc<Self>, kind: &str) {
        let state = self.presentation.borrow();
        let Some(p) = state.as_ref() else { return };
        match kind {
            "loadedmetadata" if !p.started.replace(true) => {
                let output = p.output.clone();
                drop(state);
                if xr::call(&output, "webkitEnterFullscreen", &JsValue::UNDEFINED).is_err() {
                    self.stop_presentation(true);
                }
                return;
            }
            "webkitbeginfullscreen" => {
                p.entered.set(true);
                if self.video.paused() && !self.video.ended() {
                    let _ = p.output.pause();
                }
            }
            "webkitpresentationmodechanged"
                if xr::get(&p.output, "webkitPresentationMode")
                    .and_then(|v| v.as_string())
                    .as_deref()
                    == Some("fullscreen") =>
            {
                p.entered.set(true)
            }
            "pause" if p.entered.get() && !self.video.paused() => {
                p.pause.set(Some(motion::now()));
                let _ = self.video.pause();
            }
            "play" if p.entered.get() && self.video.paused() && !self.video.ended() => {
                p.pause.set(None);
                let _ = self.video.play();
            }
            "webkitendfullscreen" | "webkitpresentationmodechanged" | "error" => {
                let resume = p.pause.get().is_some_and(|at| motion::now() - at < 450.);
                let failed = !p.entered.replace(false) || kind == "error";
                drop(state);
                self.stop_presentation(failed);
                if resume && !self.video.ended() {
                    let _ = self.video.play();
                }
            }
            _ => (),
        }
    }

    pub(super) fn stop_presentation(&self, fallback: bool) {
        self.presentation.take();
        self.layout.set(None);
        if fallback && !television::expanded(&self.video) {
            television::expand(&self.video);
        }
        self.wake();
    }
}
