//! Keep capture permissions and video codecs in the browser. Connect routes to
//! the selected pin. The personal passkey authenticates this channel before media.
mod gateway;
#[path = "../../desktop/host/src/protocol.rs"]
mod protocol;

use bluefin_universal::{
    connect::{AppCommand, IncomingScreen, RemoteTarget, ScreenRoute},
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
    #[wasm_bindgen(js_name = canReceiveRequest)]
    fn accepting() -> bool;
    #[wasm_bindgen(js_name = canApplyRemoteCommand)]
    fn can_apply() -> bool;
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

/// Install once after unlocking Bluefin. Reuse the saved Connect journal
/// even if this device has no library and never opens the Remote shelf.
#[cfg(feature = "static-site")]
pub fn listen(cx: &mut gpui::Context<super::Bluefin>) {
    use futures_util::StreamExt;
    use super::Shelf;
    if !personal() {
        return;
    }
    let (send, mut commands) = futures_channel::mpsc::channel::<PendingAction>(2);
    cx.spawn(async move |this, cx| {
        while let Some(action) = commands.next().await {
            // Recheck the weak route at dispatch. A queued command owns neither
            // the session nor a reference that can keep a forgotten peer alive.
            let Some(route) = action.route.upgrade() else { continue };
            if !route.current() || !can_apply() { continue; }
            let applied = this.update(cx, |app, cx| {
                if app.searching || app.editing_menu || app.games.active()
                    || matches!(app.shelf, Shelf::Sources | Shelf::Settings)
                {
                    return false;
                }
                let page = match action.command {
                    AppCommand::Home => Shelf::Home,
                    AppCommand::Movies => Shelf::Movies,
                    AppCommand::Series => Shelf::Series,
                    AppCommand::Music => Shelf::Music,
                    AppCommand::Playback => {
                        let Some(player) = app.player.as_ref().or_else(|| app.docked_player()) else { return false };
                        if player.state().1 { return false; }
                        player.toggle();
                        app.changed(cx);
                        return true;
                    }
                };
                if app.player.is_some() || app.reader.is_some() || !app.order.contains(&page) {
                    return false;
                }
                app.in_menu = false;
                app.menu_slot = None;
                app.browse(page);
                app.changed(cx);
                true
            });
            let Ok(applied) = applied else { break };
            if route.current() && can_apply() {
                let event = if applied { "applied" } else { "declined" };
                let _ = action.reply.call2(&JsValue::NULL, &event.into(), &(action.command as u8).into());
            }
        }
    }).detach();
    wasm_bindgen_futures::spawn_local(async move {
        let _ = bluefin_universal::web_client::device_links_restore().await;
        RemoteTarget::listen(accepting, prove, |incoming| {
            let send = send.clone();
            let label = incoming.label.clone();
            let begin = Closure::once(move |callback: Function| {
                start(Request::Incoming(incoming, send), callback)
            });
            let _ = open_remote(begin.as_ref(), false, &JsValue::NULL, "share", &label);
        }).await;
    });
}

pub fn linked(target: RemoteTarget) -> bool {
    if !available() || !personal() {
        return false;
    }
    let label = target.label();
    let Some(route) = target.select(Role::View) else {
        return false;
    };
    let begin = Closure::once(move |callback: Function| start(Request::View(route), callback));
    open_remote(begin.as_ref(), false, &JsValue::NULL, "view", &label).unwrap_or(false)
}

struct PendingAction {
    route: std::rc::Weak<ScreenRoute>,
    command: AppCommand,
    reply: Function,
}

enum Request {
    View(ScreenRoute),
    Incoming(IncomingScreen, futures_channel::mpsc::Sender<PendingAction>),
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

fn start(request: Request, callback: Function) -> JsValue {
    let (stop, cancel) = AbortHandle::new_pair();
    wasm_bindgen_futures::spawn_local(async move {
        let event =
            |name: &str, data: &str| callback.call2(&JsValue::NULL, &name.into(), &data.into());
        let (route, incoming, mut commands) = match request {
            Request::View(route) => (route, None, None),
            Request::Incoming(IncomingScreen { route, link, channel, .. }, send) => (route, Some((link, channel)), Some(send)),
        };
        let route = std::rc::Rc::new(route);
        let mut meeting = None;
        let task = async {
            let channel = if let Some((link, channel)) = incoming {
                meeting = Some(link);
                channel
            } else {
                let Some(link) = route.open().await else { return };
                let link = meeting.insert(link);
                if !route.current() { return; }
                let Ok(channel) = link.channel(prove).await else {
                    let _ = event("denied", "");
                    return;
                };
                channel
            };
            if !route.current() {
                return;
            }
            // Keep the closure alive only for this channel. A permit also
            // covers media queued while a heartbeat is in flight.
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
            channel
                .run_screen(
                    || {
                        if !route.current() {
                            return None;
                        }
                        let frame = event("poll", "").ok()?.dyn_into::<js_sys::Uint8Array>().ok()?;
                        (frame.length() <= 2 * 1024 * 1024).then(|| frame.to_vec())
                    },
                    |frame| {
                        if !route.current() {
                            return false;
                        }
                        if let [6, code] = frame {
                            let Some(command) = AppCommand::decode(*code) else { return false };
                            let Some(send) = commands.as_mut() else { return false };
                            return can_apply() && send.try_send(PendingAction {
                                route: std::rc::Rc::downgrade(&route), command, reply: callback.clone(),
                            }).is_ok();
                        }
                        frame == [0] || callback.call2(
                            &JsValue::NULL,
                            &"media".into(),
                            &js_sys::Uint8Array::from(frame)
                        ).is_ok_and(|accepted| accepted.as_bool() == Some(true))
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
