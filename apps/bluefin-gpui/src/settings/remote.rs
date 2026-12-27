//! Keep browser permissions, SDP and video in the browser. Connect routes to
//! the selected pin. The personal passkey authenticates this channel before SDP.
mod gateway;
#[path = "../../desktop/host/src/protocol.rs"]
mod protocol;

use bluefin_universal::{
    connect::{RemoteTarget, ScreenRoute},
    linked_screen::Role,
};
use futures_util::future::{AbortHandle, Abortable};
use js_sys::Function;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/remote.js")]
extern "C" {
    #[wasm_bindgen(js_name = remoteAvailable)]
    pub fn available() -> bool;
    #[wasm_bindgen(js_name = gatewayAvailable)]
    pub fn gateway_available() -> bool;
    #[wasm_bindgen(js_name = canShareScreen)]
    pub fn can_share() -> bool;
    #[wasm_bindgen(js_name = personalRemoteAvailable)]
    pub fn personal() -> bool;
    #[wasm_bindgen(catch, js_name = remoteProof)]
    async fn remote_proof(context: &[u8]) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = openRemote)]
    fn open_remote(
        start: &JsValue,
        hosted: bool,
        review: &JsValue,
        mode: &str,
        label: &str,
    ) -> Result<bool, JsValue>;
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
    }
    REVIEW.with(|review| {
        open_remote(
            &JsValue::NULL,
            !cfg!(feature = "static-site"),
            review.as_ref(),
            "gateway",
            "",
        )
        .unwrap_or(false)
    })
}

pub fn linked(target: RemoteTarget, role: Role) -> bool {
    if !available() || !personal() || (role == Role::Share && !can_share()) {
        return false;
    }
    let label = target.label();
    let Some(route) = target.select(role) else {
        return false;
    };
    let mode = match role {
        Role::View => "view",
        Role::Share => "share",
    };
    // The JS media surface must consume this one-use start synchronously.
    // The target and local identity stay in Rust for the entire operation.
    let begin = Closure::once(move |callback: Function| start(route, callback));
    open_remote(begin.as_ref(), false, &JsValue::NULL, mode, &label).unwrap_or(false)
}

async fn prove(context: Vec<u8>) -> Option<[u8; 32]> {
    let proof = remote_proof(&context)
        .await
        .ok()?
        .dyn_into::<js_sys::Uint8Array>()
        .ok()?;
    if proof.length() != 32 {
        return None;
    }
    let mut result = [0; 32];
    proof.copy_to(&mut result);
    proof.fill(0, 0, 32);
    Some(result)
}

fn start(route: ScreenRoute, callback: Function) -> JsValue {
    let (stop, cancel) = AbortHandle::new_pair();
    wasm_bindgen_futures::spawn_local(async move {
        let event =
            |name: &str, data: &str| callback.call2(&JsValue::NULL, &name.into(), &data.into());
        let route = std::rc::Rc::new(route);
        let mut meeting = None;
        let task = async {
            let Some(link) = route.open().await else {
                return;
            };
            let link = meeting.insert(link);
            if !route.current() {
                return;
            }
            let Ok(channel) = link.channel(prove).await else {
                let _ = event("denied", "");
                return;
            };
            if !route.current() {
                return;
            }
            // Keep the closure alive only for this channel. A permit also
            // covers a description published while a heartbeat is in flight.
            let wake = std::sync::Arc::new(tokio::sync::Notify::new());
            let notify = wake.clone();
            let ready = Closure::<dyn Fn()>::new(move || notify.notify_one());
            // Input is a child of this authenticated meeting. A queued
            // browser event cannot keep a route alive or use a retired pin.
            // Use the same wire types and edge rules as the OS adapter.
            let weak = std::rc::Rc::downgrade(&route);
            let mut held = protocol::Held::default();
            let permit = Closure::<dyn FnMut(Vec<u8>) -> bool>::new(move |bytes: Vec<u8>| {
                weak.upgrade().is_some_and(|route| route.current())
                    && protocol::decode(&bytes).is_some_and(|action| held.apply(&action))
            });
            if callback
                .call4(
                    &JsValue::NULL,
                    &"ready".into(),
                    &"".into(),
                    ready.as_ref(),
                    permit.as_ref(),
                )
                .is_err()
            {
                return;
            }
            let mut received = false;
            channel
                .run_screen(
                    || {
                        if !route.current() {
                            return None;
                        }
                        let message = event("poll", "").ok()?.as_string()?;
                        if message.is_empty() {
                            Some(vec![0])
                        } else {
                            Some(message.into_bytes())
                        }
                    },
                    |frame| {
                        if !route.current() {
                            return false;
                        }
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
        let session = async {
            let retired = route.revoked();
            futures_util::pin_mut!(task, retired);
            futures_util::future::select(task, retired).await;
        };
        if Abortable::new(session, cancel).await.is_ok() {
            let _ = event("ended", "");
        }
        if let Some(link) = meeting {
            link.close().await;
        }
    });
    Closure::once_into_js(move || stop.abort())
}
