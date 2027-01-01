//! Standalone browser device links, isolated from account sessions and journals.
use crate::{
    device_link_journal::{MAX_BYTES, MAX_PEERS, Pending, Phase, Profile},
    protocol::Result,
};
use mesh_connect::{
    ConnectInvite, Error,
    browser::{
        DeviceIdentity, RelayPolicy,
        device_link::{
            DeviceLinkHost, claim, manual_code, normalize_manual_code, resolve_manual_code,
        },
        now_ms,
    },
    device_link::{ClaimAction, ClaimState, IssueState, SERVICE},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};
use wasm_bindgen::prelude::*;

#[cfg_attr(
    not(feature = "tv-web-host"),
    wasm_bindgen(module = "/device-links-platform.js")
)]
#[cfg_attr(
    feature = "tv-web-host",
    wasm_bindgen(module = "/tv-device-links-platform.js")
)]
extern "C" {
    #[wasm_bindgen(catch, js_name=openDeviceLinkVault)]
    async fn open_vault(remember: bool) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name=saveDeviceLinkVault)]
    async fn save_vault(revision: f64, value: String) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name=releaseDeviceLinkVault)]
    fn release_vault();
    #[cfg(not(feature = "tv-web-host"))]
    #[wasm_bindgen(catch, js_name=hasRememberedDeviceLinkVault)]
    async fn has_remembered_vault() -> std::result::Result<JsValue, JsValue>;
}
#[cfg_attr(
    not(feature = "tv-web-host"),
    wasm_bindgen(module = "/mesh-platform.js")
)]
#[cfg_attr(
    feature = "tv-web-host",
    wasm_bindgen(module = "/tv-device-links-platform.js")
)]
extern "C" {
    #[cfg(not(feature = "bundled-connect-policy"))]
    #[wasm_bindgen(catch,js_name=readMeshPolicy)]
    async fn read_policy() -> std::result::Result<JsValue, JsValue>;
}
#[cfg(feature = "tv-web-host")]
#[wasm_bindgen(module = "/tv-device-links-platform.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = tvDeviceInvitationURL)]
    fn tv_invitation_url(code: &str) -> std::result::Result<String, JsValue>;
}
#[cfg(feature = "tv-web-host")]
fn invitation_url(code: &str) -> Result<String> {
    tv_invitation_url(code)
        .map_err(|_| "The installed TV application identity is unavailable.".into())
}
#[cfg(not(feature = "tv-web-host"))]
fn invitation_url(code: &str) -> Result<String> {
    let location = web_sys::window().ok_or("Browser unavailable.")?.location();
    let mut url = url::Url::parse(
        &location
            .href()
            .map_err(|_| "Browser location unavailable.")?,
    )
    .map_err(|_| "Invalid browser location.")?;
    url.set_query(None);
    url.set_fragment(Some(&format!("bluefin-connect={code}")));
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err("A trusted HTTPS page is required.".into());
    }
    Ok(url.into())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    revision: u64,
    value: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    version: u16,
    enabled: bool,
    relays: Vec<String>,
    #[serde(default)]
    directory: Option<mesh_connect::connect_directory::ConnectDirectory>,
}
pub(crate) async fn relays() -> Result<Vec<String>> {
    // Public static releases carry the exact peer relay allowlist with the
    // authenticated application. No policy GET on the local issuance path.
    #[cfg(feature = "bundled-connect-policy")]
    let value = include_str!("../mesh-policy.json");
    #[cfg(not(feature = "bundled-connect-policy"))]
    let value = read_policy()
        .await
        .map_err(|_| "The trusted application relay policy is unavailable.")?
        .as_string()
        .ok_or("Invalid application relay policy.")?;
    if value.len() > 8192 {
        return Err("Relay policy size limit.".into());
    }
    let value: Policy =
        serde_json::from_str(&value).map_err(|_| "Invalid application relay policy.")?;
    if value.version != 1 || !value.enabled || value.relays.len() > 2 {
        return Err("Browser device linking is not enabled for this installation.".into());
    }
    if let Some(directory) = &value.directory {
        directory
            .validate()
            .map_err(|_| "Invalid Connect directory policy.")?;
    }
    RelayPolicy::allowlist(value.relays.clone()).map_err(|_| "No approved relay is configured.")?;
    Ok(value.relays)
}
fn failure(error: Error) -> String {
    if matches!(error, Error::Expired) {
        "This device invitation expired. Ask for a fresh code.".into()
    } else {
        "The device link is not confirmed. Keep the saved request and resume when the other device is available.".into()
    }
}
thread_local! {
    static OWNER:RefCell<Option<Owner>>=const {RefCell::new(None)};
    static BUSY:Cell<bool>=const {Cell::new(false)};
    // A claim can outlast a UI poll if the issuer is asleep. Only expose
    // the committed, public recipient view while the network owns the journal.
    static CLAIM_VIEW:RefCell<Option<(bool, Value)>>=const {RefCell::new(None)};
    static RETIRED:Cell<bool>=const {Cell::new(false)};
    static CLEARING_REQUEST: Cell<bool> = const {Cell::new(false)};
    static CHECKS: Cell<u32> = const {Cell::new(0)};
    static CHECK_AGAIN: Cell<bool> = const {Cell::new(false)};
    static RETRYING:Cell<bool>=const {Cell::new(false)};
    static WAIT: RefCell<Option<futures_util::future::AbortHandle>> = const { RefCell::new(None) };
    static INTERRUPTIBLE: RefCell<Option<futures_util::future::AbortHandle>> = const { RefCell::new(None) };
    static PUMP_RUNNING:Cell<bool>=const {Cell::new(false)};
}
pub(crate) fn ensure_current() -> Result<()> {
    if RETIRED.with(Cell::get) {
        Err("This page has closed. Reload Bluefin to connect.".into())
    } else {
        Ok(())
    }
}
// A cancelled request releases the owner asynchronously. Reserve the next
// turn so a queued Check connection cannot immediately reclaim it.
struct ClearingRequest;
impl Drop for ClearingRequest {
    fn drop(&mut self) {
        CLEARING_REQUEST.with(|flag| flag.set(false));
    }
}

struct Operation;
impl Operation {
    fn enter() -> Result<Self> {
        ensure_current()?;
        if BUSY.with(|b| b.replace(true)) {
            Err("Another device operation is still finishing.".into())
        } else {
            Ok(Self)
        }
    }
}
impl Drop for Operation {
    fn drop(&mut self) {
        CLAIM_VIEW.with(|view| view.borrow_mut().take());
        BUSY.with(|b| b.set(false));
    }
}

/// Navigation can cancel a tap before the local commit. It never owns a socket.
#[derive(Default)]
pub struct ConnectScreen {
    closed: Cell<bool>,
}
impl ConnectScreen {
    pub fn entered() -> Self {
        Self::default()
    }
    pub fn close(&self) {
        self.closed.set(true);
    }
}

pub(crate) mod remote;

struct Owner {
    remote_directory: Option<std::sync::Arc<remote::Directory>>,
    remote_epoch: tokio::sync::watch::Sender<()>,
    profile: Profile,
    browser_label: Option<String>,
    revision: u64,
    remember: bool,
    host: Option<DeviceLinkHost>,
    screen: Weak<ConnectScreen>,
    resources: crate::web_peer_audio::Resources,
    protocols: crate::mesh_protocols::Manager,
    protocols_suspended: bool,
}
impl Owner {
    async fn open(remember: bool) -> Result<Self> {
        let raw = open_vault(remember)
            .await
            .map_err(|error| {
                error
                    .as_string()
                    .unwrap_or_else(|| "Protected device storage is unavailable.".into())
            })?
            .as_string()
            .ok_or("Invalid device journal.")?;
        if raw.len() > MAX_BYTES * 2 {
            return Err("Device journal size limit.".into());
        }
        let record: Record = serde_json::from_str(&raw).map_err(|_| "Invalid device journal.")?;
        if record.revision > 9_007_199_254_740_990 {
            return Err("Device journal revision limit.".into());
        }
        let (profile, fresh) = match record.value {
            Some(text) => (Profile::decode(&text)?, false),
            None => {
                let device = DeviceIdentity::generate().map_err(failure)?;
                (Profile::new(*device.export_seed()), true)
            }
        };
        let identity = DeviceIdentity::from_seed(profile.seed).map_err(failure)?;
        let browser_label = if remember && remembered_browser() {
            Some(crate::connect::browser_pairing_label(
                &identity.listener_endpoint_id().map_err(failure)?,
                &identity.certificate_sha256(),
            ))
        } else {
            None
        };
        let mut owner = Self {
            remote_directory: None,
            remote_epoch: tokio::sync::watch::channel(()).0,
            profile,
            browser_label,
            revision: record.revision,
            remember,
            host: None,
            screen: Weak::new(),
            resources: Default::default(),
            protocols: Default::default(),
            protocols_suspended: false,
        };
        if fresh {
            owner.commit(owner.profile.clone()).await?;
        }
        // Loading an invitation, including after a browser restart, is local.
        // Only the background pump starts the transport.
        start_pump();
        crate::mesh::library_links::update_profile(
            owner.profile.clone(),
            owner.remember,
            owner.protocols_suspended,
        );
        owner.publish_remote();
        Ok(owner)
    }
    async fn commit(&mut self, next: Profile) -> Result<()> {
        let encoded = next.encode()?;
        save_vault(self.revision as f64,encoded).await.map_err(|_| "The device journal could not be saved. Keep this page open and resume the same request.")?;
        if self.profile.peers != next.peers || self.profile.peer_routes != next.peer_routes
            || self.profile.mesh_paused != next.mesh_paused
        {
            self.revoke_remote();
        }
        self.profile = next;
        self.publish_remote();
        self.revision += 1;
        wake();
        crate::mesh::library_links::update_profile(
            self.profile.clone(),
            self.remember,
            self.protocols_suspended,
        );
        Ok(())
    }
    async fn persist_issuer(&mut self) -> Result<()> {
        for _ in 0..8 {
            let Some(host) = self.host.as_ref() else {
                return Ok(());
            };
            let snapshot = host.snapshot().map_err(failure)?;
            if self.profile.issuer_state.as_ref() != Some(&snapshot) {
                let mut next = self.profile.clone();
                next.issuer_state = Some(snapshot.clone());
                self.commit(next).await?;
            }
            match self
                .host
                .as_ref()
                .ok_or("The issuer has closed.")?
                .persisted(&snapshot)
            {
                Ok(()) => return Ok(()),
                Err(Error::InvalidMessage) => continue,
                Err(error) => return Err(failure(error)),
            }
        }
        Err("The saved issuer is advancing. Resume its exact request.".into())
    }
    async fn reconcile(&mut self) -> Result<()> {
        self.persist_issuer().await?;
        self.resources.reconcile().await;
        let Some(host) = self.host.as_ref() else {
            return Ok(());
        };
        let mut status = host.status().map_err(failure)?;
        if let Some(peer) = status.peer {
            let address = host.peer_address().map_err(failure)?;
            host.seal(None).map_err(failure)?;
            let mut next = self.profile.clone();
            let mut changed = !next.peers.contains(&peer);
            next.remember(peer)?;
            if let Some(address) = address {
                changed |=
                    next.remember_route(peer, address.relay_urls, address.direct_addresses)?;
            }
            if changed {
                self.commit(next).await?;
            }
            self.persist_issuer().await?;
            let operation = self
                .profile
                .issue
                .ok_or("The saved sharing operation is missing.")?;
            crate::mesh::library_links::bind(&self.profile, operation, peer, None).await?;
            if !crate::mesh::library_links::ready(&self.profile, operation, peer).await? {
                return Ok(());
            }
            status = self
                .host
                .as_ref()
                .ok_or("The listener has closed.")?
                .seal(Some(peer))
                .map_err(failure)?;
            self.persist_issuer().await?;
            status = self
                .host
                .as_ref()
                .ok_or("The issuer has closed.")?
                .status()
                .map_err(failure)?;
        }
        if status.replaceable {
            if let Some(host) = self.host.take() {
                host.retire().await;
            }
            let mut next = self.profile.clone();
            next.issue = None;
            next.issuer_state = None;
            next.numeric_attempts = None;
            self.commit(next).await?;
        }
        Ok(())
    }
    fn browser_ready(&self) -> bool {
        self.remember
            && self.browser_label.is_some()
            && remembered_browser()
            && !self.profile.mesh_paused
            && !self.protocols_suspended
            && self.profile.issue.is_none()
            && self.host.is_none()
            && self.profile.pending.is_none()
            && self.profile.manual_lookup.is_none()
    }
    fn view(&self) -> Result<Value> {
        let mut value = self.profile.public();
        if self.browser_ready() {
            value["browserLabel"] = json!(self.browser_label);
            for (row, peer) in value["peers"].as_array_mut().into_iter().flatten().zip(&self.profile.peers) {
                if self.profile.peer_routes.iter().any(|route| {
                    route.peer == *peer && !route.relay_urls.is_empty()
                }) {
                    row["browserRequest"] = crate::connect::browser_request_key(peer).into();
                }
            }
        }
        if let Some(pending) = &self.profile.pending {
            if pending.phase != Phase::Preparing {
                value["pending"]["expiresAtUnixMs"] = pending
                    .invitation
                    .expires_at_unix_ms
                    .saturating_add(mesh_connect::device_link::DELIVERY_RETENTION_MS)
                    .into();
            }
        }
        if RETRYING.with(Cell::get)
            && (self.profile.pending.is_some()
                || self.profile.manual_lookup.is_some()
                || self.profile.issue.is_some())
        {
            value["retrying"] = true.into();
        }
        value["remembered"] = self.remember.into();
        value["resources"] = self.resources.view()?;
        value["protocols"] = serde_json::to_value(self.protocols.snapshot())
            .map_err(|_| "The mesh status could not be displayed.")?;
        value["protocolsSuspended"] = self.protocols_suspended.into();
        if let Some(snapshot) = &self.profile.issuer_state {
            let status = match &self.host {
                Some(host) => host.status().map_err(failure)?,
                None => snapshot
                    .status(now_ms().map_err(failure)?)
                    .map_err(failure)?,
            };
            value["hostState"] =
                serde_json::to_value(status.state).map_err(|_| "Invalid device status.")?;
            value["replaceable"] = status.replaceable.into();
            let short_code =
                crate::mesh::library_links::published_short_code(snapshot.invitation.invitation_id);
            if matches!(status.state, IssueState::Issued) {
                let invite = &snapshot.invitation;
                let code = invite.to_code().map_err(failure)?;
                let link = invitation_url(&code)?;
                value["invitation"] = json!({"code":code,"webLink":link,"expiresAtUnixMs":invite.expires_at_unix_ms,"singleUse":true});
                value["invitation"]["manualCode"] = manual_code(invite).map_err(failure)?.into();
                value["invitation"]["numericAvailable"] = self.profile.numeric_attempts
                    .is_some_and(|n| n < mesh_connect::device_link::MAX_MATCH_ATTEMPTS).into();
                if let Some(short_code) = short_code {
                    value["invitation"]["shortCode"] = json!(short_code);
                }
            }
        }
        Ok(value)
    }
    async fn issue(
        &mut self,
        lifetime_seconds: u64,
        device_only: bool,
        screen: Option<&ConnectScreen>,
        viewer: Option<(String, crate::library_handoff::Collection, String)>,
    ) -> Result<()> {
        let consent_epoch = crate::mesh::library_links::consent_epoch();
        self.reconcile().await?;
        ensure_current()?;
        if self.host.is_some() {
            return if viewer.is_some() {
                Err("Close the current invitation before creating another.".into())
            } else {
                Ok(())
            };
        }
        if viewer.is_some() && (!self.remember || restricted_browser() || self.profile.mesh_paused)
        {
            return Err("Use your remembered trusted owner profile to share a library.".into());
        }
        if self.profile.issue.is_some() {
            return Err("Close the saved invitation before creating another code.".into());
        }
        if self.profile.pending.is_some() || self.profile.manual_lookup.is_some() {
            return Err("Finish the saved claim before creating another code.".into());
        }
        if self.profile.peers.len() >= MAX_PEERS {
            return Err("Remove a linked device before adding another.".into());
        }
        let identity = DeviceIdentity::from_seed(self.profile.seed).map_err(failure)?;
        let cancelled = || screen.is_some_and(|screen| screen.closed.get());
        if cancelled() {
            return Ok(());
        }
        let snapshot =
            DeviceLinkHost::local_invitation(&identity, relays().await?, lifetime_seconds)
                .map_err(failure)?;
        ensure_current()?;
        let mut next = self.profile.clone();
        let operation = *uuid::Uuid::new_v4().as_bytes();
        next.issue = Some(operation);
        next.issuer_state = Some(snapshot);
        #[cfg(feature = "bundled-connect-policy")]
        {
            next.numeric_attempts = Some(0);
        }
        // Consent is a local snapshot of eligible peers. Do not sign in or
        // open a media session to prepare a device invitation.
        if let Some((route, collection, selection)) = viewer {
            let expires = next
                .issuer_state
                .as_ref()
                .ok_or("Missing invitation state.")?
                .invitation
                .expires_at_unix_ms;
            crate::mesh::library_links::capture_viewer(
                &next,
                operation,
                &route,
                collection,
                &selection,
                expires,
                consent_epoch,
            )
            .await?;
        } else {
            crate::mesh::library_links::capture(
                &next,
                operation,
                self.remember,
                consent_epoch,
                device_only,
            )
            .await?;
        }
        if cancelled() {
            return Ok(());
        }
        self.commit(next).await?;
        if cancelled() {
            self.retire().await?;
        }
        Ok(())
    }
    async fn listen(&mut self) -> Result<()> {
        if self.host.is_some() || self.profile.mesh_paused || self.protocols_suspended {
            return Ok(());
        }
        let Some(snapshot) = self.profile.issuer_state.clone() else {
            return Ok(());
        };
        let identity = DeviceIdentity::from_seed(self.profile.seed).map_err(failure)?;
        self.host = Some(
            DeviceLinkHost::restore(&identity, relays().await?, snapshot)
                .await
                .map_err(failure)?,
        );
        Ok(())
    }
    async fn retire(&mut self) -> Result<()> {
        if let Some(operation) = self.profile.issue {
            // Cancel saved library intent before closing the issuance transport.
            // A later listener reconciliation cannot revive this invitation.
            crate::mesh::library_links::cancel_viewer(operation).await?;
        }
        if self.host.is_none()
            && self.profile.issue.is_some()
            && self
                .profile
                .issuer_state
                .as_ref()
                .is_none_or(|s| s.revision == 1)
        {
            // Explicit retirement of an older format cannot recreate its lost
            // process; it is distinct from silently replacing a saved claim.
            let mut next = self.profile.clone();
            next.issue = None;
            next.issuer_state = None;
            next.numeric_attempts = None;
            self.commit(next).await?;
        }
        if self.host.is_none() && self.profile.issuer_state.is_some() {
            self.listen().await?;
        }
        if let Some(host) = &self.host {
            host.seal(None).map_err(failure)?;
        }
        self.reconcile().await
    }
    async fn begin(&mut self, code: String, device_only: bool) -> Result<()> {
        let consent_epoch = crate::mesh::library_links::consent_epoch();
        ensure_current()?;
        if self.host.is_some() || self.profile.issue.is_some() {
            return Err(
                "Close this device's displayed code before scanning another device.".into(),
            );
        }
        if self.profile.manual_lookup.is_some() {
            return Err("Finish or cancel the saved pairing code first.".into());
        }
        if let Ok(key) = normalize_manual_code(&code) {
            if self.profile.pending.is_some() || self.profile.peers.len() >= MAX_PEERS {
                return Err("Finish the saved request or remove an old device first.".into());
            }
            let operation = *uuid::Uuid::new_v4().as_bytes();
            let mut next = self.profile.clone();
            // Save the exact user action before dialing. The invitation's own
            // expiry is checked on resolution and is never extended by this cap.
            next.manual_lookup = Some(crate::device_link_journal::ManualLookup {
                code: key,
                request_id: operation,
                deadline: now_ms().map_err(failure)?.saturating_add(86_400_000),
            });
            crate::mesh::library_links::capture(
                &next,
                operation,
                self.remember,
                consent_epoch,
                device_only,
            )
            .await?;
            return self.commit(next).await;
        }
        let code = if mesh_connect::library_link::normalize_short_code(&code).is_ok() {
            crate::mesh::library_links::resolve_short_code(&code, self.remember).await?
        } else {
            code
        };
        let invite = preview(&code)?;
        let identity = DeviceIdentity::from_seed(self.profile.seed).map_err(failure)?;
        if identity.listener_endpoint_id().map_err(failure)? == invite.endpoint_id {
            return Err("This is this browser's own code. Scan it on the other device.".into());
        }
        let policy = RelayPolicy::allowlist(relays().await?).map_err(failure)?;
        policy.permits(&invite.server_address()).map_err(|_| "This invitation has no approved browser relay route. Ask the other device to create a new code when its relay is connected.")?;
        ensure_current()?;
        if let Some(saved) = &self.profile.pending {
            if saved.invitation.to_code().map_err(failure)? != invite.to_code().map_err(failure)? {
                return Err("Resume the existing saved claim before scanning another code.".into());
            }
        } else {
            let mut next = self.profile.clone();
            let operation = *uuid::Uuid::new_v4().as_bytes();
            next.pending = Some(Pending {
                invitation: invite,
                request_id: operation,
                phase: Phase::Preparing,
            });
            crate::mesh::library_links::capture(
                &next,
                operation,
                self.remember,
                consent_epoch,
                device_only,
            )
            .await?;
            self.commit(next).await?;
        }
        // The durable request is enough to render the waiting state. The
        // page-owned pump continues even if the user leaves the Connect view.
        Ok(())
    }
    async fn resolve_saved_code(&mut self) -> Result<()> {
        let Some(lookup) = self.profile.manual_lookup.as_ref() else {
            return Ok(());
        };
        if now_ms().map_err(failure)? >= lookup.deadline || self.protocols_suspended {
            return Ok(());
        }
        let view = self.view()?;
        CLAIM_VIEW.with(|slot| *slot.borrow_mut() = Some((self.remember, view)));
        let identity = DeviceIdentity::from_seed(self.profile.seed).map_err(failure)?;
        let policy = RelayPolicy::allowlist(relays().await?).map_err(failure)?;
        let (handle, registration) = futures_util::future::AbortHandle::new_pair();
        INTERRUPTIBLE.with(|slot| slot.replace(Some(handle)));
        let result = futures_util::future::Abortable::new(
            resolve_manual_code(&lookup.code, &identity, policy.clone()),
            registration,
        )
        .await;
        INTERRUPTIBLE.with(|slot| slot.take());
        let Ok(result) = result else { return Ok(()) };
        let invitation = result.map_err(failure)?;
        ensure_current()?;
        if now_ms().map_err(failure)? >= lookup.deadline
            || identity.listener_endpoint_id().map_err(failure)? == invitation.endpoint_id
        {
            return Err("Check the code on your other device.".into());
        }
        policy
            .permits(&invitation.server_address())
            .map_err(failure)?;
        let mut next = self.profile.clone();
        next.manual_lookup = None;
        next.pending = Some(Pending {
            invitation,
            request_id: lookup.request_id,
            phase: Phase::Preparing,
        });
        self.commit(next).await
    }
    async fn advance(&mut self) -> Result<()> {
        let Some(pending) = self.profile.pending.clone() else {
            return Ok(());
        };
        let window_action = match pending.phase {
            Phase::Preparing => ClaimAction::Prepare,
            Phase::Confirming => ClaimAction::Confirm,
            Phase::Acknowledging => ClaimAction::Acknowledge,
        };
        mesh_connect::device_link::validate_claim_window(
            &pending.invitation,
            window_action,
            now_ms().map_err(failure)?,
        )
        .map_err(|_| "The saved invitation expired. Clear it and scan a fresh code.".to_owned())?;
        if pending.phase == Phase::Acknowledging
            && !crate::mesh::library_links::ready(&self.profile, pending.request_id, pending.peer())
                .await?
        {
            return Ok(());
        }
        let action = match pending.phase {
            Phase::Preparing => ClaimAction::Prepare,
            Phase::Confirming => ClaimAction::Confirm,
            Phase::Acknowledging => ClaimAction::Acknowledge,
        };
        let admitted_relays = relays().await?;
        let policy = RelayPolicy::allowlist(admitted_relays.clone()).map_err(failure)?;
        ensure_current()?;
        let identity = DeviceIdentity::from_seed(self.profile.seed).map_err(failure)?;
        if self.profile.issuer_state.is_none()
            && let Ok(view) = self.view()
        {
            CLAIM_VIEW.with(|current| *current.borrow_mut() = Some((self.remember, view)));
        }
        let exchange = claim(
            &pending.invitation,
            &identity,
            policy,
            pending.request_id,
            action,
        );
        // Prepare can reserve an invitation but cannot confirm a link. A
        // cancel must not sit behind both network timeouts. Do not interrupt
        // a confirmation, an acknowledgement, or an encrypted journal save.
        let receipt = if pending.phase == Phase::Preparing {
            let (handle, registration) = futures_util::future::AbortHandle::new_pair();
            INTERRUPTIBLE.with(|slot| slot.replace(Some(handle)));
            let result = futures_util::future::Abortable::new(exchange, registration).await;
            INTERRUPTIBLE.with(|slot| slot.take());
            let Ok(receipt) = result else { return Ok(()) };
            receipt
        } else {
            exchange.await
        };
        CLAIM_VIEW.with(|view| view.borrow_mut().take());
        let (state, peer) = receipt.map_err(failure)?;
        if peer != pending.peer() {
            return Err("The claimed device identity changed.".into());
        }
        let mut next = self.profile.clone();
        match (pending.phase, state) {
            (Phase::Preparing, ClaimState::Prepared) => {
                next.pending
                    .as_mut()
                    .ok_or("The saved claim changed.")?
                    .phase = Phase::Confirming
            }
            (Phase::Confirming, ClaimState::Pending) => {
                crate::mesh::library_links::bind(
                    &self.profile,
                    pending.request_id,
                    peer,
                    Some(crate::device_link_journal::PeerRoute {
                        peer,
                        relay_urls: pending
                            .invitation
                            .relay_urls
                            .iter()
                            .filter(|relay| admitted_relays.contains(relay))
                            .cloned()
                            .collect(),
                        direct_addresses: pending.invitation.direct_addresses.clone(),
                    }),
                )
                .await?;
                return Ok(());
            }
            (Phase::Acknowledging, ClaimState::Pending) => return Ok(()),
            (Phase::Confirming, ClaimState::Confirmed) => {
                next.remember(peer)?;
                let relay_hints = pending
                    .invitation
                    .relay_urls
                    .iter()
                    .filter(|relay| admitted_relays.contains(relay))
                    .cloned()
                    .collect();
                next.remember_route(
                    peer,
                    relay_hints,
                    pending.invitation.direct_addresses.clone(),
                )?;
                next.pending
                    .as_mut()
                    .ok_or("The saved claim changed.")?
                    .phase = Phase::Acknowledging;
            }
            (Phase::Acknowledging, ClaimState::Confirmed) => next.pending = None,
            _ => return Err("The device returned an invalid claim receipt.".into()),
        }
        // A confirmed peer and acknowledgement phase are committed together.
        self.commit(next).await?;
        if pending.phase == Phase::Confirming && state == ClaimState::Confirmed {
            crate::mesh::library_links::bind(&self.profile, pending.request_id, peer, None).await?;
        }
        Ok(())
    }
    async fn execute(&mut self, command: Command, screen: Option<&ConnectScreen>) -> Result<Value> {
        match command {
            Command::JoinBrowser { id, request } => {
                use mesh_connect::{browser::PqcEndpoint, membership::consent::{BrowserJoin, SERVICE}};
                if !self.browser_ready() {
                    return Err("Open a remembered browser, resume Connect and finish pairing first.".into());
                }
                let route = self.profile.peer_routes.iter()
                    .find(|route| crate::device_link_journal::hex(&route.peer.endpoint_id) == id
                        && self.profile.peers.contains(&route.peer))
                    .ok_or("Pair this browser with the approving device first.")?;
                // Recheck both saved pins even if the endpoint survived re-pairing.
                if request != crate::connect::browser_request_key(&route.peer) {
                    return Err("The linked device changed. Choose it again in Connect.".into());
                }
                let check_screen = || {
                    ensure_current()?;
                    if !remembered_browser() || screen.is_some_and(|s| s.closed.get()) {
                        return Err("Reopen Connect in the same remembered browser.".to_owned());
                    }
                    Ok(())
                };
                check_screen()?;
                let address = route.address(SERVICE).map_err(failure)?;
                let policy = RelayPolicy::allowlist(relays().await?).map_err(failure)?;
                policy.permits(&address).map_err(|_| "The linked computer needs an approved relay route.")?;
                let installation = crate::mesh::membership_installation().await?;
                let identity = DeviceIdentity::from_seed(self.profile.seed).map_err(failure)?;
                check_screen()?;
                let endpoint = PqcEndpoint::device_client_with_policy(&identity, policy)
                    .await.map_err(failure)?;
                let unconfirmed = |_| "Browser approval unconfirmed. Choose Review browser on the same computer and request approval again.".to_owned();
                let exchange = async {
                    check_screen()?;
                    let mut channel = endpoint.connect_server(&address).await.map_err(unconfirmed)?;
                    check_screen()?;
                    let mut next = self.profile.clone();
                    let join = BrowserJoin::prepare(&mut next, &installation, &mut channel)
                        .await.map_err(unconfirmed)?;
                    check_screen()?;
                    self.commit(next.clone()).await?;
                    check_screen()?;
                    // Once sent, a native decision can be durable. Finish saving
                    // its bound receipt even if the user has left this screen.
                    join.finish(&mut next, &mut channel).await.map_err(unconfirmed)?;
                    ensure_current()?;
                    if !remembered_browser() {
                        return Err("This browser profile changed. Reopen the remembered browser.".into());
                    }
                    self.commit(next).await
                };
                let result = n0_future::time::timeout(Duration::from_secs(120), exchange).await;
                endpoint.close().await;
                result.map_err(|_| "Approval timed out. Resume from the same linked device.")??;
                crate::mesh::library_links::wake();
            }
            Command::RequestMembership { server, account, head } => {
                if !self.remember || !remembered_browser() {
                    return Err("Choose Remember this browser before requesting approval.".into());
                }
                let installation = crate::mesh::membership_installation().await?;
                ensure_current()?;
                let mut next = self.profile.clone();
                let request = next.request_library_membership(server, account, head, &installation)
                    .map_err(failure)?;
                self.commit(next).await?;
                return Ok(json!({"membershipRequest": request}));
            }
            Command::Status => {
                self.reconcile().await?;
            }
            Command::Issue {
                lifetime_seconds,
                device_only,
            } => {
                let lifetime = mesh_connect::device_invite_seconds(lifetime_seconds.as_ref())
                    .map_err(
                        |_| "Choose a connection code duration between 30 seconds and 24 hours.",
                    )?;
                self.issue(lifetime, device_only, screen, None).await?;
            }
            Command::IssueViewer {
                lifetime_seconds,
                route,
                collection,
                selection,
            } => {
                let lifetime = mesh_connect::device_invite_seconds(lifetime_seconds.as_ref())
                    .map_err(
                        |_| "Choose a connection code duration between 30 seconds and 24 hours.",
                    )?;
                self.issue(lifetime, true, screen, Some((route, collection, selection)))
                    .await?;
            }
            Command::Retire => self.retire().await?,
            Command::Claim { code, device_only } => self.begin(code, device_only).await?,
            Command::Resume => self.advance().await?,
            Command::CancelPending => {
                // Recheck under the journal lock. An old tap must not erase
                // a receipt that advanced while the screen was updating.
                let mut next = self.profile.clone();
                if next.manual_lookup.take().is_none() {
                    if !next
                        .pending
                        .as_ref()
                        .is_some_and(|p| p.phase == Phase::Preparing)
                    {
                        return Err("The request changed. Check the connection again.".into());
                    }
                    next.pending = None;
                }
                self.commit(next).await?;
                RETRYING.with(|flag| flag.set(false));
            }
            Command::ClearExpired if self.profile.manual_lookup.is_some() => {
                // No prepare or confirmation was sent. Later phases retain the
                // normal receipt/expiry checks, including during a cancel race.
                let mut next = self.profile.clone();
                next.manual_lookup = None;
                self.commit(next).await?;
            }
            Command::ClearExpired => {
                let pending = self
                    .profile
                    .pending
                    .as_ref()
                    .ok_or("No saved claim exists.")?;
                if mesh_connect::device_link::validate_claim_window(
                    &pending.invitation,
                    match pending.phase {
                        Phase::Preparing => ClaimAction::Prepare,
                        Phase::Confirming => ClaimAction::Confirm,
                        Phase::Acknowledging => ClaimAction::Acknowledge,
                    },
                    now_ms().map_err(failure)?,
                )
                .is_ok()
                {
                    return Err(
                        "The claim outcome is uncertain. Resume it or wait for its real expiry."
                            .into(),
                    );
                }
                let mut next = self.profile.clone();
                next.pending = None;
                self.commit(next).await?;
            }
            Command::PeerPreview { code } => return self.resources.preview(&self.profile, &code),
            Command::PeerOpen { code } => {
                return self
                    .resources
                    .open(&self.profile, relays().await?, &code)
                    .await;
            }
            Command::PeerRevoke { id } => self.resources.revoke(&id).await?,
            Command::Protocols { command } => {
                if self.protocols_suspended {
                    return Err("Resume the application before changing network resources.".into());
                }
                let relay_urls = relays().await?;
                ensure_current()?;
                if let Some(next) = self
                    .protocols
                    .execute(command, &self.profile, relay_urls)
                    .await?
                {
                    self.commit(next).await?;
                }
            }
            Command::ProtocolsSuspend => {
                // Actual application backgrounding retires workers while the
                // protected owner and the user's saved pause choice survive.
                self.revoke_remote();
                self.protocols_suspended = true;
                crate::mesh::library_links::update_profile(
                    self.profile.clone(),
                    self.remember,
                    true,
                );
                self.protocols.shutdown().await;
            }
            Command::ProtocolsResume => {
                self.protocols_suspended = false;
                self.publish_remote();
                crate::mesh::library_links::update_profile(
                    self.profile.clone(),
                    self.remember,
                    false,
                );
            }
            Command::AutomaticSharing { ref route, enabled } => {
                if self.profile.pending.is_some()
                    || self.profile.manual_lookup.is_some()
                    || self.profile.issue.is_some()
                    || self.host.is_some()
                    || self.profile.mesh_paused
                {
                    return Err(
                        "Finish the active device operation before changing automatic sharing."
                            .into(),
                    );
                }
                crate::mesh::library_links::automatic_sharing(&self.profile, route, enabled)
                    .await?;
            }
            Command::LibraryAccess { ref id, .. }
            | Command::StopSharing { ref id }
            | Command::Forget { ref id } => {
                if self.profile.pending.is_some()
                    || self.profile.manual_lookup.is_some()
                    || self.profile.issue.is_some()
                    || self.host.is_some()
                {
                    return Err("Finish the active device operation before removing a link.".into());
                }
                if id.len() != 64 {
                    return Err("Invalid linked device.".into());
                }
                let mut next = self.profile.clone();
                let peer = next
                    .peers
                    .iter()
                    .find(|peer| crate::device_link_journal::hex(&peer.endpoint_id) == *id)
                    .copied()
                    .ok_or("The linked device was not found.")?;
                if let Command::LibraryAccess {
                    ref route,
                    grant,
                    collection,
                    ref selection,
                    ..
                } = command
                {
                    if grant != collection.is_some() || grant != selection.is_some() {
                        return Err(
                            "Choose one library and review its access before sharing.".into()
                        );
                    }
                    crate::mesh::library_links::change_access(&next, peer, route, collection.zip(selection.as_deref()))
                        .await?;
                } else {
                    crate::mesh::library_links::stop_sharing(peer).await?;
                }
                if matches!(command, Command::Forget { .. }) {
                    self.revoke_remote();
                    next.forget(peer.endpoint_id);
                    self.protocols.forget(peer.endpoint_id).await?;
                    self.resources.forget(id).await?;
                    self.commit(next).await?;
                }
            }
        }
        // Connect needs the device journal and library handoff only. Do not
        // gate its QR or status on unrelated gossip/blob polling and a second
        // no-store policy fetch. The general protocol owner still polls below.
        if screen.is_none() && !self.protocols_suspended {
            match relays().await {
                Ok(relay_urls) => self.protocols.poll(&self.profile, relay_urls).await,
                Err(error) => self.protocols.unavailable(error),
            }
        }
        ensure_current()?;
        self.view()
    }
}
#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
enum Command {
    Status,
    JoinBrowser {
        id: String,
        request: String,
    },
    RequestMembership {
        server: String,
        account: [u8; 32],
        head: [u8; 32],
    },
    Issue {
        #[serde(default, rename = "deviceOnly")]
        device_only: bool,
        #[serde(rename = "lifetimeSeconds")]
        lifetime_seconds: Option<Value>,
    },
    IssueViewer {
        #[serde(rename = "lifetimeSeconds")]
        lifetime_seconds: Option<Value>,
        route: String,
        collection: crate::library_handoff::Collection,
        selection: String,
    },
    Retire,
    Claim {
        #[serde(default, rename = "deviceOnly")]
        device_only: bool,
        code: String,
    },
    Resume,
    CancelPending,
    ClearExpired,
    AutomaticSharing {
        route: String,
        enabled: bool,
    },
    LibraryAccess {
        id: String,
        route: String,
        grant: bool,
        collection: Option<crate::library_handoff::Collection>,
        selection: Option<String>,
    },
    StopSharing {
        id: String,
    },
    Forget {
        id: String,
    },
    PeerPreview {
        code: String,
    },
    PeerOpen {
        code: String,
    },
    PeerRevoke {
        id: String,
    },
    Protocols {
        command: crate::mesh_protocols::Command,
    },
    ProtocolsSuspend,
    ProtocolsResume,
}
// Wake sleeping work only. Never cancel an exchange or journal write.
pub fn wake() {
    if let Some(handle) = WAIT.with(|slot| slot.take()) {
        handle.abort();
    }
    crate::mesh::library_links::wake();
}
/// An explicit check wakes the single journal owner. An in-flight exchange
/// keeps its receipt and operation ID. If it fails, skip the next backoff.
pub fn check_connection() {
    CHECK_AGAIN.with(|flag| flag.set(true));
    wake();
    start_pump();
}

pub fn completed_checks() -> u32 {
    CHECKS.with(Cell::get)
}

fn start_pump() {
    if PUMP_RUNNING.with(|value| value.replace(true)) {
        return;
    }
    wasm_bindgen_futures::spawn_local(async {
        let mut failures = 0u32;
        while ensure_current().is_ok() {
            let mut delay = 250;
            if !BUSY.with(Cell::get) && !CLEARING_REQUEST.with(Cell::get) {
                if let Ok(_operation) = Operation::enter() {
                    if let Some(mut owner) = OWNER.with(|value| value.borrow_mut().take()) {
                        CHECK_AGAIN.with(|flag| flag.set(false));
                        let checking = owner.profile.manual_lookup.is_some()
                            || owner.profile.pending.is_some();
                        let mut failed = owner.listen().await.is_err();
                        failed |= owner.reconcile().await.is_err();
                        if owner.profile.manual_lookup.is_some() {
                            failed |= owner.resolve_saved_code().await.is_err();
                        }
                        if owner.profile.pending.is_some() {
                            failed |= owner.advance().await.is_err();
                        }
                        if checking {
                            CHECKS.with(|n| n.set(n.get().wrapping_add(1)));
                        }
                        // Successful receipts advance promptly. A sleeping peer should
                        // not trigger four new connection attempts every second.
                        failures = if failed { (failures + 1).min(5) } else { 0 };
                        RETRYING.with(|v| v.set(failed));
                        delay = if CHECK_AGAIN.with(Cell::get) {
                            0
                        } else if failed {
                            500u64 << failures
                        } else if owner.profile.pending.is_some() {
                            100
                        } else if owner.profile.issue.is_some() {
                            250
                        } else {
                            1200
                        };
                        if owner.profile.pending.is_none()
                            && owner.profile.issue.is_none()
                            && owner.profile.manual_lookup.is_none()
                        {
                            if let Ok(Some(code)) =
                                crate::mesh::library_links::pending_lookup_claim(&owner.profile)
                                    .await
                            {
                                let _ = owner.begin(code, true).await;
                            }
                        }
                        OWNER.with(|value| *value.borrow_mut() = Some(owner));
                    }
                }
            }
            let (handle, registration) = futures_util::future::AbortHandle::new_pair();
            WAIT.with(|slot| slot.replace(Some(handle)));
            let delay = n0_future::time::sleep(Duration::from_millis(delay));
            let _ = futures_util::future::Abortable::new(delay, registration).await;
            WAIT.with(|slot| slot.take());
        }
        PUMP_RUNNING.with(|value| value.set(false));
    });
}

// This is a local ceiling on what the browser can request. The receiver
// still checks the live grant and any required independent native approval.
pub(crate) fn restricted_browser() -> bool {
    let global = js_sys::global();
    match js_sys::Reflect::get(&global, &"bluefinConnectStorage".into()) {
        // Non-static hosts supply their own installation bridge.
        Ok(value) if value.is_undefined() => false,
        Ok(value) => !js_sys::Reflect::get(&value, &"passkeyProfile".into())
            .is_ok_and(|flag| flag.as_bool() == Some(true)),
        Err(_) => true,
    }
}

// A missing or malformed profile is restricted for permission checks, but
// cannot opt the user into persistent browser membership.
fn remembered_browser() -> bool {
    let Ok(profile) = js_sys::Reflect::get(&js_sys::global(), &"bluefinConnectStorage".into()) else {
        return false;
    };
    let flag = |name: &str| js_sys::Reflect::get(&profile, &name.into()).ok();
    flag("restricted").is_some_and(|v| v.as_bool() == Some(true))
        && flag("deviceKey").is_some_and(|v| v.is_object())
        && flag("libraryKey").is_some_and(|v| v.is_object())
        && flag("temporary").is_some_and(|v| v.is_undefined() || v.as_bool() == Some(false))
        && flag("passkeyProfile").is_some_and(|v| v.is_undefined() || v.as_bool() == Some(false))
}

// The listener can be dropped on navigation or timeout. Keep a started
// journal write alive until the owner is restored, even after cancellation.
#[cfg(feature = "bundled-connect-policy")]
pub(crate) async fn commit_numeric_match(
    invitation_id: [u8; 32],
    step: mesh_connect::device_link::MatchStep,
) -> bool {
    let (done, result) = tokio::sync::oneshot::channel();
    wasm_bindgen_futures::spawn_local(async move {
        for _ in 0..100 {
            if done.is_closed() || ensure_current().is_err() {
                return;
            }
            if !BUSY.with(Cell::get) {
                break;
            }
            n0_future::time::sleep(Duration::from_millis(25)).await;
        }
        let Ok(_operation) = Operation::enter() else { return };
        let Some(mut owner) = OWNER.with(|slot| slot.borrow_mut().take()) else { return };
        let mut next = owner.profile.clone();
        let permitted = !next.mesh_paused
            && !owner.protocols_suspended
            && owner.host.as_ref().is_none_or(|host| {
                host.snapshot().is_ok_and(|s| next.issuer_state.as_ref() == Some(&s))
            })
            && now_ms().is_ok_and(|now| next.record_numeric_match(invitation_id, step, now))
            && owner.commit(next).await.is_ok()
            && ensure_current().is_ok()
            && owner.host.as_ref().is_none_or(|host| {
                host.snapshot().is_ok_and(|s| owner.profile.issuer_state.as_ref() == Some(&s))
            });
        OWNER.with(|slot| *slot.borrow_mut() = Some(owner));
        let _ = done.send(permitted);
    });
    result.await.unwrap_or(false)
}

pub async fn dispatch(input: &str, remember: bool) -> Result<Value> {
    dispatch_for_screen(input, remember, None).await
}
pub(crate) async fn dispatch_for_screen(
    input: &str,
    remember: bool,
    screen: Option<&Rc<ConnectScreen>>,
) -> Result<Value> {
    if input.len() > 65536 {
        return Err("Device request size limit.".into());
    }
    let command: Command = serde_json::from_str(input).map_err(|_| "Invalid device operation.")?;
    if restricted_browser()
        && matches!(
            command,
            Command::IssueViewer { .. }
                | Command::Issue {
                    device_only: false,
                    ..
                }
                | Command::Claim {
                    device_only: false,
                    ..
                }
                | Command::AutomaticSharing { enabled: true, .. }
                | Command::LibraryAccess { grant: true, .. }
        )
    {
        return Err("Use a trusted device to grant access.".into());
    }
    // The receipt pump holds the same owner across transport awaits.
    // A passive status refresh must not replace a valid pending claim with
    // a transient busy error or stop future reconciliation. No retries of
    // mutations; they retain the existing single-owner guard.
    let _clearing = if matches!(command, Command::CancelPending | Command::ClearExpired) {
        if CLEARING_REQUEST.with(|flag| flag.replace(true)) {
            return Err("This request is already being cleared.".into());
        }
        let guard = ClearingRequest;
        CHECK_AGAIN.with(|flag| flag.set(false));
        // Only a lookup or an unconfirmed Prepare can publish this handle.
        // Expiry cleanup alone must never stop a live Prepare.
        for _ in 0..100 {
            if !BUSY.with(Cell::get) {
                break;
            }
            let permitted = CLAIM_VIEW.with(|current| {
                current.borrow().as_ref().is_some_and(|(stored, view)| {
                    *stored == remember
                        && (matches!(command, Command::CancelPending)
                            || view["pending"]["resolving"] == true)
                })
            });
            if permitted && let Some(handle) = INTERRUPTIBLE.with(|slot| slot.take()) {
                handle.abort();
            }
            n0_future::time::sleep(Duration::from_millis(25)).await;
        }
        Some(guard)
    } else {
        None
    };
    if matches!(command, Command::Status) {
        for _ in 0..400 {
            ensure_current()?;
            if !BUSY.with(Cell::get) {
                break;
            }
            if let Some(view) = CLAIM_VIEW.with(|current| {
                current
                    .borrow()
                    .as_ref()
                    .filter(|(stored, _)| *stored == remember)
                    .map(|(_, view)| view.clone())
            }) {
                return Ok(view);
            }
            n0_future::time::sleep(Duration::from_millis(50)).await;
        }
    }
    let _operation = Operation::enter()?;
    let existing = OWNER.with(|value| value.borrow_mut().take());
    let mut owner = match existing {
        Some(value) => value,
        None => Owner::open(remember).await?,
    };
    let result = if owner.remember != remember {
        Err("Keep the current device storage choice until this page closes.".into())
    } else {
        if let Some(screen) = screen {
            owner.screen = Rc::downgrade(screen);
        }
        owner.execute(command, screen.map(Rc::as_ref)).await
    };
    OWNER.with(|value| *value.borrow_mut() = Some(owner));
    result
}
/// Restore only a previously committed remembered peer identity. Opening the
/// application never creates a new persistent identity by itself.
#[cfg(not(feature = "tv-web-host"))]
pub async fn restore_remembered() -> Result<Option<Value>> {
    if !matches!(has_remembered_vault().await, Ok(value) if value.as_bool() == Some(true)) {
        return Ok(None);
    }
    dispatch(r#"{"operation":"status"}"#, true).await.map(Some)
}
pub async fn share_file(peer: String, file: JsValue, remember: bool) -> Result<Value> {
    if peer.len() != 64 || !peer.bytes().all(|value| value.is_ascii_hexdigit()) {
        return Err("Choose an already linked recipient.".into());
    }
    let _operation = Operation::enter()?;
    let existing = OWNER.with(|value| value.borrow_mut().take());
    let mut owner = match existing {
        Some(owner) => owner,
        None => Owner::open(remember).await?,
    };
    let result = async {
        if owner.remember != remember {
            return Err("Keep the current device storage choice until this page closes.".into());
        }
        owner
            .resources
            .share(&owner.profile, relays().await?, &peer, file)
            .await?;
        owner.view()
    }
    .await;
    OWNER.with(|value| *value.borrow_mut() = Some(owner));
    result
}
/// Cleanup waits for an in-flight preparation to acknowledge cancellation. It
/// never opens a vault or changes the currently selected peer/stream owner.
pub async fn close_media(handle: &str) -> Result<()> {
    if handle.len() != 80 || !handle.starts_with("bluefin-peer-v1:") {
        return Err("Invalid shared song handle.".into());
    }
    crate::web_peer_audio::cancel_pending();
    if let Some(handle) = INTERRUPTIBLE.with(|slot| slot.take()) {
        handle.abort();
    }
    while BUSY.with(|value| value.replace(true)) {
        n0_future::time::sleep(Duration::from_millis(25)).await;
    }
    let _operation = Operation;
    let existing = OWNER.with(|value| value.borrow_mut().take());
    if let Some(mut owner) = existing {
        let result = owner.resources.close(handle).await;
        OWNER.with(|value| *value.borrow_mut() = Some(owner));
        result
    } else {
        Ok(())
    }
}
pub fn preview(code: &str) -> Result<ConnectInvite> {
    let invite = ConnectInvite::parse_at(code, now_ms().map_err(failure)?).map_err(failure)?;
    invite.require_service(SERVICE).map_err(
        |_| "This code is for a library account. Use Connect a library account instead.",
    )?;
    if invite.account_hint.is_some() || invite.authority_id != invite.endpoint_id {
        return Err("Invalid standalone device invitation.".into());
    }
    Ok(invite)
}
pub fn image(bytes: &[u8]) -> Result<String> {
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Choose a QR image smaller than 8 MiB.".into());
    }
    let invite =
        mesh_connect::decode_qr_image_at(bytes, now_ms().map_err(failure)?).map_err(failure)?;
    preview(&invite.to_code().map_err(failure)?)?
        .to_code()
        .map_err(failure)
}
pub async fn page_exit() {
    crate::mesh::library_links::stop();
    RETIRED.with(|value| value.set(true));
    crate::web_peer_audio::cancel_pending();
    if let Some(handle) = INTERRUPTIBLE.with(|slot| slot.take()) {
        handle.abort();
    }
    // Keep the exclusive storage/endpoint lease until every in-flight phase
    // has returned and closed its transport. No timed takeover of a live key.
    while BUSY.with(Cell::get) {
        n0_future::time::sleep(Duration::from_millis(25)).await;
    }
    if let Some(mut owner) = OWNER.with(|value| value.borrow_mut().take()) {
        owner.revoke_remote();
        if let Some(screen) = owner.screen.upgrade() {
            screen.close();
        }
        let _ = owner.persist_issuer().await;
        owner.resources.retire().await;
        owner.protocols.shutdown().await;
        if let Some(host) = owner.host.take() {
            host.retire().await;
        }
    }
    release_vault();
}
