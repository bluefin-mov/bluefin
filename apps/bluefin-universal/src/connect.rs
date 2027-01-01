//! Typed UI boundary over the same device journal, pairing and approval
//! transports used by Bluefin's existing desktop and web clients.
use crate::protocol::{Result, Session};
use mesh_connect::{
    ConnectInvite, QrAppearance, QrRenderer, QrTheme, library_link::normalize_short_code,
};
#[cfg(target_arch = "wasm32")]
use serde_json::Value;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

#[cfg(target_arch = "wasm32")]
pub use crate::web_device_links::remote::HostWindow;
#[cfg(any(target_arch = "wasm32", test))]
pub use crate::library_handoff::Collection;

#[cfg(any(target_arch = "wasm32", test))]
pub struct ShareChoices {
    pub folders: Vec<(Collection, String)>,
    pub allow_friend: bool,
    pub selection: String,
}
// The UI row follows both saved peer pins. A replacement certificate must
// retire any picker still displayed for the previous link.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn access_key(peer: &mesh_connect::device_link::Peer, route: &str, grant: bool) -> String {
    let digest = Sha256::new()
        .chain_update(b"bluefin/access/v2\0")
        .chain_update(peer.endpoint_id)
        .chain_update(peer.certificate_sha256)
        .chain_update([u8::from(grant)])
        .chain_update(route.as_bytes())
        .finalize();
    crate::device_link_journal::hex(&digest)
}

#[cfg(any(target_arch = "wasm32", test))]
impl ShareChoices {
    // This value detects a stale review. The server still independently
    // authorizes the sponsor, collection and role at the point of use.
    pub fn grant_selection(&self, key: &str, choice: Collection) -> Option<String> {
        if choice.folder_id.is_nil() || (choice.friend_access && !self.allow_friend) {
            return None;
        }
        let mut selected = self.folders.iter().filter(|(c, _)| c.folder_id == choice.folder_id);
        let (_, label) = selected.next()?;
        if selected.next().is_some() {
            return None;
        }
        let digest = Sha256::new()
            .chain_update(b"bluefin/grant-selection/v1\0")
            .chain_update(key.as_bytes())
            .chain_update(self.selection.as_bytes())
            .chain_update(choice.folder_id.as_bytes())
            .chain_update([u8::from(choice.friend_access)])
            .chain_update(label.as_bytes())
            .finalize();
        Some(crate::device_link_journal::hex(&digest))
    }
}

#[test]
fn paired_grant_rechecks_both_pins_owner_collection_and_role() {
    let mut peer = mesh_connect::device_link::Peer {
        endpoint_id: [1; 32],
        certificate_sha256: [2; 32],
    };
    let read = Collection { folder_id: uuid::Uuid::from_u128(1), friend_access: false };
    let friend = Collection { friend_access: true, ..read };
    let mut menu = ShareChoices {
        folders: vec![(read, "Cinema".into())],
        allow_friend: true,
        selection: "first session".into(),
    };
    let key = access_key(&peer, "route", true);
    let reviewed = menu.grant_selection(&key, read).unwrap();
    let unchanged = |menu: &ShareChoices, row: &str, choice| {
        menu.grant_selection(row, choice).as_ref() == Some(&reviewed)
    };
    assert!(unchanged(&menu, &key, read));
    assert!(!unchanged(&menu, &key, friend));
    assert!(!unchanged(&menu, &access_key(&peer, "other", true), read));
    assert!(!unchanged(&menu, &access_key(&peer, "route", false), read));
    peer.certificate_sha256[31] ^= 1;
    assert!(!unchanged(&menu, &access_key(&peer, "route", true), read));
    menu.allow_friend = false;
    assert!(menu.grant_selection(&key, friend).is_none());
    assert!(unchanged(&menu, &key, read));
    menu.selection = "new session".into();
    assert!(!unchanged(&menu, &key, read));
    menu.selection = "first session".into();
    menu.folders[0].1 = "Different".into();
    assert!(!unchanged(&menu, &key, read));
    menu.folders.push((read, "Cinema".into()));
    assert!(menu.grant_selection(&key, read).is_none());
    menu.folders.clear();
    assert!(menu.grant_selection(&key, read).is_none());
}

#[cfg(target_arch = "wasm32")]
pub async fn share_choices(route: String) -> Result<ShareChoices> {
    crate::mesh::library_links::share_choices(&route).await
}
#[cfg(target_arch = "wasm32")]
pub use crate::web_device_links::remote::{IncomingScreen, RemoteTarget, ScreenRoute};
#[cfg(target_arch = "wasm32")]
pub use mesh_connect::browser::watch::{AppCommand, ScreenIntent};
#[cfg(target_arch = "wasm32")]
pub use crate::web_device_links::{ConnectScreen, check_connection, completed_checks, wake};

#[cfg(not(target_arch = "wasm32"))]
pub use mesh_connect::device_link::Peer as LinkedPeer;
#[cfg(not(target_arch = "wasm32"))]
pub use crate::desktop_device_links::BrowserReview;

#[derive(Default)]
pub struct Devices {
    #[cfg(not(target_arch = "wasm32"))]
    owner: Option<crate::desktop_device_links::Controller>,
}
pub fn invitation_seconds(seconds: u64) -> Option<u64> {
    mesh_connect::device_invite_seconds(Some(&seconds.into())).ok()
}
pub const DEFAULT_INVITE_SECONDS: u64 = mesh_connect::DEFAULT_CONNECT_WINDOW_SECONDS;
pub enum Action {
    #[cfg(not(target_arch = "wasm32"))]
    ReviewBrowser(LinkedPeer),
    #[cfg(not(target_arch = "wasm32"))]
    ApproveBrowser(LinkedPeer, [u8; 32]),
    #[cfg(not(target_arch = "wasm32"))]
    DesktopSharing([u8; 32], Option<mesh_connect::device_link::Peer>, bool),
    Status,
    Show(u64),
    Hide,
    Claim(String),
    Resume,
    ClearExpired,
    #[cfg(target_arch = "wasm32")]
    CancelPending,
    #[cfg(target_arch = "wasm32")]
    StopSharing(String),
    #[cfg(target_arch = "wasm32")]
    LibraryAccess(String, String, Option<(Collection, String)>),
    #[cfg(target_arch = "wasm32")]
    AutomaticSharing(String, bool),
    #[cfg(target_arch = "wasm32")]
    ShowDeviceOnly(u64),
    #[cfg(target_arch = "wasm32")]
    ShowViewer(u64, String, Collection, String),
    #[cfg(target_arch = "wasm32")]
    ClaimDeviceOnly(String),
    #[cfg(target_arch = "wasm32")]
    Forget(String),
    #[cfg(target_arch = "wasm32")]
    JoinBrowser { id: String, request: String },
}

// Comparison text only. Selection and consent still use the full pins.
#[cfg(any(target_arch = "wasm32", feature = "ui", test))]
pub(crate) fn browser_pairing_label(endpoint: &[u8; 32], certificate: &[u8; 32]) -> String {
    use crate::device_link_journal::hex;
    format!("Bluefin {} · {}", hex(&endpoint[..4]), hex(&certificate[..6]))
}

#[test]
fn browser_pairing_label_matches_the_review_display() {
    assert_eq!(
        browser_pairing_label(&[0xab; 32], &[0x05; 32]),
        "Bluefin abababab · 050505050505"
    );
}

// A short label can collide and the same endpoint can be paired again with
// a different certificate. Keep the row selection bound to both saved pins.
// This opaque UI value never authorizes membership.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn browser_request_key(peer: &mesh_connect::device_link::Peer) -> String {
    let digest = Sha256::new()
        .chain_update(b"bluefin/connect/browser-selection/v1\0")
        .chain_update(peer.endpoint_id)
        .chain_update(peer.certificate_sha256)
        .finalize();
    crate::device_link_journal::hex(&digest)
}

#[test]
fn browser_request_key_tracks_both_pins_even_with_matching_short_names() {
    let peer = mesh_connect::device_link::Peer {
        endpoint_id: [7; 32],
        certificate_sha256: [9; 32],
    };
    let mut other = peer;
    other.endpoint_id[31] ^= 1;
    let mut replaced = peer;
    replaced.certificate_sha256[31] ^= 1;
    let key = browser_request_key(&peer);
    assert_eq!(key, browser_request_key(&peer));
    assert_ne!(key, browser_request_key(&other));
    assert_ne!(key, browser_request_key(&replaced));
    assert_ne!(key, crate::device_link_journal::hex(&peer.endpoint_id));
}

#[cfg(target_arch = "wasm32")]
#[derive(serde::Serialize)]
pub struct Access {
    pub label: String,
    pub key: String,
    pub grant: bool,
    #[serde(skip)]
    pub route: String,
}

// Present only the existing short device label and library display names.
// The operation always addresses the exact saved endpoint, never a row number.
#[cfg(target_arch = "wasm32")]
#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    #[serde(skip)]
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser_request: Option<String>,
    pub label: String,
    pub outgoing: Vec<String>,
    pub incoming: Vec<String>,
    pub files: usize,
    pub groups: usize,
    pub can_stop: bool,
    pub access: Vec<Access>,
}

#[derive(Default)]
pub struct View {
    #[cfg(not(target_arch = "wasm32"))]
    pub linked_peers: Vec<LinkedPeer>,
    #[cfg(not(target_arch = "wasm32"))]
    pub browser_review: Option<(LinkedPeer, BrowserReview)>,
    #[cfg(not(target_arch = "wasm32"))]
    pub browser_receipt: Option<(LinkedPeer, [u8; 32])>,
    #[cfg(not(target_arch = "wasm32"))]
    pub share_scope: Option<[u8; 32]>,
    #[cfg(not(target_arch = "wasm32"))]
    pub unshared: Vec<(String, mesh_connect::device_link::Peer)>,
    #[cfg(not(target_arch = "wasm32"))]
    pub automatic_enabled: bool,
    pub pending: bool,
    pub expired: bool,
    pub busy: bool,
    pub peers: Vec<String>,
    #[cfg(target_arch = "wasm32")]
    pub devices: Vec<Device>,
    #[cfg(target_arch = "wasm32")]
    pub browser_label: Option<String>,
    #[cfg(target_arch = "wasm32")]
    pub numeric_available: bool,
    #[cfg(target_arch = "wasm32")]
    pub phase: String,
    #[cfg(target_arch = "wasm32")]
    pub resolving: bool,
    #[cfg(target_arch = "wasm32")]
    pub awaiting_receipt: bool,
    #[cfg(target_arch = "wasm32")]
    pub can_cancel: bool,
    #[cfg(target_arch = "wasm32")]
    pub enrolling: bool,
    #[cfg(target_arch = "wasm32")]
    pub recent: usize,
    #[cfg(target_arch = "wasm32")]
    pub known: usize,
    pub reachable: usize,
    pub invitation: Option<ConnectInvite>,
    pub issuing: bool,
    pub short: Option<String>,
    pub message: String,
    pub libraries: Vec<(String, String)>,
    #[cfg(target_arch = "wasm32")]
    pub automatic: Option<String>,
    #[cfg(target_arch = "wasm32")]
    pub shareable: Vec<String>,
    #[cfg(target_arch = "wasm32")]
    current: Option<String>,
}

#[cfg(target_arch = "wasm32")]
impl View {
    pub fn preferred_library(&self) -> Option<&str> {
        match self.libraries.as_slice() {
            [(id, _)] => Some(id),
            _ => self
                .current
                .as_deref()
                .filter(|id| self.libraries.iter().any(|(key, _)| key == id))
                .or_else(|| self.libraries.first().map(|(id, _)| id.as_str())),
        }
    }
}

#[cfg(target_arch = "wasm32")]
use mesh_connect::browser::device_link::normalize_manual_code;
#[cfg(not(target_arch = "wasm32"))]
use mesh_connect::native::device_link::normalize_manual_code;

pub fn device_code(input: &str) -> Result<String> {
    if let Ok(key) = normalize_manual_code(input) {
        return Ok(key);
    }
    if let Ok(short) = normalize_short_code(input) {
        return Ok(short);
    }
    let invite = ConnectInvite::parse(input)
        .map_err(|_| "Enter the pairing code or paste the complete invitation link.")?;
    invite
        .require_service(mesh_connect::device_link::SERVICE)
        .map_err(|_| "Use a bluefin Connect device invitation.")?;
    invite
        .to_code()
        .map_err(|_| "Invalid bluefin invitation.".into())
}

/// Both desktop presentations export the device invitation as an HTTPS
/// fragment. The browser receives the same capability as the local scanner.
#[cfg(not(target_arch = "wasm32"))]
pub fn private_device_link(invite: &ConnectInvite, now_ms: u64) -> Option<String> {
    if now_ms >= invite.expires_at_unix_ms
        || invite.account_hint.is_some()
        || invite.authority_id != invite.endpoint_id
    {
        return None;
    }
    invite
        .require_service(mesh_connect::device_link::SERVICE)
        .ok()?;
    mesh_connect::launch::WebLaunchBase::parse("https://bluefin.mov/")
        .ok()?
        .invitation_url(invite)
        .ok()
}

/// Compare the exact same capsule on two screens, including after QR import.
/// Six digits cannot be mistaken by the transport for a directory lookup.
pub fn comparison_code(invite: &ConnectInvite) -> Option<String> {
    let capsule = Zeroizing::new(invite.to_bytes().ok()?);
    let digest = Sha256::new()
        .chain_update(b"bluefin/device-link/compare/v1\0")
        .chain_update(&*capsule)
        .finalize();
    let value = u32::from_be_bytes(digest[..4].try_into().ok()?) % 1_000_000;
    Some(format!("{:03} {:03}", value / 1000, value % 1000))
}

pub fn compare_received(input: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    let invite = crate::web_device_links::preview(input).ok()?;
    #[cfg(not(target_arch = "wasm32"))]
    let invite = crate::desktop_device_links::preview(input).ok()?;
    comparison_code(&invite)
}

pub fn image(invite: &ConnectInvite, dark: bool) -> Result<Vec<u8>> {
    render_invitation(invite, dark, false)
}

pub fn render_invitation(invite: &ConnectInvite, dark: bool, expanded: bool) -> Result<Vec<u8>> {
    invitation_renderer(invite)?
        .png(&invitation_theme(dark, expanded))
        .map_err(|_| "The invitation image is unavailable.".into())
}

/// Square RGB8 texture for a local view. Never cache it past the invitation.
pub fn invitation_pixels(invite: &ConnectInvite, expanded: bool) -> Result<(u32, Vec<u8>)> {
    let mut theme = invitation_theme(false, expanded);
    theme.module_pixels = 4;
    let pixels = invitation_renderer(invite)?
        .rgb(&theme)
        .map_err(|_| "The invitation image is unavailable.")?;
    Ok((pixels.width(), pixels.into_raw()))
}

fn invitation_theme(dark: bool, expanded: bool) -> QrTheme {
    let appearance = if dark {
        QrAppearance::Dark
    } else {
        QrAppearance::Light
    };
    if expanded {
        QrTheme::scan(appearance)
    } else {
        let mut branded = QrTheme::for_appearance(appearance);
        branded.module_pixels = 4;
        branded.quiet_zone_modules = 4;
        branded
    }
}

fn invitation_renderer(invite: &ConnectInvite) -> Result<QrRenderer> {
    let unavailable = |_| "The invitation image is unavailable.".to_owned();
    #[cfg(target_arch = "wasm32")]
    if let Some(location) = web_sys::window().map(|w| w.location())
        && let (Ok(origin), Ok(path)) = (location.origin(), location.pathname())
        && let Ok(base) = mesh_connect::launch::WebLaunchBase::parse(&format!("{origin}{path}"))
    {
        let link = Zeroizing::new(base.invitation_url(invite).map_err(unavailable)?);
        return QrRenderer::new(&link).map_err(unavailable);
    }
    let code = Zeroizing::new(invite.to_code().map_err(unavailable)?.replace('-', ""));
    QrRenderer::new(&code).map_err(unavailable)
}

#[cfg(target_arch = "wasm32")]
pub fn read_device_qr(bytes: &[u8]) -> Result<String> {
    crate::web_device_links::image(bytes)
}

#[cfg(target_arch = "wasm32")]
fn library_list(value: &Value) -> Vec<(String, String)> {
    value["libraries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some((
                item["id"].as_str()?.to_owned(),
                item["label"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

impl Devices {
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn with_owner(owner: crate::desktop_device_links::Controller) -> Self {
        Self { owner: Some(owner) }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn dismiss_browser_review(&self) {
        if let Some(owner) = &self.owner {
            owner.dismiss_browser_review();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn update(&mut self, action: Action) -> Result<View> {
        use crate::desktop_device_links::{Command, Controller, label};
        if self.owner.is_none() {
            self.owner = Some(Controller::start()?);
        }
        let owner = self
            .owner
            .as_ref()
            .ok_or("Device storage is unavailable.")?;
        match action {
            Action::Status => (),
            Action::ReviewBrowser(peer) => {
                let state = owner.snapshot();
                if state.browser_review.is_some()
                    || state.pending.is_some()
                    || state.invitation.is_some()
                    || state.waiting_for_receipt
                    || !state.peers.contains(&peer)
                {
                    return Err("Check the linked device and finish pairing first.".into());
                }
                owner.send(Command::ReviewBrowser(peer))?;
            }
            Action::ApproveBrowser(peer, decision) => {
                if !owner.snapshot().browser_review.is_some_and(|(current, review)| {
                    current == peer && review.decision() == Some(decision)
                }) {
                    return Err("The browser request changed. Start a new review.".into());
                }
                owner.send(Command::DecideBrowser(Some(decision)))?;
            }
            Action::DesktopSharing(scope, target, enabled) => {
                owner.send(Command::Sharing(scope, target, enabled))?
            }
            Action::Show(lifetime_seconds) => owner.send(Command::Issue { lifetime_seconds })?,
            Action::Hide => owner.send(Command::Retire)?,
            Action::Claim(code) => owner.send(Command::Claim(device_code(&code)?))?,
            Action::Resume => owner.send(Command::Resume)?,
            Action::ClearExpired => owner.send(Command::ClearExpired)?,
        };
        let state = owner.snapshot();
        let links = crate::desktop_library_links::status();
        let share_scope = crate::mesh::library_authorizer()
            .map(|a| crate::desktop_library_links::scope_id(&a.scope()));
        Ok(View {
            share_scope,
            automatic_enabled: share_scope.is_some() && links.automatic_scope == share_scope,
            unshared: state
                .peers
                .iter()
                .filter(|p| share_scope.is_some_and(|s| !links.grants.contains(&(s, **p))))
                .map(|p| (label(p), *p))
                .collect(),
            pending: state.pending.is_some(),
            expired: state.pending.as_ref().is_some_and(|(_, deadline)| {
                crate::desktop_device_links::now_ms().is_ok_and(|now| now >= *deadline)
            }),
            busy: state.busy,
            peers: state.peers.iter().map(label).collect(),
            linked_peers: state.peers,
            browser_review: state.browser_review,
            browser_receipt: state.browser_receipt,
            issuing: state.invitation.is_some() || state.waiting_for_receipt,
            short: state
                .invitation
                .as_ref()
                .and_then(|invite| mesh_connect::native::device_link::manual_code(invite).ok())
                .or(state.short_code),
            invitation: state.invitation,
            message: if !state.error.is_empty() {
                state.error
            } else {
                links.message
            },
            reachable: links.reachable,
            libraries: links.libraries,
        })
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn update(action: Action) -> Result<View> {
        Self::browser(action, false).await
    }

    /// Called by the unlocked first-party client with profile-scoped keys.
    /// Embedded and temporary clients keep the existing ephemeral behavior.
    #[cfg(target_arch = "wasm32")]
    pub async fn browser(action: Action, remember: bool) -> Result<View> {
        Self::on_screen(action, remember, None).await
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn on_screen(
        action: Action,
        remember: bool,
        screen: Option<std::rc::Rc<ConnectScreen>>,
    ) -> Result<View> {
        use serde_json::json;
        if remember {
            crate::mesh::select_connection_storage(true).await?;
        }
        let command = match action {
            Action::Status => json!({"operation":"status"}),
            Action::JoinBrowser { id, request } => {
                json!({"operation":"joinBrowser","id":id,"request":request})
            }
            Action::Forget(id) => json!({"operation":"forget","id":id}),
            Action::AutomaticSharing(route, enabled) => {
                json!({"operation":"automaticSharing","route":route,"enabled":enabled})
            }
            Action::LibraryAccess(id, route, review) => {
                let (collection, selection) = review.unzip();
                json!({"operation":"libraryAccess","id":id,"route":route,"grant":collection.is_some(),
                    "collection":collection,"selection":selection})
            }
            Action::StopSharing(id) => json!({"operation":"stopSharing","id":id}),
            Action::ShowViewer(seconds, route, collection, selection) => {
                json!({"operation":"issueViewer","lifetimeSeconds":seconds,"route":route,"collection":collection,"selection":selection})
            }
            Action::ShowDeviceOnly(seconds) => {
                json!({"operation":"issue","lifetimeSeconds":seconds,"deviceOnly":true})
            }
            Action::ClaimDeviceOnly(code) => {
                json!({"operation":"claim","code":device_code(&code)?,"deviceOnly":true})
            }
            Action::Show(seconds) => json!({"operation":"issue","lifetimeSeconds":seconds,"deviceOnly":true}),
            Action::Hide => json!({"operation":"retire"}),
            Action::Claim(code) => json!({"operation":"claim","code":device_code(&code)?,"deviceOnly":true}),
            Action::Resume => json!({"operation":"resume"}),
            Action::ClearExpired => json!({"operation":"clearExpired"}),
            Action::CancelPending => json!({"operation":"cancelPending"}),
        };
        let state = crate::web_device_links::dispatch_for_screen(
            &command.to_string(),
            remember,
            screen.as_ref(),
        )
        .await?;
        let (links,devices) = crate::mesh::library_links::panel(&state).await
            .unwrap_or_else(|_| (json!({"progress":"Cannot read saved library access. Unlock this profile and retry."}), vec![]));
        let resolving = state["pending"]["resolving"] == true;
        let can_cancel = state["pending"]["phase"] == "preparing";
        let phase = if resolving && state["retrying"] == true {
            "Couldn’t reach the inviting device. Reopen Bluefin there or cancel the saved code and paste a fresh invitation link."
        } else if resolving {
            "Looking for the inviting device. Keep it reachable while Bluefin retries."
        } else if state["retrying"] == true && can_cancel {
            "No reply yet. Bluefin will retry automatically. Cancel this request to use a different invitation."
        } else if state["retrying"] == true && !state["pending"].is_null() {
            "Confirmation is underway. You can close Connect while Bluefin retries."
        } else {
            match state["pending"]["phase"].as_str() {
                Some("preparing") => {
                    "Request saved. Waiting for the inviting device to come online."
                }
                Some("confirming") => "Device found. Confirming the secure link…",
                Some("acknowledging") => "Saving the final confirmation on both devices…",
                _ => "",
            }
        };
        Ok(View {
            resolving,
            awaiting_receipt: state["pending"]["phase"] == "acknowledging",
            can_cancel,
            phase: phase.into(),
            enrolling: links["enrolling"] == true,
            browser_label: state["browserLabel"].as_str().map(String::from),
            numeric_available: state["invitation"]["numericAvailable"] == true,
            devices,
            pending: !state["pending"].is_null(),
            expired: state["pending"]["expiresAtUnixMs"]
                .as_u64()
                .is_some_and(|deadline| {
                    mesh_connect::browser::now_ms().is_ok_and(|now| now >= deadline)
                }),
            busy: false,
            peers: state["peers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["label"].as_str().map(String::from))
                .collect(),
            issuing: state["issuing"] == true,
            invitation: state["invitation"]["code"]
                .as_str()
                .and_then(|v| crate::web_device_links::preview(v).ok()),
            short: state["invitation"]["manualCode"]
                .as_str()
                .or_else(|| state["invitation"]["shortCode"].as_str())
                .map(String::from),
            message: links["progress"].as_str().unwrap_or_default().to_owned(),
            recent: links["recent"].as_u64().unwrap_or_default() as usize,
            known: links["known"].as_u64().unwrap_or_default() as usize,
            reachable: links["reachable"].as_u64().unwrap_or_default() as usize,
            shareable: links["libraries"].as_array().into_iter().flatten()
                .filter(|_| remember && !crate::web_device_links::restricted_browser())
                .filter(|row| row["canShare"] == true)
                .filter_map(|row| row["id"].as_str().map(str::to_owned)).collect(),
            automatic: links["automatic"].as_str().map(str::to_owned),
            libraries: library_list(&links),
            current: links["libraries"]
                .as_array()
                .and_then(|rows| rows.iter().find(|r| r["current"] == true))
                .and_then(|r| r["id"].as_str())
                .map(str::to_owned),
        })
    }
}

#[cfg(target_arch = "wasm32")]
pub async fn open_library_account(id: &str) -> Result<(Session, serde_json::Value)> {
    crate::mesh::library_links::open_account(id).await
}

pub async fn open_library(id: String) -> Result<Session> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::desktop_library_links::open_source_id(id).await
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::mesh::library_links::open_source(&id).await
    }
}

/// A locator is public. The match prompts apply only to the two live browser
/// screens. A confirmed result still goes through the durable device journal.
#[cfg(all(target_arch = "wasm32", feature = "bundled-connect-policy"))]
pub mod web_match {
    use super::*;
    use mesh_connect::browser::{RelayPolicy, device_link::web_match as transport};
    use std::future::Future;

    pub use transport::{normalize_locator, numeric_locator as pairing_locator};

    /// The label is derived locally from the validated invitation. It never
    /// replaces the single-use capability in a pasted Connect request.
    pub fn pasted_locator(input: &str) -> Option<String> {
        let invite = crate::web_device_links::preview(input).ok()?;
        pairing_locator(&invite).ok()
    }

    async fn policy() -> Result<RelayPolicy> {
        RelayPolicy::allowlist(crate::web_device_links::relays().await?)
            .map_err(|_| "Connection relays unavailable.".into())
    }
    pub async fn offer<F: Future<Output = bool>>(
        invite: ConnectInvite,
        confirm: impl Fn(String) -> F,
    ) -> Result<()> {
        let id = invite.invitation_id;
        transport::offer_numeric_guarded(invite, policy().await?, confirm, move |step| {
            crate::web_device_links::commit_numeric_match(id, step)
        })
        .await
        .map_err(|_| "Short code unavailable. Use the QR or invitation link.".into())
    }
    pub async fn find<F: Future<Output = bool>>(
        locator: &str,
        confirm: impl FnOnce(String) -> F,
    ) -> Result<String> {
        transport::find_matching(locator, policy().await?, confirm)
            .await
            .and_then(|invite| invite.to_code())
            .map_err(|_| {
                "No match confirmed. Keep both screens open and compare the numbers, or ask for a private invitation link."
                    .into()
            })
    }
}

/// Watch invitations have separate keys and cannot authorize device links.
#[cfg(target_arch = "wasm32")]
pub mod watch {
    pub use mesh_connect::browser::watch::{Channel, Meeting};
    pub async fn open(code: Option<&str>, media: &str) -> Result<Meeting, &'static str> {
        let relays = crate::web_device_links::relays()
            .await
            .map_err(|_| "Connect relays unavailable.")?;
        Meeting::open(relays, code, media)
            .await
            .map_err(|error| match error {
                mesh_connect::Error::InvalidCode => "Check the room code.",
                _ => "Couldn’t reach Bluefin Connect. Check your network and try again.",
            })
    }
}

mod controller;

/// A temporary game invitation grants no library or installation capability.
pub mod games {
    pub use super::controller::{Controller, Endpoint, Offer, Placement, Ports, SaveWriter, accepts_chunk};
    #[cfg(target_arch = "wasm32")]
    use mesh_connect::browser::watch as rooms;
    #[cfg(not(target_arch = "wasm32"))]
    use mesh_connect::native::rooms;

    pub type Meeting = rooms::Meeting<rooms::Game>;
    pub type Channel = rooms::Channel<rooms::Game>;

    // Packaged WebViews use private asset schemes with no policy GET. Only
    // game rooms use this entry point. No change to linked-device grants.
    pub async fn embedded_host() -> Result<Meeting, &'static str> {
        open_on(bundled_relays()?, None).await
    }

    fn bundled_relays() -> Result<Vec<String>, &'static str> {
        #[derive(serde::Deserialize)]
        struct Policy {
            version: u16,
            enabled: bool,
            relays: Vec<String>,
        }
        let policy: Policy = serde_json::from_str(include_str!("../mesh-policy.json"))
            .map_err(|_| "Invalid Connect policy.")?;
        if policy.version != 1
            || !policy.enabled
            || policy.relays.is_empty()
            || policy.relays.len() > 2
        {
            return Err("Game rooms disabled.");
        }
        Ok(policy.relays)
    }

    pub async fn open(code: Option<&str>) -> Result<Meeting, &'static str> {
        #[cfg(target_arch = "wasm32")]
        let relays = crate::web_device_links::relays()
            .await
            .map_err(|_| "Connect relays unavailable.")?;
        #[cfg(not(target_arch = "wasm32"))]
        let relays = bundled_relays()?;
        open_on(relays, code).await
    }

    async fn open_on(relays: Vec<String>, code: Option<&str>) -> Result<Meeting, &'static str> {
        Meeting::game(relays, code)
            .await
            .map_err(|_| "Couldn’t open the game room. Check your network.")
    }

    pub fn qr(url: &str) -> Option<Vec<u8>> {
        super::QrRenderer::new(url)
            .ok()?
            .png(&super::invitation_theme(false, true))
            .ok()
    }
}
