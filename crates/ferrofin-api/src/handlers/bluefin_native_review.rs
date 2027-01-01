//! Separate native consent from a browser, API token or network route. The
//! installation keeps both the challenge and receipt. Clients get only a
//! comparison ID. A retry must reauthenticate and send the exact same request.
use super::{Service, now_ms, unavailable};
use crate::{
    ApiError, AppState,
    auth::{RequireAdmin, RequireAuth},
};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{FromRequestParts, MatchedPath, Request, State},
    http::{Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use bluefin_mesh_connect::{
    native::review::{Intent, Pending, Receipt},
    resource_grant::Scope,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Inbox(HashMap<Uuid, Entry>);
struct Entry {
    user: Uuid,
    action: &'static str,
    details: Value,
    intent: Intent,
    ticket: Pending,
    born: Instant,
    receipt: Option<Receipt>,
}

fn denied() -> ApiError {
    ApiError::Forbidden(
        "This change requires a current approval on the trusted Bluefin host.".into(),
    )
}

impl Inbox {
    fn expire(&mut self, now: u64) {
        self.0
            .retain(|_, e| e.born.elapsed() < Duration::from_secs(120) && e.ticket.current(now));
    }

    fn request(
        &mut self,
        service: &Service,
        user: Uuid,
        action: &'static str,
        details: Value,
        intent: Intent,
        now: u64,
    ) -> Result<Option<Uuid>, ApiError> {
        self.expire(now);
        if let Some((&id, entry)) = self.0.iter().find(|(_, e)| e.intent == intent) {
            if entry.receipt.is_none() {
                return Ok(Some(id));
            }
            let approved = self.0.remove(&id).ok_or_else(denied)?;
            approved
                .ticket
                .consume(
                    &service.identity,
                    intent,
                    approved.receipt.ok_or_else(denied)?,
                    now,
                )
                .map_err(|_| denied())?;
            return Ok(None);
        }
        if self.0.len() >= 64 || self.0.values().filter(|e| e.user == user).count() >= 8 {
            return Err(ApiError::Conflict(
                "Too many pending Bluefin approvals.".into(),
            ));
        }
        let id = Uuid::new_v4();
        let ticket = Pending::new(intent, now).map_err(|_| denied())?;
        self.0.insert(
            id,
            Entry {
                user,
                action,
                details,
                intent,
                ticket,
                born: Instant::now(),
                receipt: None,
            },
        );
        Ok(Some(id))
    }
}

impl Service {
    // Explicitly opt in at process launch. Never read instructions from
    // redirected stdin, write approvals to logs or open a listener.
    pub(super) fn review_console(self: &std::sync::Arc<Self>) -> Result<(), ApiError> {
        use std::io::{BufRead, IsTerminal, Read};
        if std::env::var_os("BLUEFIN_NATIVE_REVIEW_CONSOLE").as_deref()
            != Some(std::ffi::OsStr::new("1"))
        {
            return Ok(());
        }
        if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
            return Err(ApiError::ServiceUnavailable(
                "Native review needs an interactive terminal.".into(),
            ));
        }
        let handle = tokio::runtime::Handle::current();
        let weak = std::sync::Arc::downgrade(self);
        std::thread::Builder::new()
            .name("bluefin-native-review".into())
            .spawn(move || {
                eprintln!("Bluefin local review. Enter list, approve <id> or deny <id>.");
                let mut input = std::io::stdin().lock();
                loop {
                    let mut line = String::new();
                    if !matches!(input.by_ref().take(128).read_line(&mut line), Ok(1..=128))
                        || !line.ends_with('\n')
                    {
                        break;
                    }
                    let Some(service) = weak.upgrade() else { break };
                    let words: Vec<_> = line.split_whitespace().collect();
                    let result = match words.as_slice() {
                        ["list"] => handle.block_on(service.pending_reviews()),
                        [action @ ("approve" | "deny"), id] => match Uuid::parse_str(id) {
                            Ok(id) => {
                                handle.block_on(service.decide_review(id, *action == "approve"))
                            }
                            Err(_) => Err(denied()),
                        },
                        _ => Err(denied()),
                    };
                    match result {
                        Ok(reply) => eprintln!("{reply}"),
                        Err(_) => eprintln!("Invalid command or expired request."),
                    }
                }
            })
            .map_err(|_| unavailable())?;
        Ok(())
    }

    /// Invoke only on a trusted local control surface after checking OS ownership.
    pub(super) async fn pending_reviews(&self) -> Result<Value, ApiError> {
        let mut inbox = self.reviews.lock().await;
        inbox.expire(now_ms()?);
        Ok(Value::Array(
            inbox
                .0
                .iter()
                .map(|(id, e)| {
                    json!({
                        "id":id, "account":e.user, "action":e.action,
                        "details":e.details, "requestDigest":hex(&e.intent.resource), "approved":e.receipt.is_some(),
                    })
                })
                .collect(),
        ))
    }

    pub(super) async fn decide_review(&self, id: Uuid, approve: bool) -> Result<Value, ApiError> {
        let mut inbox = self.reviews.lock().await;
        let now = now_ms()?;
        inbox.expire(now);
        if approve {
            let entry = inbox.0.get_mut(&id).ok_or_else(denied)?;
            if entry.receipt.is_some() {
                return Err(denied());
            }
            entry.receipt = Some(
                entry
                    .ticket
                    .approve(&self.identity, now)
                    .map_err(|_| denied())?,
            );
        } else {
            inbox.0.remove(&id).ok_or_else(denied)?;
        }
        Ok(json!({"id":id,"approved":approve}))
    }
}

// Use the router's matched template, never a client-provided method override,
// platform string, peer label or network address. Keep reads and passkey
// authentication independent of approvals to grant new authority.
fn policy(method: &Method, template: &str) -> Option<(Scope, &'static str, bool)> {
    if *method == Method::DELETE && template == "/Devices" {
        return Some((Scope::DeviceRevoke, "Revoke linked devices", true));
    }
    if *method == Method::PUT && template == "/Bluefin/Accounts/Settings" {
        return Some((Scope::AccountAdmin, "Change account settings", true));
    }
    if *method != Method::POST {
        return None;
    }
    Some(match template {
        "/Bluefin/Accounts/Mesh/Invite" => (Scope::DeviceEnroll, "Issue an invitation", false),
        "/Bluefin/Accounts/Mesh/Requests/{id}/Approve" => {
            (Scope::AccountAdmin, "Approve signup", true)
        }
        "/Bluefin/Accounts/Mesh/Requests/{id}/Deny" => (Scope::AccountAdmin, "Deny signup", true),
        "/Bluefin/Accounts/Mesh/DeviceAccess/Approve" => {
            (Scope::LibraryShare, "Share library", false)
        }
        "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw" => {
            (Scope::DeviceRevoke, "Withdraw library access", false)
        }
        "/Bluefin/Connect/Devices/Scan" => (Scope::DeviceEnroll, "Pair using QR", true),
        "/Bluefin/Connect/Devices" => (Scope::AccountAdmin, "Manage paired devices", true),
        _ => return None,
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

// Display only canonical identifiers and closed choices. Never display
// untrusted labels, invitation strings, headers or free-form payloads.
fn details(template: &str, path: &str, body: &[u8]) -> Result<Value, ApiError> {
    if template.ends_with("/Scan") {
        return Ok(Value::Null);
    }
    if template.contains("/Requests/{id}/") {
        let id = path.split('/').rev().nth(1).ok_or_else(denied)?;
        return if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(json!({"request":id}))
        } else {
            Err(denied())
        };
    }
    if template == "/Bluefin/Accounts/Settings" {
        let settings: crate::handlers::bluefin_accounts::Settings =
            serde_json::from_slice(body).map_err(|_| denied())?;
        return Ok(json!(settings));
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| denied())?;
    let identifier = |name: &str| {
        value[name]
            .as_str()
            .filter(|s| s.len() <= 128 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
    };
    if template.ends_with("/Invite") {
        let intent =
            serde_json::from_value::<bluefin_mesh_connect::InviteIntent>(value["intent"].clone())
                .map_err(|_| denied())?;
        let fingerprint = match value["deviceRequest"].as_str() {
            Some(code) => Some(hex(&bluefin_mesh_connect::DeviceApprovalRequest::parse(
                code,
            )
            .map_err(|_| denied())?
            .recipient_fingerprint)),
            None => identifier("deviceFingerprint").map(str::to_owned),
        };
        return Ok(
            json!({"intent":intent,"account":identifier("accountId"),"recipient":fingerprint,
            "lifetimeSeconds":value["lifetimeSeconds"].as_u64().unwrap_or(600)}),
        );
    }
    if template.contains("/DeviceAccess/") {
        return Ok(
            json!({"registration":identifier("registrationId"),"folder":identifier("folderId"),"friendAccess":value["friendAccess"] == true,"recipient":identifier("recipientFingerprint")}),
        );
    }
    Ok(Value::Null)
}

fn digest(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for part in parts {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part);
    }
    h.finalize().into()
}

/// Applied inside authentication and network policy at the production router.
pub(crate) async fn enforce(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if !matches!(*req.method(), Method::POST | Method::PUT | Method::DELETE) {
        return Ok(next.run(req).await);
    }
    let template = req
        .extensions()
        .get::<MatchedPath>()
        .ok_or_else(denied)?
        .as_str();
    let Some((mut scope, mut action, admin)) = policy(req.method(), template) else {
        return Ok(next.run(req).await);
    };
    let removals = if req.method() == Method::DELETE {
        let targets = crate::handlers::devices::mesh_removals(req.uri())?;
        if targets.is_empty() {
            return Ok(next.run(req).await);
        }
        Some(targets)
    } else {
        None
    };
    let template = template.to_owned();
    let devices = template == "/Bluefin/Connect/Devices";
    let limit = if template == "/Bluefin/Connect/Devices/Scan" {
        8 * 1024 * 1024
    } else {
        bluefin_mesh_connect::protocol::DEVICE_CONTROL_MAX_BYTES
    };
    let (mut parts, body) = req.into_parts();
    let auth = if admin {
        RequireAdmin::from_request_parts(&mut parts, &state)
            .await?
            .0
    } else {
        RequireAuth::from_request_parts(&mut parts, &state).await?.0
    };
    let user = auth.user_id();
    if user.is_nil() || auth.is_api_key {
        return Err(denied());
    }
    let mut bytes = to_bytes(body, limit)
        .await
        .map_err(|_| ApiError::BadRequest("Invalid approval request.".into()))?;
    let mut summary = match removals {
        Some(targets) => json!({"devices":targets}),
        None => details(&template, parts.uri.path(), &bytes)?,
    };
    if template == "/Bluefin/Accounts/Mesh/DeviceAccess/Approve" {
        let (folder, approved_body) = state
            .mesh_accounts()
            .ok_or_else(unavailable)?
            .review_folder(user, &bytes)
            .await?;
        summary["folder"] = folder;
        if summary["friendAccess"] == true {
            action = "Share library with requests, playback transcoding, private storage and read-only invitations";
        }
        bytes = approved_body.into();
        parts.headers.remove(header::CONTENT_LENGTH);
    }
    if devices {
        use super::Command;
        use bluefin_mesh_connect::mesh_protocols::Command as Protocol;
        match serde_json::from_slice::<Command>(&bytes)
            .map_err(|_| ApiError::BadRequest("Invalid device request.".into()))?
        {
            Command::Status
            | Command::Protocols {
                command: Protocol::Refresh | Protocol::NetworkChanged,
            } => {
                return Ok(next
                    .run(Request::from_parts(parts, Body::from(bytes)))
                    .await);
            }
            Command::Issue { lifetime_seconds } => {
                summary = json!({"lifetimeSeconds":lifetime_seconds});
                scope = Scope::DeviceEnroll;
                action = "Issue a pairing code";
            }
            Command::Claim { .. } => {
                scope = Scope::DeviceEnroll;
                action = "Claim a pairing code";
            }
            Command::Remove { endpoint } => {
                summary = json!({"peer":hex(&endpoint)});
                scope = Scope::DeviceRevoke;
                action = "Remove a peer";
            }
            Command::Close => action = "Pause Connect",
            Command::Resume => action = "Resume Connect",
            Command::Protocols { command } => {
                action = match command {
                    Protocol::Pause => "Pause peer services",
                    Protocol::Resume => "Resume peer services",
                    Protocol::GroupCreate { .. } => "Create a peer group",
                    Protocol::GroupJoin { .. } => "Join a peer group",
                    Protocol::GroupLeave { .. } => "Leave a peer group",
                    Protocol::Notify { .. } => "Notify a group",
                    Protocol::Import { .. } => "Import a file",
                    Protocol::Share { peer, hash } => {
                        if [peer.as_str(), hash.as_str()]
                            .iter()
                            .all(|s| s.len() <= 128 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                        {
                            summary = json!({"peer":peer,"file":hash});
                        }
                        "Share a file"
                    }
                    Protocol::Receive { .. } => "Receive a file",
                    Protocol::Revoke { .. } => "Withdraw a file share",
                    Protocol::ClearReceived => "Clear received data",
                    Protocol::CancelReceive => "Cancel file receipt",
                    Protocol::Refresh | Protocol::NetworkChanged => return Err(denied()),
                }
            }
            Command::ClearExpired => action = "Clear expired invitations",
            Command::CancelPending => action = "Cancel pending links",
        }
    }
    let parent = parts
        .extensions
        .get::<crate::mesh_transport::GrantParent>()
        .map(|p| p.0.as_str())
        .unwrap_or_default();
    let token = auth.token.as_ref().map(|s| s.expose()).unwrap_or_default();
    if parent.is_empty() && token.is_empty() {
        return Err(denied());
    }
    let service = state.device_links().ok_or_else(unavailable)?;
    let intent = Intent {
        principal: digest(&[user.as_bytes(), &service.endpoint]),
        session: digest(&[token.as_bytes(), parent.as_bytes()]),
        scope,
        resource: digest(&[
            parts.method.as_str().as_bytes(),
            parts.uri.path().as_bytes(),
            parts.uri.query().unwrap_or_default().as_bytes(),
            &bytes,
        ]),
    };
    let pending =
        service
            .reviews
            .lock()
            .await
            .request(service, user, action, summary, intent, now_ms()?)?;
    if let Some(id) = pending {
        return Ok(prompt(id, action));
    }
    Ok(next
        .run(Request::from_parts(parts, Body::from(bytes)))
        .await)
}

fn prompt(id: Uuid, action: &'static str) -> Response {
    (
        StatusCode::PRECONDITION_REQUIRED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({
            "code":"native_approval_required",
            "id":id,
            "action":action,
            "maximumLifetimeSeconds":120
        })),
    )
        .into_response()
}

/// Managed web sign-in precedes any bearer. Call only after validating
/// WebAuthn, with the server's original ticket, account and target device.
pub(in crate::handlers) async fn pair_passkey(
    state: &AppState,
    user: Uuid,
    ticket: Uuid,
    device: &str,
    credential: &[u8],
    enroll: bool,
) -> Result<Option<Response>, ApiError> {
    let service = state.device_links().ok_or_else(unavailable)?;
    let action = if enroll {
        "Register a passkey and pair a device"
    } else {
        "Pair a device by passkey"
    };
    let intent = Intent {
        principal: digest(&[user.as_bytes(), &service.endpoint]),
        session: digest(&[
            b"bluefin/managed-pairing/v1",
            ticket.as_bytes(),
            device.as_bytes(),
        ]),
        scope: Scope::DeviceEnroll,
        resource: digest(&[action.as_bytes(), credential]),
    };
    let code = ticket.simple().to_string()[..6].to_ascii_uppercase();
    let summary = json!({"code":code, "deviceDigest":hex(&digest(&[device.as_bytes()]))});
    let pending =
        service
            .reviews
            .lock()
            .await
            .request(service, user, action, summary, intent, now_ms()?)?;
    Ok(pending.map(|id| prompt(id, action)))
}

#[test]
fn native_review_preserves_the_scope_and_admin_requirement_for_each_change() {
    use Scope::{AccountAdmin, DeviceEnroll, DeviceRevoke, LibraryShare};

    let check = |method: Method, path: &str, scope, admin| {
        assert_eq!(
            policy(&method, path).map(|(scope, _, admin)| (scope, admin)),
            Some((scope, admin)),
            "{method} {path}",
        );
    };
    check(Method::DELETE, "/Devices", DeviceRevoke, true);
    check(
        Method::PUT,
        "/Bluefin/Accounts/Settings",
        AccountAdmin,
        true,
    );
    check(Method::POST, "/Bluefin/Connect/Devices", AccountAdmin, true);
    check(
        Method::POST,
        "/Bluefin/Connect/Devices/Scan",
        DeviceEnroll,
        true,
    );
    for (resource, scope, admin) in [
        ("Invite", DeviceEnroll, false),
        ("Requests/{id}/Approve", AccountAdmin, true),
        ("Requests/{id}/Deny", AccountAdmin, true),
        ("DeviceAccess/Approve", LibraryShare, false),
        ("DeviceAccess/Withdraw", DeviceRevoke, false),
    ] {
        check(
            Method::POST,
            &format!("/Bluefin/Accounts/Mesh/{resource}"),
            scope,
            admin,
        );
    }
}
