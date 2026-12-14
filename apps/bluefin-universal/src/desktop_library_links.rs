//! App-owned handoff resumes from protected records while the Connect panel is closed.
use crate::{
    desktop_account_vault::{Store, Vault, erase},
    device_link_journal::{PeerRoute, Profile, hex},
    protocol::Result,
};
use mesh_connect::{
    device_link::Peer,
    library_link::{LibraryRoute, Registration, RegistrationNotice},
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
    pub message: String,
    pub codes: Vec<(String, String)>,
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
}
impl Default for Journal {
    fn default() -> Self {
        Self {
            version: 1,
            receivers: vec![],
            approvals: vec![],
            manual_approvals: vec![],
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
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Approval {
    notice: RegistrationNotice,
    request_id: String,
    issuer_scope: String,
    approved: bool,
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
struct Account {
    scope: String,
    route: LibraryRoute,
}
trait Port {
    fn installation(&mut self) -> Result<String>;
    fn exchange_cursor(&mut self) -> usize {
        0
    }
    fn current_account(&mut self) -> Result<Option<Account>>;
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
fn view(journal: &Journal, message: &str) -> View {
    View {
        message: message.into(),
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
fn advance<S: Store, P: Port>(store: &mut S, port: &mut P, context: &Context) -> Result<View> {
    let mut journal = saved(store)?;
    let pairing_seed = zeroize::Zeroizing::new(hex(&context.seed));
    if context.paused {
        port.call(
            "meshLibraryLinkStop",
            json!({"pairingSeed":pairing_seed.as_str()}),
            None,
        )?;
        return Ok(view(&journal, "Device connections are paused."));
    }
    if context.peers.is_empty()
        && journal.manual_approvals.is_empty()
        && journal.receivers.is_empty()
    {
        return Ok(view(&journal, ""));
    }
    let account = port.current_account()?;
    let routes = account
        .as_ref()
        .map(|a| vec![a.route.clone()])
        .unwrap_or_default();
    let notices: Vec<RegistrationNotice> = if context.peers.is_empty() {
        port.call(
            "meshLibraryLinkStop",
            json!({"pairingSeed":pairing_seed.as_str()}),
            None,
        )?;
        vec![]
    } else {
        port.call(
            "meshLibraryLinkListen",
            json!({"pairingSeed":pairing_seed.as_str(),"peers":context.peers,"routes":routes}),
            None,
        )?;
        let status = port.call(
            "meshLibraryLinkStatus",
            json!({"pairingSeed":pairing_seed.as_str()}),
            None,
        )?;
        serde_json::from_value(status["notices"].clone()).map_err(|_| invalid())?
    };
    if let Some(account) = &account {
        for at in 0..journal.manual_approvals.len() {
            let approval = journal.manual_approvals[at].clone();
            if approval.approved
                || approval.issuer_scope != account.scope
                || approval.route.route_id != account.route.route_id
            {
                continue;
            }
            port.call(
                "meshDeviceAccessApprove",
                json!({
                    "requestId":approval.request_id,"registrationId":approval.registration_id,
                    "recipientFingerprint":approval.recipient_fingerprint
                }),
                Some(&approval.issuer_scope),
            )?;
            journal.manual_approvals[at].approved = true;
            commit(store, &journal)?;
        }
        for notice in notices {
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
            if journal.approvals.len() >= 32 {
                return Err("There are too many saved connection approvals.".into());
            }
            journal.approvals.push(Approval {
                notice,
                request_id: id()?,
                issuer_scope: account.scope.clone(),
                approved: false,
            });
            commit(store, &journal)?;
        }
        for at in 0..journal.approvals.len() {
            let approval = journal.approvals[at].clone();
            if approval.issuer_scope != account.scope
                || approval.notice.route.route_id != account.route.route_id
                || !context.peers.contains(&approval.notice.peer)
            {
                continue;
            }
            if !approval.approved {
                port.call(
                    "meshDeviceAccessApprove",
                    json!({"requestId":approval.request_id,
                    "registrationId":approval.notice.registration_id,
                    "recipientFingerprint":approval.notice.recipient_fingerprint}),
                    Some(&approval.issuer_scope),
                )?;
                journal.approvals[at].approved = true;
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
                Some("expired") => receiver.state = ReceiveState::Expired,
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
            return Ok(view(
                &journal,
                "Library access is saved. Connecting to your library.",
            ));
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
        let registrations: Vec<Registration> = journal
            .receivers
            .iter()
            .filter(|r| r.peer == route.peer && r.state == ReceiveState::Pending)
            .filter_map(|r| {
                r.registration_id.as_ref().map(|id| Registration {
                    route_id: r.route.route_id.clone(),
                    request_id: r.request_id.clone(),
                    registration_id: id.clone(),
                })
            })
            .collect();
        let address = route
            .address(mesh_connect::library_link::SERVICE)
            .map_err(|_| invalid())?;
        let response=match port.call("meshLibraryLinkExchange",json!({"pairingSeed":pairing_seed.as_str(),
            "peer":route.peer,"peerAddress":address,"deviceSeed":enrollment.as_str(),"registrations":registrations}),None){
            Ok(response)=>response,Err(error)=>{exchange_error=Some(error);continue;}
        };
        let offered: Vec<LibraryRoute> =
            serde_json::from_value(response["routes"].clone()).map_err(|_| invalid())?;
        for offered in offered {
            offered.validate().map_err(|_| invalid())?;
            if journal
                .receivers
                .iter()
                .any(|r| r.route.route_id == offered.route_id)
                || account
                    .as_ref()
                    .is_some_and(|a| a.route.route_id == offered.route_id)
            {
                continue;
            }
            if journal.receivers.len() >= 16 {
                return Err("There are too many saved library connections.".into());
            }
            journal.receivers.push(Receiver {
                peer: route.peer,
                route: offered,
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
            commit(store, &journal)?; // before the first registration request
        }
    }
    let pending = journal
        .receivers
        .iter()
        .any(|r| matches!(r.state, ReceiveState::Pending | ReceiveState::Connecting));
    Ok(view(
        &journal,
        if pending {
            "Library access is saved. Bluefin will finish connecting automatically."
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
    ))
}

struct NativePort {
    owner: Option<crate::mesh::LibraryAuthorizer>,
    cursor: usize,
}
impl Port for NativePort {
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
    fn call(&mut self, operation: &str, mut fields: Value, scope: Option<&str>) -> Result<Value> {
        if let Some(scope) = scope {
            let owner = self
                .owner
                .as_ref()
                .filter(|owner| owner.scope() == scope)
                .ok_or("The approving library account changed.")?;
            return owner.call(operation, fields);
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
struct Control {
    context: Mutex<Context>,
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
            context: Mutex::new(context),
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
                    owner: None,
                    cursor: 0,
                };
                loop {
                    if shared.stop.load(Ordering::Acquire) {
                        break;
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
        self.control = Some(control);
        self.worker = Some(worker);
        Ok(())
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
