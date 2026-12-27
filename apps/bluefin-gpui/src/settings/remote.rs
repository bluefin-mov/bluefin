//! Keep browser permissions, SDP and video in the browser. Connect authenticates
//! one peer and carries a single offer/answer exchange plus liveness frames.
use bluefin_universal::connect::screen_link;
use futures_util::future::{AbortHandle, Abortable};
use js_sys::Function;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/remote.js")]
extern "C" {
    #[wasm_bindgen(js_name = remoteAvailable)]
    pub fn available() -> bool;
    #[wasm_bindgen(catch, js_name = openRemote)]
    fn open_remote(start: &Function, hosted: bool) -> Result<bool, JsValue>;
}

pub fn open() -> bool {
    thread_local! {
        static START: Closure<dyn Fn(String, Function) -> JsValue> = Closure::new(start);
    }
    START.with(|start| {
        open_remote(
            start.as_ref().unchecked_ref(),
            !cfg!(feature = "static-site"),
        )
        .unwrap_or(false)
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
            if event("ready", "").is_err() {
                return;
            }
            let mut received = false;
            channel
                .run(
                    || {
                        let message = event("poll", "").ok()?.as_string()?;
                        if message.is_empty() {
                            Some((vec![0], 350))
                        } else {
                            Some((message.into_bytes(), 350))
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
