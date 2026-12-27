//! Keep browser permissions, SDP and video in the browser. Connect authenticates
//! one peer and carries a single offer/answer exchange plus liveness frames.
mod gateway;

use bluefin_universal::connect::screen_link;
use futures_util::future::{AbortHandle, Abortable};
use js_sys::Function;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/remote.js")]
extern "C" {
    #[wasm_bindgen(js_name = remoteAvailable)]
    pub fn available() -> bool;
    #[wasm_bindgen(catch, js_name = openRemote)]
    fn open_remote(start: &Function, hosted: bool, review: &Function) -> Result<bool, JsValue>;
}

pub fn open() -> bool {
    thread_local! {
        // The UI can present one reviewed gateway at a time. Closing, canceling,
        // replacing a review and opening another panel invalidate prior consent.
        static REVIEW: Closure<dyn FnMut(String, u32) -> JsValue> = {
            let mut pending = gateway::Review::default();
            Closure::new(move |input: String, ticket: u32| {
                if ticket != 0 {
                    JsValue::from_str(&pending.connect(ticket, &input).unwrap_or_default())
                } else {
                    let host = web_sys::window()
                        .and_then(|w| w.location().hostname().ok())
                        .unwrap_or_default();
                    match pending.begin(&input, &host) {
                        Some((id, origin)) => js_sys::Array::of2(&id.into(), &origin.into()).into(),
                        None => JsValue::NULL,
                    }
                }
            })
        };
        static START: Closure<dyn Fn(String, Function) -> JsValue> = Closure::new(start);
    }
    START.with(|start| {
        REVIEW.with(|review| {
            open_remote(
                start.as_ref().unchecked_ref(),
                !cfg!(feature = "static-site"),
                review.as_ref().unchecked_ref(),
            )
            .unwrap_or(false)
        })
    })
}

fn start(code: String, callback: Function) -> JsValue {
    let (stop, cancel) = AbortHandle::new_pair();
    wasm_bindgen_futures::spawn_local(async move {
        let event =
            |name: &str, data: &str| callback.call2(&JsValue::NULL, &name.into(), &data.into());
        let mut meeting = None;
        let task = async {
            let Ok(link) = screen_link((!code.is_empty()).then_some(code.as_str())).await else {
                return;
            };
            let link = meeting.insert(link);
            if let Some(invite) = link.invitation() {
                if event("invite", &invite).is_err() {
                    return;
                }
            }
            let Ok(channel) = link.channel().await else {
                return;
            };
            // Keep the closure alive only for this channel. A permit also
            // covers a description published while a heartbeat is in flight.
            let wake = std::sync::Arc::new(tokio::sync::Notify::new());
            let notify = wake.clone();
            let ready = Closure::<dyn Fn()>::new(move || notify.notify_one());
            if callback
                .call3(&JsValue::NULL, &"ready".into(), &"".into(), ready.as_ref())
                .is_err()
            {
                return;
            }
            let mut received = false;
            channel
                .run_screen(
                    || {
                        let message = event("poll", "").ok()?.as_string()?;
                        if message.is_empty() {
                            Some(vec![0])
                        } else {
                            Some(message.into_bytes())
                        }
                    },
                    |frame| {
                        if frame == [0] {
                            return true;
                        }
                        if received {
                            return false;
                        }
                        received = true;
                        std::str::from_utf8(frame).is_ok_and(|s| event("signal", s).is_ok())
                    },
                    wake,
                )
                .await;
        };
        if Abortable::new(task, cancel).await.is_ok() {
            let _ = event("ended", "");
        }
        if let Some(link) = meeting {
            link.close().await;
        }
    });
    Closure::once_into_js(move || stop.abort())
}
