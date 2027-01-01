//! Accessible browser controls for the same GPUI device journal. Only the
//! static web build mounts these. Native clipboard, selection and file picker
//! actions stay on the original trusted input event.
use super::*;
use bluefin_universal::connect::{self, web_match};
use futures_util::StreamExt;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/site/connect.js")]
extern "C" {
    fn installConnect(handler: &JsValue, format: &JsValue);
    fn updateConnect(json: &str);
    fn showInvitation(
        locator: &str,
        link: &str,
        side: u32,
        pixels: &[u8],
        deadline: f64,
        manual: &str,
    );
    fn clearInvitation();
    fn closeConnect();
    pub(super) fn manageConnect();
    #[wasm_bindgen(catch)]
    async fn confirmMatch(digits: &str, issuer: bool) -> Result<JsValue, JsValue>;
}

#[derive(Default)]
pub(super) struct Browser {
    issued: Option<[u8; 32]>,
    offer: Option<Job<()>>,
    lookup: Option<Job<String>>,
    last: String,
    failed: bool,
    share: Option<Share>,
    viewer: Option<Share>,
    choice_id: u32,
    share_id: u32,
}

struct Share {
    key: String,
    loading: Option<Job<connect::ShareChoices>>,
    choices: Option<connect::ShareChoices>,
    error: String,
}
impl Browser {
    pub(super) fn close(&mut self) {
        if !self.last.is_empty() {
            closeConnect();
        }
        *self = Self::default();
    }
}

async fn confirm(digits: String, issuer: bool) -> bool {
    confirmMatch(&digits, issuer)
        .await
        .ok()
        .and_then(|v| v.as_bool())
        == Some(true)
}

impl Bluefin {
    pub(super) fn install_connect(cx: &mut Context<Self>) {
        let (mut tx, mut rx) = futures_channel::mpsc::channel(4);
        let action =
            Closure::<dyn FnMut(String, JsValue)>::new(move |kind: String, data: JsValue| {
                let _ = tx.try_send((kind, data));
            });
        let format = Closure::<dyn Fn(String) -> String>::new(|input: String| {
            web_match::pasted_locator(&input).unwrap_or_default()
        });
        installConnect(&action.into_js_value(), &format.into_js_value());
        cx.spawn(async move |this, cx| {
            while let Some((kind, data)) = rx.next().await {
                if this
                    .update(cx, |app, cx| {
                        if app.shelf == Shelf::Settings && app.settings.page == Page::Pair {
                            app.web_pair_action(&kind, data);
                            app.changed(cx);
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
    fn web_pair_action(&mut self, kind: &str, data: JsValue) {
        if kind == "close" {
            self.settings_op(Op::Back);
            return;
        }
        if kind == "storage" {
            // Use the same authenticated library as Settings. Keep Connect
            // open underneath so Done restores the current peer list.
            self.browser_storage();
            return;
        }
        if kind == "cancelLookup" {
            self.settings.web_pair.lookup = None;
            self.settings.note.clear();
            return;
        }
        if kind == "refresh"
            && (self.settings.pairing.view.pending || self.settings.pairing.view.issuing)
        {
            connect::check_connection();
            self.settings.pairing.action(connect::Action::Status);
            return;
        }
        if self.settings.job.is_some() || self.settings.web_pair.lookup.is_some() {
            return;
        }
        let pairing = &mut self.settings.pairing;
        if kind == "stop" {
            self.settings.web_pair.offer = None;
            self.settings_op(Op::Hide);
            return;
        }
        if pairing.view.busy || pairing.preparing {
            return;
        }
        let ready = !pairing.view.issuing && !pairing.view.pending;
        match kind {
            "joinBrowser" if ready && pairing.code.is_empty() && host::persistent_connect()
                && !host::accepts_account_invitation() =>
            {
                let Some(request) = data.as_string() else {
                    return;
                };
                let Some(device) = pairing.view.devices.iter()
                    .find(|d| d.browser_request.as_ref() == Some(&request))
                else {
                    self.settings.note = "The linked device changed. Choose it again in Connect.".into();
                    return;
                };
                self.settings.note.clear();
                pairing.action(connect::Action::JoinBrowser { id: device.id.clone(), request });
            }
            "forget" | "unshare" if ready => {
                let Some(label) = data.as_string() else {
                    return;
                };
                let mut devices = pairing.view.devices.iter().filter(|d| d.label == label);
                let Some(device) = devices.next() else { return };
                if devices.next().is_some() {
                    self.settings.note =
                        "Two devices have the same short name. No changes were made.".into();
                    return;
                }
                let action = if kind == "forget" {
                    connect::Action::Forget(device.id.clone())
                } else if device.can_stop {
                    connect::Action::StopSharing(device.id.clone())
                } else {
                    return;
                };
                self.settings.note.clear();
                self.settings.auto_connect = true;
                pairing.action(action);
            }
            "cancelShare" => self.settings.web_pair.share = None,
            "choose" | "access" | "grant" if ready => {
                let Some(value) = data.as_string() else {
                    return;
                };
                let (key, selection) = if kind == "grant" {
                    let Ok((key, index, friend, review_id)) =
                        serde_json::from_str::<(String, usize, bool, u32)>(&value)
                    else {
                        return;
                    };
                    (key, Some((index, friend, review_id)))
                } else {
                    (value, None)
                };
                let Some((device, access)) = pairing.view.devices.iter().find_map(|device| {
                    device
                        .access
                        .iter()
                        .find(|a| a.key == key)
                        .map(|a| (device, a))
                }) else {
                    self.settings.note =
                        "Library access changed. Review the device and try again.".into();
                    return;
                };
                let panel = &mut self.settings.web_pair;
                if kind == "choose" && access.grant {
                    panel.share_id = panel.share_id.wrapping_add(1);
                    panel.share = Some(Share {
                        key,
                        loading: Some(instance::run(connect::share_choices(access.route.clone()))),
                        choices: None,
                        error: String::new(),
                    });
                    self.settings.note.clear();
                    return;
                }
                let collection = match selection {
                    Some((index, friend, id)) if access.grant && id == panel.share_id => {
                        let Some(choices) = panel
                            .share
                            .as_ref()
                            .filter(|s| s.key == key)
                            .and_then(|s| s.choices.as_ref())
                        else {
                            return;
                        };
                        let Some((mut choice, _)) = choices.folders.get(index).cloned() else {
                            return;
                        };
                        if friend && !choices.allow_friend {
                            return;
                        }
                        choice.friend_access = friend;
                        let Some(selection) = choices.grant_selection(&key, choice) else {
                            self.settings.note = "Review the library and access level again.".into();
                            return;
                        };
                        Some((choice, selection))
                    }
                    None if kind == "access" && !access.grant => None,
                    _ => return,
                };
                panel.share = None;
                let action = connect::Action::LibraryAccess(
                    device.id.clone(),
                    access.route.clone(),
                    collection,
                );
                self.settings.note.clear();
                self.settings.auto_connect = true;
                pairing.action(action);
            }
            "scope" if ready => {
                pairing.device_only = data.as_bool();
            }
            "autoShare" if ready => {
                let Some(enabled) = data.as_bool() else {
                    return;
                };
                let Some(route) = pairing.view.preferred_library().map(str::to_owned) else {
                    return;
                };
                pairing.device_only = None;
                self.settings.note.clear();
                pairing.action(connect::Action::AutomaticSharing(route, enabled));
            }
            "findLibrary" if ready => {
                connect::wake();
                self.settings.note.clear();
                if let Err(error) = host::find_library() {
                    self.error = error;
                }
                mesh::library_return::find();
                pairing.action(connect::Action::Status);
            }
            "viewer" if ready && host::accepts_account_invitation() => {
                let panel = &mut self.settings.web_pair;
                panel.viewer = None;
                self.settings.note.clear();
                let Some(index) = data.as_f64().filter(|n| n.fract() == 0. && *n >= 0.) else {
                    return;
                };
                let Some((route, _)) = pairing.view.libraries.get(index as usize)
                    .filter(|(key, _)| pairing.view.shareable.contains(key))
                else {
                    self.settings.note = "Review the library again before sharing.".into();
                    return;
                };
                panel.choice_id = panel.choice_id.wrapping_add(1);
                panel.viewer = Some(Share {
                    key: route.clone(),
                    loading: Some(instance::run(connect::share_choices(route.clone()))),
                    choices: None,
                    error: String::new(),
                });
            }
            "showViewer" if ready && host::accepts_account_invitation() => {
                let Some((id, index, duration)) = data.as_string().and_then(|s| {
                    serde_json::from_str::<(u32, usize, u64)>(&s).ok()
                }) else { return };
                let Some(seconds) = connect::invitation_seconds(duration) else {
                    self.settings.note = "Choose a duration between 30 seconds and 24 hours.".into();
                    return;
                };
                let panel = &mut self.settings.web_pair;
                let Some(viewer) = panel.viewer.as_ref()
                    .filter(|v| id == panel.choice_id && pairing.view.shareable.contains(&v.key))
                else {
                    self.settings.note = "The library changed. Choose it again.".into();
                    return;
                };
                let Some(choices) = &viewer.choices else { return };
                let Some((collection, _)) = choices.folders.get(index) else { return };
                if collection.friend_access { return; }
                let action = connect::Action::ShowViewer(
                    seconds, viewer.key.clone(), *collection, choices.selection.clone()
                );
                if let Err(error) = host::remember_connect(true) {
                    self.settings.note = error;
                    return;
                }
                self.settings.restore_saved = false;
                self.settings.note.clear();
                pairing.action(action);
            }
            "show" if ready => {
                let Some(seconds) = data
                    .as_f64()
                    .filter(|s| s.is_finite() && s.fract() == 0.)
                    .and_then(|s| connect::invitation_seconds(s as u64))
                else {
                    self.settings.note =
                        "Choose a duration between 30 seconds and 24 hours.".into();
                    return;
                };
                pairing.duration = Some(seconds);
                self.settings_op(Op::Issue);
            }
            "refresh" => self.settings_op(Op::Retry),
            "clear" if pairing.view.can_cancel || pairing.view.expired => {
                self.settings.note.clear();
                pairing.code = Zeroizing::default();
                pairing.action(if pairing.view.can_cancel {
                    connect::Action::CancelPending
                } else {
                    connect::Action::ClearExpired
                });
            }
            "library" => {
                if let Some(index) = data.as_f64()
                    && let Some((id, _)) = pairing.view.libraries.get(index as usize)
                {
                    let id = id.clone();
                    self.settings_op(Op::Linked(id));
                }
            }
            "image" if ready => {
                let bytes = js_sys::Uint8Array::new(&data);
                if bytes.length() == 0 || bytes.length() > 8 * 1024 * 1024 {
                    self.settings.note = "Choose a QR image smaller than 8 MB.".into();
                    return;
                }
                let bytes = bytes.to_vec();
                match connect::read_device_qr(&bytes).or_else(|_| mesh::image_code(&bytes)) {
                    Ok(code) => {
                        pairing.code = Zeroizing::new(code);
                        self.settings.note.clear();
                    }
                    Err(_) => self.settings.note = "No current bluefin invitation found. Choose a clear image with the entire QR code.".into(),
                }
            }
            "reset" => {
                pairing.code = Zeroizing::default();
                pairing.error.clear();
                self.settings.note.clear()
            }
            "review" if ready => {
                let Some(text) = data.as_string() else { return };
                if mesh::check_invitation(&text).is_ok()
                    || connect::compare_received(&text).is_some()
                {
                    pairing.code = Zeroizing::new(text);
                    pairing.error.clear();
                    self.settings.note.clear();
                } else {
                    self.settings.note = "Choose a valid, unexpired Bluefin invitation.".into();
                }
            }
            "acceptAccount"
                if ready
                    && host::accepts_account_invitation()
                    && mesh::check_invitation(&pairing.code).is_ok() =>
            {
                self.settings_op(Op::Claim);
            }
            "claim" if ready => {
                if let Some(text) = data.as_string().filter(|text| !text.trim().is_empty()) {
                    pairing.code = Zeroizing::new(text.trim().to_string());
                }
                let input = &pairing.code;
                if let Ok(locator) = web_match::normalize_locator(input) {
                    self.settings.note.clear();
                    pairing.error.clear();
                    self.settings.web_pair.lookup = Some(instance::run(async move {
                        web_match::find(&locator, |v| confirm(v, false)).await
                    }));
                } else if connect::device_code(input).is_ok() {
                    self.settings_op(Op::Claim);
                } else {
                    pairing.code = Zeroizing::default();
                    self.settings.note =
                        "Enter the three digits or paste a private invitation link.".into();
                }
            }
            _ => {}
        }
    }
    pub(super) fn update_web_pair(&mut self, visible: bool, cx: &mut Context<Self>) {
        if !visible {
            self.settings.web_pair.close();
            return;
        }
        if let Some(lookup) = &mut self.settings.web_pair.lookup {
            lookup.notify_on_completion(cx);
            if let Some(result) = lookup.poll() {
                self.settings.web_pair.lookup = None;
                match result {
                    Ok(code) => {
                        self.settings.pairing.code = Zeroizing::new(code);
                        self.settings_op(Op::Claim);
                    }
                    Err(e) => {
                        self.settings.pairing.code = Zeroizing::default();
                        self.settings.note = e;
                    }
                }
            }
        }
        let panel = &mut self.settings.web_pair;
        let p = &self.settings.pairing;
        let v = &p.view;
        let invitation = v
            .invitation
            .as_ref()
            .filter(|_| v.issuing && p.remaining_minutes().is_some_and(|m| m > 0));
        let id = invitation.map(|value| value.invitation_id);
        if id != panel.issued {
            // While restoring from Home we know an invitation exists before
            // its private image is available. Refresh even when the public
            // status fields still say "issuing".
            panel.last.clear();
            clearInvitation();
            panel.issued = id;
            panel.offer = None;
            panel.failed = false;
            if let Some(invite) = invitation
                && let Ok(code) = invite.to_code()
                && let Ok((side, bytes)) = connect::invitation_pixels(invite, true)
            {
                let locator = if v.numeric_available {
                    web_match::pairing_locator(invite).unwrap_or_default()
                } else {
                    panel.failed = true;
                    String::new()
                };
                showInvitation(
                    &locator,
                    &format!("https://bluefin.mov/#bluefin-connect={code}"),
                    side,
                    &bytes,
                    invite.expires_at_unix_ms as f64,
                    v.short.as_deref().unwrap_or_default(),
                );
                if !locator.is_empty() {
                    let invite = invite.clone();
                    panel.offer = Some(instance::run(async move {
                        web_match::offer(invite, |v| confirm(v, true)).await
                    }));
                }
            }
        }
        if let Some(offer) = &mut panel.offer {
            offer.notify_on_completion(cx);
            if let Some(reply) = offer.poll() {
                panel.failed = reply.is_err();
                panel.offer = None;
            }
        }
        if panel.share.as_ref().is_some_and(|s| {
            v.issuing
                || v.pending
                || !v
                    .devices
                    .iter()
                    .flat_map(|d| &d.access)
                    .any(|a| a.grant && a.key == s.key)
        }) {
            panel.share = None;
        }
        if panel.viewer.as_ref().is_some_and(|s| {
            v.issuing || v.pending || !v.shareable.contains(&s.key) || !host::accepts_account_invitation()
        }) {
            panel.viewer = None;
        }
        for share in [&mut panel.share, &mut panel.viewer].into_iter().flatten() {
            let Some(job) = &mut share.loading else { continue };
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                share.loading = None;
                match result {
                    Ok(choices) => share.choices = Some(choices),
                    Err(error) => share.error = error,
                }
            }
        }
        let share = panel.share.as_ref().map(|s| json!({
            "id": panel.share_id, "key": s.key, "loading": s.loading.is_some(), "error": s.error,
            "allowFriend": s.choices.as_ref().is_some_and(|c| c.allow_friend),
            "folders": s.choices.iter().flat_map(|c| c.folders.iter().map(|(_,label)|label)).collect::<Vec<_>>(),
        }));
        let viewer = panel.viewer.as_ref().map(|s| json!({
            "id": panel.choice_id,
            "library": v.libraries.iter().position(|(key, _)| key == &s.key),
            "loading": s.loading.is_some(), "error": s.error,
            "folders": s.choices.iter().flat_map(|c| c.folders.iter().map(|(_,label)|label)).collect::<Vec<_>>(),
        }));
        let message = [&p.error, &self.settings.note, &v.message]
            .into_iter()
            .find(|s| !s.is_empty())
            .map_or("", String::as_str);
        let received = if p.code.is_empty() {
            None
        } else if connect::compare_received(&p.code).is_some() {
            Some("device")
        } else if mesh::check_invitation(&p.code).is_ok() {
            Some(if host::accepts_account_invitation() {
                "account"
            } else {
                "passkeyRequired"
            })
        } else {
            None
        };
        let packet = json!({
            "viewer":viewer,
            "shareable":v.libraries.iter().enumerate().filter_map(|(i,(key,_))|
                (host::accepts_account_invitation() && v.shareable.contains(key)).then_some(i)
            ).collect::<Vec<_>>(),
            "share":share, "canCancel": v.can_cancel,
            "pending": v.pending, "resolving":v.resolving, "issuing":v.issuing, "expired":v.expired,
            "preparing":p.preparing, "busy":v.busy || self.settings.job.is_some(),
            "lookup":panel.lookup.is_some(), "inactive":panel.failed,
            "checks":connect::completed_checks(),
            "error": !p.error.is_empty() || !self.settings.note.is_empty(),
            "message":message, "peers":v.peers.len(),
            "browserLabel":v.browser_label, "browserApproval":p.browser_approval,
            "devices":v.devices, "phase":v.phase, "deviceOnly":p.device_only.unwrap_or(v.automatic.is_none()),
            "libraryPath":self.library.session.as_ref().and_then(|s|mesh::library_path(&s.token)),
            "recent":v.recent, "known":v.known, "reachable":v.reachable, "passkey":mesh::library_return::status(),
            "automatic":v.automatic.is_some(),
            "selectedLibrary":v.libraries.iter().find(|(key,_)| Some(key.as_str()) == v.automatic.as_deref().or(v.preferred_library())).map(|(_,label)|label),
            "retrying": self.settings.restore_waiting, "verifying": self.settings.restoring.is_some(),
            "enrolling": v.enrolling,
            "libraries":v.libraries.iter().map(|(_,label)|label).collect::<Vec<_>>(),
            "received":received,
        }).to_string();
        if packet != panel.last {
            updateConnect(&packet);
            panel.last = packet;
        }
    }
}
