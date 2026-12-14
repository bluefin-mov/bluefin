//! Durable account-device access mailbox. The receiver contacts the NAS using
//! its own account key; an authorizer never forwards a bearer or private key.
use super::{Result, err, mesh_connection, text};
use crate::protocol::{DeviceAccessStatus, Envelope, Request, Response};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn invalid() -> String {
    err("The saved library connection request is invalid.")
}
fn id(v: &Value, key: &str) -> Result<[u8; 32]> {
    let id = mesh_connection::bytes32(text(v, key)?)?;
    if id == [0; 32] {
        return Err(invalid());
    }
    Ok(id)
}
fn fingerprint(identity: &crate::native::DeviceIdentity) -> String {
    mesh_connection::hex(&Sha256::digest(identity.public_key()))
}

pub(super) fn session_prepare(v: &Value) -> Result<Value> {
    let identity = mesh_connection::identity(v)?;
    let server = mesh_connection::address(&v["serverAddress"])?;
    let session = &v["session"];
    let returned = mesh_connection::address(&session["server"])?;
    if session["kind"] != "session"
        || session["authentication"] != "mldsa65-device"
        || returned.identity() != server.identity()
    {
        return Err(invalid());
    }
    id(session, "id")?;
    id(v, "revokeRequestId")?;
    let user = text(session, "userId")?;
    if user.len() > 128
        || !user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(invalid());
    }
    // A paired route is also bound to its original account. A response must not
    // silently substitute another account on the same pinned server.
    if v.get("userId")
        .and_then(Value::as_str)
        .is_some_and(|expected| expected != user)
    {
        return Err(invalid());
    }
    let origin = text(session, "apiOrigin")?;
    let parsed = url::Url::parse(origin).map_err(|_| invalid())?;
    if parsed.scheme() != "https"
        || parsed.domain().is_none()
        || parsed.origin().ascii_serialization() != origin
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(invalid());
    }
    let saved = json!({"deviceSeed":v["deviceSeed"],"deviceId":format!("mesh-{}", fingerprint(&identity)),
        "sessionId":session["id"],"userId":user,"apiOrigin":origin,
        "serverAddress":server,"serverIdentity":server.identity(),"revokeRequestId":v["revokeRequestId"]});
    mesh_connection::Config::validate(&json!({"mesh":saved,"relayAllowlist":v["relayAllowlist"]}))?;
    Ok(saved)
}

pub(super) fn call(v: &Value, operation: &str) -> Result<Value> {
    if operation == "meshDeviceAccessWithdraw" {
        return mesh_connection::withdraw_library_access(v);
    }
    if operation == "meshDeviceAccessSessionPrepare" {
        return session_prepare(v);
    }
    if matches!(
        operation,
        "meshDeviceAccessApprove" | "meshDeviceAccessPreview"
    ) {
        let config = mesh_connection::Config::from_request(v)?;
        let (path, body) = if matches!(
            operation,
            "meshDeviceAccessApprove" | "meshDeviceAccessWithdraw"
        ) {
            id(v, "requestId")?;
            id(v, "registrationId")?;
            id(v, "recipientFingerprint")?;
            (
                if operation == "meshDeviceAccessWithdraw" {
                    "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw"
                } else {
                    "/Bluefin/Accounts/Mesh/DeviceAccess/Approve"
                },
                json!({
                "requestId":v["requestId"],"registrationId":v["registrationId"],
                "recipientFingerprint":v["recipientFingerprint"]}),
            )
        } else {
            let code = crate::library_link::normalize_short_code(text(v, "shortCode")?)
                .map_err(|_| invalid())?;
            (
                "/Bluefin/Accounts/Mesh/DeviceAccess/Preview",
                json!({"shortCode":code}),
            )
        };
        let url = config.origin.join(path).map_err(|_| invalid())?;
        return mesh_connection::request(v, "POST", &url, Some(body));
    }
    let identity = mesh_connection::identity(v)?;
    let server = mesh_connection::address(&v["serverAddress"])?;
    let request_id = id(v, "requestId")?;
    let request = match operation {
        "meshDeviceAccessRegister" => Request::DeviceAccessRegister {
            request_id,
            device_label: text(v, "deviceLabel")?.to_owned(),
        },
        "meshDeviceAccessResolve" => Request::DeviceAccessResolve {
            request_id,
            registration_id: id(v, "registrationId")?,
        },
        _ => return Err(invalid()),
    };
    request.validate().map_err(|_| invalid())?;
    let message = serde_json::to_value(Envelope::new(request)).map_err(|_| invalid())?;
    let response = mesh_connection::runtime()?
        .block_on(mesh_connection::exchange(v, &identity, &server, &message))?;
    let response: Envelope<Response> = serde_json::from_value(response).map_err(|_| invalid())?;
    response.require_version().map_err(|_| invalid())?;
    match response.body {
        Response::DeviceAccessRegistered {
            request_id: returned,
            registration_id,
            short_code,
            expires_at_unix_ms,
        } if operation == "meshDeviceAccessRegister"
            && returned == request_id
            && registration_id != [0; 32] =>
        {
            let short_code =
                crate::library_link::normalize_short_code(&short_code).map_err(|_| invalid())?;
            Ok(json!({"kind":"registered","requestId":v["requestId"],
                "registrationId":mesh_connection::hex(&registration_id),
                "shortCode":format!("{}-{}", &short_code[..4], &short_code[4..]),
                "expiresAtUnixMs":expires_at_unix_ms,"recipientFingerprint":fingerprint(&identity),
                "serverAddress":server}))
        }
        Response::DeviceAccessState {
            request_id: returned,
            state,
            session,
        } if operation == "meshDeviceAccessResolve" && returned == request_id => {
            if (state == DeviceAccessStatus::Approved) != session.is_some() {
                return Err(invalid());
            }
            if let Some(session) = &session {
                let mut preparation = v.clone();
                preparation["session"] = session.clone();
                // Validation only: callers commit their own revocation ID before adoption.
                preparation["revokeRequestId"] = v["requestId"].clone();
                session_prepare(&preparation)?;
            }
            Ok(
                json!({"kind":state,"requestId":v["requestId"],"registrationId":v["registrationId"],
                "session":session,"serverAddress":server}),
            )
        }
        Response::Error { .. } => Err(err(
            "The library could not complete this saved connection request.",
        )),
        _ => Err(invalid()),
    }
}
