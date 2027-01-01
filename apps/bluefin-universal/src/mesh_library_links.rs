//! Page-owned, restartable library handoff. Presentation never owns a request.
//! Each receiver operation is committed before transport, then recovered from
//! the NAS directly before any attempt to wake its paired authorizing device.
use super::*;
use crate::device_link_journal::Profile;
use crate::library_handoff::Collection;
use mesh_connect::{
    browser::library_link::{LibraryLinkHost, exchange_in_network as peer_exchange},
    device_link::Peer,
    library_link::{LibraryRoute, Registration, RegistrationNotice},
    protocol::DeviceAccessStatus,
};
use sha2::{Digest, Sha256};

#[cfg_attr(
    feature = "tv-web-host",
    wasm_bindgen(module = "/tv-account-platform.js")
)]
#[cfg_attr(
    not(feature = "tv-web-host"),
    wasm_bindgen(module = "/mesh-platform.js")
)]
extern "C" {
    #[wasm_bindgen(catch,js_name=loadMeshLibraryLinks)]
    async fn load_links() -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_name=saveMeshLibraryLinks)]
    async fn save_links(
        revision: f64,
        value: Option<String>,
    ) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name=notifyLibraryLinked)]
    fn notify_linked();
    #[wasm_bindgen(js_name=notifyLibraryProgress)]
    fn notify_progress(message: &str);
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receiver {
    peer: Peer,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    introduced_by: Option<Peer>,
    route: LibraryRoute,
    request_id: [u8; 32],
    recipient_fingerprint: String,
    registration_id: Option<[u8; 32]>,
    short_code: Option<String>,
    state: DeviceAccessStatus,
    session: Option<Descriptor>,
    adopted: bool,
    #[serde(default)]
    revoke_request_id: Option<[u8; 32]>,
    #[serde(default)]
    removing: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Approval {
    notice: RegistrationNotice,
    request_id: [u8; 32],
    issuer_session_id: String,
    approved: bool,
    #[serde(default)]
    handoff_operation: Option<String>,
    #[serde(default)]
    withdrawn: bool,
    #[serde(default)]
    superseded: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Authority {
    route: LibraryRoute,
    descriptor: Descriptor,
    seed: [u8; 32],
}
impl Drop for Authority {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.seed);
    }
}
fn authority(route: LibraryRoute, descriptor: Descriptor, seed: [u8; 32]) -> Result<Authority> {
    if route.user_id != descriptor.user_id
        || route.server_address.identity() != descriptor.server.identity()
        || seed == [0; 32]
    {
        return Err(failure());
    }
    Ok(Authority {
        route,
        descriptor,
        seed,
    })
}
/// A bounded original-session control lane. No caller-supplied path, handle,
/// credential or generic API request is exposed outside this protected module.
async fn original_control(owner: &Authority, operation: &str, body: Value) -> Result<Value> {
    validate_descriptor(&owner.descriptor)?;
    let (method, path) = match operation {
        "libraries" => ("GET", "/Bluefin/Accounts/Mesh/DeviceAccess/Libraries".to_owned()),
        "approve" => (
            "POST",
            "/Bluefin/Accounts/Mesh/DeviceAccess/Approve".to_owned(),
        ),
        "withdraw" => (
            "POST",
            "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw".to_owned(),
        ),
        "verify" => ("GET", format!("/Users/{}/Views", owner.descriptor.user_id)),
        _ => return Err(failure()),
    };
    let bytes = if method == "GET" {
        vec![]
    } else {
        serde_json::to_vec(&body).map_err(|_| failure())?
    };
    if bytes.len() > 8192 {
        return Err(failure());
    }
    let saved = Saved {
        version: 1,
        seed: owner.seed,
        state: Phase::Connected {
            descriptor: owner.descriptor.clone(),
            logout_id: None,
        },
        approval_return: None,
    };
    let endpoint = cleanup_endpoint(&saved, &owner.descriptor.server).await?;
    let result = async {
        let mut connection = endpoint
            .connect_server(&owner.descriptor.server)
            .await
            .map_err(|_| failure())?;
        let result = n0_future::time::timeout(Duration::from_secs(45), async {
            connection
                .send(
                    &json!({"version":1,"body":{"type":"control","session_id":owner.descriptor.id,
                "binding":connection.binding(),"request":{"method":method,"path":path,
                "headers":[["content-type","application/json"]],"body":bytes}}}),
                )
                .await
                .map_err(|_| failure())?;
            let head: Value = connection.receive().await.map_err(|_| failure())?;
            let head = crate::mesh_response::decode(&head).map_err(|_| failure())?;
            if head.status != 428 && !(200..300).contains(&head.status) {
                if operation == "libraries" {
                    return Err(match head.status {
                        404 | 405 => "Update the library server to choose what to share.",
                        _ => "Open Connect with the library owner’s account or a friend grant to share this library.",
                    }.into());
                }
                if matches!(operation, "approve" | "withdraw") && matches!(head.status, 400 | 401 | 403 | 404 | 409) {
                    return Err("The library declined this change. Check owner access and the selected library, then stop sharing and try again.".into());
                }
                return Err(format!(
                    "The original library returned HTTP {}.",
                    head.status
                ));
            }
            let mut bytes = Vec::new();
            loop {
                let frame: Envelope<ResponsePart> =
                    connection.receive().await.map_err(|_| failure())?;
                let Some(chunk) = frame.into_chunk().map_err(|_| failure())? else {
                    break;
                };
                if head.status == 428 && bytes.len() + chunk.len() > 1024 {
                    return Err(failure());
                }
                if bytes.len() + chunk.len() > protocol::MAX_RESPONSE {
                    return Err(failure());
                }
                bytes.extend(chunk);
            }
            if head.status == 428 {
                return Err(mesh_connect::approval_request::review_prompt(head.status, &bytes)
                    .map(|prompt| prompt.split_once(", then").map_or(prompt.clone(), |(text, _)|
                        format!("{text} within two minutes. Bluefin retries automatically.")))
                    .unwrap_or_else(failure));
            }
            if bytes.is_empty() {
                Ok(Value::Null)
            } else {
                serde_json::from_slice(&bytes).map_err(|_| failure())
            }
        })
        .await
        .map_err(|_| failure())?;
        connection.close().await;
        result
    }
    .await;
    endpoint.close().await;
    result
}
async fn collect_authorities(store: &Store) -> Result<Vec<Authority>> {
    let mut values = Vec::new();
    let vault = Vault::load().await?;
    if let Some(saved) = vault.saved.as_ref() {
        if let Phase::Connected {
            descriptor,
            logout_id: None,
        } = &saved.state
        {
            let route = LibraryRoute::new(
                descriptor.server.clone(),
                descriptor.user_id.clone(),
                "Library".into(),
            )
            .map_err(|_| failure())?;
            values.push(authority(route, descriptor.clone(), saved.seed)?);
        }
    }
    if store.journal.receivers.is_empty() {
        return Ok(values);
    }
    let seed = installation_identity().await?;
    for receiver in &store.journal.receivers {
        if receiver.adopted && !receiver.removing && receiver.state == DeviceAccessStatus::Approved
        {
            if let Some(descriptor) = receiver.session.as_ref() {
                if !values
                    .iter()
                    .any(|value| value.route.route_id == receiver.route.route_id)
                {
                    values.push(authority(receiver.route.clone(), descriptor.clone(), seed)?);
                }
            }
        }
    }
    Ok(values)
}
async fn withdraw_original(store: &mut Store, scope: Option<&str>) -> Result<()> {
    for index in 0..store.journal.approvals.len() {
        let approval = store.journal.approvals[index].clone();
        let cancelled = store.journal.handoffs.intents.iter().any(|intent| {
            intent.cancelled
                && Some(intent.operation.as_str()) == approval.handoff_operation.as_deref()
                && intent.peer == Some(approval.notice.peer)
                && intent.consent.as_ref().is_some_and(|consent| {
                    consent.scope == approval.issuer_session_id
                        && consent.route.route_id == approval.notice.route.route_id
                })
        });
        if approval.withdrawn
            || scope.is_some_and(|scope| scope != approval.issuer_session_id)
            || !(cancelled || approval.superseded)
        {
            continue;
        }
        let owner = store
            .journal
            .authorities
            .iter()
            .find(|owner| owner.descriptor.id == approval.issuer_session_id)
            .ok_or("The original library cleanup connection is saved but unavailable.")?
            .clone();
        let receipt=original_control(&owner,"withdraw",json!({"requestId":hex(&approval.request_id),
            "registrationId":approval.notice.registration_id,"recipientFingerprint":approval.notice.recipient_fingerprint})).await?;
        crate::library_handoff::validate_receipt(
            &receipt,
            "removed",
            &approval.notice.registration_id,
            &approval.notice.recipient_fingerprint,
        )?;
        store.journal.approvals[index].withdrawn = true;
        store.save().await?;
    }
    Ok(())
}
pub(super) async fn finish_saved_withdrawals(saved: &Saved, descriptor: &Descriptor) -> Result<()> {
    let mut store = Store::load().await?;
    store.journal.handoffs.cancel_pending_scope(&descriptor.id);
    if !store
        .journal
        .authorities
        .iter()
        .any(|owner| owner.descriptor.id == descriptor.id)
    {
        let route = LibraryRoute::new(
            descriptor.server.clone(),
            descriptor.user_id.clone(),
            "Library".into(),
        )
        .map_err(|_| failure())?;
        store
            .journal
            .authorities
            .push(authority(route, descriptor.clone(), saved.seed)?);
    }
    store.save().await?;
    withdraw_original(&mut store, Some(&descriptor.id)).await
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Offer {
    invitation_id: [u8; 32],
    request_id: [u8; 32],
    #[serde(default)]
    issuer_session_id: Option<String>,
    #[serde(default)]
    publisher_fingerprint: Option<String>,
    #[serde(default)]
    directory: Option<mesh_connect::connect_directory::ConnectDirectory>,
    short_code: Option<String>,
    expires_at_unix_ms: Option<u64>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Provisional {
    operation: String,
    route: crate::device_link_journal::PeerRoute,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Available {
    peer: Peer,
    route: LibraryRoute,
    issuer_session_id: String,
    recipient_fingerprint: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Lookup {
    short_code: String,
    request_id: [u8; 32],
    directory: mesh_connect::connect_directory::ConnectDirectory,
    recipient_fingerprint: String,
    code: Option<String>,
    peer: Option<Peer>,
    complete: bool,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Journal {
    version: u16,
    receivers: Vec<Receiver>,
    approvals: Vec<Approval>,
    #[serde(default)]
    offer: Option<Offer>,
    #[serde(default)]
    lookup: Option<Lookup>,
    #[serde(default)]
    handoffs: crate::library_handoff::Book,
    #[serde(default)]
    provisional: Option<Provisional>,
    #[serde(default)]
    available: Vec<Available>,
    #[serde(default)]
    selected_route: Option<String>,
    #[serde(default)]
    authorities: Vec<Authority>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    automatic_session: Option<String>,
    // A verified inbound contact can outlive the tab and the intermediary.
    // These pins are dial hints only. They never authorize sharing or introductions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    contacts: Vec<(Peer, Peer)>,
}

struct Store {
    revision: u64,
    journal: Journal,
}
impl Store {
    async fn load() -> Result<Self> {
        let raw = load_links()
            .await
            .map_err(|_| "Saved library connections are unavailable.")?
            .as_string()
            .ok_or("Invalid saved library connections.")?;
        let record: VaultReply =
            serde_json::from_str(&raw).map_err(|_| "Invalid saved library connections.")?;
        let journal = match record.value {
            Some(value) if value.len() <= 131072 => {
                serde_json::from_str(&value).map_err(|_| "Invalid saved library connections.")?
            }
            Some(_) => return Err("Saved library connection limit.".into()),
            None => Journal {
                version: 1,
                ..Default::default()
            },
        };
        let mut value = Self {
            revision: record.revision,
            journal,
        };
        value.validate()?;
        let journal = &mut value.journal;
        journal.handoffs.separate_browser_pairing()?;
        for a in &mut journal.approvals {
            if !a.approved && !journal.handoffs.intents.iter().any(|i| {
                Some(&i.operation) == a.handoff_operation.as_ref()
                    && i.peer == Some(a.notice.peer)
                    && i.consent.as_ref().is_some_and(|c| c.route.route_id == a.notice.route.route_id)
            }) {
                a.superseded = true;
            }
        }
        Ok(value)
    }
    fn validate(&self) -> Result<()> {
        self.journal.handoffs.validate()?;
        if self.journal.contacts.len() > 16
            || self.journal.contacts.iter().any(|(peer, via)| {
                peer.endpoint_id == via.endpoint_id
                    || peer.endpoint_id == [0; 32]
                    || peer.certificate_sha256 == [0; 32]
            })
            || self.journal.available.len() > 32
        {
            return Err(failure());
        }
        if let Some(provisional) = &self.journal.provisional {
            provisional.route.validate().map_err(|_| failure())?;
            if provisional.operation.len() != 32 {
                return Err(failure());
            }
        }
        for available in &self.journal.available {
            available.route.validate().map_err(|_| failure())?;
            if !valid_id(&available.issuer_session_id)
                || !valid_id(&available.recipient_fingerprint)
            {
                return Err(failure());
            }
        }
        if self.revision >= 9_007_199_254_740_990
            || self.journal.version != 1
            || self.journal.receivers.len() > 32
            || self.journal.approvals.len() > 64
        {
            return Err("Invalid saved library connection journal.".into());
        }
        for receiver in &self.journal.receivers {
            receiver.route.validate().map_err(|_| failure())?;
            if receiver.revoke_request_id == Some([0; 32]) {
                return Err(failure());
            }
            if receiver.request_id == [0; 32]
                || !valid_id(&receiver.recipient_fingerprint)
                || receiver.registration_id == Some([0; 32])
            {
                return Err(failure());
            }
            if let Some(session) = &receiver.session {
                session.server.validate().map_err(|_| failure())?;
                origin(&session.api_origin)?;
                if session.kind != "session"
                    || session.authentication != "mldsa65-device"
                    || !valid_id(&session.id)
                {
                    return Err(failure());
                }
                if session.server.identity() != receiver.route.server_address.identity()
                    || session.user_id != receiver.route.user_id
                {
                    return Err(failure());
                }
            }
        }
        for approval in &self.journal.approvals {
            approval.notice.route.validate().map_err(|_| failure())?;
            if approval.request_id == [0; 32]
                || !valid_id(&approval.issuer_session_id)
                || !valid_id(&approval.notice.registration_id)
                || !valid_id(&approval.notice.recipient_fingerprint)
            {
                return Err(failure());
            }
        }
        if let Some(offer) = &self.journal.offer {
            if offer.invitation_id == [0; 32]
                || offer.request_id == [0; 32]
                || offer
                    .issuer_session_id
                    .as_ref()
                    .is_some_and(|id| !valid_id(id))
                || offer
                    .publisher_fingerprint
                    .as_ref()
                    .is_some_and(|id| !valid_id(id))
            {
                return Err(failure());
            }
            if let Some(directory) = &offer.directory {
                directory.validate().map_err(|_| failure())?;
            }
            if offer.publisher_fingerprint.is_some() != offer.directory.is_some() {
                return Err(failure());
            }
            if let Some(code) = &offer.short_code {
                mesh_connect::library_link::normalize_short_code(code).map_err(|_| failure())?;
            }
        }
        if let Some(lookup) = &self.journal.lookup {
            lookup.directory.validate().map_err(|_| failure())?;
            mesh_connect::library_link::normalize_short_code(&lookup.short_code)
                .map_err(|_| failure())?;
            if lookup.request_id == [0; 32] || !valid_id(&lookup.recipient_fingerprint) {
                return Err(failure());
            }
            if let Some(code) = &lookup.code {
                let invitation = ConnectInvite::parse(code).map_err(|_| failure())?;
                invitation
                    .require_service(mesh_connect::device_link::SERVICE)
                    .map_err(|_| failure())?;
                if lookup.peer
                    != Some(Peer {
                        endpoint_id: invitation.endpoint_id,
                        certificate_sha256: invitation.server_certificate_sha256,
                    })
                {
                    return Err(failure());
                }
            }
        }
        Ok(())
    }
    fn empty(&self) -> bool {
        self.journal.contacts.is_empty()
            && self.journal.automatic_session.is_none()
            && self.journal.receivers.is_empty()
            && self.journal.approvals.is_empty()
            && self.journal.offer.is_none()
            && self.journal.lookup.is_none()
            && self.journal.handoffs.intents.is_empty()
            && self.journal.provisional.is_none()
            && self.journal.available.is_empty()
    }
    async fn save(&mut self) -> Result<()> {
        self.validate()?;
        let value = if self.empty() {
            None
        } else {
            Some(serde_json::to_string(&self.journal).map_err(|_| failure())?)
        };
        save_links(self.revision as f64, value)
            .await
            .map_err(|_| "Library connections changed. The exact request remains saved.")?;
        self.revision += 1;
        Ok(())
    }
}
#[derive(Clone)]
struct ProfileOwner {
    profile: Profile,
    remember: bool,
    suspended: bool,
}
thread_local! {
    static PROFILE: RefCell<Option<ProfileOwner>> = const {RefCell::new(None)};
    static HOST: RefCell<Option<Rc<LibraryLinkHost>>> = const {RefCell::new(None)};
    static RUNNING: Cell<bool> = const {Cell::new(false)};
    static GENERATION: Cell<u64> = const {Cell::new(0)};
    static WAIT: RefCell<Option<futures_util::future::AbortHandle>> = const { RefCell::new(None) };
    static DISCOVERY: RefCell<Option<futures_util::future::AbortHandle>> = const { RefCell::new(None) };
    static NEXT_PEER: Cell<usize> = const {Cell::new(0)};
    static LAST_PROGRESS:RefCell<String>=RefCell::new(String::new());
    // Presentation hints from the authenticated account read. The NAS still
    // authorizes every folder listing, approval, stream and withdrawal.
    static VIEWERS: RefCell<HashMap<String, bool>> = RefCell::new(HashMap::new());
    static ACCOUNT_SUSPENDED:Cell<bool>=const {Cell::new(false)};
    static OFFER_CODE: RefCell<Option<([u8;32],String)>> = const {RefCell::new(None)};
}
fn generation() -> u64 {
    GENERATION.with(Cell::get)
}
fn current(stamp: u64) -> Result<()> {
    ensure_page()?;
    if generation() != stamp {
        return Err("The device or account connection changed.".into());
    }
    Ok(())
}
pub(super) fn account_pin(server: &str) -> Option<BrowserPin> {
    PROFILE.with(|saved| saved.borrow().as_ref()?.profile.browser_pin(server))
}

pub(super) async fn admit_browser(
    server: &str, seed: [u8; 32], channel: &mut PqcConnection,
) -> mesh_connect::Result<()> {
    if account_pin(server).is_none() {
        return Ok(());
    }
    let profile = PROFILE.with(|saved| {
        let saved = saved.borrow();
        let owner = saved.as_ref()?;
        (owner.remember && !owner.suspended && !owner.profile.mesh_paused)
            .then(|| owner.profile.clone())
    }).ok_or(mesh_connect::Error::Authentication)?;
    let installation = DeviceIdentity::from_seed(seed)?;
    n0_future::time::timeout(
        Duration::from_secs(15),
        profile.admit_browser_library(server, &installation, channel)
    ).await.map_err(|_| mesh_connect::Error::Authentication)??;
    if account_pin(server) != profile.browser_pin(server) {
        return Err(mesh_connect::Error::Authentication);
    }
    Ok(())
}

/// Called immediately after profile commit, even when no Connect view is open.
pub(crate) fn update_profile(profile: Profile, remember: bool, suspended: bool) {
    let key_changed = PROFILE.with(|saved| {
        saved
            .borrow()
            .as_ref()
            .is_some_and(|saved| saved.profile.seed != profile.seed)
    });
    // A committed browser pin changes the authentication required on the
    // next library channel. Only replace already open sessions on that NAS.
    // Repeated receipts, other servers and profile switches do not qualify.
    let upgrades = SESSIONS.with(|sessions| {
        if !remember || suspended || profile.mesh_paused || key_changed || ACCOUNT_SUSPENDED.with(Cell::get) {
            return Vec::new();
        }
        sessions
            .borrow()
            .values()
            .filter_map(|session| {
                let pin = profile.browser_pin(&session.server_pin)?;
                let upgrade = match session.membership {
                    None => true,
                    Some((account, None)) => account == pin.0 && pin.1.is_some(),
                    Some((_, Some(_))) => false,
                };
                (upgrade
                    && account_pin(&session.server_pin) == session.membership
                    && !session.closing.get()
                    && !session.blocked.get())
                    .then(|| (session.clone(), pin))
            })
            .collect()
    });
    let changed = PROFILE.with(|saved| {
        saved.borrow().as_ref().is_none_or(|saved| {
            saved.profile.seed != profile.seed
                || saved.profile.peers != profile.peers
                || saved.profile.peer_routes != profile.peer_routes
                || saved.profile.mesh_paused != profile.mesh_paused
                || saved.suspended != suspended
                || saved.remember != remember
        })
    });
    // Only interrupt a background read. Enrollment mutations and signed
    // receipts always finish against the revision which authorized them.
    let pairing_changed = PROFILE.with(|saved| {
        saved.borrow().as_ref().is_some_and(|saved| {
            let pending = |p: &Profile| p.pending.as_ref().map(|v| (v.request_id, v.phase));
            pending(&saved.profile) != pending(&profile) || saved.profile.issue != profile.issue
        })
    });
    if changed || pairing_changed {
        wake();
        cancel_discovery();
    }
    if changed {
        GENERATION.with(|value| value.set(value.get().wrapping_add(1)));
    }
    let peers = if suspended || profile.mesh_paused {
        vec![]
    } else {
        profile.peers.clone()
    };
    // Removal/backgrounding fences the already running listener synchronously.
    if changed {
        HOST.with(|host| {
            if let Some(host) = host.borrow().as_ref() {
                let _ = host.configure(peers, vec![]);
            }
        });
    }
    if key_changed {
        HOST.with(|host| *host.borrow_mut() = None);
    }
    PROFILE.with(|saved| {
        *saved.borrow_mut() = Some(ProfileOwner {
            profile,
            remember,
            suspended,
        })
    });
    for (session, account) in upgrades {
        stop_recovery(&session);
        let epoch = consent_epoch();
        wasm_bindgen_futures::spawn_local(async move {
            if consent_epoch() != epoch || ensure_owner(&session).is_err() {
                return;
            }
            // Leave the grant in durable storage on failure. An explicit open
            // can retry, with the same membership proof and Users/Me check.
            let _ = install_session(
                session.saved.clone(),
                session.descriptor.clone(),
                epoch.1,
                Some((&session, account)),
            )
            .await;
        });
    }
    if !RUNNING.with(|running| running.replace(true)) {
        wasm_bindgen_futures::spawn_local(async {
            while ensure_page().is_ok() && PROFILE.with(|value| value.borrow().is_some()) {
                let result = tick().await;
                let message = {
                    match Store::load().await {
                        Err(_) => "Waiting for protected connection storage. Recovery will retry.",
                        Ok(store) => {
                            if let Err(reason) = &result
                                && (reason.starts_with("Confirm request ") || reason.starts_with("The library declined"))
                            {
                                reason.as_str()
                            } else if store
                                .journal
                                .approvals
                                .iter()
                                .any(|a| a.superseded && !a.withdrawn)
                            {
                                "Access removal saved. Waiting for confirmation from the library."
                            } else if result.is_err() && !store.empty() {
                                "Waiting for a library or relay to reconnect. Saved access will retry automatically."
                            } else if store
                                .journal
                                .receivers
                                .iter()
                                .any(|receiver| receiver.removing)
                            {
                                "Removing library access. Confirmation will retry automatically."
                            } else if store.journal.receivers.iter().any(|receiver| {
                                receiver.adopted && receiver.state == DeviceAccessStatus::Approved
                            }) && store.journal.handoffs.pending() {
                                "Your library is available here. A share is still pending."
                            } else if store.journal.handoffs.pending()
                                || store
                                    .journal
                                    .approvals
                                    .iter()
                                    .any(|approval| !approval.approved && !approval.withdrawn)
                                || store.journal.receivers.iter().any(|receiver| {
                                    receiver.state == DeviceAccessStatus::Pending
                                        || (receiver.state == DeviceAccessStatus::Approved
                                            && !receiver.adopted)
                                })
                            {
                                "Waiting for the owner to approve this library. Keep both screens open."
                            } else if store.journal.receivers.iter().any(|receiver| {
                                receiver.adopted && receiver.state == DeviceAccessStatus::Approved
                            }) {
                                "Library ready."
                            } else if store
                                .journal
                                .receivers
                                .iter()
                                .any(|receiver| receiver.state == DeviceAccessStatus::Denied)
                            {
                                "Library access was removed."
                            } else {
                                ""
                            }
                        }
                    }
                };
                LAST_PROGRESS.with(|previous| {
                    if previous.borrow().as_str() != message {
                        *previous.borrow_mut() = message.into();
                        notify_progress(message);
                    }
                });

                let linking = PROFILE.with(|profile| {
                    profile.borrow().as_ref().is_some_and(|p| {
                        !p.suspended && !p.profile.mesh_paused && p.profile.pending.is_some()
                    })
                });
                let (handle, registration) = futures_util::future::AbortHandle::new_pair();
                WAIT.with(|slot| slot.replace(Some(handle)));
                let delay =
                    n0_future::time::sleep(Duration::from_millis(if linking { 350 } else { 2000 }));
                let _ = futures_util::future::Abortable::new(delay, registration).await;
                WAIT.with(|slot| slot.take());
            }
            RUNNING.with(|value| value.set(false));
        });
    }
}
pub(super) fn viewer_scope(session: &str, friend: bool) {
    VIEWERS.with(|v| v.borrow_mut().insert(session.to_owned(), friend));
}
fn may_offer(session: &str, original: bool) -> bool {
    VIEWERS.with(|v| v.borrow().get(session).copied().unwrap_or(original))
}

pub(crate) fn suspend_account() {
    VIEWERS.with(|v| v.borrow_mut().clear());
    ACCOUNT_SUSPENDED.with(|value| value.set(true));
    account_changed();
}
pub(crate) fn resume_account() {
    ACCOUNT_SUSPENDED.with(|value| value.set(false));
    account_changed();
}
fn cancel_discovery() {
    if let Some(handle) = DISCOVERY.with(|slot| slot.take()) {
        handle.abort();
    }
}
pub(crate) fn wake() {
    if let Some(handle) = WAIT.with(|slot| slot.take()) {
        handle.abort();
    }
}
pub(crate) fn account_changed() {
    wake();
    cancel_discovery();
    GENERATION.with(|value| value.set(value.get().wrapping_add(1)));
    HOST.with(|host| {
        if let Some(host) = host.borrow().as_ref() {
            let _ = host.configure(vec![], vec![]);
        }
    });
}
pub(crate) fn stop() {
    account_changed();
    PROFILE.with(|value| *value.borrow_mut() = None);
    HOST.with(|value| *value.borrow_mut() = None);
}
pub(super) fn hex(value: &[u8]) -> String {
    crate::device_link_journal::hex(value)
}
async fn mailbox(
    identity: &DeviceIdentity,
    route: &LibraryRoute,
    request: Request,
) -> Result<Response> {
    route.validate().map_err(|_| failure())?;
    request.validate().map_err(|_| failure())?;
    let endpoint = PqcEndpoint::client_with_policy(identity, policy().await?)
        .await
        .map_err(|_| failure())?;
    let message = serde_json::to_value(Envelope::new(request)).map_err(|_| failure())?;
    let response = exchange(&endpoint, &route.server_address, &message).await;
    endpoint.close().await;
    let response: Envelope<Response> = serde_json::from_value(response?).map_err(|_| failure())?;
    response.require_version().map_err(|_| failure())?;
    Ok(response.body)
}
async fn issuer(stamp: u64) -> Result<Option<(String, LibraryRoute)>> {
    if let Some(selected) = Store::load().await?.journal.selected_route {
        if let Some((session, route)) = restore_source(&selected).await? {
            current(stamp)?;
            return Ok(Some((session.token, route)));
        }
    }
    let vault = Vault::load().await?;
    let Some(saved) = vault.saved else {
        return Ok(None);
    };
    let Phase::Connected {
        descriptor,
        logout_id: None,
    } = &saved.state
    else {
        return Ok(None);
    };
    let descriptor = descriptor.clone();
    let handle = format!("{HANDLE_PREFIX}{}", descriptor.id);
    if connected(&handle).is_err() {
        let Ok(_operation) = Operation::enter() else {
            return Ok(None);
        };
        current(stamp)?;
        let _ = install(
            saved,
            descriptor.clone(),
            PAIRING_GENERATION.with(Cell::get),
        )
        .await?;
        current(stamp)?;
        notify_linked();
    }
    let session = connected(&handle)?;
    ensure_current(&session).await?;
    let route = LibraryRoute::new(descriptor.server, descriptor.user_id, "Library".to_owned())
        .map_err(|_| failure())?;
    Ok(Some((handle, route)))
}
async fn ensure_storage(remember: bool) -> Result<()> {
    #[cfg(feature = "tv-web-host")]
    if !remembered_storage() {
        select_connection_storage(true).await?;
    }
    #[cfg(not(feature = "tv-web-host"))]
    if remember && !remembered_storage() && Vault::load().await?.saved.is_none() {
        select_connection_storage(true).await?;
    }
    Ok(())
}
pub(crate) fn consent_epoch() -> (u64, u64) {
    (generation(), PAIRING_GENERATION.with(Cell::get))
}
fn viewer_selection(owner: &Authority, epoch: (u64, u64)) -> String {
    hex(&Sha256::digest(format!(
        "bluefin-viewer-selection/v1/{}/{}/{}/{}",
        owner.route.route_id, owner.descriptor.id, epoch.0, epoch.1
    )))
}
/// Called only by remembered unrestricted issuance. The public scope token
/// binds the menu result to the exact original account and consent generation.
pub(crate) async fn capture_viewer(
    profile: &Profile,
    operation: [u8; 16],
    route: &str,
    collection: Collection,
    selection: &str,
    expires_at_unix_ms: u64,
    epoch: (u64, u64),
) -> Result<()> {
    if crate::web_device_links::restricted_browser()
        || collection.friend_access
        || profile.mesh_paused
        || collection.folder_id.is_nil()
    {
        return Err("Choose a read-only library from your trusted owner profile.".into());
    }
    let owner = sharing_owner(route).await?;
    let choices = share_choices(route).await?;
    if selection != choices.selection
        || selection != viewer_selection(&owner, epoch)
        || !choices
            .folders
            .iter()
            .any(|(c, _)| c.folder_id == collection.folder_id)
        || consent_epoch() != epoch
    {
        return Err("The library selection changed. Choose it again before sharing.".into());
    }
    let installation = DeviceIdentity::from_seed(profile.seed)
        .map_err(|_| failure())?
        .listener_endpoint_id()
        .map_err(|_| failure())?;
    let mut store = Store::load().await?;
    store.journal.handoffs.capture_many(
        crate::library_handoff::operation(operation),
        installation,
        vec![],
    )?;
    store
        .journal
        .handoffs
        .stage_viewer(crate::library_handoff::ViewerInvitation {
            parent: crate::library_handoff::operation(operation),
            operation: crate::library_handoff::operation(*uuid::Uuid::new_v4().as_bytes()),
            installation,
            expires_at_unix_ms,
            consent: crate::library_handoff::Consent {
                scope: owner.descriptor.id.clone(),
                collection: Some(collection),
                route: owner.route.clone(),
                recipient_fingerprint: None,
                completed_registration: None,
                available: false,
            },
        })?;
    if !store
        .journal
        .authorities
        .iter()
        .any(|a| a.descriptor.id == owner.descriptor.id)
    {
        store.journal.authorities.push(owner);
    }
    if consent_epoch() != epoch {
        return Err("The owner account changed.".into());
    }
    store.save().await
}

pub(crate) async fn cancel_viewer(operation: [u8; 16]) -> Result<()> {
    let mut store = Store::load().await?;
    let parent = crate::library_handoff::operation(operation);
    let count = store.journal.handoffs.viewers.len();
    store
        .journal
        .handoffs
        .viewers
        .retain(|v| v.parent != parent);
    if count != store.journal.handoffs.viewers.len() {
        store.save().await?;
    }
    Ok(())
}

async fn activate_viewer_invitations(
    store: &mut Store,
    profile: &Profile,
    installation: [u8; 32],
) -> Result<()> {
    let now = now_ms().map_err(|_| failure())?;
    let pending = store.journal.handoffs.viewers.clone();
    let mut changed = false;
    for value in pending {
        if value.installation != installation {
            continue;
        }
        let active_parent =
            store.journal.handoffs.intents.iter().any(|i| {
                i.operation == value.parent && i.installation == installation && !i.cancelled
            });
        if now >= value.expires_at_unix_ms || !active_parent {
            store
                .journal
                .handoffs
                .viewers
                .retain(|v| v.parent != value.parent);
            changed = true;
            continue;
        }
        if store
            .journal
            .handoffs
            .viewer_peer(&value, &profile.peers, now)
            .is_none()
        {
            continue;
        }
        let epoch = consent_epoch();
        let owner = sharing_owner(&value.consent.route.route_id).await?;
        if owner.descriptor.id != value.consent.scope
            || owner.route.route_id != value.consent.route.route_id
            || owner.route.server_address.identity()
                != value.consent.route.server_address.identity()
            || owner.route.user_id != value.consent.route.user_id
        {
            return Err("The original sharing account changed. Create a new invitation.".into());
        }
        let choices = share_choices(&value.consent.route.route_id).await?;
        if consent_epoch() != epoch
            || !value.consent.collection.is_some_and(|selected| {
                !selected.friend_access
                    && choices
                        .folders
                        .iter()
                        .any(|(c, _)| c.folder_id == selected.folder_id)
            })
        {
            return Err("The selected library is no longer available for sharing.".into());
        }
        store.journal.handoffs.activate_viewer(
            &value.parent,
            &profile.peers,
            now_ms().map_err(|_| failure())?,
        )?;
        changed = true;
    }
    if changed {
        store.save().await?;
    }
    Ok(())
}

pub(crate) async fn capture(
    profile: &Profile,
    operation: [u8; 16],
    remember: bool,
    epoch: (u64, u64),
    device_only: bool,
) -> Result<()> {
    let (stamp, account_generation) = epoch;
    current(stamp)?;
    if account_generation != PAIRING_GENERATION.with(Cell::get) {
        return Err("The account changed before consent was saved.".into());
    }
    ensure_storage(remember).await?;

    current(stamp)?;
    if account_generation != PAIRING_GENERATION.with(Cell::get) {
        return Err("The account changed before consent was saved.".into());
    }
    let installation = DeviceIdentity::from_seed(profile.seed)
        .map_err(|_| failure())?
        .listener_endpoint_id()
        .map_err(|_| failure())?;
    let mut store = Store::load().await?;
    if !device_only {
        return Err("Link the device first, then choose a library to share.".into());
    }
    store.journal.automatic_session = None;
    current(stamp)?;
    if account_generation != PAIRING_GENERATION.with(Cell::get) {
        return Err("The account changed before consent was saved.".into());
    }
    store.journal.handoffs.capture_many(
        crate::library_handoff::operation(operation),
        installation,
        Vec::new(),
    )?;
    store.save().await
}
pub(crate) async fn bind(
    profile: &Profile,
    operation: [u8; 16],
    peer: Peer,
    provisional: Option<crate::device_link_journal::PeerRoute>,
) -> Result<()> {
    let installation = DeviceIdentity::from_seed(profile.seed)
        .map_err(|_| failure())?
        .listener_endpoint_id()
        .map_err(|_| failure())?;
    let mut store = Store::load().await?;
    let mut changed = store.journal.handoffs.bind(
        &crate::library_handoff::operation(operation),
        installation,
        peer,
    )?;
    if let Some(route) = provisional {
        route.validate().map_err(|_| failure())?;
        if route.peer != peer {
            return Err(failure());
        }
        let operation = crate::library_handoff::operation(operation);
        if !store
            .journal
            .provisional
            .as_ref()
            .is_some_and(|saved| saved.operation == operation && saved.route == route)
        {
            store.journal.provisional = Some(Provisional { operation, route });
            changed = true;
        }
    }
    // The device confirmation loop can run many times during one NAS round trip.
    // A no-op write invalidates the independent approved receiver's revision.
    if changed {
        store.save().await?;
    }
    Ok(())
}
pub(crate) async fn ready(profile: &Profile, operation: [u8; 16], peer: Peer) -> Result<bool> {
    let installation = DeviceIdentity::from_seed(profile.seed)
        .map_err(|_| failure())?
        .listener_endpoint_id()
        .map_err(|_| failure())?;
    Store::load().await?.journal.handoffs.ready(
        &crate::library_handoff::operation(operation),
        installation,
        peer,
    )
}
fn library_profile(owner: &ProfileOwner, store: &Store) -> Profile {
    let mut profile = owner.profile.clone();
    if let Some(provisional) = &store.journal.provisional {
        if profile.pending.as_ref().is_some_and(|pending| {
            crate::library_handoff::operation(pending.request_id) == provisional.operation
                && pending.peer() == provisional.route.peer
                && pending.phase == crate::device_link_journal::Phase::Confirming
        }) {
            // Library-only provisional eligibility. This clone never reaches
            // discovery, peer media, general protocol policy or Profile storage.
            if !profile.peers.contains(&provisional.route.peer) {
                profile.peers.push(provisional.route.peer);
            }
            if !profile
                .peer_routes
                .iter()
                .any(|route| route.peer == provisional.route.peer)
            {
                profile.peer_routes.push(provisional.route.clone());
            }
        }
    }
    profile
}
async fn tick() -> Result<()> {
    let owner = PROFILE
        .with(|value| value.borrow().clone())
        .ok_or("No linked device owner.")?;
    if owner.suspended || owner.profile.mesh_paused || ACCOUNT_SUSPENDED.with(Cell::get) {
        return Ok(());
    }
    let stamp = generation();
    // Remembered pairing already represents the user's storage choice. Avoid
    // switching storage underneath an existing temporary account ceremony.
    ensure_storage(owner.remember).await?;
    if owner.profile.peers.is_empty()
        && owner.profile.pending.is_none()
        && owner.profile.issue.is_none()
        && Store::load().await?.empty()
    {
        return Ok(());
    }
    let seed = installation_identity().await?;
    let enrollment = DeviceIdentity::from_seed(seed).map_err(|_| failure())?;
    let recipient_fingerprint = hex(&Sha256::digest(enrollment.public_key()));
    let pairing = DeviceIdentity::from_seed(owner.profile.seed).map_err(|_| failure())?;
    // Restore the selected session before advertising any scoped grants.
    issuer(stamp).await?;
    current(stamp)?;
    let mut store = Store::load().await?;
    let profile = library_profile(&owner, &store);
    let installation = pairing.listener_endpoint_id().map_err(|_| failure())?;
    if store
        .journal
        .handoffs
        .reconcile_peers(installation, &profile.peers)
    {
        current(stamp)?;
        store.save().await?;
    }
    activate_viewer_invitations(&mut store, &profile, installation).await?;
    let authorities = store.journal.authorities.clone();
    let available_sources = collect_authorities(&store).await?;
    let mut offers: Vec<mesh_connect::library_link::PeerLibraryRoutes> = vec![];
    for owner in &authorities {
        for offer in
            store
                .journal
                .handoffs
                .offers(installation, &profile.peers, Some(&owner.descriptor.id))
        {
            if let Some(existing) = offers
                .iter_mut()
                .find(|existing| existing.peer == offer.peer)
            {
                existing.routes.extend(offer.routes);
            } else {
                offers.push(offer);
            }
        }
    }
    withdraw_original(&mut store, None).await?;
    current(stamp)?;
    // A library reached through a phone can introduce the other members
    // after adoption. Scope this strictly to the roster listener. Keeping the
    // pairing profile unchanged prevents granting this peer outgoing shares,
    // device controls, storage, or general pairing privileges.
    let mut listener_pins = profile.peers.clone();
    let mut members = owner.profile.peers.clone();
    for receiver in &store.journal.receivers {
        if receiver.adopted
            && !receiver.removing
            && receiver.state == DeviceAccessStatus::Approved
            && receiver.session.is_some()
            && receiver
                .introduced_by
                .is_some_and(|p| owner.profile.peers.contains(&p))
            && listener_pins.len() < mesh_connect::library_link::MAX_PEERS
            && !listener_pins
                .iter()
                .any(|p| p.endpoint_id == receiver.peer.endpoint_id)
        {
            listener_pins.push(receiver.peer);
            members.push(receiver.peer);
        }
    }
    let host = if let Some(host) = HOST.with(|value| value.borrow().clone()) {
        host.configure_scoped(listener_pins.clone(), offers.clone())
            .map_err(|_| failure())?;
        host
    } else {
        let host = LibraryLinkHost::start_scoped(
            &pairing,
            relay_urls().await?,
            listener_pins.clone(),
            offers,
        )
        .await
        .map_err(|_| failure())?;
        current(stamp)?;
        let host = Rc::new(host);
        HOST.with(|value| *value.borrow_mut() = Some(host.clone()));
        host
    };
    host.routing_libraries(available_sources.iter().map(|a|a.route.clone()).take(mesh_connect::library_link::MAX_ROUTES).collect()).map_err(|_|failure())?;
    host.confirmed_devices(&members).map_err(|_| failure())?;
    if let Some(offer) = &store.journal.offer {
        if let Some(code) = &offer.short_code {
            OFFER_CODE
                .with(|value| *value.borrow_mut() = Some((offer.invitation_id, code.clone())));
        }
    }
    if let Some(snapshot) = &owner.profile.issuer_state {
        let _ = publish_offer(&mut store, &pairing, &snapshot.invitation, stamp).await;
    }
    for original in &authorities {
        let route = &original.route;
        let session_id = original.descriptor.id.as_str();
        for notice in host.available().map_err(|_| failure())? {
            if notice.route.route_id != route.route_id || !profile.peers.contains(&notice.peer) {
                continue;
            }
            if let Some(operation) = store.journal.handoffs.authorize_notice(
                installation,
                notice.peer,
                &notice.route,
                session_id,
                &notice.recipient_fingerprint,
            )? {
                store.journal.handoffs.complete(
                    &operation,
                    installation,
                    &notice.recipient_fingerprint,
                    None,
                    &notice.route.route_id,
                )?;
                for previous in &mut store.journal.approvals {
                    if !previous.approved
                        && previous.issuer_session_id == session_id
                        && previous.notice.peer == notice.peer
                        && previous.notice.route.route_id == notice.route.route_id
                        && previous.notice.recipient_fingerprint == notice.recipient_fingerprint
                    {
                        previous.superseded = true;
                    }
                }
                store.save().await?;
                host.acknowledge_available(&[notice])
                    .map_err(|_| failure())?;
            }
        }
        for notice in host.notices().map_err(|_| failure())? {
            if notice.route.route_id != route.route_id || !profile.peers.contains(&notice.peer) {
                continue;
            }
            if store
                .journal
                .approvals
                .iter()
                .any(|prior| prior.notice.registration_id == notice.registration_id)
            {
                continue;
            }
            let Some(handoff_operation) = store.journal.handoffs.authorize_notice(
                installation,
                notice.peer,
                &notice.route,
                session_id,
                &notice.recipient_fingerprint,
            )?
            else {
                continue;
            };
            for previous in &mut store.journal.approvals {
                if !previous.approved
                    && previous.issuer_session_id == session_id
                    && previous.notice.peer == notice.peer
                    && previous.notice.route.route_id == notice.route.route_id
                    && previous.notice.recipient_fingerprint == notice.recipient_fingerprint
                {
                    previous.superseded = true;
                }
            }
            if store.journal.approvals.len() >= 64 {
                return Err("Saved library approval limit.".into());
            }
            store.journal.approvals.push(Approval {
                notice,
                request_id: random()?,
                issuer_session_id: session_id.to_owned(),
                approved: false,
                handoff_operation: Some(handoff_operation),
                withdrawn: false,
                superseded: false,
            });
            store.save().await?;
        }
        for i in 0..store.journal.approvals.len() {
            let approval = store.journal.approvals[i].clone();
            if approval.withdrawn
                || approval.superseded
                || approval
                    .handoff_operation
                    .as_ref()
                    .is_some_and(|operation| {
                        store.journal.handoffs.route_cancelled(
                            operation,
                            installation,
                            &approval.notice.route.route_id,
                        )
                    })
                || approval.issuer_session_id != session_id
                || approval.notice.route.route_id != route.route_id
                || !profile.peers.contains(&approval.notice.peer)
            {
                continue;
            }
            current(stamp)?;
            if !approval.approved {
                // A retry must keep the same reviewed folder and permissions,
                // including when the owner has switched the active library.
                let collection = store.journal.handoffs.intents.iter()
                    .find(|i| Some(&i.operation) == approval.handoff_operation.as_ref()
                        && !i.cancelled && i.installation == installation
                        && i.peer == Some(approval.notice.peer)
                        && i.consent.as_ref().is_some_and(|c| c.scope == session_id
                            && c.route.route_id == route.route_id))
                    .and_then(|i| i.consent.as_ref())
                    .and_then(|c| c.collection);
                let Some(choice) = collection else { continue };
                let body = json!({
                    "registrationId":approval.notice.registration_id,"requestId":hex(&approval.request_id),
                    "recipientFingerprint":approval.notice.recipient_fingerprint,
                    "folderId":choice.folder_id,"friendAccess":choice.friend_access});
                let receipt = original_control(original, "approve", body).await?;
                if receipt["folderId"].as_str().and_then(|id| uuid::Uuid::parse_str(id).ok()) != Some(choice.folder_id)
                    || receipt["friendAccess"].as_bool() != Some(choice.friend_access)
                {
                    return Err("The library declined the selected permissions. Stop sharing and review the device.".into());
                }
                current(stamp)?;
                crate::library_handoff::validate_receipt(
                    &receipt,
                    "approved",
                    &approval.notice.registration_id,
                    &approval.notice.recipient_fingerprint,
                )?;
                store.journal.approvals[i].approved = true;
                if let Some(operation) = &approval.handoff_operation {
                    store.journal.handoffs.complete(
                        operation,
                        installation,
                        &approval.notice.recipient_fingerprint,
                        Some(&approval.notice.registration_id),
                        &approval.notice.route.route_id,
                    )?;
                }
                store.save().await?;
            }
            host.acknowledge(&[approval.notice.registration_id])
                .map_err(|_| failure())?;
        }
    }
    // Direct NAS recovery precedes all possibly unavailable paired-device dials.
    for i in 0..store.journal.receivers.len() {
        let mut receiver = store.journal.receivers[i].clone();
        if receiver.removing {
            if let Some(descriptor) = receiver.session.clone() {
                if receiver.revoke_request_id.is_none() {
                    receiver.revoke_request_id = Some(random()?);
                    store.journal.receivers[i] = receiver.clone();
                    store.save().await?;
                }
                let saved = Saved {
                    version: 1,
                    seed,
                    state: Phase::Connected {
                        descriptor: descriptor.clone(),
                        logout_id: receiver.revoke_request_id,
                    },
                    approval_return: None,
                };
                finish_saved_withdrawals(&saved, &descriptor).await?;
                store = Store::load().await?;
                revoke_identity(
                    &saved,
                    &descriptor,
                    &receiver.revoke_request_id.ok_or_else(failure)?,
                )
                .await?;
                current(stamp)?;
            }
            receiver.state = DeviceAccessStatus::Denied;
            receiver.session = None;
            receiver.adopted = false;
            receiver.removing = false;
            store.journal.receivers[i] = receiver;
            store.save().await?;
            continue;
        }
        if receiver.adopted
            || !(profile.peers.contains(&receiver.peer)
                || receiver
                    .introduced_by
                    .is_some_and(|p| owner.profile.peers.contains(&p)))
            || receiver.recipient_fingerprint != recipient_fingerprint
            || matches!(
                receiver.state,
                DeviceAccessStatus::Denied | DeviceAccessStatus::Expired
            )
        {
            continue;
        }
        current(stamp)?;
        if receiver.registration_id.is_none() {
            let response = mailbox(
                &enrollment,
                &receiver.route,
                Request::DeviceAccessRegister {
                    request_id: receiver.request_id,
                    device_label: "Bluefin browser".to_owned(),
                },
            )
            .await;
            let Ok(Response::DeviceAccessRegistered {
                request_id,
                registration_id,
                short_code,
                ..
            }) = response
            else {
                continue;
            };
            if request_id != receiver.request_id || registration_id == [0; 32] {
                return Err(failure());
            }
            mesh_connect::library_link::normalize_short_code(&short_code).map_err(|_| failure())?;
            receiver.registration_id = Some(registration_id);
            receiver.short_code = Some(short_code);
            store.journal.receivers[i] = receiver.clone();
            store.save().await?;
        }
        if receiver.session.is_none() {
            current(stamp)?;
            let response = mailbox(
                &enrollment,
                &receiver.route,
                Request::DeviceAccessResolve {
                    request_id: receiver.request_id,
                    registration_id: receiver
                        .registration_id
                        .ok_or("Missing saved registration.")?,
                },
            )
            .await;
            let Ok(Response::DeviceAccessState {
                request_id,
                state,
                session,
            }) = response
            else {
                continue;
            };
            if request_id != receiver.request_id
                || (state == DeviceAccessStatus::Approved) != session.is_some()
            {
                return Err(failure());
            }
            if let Some(session) = session {
                let descriptor: Descriptor =
                    serde_json::from_value(session).map_err(|_| failure())?;
                validate_descriptor(&descriptor)?;
                if descriptor.server.identity() != receiver.route.server_address.identity()
                    || descriptor.user_id != receiver.route.user_id
                {
                    return Err(failure());
                }
                receiver.session = Some(descriptor);
            }
            if state == DeviceAccessStatus::Expired {
                receiver.request_id = random()?;
                receiver.revoke_request_id = Some(random()?);
                receiver.registration_id = None;
                receiver.short_code = None;
                receiver.state = DeviceAccessStatus::Pending;
            } else {
                receiver.state = state;
            }
            store.journal.receivers[i] = receiver.clone();
            store.save().await?;
        }
        if let Some(descriptor) = receiver.session {
            if descriptor.expires_at_unix_ms <= now_ms().map_err(|_| failure())? {
                store.journal.receivers[i].state = DeviceAccessStatus::Denied;
                store.journal.receivers[i].session = None;
                store.save().await?;
                continue;
            }
            current(stamp)?;
            let Ok(_operation) = Operation::enter() else {
                continue;
            };
            let mut vault = Vault::load().await?;
            let saved = Saved {
                version: 1,
                seed,
                state: Phase::Connected {
                    descriptor: descriptor.clone(),
                    logout_id: None,
                },
                approval_return: None,
            };
            if vault.saved.is_none() {
                vault.saved = Some(saved.clone());
                vault.save().await?;
            }
            current(stamp)?;
            let handle = format!("{HANDLE_PREFIX}{}", descriptor.id);
            let session = if let Ok(session) = reusable_session(&handle) {
                session
            } else {
                install(saved, descriptor, PAIRING_GENERATION.with(Cell::get)).await?
            };
            request(
                &session.base,
                &session.token,
                "GET",
                &format!("Users/{}/Views", session.user),
                &[],
                None,
            )
            .await?;
            current(stamp)?;
            store.journal.receivers[i].adopted = true;
            store.save().await?;
            notify_linked();
        }
    }
    // At most one peer dial per cycle keeps a sleeping peer from delaying
    // another already approved NAS request behind an entire peer roster.
    // Lookup state is also resumed after the user closes its original sheet.
    let _ = resume_lookup().await;
    store = Store::load().await?;
    // Prioritize the peer in the active ceremony. An old sleeping device
    // must not consume the approval window. Keep a fair slot for recovery.
    // A saved link awaiting its final delivery receipt must not starve
    // a library already authenticated through that link. The independent
    // device worker keeps retransmitting the receipt.
    let priority = profile
        .pending
        .as_ref()
        .filter(|p| p.phase != crate::device_link_journal::Phase::Acknowledging)
        .map(|p| p.peer())
        .or_else(|| {
            let operation = crate::library_handoff::operation(profile.issue?);
            store
                .journal
                .handoffs
                .intents
                .iter()
                .find(|intent| intent.operation == operation && !intent.cancelled)
                .and_then(|intent| intent.peer)
        });
    // Keep discovery separate from the authority list. A verified neighbor
    // may offer an inbound library, never inherit this browser's grants.
    let mut candidates = profile.peers.clone();
    // Persist immediately after mutual authentication. A page can be unloaded
    // before the next sweep, even before the owner starts offering a library.
    let mut introduced = host.verified_neighbors();
    let before = store.journal.contacts.clone();
    store.journal.contacts.retain(|(p, via)| {
        owner.profile.peers.contains(via)
            && p.endpoint_id != installation
            && !owner
                .profile
                .peers
                .iter()
                .any(|d| d.endpoint_id == p.endpoint_id)
    });
    for &(peer, via) in &introduced {
        if !owner.profile.peers.contains(&via) {
            continue;
        }
        if let Some(previous) = store.journal.contacts.iter_mut().find(|(p, _)| *p == peer) {
            previous.1 = via;
        } else if store.journal.contacts.len() < 16 {
            store.journal.contacts.push((peer, via));
        }
    }
    if store.journal.contacts != before {
        current(stamp)?;
        store.save().await?;
    }
    for &contact in &store.journal.contacts {
        if !introduced.contains(&contact) {
            introduced.push(contact);
        }
    }
    for receiver in &store.journal.receivers {
        if !receiver.adopted
            && receiver.state == DeviceAccessStatus::Pending
            && let Some(via) = receiver.introduced_by
            && owner.profile.peers.contains(&via)
        {
            introduced.push((receiver.peer, via));
        }
    }
    for (peer, via) in &introduced {
        if owner.profile.peers.contains(via) && !candidates.contains(peer) {
            candidates.push(*peer);
        }
    }
    // Prefer the peer holding an outstanding offer, even if the paired
    // introducer is now sleeping. Leave a fair turn for all other links.
    let priority = priority
        .or_else(|| {
            store
                .journal
                .receivers
                .iter()
                .find(|r| {
                    !r.adopted
                        && !r.removing
                        && r.state == DeviceAccessStatus::Pending
                        && candidates.contains(&r.peer)
                })
                .map(|r| r.peer)
        })
        .or_else(|| {
            if store.journal.receivers.is_empty() && introduced.len() == 1 {
                Some(introduced[0].0)
            } else {
                None
            }
        });
    // Keep the listener and authorized fallback routes live. While opening a
    // saved account, defer only unsolicited roster probes for a few seconds.
    if priority.is_none() && !store.journal.handoffs.pending()
        && owner.profile.issue.is_none() && owner.profile.pending.is_none()
        && !store.journal.receivers.iter().any(|r| !r.adopted && r.state == DeviceAccessStatus::Pending)
        && SESSIONS.with(|sessions| sessions.borrow().values().any(|s| s.starting()))
    {
        return Ok(());
    }
    let next = NEXT_PEER.with(|value| {
        let turn = value.get();
        value.set(turn.wrapping_add(1));
        let count = candidates.len().max(1);
        match priority.and_then(|p| candidates.iter().position(|peer| *peer == p)) {
            Some(index) if turn % 4 != 3 => index,
            Some(_) => (turn / 4) % count,
            None => turn % count,
        }
    });
    for peer in candidates.iter().skip(next).take(1) {
        current(stamp)?;
        let via = introduced
            .iter()
            .find(|(pin, _)| pin == peer)
            .map(|(_, via)| *via);
        let address = if let Some(route) =
            profile.peer_routes.iter().find(|route| route.peer == *peer)
            && let Ok(address) = route.address(mesh_connect::library_link::SERVICE)
        {
            address
        } else {
            // Introductions carry pins only. The recipient chooses its own relays.
            ServerAddress {
                endpoint_id: peer.endpoint_id,
                server_certificate_sha256: peer.certificate_sha256,
                service: mesh_connect::library_link::SERVICE.into(),
                direct_addresses: vec![],
                relay_urls: relay_urls().await?,
            }
        };
        let policy_for_read = policy().await?;
        current(stamp)?;
        let (cancel, registration) = futures_util::future::AbortHandle::new_pair();
        DISCOVERY.with(|slot| slot.replace(Some(cancel)));
        let discovery = futures_util::future::Abortable::new(
            peer_exchange(
                &pairing,
                &enrollment,
                policy_for_read,
                *peer,
                address.clone(),
                vec![],
                vec![],
                Some(host.neighborhood()),
            ),
            registration,
        )
        .await;
        DISCOVERY.with(|slot| slot.take());
        let Ok(Ok(discovery)) = discovery else {
            continue;
        };
        current(stamp)?;
        let offered = discovery.routes;
        for route in &offered {
            if let Some(original) = available_sources
                .iter()
                .find(|owner| owner.route.route_id == route.route_id)
            {
                let session_id = original.descriptor.id.as_str();
                if !store.journal.available.iter().any(|saved| {
                    saved.peer == *peer
                        && saved.route.route_id == route.route_id
                        && saved.issuer_session_id == session_id
                        && saved.recipient_fingerprint == recipient_fingerprint
                }) {
                    original_control(original, "verify", Value::Null).await?;
                    current(stamp)?;
                    if store.journal.available.len() >= 32 {
                        return Err("Saved availability receipt limit.".into());
                    }
                    store.journal.available.push(Available {
                        peer: *peer,
                        route: route.clone(),
                        issuer_session_id: session_id.to_owned(),
                        recipient_fingerprint: recipient_fingerprint.clone(),
                    });
                    store.save().await?;
                }
                continue;
            }
            if store
                .journal
                .receivers
                .iter()
                .any(|saved| saved.route.route_id == route.route_id)
            {
                continue;
            }
            if store.journal.receivers.len() >= 32 {
                return Err("Saved library connection limit.".into());
            }
            store.journal.receivers.push(Receiver {
                peer: *peer,
                introduced_by: via,
                route: route.clone(),
                request_id: random()?,
                recipient_fingerprint: recipient_fingerprint.clone(),
                registration_id: None,
                short_code: None,
                state: DeviceAccessStatus::Pending,
                session: None,
                adopted: false,
                revoke_request_id: Some(random()?),
                removing: false,
            });
            store.save().await?;
        }
        let registrations = store
            .journal
            .receivers
            .iter()
            .filter(|receiver| {
                receiver.peer == *peer
                    && receiver.state == DeviceAccessStatus::Pending
                    && offered
                        .iter()
                        .any(|route| route.route_id == receiver.route.route_id)
            })
            .filter_map(|receiver| {
                receiver.registration_id.map(|id| Registration {
                    route_id: receiver.route.route_id.clone(),
                    request_id: hex(&receiver.request_id),
                    registration_id: hex(&id),
                })
            })
            .collect::<Vec<_>>();
        let available = store
            .journal
            .available
            .iter()
            .filter(|saved| {
                saved.peer == *peer
                    && saved.recipient_fingerprint == recipient_fingerprint
                    && available_sources
                        .iter()
                        .any(|owner| owner.descriptor.id == saved.issuer_session_id)
                    && offered
                        .iter()
                        .any(|route| route.route_id == saved.route.route_id)
            })
            .map(|saved| saved.route.route_id.clone())
            .collect::<Vec<_>>();
        if !registrations.is_empty() || !available.is_empty() {
            let _ = peer_exchange(
                &pairing,
                &enrollment,
                policy().await?,
                *peer,
                address,
                registrations,
                available,
                Some(host.neighborhood()),
            )
            .await;
            current(stamp)?;
        }
    }
    Ok(())
}

pub(crate) fn published_short_code(invitation: [u8; 32]) -> Option<String> {
    OFFER_CODE.with(|value| {
        value
            .borrow()
            .as_ref()
            .filter(|(id, _)| *id == invitation)
            .map(|(_, code)| code.clone())
    })
}
async fn directory() -> Result<Option<mesh_connect::connect_directory::ConnectDirectory>> {
    let value = read_policy()
        .await
        .map_err(|_| "The Connect directory configuration is unavailable.")?
        .as_string()
        .ok_or("Invalid Connect directory configuration.")?;
    if value.len() > 8192 {
        return Err(failure());
    }
    let policy: Policy =
        serde_json::from_str(&value).map_err(|_| "Invalid Connect directory configuration.")?;
    if policy.version != 1 || !policy.enabled {
        return Err("Connect is not enabled for this deployment.".into());
    }
    if let Some(directory) = &policy.directory {
        directory
            .validate()
            .map_err(|_| "Invalid configured Connect directory.")?;
    }
    if policy.directory.is_some() {
        return Ok(policy.directory);
    }
    mesh_connect::connect_directory::ConnectDirectory::compiled()
        .map_err(|_| "Invalid compiled Connect directory.".into())
}
async fn publish_offer(
    store: &mut Store,
    pairing: &DeviceIdentity,
    invitation: &ConnectInvite,
    stamp: u64,
) -> Result<()> {
    if mesh_connect::browser::device_link::manual_code(invitation).is_ok() {
        return Ok(());
    }
    let Some(directory) = directory().await? else {
        return Ok(());
    };
    if invitation.expires_at_unix_ms <= now_ms().map_err(|_| failure())? {
        return Ok(());
    }
    let fingerprint = hex(&Sha256::digest(pairing.public_key()));
    if store
        .journal
        .offer
        .as_ref()
        .is_none_or(|offer| offer.invitation_id != invitation.invitation_id)
    {
        store.journal.offer = Some(Offer {
            invitation_id: invitation.invitation_id,
            request_id: random()?,
            issuer_session_id: None,
            publisher_fingerprint: Some(fingerprint.clone()),
            directory: Some(directory.clone()),
            short_code: None,
            expires_at_unix_ms: None,
        });
        store.save().await?;
    }
    let offer = store.journal.offer.clone().ok_or("Missing saved offer.")?;
    if offer.short_code.is_some() {
        return Ok(());
    }
    if offer.publisher_fingerprint.as_deref() != Some(fingerprint.as_str())
        || offer.directory.as_ref() != Some(&directory)
    {
        return Err(
            "The saved connection code belongs to its original publisher and directory.".into(),
        );
    }
    current(stamp)?;
    let request = Request::ConnectOfferPublish {
        request_id: offer.request_id,
        invitation: invitation.to_code().map_err(|_| failure())?,
    };
    request.validate().map_err(|_| failure())?;
    let endpoint = PqcEndpoint::client_with_policy(pairing, policy().await?)
        .await
        .map_err(|_| failure())?;
    let response = exchange(
        &endpoint,
        &directory.server_address,
        &serde_json::to_value(Envelope::new(request)).map_err(|_| failure())?,
    )
    .await;
    endpoint.close().await;
    let response: Envelope<Response> = serde_json::from_value(response?).map_err(|_| failure())?;
    response.require_version().map_err(|_| failure())?;
    let Response::ConnectOfferPublished {
        request_id,
        offer_id,
        short_code,
        expires_at_unix_ms: expires,
    } = response.body
    else {
        return Err(failure());
    };
    if request_id != offer.request_id || offer_id == [0; 32] {
        return Err(failure());
    }
    let code =
        mesh_connect::library_link::normalize_short_code(&short_code).map_err(|_| failure())?;
    if expires > invitation.expires_at_unix_ms || expires <= now_ms().map_err(|_| failure())? {
        return Err(failure());
    }
    let code = format!("{}-{}", &code[..4], &code[4..]);
    current(stamp)?;
    let offer = store.journal.offer.as_mut().ok_or("Missing saved offer.")?;
    offer.short_code = Some(code.clone());
    offer.expires_at_unix_ms = Some(expires);
    store.save().await?;
    OFFER_CODE.with(|value| *value.borrow_mut() = Some((invitation.invitation_id, code)));
    Ok(())
}
/// Persist the directory, exact operation and actual installation key before
/// lookup. A transport failure cannot be reinterpreted as a different code kind.
pub(crate) async fn resolve_short_code(code: &str, remember: bool) -> Result<String> {
    let short_code = mesh_connect::library_link::normalize_short_code(code)
        .map_err(|_| "Enter an eight-character Connect code.")?;
    if remember && !remembered_storage() && Vault::load().await?.saved.is_none() {
        select_connection_storage(true).await?;
    }
    let identity =
        DeviceIdentity::from_seed(installation_identity().await?).map_err(|_| failure())?;
    let fingerprint = hex(&Sha256::digest(identity.public_key()));
    let mut store = Store::load().await?;
    if let Some(lookup) = &store.journal.lookup {
        if !lookup.complete
            && (lookup.short_code != short_code || lookup.recipient_fingerprint != fingerprint)
        {
            return Err("Resume the saved short-code lookup before entering another code.".into());
        }
    }
    if store
        .journal
        .lookup
        .as_ref()
        .is_none_or(|lookup| lookup.complete)
    {
        let directory=directory().await?.ok_or("This deployment has no Connect directory. Scan the QR code or paste the full invitation.")?;
        store.journal.lookup = Some(Lookup {
            short_code,
            request_id: random()?,
            directory,
            recipient_fingerprint: fingerprint,
            code: None,
            peer: None,
            complete: false,
        });
        store.save().await?;
    }
    resume_lookup().await?;
    Store::load()
        .await?
        .journal
        .lookup
        .and_then(|lookup| lookup.code)
        .ok_or_else(|| {
            "The code was not found or has expired. Check it with the other device.".into()
        })
}
async fn resume_lookup() -> Result<()> {
    let mut store = Store::load().await?;
    let Some(mut lookup) = store.journal.lookup.clone() else {
        return Ok(());
    };
    if lookup.complete || lookup.code.is_some() {
        return Ok(());
    }
    let identity =
        DeviceIdentity::from_seed(installation_identity().await?).map_err(|_| failure())?;
    if lookup.recipient_fingerprint != hex(&Sha256::digest(identity.public_key())) {
        return Err(failure());
    }
    let endpoint = PqcEndpoint::client_with_policy(&identity, policy().await?)
        .await
        .map_err(|_| failure())?;
    let message = serde_json::to_value(Envelope::new(Request::ConnectOfferResolve {
        request_id: lookup.request_id,
        short_code: lookup.short_code.clone(),
    }))
    .map_err(|_| failure())?;
    let response = exchange(&endpoint, &lookup.directory.server_address, &message).await;
    endpoint.close().await;
    let response: Envelope<Response> = serde_json::from_value(response?).map_err(|_| failure())?;
    response.require_version().map_err(|_| failure())?;
    match response.body {
        Response::ConnectOfferResolved {
            request_id,
            invitation,
            expires_at_unix_ms,
        } if request_id == lookup.request_id => {
            let invitation = mesh_connect::connect_directory::device_invitation(
                &invitation,
                now_ms().map_err(|_| failure())?,
            )
            .map_err(|_| failure())?;
            if expires_at_unix_ms > invitation.expires_at_unix_ms
                || expires_at_unix_ms <= now_ms().map_err(|_| failure())?
            {
                return Err(failure());
            }
            lookup.peer = Some(Peer {
                endpoint_id: invitation.endpoint_id,
                certificate_sha256: invitation.server_certificate_sha256,
            });
            lookup.code = Some(invitation.to_code().map_err(|_| failure())?);
        }
        Response::ConnectOfferNotFound { request_id } if request_id == lookup.request_id => {
            lookup.complete = true;
        }
        _ => {
            return Err(
                "The Connect directory did not complete the saved lookup. Retry the same code."
                    .into(),
            );
        }
    }
    store.journal.lookup = Some(lookup);
    store.save().await
}
/// The peer owner owns actual v2 claim/retry state. A resolved short code is
/// retained until its exact peer is durably known, even across page restart.
pub(crate) async fn pending_lookup_claim(profile: &Profile) -> Result<Option<String>> {
    let mut store = Store::load().await?;
    let Some(lookup) = &store.journal.lookup else {
        return Ok(None);
    };
    if lookup.complete {
        return Ok(None);
    }
    if lookup
        .peer
        .is_some_and(|peer| profile.peers.contains(&peer))
    {
        store
            .journal
            .lookup
            .as_mut()
            .ok_or("Missing lookup.")?
            .complete = true;
        store.save().await?;
        return Ok(None);
    }
    Ok(lookup.code.clone())
}

pub(super) async fn owns_session(session: &Connected) -> Result<bool> {
    let store = Store::load().await?;
    let fingerprint = hex(&Sha256::digest(
        DeviceIdentity::from_seed(session.saved.seed)
            .map_err(|_| failure())?
            .public_key(),
    ));
    Ok(store.journal.receivers.iter().any(|receiver| {
        !receiver.removing
            && receiver.state == DeviceAccessStatus::Approved
            && receiver.recipient_fingerprint == fingerprint
            && receiver.session.as_ref().is_some_and(|saved| {
                saved.id == session.descriptor.id
                    && saved.server == session.descriptor.server
                    && saved.user_id == session.descriptor.user_id
                    && saved.api_origin == session.descriptor.api_origin
            })
    }))
}
// A manual reopen can retry a failed background refresh. Never return the
// previous transport for library use once the NAS requires a membership proof.
// Keep the local handle available separately for explicit sign-out.
fn reusable_session(handle: &str) -> Result<Session> {
    connected(handle)?.check_membership()?;
    restored_session(handle)
}

async fn restore_source(route_id: &str) -> Result<Option<(Session, LibraryRoute)>> {
    let store = Store::load().await?;
    let Some(receiver) = store.journal.receivers.iter().find(|receiver| {
        receiver.route.route_id == route_id
            && receiver.adopted
            && !receiver.removing
            && receiver.state == DeviceAccessStatus::Approved
    }) else {
        return Ok(None);
    };
    let descriptor = receiver.session.clone().ok_or_else(failure)?;
    validate_descriptor(&descriptor)?;
    let seed = installation_identity().await?;
    let fingerprint = hex(&Sha256::digest(
        DeviceIdentity::from_seed(seed)
            .map_err(|_| failure())?
            .public_key(),
    ));
    if receiver.recipient_fingerprint != fingerprint {
        return Err(failure());
    }
    let handle = format!("{HANDLE_PREFIX}{}", descriptor.id);
    let session = if let Ok(session) = reusable_session(&handle) {
        session
    } else {
        let saved = Saved {
            version: 1,
            seed,
            state: Phase::Connected {
                descriptor: descriptor.clone(),
                logout_id: None,
            },
            approval_return: None,
        };
        install(saved, descriptor, PAIRING_GENERATION.with(Cell::get)).await?
    };
    Ok(Some((session, receiver.route.clone())))
}
// Match a displayed action to the exact device and route. An independent
// authorization at the recipient is never treated as a grant we can revoke.
fn permission(journal: &Journal, peer: Peer, route: &str) -> Option<bool> {
    let mut offered = false;
    for a in &journal.approvals {
        if a.notice.peer == peer && a.notice.route.route_id == route && !a.withdrawn {
            if a.superseded {
                return None;
            }
            offered = true;
        }
    }
    for i in &journal.handoffs.intents {
        if !i.cancelled
            && i.peer == Some(peer)
            && let Some(c) = &i.consent
            && c.route.route_id == route
        {
            if c.available {
                return None;
            }
            offered = true;
        }
    }
    Some(!offered)
}

// Old browser clients may turn off the preference, never re-enable it.
pub(crate) async fn automatic_sharing(_profile: &Profile, _route: &str, enabled: bool) -> Result<()> {
    if enabled {
        return Err("Choose one linked device to share this library.".into());
    }
    let mut store = Store::load().await?;
    store.journal.automatic_session = None;
    store.save().await?;
    account_changed();
    Ok(())
}

// The server distinguishes original enrollments from approved friends.
// An incoming read-only grant cannot issue another handoff.
async fn sharing_owner(route: &str) -> Result<Authority> {
    let vault = Vault::load().await?;
    if let Some(saved) = vault.saved.as_ref()
        && let Phase::Connected { descriptor, logout_id: None } = &saved.state
    {
        let original = LibraryRoute::new(descriptor.server.clone(), descriptor.user_id.clone(), "Library".into())
            .map_err(|_| failure())?;
        if original.route_id == route {
            return authority(original, descriptor.clone(), saved.seed);
        }
    }
    collect_authorities(&Store::load().await?).await?.into_iter()
        .find(|a| a.route.route_id == route && may_offer(&a.descriptor.id, false))
        .ok_or_else(|| "Open the original owner account to share this library.".into())
}

pub(crate) async fn share_choices(route: &str) -> Result<crate::connect::ShareChoices> {
    if crate::web_device_links::restricted_browser() {
        return Err("Open Connect on a trusted owner device to share a library.".into());
    }
    let stamp = consent_epoch();
    let owner = sharing_owner(route).await?;
    let reply = n0_future::time::timeout(Duration::from_secs(15),
        original_control(&owner, "libraries", Value::Null))
        .await.map_err(|_| "No reply from the library. Check its connection and try again.")??;
    if consent_epoch() != stamp {
        return Err("The account changed. Review access again.".into());
    }
    let mut choices = vec![];
    for row in reply["libraries"].as_array().ok_or_else(failure)? {
        let folder_id = row["folderId"].as_str().and_then(|id| uuid::Uuid::parse_str(id).ok())
            .filter(|id| !id.is_nil()).ok_or_else(failure)?;
        let kind = match row["collectionType"].as_str() {
            Some("movies") => "Movies",
            Some("tvshows") => "TV",
            Some("music") => "Music",
            _ => return Err(failure()),
        };
        let name = row["name"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or(kind);
        let label = if name == kind { name.to_owned() } else { format!("{name} · {kind}") };
        choices.push((Collection { folder_id, friend_access: false }, label));
    }
    if choices.is_empty() {
        return Err("This account has no movie, TV or music libraries to share.".into());
    }
    Ok(crate::connect::ShareChoices {
        folders: choices,
        allow_friend: reply["allowFriendAccess"] == true,
        selection: viewer_selection(&owner, stamp),
    })
}

pub(crate) async fn change_access(
    profile: &Profile,
    peer: Peer,
    route: &str,
    review: Option<(Collection, &str)>,
) -> Result<()> {
    let grant = review.is_some();
    if !profile.peers.contains(&peer) || !valid_id(route) || profile.mesh_paused {
        return Err("This device is unavailable.".into());
    }
    let stamp = consent_epoch();
    let mut store = Store::load().await?;
    if permission(&store.journal, peer, route) != Some(grant) {
        return Err("Sharing changed. Review the current access.".into());
    }
    if let Some((choice, selection)) = review {
        let owner = sharing_owner(route).await?;
        let choices = share_choices(route).await?;
        let key = crate::connect::access_key(&peer, route, true);
        if consent_epoch() != stamp
            || choices.selection != viewer_selection(&owner, stamp)
            || choices.grant_selection(&key, choice).as_deref() != Some(selection)
        {
            return Err("The device, library or permissions changed. Review sharing again.".into());
        }
        let installation = DeviceIdentity::from_seed(profile.seed)
            .map_err(|_| failure())?
            .listener_endpoint_id()
            .map_err(|_| failure())?;
        let op = crate::library_handoff::operation(*uuid::Uuid::new_v4().as_bytes());
        // Capture and pin to this already linked peer in one storage commit.
        store.journal.handoffs.capture_many(
            op.clone(),
            installation,
            vec![(owner.descriptor.id.clone(), owner.route.clone())],
        )?;
        store.journal.handoffs.bind(&op, installation, peer)?;
        let consent = store.journal.handoffs.intents.iter_mut()
            .find(|i| i.operation == op && i.peer == Some(peer))
            .and_then(|i| i.consent.as_mut()).ok_or_else(failure)?;
        consent.collection = Some(choice);
        if !store
            .journal
            .authorities
            .iter()
            .any(|a| a.descriptor.id == owner.descriptor.id)
        {
            store.journal.authorities.push(owner);
        }
    } else {
        for i in &mut store.journal.handoffs.intents {
            if i.peer == Some(peer)
                && i.consent
                    .as_ref()
                    .is_some_and(|c| c.route.route_id == route)
            {
                i.cancelled = true;
            }
        }
        for a in &mut store.journal.approvals {
            if a.notice.peer == peer && a.notice.route.route_id == route && !a.withdrawn {
                a.superseded = true;
            }
        }
    }
    current(stamp.0)?;
    if consent_epoch() != stamp {
        return Err("The account changed. Review access again.".into());
    }
    store.save().await?;
    account_changed();
    Ok(())
}

// Persist withdrawal before touching the network. The normal handoff worker
// retries signed removals at the original library, including after a restart.
// Independently issued inbound sessions are managed by their own library.
pub(crate) async fn stop_sharing(peer: Peer) -> Result<()> {
    let stamp = generation();
    let mut store = Store::load().await?;
    current(stamp)?;
    store.journal.handoffs.remove_peer(peer);
    for approval in &mut store.journal.approvals {
        if approval.notice.peer == peer && !approval.withdrawn {
            approval.superseded = true;
        }
    }
    store.save().await?;
    account_changed();
    Ok(())
}

fn access_label(collection: Option<Collection>) -> &'static str {
    match collection {
        Some(c) if c.friend_access => "Friend · ",
        Some(_) => "Read only · ",
        None => "",
    }
}

pub(crate) async fn panel(state: &Value) -> Result<(Value, Vec<crate::connect::Device>)> {
    let store = Store::load().await?;
    let mut devices = vec![];
    let sources = source_list(&store).await?;
    for peer in state["peers"].as_array().into_iter().flatten() {
        let Some(id) = peer["id"].as_str() else {
            continue;
        };
        let Some(label) = peer["sharingLabel"].as_str() else {
            continue;
        };
        let matches = |p: Peer| hex(&p.endpoint_id) == id;
        let mut device = crate::connect::Device {
            id: id.into(),
            browser_request: peer["browserRequest"].as_str().map(String::from),
            label: label.into(),
            files: state["resources"]["shared"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["recipient"] == id)
                .count()
                + state["protocols"]["shares"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|s| s["peer"] == id)
                    .count(),
            groups: state["protocols"]["groups"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|g| {
                    g["peers"]
                        .as_array()
                        .is_some_and(|peers| peers.iter().any(|p| p == id))
                })
                .count(),
            ..Default::default()
        };
        let mut routes = std::collections::BTreeSet::new();
        for a in &store.journal.approvals {
            if !matches(a.notice.peer) || a.withdrawn {
                continue;
            }
            let mode = if a.superseded {
                "removal pending"
            } else if a.approved {
                "approved"
            } else {
                "awaiting approval"
            };
            routes.insert(a.notice.route.route_id.clone());
            let choice = store.journal.handoffs.intents.iter()
                .find(|i| Some(&i.operation) == a.handoff_operation.as_ref()
                    && i.peer == Some(a.notice.peer))
                .and_then(|i| i.consent.as_ref())
                .filter(|c| c.scope == a.issuer_session_id && c.route.route_id == a.notice.route.route_id)
                .and_then(|c| c.collection);
            device.outgoing.push(format!(
                "{} ({}{mode})", a.notice.route.label, access_label(choice)
            ));
            device.can_stop |= !a.superseded;
        }
        for intent in &store.journal.handoffs.intents {
            if !intent.cancelled
                && intent.peer.is_some_and(matches)
                && let Some(c) = &intent.consent
                && routes.insert(c.route.route_id.clone())
            {
                if c.available {
                    device
                        .outgoing
                        .push(format!("{} (already authorized separately)", c.route.label));
                } else {
                    device.outgoing.push(format!(
                        "{} ({}waiting for recipient)", c.route.label, access_label(c.collection)
                    ));
                    device.can_stop = true;
                }
            }
        }
        for r in &store.journal.receivers {
            if !matches(r.peer) && !r.introduced_by.is_some_and(matches) {
                continue;
            }
            let mode = if r.removing {
                "removal pending"
            } else if r.state == DeviceAccessStatus::Approved && r.adopted {
                "ready"
            } else if matches!(
                r.state,
                DeviceAccessStatus::Denied | DeviceAccessStatus::Expired
            ) {
                continue;
            } else {
                "pending"
            };
            let via = if matches(r.peer) {
                ""
            } else {
                " via this device"
            };
            device
                .incoming
                .push(format!("{}{} ({mode})", r.route.label, via));
        }
        if let Some(linked) = PROFILE.with(|o| {
            o.borrow()
                .as_ref()
                .and_then(|owner| owner.profile.peers.iter().copied().find(|p| matches(*p)))
        }) {
            for source in sources["libraries"].as_array().into_iter().flatten() {
                let (Some(route), Some(label)) = (source["id"].as_str(), source["label"].as_str())
                else {
                    continue;
                };
                if let Some(grant) = permission(&store.journal, linked, route) {
                    // Do not offer the recipient's own library back to them.
                    if grant && (source["canShare"] != true
                        || store.journal.receivers.iter().any(|r| {
                            r.peer == linked && r.adopted && !r.removing && r.route.route_id == route
                        }))
                    {
                        continue;
                    }
                    let key = crate::connect::access_key(&linked, route, grant);
                    device.access.push(crate::connect::Access {
                        key,
                        label: label.into(),
                        route: route.into(),
                        grant,
                    });
                }
            }
        }
        devices.push(device);
    }
    Ok((sources, devices))
}

pub(super) fn network() -> Option<mesh_connect::browser::library_link::LibraryNetwork> {
    HOST.with(|slot|slot.borrow().as_ref().map(|host|host.network()))
}

pub(crate) async fn sources() -> Result<Value> {
    source_list(&Store::load().await?).await
}

async fn source_list(store: &Store) -> Result<Value> {
    let vault = Vault::load().await?;
    let enrolling = matches!(
        vault.saved.as_ref().map(|s| &s.state),
        Some(Phase::Enrolling {
            discard_requested: false,
            ..
        })
    );
    let mut entries = vec![];
    let mut ids = std::collections::BTreeSet::new();
    if let Some(Saved {
        state: Phase::Connected {
            descriptor,
            logout_id: None,
        },
        ..
    }) = vault.saved.as_ref()
    {
        let route = LibraryRoute::new(
            descriptor.server.clone(),
            descriptor.user_id.clone(),
            "Original library".into(),
        )
        .map_err(|_| failure())?;
        ids.insert(route.route_id.clone());
        entries.push(json!({"id":route.route_id,"label":"Original library","canShare":may_offer(&descriptor.id,true),
            "current":store.journal.selected_route.is_none() || store.journal.selected_route.as_ref()==Some(&route.route_id)}));
    }
    for receiver in &store.journal.receivers {
        if receiver.adopted
            && !receiver.removing
            && receiver.state == DeviceAccessStatus::Approved
            && receiver
                .session
                .as_ref()
                .is_some_and(|session| validate_descriptor(session).is_ok())
            && ids.insert(receiver.route.route_id.clone())
        {
            entries.push(json!({"id":receiver.route.route_id,"label":format!("{} {}",receiver.route.label,entries.len()+1),
                "canShare":receiver.session.as_ref().is_some_and(|s|may_offer(&s.id,false)),
                "current":store.journal.selected_route.as_ref()==Some(&receiver.route.route_id)}));
        }
    }
    let recent = HOST.with(|host| {
        host.borrow()
            .as_ref()
            .map_or(0, |h| h.recent_direct_contacts())
    });
    let reachable = HOST.with(|host| {
        host.borrow()
            .as_ref()
            .map_or(0, |host| host.reachable_neighbors())
    });
    Ok(
        json!({"automatic":null,"enrolling":enrolling,"libraries":entries,"recent":recent,"known":store.journal.contacts.len(),"reachable":reachable,"progress":LAST_PROGRESS.with(|value| value.borrow().clone())}),
    )
}
// A single authenticated read both confirms that the saved grant still
// works and supplies the current role. Never trust a cached administrator flag.
async fn check_account(session: &Session) -> Result<Value> {
    let user = request(&session.base, &session.token, "GET", "Users/Me", &[], None).await?;
    if user["Id"].as_str().and_then(|id| uuid::Uuid::parse_str(id).ok()) != Some(session.user) {
        return Err("The library account does not match this connection.".into());
    }
    Ok(user)
}
async fn primary_source(route_id: &str) -> Result<Session> {
    let vault = Vault::load().await?;
    let Some(saved) = vault.saved else {
        return Err("This library source is no longer available.".into());
    };
    let Phase::Connected {
        descriptor,
        logout_id: None,
    } = &saved.state
    else {
        return Err("Resume the saved library connection first.".into());
    };
    let route = LibraryRoute::new(
        descriptor.server.clone(),
        descriptor.user_id.clone(),
        "Library".into(),
    )
    .map_err(|_| failure())?;
    if route.route_id != route_id {
        return Err("This library source is no longer available.".into());
    }
    let descriptor = descriptor.clone();
    let handle = format!("{HANDLE_PREFIX}{}", descriptor.id);
    let session = if let Ok(session) = reusable_session(&handle) {
        session
    } else {
        install(saved, descriptor, PAIRING_GENERATION.with(Cell::get)).await?
    };
    Ok(session)
}

// Only the primary and already accepted libraries can offer storage. Restoring
// their transport does not select a source, publish a share or change consent.
#[cfg(all(feature = "bundled-connect-policy", not(feature = "tv-web-host")))]
pub(super) async fn storage_sources() -> Result<Vec<(String, String)>> {
    let stamp = generation();
    let list = sources().await?;
    let mut result = Vec::new();
    for entry in list["libraries"].as_array().ok_or_else(failure)? {
        current(stamp)?;
        let id = entry["id"].as_str().ok_or_else(failure)?;
        let label = entry["label"].as_str().ok_or_else(failure)?;
        let restored = match restore_source(id).await {
            Ok(Some((session, _))) => Ok(session),
            Ok(None) => primary_source(id).await,
            Err(_) => continue,
        };
        if let Ok(session) = restored {
            result.push((session.token, label.to_owned()));
        }
    }
    current(stamp)?;
    Ok(result)
}

pub(crate) async fn open_source(route_id: &str) -> Result<Session> {
    open_account(route_id).await.map(|(session, _)| session)
}
pub(crate) async fn open_account(route_id: &str) -> Result<(Session, Value)> {
    if !valid_id(route_id) {
        return Err("Invalid saved library source.".into());
    }
    let stamp = generation();
    if let Some((session, _)) = restore_source(route_id).await? {
        current(stamp)?;
        let user = check_account(&session).await?;
        current(stamp)?;
        let mut store = Store::load().await?;
        current(stamp)?;
        // Concurrent reads of the current route (including automatic restore)
        // must not invalidate a second verified open, or withdraw peer offers.
        if store.journal.selected_route.as_deref() != Some(route_id) {
            store.journal.selected_route = Some(route_id.to_owned());
            store.save().await?;
            account_changed();
        }
        return Ok((session, user));
    }
    let session = primary_source(route_id).await?;
    let user = check_account(&session).await?;
    current(stamp)?;
    let mut store = Store::load().await?;
    current(stamp)?;
    if store.journal.selected_route.take().is_some() {
        store.save().await?;
        account_changed();
    }
    Ok((session, user))
}
pub(super) async fn remove_source(session: &Connected) -> Result<bool> {
    let mut store = Store::load().await?;
    let Some(at) = store.journal.receivers.iter().position(|receiver| {
        receiver.session.as_ref().is_some_and(|saved| {
            saved.id == session.descriptor.id
                && saved.server == session.descriptor.server
                && saved.user_id == session.descriptor.user_id
        })
    }) else {
        return Ok(false);
    };
    if store.journal.receivers[at].revoke_request_id.is_none() {
        store.journal.receivers[at].revoke_request_id = Some(random()?);
    }
    store.journal.receivers[at].removing = true;
    let request = store.journal.receivers[at]
        .revoke_request_id
        .ok_or_else(failure)?;
    if store.journal.selected_route.as_ref() == Some(&store.journal.receivers[at].route.route_id) {
        store.journal.selected_route = None;
    }
    store.save().await?;
    finish_saved_withdrawals(&session.saved, &session.descriptor).await?;
    revoke_identity(&session.saved, &session.descriptor, &request).await?;
    // Reload after network I/O so an unrelated concurrently saved operation is preserved.
    let mut store = Store::load().await?;
    let receiver = store
        .journal
        .receivers
        .iter_mut()
        .find(|receiver| {
            receiver
                .session
                .as_ref()
                .is_some_and(|saved| saved.id == session.descriptor.id)
        })
        .ok_or_else(failure)?;
    receiver.session = None;
    receiver.adopted = false;
    receiver.removing = false;
    receiver.state = DeviceAccessStatus::Denied;
    store.save().await?;
    notify_linked();
    Ok(true)
}

pub(super) async fn record_revoked(descriptor: &Descriptor) -> Result<()> {
    let mut store = Store::load().await?;
    let mut changed = false;
    for receiver in &mut store.journal.receivers {
        if receiver.session.as_ref().is_some_and(|saved| {
            saved.id == descriptor.id
                && saved.server == descriptor.server
                && saved.user_id == descriptor.user_id
        }) {
            if store.journal.selected_route.as_ref() == Some(&receiver.route.route_id) {
                store.journal.selected_route = None;
            }
            receiver.state = DeviceAccessStatus::Denied;
            receiver.session = None;
            receiver.adopted = false;
            receiver.removing = false;
            changed = true;
        }
    }
    if changed {
        store.save().await?;
    }
    Ok(())
}
