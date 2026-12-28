//! App-owned handoff resumes from protected records while the Connect panel is closed.
use crate::{
    desktop_account_vault::{Store, Vault, erase},
    device_link_journal::{PeerRoute, Profile, hex},
    protocol::Result,
};
use mesh_connect::{
    device_link::Peer,
    library_link::{LibraryAvailabilityNotice, LibraryRoute, Registration, RegistrationNotice},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::{
    Arc, Condvar, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroize;

#[derive(Clone, Default)]
pub(crate) struct View {
    pub reachable: usize,
    pub automatic_scope: Option<[u8; 32]>,
    pub grants: Vec<([u8; 32], Peer)>,
    pub message: String,
    pub codes: Vec<(String, String)>,
    pub libraries: Vec<(String, String)>,
}
static VIEW: OnceLock<Mutex<View>> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);
pub(crate) fn status() -> View {
    VIEW.get_or_init(|| Mutex::new(View::default()))
        .lock()
        .map(|v| v.clone())
        .unwrap_or_default()
}
pub(crate) fn take_ready() -> bool {
    READY.swap(false, Ordering::AcqRel)
}
pub(crate) fn unavailable(error: String) {
    let mut view = status();
    view.message = error;
    publish(view);
}
fn publish(view: View) {
    if let Ok(mut current) = VIEW.get_or_init(|| Mutex::new(View::default())).lock() {
        *current = view;
    }
}
#[derive(Clone, PartialEq, Eq)]
struct Context {
    seed: [u8; 32],
    peers: Vec<Peer>,
    routes: Vec<PeerRoute>,
    paused: bool,
    pending: Option<(String, Peer)>,
}
impl Drop for Context {
    fn drop(&mut self) {
        self.seed.zeroize();
    }
}
impl From<&Profile> for Context {
    fn from(profile: &Profile) -> Self {
        Self {
            seed: profile.seed,
            peers: profile.peers.clone(),
            routes: profile.peer_routes.clone(),
            paused: profile.mesh_paused,
            pending: profile.pending.as_ref().map(|pending| {
                (
                    crate::library_handoff::operation(pending.request_id),
                    pending.peer(),
                )
            }),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Journal {
    version: u8,
    receivers: Vec<Receiver>,
    approvals: Vec<Approval>,
    #[serde(default)]
    manual_approvals: Vec<ManualApproval>,
    #[serde(default)]
    handoffs: crate::library_handoff::Book,
    #[serde(default)]
    provisional: Option<Provisional>,
    #[serde(default)]
    available: Vec<Available>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    automatic_scope: Option<[u8; 32]>,
    #[serde(default)]
    authorities: Vec<Authority>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Provisional {
    operation: String,
    route: PeerRoute,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Available {
    peer: Peer,
    route: LibraryRoute,
    issuer_scope: String,
    recipient_fingerprint: String,
}
impl Default for Journal {
    fn default() -> Self {
        Self {
            version: 1,
            receivers: vec![],
            approvals: vec![],
            manual_approvals: vec![],
            handoffs: Default::default(),
            provisional: None,
            available: vec![],
            authorities: vec![],
            automatic_scope: None,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receiver {
    peer: Peer,
    route: LibraryRoute,
    request_id: String,
    revoke_request_id: String,
    recipient_fingerprint: String,
    device_label: String,
    registration_id: Option<String>,
    short_code: Option<String>,
    expires_at_unix_ms: Option<u64>,
    session: Option<Value>,
    state: ReceiveState,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ReceiveState {
    Pending,
    Connecting,
    Connected,
    Expired,
    Denied,
    Removing,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Approval {
    notice: RegistrationNotice,
    request_id: String,
    issuer_scope: String,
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
struct ManualApproval {
    route: LibraryRoute,
    registration_id: String,
    recipient_fingerprint: String,
    request_id: String,
    issuer_scope: String,
    approved: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Authority {
    scope: String,
    route: LibraryRoute,
    credential: Value,
}
impl Drop for Authority {
    fn drop(&mut self) {
        erase(&mut self.credential);
    }
}
fn authority_from_session(session: &Value) -> Result<Authority> {
    let checked =
        mesh_connect::account::call(&json!({"operation":"meshNativeSession","session":session,
        "relayAllowlist":crate::desktop_device_links::account_policy()?}))?;
    let user = checked["userId"].as_str().ok_or_else(invalid)?.to_owned();
    let route = LibraryRoute::new(
        serde_json::from_value(session["serverAddress"].clone()).map_err(|_| invalid())?,
        user.clone(),
        "Library".into(),
    )
    .map_err(|_| invalid())?;
    Ok(Authority {
        scope: format!(
            "{}:{}:{}",
            checked["mesh"]["serverAddress"], user, checked["mesh"]["sessionId"]
        ),
        route,
        credential: checked["mesh"].clone(),
    })
}
struct Account {
    scope: String,
    route: LibraryRoute,
}
trait Port {
    fn retain_authorities(&mut self, _authorities: &[Authority]) {}
    fn peer_current(&self, _peer: Peer) -> bool {
        true
    }
    fn installation(&mut self) -> Result<String>;
    fn exchange_cursor(&mut self) -> usize {
        0
    }
    fn current_account(&mut self) -> Result<Option<Account>>;
    fn saved_accounts(&mut self, _sessions: Vec<Value>) -> Result<Vec<Account>> {
        Ok(vec![])
    }
    fn call(&mut self, operation: &str, input: Value, scope: Option<&str>) -> Result<Value>;
    fn adopt(&mut self, session: &Value, request_id: &str) -> Result<bool>;
}
fn invalid() -> String {
    "The saved paired-library request is invalid. It has been retained.".into()
}
fn id() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Cannot prepare the connection request.")?;
    if bytes == [0; 32] {
        return Err(invalid());
    }
    Ok(hex(&bytes))
}
fn fingerprint(seed: &str) -> Result<String> {
    if seed.len() != 64
        || !seed
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
    {
        return Err(invalid());
    }
    let mut bytes = zeroize::Zeroizing::new([0; 32]);
    for (at, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&seed[at * 2..at * 2 + 2], 16).map_err(|_| invalid())?;
    }
    let identity =
        mesh_connect::native::DeviceIdentity::from_seed(*bytes).map_err(|_| invalid())?;
    Ok(hex(&Sha256::digest(identity.public_key())))
}
fn saved<S: Store>(store: &S) -> Result<Journal> {
    let journal = if store.journal().is_null() {
        Journal::default()
    } else {
        serde_json::from_value::<Journal>(store.journal().clone()).map_err(|_| invalid())?
    };
    journal.handoffs.validate()?;
    if let Some(provisional) = &journal.provisional {
        provisional.route.validate().map_err(|_| invalid())?;
        if provisional.operation.len() != 32 {
            return Err(invalid());
        }
    }
    for available in &journal.available {
        available.route.validate().map_err(|_| invalid())?;
        if available.issuer_scope.is_empty()
            || !mesh_connect::library_link::valid_id(&available.recipient_fingerprint)
        {
            return Err(invalid());
        }
    }
    if journal.available.len() > 32 {
        return Err(invalid());
    }
    if journal.version != 1
        || journal.receivers.len() > 16
        || journal.approvals.len() > 32
        || journal.manual_approvals.len() > 32
    {
        return Err(invalid());
    }
    for receiver in &journal.receivers {
        receiver.route.validate().map_err(|_| invalid())?;
        for value in [
            &receiver.request_id,
            &receiver.revoke_request_id,
            &receiver.recipient_fingerprint,
        ] {
            if !mesh_connect::library_link::valid_id(value) {
                return Err(invalid());
            }
        }
        if receiver
            .registration_id
            .as_ref()
            .is_some_and(|v| !mesh_connect::library_link::valid_id(v))
            || receiver.device_label.is_empty()
            || receiver.device_label.len() > 128
            || receiver.device_label.chars().any(char::is_control)
        {
            return Err(invalid());
        }
    }
    for approval in &journal.approvals {
        approval.notice.route.validate().map_err(|_| invalid())?;
        for value in [
            &approval.request_id,
            &approval.notice.registration_id,
            &approval.notice.recipient_fingerprint,
        ] {
            if !mesh_connect::library_link::valid_id(value) {
                return Err(invalid());
            }
        }
    }
    for approval in &journal.manual_approvals {
        approval.route.validate().map_err(|_| invalid())?;
        if approval.issuer_scope.is_empty() || approval.issuer_scope.len() > 16_384 {
            return Err(invalid());
        }
        for value in [
            &approval.registration_id,
            &approval.recipient_fingerprint,
            &approval.request_id,
        ] {
            if !mesh_connect::library_link::valid_id(value) {
                return Err(invalid());
            }
        }
    }
    Ok(journal)
}
fn retain_manual<S: Store>(store: &mut S, approval: ManualApproval) -> Result<()> {
    approval.route.validate().map_err(|_| invalid())?;
    if approval.issuer_scope.is_empty()
        || approval.issuer_scope.len() > 16_384
        || [
            &approval.registration_id,
            &approval.recipient_fingerprint,
            &approval.request_id,
        ]
        .iter()
        .any(|value| !mesh_connect::library_link::valid_id(value))
    {
        return Err(invalid());
    }
    let mut journal = saved(store)?;
    if let Some(existing) = journal.manual_approvals.iter().find(|saved| {
        saved.route.route_id == approval.route.route_id
            && saved.registration_id == approval.registration_id
    }) {
        if existing.issuer_scope != approval.issuer_scope
            || existing.recipient_fingerprint != approval.recipient_fingerprint
        {
            return Err("This saved approval belongs to another library account.".into());
        }
        return Ok(());
    }
    if journal.manual_approvals.len() >= 32 {
        return Err("There are too many saved connection approvals.".into());
    }
    journal.manual_approvals.push(approval);
    commit(store, &journal)?;
    Ok(())
}
fn commit<S: Store>(store: &mut S, journal: &Journal) -> Result<()> {
    store.commit(serde_json::to_value(journal).map_err(|_| invalid())?)
}
pub(crate) fn scope_id(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}
fn view(journal: &Journal, message: &str) -> View {
    View {
        reachable: 0,
        automatic_scope: journal.automatic_scope,
        grants: journal
            .handoffs
            .intents
            .iter()
            .filter(|i| !i.cancelled)
            .filter_map(|i| Some((scope_id(&i.consent.as_ref()?.scope), i.peer?)))
            .collect(),
        message: message.into(),
        libraries: journal
            .receivers
            .iter()
            .filter(|receiver| receiver.state == ReceiveState::Connected)
            .enumerate()
            .map(|(i, receiver)| {
                (
                    receiver.route.route_id.clone(),
                    format!("{} {}", receiver.route.label, i + 1),
                )
            })
            .collect(),
        codes: journal
            .receivers
            .iter()
            .filter(|r| r.state == ReceiveState::Pending)
            .filter_map(|r| {
                r.short_code
                    .as_ref()
                    .map(|code| (r.route.label.clone(), code.clone()))
            })
            .collect(),
    }
}
enum LocalAction {
    Sharing {
        owner: Authority,
        installation: [u8; 32],
        peers: Vec<Peer>,
        automatic: Option<bool>,
    },
    CancelScope {
        scope: String,
    },
    CaptureMany {
        operation: String,
        installation: [u8; 32],
        primary: Option<Authority>,
        source_ids: Vec<String>,
    },
    RemoveSession {
        session_id: String,
        server: mesh_connect::ServerAddress,
        user: String,
        retired: bool,
    },
    Capture {
        operation: String,
        installation: [u8; 32],
        consent: Option<(String, LibraryRoute)>,
    },
    Bind {
        operation: String,
        installation: [u8; 32],
        peer: Peer,
        provisional: Option<PeerRoute>,
    },
    Ready {
        operation: String,
        installation: [u8; 32],
        peer: Peer,
    },
}
fn local<S: Store>(store: &mut S, action: LocalAction) -> Result<bool> {
    let mut journal = saved(store)?;
    match action {
        LocalAction::Sharing {
            owner,
            installation,
            peers,
            automatic,
        } => {
            if let Some(enabled) = automatic {
                journal.automatic_scope = enabled.then(|| scope_id(&owner.scope));
            }
            if automatic != Some(false) {
                for peer in peers {
                    if journal.handoffs.intents.iter().any(|i| {
                        i.peer == Some(peer)
                            && (!i.cancelled || automatic.is_some())
                            && i.consent.as_ref().is_some_and(|c| c.scope == owner.scope)
                    }) {
                        continue;
                    }
                    let op = crate::library_handoff::operation(*uuid::Uuid::new_v4().as_bytes());
                    journal.handoffs.capture(
                        op.clone(),
                        installation,
                        Some((owner.scope.clone(), owner.route.clone())),
                    )?;
                    journal.handoffs.bind(&op, installation, peer)?;
                }
                if !journal.authorities.iter().any(|a| a.scope == owner.scope) {
                    journal.authorities.push(owner);
                }
            }
        }
        LocalAction::CancelScope { scope } => journal.handoffs.cancel_pending_scope(&scope),
        LocalAction::CaptureMany {
            operation,
            installation,
            primary,
            source_ids,
        } => {
            let mut authorities = primary.into_iter().collect::<Vec<_>>();
            for receiver in &journal.receivers {
                if receiver.state == ReceiveState::Connected
                    && source_ids.contains(&receiver.route.route_id)
                {
                    if let Some(session) = &receiver.session {
                        let authority = authority_from_session(session)?;
                        if !authorities
                            .iter()
                            .any(|a| a.route.route_id == authority.route.route_id)
                        {
                            authorities.push(authority);
                        }
                    }
                }
            }
            // Only the specifically enabled account can share automatically.
            authorities.retain(|a| journal.automatic_scope == Some(scope_id(&a.scope)));
            journal.handoffs.capture_many(
                operation,
                installation,
                authorities
                    .iter()
                    .map(|a| (a.scope.clone(), a.route.clone()))
                    .collect(),
            )?;
            for authority in authorities {
                if !journal
                    .authorities
                    .iter()
                    .any(|a| a.scope == authority.scope)
                {
                    journal.authorities.push(authority);
                }
            }
        }
        LocalAction::RemoveSession {
            session_id,
            server,
            user,
            retired,
        } => {
            let Some(receiver) = journal.receivers.iter_mut().find(|receiver| {
                receiver.session.as_ref().is_some_and(|session| {
                    session["sessionId"].as_str() == Some(session_id.as_str())
                }) && receiver.route.server_address.identity() == server.identity()
                    && receiver.route.user_id == user
            }) else {
                return Ok(false);
            };
            receiver.state = if retired {
                ReceiveState::Denied
            } else {
                ReceiveState::Removing
            };
            if retired {
                receiver.session = None;
            }
        }
        LocalAction::Capture {
            operation,
            installation,
            consent,
        } => journal.handoffs.capture(operation, installation, consent)?,
        LocalAction::Bind {
            operation,
            installation,
            peer,
            provisional,
        } => {
            journal.handoffs.bind(&operation, installation, peer)?;
            if let Some(route) = provisional {
                route.validate().map_err(|_| invalid())?;
                if route.peer != peer {
                    return Err(invalid());
                }
                journal.provisional = Some(Provisional { operation, route });
            }
        }
        LocalAction::Ready {
            operation,
            installation,
            peer,
        } => return journal.handoffs.ready(&operation, installation, peer),
    }
    commit(store, &journal)?;
    Ok(true)
}
fn library_context(context: &Context, journal: &Journal) -> Context {
    let mut value = context.clone();
    if let Some(provisional) = &journal.provisional {
        if value.pending.as_ref().is_some_and(|(operation, peer)| {
            operation == &provisional.operation && peer == &provisional.route.peer
        }) {
            if !value.peers.contains(&provisional.route.peer) {
                value.peers.push(provisional.route.peer);
            }
            if !value
                .routes
                .iter()
                .any(|route| route.peer == provisional.route.peer)
            {
                value.routes.push(provisional.route.clone());
            }
        }
    }
    value
}
fn withdraw_scope<S: Store, P: Port>(store: &mut S, port: &mut P, scope: &str) -> Result<()> {
    let mut journal = saved(store)?;
    port.retain_authorities(&journal.authorities);
    for index in 0..journal.approvals.len() {
        let approval = journal.approvals[index].clone();
        let cancelled = journal.handoffs.intents.iter().any(|intent| {
            intent.cancelled
                && intent.operation == approval.handoff_operation.as_deref().unwrap_or("")
                && intent.peer == Some(approval.notice.peer)
                && intent.consent.as_ref().is_some_and(|consent| {
                    consent.scope == scope
                        && consent.route.route_id == approval.notice.route.route_id
                })
        });
        if approval.issuer_scope != scope
            || approval.withdrawn
            || !(cancelled || approval.superseded)
        {
            continue;
        }
        let receipt=port.call("meshDeviceAccessWithdraw",json!({"requestId":approval.request_id,
            "registrationId":approval.notice.registration_id,"recipientFingerprint":approval.notice.recipient_fingerprint}),Some(scope))?;
        crate::library_handoff::validate_receipt(
            &receipt,
            "removed",
            &approval.notice.registration_id,
            &approval.notice.recipient_fingerprint,
        )?;
        journal.approvals[index].withdrawn = true;
        commit(store, &journal)?;
    }
    Ok(())
}
fn finish_removals<S: Store, P: Port>(
    store: &mut S,
    port: &mut P,
    journal: &mut Journal,
) -> Result<()> {
    for at in 0..journal.receivers.len() {
        let receiver = journal.receivers[at].clone();
        if receiver.state == ReceiveState::Removing {
            if let Some(session) = receiver.session {
                let scope = format!(
                    "{}:{}:{}",
                    serde_json::to_value(&receiver.route.server_address).map_err(|_| invalid())?,
                    receiver.route.user_id,
                    session["sessionId"]
                );
                journal.handoffs.cancel_pending_scope(&scope);
                commit(store, journal)?;
                withdraw_scope(store, port, &scope)?;
                *journal = saved(store)?;
                port.call(
                    "meshRevoke",
                    json!({"mesh":session,"requestId":receiver.revoke_request_id}),
                    None,
                )?;
            }
            journal.receivers[at].session = None;
            journal.receivers[at].state = ReceiveState::Denied;
            commit(store, journal)?;
        }
    }
    Ok(())
}
fn advance<S: Store, P: Port>(store: &mut S, port: &mut P, context: &Context) -> Result<View> {
    let mut journal = saved(store)?;
    port.retain_authorities(&journal.authorities);
    let confirmed = &context.peers;
    let context = &library_context(context, &journal);
    let installation = mesh_connect::native::DeviceIdentity::from_seed(context.seed)
        .map_err(|_| invalid())?
        .listener_endpoint_id()
        .map_err(|_| invalid())?;
    if journal
        .handoffs
        .reconcile_peers(installation, &context.peers)
    {
        commit(store, &journal)?;
    }
    let pairing_seed = zeroize::Zeroizing::new(hex(&context.seed));
    if context.paused {
        port.call(
            "meshLibraryLinkStop",
            json!({"pairingSeed":pairing_seed.as_str()}),
            None,
        )?;
        return Ok(view(&journal, "Device connections are paused."));
    }
    finish_removals(store, port, &mut journal)?;
    if context.peers.is_empty()
        && journal.manual_approvals.is_empty()
        && journal.receivers.is_empty()
        && !journal.handoffs.pending()
        && !journal.approvals.iter().any(|approval| !approval.withdrawn)
    {
        // The last paired device may have just been removed.
        port.call(
            "meshLibraryLinkStop",
            json!({"pairingSeed":pairing_seed.as_str()}),
            None,
        )?;
        return Ok(view(&journal, ""));
    }
    let account = port.current_account()?;
    let mut available_accounts = account.into_iter().collect::<Vec<_>>();
    let sessions = journal
        .receivers
        .iter()
        .filter(|receiver| receiver.state == ReceiveState::Connected)
        .filter_map(|receiver| receiver.session.clone())
        .collect();
    for account in port.saved_accounts(sessions)? {
        if !available_accounts
            .iter()
            .any(|saved| saved.scope == account.scope)
        {
            available_accounts.push(account);
        }
    }
    let mut accounts = available_accounts
        .iter()
        .map(|account| Account {
            scope: account.scope.clone(),
            route: account.route.clone(),
        })
        .collect::<Vec<_>>();
    // Captured credentials authorize only the original grant/withdrawal work.
    // They are not proof that a removed source is still available here.
    for authority in &journal.authorities {
        if !accounts
            .iter()
            .any(|account| account.scope == authority.scope)
        {
            accounts.push(Account {
                scope: authority.scope.clone(),
                route: authority.route.clone(),
            });
        }
    }
    let mut offers: Vec<mesh_connect::library_link::PeerLibraryRoutes> = vec![];
    for account in &accounts {
        for offer in journal
            .handoffs
            .offers(installation, &context.peers, Some(&account.scope))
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
    let mut reachable = 0;
    let (notices, availability): (Vec<RegistrationNotice>, Vec<LibraryAvailabilityNotice>) =
        if context.peers.is_empty() {
            port.call(
                "meshLibraryLinkStop",
                json!({"pairingSeed":pairing_seed.as_str()}),
                None,
            )?;
            (vec![], vec![])
        } else {
            // Only current and connected saved libraries are local destinations.
            // Captured approval credentials never grant transit or a new offer.
            let mut seen = std::collections::BTreeSet::new();
            let routing = available_accounts
                .iter()
                .map(|account| &account.route)
                .filter(|route| seen.insert(&route.route_id))
                .take(mesh_connect::library_link::MAX_ROUTES)
                .collect::<Vec<_>>();
            port.call(
                "meshLibraryLinkListen",
                json!({"pairingSeed":pairing_seed.as_str(),"peers":context.peers,
                    "confirmedPeers":confirmed,"offers":offers,"routingLibraries":routing}),
                None,
            )?;
            let status = port.call(
                "meshLibraryLinkStatus",
                json!({"pairingSeed":pairing_seed.as_str()}),
                None,
            )?;
            reachable = status["reachable"].as_u64().unwrap_or_default() as usize;
            (
                serde_json::from_value(status["notices"].clone()).map_err(|_| invalid())?,
                serde_json::from_value(
                    status
                        .get("available")
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                )
                .map_err(|_| invalid())?,
            )
        };
    for account in &accounts {
        for notice in availability.clone() {
            if !context.peers.contains(&notice.peer)
                || notice.route.route_id != account.route.route_id
            {
                continue;
            }
            if let Some(operation) = journal.handoffs.authorize_notice(
                installation,
                notice.peer,
                &notice.route,
                &account.scope,
                &notice.recipient_fingerprint,
            )? {
                journal.handoffs.complete(
                    &operation,
                    installation,
                    &notice.recipient_fingerprint,
                    None,
                    &notice.route.route_id,
                )?;
                for approval in &mut journal.approvals {
                    if !approval.approved
                        && approval.issuer_scope == account.scope
                        && approval.notice.peer == notice.peer
                        && approval.notice.route.route_id == notice.route.route_id
                        && approval.notice.recipient_fingerprint == notice.recipient_fingerprint
                    {
                        approval.superseded = true;
                    }
                }
                commit(store, &journal)?;
                port.call(
                    "meshLibraryLinkAcknowledgeAvailability",
                    json!({"pairingSeed":pairing_seed.as_str(),"notices":[notice]}),
                    None,
                )?;
            }
        }
        for at in 0..journal.manual_approvals.len() {
            let approval = journal.manual_approvals[at].clone();
            if approval.approved
                || approval.issuer_scope != account.scope
                || approval.route.route_id != account.route.route_id
            {
                continue;
            }
            let receipt = port.call(
                "meshDeviceAccessApprove",
                json!({
                    "requestId":approval.request_id,"registrationId":approval.registration_id,
                    "recipientFingerprint":approval.recipient_fingerprint
                }),
                Some(&approval.issuer_scope),
            )?;
            crate::library_handoff::validate_receipt(
                &receipt,
                "approved",
                &approval.registration_id,
                &approval.recipient_fingerprint,
            )?;
            journal.manual_approvals[at].approved = true;
            commit(store, &journal)?;
        }
        for notice in notices.clone() {
            if !context.peers.contains(&notice.peer)
                || notice.route.route_id != account.route.route_id
            {
                continue;
            }
            if journal
                .approvals
                .iter()
                .any(|a| a.notice.registration_id == notice.registration_id)
            {
                continue;
            }
            let Some(handoff_operation) = journal.handoffs.authorize_notice(
                installation,
                notice.peer,
                &notice.route,
                &account.scope,
                &notice.recipient_fingerprint,
            )?
            else {
                continue;
            };
            // A fresh pending registration replaces only an unapproved request
            // for this exact peer, route, enrollment key and original consent.
            for previous in &mut journal.approvals {
                if !previous.approved
                    && previous.issuer_scope == account.scope
                    && previous.notice.peer == notice.peer
                    && previous.notice.route.route_id == notice.route.route_id
                    && previous.notice.recipient_fingerprint == notice.recipient_fingerprint
                {
                    previous.superseded = true;
                }
            }
            if journal.approvals.len() >= 32 {
                return Err("There are too many saved connection approvals.".into());
            }
            journal.approvals.push(Approval {
                notice,
                request_id: id()?,
                issuer_scope: account.scope.clone(),
                approved: false,
                handoff_operation: Some(handoff_operation),
                withdrawn: false,
                superseded: false,
            });
            commit(store, &journal)?;
        }
        for at in 0..journal.approvals.len() {
            let approval = journal.approvals[at].clone();
            let removed = !context.peers.contains(&approval.notice.peer)
                || approval
                    .handoff_operation
                    .as_ref()
                    .is_some_and(|operation| {
                        journal.handoffs.route_cancelled(
                            operation,
                            installation,
                            &approval.notice.route.route_id,
                        )
                    });
            if (removed || approval.superseded)
                && !approval.withdrawn
                && approval.issuer_scope == account.scope
                && approval.notice.route.route_id == account.route.route_id
            {
                let receipt = port.call(
                    "meshDeviceAccessWithdraw",
                    json!({"requestId":approval.request_id,
                    "registrationId":approval.notice.registration_id,
                    "recipientFingerprint":approval.notice.recipient_fingerprint}),
                    Some(&approval.issuer_scope),
                )?;
                crate::library_handoff::validate_receipt(
                    &receipt,
                    "removed",
                    &approval.notice.registration_id,
                    &approval.notice.recipient_fingerprint,
                )?;
                journal.approvals[at].withdrawn = true;
                commit(store, &journal)?;
            }
        }
        for at in 0..journal.approvals.len() {
            let approval = journal.approvals[at].clone();
            if approval.withdrawn
                || approval.superseded
                || approval
                    .handoff_operation
                    .as_ref()
                    .is_some_and(|operation| {
                        journal.handoffs.route_cancelled(
                            operation,
                            installation,
                            &approval.notice.route.route_id,
                        )
                    })
                || approval.issuer_scope != account.scope
                || approval.notice.route.route_id != account.route.route_id
                || !context.peers.contains(&approval.notice.peer)
                || !port.peer_current(approval.notice.peer)
            {
                continue;
            }
            if !approval.approved {
                let receipt = port.call(
                    "meshDeviceAccessApprove",
                    json!({"requestId":approval.request_id,
                    "registrationId":approval.notice.registration_id,
                    "recipientFingerprint":approval.notice.recipient_fingerprint}),
                    Some(&approval.issuer_scope),
                )?;
                crate::library_handoff::validate_receipt(
                    &receipt,
                    "approved",
                    &approval.notice.registration_id,
                    &approval.notice.recipient_fingerprint,
                )?;
                journal.approvals[at].approved = true;
                commit(store, &journal)?;
            }
            if !port.peer_current(approval.notice.peer) {
                continue;
            }
            if let Some(operation) = &approval.handoff_operation {
                journal.handoffs.complete(
                    operation,
                    installation,
                    &approval.notice.recipient_fingerprint,
                    Some(&approval.notice.registration_id),
                    &approval.notice.route.route_id,
                )?;
                commit(store, &journal)?;
            }
            port.call(
                "meshLibraryLinkAcknowledge",
                json!({"pairingSeed":pairing_seed.as_str(),
                "registrationIds":[approval.notice.registration_id]}),
                None,
            )?;
        }
    }
    if context.peers.is_empty() {
        let pending = journal
            .manual_approvals
            .iter()
            .any(|approval| !approval.approved);
        return Ok(view(
            &journal,
            if pending {
                "Library approval is saved. It will resume with the original account."
            } else if !journal.manual_approvals.is_empty() {
                "Library access is approved. The other device can connect when it returns."
            } else {
                ""
            },
        ));
    }
    let enrollment = zeroize::Zeroizing::new(port.installation()?);
    let recipient = fingerprint(&enrollment)?;
    // Always reconcile the NAS before trying a peer that may be asleep.
    for at in 0..journal.receivers.len() {
        let mut receiver = journal.receivers[at].clone();
        if !context.peers.contains(&receiver.peer)
            || !matches!(
                receiver.state,
                ReceiveState::Pending | ReceiveState::Connecting
            )
        {
            continue;
        }
        if receiver.recipient_fingerprint != recipient {
            return Err(invalid());
        }
        if receiver.registration_id.is_none() {
            let receipt = port.call(
                "meshDeviceAccessRegister",
                json!({"deviceSeed":enrollment.as_str(),
                "serverAddress":receiver.route.server_address,"deviceLabel":receiver.device_label,
                "requestId":receiver.request_id}),
                None,
            )?;
            let registration = receipt["registrationId"]
                .as_str()
                .filter(|v| mesh_connect::library_link::valid_id(v))
                .ok_or_else(invalid)?;
            if receipt["requestId"] != receiver.request_id
                || receipt["recipientFingerprint"] != recipient
            {
                return Err(invalid());
            }
            let code = receipt["shortCode"].as_str().ok_or_else(invalid)?;
            mesh_connect::library_link::normalize_short_code(code).map_err(|_| invalid())?;
            receiver.registration_id = Some(registration.into());
            receiver.short_code = Some(code.into());
            receiver.expires_at_unix_ms = receipt["expiresAtUnixMs"].as_u64();
            journal.receivers[at] = receiver.clone();
            commit(store, &journal)?;
        }
        if receiver.session.is_none() {
            let result = port.call(
                "meshDeviceAccessResolve",
                json!({"deviceSeed":enrollment.as_str(),
                "serverAddress":receiver.route.server_address,"userId":receiver.route.user_id,
                "requestId":receiver.request_id,"registrationId":receiver.registration_id}),
                None,
            )?;
            match result["kind"].as_str() {
                Some("pending") => continue,
                Some("expired") => {
                    // Expired is a pending request only. Fresh exact IDs are saved
                    // before the next registration; Denied remains terminal.
                    receiver.request_id = id()?;
                    receiver.revoke_request_id = id()?;
                    receiver.registration_id = None;
                    receiver.short_code = None;
                    receiver.expires_at_unix_ms = None;
                    receiver.state = ReceiveState::Pending;
                }
                Some("denied") => receiver.state = ReceiveState::Denied,
                Some("approved") => {
                    receiver.session=Some(port.call("meshDeviceAccessSessionPrepare",json!({
                        "deviceSeed":enrollment.as_str(),"serverAddress":receiver.route.server_address,
                        "userId":receiver.route.user_id,"revokeRequestId":receiver.revoke_request_id,
                        "session":result["session"]}),None)?);
                    receiver.state = ReceiveState::Connecting;
                }
                _ => return Err(invalid()),
            }
            journal.receivers[at] = receiver.clone();
            commit(store, &journal)?;
        }
        if let Some(session) = &receiver.session
            && port.adopt(session, &receiver.request_id)?
        {
            journal.receivers[at].state = ReceiveState::Connected;
            commit(store, &journal)?;
            return Ok(view(&journal, "Library ready."));
        }
    }
    let mut exchange_error = None;
    let cursor = port.exchange_cursor();
    let routes = context
        .routes
        .iter()
        .cycle()
        .skip(cursor % context.routes.len().max(1))
        .take(usize::from(!context.routes.is_empty()));
    // One remote peer per pass prevents sleeping devices from delaying saved NAS grants.
    for route in routes {
        if !context.peers.contains(&route.peer) {
            continue;
        }
        let address = route
            .address(mesh_connect::library_link::SERVICE)
            .map_err(|_| invalid())?;
        // First refresh the signed route set. A completed authorizer can withdraw
        // a route while our last availability delivery is still being retried.
        let response=match port.call("meshLibraryLinkExchange",json!({"pairingSeed":pairing_seed.as_str(),
            "peer":route.peer,"peerAddress":address,"deviceSeed":enrollment.as_str(),"registrations":[],"availableRoutes":[]}),None) {
            Ok(response)=>response,Err(error)=>{exchange_error=Some(error);continue;}
        };
        let offered: Vec<LibraryRoute> =
            serde_json::from_value(response["routes"].clone()).map_err(|_| invalid())?;
        for offered in &offered {
            offered.validate().map_err(|_| invalid())?;
            if let Some(account) = available_accounts
                .iter()
                .find(|account| account.route.route_id == offered.route_id)
            {
                if !journal.available.iter().any(|saved| {
                    saved.peer == route.peer
                        && saved.route.route_id == offered.route_id
                        && saved.issuer_scope == account.scope
                        && saved.recipient_fingerprint == recipient
                }) {
                    port.call("meshLibraryVerify", json!({}), Some(&account.scope))?;
                    if journal.available.len() >= 32 {
                        return Err("Too many saved library availability receipts.".into());
                    }
                    journal.available.push(Available {
                        peer: route.peer,
                        route: offered.clone(),
                        issuer_scope: account.scope.clone(),
                        recipient_fingerprint: recipient.clone(),
                    });
                    commit(store, &journal)?;
                }
                continue;
            }
            if journal
                .receivers
                .iter()
                .any(|saved| saved.route.route_id == offered.route_id)
            {
                continue;
            }
            if journal.receivers.len() >= 16 {
                return Err("There are too many saved library connections.".into());
            }
            journal.receivers.push(Receiver {
                peer: route.peer,
                route: offered.clone(),
                request_id: id()?,
                revoke_request_id: id()?,
                recipient_fingerprint: recipient.clone(),
                device_label: format!("Bluefin {}", std::env::consts::OS),
                registration_id: None,
                short_code: None,
                expires_at_unix_ms: None,
                session: None,
                state: ReceiveState::Pending,
            });
            commit(store, &journal)?;
        }
        let registrations: Vec<Registration> = journal
            .receivers
            .iter()
            .filter(|saved| {
                saved.peer == route.peer
                    && saved.state == ReceiveState::Pending
                    && offered
                        .iter()
                        .any(|route| route.route_id == saved.route.route_id)
            })
            .filter_map(|saved| {
                saved.registration_id.as_ref().map(|id| Registration {
                    route_id: saved.route.route_id.clone(),
                    request_id: saved.request_id.clone(),
                    registration_id: id.clone(),
                })
            })
            .collect();
        let available: Vec<String> = journal
            .available
            .iter()
            .filter(|saved| {
                saved.peer == route.peer
                    && saved.recipient_fingerprint == recipient
                    && available_accounts
                        .iter()
                        .any(|account| account.scope == saved.issuer_scope)
                    && offered
                        .iter()
                        .any(|route| route.route_id == saved.route.route_id)
            })
            .map(|saved| saved.route.route_id.clone())
            .collect();
        if !registrations.is_empty() || !available.is_empty() {
            if let Err(error) = port.call(
                "meshLibraryLinkExchange",
                json!({"pairingSeed":pairing_seed.as_str(),
                "peer":route.peer,"peerAddress":address,"deviceSeed":enrollment.as_str(),
                "registrations":registrations,"availableRoutes":available}),
                None,
            ) {
                exchange_error = Some(error);
            }
        }
    }
    let pending = journal.handoffs.pending()
        || journal.approvals.iter().any(|approval| {
            !approval.withdrawn
                && (!approval.approved || !context.peers.contains(&approval.notice.peer))
        })
        || journal
            .manual_approvals
            .iter()
            .any(|approval| !approval.approved)
        || journal.receivers.iter().any(|r| {
            matches!(
                r.state,
                ReceiveState::Pending | ReceiveState::Connecting | ReceiveState::Removing
            )
        });
    let mut report = view(
        &journal,
        if pending {
            "Library access is saved. bluefin will finish connecting automatically."
        } else if exchange_error.is_some() {
            "Paired devices are offline. Connections will resume automatically."
        } else if journal
            .receivers
            .iter()
            .any(|r| r.state == ReceiveState::Connected)
        {
            "Library access is saved."
        } else {
            ""
        },
    );
    report.reachable = reachable;
    Ok(report)
}

struct NativePort {
    authorities: Vec<Authority>,
    control: std::sync::Weak<Control>,
    owner: Option<crate::mesh::LibraryAuthorizer>,
    cursor: usize,
}
impl Port for NativePort {
    fn retain_authorities(&mut self, authorities: &[Authority]) {
        self.authorities = authorities.to_vec();
    }
    fn peer_current(&self, peer: Peer) -> bool {
        self.control
            .upgrade()
            .and_then(|control| {
                control.context.lock().ok().map(|context| {
                    !context.paused
                        && (context.peers.contains(&peer)
                            || context
                                .pending
                                .as_ref()
                                .is_some_and(|(_, pending)| *pending == peer))
                })
            })
            .unwrap_or(false)
    }
    fn exchange_cursor(&mut self) -> usize {
        let current = self.cursor;
        self.cursor = self.cursor.wrapping_add(1);
        current
    }
    fn installation(&mut self) -> Result<String> {
        crate::mesh::library_installation_seed()
    }
    fn current_account(&mut self) -> Result<Option<Account>> {
        self.owner = crate::mesh::library_authorizer();
        self.owner
            .as_ref()
            .map(|owner| {
                Ok(Account {
                    scope: owner.scope(),
                    route: owner.route()?,
                })
            })
            .transpose()
    }
    fn saved_accounts(&mut self, mut sessions: Vec<Value>) -> Result<Vec<Account>> {
        if let Ok(primary) = crate::mesh::library_primary_session() {
            sessions.push(primary);
        }
        let mut accounts = vec![];
        for mut session in sessions {
            let original = authority_from_session(&session);
            erase(&mut session);
            let original = original?;
            if !accounts
                .iter()
                .any(|account: &Account| account.scope == original.scope)
            {
                accounts.push(Account {
                    scope: original.scope.clone(),
                    route: original.route.clone(),
                });
            }
            if !self
                .authorities
                .iter()
                .any(|saved| saved.scope == original.scope)
            {
                self.authorities.push(original);
            }
        }
        Ok(accounts)
    }
    fn call(&mut self, operation: &str, mut fields: Value, scope: Option<&str>) -> Result<Value> {
        if let Some(scope) = scope {
            if let Some(owner) = self.owner.as_ref().filter(|owner| owner.scope() == scope) {
                if let Ok(result) = owner.call(operation, fields.clone()) {
                    return Ok(result);
                }
                // Do not turn a failed request into another account. The exact
                // persisted operation below has the same session and key.
            }
            let original = self
                .authorities
                .iter()
                .find(|a| a.scope == scope)
                .ok_or("The original library authorization is unavailable.")?;
            if operation == "meshLibraryVerify" {
                let configured = json!({"mesh":original.credential,"relayAllowlist":crate::desktop_device_links::account_policy()?});
                let wire = mesh_connect::account::SessionConnection::new(&configured)?;
                let base = crate::protocol::server(
                    original.credential["apiOrigin"]
                        .as_str()
                        .ok_or_else(invalid)?,
                )?;
                return wire.request(
                    "GET",
                    &crate::protocol::api_url(
                        &base,
                        &format!("Users/{}/Views", original.route.user_id),
                        &[],
                    )?,
                    None,
                );
            }
            if !matches!(
                operation,
                "meshDeviceAccessApprove" | "meshDeviceAccessWithdraw"
            ) {
                return Err("Unsupported saved library authority action.".into());
            }
            fields["mesh"] = original.credential.clone();
        }
        fields["operation"] = json!(operation);
        fields["relayAllowlist"] = json!(crate::desktop_device_links::account_policy()?);
        let result = mesh_connect::account::call(&fields);
        erase(&mut fields);
        result
    }
    fn adopt(&mut self, session: &Value, request_id: &str) -> Result<bool> {
        let installed = crate::mesh::library_adopt(session, request_id)?;
        if installed {
            READY.store(true, Ordering::Release);
        }
        Ok(installed)
    }
}
struct ManualRequest {
    approval: ManualApproval,
    reply: std::sync::mpsc::SyncSender<Result<()>>,
}
struct LocalRequest {
    action: LocalAction,
    reply: std::sync::mpsc::SyncSender<Result<bool>>,
}
struct OpenRequest {
    route_id: Option<String>,
    reply: std::sync::mpsc::SyncSender<Result<crate::protocol::Session>>,
}
static CURRENT_CONTROL: OnceLock<Mutex<std::sync::Weak<Control>>> = OnceLock::new();
type StorageRequest = std::sync::mpsc::SyncSender<Vec<mesh_connect::account::SessionConnection>>;

struct Control {
    storage: Mutex<Vec<StorageRequest>>,
    open: Mutex<Vec<OpenRequest>>,
    context: Mutex<Context>,
    local: Mutex<Vec<LocalRequest>>,
    manual: Mutex<Vec<ManualRequest>>,
    wake: Condvar,
    stop: AtomicBool,
}
#[derive(Default)]
pub(crate) struct Manager {
    control: Option<Arc<Control>>,
    worker: Option<std::thread::JoinHandle<Result<()>>>,
}
impl Manager {
    pub(crate) fn update(&mut self, profile: &Profile) -> Result<()> {
        let context = Context::from(profile);
        if let Some(control) = &self.control {
            let mut current = control
                .context
                .lock()
                .map_err(|_| "The library connection worker is unavailable.")?;
            if *current != context {
                *current = context;
                control.wake.notify_all();
            }
            return Ok(());
        }
        let control = Arc::new(Control {
            storage: Mutex::new(vec![]),
            context: Mutex::new(context),
            open: Mutex::new(vec![]),
            local: Mutex::new(vec![]),
            manual: Mutex::new(vec![]),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let shared = control.clone();
        let worker = std::thread::Builder::new()
            .name("bluefin-library-links".into())
            .spawn(move || {
                let mut store = Vault::open_library_links()?;
                let mut port = NativePort {
                    authorities: vec![],
                    control: Arc::downgrade(&shared),
                    owner: None,
                    cursor: 0,
                };
                loop {
                    if shared.stop.load(Ordering::Acquire) {
                        break;
                    }
                    let local_requests = std::mem::take(
                        &mut *shared
                            .local
                            .lock()
                            .map_err(|_| "The library consent queue stopped.")?,
                    );
                    for request in local_requests {
                        let removing = matches!(
                            &request.action,
                            LocalAction::RemoveSession { retired: false, .. }
                        );
                        let cancelling = match &request.action {
                            LocalAction::CancelScope { scope } => Some(scope.clone()),
                            _ => None,
                        };
                        let result = local(&mut store, request.action).and_then(|changed| {
                            if let Some(scope) = cancelling {
                                withdraw_scope(&mut store, &mut port, &scope)?;
                            }
                            if removing && changed {
                                let mut journal = saved(&store)?;
                                finish_removals(&mut store, &mut port, &mut journal)?;
                            }
                            Ok(changed)
                        });
                        let _ = request.reply.send(result);
                    }
                    let probes = std::mem::take(&mut *shared.storage.lock().map_err(|_| invalid())?);
                    if !probes.is_empty() {
                        // Read connected credentials from the protected journal on its
                        // owner thread. Never switch the visible library for discovery.
                        let mut hosts = Vec::new();
                        if let Ok(journal) = saved(&store) {
                            for mut session in journal.receivers.into_iter()
                                .filter(|r| r.state == ReceiveState::Connected)
                                .filter_map(|r| r.session)
                                .chain(crate::mesh::library_primary_session().ok())
                            {
                                if let Ok(host) = storage_host(&session) {
                                    hosts.push(host);
                                }
                                erase(&mut session);
                            }
                        }
                        for probe in probes { let _ = probe.send(hosts.clone()); }
                    }
                    let open_requests = std::mem::take(
                        &mut *shared
                            .open
                            .lock()
                            .map_err(|_| "The library source queue stopped.")?,
                    );
                    for request in open_requests {
                        let result = (|| {
                            let journal = saved(&store)?;
                            let session = match request.route_id {
                                Some(id) => journal
                                    .receivers
                                    .iter()
                                    .find(|receiver| {
                                        receiver.route.route_id == id
                                            && receiver.state == ReceiveState::Connected
                                    })
                                    .and_then(|receiver| receiver.session.clone())
                                    .ok_or_else(|| "This saved library is not ready.".to_owned())?,
                                None => crate::mesh::library_primary_session()?,
                            };
                            crate::mesh::library_open(session)
                        })();
                        let _ = request.reply.send(result);
                    }
                    let queued = std::mem::take(
                        &mut *shared
                            .manual
                            .lock()
                            .map_err(|_| "The library approval queue stopped.")?,
                    );
                    for request in queued {
                        let result = retain_manual(&mut store, request.approval);
                        let _ = request.reply.send(result);
                    }
                    let context = shared
                        .context
                        .lock()
                        .map_err(|_| "The library worker stopped.")?
                        .clone();
                    match advance(&mut store, &mut port, &context) {
                        Ok(view) => publish(view),
                        Err(error) => {
                            let mut view = status();
                            view.message = error;
                            publish(view);
                        }
                    }
                    let guard = shared
                        .context
                        .lock()
                        .map_err(|_| "The library worker stopped.")?;
                    if shared.stop.load(Ordering::Acquire) {
                        break;
                    }
                    let _ = shared
                        .wake
                        .wait_timeout(guard, std::time::Duration::from_secs(3))
                        .map_err(|_| "The library worker stopped.")?;
                }
                let seed = shared
                    .context
                    .lock()
                    .map_err(|_| "The library worker stopped.")?
                    .seed;
                port.call(
                    "meshLibraryLinkStop",
                    json!({"pairingSeed":hex(&seed)}),
                    None,
                )?;
                Ok(())
            })
            .map_err(|_| "The library connection worker could not start.")?;
        *CURRENT_CONTROL
            .get_or_init(|| Mutex::new(std::sync::Weak::new()))
            .lock()
            .map_err(|_| "The library source owner is unavailable.")? = Arc::downgrade(&control);
        self.control = Some(control);
        self.worker = Some(worker);
        Ok(())
    }
    async fn submit(&mut self, profile: &Profile, action: LocalAction) -> Result<bool> {
        self.update(profile)?;
        let control = self
            .control
            .as_ref()
            .ok_or("The library consent worker did not start.")?;
        let (reply, receipt) = std::sync::mpsc::sync_channel(1);
        {
            let mut queued = control
                .local
                .lock()
                .map_err(|_| "The library consent queue stopped.")?;
            if queued.len() >= 64 {
                return Err("Too many library consent operations are waiting.".into());
            }
            queued.push(LocalRequest { action, reply });
        }
        control.wake.notify_all();
        tokio::task::spawn_blocking(move || {
            receipt
                .recv_timeout(std::time::Duration::from_secs(45))
                .map_err(|_| {
                    "Library sharing is saved and will continue automatically.".to_owned()
                })?
        })
        .await
        .map_err(|_| "The library consent worker stopped.".to_owned())?
    }
    pub(crate) async fn sharing(
        &mut self,
        profile: &Profile,
        expected: [u8; 32],
        target: Option<Peer>,
        enabled: bool,
    ) -> Result<()> {
        if profile.mesh_paused || profile.pending.is_some() || profile.issue.is_some() {
            return Err("Finish the current device operation before changing sharing.".into());
        }
        let current = crate::mesh::library_authorizer().ok_or("Select a library first.")?;
        let owner = Authority {
            scope: current.scope(),
            route: current.route()?,
            credential: current.credential()?,
        };
        if scope_id(&owner.scope) != expected {
            return Err("The library changed. Review access again.".into());
        }
        let peers = match target {
            Some(peer) if profile.peers.contains(&peer) && enabled => vec![peer],
            Some(_) => return Err("This link is unavailable.".into()),
            None => profile.peers.clone(),
        };
        let installation = mesh_connect::native::DeviceIdentity::from_seed(profile.seed)
            .map_err(|_| invalid())?
            .listener_endpoint_id()
            .map_err(|_| invalid())?;
        self.submit(
            profile,
            LocalAction::Sharing {
                owner,
                installation,
                peers,
                automatic: target.is_none().then_some(enabled),
            },
        )
        .await?;
        Ok(())
    }
    pub(crate) async fn capture(
        &mut self,
        profile: &Profile,
        operation: [u8; 16],
        owner: Option<crate::mesh::LibraryAuthorizer>,
    ) -> Result<()> {
        let primary = owner
            .map(|owner| {
                Ok::<_, String>(Authority {
                    scope: owner.scope(),
                    route: owner.route()?,
                    credential: owner.credential()?,
                })
            })
            .transpose()?;
        let source_ids = status().libraries.into_iter().map(|(id, _)| id).collect();
        let installation = mesh_connect::native::DeviceIdentity::from_seed(profile.seed)
            .map_err(|_| invalid())?
            .listener_endpoint_id()
            .map_err(|_| invalid())?;
        self.submit(
            profile,
            LocalAction::CaptureMany {
                operation: crate::library_handoff::operation(operation),
                installation,
                primary,
                source_ids,
            },
        )
        .await?;
        Ok(())
    }
    pub(crate) async fn bind(
        &mut self,
        profile: &Profile,
        operation: [u8; 16],
        peer: Peer,
        provisional: Option<PeerRoute>,
    ) -> Result<()> {
        let installation = mesh_connect::native::DeviceIdentity::from_seed(profile.seed)
            .map_err(|_| invalid())?
            .listener_endpoint_id()
            .map_err(|_| invalid())?;
        self.submit(
            profile,
            LocalAction::Bind {
                operation: crate::library_handoff::operation(operation),
                installation,
                peer,
                provisional,
            },
        )
        .await?;
        Ok(())
    }
    pub(crate) async fn ready(
        &mut self,
        profile: &Profile,
        operation: [u8; 16],
        peer: Peer,
    ) -> Result<bool> {
        let installation = mesh_connect::native::DeviceIdentity::from_seed(profile.seed)
            .map_err(|_| invalid())?
            .listener_endpoint_id()
            .map_err(|_| invalid())?;
        self.submit(
            profile,
            LocalAction::Ready {
                operation: crate::library_handoff::operation(operation),
                installation,
                peer,
            },
        )
        .await
    }
    pub(crate) async fn approve_manual(
        &mut self,
        profile: &Profile,
        owner: &crate::mesh::LibraryAuthorizer,
        preview: &Value,
    ) -> Result<()> {
        let registration = preview["registrationId"]
            .as_str()
            .filter(|v| mesh_connect::library_link::valid_id(v))
            .ok_or_else(invalid)?;
        let recipient = preview["recipientFingerprint"]
            .as_str()
            .filter(|v| mesh_connect::library_link::valid_id(v))
            .ok_or_else(invalid)?;
        let approval = ManualApproval {
            route: owner.route()?,
            registration_id: registration.into(),
            recipient_fingerprint: recipient.into(),
            request_id: id()?,
            issuer_scope: owner.scope(),
            approved: false,
        };
        self.update(profile)?;
        let control = self
            .control
            .as_ref()
            .ok_or("The library approval worker did not start.")?;
        let (reply, receipt) = std::sync::mpsc::sync_channel(1);
        {
            let mut queued = control
                .manual
                .lock()
                .map_err(|_| "The library approval queue stopped.")?;
            if queued.len() >= 32 {
                return Err("Too many library approvals are waiting.".into());
            }
            queued.push(ManualRequest { approval, reply });
        }
        control.wake.notify_all();
        tokio::task::spawn_blocking(move || {
            receipt
                .recv_timeout(std::time::Duration::from_secs(45))
                .map_err(|_| {
                    "The library approval is queued. Bluefin will resume it automatically."
                        .to_owned()
                })?
        })
        .await
        .map_err(|_| "The library approval worker stopped.".to_owned())?
    }
    pub(crate) async fn shutdown(&mut self) -> Result<()> {
        if let Some(control) = self.control.take() {
            control.stop.store(true, Ordering::Release);
            control.wake.notify_all();
        }
        if let Some(worker) = self.worker.take() {
            tokio::task::spawn_blocking(move || {
                worker
                    .join()
                    .map_err(|_| "The library connection worker stopped.".to_owned())?
            })
            .await
            .map_err(|_| "The library connection close worker stopped.".to_owned())??;
        }
        Ok(())
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        if let Some(control) = &self.control {
            control.stop.store(true, Ordering::Release);
            control.wake.notify_all();
        }
    }
}

#[cfg(test)]
#[path = "desktop_library_links_tests.rs"]
mod tests;

fn source_control() -> Result<Arc<Control>> {
    CURRENT_CONTROL
        .get_or_init(|| Mutex::new(std::sync::Weak::new()))
        .lock()
        .map_err(|_| "The library source owner is unavailable.")?
        .upgrade()
        .ok_or_else(|| "Your saved libraries are still being restored.".into())
}
fn storage_host(session: &Value) -> Result<mesh_connect::account::SessionConnection> {
    let authority = authority_from_session(session)?;
    let mut fields = json!({"mesh":authority.credential, "relayAllowlist":crate::desktop_device_links::account_policy()?});
    let host = mesh_connect::account::SessionConnection::new(&fields);
    erase(&mut fields);
    host
}

#[cfg(not(target_os = "tvos"))]
pub(crate) fn storage_hosts() -> Vec<mesh_connect::account::SessionConnection> {
    let Ok(control) = source_control() else {return vec![]};
    let (reply, result) = std::sync::mpsc::sync_channel(1);
    if let Ok(mut queue) = control.storage.lock() {
        if !queue.is_empty() {return vec![];}
        queue.push(reply);
    } else {return vec![];}
    control.wake.notify_all();
    result.recv_timeout(std::time::Duration::from_millis(500)).unwrap_or_default()
}

/// Public source identifiers only. Session descriptors remain in the protected owner.
pub(crate) fn sources() -> Result<Value> {
    let selected = crate::mesh::library_authorizer()
        .map(|owner| owner.route())
        .transpose()?;
    let mut entries = vec![];
    if let Ok(mut primary) = crate::mesh::library_primary_session() {
        let original = authority_from_session(&primary);
        erase(&mut primary);
        let original = original?;
        entries.push(json!({"id":original.route.route_id,"label":"Original library",
            "current":selected.as_ref().is_some_and(|route| route.route_id == original.route.route_id)}));
    }
    let status = status();
    for (id, label) in status.libraries {
        if entries
            .iter()
            .any(|entry| entry["id"].as_str() == Some(id.as_str()))
        {
            continue;
        }
        entries.push(json!({"id":id,"label":label,
            "current":selected.as_ref().is_some_and(|route| route.route_id == id)}));
    }
    Ok(json!({"libraries":entries,"progress":status.message}))
}
pub(crate) async fn open_source_id(id: String) -> Result<crate::protocol::Session> {
    if !mesh_connect::library_link::valid_id(&id) {
        return Err(invalid());
    }
    let primary = if let Ok(mut session) = crate::mesh::library_primary_session() {
        let original = authority_from_session(&session);
        erase(&mut session);
        Some(original?.route.route_id.clone())
    } else {
        None
    };
    open_source(if primary.as_deref() == Some(&id) {
        None
    } else {
        Some(id)
    })
    .await
}
pub(crate) async fn open_source(route_id: Option<String>) -> Result<crate::protocol::Session> {
    if route_id
        .as_ref()
        .is_some_and(|id| !mesh_connect::library_link::valid_id(id))
    {
        return Err(invalid());
    }
    let control = source_control()?;
    let (reply, receipt) = std::sync::mpsc::sync_channel(1);
    {
        let mut queued = control
            .open
            .lock()
            .map_err(|_| "The library source queue stopped.")?;
        if !queued.is_empty() {
            return Err("A library is already opening.".into());
        }
        queued.push(OpenRequest { route_id, reply });
    }
    control.wake.notify_all();
    tokio::task::spawn_blocking(move || {
        receipt
            .recv_timeout(std::time::Duration::from_secs(90))
            .map_err(|_| "Your selected library is still connecting.".to_owned())?
    })
    .await
    .map_err(|_| "The library source worker stopped.".to_owned())?
}
pub(crate) fn remove_session(mesh: &Value, user: &str) -> Result<bool> {
    session_action(mesh, user, false)
}
pub(crate) fn retire_session(mesh: &Value, user: &str) -> Result<bool> {
    if source_control().is_err() {
        return Ok(false);
    }
    session_action(mesh, user, true)
}
fn session_action(mesh: &Value, user: &str, retired: bool) -> Result<bool> {
    let control = source_control()?;
    let session_id = mesh["sessionId"].as_str().ok_or_else(invalid)?.to_owned();
    let server: mesh_connect::ServerAddress =
        serde_json::from_value(mesh["serverAddress"].clone()).map_err(|_| invalid())?;
    let user = user.to_owned();
    let (reply, receipt) = std::sync::mpsc::sync_channel(1);
    control
        .local
        .lock()
        .map_err(|_| "The library consent queue stopped.")?
        .push(LocalRequest {
            action: LocalAction::RemoveSession {
                session_id,
                server,
                user,
                retired,
            },
            reply,
        });
    control.wake.notify_all();
    receipt
        .recv_timeout(std::time::Duration::from_secs(45))
        .map_err(|_| "Library removal is saved and will finish automatically.".to_owned())?
}

pub(crate) fn finish_scope_withdrawals(scope: String) -> Result<()> {
    let Ok(control) = source_control() else {
        return Ok(());
    };
    let (reply, receipt) = std::sync::mpsc::sync_channel(1);
    control
        .local
        .lock()
        .map_err(|_| "The library cleanup queue stopped.")?
        .push(LocalRequest {
            action: LocalAction::CancelScope { scope },
            reply,
        });
    control.wake.notify_all();
    receipt
        .recv_timeout(std::time::Duration::from_secs(90))
        .map_err(|_| {
            "Library removal is saved. Retry sign-out when cleanup finishes.".to_owned()
        })??;
    Ok(())
}
