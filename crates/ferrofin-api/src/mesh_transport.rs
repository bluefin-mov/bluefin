//! Bridge the existing API/router over a live device-authenticated PQ channel.
//! No JSON field or HTTP header can construct the private transport origin.
use crate::{
    ApiError, AppState,
    handlers::bluefin_mesh_accounts::{MeshAuthorization, Service},
};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderName, HeaderValue, Method, Request, Uri, header},
};
use bluefin_mesh_connect::native::{PqcConnection, PqcEndpoint};
use bluefin_mesh_connect::protocol::{RESPONSE_CHUNK_BYTES as CHUNK, COMPACT_ACCEPT, FRAME_HEADER, PLAYBACK_HEADER, playback_message};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{Semaphore, watch},
    task::JoinSet,
};
use tower::ServiceExt;

#[path = "mesh_viewer.rs"]
mod mesh_viewer;

const MAX_CONTROL_BYTES: usize = 8 * 1024 * 1024;
const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
const MAX_CONNECTIONS: usize = 64;

/// Only this module constructs it from a completed inner TLS connection.
/// Mesh is conservatively remote even when a current UDP hop happens to be LAN.
#[derive(Clone, Debug)]
pub(crate) struct MeshOrigin {
    device_id: String,
    user_id: uuid::Uuid,
    remote_endpoint: String,
}
// Only the authenticated inner session can establish a delegation parent.
// A request body, forwarding peer or HTTP header cannot set this extension.
#[derive(Clone)]
pub(crate) struct GrantParent(pub(crate) String);

impl MeshOrigin {
    pub(crate) fn matches(&self, auth: &ferrofin_traits::options::AuthorizationInfo) -> bool {
        auth.is_authenticated && !auth.is_api_key && !self.user_id.is_nil()
            && auth.user_id() == self.user_id && auth.device_id.as_ref() == Some(&self.device_id)
    }

    pub(crate) fn remote_endpoint(&self) -> &str {
        &self.remote_endpoint
    }
}
/// Existing remote-IP rules cannot evaluate an opaque relayed origin, so a
/// configured IP filter fails closed. Account-specific remote access is also
/// checked by the account owner and ordinary API authorization.
pub(crate) fn require_network(state: &AppState) -> Result<(), ApiError> {
    if let Some(network) = &state.network {
        let network = network.read().map_err(|_| unavailable())?;
        let policy = network.configuration();
        if !policy.enable_remote_access
            || policy.remote_ip_filter.iter().any(|v| !v.trim().is_empty())
        {
            return Err(unavailable());
        }
    }
    Ok(())
}
fn unavailable() -> ApiError {
    ApiError::ServiceUnavailable(
        "Mesh access is unavailable under the current network policy.".into(),
    )
}
fn denied() -> ApiError {
    ApiError::Forbidden("This operation is unavailable through this mesh connection.".into())
}
fn malformed() -> ApiError {
    ApiError::BadRequest("Invalid mesh request.".into())
}
fn transport(_: bluefin_mesh_connect::Error) -> ApiError {
    unavailable()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "type")]
enum LanRequest {
    #[serde(rename = "lan_path_v1")]
    Offer {
        session_id: String,
        binding: [u8; 32],
        source: String,
        offer: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ControlEnvelope {
    version: u16,
    body: Control,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    #[serde(rename = "type")]
    kind: ControlKind,
    session_id: String,
    binding: [u8; 32],
    request: HttpRequest,
    #[serde(default)]
    playback: Option<crate::handlers::bluefin_mesh_accounts::managed_storage::PlaybackProof>,
}
#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ControlKind {
    Control,
    Media,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HttpRequest {
    method: String,
    path: String,
    #[serde(default)]
    headers: Vec<(String, String)>,
    #[serde(default)]
    body: Vec<u8>,
    #[serde(default)]
    json_body: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevokeEnvelope {
    version: u16,
    body: RevokeSession,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevokeSession {
    #[serde(rename = "type")]
    _kind: RevokeKind,
    session_id: String,
    request_id: [u8; 32],
    binding: [u8; 32],
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RevokeKind {
    RevokeSession,
}

/// Joined listener receipt, emitted only after endpoint and tasks stop.
#[derive(Debug)]
pub struct Receipt {
    /// Connection tasks joined before return, including failed or aborted handlers.
    pub joined_connections: u64,
    /// Whether the owned endpoint was closed before this receipt was returned.
    pub endpoint_closed: bool,
}

/// Runs the established account service and normal production router.
/// The composition root retains the identity file lease until this returns.
///
/// # Errors
/// Currently no errors are returned. Individual connection failures close that
/// connection, and all owned handlers are joined before the receipt is returned.
pub async fn run(
    endpoint: PqcEndpoint,
    state: AppState,
    app: Router,
    mut stop: watch::Receiver<bool>,
) -> Result<Receipt, ApiError> {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let mut jobs = JoinSet::new();
    let mut returns = JoinSet::new();
    if let Some(owner) = state.mesh_accounts().cloned() {
        owner.observe_listener(&endpoint);
        if !owner.receiver_only() {
            returns.spawn(owner.library_return_loop(state.clone(), stop.clone()));
        }
    }
    let mut joined = 0;
    loop {
        tokio::select! {
            biased;
            _=stop.changed()=>{break;}
            Some(_result)=jobs.join_next(),if !jobs.is_empty()=>{joined+=1;}
            accepted=endpoint.incoming()=>{
                let Ok(pending)=accepted else {if *stop.borrow(){break;}continue;};
                let Ok(permit)=slots.clone().try_acquire_owned()else{
                    pending.refuse();continue;
                };
                let state=state.clone();let app=app.clone();
                jobs.spawn(async move{
                    let _permit=permit;
                    let Ok(mut connection) = pending.authenticate().await else { return; };
                    // Bound each device connection lifetime independently from
                    // individual frame deadlines; a reconnect proves the key again.
                    let Some(owner) = state.mesh_accounts().cloned() else { return; };
                    let Some(device) = connection.peer_device() else { return; };
                    let peer = device.public_key().to_owned();
                    tokio::select! {
                        biased;
                        () = owner.wait_for_retirement(&peer, None) => {},
                        _ = tokio::time::timeout(Duration::from_hours(6), serve_connection(&mut connection, state, app)) => {},
                    }
                    connection.close().await;
                });
            }
        }
    }
    returns.shutdown().await;
    endpoint.close().await;
    let drain = async {
        while jobs.join_next().await.is_some() {
            joined += 1;
        }
    };
    if tokio::time::timeout(Duration::from_secs(5), drain)
        .await
        .is_err()
    {
        jobs.abort_all();
        while jobs.join_next().await.is_some() {
            joined += 1;
        }
    }
    Ok(Receipt {
        joined_connections: joined,
        endpoint_closed: true,
    })
}
async fn serve_connection(
    connection: &mut PqcConnection,
    state: AppState,
    app: Router,
) -> Result<(), ApiError> {
    let service = state.mesh_accounts().cloned().ok_or_else(unavailable)?;
    let peer = connection
        .peer_device()
        .ok_or_else(denied)?
        .public_key()
        .to_vec();
    service.authenticate_channel(connection).await?;
    let origin = format!("iroh:{}", connection.remote_endpoint());
    let mut changes = service.observe_revocations();
    let mut last_session: Option<String> = None;
    for _ in 0..4096 {
        require_network(&state)?;
        let request: Value = if let Some(session) = last_session.as_deref() {
            tokio::select! {
                biased;
                () = service.wait_for_retirement(&peer, Some((session, &mut changes))) => return Err(denied()),
                received = connection.receive() => received.map_err(transport)?,
            }
        } else {
            connection.receive().await.map_err(transport)?
        };
        let kind = request
            .get("body")
            .and_then(|v| v.get("type"))
            .and_then(Value::as_str);
        service.check_channel(kind)?;
        if kind == Some("lan_path_v1") {
            let request: bluefin_mesh_connect::protocol::Envelope<LanRequest> =
                serde_json::from_value(request).map_err(|_| malformed())?;
            request.require_version().map_err(|_| denied())?;
            let LanRequest::Offer { session_id, binding, source, offer } = request.body;
            if binding != connection.binding() || source != connection.remote_endpoint() {
                return Err(denied());
            }
            let admitted = service.authorization(&state, &peer, &session_id, &origin).await?;
            // The signaling stream owns the LAN socket for its entire lifetime.
            // Each application request still undergoes ordinary grant checks.
            let path = connection.serve_browser_path(&source, &offer);
            tokio::pin!(path);
            loop {
                tokio::select! {
                    () = service.wait_for_retirement(&peer, Some((&session_id, &mut changes))) => return Err(denied()),
                    result = &mut path => return result.map_err(transport),
                    _ = tokio::time::sleep(Duration::from_secs(15)) => {
                        require_network(&state)?;
                        service.authorize_stream_part(&peer, &session_id, &admitted).await?;
                    }
                }
            }
        } else if kind == Some("managed_storage") {
            use crate::handlers::bluefin_mesh_accounts::managed_storage;
            let request: bluefin_mesh_connect::protocol::Envelope<managed_storage::Command> =
                serde_json::from_value(request).map_err(|_| malformed())?;
            request.require_version().map_err(|_| denied())?;
            service.storage_command(&state,&peer,&origin,connection,request.body).await?;
        } else if kind == Some("remember_library") {
            use crate::handlers::bluefin_mesh_accounts::passkey_library::Registration;
            let request: bluefin_mesh_connect::protocol::Envelope<Registration> =
                serde_json::from_value(request).map_err(|_| malformed())?;
            if request.require_version().is_err() || request.body.binding != connection.binding() {
                return Err(denied());
            }
            let saved = service
                .remember_library(&state, &peer, request.body)
                .await
                .is_ok();
            connection.send(&saved).await.map_err(transport)?;
        } else if kind == Some("revoke_session") {
            let request: RevokeEnvelope =
                serde_json::from_value(request).map_err(|_| malformed())?;
            if request.version != 1 || request.body.binding != connection.binding() {
                return Err(denied());
            }
            if service.receiver_only() {
                service.authorization(&state, &peer, &request.body.session_id, &origin).await?;
            }
            let response = match service
                .revoke_session(
                    &state,
                    &peer,
                    &request.body.session_id,
                    request.body.request_id,
                )
                .await
            {
                Ok(response) => response,
                Err(error) => json!({"version":1,"body":{"type":"error",
                    "request_id":request.body.request_id,
                    "code":if matches!(error, ApiError::ServiceUnavailable(_)) {"retry_later"} else {"denied"}}}),
            };
            connection.send(&response).await.map_err(transport)?;
        } else if matches!(kind, Some("control" | "media")) {
            let request: ControlEnvelope =
                serde_json::from_value(request).map_err(|_| malformed())?;
            if request.version != 1 || request.body.binding != connection.binding() {
                return Err(denied());
            }
            let session_id = request.body.session_id.clone();
            tokio::select! {
                biased;
                () = service.wait_for_retirement(&peer, Some((&session_id, &mut changes))) => return Err(denied()),
                result = forward(connection, &state, &service, &peer, &origin, &app, request.body) => result?,
            }
            last_session = Some(session_id);
        } else {
            let native_options = kind == Some("passkey_options");
            let request_id = request
                .get("body")
                .and_then(|v| v.get("request_id"))
                .cloned()
                .unwrap_or_else(|| json!(vec![0u8; 32]));
            let response = match service.handle(&state, &peer, request).await {
                Ok(value) => value,
                Err(error) => {
                    let code = match error {
                        ApiError::NotFound(_) if native_options => "native_unavailable",
                        ApiError::Conflict(_) => "used",
                        ApiError::ServiceUnavailable(_) => "retry_later",
                        ApiError::BadRequest(_) => "invalid",
                        _ => "denied",
                    };
                    json!({"version":1,"body":{"type":"error","request_id":request_id,"code":code}})
                }
            };
            connection.send(&response).await.map_err(transport)?;
        }
    }
    Ok(())
}
fn credential_name(value: &str) -> bool {
    let key: String = value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect();
    matches!(
        key.as_str(),
        "accesstoken"
            | "refreshtoken"
            | "apikey"
            | "apitoken"
            | "password"
            | "secret"
            | "deviceseed"
            | "authorization"
    )
}

fn exact_binary_resource(segments: &[&str]) -> bool {
    fn digest(value: &str) -> bool {
        value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
    match segments {
        ["sports", "api", "v1", "logos", asset] => digest(asset),
        ["bluefin", "karaoke", item, revision, "stems", role] => {
            uuid::Uuid::parse_str(item).is_ok_and(|id| !id.is_nil())
                && digest(revision)
                && matches!(*role, "accompaniment" | "lead-vocal")
        }
        _ => false,
    }
}
fn exact_tv_media_resource(uri: &Uri) -> bool {
    // Unlike the legacy media routes, this capability has one canonical spelling.
    // Do not use the lowercased, empty-segment-filtered route projection below.
    let Some(tail) = uri.path().strip_prefix("/Bluefin/TV/v1/media/") else {
        return false;
    };
    let Some((grant, resource)) = tail.split_once('/') else {
        return false;
    };
    uri.query().is_none()
        && grant.len() == 64
        && grant
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && resource
            .parse::<u32>()
            .is_ok_and(|id| id.to_string() == resource)
}
fn validate_request(input: &HttpRequest, media: bool) -> Result<(Method, Uri), ApiError> {
    if input.method.len() > 12 || input.path.len() > 8192 || input.headers.len() > 32 {
        return Err(malformed());
    }
    let method = Method::from_bytes(input.method.as_bytes()).map_err(|_| malformed())?;
    if !matches!(
        method,
        Method::GET | Method::HEAD | Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return Err(denied());
    }
    let uri: Uri = input.path.parse().map_err(|_| malformed())?;
    if uri.scheme().is_some()
        || uri.authority().is_some()
        || !uri.path().starts_with('/')
        || uri.path().starts_with("//")
        || uri.path().contains(['\\', '%'])
        || uri.path().split('/').any(|p| p == "." || p == "..")
    {
        return Err(malformed());
    }
    let body_limit = if method == Method::PUT && uri.path() == "/sports/api/v1/preferences" {
        bluefin_contract::sports::MAX_BODY_BYTES
    } else if method == Method::POST
        && input.path == bluefin_mesh_connect::protocol::DEVICE_CONTROL_PATH
    {
        bluefin_mesh_connect::protocol::DEVICE_CONTROL_MAX_BYTES
    } else {
        8192
    };
    if input.body.len() > body_limit {
        return Err(malformed());
    }
    if let Some(value) = &input.json_body
        && (!((method == Method::PUT && uri.path() == "/sports/api/v1/preferences")
            || (method == Method::POST
                && input.path == bluefin_mesh_connect::protocol::DEVICE_CONTROL_PATH))
            || !input.body.is_empty()
            || !value.is_object()
            || serde_json::to_vec(value).map_err(|_| malformed())?.len() > body_limit)
    {
        return Err(malformed());
    }
    let lower = uri.path().to_ascii_lowercase();
    let segments: Vec<_> = lower.split('/').filter(|s| !s.is_empty()).collect();
    if segments.iter().any(|s| {
        s.contains("authenticate")
            || s.contains("password")
            || s.contains("passkey")
            || matches!(
                *s,
                "quickconnect" | "apikeys" | "apikey" | "tokens" | "auth"
            )
    }) || lower.starts_with("/startup/")
    {
        return Err(denied());
    }
    if let Some(query) = uri.query()
        && url::form_urlencoded::parse(query.as_bytes()).any(|(k, _)| credential_name(&k))
    {
        return Err(denied());
    }
    if media
        && (!matches!(method, Method::GET | Method::HEAD)
            || !(matches!(
                segments.first().copied(),
                Some("videos" | "audio" | "items" | "livetv")
            ) || exact_binary_resource(&segments)
                || exact_tv_media_resource(&uri)))
    {
        return Err(denied());
    }
    Ok((method, uri))
}
// Older native releases express Automatic as a fixed 80 Mbit/s ceiling.
// Apply a startup budget only to that specific request, never an explicit
// quality, a capability check, or a request from an unrelated player.
fn apply_automatic_quality(
    input: &mut HttpRequest,
    _relay: bool,
    _rtt_ms: u64,
    estimate: Option<u64>,
    loss: bool,
) {
    let Some(mut value) = input
        .json_body
        .clone()
        .or_else(|| serde_json::from_slice(&input.body).ok())
    else {
        return;
    };
    if value["IsPlayback"] != true
        || value["MaxStreamingBitrate"] != 80_000_000
        || value["DeviceProfile"]["MaxStreamingBitrate"] != 80_000_000
        || !matches!(
            value["DeviceProfile"]["Name"].as_str(),
            Some("Bluefin Apple conservative SDR" | "Bluefin native asset-probed playback")
        )
    {
        return;
    }
    // Relay and RTT describe the current route, not its sustainable bandwidth.
    // Iroh may upgrade a relay-first connection immediately after this request.
    // Avoid locking playback into a low-quality transcode before any measurement
    // exists. Keep headroom when the controller supplies a positive bit/s estimate.
    let Some(rate) = estimate.filter(|rate| *rate > 0) else {
        return;
    };
    let cap = (rate.saturating_mul(if loss { 5 } else { 7 }) / 10).clamp(1, 80_000_000);
    value["MaxStreamingBitrate"] = json!(cap);
    value["DeviceProfile"]["MaxStreamingBitrate"] = json!(cap);
    if input.json_body.is_some() {
        input.json_body = Some(value);
    } else if let Ok(bytes) = serde_json::to_vec(&value) {
        input.body = bytes;
    }
}

fn forwarded_request(
    input: HttpRequest,
    method: Method,
    uri: &Uri,
    authorization: &MeshAuthorization,
    origin: &str,
) -> Result<Request<Body>, ApiError> {
    let body = if let Some(value) = input.json_body {
        serde_json::to_vec(&value).map_err(|_| malformed())?
    } else {
        input.body
    };
    let mut request = Request::builder()
        .method(method)
        .uri(uri.clone())
        .body(Body::from(body))
        .map_err(|_| malformed())?;
    for (name, value) in input.headers {
        let lower = name.to_ascii_lowercase();
        if !(matches!(
            lower.as_str(),
            "accept"
                | "content-type"
                | "range"
                | "if-range"
                | "if-none-match"
                | "if-modified-since"
                | "accept-language"
        ) || (lower == "if-match"
            && request.method() == Method::PUT
            && uri.path() == "/sports/api/v1/preferences"))
        {
            return Err(denied());
        }
        if value.len() > 4096 {
            return Err(malformed());
        }
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| malformed())?;
        let value = HeaderValue::from_str(&value).map_err(|_| malformed())?;
        request.headers_mut().append(name, value);
    }
    if !authorization
        .token
        .expose()
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(denied());
    }
    request.headers_mut().insert(header::AUTHORIZATION,
        HeaderValue::from_str(&format!("MediaBrowser Token=\"{}\", Client=\"Bluefin\", Version=\"1\", Device=\"Bluefin\", DeviceId=\"{}\"",
            authorization.token.expose(), authorization.device_id)).map_err(|_|denied())?);
    request.headers_mut().insert(
        header::HOST,
        HeaderValue::from_static("mesh-connect.invalid"),
    );
    // Forwarded-* and claimed ConnectInfo are never imported from the client.
    request.extensions_mut().insert(MeshOrigin {
        device_id: authorization.device_id.clone(),
        user_id: authorization.viewer.map_or(authorization.library_user, |viewer| viewer.user),
        remote_endpoint: origin.into(),
    });
    request
        .extensions_mut()
        .insert(crate::forwarded_headers::Transport::Tls);
    Ok(request)
}

/// Tests use the same admission and internal request construction as the live
/// PQ bridge. Production callers cannot manufacture a transport origin here.
#[cfg(test)]
pub(crate) fn forwarded_test_request(
    method: &str,
    path: &str,
    body: Vec<u8>,
    authorization: &MeshAuthorization,
    origin: &str,
    media: bool,
) -> Result<Request<Body>, ApiError> {
    let input = HttpRequest {
        method: method.into(),
        path: path.into(),
        headers: vec![],
        body,
        json_body: None,
    };
    let (method, uri) = validate_request(&input, media)?;
    forwarded_request(input, method, &uri, authorization, origin)
}

async fn sanitized_response_body(
    response: axum::response::Response,
    content_type: &str,
    manifest: bool,
    secret: &str,
    device_control: bool,
) -> Result<Vec<u8>, ApiError> {
    let cap = if manifest {
        MAX_MANIFEST_BYTES
    } else if device_control {
        bluefin_mesh_connect::protocol::DEVICE_CONTROL_RESPONSE_MAX_BYTES
    } else {
        MAX_CONTROL_BYTES
    };
    let bytes = tokio::time::timeout(Duration::from_secs(30), to_bytes(response.into_body(), cap))
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;
    let bytes = if content_type.contains("json") {
        let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| denied())?;
        sanitize_json(&mut value, secret)?;
        serde_json::to_vec(&value).map_err(|_| denied())?
    } else if manifest {
        sanitize_manifest(&bytes, secret)?
    } else {
        if memchr::memmem::find(&bytes, secret.as_bytes()).is_some() {
            return Err(denied());
        }
        bytes.to_vec()
    };
    Ok(bytes)
}

// Ordinary account authorization still runs after this narrower grant.
// Only catalog reads, existing files and direct-play negotiation pass. GET
// by itself is insufficient: opening a tuner or HLS transcoder consumes work.
fn read_only_request(input: &mut HttpRequest, method: &Method, uri: &Uri) -> Result<(), ApiError> {
    let path = uri.path().to_ascii_lowercase();
    let parts: Vec<_> = path[1..].split('/').collect();
    let id = |value: &str| uuid::Uuid::parse_str(value).is_ok();
    if let ["items", item, "playbackinfo"] = parts.as_slice()
        && id(item) && method == Method::POST && uri.query().is_none()
    {
        let mut body: Value = serde_json::from_slice(&input.body).map_err(|_| malformed())?;
        let fields = body.as_object_mut().ok_or_else(malformed)?;
        fields.retain(|key, _| matches!(key.as_str(), "UserId" | "DeviceProfile" | "StartTimeTicks"
            | "AudioStreamIndex" | "SubtitleStreamIndex"));
        for (key, flag) in [("EnableDirectPlay", true), ("EnableDirectStream", false),
            ("EnableTranscoding", false), ("AutoOpenLiveStream", false), ("IsPlayback", false)] {
            fields.insert(key.into(), Value::Bool(flag));
        }
        input.body = serde_json::to_vec(&body).map_err(|_| malformed())?;
        return Ok(());
    }
    if !matches!(*method, Method::GET | Method::HEAD) || !input.body.is_empty() || input.json_body.is_some() {
        return Err(denied());
    }
    let allowed = match parts.as_slice() {
        ["users", "me"] | ["system", "info", "public"] | ["bluefin", "capabilities"] | ["bluefin","connect","storage"]
        | ["bluefin", "home", "recommendations"] | ["movies", "recommendations"]
        | ["items"] | ["items", "latest" | "resume" | "counts"] | ["shows", "nextup"]
        | ["genres" | "artists" | "persons" | "musicgenres" | "studios" | "years" | "userviews"]
        | ["livetv", "channels" | "programs" | "guideinfo"] => true,
        ["users", user, "views" | "items"] => id(user),
        ["users", user, "items", item] => id(user) && (id(item) || matches!(*item,"latest" | "resume")),
        ["items", item] | ["items", item, "similar" | "images" | "ancestors" | "specialfeatures"]
        | ["shows", item, "episodes" | "seasons"] | ["playlists", item, "items"]
        | ["items", item, "images", _] | ["items", item, "images", _, _] => id(item),
        ["videos" | "audio", item, "stream"] if id(item) => {
            let mut direct = false;
            for (key, value) in url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes()) {
                match key.as_ref() {
                    "Static" if value == "true" && !direct => direct = true,
                    "MediaSourceId" | "PlaySessionId" | "Tag" => (),
                    _ => return Err(denied()),
                }
            }
            direct
        }
        _ => false,
    };
    if allowed { Ok(()) } else { Err(denied()) }
}

#[test]
fn indirect_library_is_read_only_even_when_the_transport_is_direct() {
    let id = "11111111111141118111111111111111";
    for (method, path, allowed) in [
        ("GET", "/Items?Limit=12".into(), true),
        ("GET", format!("/Items/{id}/Download"), false),
        ("GET", "/Bluefin/Accounts/Mesh/DeviceAccess/Preview".into(), false),
        ("POST", "/Bluefin/Accounts/Mesh/DeviceAccess/Approve".into(), false),
        ("GET", format!("/Videos/{id}/stream?Static=true"), true),
        ("GET", format!("/Audio/{id}/stream?Static=true&Static=false"), false),
        ("GET", format!("/Videos/{id}/master.m3u8"), false),
        ("GET", format!("/Videos/{id}/main.m3u8"), false),
        ("GET", format!("/Videos/{id}/hls1/main/1.ts"), false),
        ("GET", format!("/Audio/{id}/stream.mp3"), false),
        ("GET", "/Bluefin/Discovery/Requests/movie/1".into(), false),
        ("GET", "/Bluefin/Connect/Devices".into(), false),
        ("POST", "/Bluefin/Discovery/Requests".into(), false),
        ("POST", "/LiveTv/Timers".into(), false),
        ("DELETE", format!("/Items/{id}"), false),
        ("POST", format!("/Items/{id}/PlaybackInfo"), true),
    ] {
        let mut input = HttpRequest {method:method.into(), path, headers:vec![],
            body: if method=="POST" { br#"{"EnableTranscoding":true,"AutoOpenLiveStream":true}"#.to_vec() } else {vec![]}, json_body:None};
        let (verb, uri) = validate_request(&input, false).unwrap();
        assert_eq!(read_only_request(&mut input, &verb, &uri).is_ok(), allowed);
        if allowed && method=="POST" {
            let body: Value = serde_json::from_slice(&input.body).unwrap();
            assert_eq!(body["EnableTranscoding"],false);
            assert_eq!(body["AutoOpenLiveStream"],false);
        }
    }
}

/// Limit the additional permission to VOD playback. The router still checks
/// the selected account, item visibility, codecs and transcoding policy.
fn playback_operation(method: &Method, uri: &Uri) -> bool {
    let path = uri.path().to_ascii_lowercase();
    let parts: Vec<_> = path[1..].split('/').collect();
    let id = |s: &str| uuid::Uuid::parse_str(s).is_ok();
    match (method, parts.as_slice()) {
        (&Method::POST, ["items", item, "playbackinfo"]) => id(item) && uri.query().is_none(),
        (&Method::POST, ["sessions","playing"] | ["sessions","playing","progress" | "stopped"]) =>
            uri.query().is_none(),
        (&Method::GET | &Method::HEAD, ["videos", item, "master.m3u8" | "main.m3u8"])
        | (&Method::GET | &Method::HEAD, ["audio", item, "stream" | "stream.mp3"]) => id(item),
        (&Method::GET | &Method::HEAD, ["videos", item, "hls1","main", file]) => id(item)
            && file.strip_suffix(".ts").is_some_and(|s| s.parse::<u32>().is_ok()),
        (&Method::DELETE, ["videos", "activeencodings"]) => {
            let query = url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
                .collect::<Vec<_>>();
            query.len() == 2 && query.iter().any(|(k,v)| k == "playSessionId" && id(v))
                && query.iter().any(|(k,v)| k == "deviceId" && id(v))
        }
        _ => false,
    }
}

fn compact_catalog(bytes: Vec<u8>) -> (Vec<u8>, &'static str) {
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;
    if bytes.len() >= 1024 {
        let mut writer = ZlibEncoder::new(Vec::new(), Compression::fast());
        if writer.write_all(&bytes).is_ok()
            && let Ok(smaller) = writer.finish()
            && smaller.len() < bytes.len()
        {
            return (smaller, "zlib-v1");
        }
    }
    (bytes, "binary-v1")
}

// Opt-in, numeric timings only. Drop also covers cancelled decoder requests.
// The measured policy interval includes the network gate and durable SQL.
#[derive(Default)]
struct MediaTiming {
    records: usize,
    bytes: usize,
    borrowed: usize,
    policy: Duration,
    send: Duration,
    complete: bool,
}

impl Drop for MediaTiming {
    fn drop(&mut self) {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(),
            "bluefin-media-server records={} delivered={} borrowed={} policy_us={} send_us={} complete={}",
            self.records, self.bytes, self.borrowed, self.policy.as_micros(),
            self.send.as_micros(), self.complete);
    }
}

// Check every byte and every possible cross-body match before sending.
// Retain the final needle.len()-1 bytes. Only the first record needs to
// join the preceding overlap. The rest borrows the original HTTP body.
#[derive(Default)]
struct MediaWindow {
    pending: Vec<u8>,
    joined: Vec<u8>,
}

impl MediaWindow {
    fn records<'a>(
        &'a mut self,
        guard: &memchr::memmem::Finder<'_>,
        data: &'a [u8],
    ) -> Option<[&'a [u8]; 2]> {
        let overlap = guard.needle().len().checked_sub(1)?;
        let previous = self.pending.len();
        let send = previous.checked_add(data.len())?.saturating_sub(overlap);
        self.joined.clear();
        if previous > 0 {
            self.joined.extend_from_slice(&self.pending);
            self.joined.extend_from_slice(&data[..data.len().min(overlap)]);
            if guard.find(&self.joined).is_some() { return None; }
        }
        if guard.find(data).is_some() { return None; }

        let head = if previous == 0 { 0 } else { send.min(CHUNK.max(previous)) };
        if head > self.joined.len() {
            self.joined.extend_from_slice(&data[self.joined.len() - previous..head - previous]);
        }
        let consumed = send.saturating_sub(previous);
        let direct = &data[head.saturating_sub(previous)..consumed];
        self.pending.drain(..send.min(previous));
        self.pending.extend_from_slice(&data[consumed..]);
        debug_assert!(self.pending.len() <= overlap);
        Some([&self.joined[..head], direct])
    }
}

async fn forward(
    connection: &mut PqcConnection,
    state: &AppState,
    service: &Service,
    peer: &[u8],
    origin: &str,
    app: &Router,
    mut control: Control,
) -> Result<(), ApiError> {
    require_network(state)?;
    let authorization = service
        .authorization(state, peer, &control.session_id, origin)
        .await?;
    let (method, uri) = validate_request(&control.request, control.kind == ControlKind::Media)?;
    let binary = control.request.headers.iter().any(|(k,v)| k == "accept" && v == COMPACT_ACCEPT);
    if binary {
        control.request.headers.retain(|(k,v)| k != "accept" || v != COMPACT_ACCEPT);
    }
    let limited = service.library_read_only(&control.session_id).await?;
    // Resource and storage settings can expand playback. They never turn
    // a library handoff into unrestricted access to the account router.
    let personal = authorization.viewer.is_some_and(|v| v.personal(&method, &uri));
    let read_only = limited && !personal;
    if authorization.scope.shared() && !limited && !personal && !playback_operation(&method, &uri) {
        read_only_request(&mut control.request, &method, &uri)?;
    }
    let advertise = binary && control.kind == ControlKind::Control && method == Method::GET;
    let pin = if read_only && (advertise || control.playback.is_some()) {
        service.playback_pin(&control.session_id).await
    } else { None };
    if read_only {
        let friend_playback = authorization
            .viewer
            .is_some_and(|v| v.transcode(&method, &uri));
        let signed = if let Some(proof) = &control.playback {
            if !playback_operation(&method, &uri) || !proof.verifies(
                pin.as_deref().ok_or_else(denied)?,
                &playback_message(&control.binding, &control.session_id,
                    &control.request.method, &control.request.path, &control.request.body),
            ) { return Err(denied()); }
            true
        } else { false };
        if !signed && !friend_playback {
            read_only_request(&mut control.request, &method, &uri)?;
        } else if uri.path().to_ascii_lowercase().ends_with("/playbackinfo") {
            let mut body: Value = serde_json::from_slice(&control.request.body).map_err(|_| malformed())?;
            let fields = body.as_object_mut().ok_or_else(malformed)?;
            fields.insert("AutoOpenLiveStream".into(), Value::Bool(false));
            control.request.body = serde_json::to_vec(&body).map_err(|_| malformed())?;
        }
    }
    let catalog = binary && method == Method::GET && control.kind == ControlKind::Control
        && matches!(uri.path().split('/').nth(1), Some("Items" | "Users" | "UserViews" |
            "Shows" | "Movies" | "Genres" | "Artists" | "MusicGenres" | "Studios" | "Years" | "LiveTv"));
    if method == Method::POST
        && uri.path().starts_with("/Items/")
        && uri.path().ends_with("/PlaybackInfo")
    {
        if let Some((relay, rtt, estimate, loss)) = connection.playback_path() {
            apply_automatic_quality(&mut control.request, relay, rtt, estimate, loss);
        }
    }
    let uri = match authorization.viewer {
        Some(viewer) => {
            viewer
                .check_items(state, &uri, &control.request.body)
                .await?;
            viewer.route(&mut control.request, &uri)?
        }
        None => uri,
    };
    let mut request = forwarded_request(control.request, method, &uri, &authorization, origin)?;
    request.extensions_mut().insert(GrantParent(control.session_id.clone()));
    let response = app
        .clone()
        .oneshot(request)
        .await
        .unwrap_or_else(|never| match never {});
    let status = response.status().as_u16();
    if response.status().is_redirection() {
        return Err(denied());
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut headers = public_headers(response.headers());
    if headers
        .iter()
        .any(|(_, value)| value.contains(authorization.token.expose()))
    {
        return Err(denied());
    }
    if advertise {
        headers.push(("x-bluefin-lan-path".into(), "1".into()));
    }
    if advertise && pin.is_some() {
        headers.push((PLAYBACK_HEADER.into(), "1".into()));
    }
    let manifest =
        uri.path().to_ascii_lowercase().ends_with(".m3u8") || content_type.contains("mpegurl");
    let buffered =
        control.kind == ControlKind::Control || manifest || content_type.contains("json");
    if buffered {
        let bytes = sanitized_response_body(
            response,
            &content_type,
            manifest,
            authorization.token.expose(),
            control.kind == ControlKind::Control
                && uri.path() == bluefin_mesh_connect::protocol::DEVICE_CONTROL_PATH,
        )
        .await?;
        let bytes = if status == 200 && uri.path().eq_ignore_ascii_case("/Users/Me")
            && let Some(viewer) = authorization.viewer {
            viewer.me(&bytes)?
        } else { bytes };
        let (bytes, mode) = if catalog && status == 200 && content_type.contains("json") {
            compact_catalog(bytes)
        } else { (bytes, "binary-v1") };
        if binary { headers.push((FRAME_HEADER.into(), mode.into())); }
        headers.retain(|(k, _)| k != "content-length");
        headers.push(("content-length".into(), bytes.len().to_string()));
        connection.send(&json!({"version":1,"body":{"type":"response_head","status":status,"headers":headers}})).await.map_err(transport)?;
        for chunk in bytes.chunks(CHUNK) {
            require_network(state)?;
            service
                .authorize_stream_part(peer, &control.session_id, &authorization)
                .await?;
            connection
                .send_response_part(binary, Some(chunk))
                .await
                .map_err(transport)?;
        }
    } else {
        if binary { headers.push((FRAME_HEADER.into(), "binary-v1".into())); }
        connection.send(&json!({"version":1,"body":{"type":"response_head","status":status,"headers":headers}})).await.map_err(transport)?;
        let secret = authorization.token.expose().as_bytes();
        // Precompute the byte search once per response. Keep the overlap
        // until the following chunk rules out a match crossing a boundary.
        let guard = memchr::memmem::Finder::new(secret);
        let mut window = MediaWindow::default();
        let mut stream = response.into_body().into_data_stream();
        let mut timing = (binary && uri.path().starts_with("/Videos/")
            && std::env::var_os("BLUEFIN_PROFILE_RECORDS").is_some())
            .then(MediaTiming::default);
        loop {
            let next = tokio::time::timeout(Duration::from_secs(30), stream.next())
                .await
                .map_err(|_| unavailable())?;
            let data = next.transpose().map_err(|_| unavailable())?;
            // EOF releases only the already checked overlap. Both paths run
            // the same current authorization and write for each 8 KiB.
            let records = match &data {
                Some(body) => window.records(&guard, body).ok_or_else(denied)?,
                None => [window.pending.as_slice(), &[]],
            };
            for record in records.into_iter().flat_map(|slice| slice.chunks(CHUNK)) {
                let before = timing.as_ref().map(|_| std::time::Instant::now());
                require_network(state)?;
                service
                    .authorize_stream_part(peer, &control.session_id, &authorization)
                    .await?;
                let authorized = before.map(|_| std::time::Instant::now());
                connection
                    .send_response_part(binary, Some(record))
                    .await
                    .map_err(transport)?;
                if let (Some(stats), Some(start), Some(ready)) = (&mut timing, before, authorized) {
                    stats.policy += ready.duration_since(start);
                    stats.send += ready.elapsed();
                    stats.records += 1;
                    stats.bytes += record.len();
                    if data.as_ref().is_some_and(|body| body.as_ptr_range().contains(&record.as_ptr())) {
                        stats.borrowed += record.len();
                    }
                }
            }
            if data.is_none() { break; }
        }
        if let Some(stats) = &mut timing { stats.complete = true; }
    }
    connection
        .send_response_part(binary, None)
        .await
        .map_err(transport)
}
fn public_headers(input: &axum::http::HeaderMap) -> Vec<(String, String)> {
    input
        .iter()
        .filter_map(|(k, v)| {
            matches!(
                k.as_str(),
                "content-type"
                    | "content-length"
                    | "content-range"
                    | "accept-ranges"
                    | "etag"
                    | "last-modified"
                    | "cache-control"
                    | "expires"
                    | "vary"
            )
            .then(|| {
                v.to_str()
                    .ok()
                    .filter(|v| v.len() <= 4096)
                    .map(|v| (k.to_string(), v.to_owned()))
            })
            .flatten()
        })
        .take(32)
        .collect()
}
fn sanitize_json(value: &mut Value, secret: &str) -> Result<(), ApiError> {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if credential_name(k) {
                    return Err(denied());
                }
                sanitize_json(v, secret)?;
            }
        }
        Value::Array(items) => {
            for v in items {
                sanitize_json(v, secret)?;
            }
        }
        Value::String(s) if s.contains(secret) => {
            *s = clean_url(s, secret)?;
        }
        _ => {}
    }
    Ok(())
}
fn clean_url(text: &str, secret: &str) -> Result<String, ApiError> {
    if !text.contains(secret) {
        return Ok(text.to_owned());
    }
    // Preserve relative media paths: resolving against a synthetic origin would
    // change a playlist-relative segment into a root-relative request.
    let (without_fragment, fragment) = text
        .split_once('#')
        .map_or((text, None), |(a, b)| (a, Some(b)));
    let (path, query) = without_fragment.split_once('?').ok_or_else(denied)?;
    let pairs: Vec<_> = url::form_urlencoded::parse(query.as_bytes())
        .filter(|(key, _)| !credential_name(key))
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    let mut out = path.to_owned();
    if !pairs.is_empty() {
        out.push('?');
        out.push_str(
            &url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(pairs)
                .finish(),
        );
    }
    if let Some(fragment) = fragment {
        out.push('#');
        out.push_str(fragment);
    }
    if out.contains(secret) {
        return Err(denied());
    }
    Ok(out)
}
fn sanitize_manifest(bytes: &[u8], secret: &str) -> Result<Vec<u8>, ApiError> {
    let text = std::str::from_utf8(bytes).map_err(|_| denied())?;
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let mut line = line.to_owned();
        if !line.starts_with('#') {
            line = clean_url(&line, secret)?;
        } else if let Some(start) = line.find("URI=\"") {
            let start = start + 5;
            let end = line[start..].find('"').ok_or_else(denied)? + start;
            let url = clean_url(&line[start..end], secret)?;
            line.replace_range(start..end, &url);
        }
        if line.contains(secret) {
            return Err(denied());
        }
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owner_playback_is_narrower_than_a_resource_grant() {
        let id = uuid::Uuid::new_v4();
        for (method, path, allowed) in [
            ("POST", format!("/Items/{id}/PlaybackInfo"), true),
            ("GET", format!("/Videos/{id}/hls1/main/34.ts?runtimeTicks=0"), true),
            ("GET", format!("/Videos/{id}/hls1/main/oops.ts"), false),
            ("POST", "/Sessions/Playing/Progress".into(), true),
            ("DELETE", format!("/Videos/ActiveEncodings?deviceId={id}&playSessionId={id}"), true),
            ("DELETE", "/Videos/ActiveEncodings".into(), false),
            ("DELETE", format!("/Items/{id}"), false),
            ("GET", format!("/Items/{id}/Download"), false),
            ("POST", "/LiveTv/Timers".into(), false),
            ("POST", "/Bluefin/Connect/Devices".into(), false),
        ] {
            assert_eq!(playback_operation(&method.parse().unwrap(), &path.parse().unwrap()), allowed);
        }
    }

    #[test]
    fn catalog_compression_skips_short_replies_and_round_trips_lists() {
        use std::io::Read;
        let small = b"{}".to_vec();
        assert_eq!(compact_catalog(small.clone()), (small, "binary-v1"));
        let raw = br#"{"Name":"Relay Fixture","Type":"Episode"}"#.repeat(1024);
        let (compressed, mode) = compact_catalog(raw.clone());
        assert_eq!(mode, "zlib-v1");
        let mut decoded = Vec::new();
        flate2::read::ZlibDecoder::new(&compressed[..]).read_to_end(&mut decoded).unwrap();
        assert_eq!(raw, decoded);
    }

    #[test]
    fn mesh_playback_budgets_automatic_quality_only() {
        for (relay, rtt, estimate, loss, original, expected) in [
            (false, 4, None, false, 80_000_000, 80_000_000),
            (true, 140, None, false, 80_000_000, 80_000_000),
            (false, 70, None, false, 80_000_000, 80_000_000),
            (true, 140, None, true, 80_000_000, 80_000_000),
            (true, 10, None, false, 80_000_000, 80_000_000),
            (false, 140, Some(0), true, 80_000_000, 80_000_000),
            (false, 4, Some(100_000), false, 80_000_000, 70_000),
            (false, 4, Some(400_000_000), false, 80_000_000, 80_000_000),
            (true, 10, Some(1_000_000), false, 80_000_000, 700_000),
            (true, 10, Some(2_000_000), true, 80_000_000, 1_000_000),
            (true, 140, None, true, 200_000_000, 200_000_000),
            (true, 140, None, true, 3_000_000, 3_000_000),
        ] {
            for (structured, name) in [
                (false, "Bluefin native asset-probed playback"),
                (true, "Bluefin native asset-probed playback"),
                (false, "Bluefin Apple conservative SDR"),
                (true, "Bluefin Apple conservative SDR"),
            ] {
                let profile = json!({"IsPlayback":true,"MaxStreamingBitrate":original,
                    "DeviceProfile":{"Name":name,"MaxStreamingBitrate":original}});
                let mut input = HttpRequest {
                    method: "POST".into(),
                    path: "/Items/a/PlaybackInfo".into(),
                    headers: vec![],
                    body: if structured {
                        vec![]
                    } else {
                        serde_json::to_vec(&profile).unwrap()
                    },
                    json_body: structured.then_some(profile),
                };
                apply_automatic_quality(&mut input, relay, rtt, estimate, loss);
                let value = input
                    .json_body
                    .unwrap_or_else(|| serde_json::from_slice(&input.body).unwrap());
                assert_eq!(value["MaxStreamingBitrate"], expected);
                assert_eq!(value["DeviceProfile"]["MaxStreamingBitrate"], expected);
            }
        }
    }
    #[test]
    fn mesh_automatic_quality_preserves_unrecognized_and_manual_requests() {
        for profile in [
            json!({"IsPlayback":false,"MaxStreamingBitrate":80_000_000,
                "DeviceProfile":{"Name":"Bluefin native asset-probed playback","MaxStreamingBitrate":80_000_000}}),
            json!({"IsPlayback":true,"MaxStreamingBitrate":80_000_000,
                "DeviceProfile":{"Name":"Other player","MaxStreamingBitrate":80_000_000}}),
            json!({"IsPlayback":true,"MaxStreamingBitrate":80_000_000,
                "DeviceProfile":{"Name":"Bluefin native asset-probed playback","MaxStreamingBitrate":3_000_000}}),
            json!({"IsPlayback":true,"MaxStreamingBitrate":3_000_000,
                "DeviceProfile":{"Name":"Bluefin native asset-probed playback","MaxStreamingBitrate":80_000_000}}),
        ] {
            for structured in [false, true] {
                let mut input = HttpRequest {
                    method: "POST".into(),
                    path: "/Items/a/PlaybackInfo".into(),
                    headers: vec![],
                    body: if structured { vec![] } else { serde_json::to_vec(&profile).unwrap() },
                    json_body: structured.then_some(profile.clone()),
                };
                apply_automatic_quality(&mut input, true, 140, Some(1_000_000), true);
                let value = input.json_body.unwrap_or_else(|| serde_json::from_slice(&input.body).unwrap());
                assert_eq!(value, profile);
            }
        }
    }
    #[test]
    fn tv_media_admission_requires_the_exact_read_only_capability_route() {
        let grant = "a1".repeat(32);
        for resource in ["0", "1", "4294967295"] {
            for method in ["GET", "HEAD"] {
                let request = HttpRequest {
                    method: method.into(),
                    path: format!("/Bluefin/TV/v1/media/{grant}/{resource}"),
                    headers: vec![],
                    body: vec![],
                    json_body: None,
                };
                assert!(validate_request(&request, true).is_ok());
            }
        }
        for path in [
            format!("/bluefin/tv/v1/media/{grant}/0"),
            format!("/Bluefin/TV/v1/media/{}/0", grant.to_uppercase()),
            format!("/Bluefin/TV/v1/media//{grant}/0"),
            format!("/Bluefin/TV/v1/media/{grant}/0/"),
            format!("/Bluefin/TV/v1/media/{grant}/00"),
            format!("/Bluefin/TV/v1/media/{grant}/+1"),
            format!("/Bluefin/TV/v1/media/{grant}/-1"),
            format!("/Bluefin/TV/v1/media/{grant}/4294967296"),
            format!("/Bluefin/TV/v1/media/{grant}/0?part=1"),
            format!("/Bluefin/TV/v1/media/{grant}/0?"),
            format!("/Bluefin/TV/v1/media/{grant}/%30"),
            format!("/Bluefin/TV/v1/media/{grant}/../0"),
            format!("/Bluefin/TV/v1/media/{grant}/https://other.example"),
            "/Bluefin/TV/v1/leases".into(),
            "/Bluefin/TV/v1".into(),
        ] {
            let request = HttpRequest {
                method: "GET".into(),
                path,
                headers: vec![],
                body: vec![],
                json_body: None,
            };
            assert!(
                validate_request(&request, true).is_err(),
                "{}",
                request.path
            );
        }
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            let request = HttpRequest {
                method: method.into(),
                path: format!("/Bluefin/TV/v1/media/{grant}/0"),
                headers: vec![],
                body: vec![],
                json_body: None,
            };
            assert!(validate_request(&request, true).is_err());
        }
    }
    #[test]
    fn installation_import_allowance_is_exact_bounded_and_control_only() {
        use base64_022::{Engine as _, engine::general_purpose::STANDARD};
        use bluefin_mesh_connect::protocol::{DEVICE_CONTROL_MAX_BYTES, DEVICE_CONTROL_PATH};
        let value = json!({"action":"protocols","command":{"action":"import","label":"Owned sample","data":STANDARD.encode(vec![1;32*1024])}});
        let mut request = HttpRequest {
            method: "POST".into(),
            path: DEVICE_CONTROL_PATH.into(),
            headers: vec![],
            body: vec![],
            json_body: Some(value),
        };
        assert!(validate_request(&request, false).is_ok());
        assert!(validate_request(&request, true).is_err());
        for path in [
            "/Bluefin/Connect/Devices/",
            "/Bluefin/Connect/Devices?admin=true",
            "/Items",
        ] {
            request.path = path.into();
            assert!(validate_request(&request, false).is_err());
        }
        request.path = DEVICE_CONTROL_PATH.into();
        request.method = "PUT".into();
        assert!(validate_request(&request, false).is_err());
        request.method = "POST".into();
        request.body.push(1);
        assert!(validate_request(&request, false).is_err());
        request.body.clear();
        request.json_body = Some(json!({"value":"a".repeat(DEVICE_CONTROL_MAX_BYTES)}));
        assert!(validate_request(&request, false).is_err());
    }
    #[test]
    fn claimed_http_origin_and_credential_routes_are_rejected() {
        for path in [
            "/Users/AuthenticateByName",
            "/Auth/Keys",
            "/QuickConnect/Connect",
            "/u%73ers/Authenticate",
            "//remote/path",
            "https://remote/path",
            "/Items?api_key=x",
        ] {
            let request = HttpRequest {
                method: "GET".into(),
                path: path.into(),
                headers: vec![],
                body: vec![],
                json_body: None,
            };
            assert!(validate_request(&request, false).is_err(), "{path}");
        }
    }
    #[test]
    fn mesh_media_window_preserves_all_bytes_and_withholds_matches_across_records() {
        let token = b"fixture-boundary";
        let guard = memchr::memmem::Finder::new(token);
        let mut window = MediaWindow::default();
        assert!(window.records(&memchr::memmem::Finder::new(b""), b"anything").is_none());
        let data = vec![0xfe; 8 * CHUNK];
        let [first, rest] = window.records(&guard, &data).unwrap();
        assert!(first.is_empty());
        assert_eq!(rest.as_ptr(), data.as_ptr());
        let [first, rest] = window.records(&guard, &data).unwrap();
        assert_eq!(first.len(), CHUNK);
        assert_eq!(rest.len(), 7 * CHUNK);
        assert!(data.as_ptr_range().contains(&rest.as_ptr()));
        for split in 0..=token.len() {
            let mut window = MediaWindow::default();
            let mut first = vec![0xff; CHUNK - split];
            first.extend_from_slice(&token[..split]);
            let result = window.records(&guard, &first);
            if split == token.len() {
                assert!(result.is_none());
                continue;
            }
            assert!(result.unwrap().into_iter().flatten().all(|&b| b == 0xff));
            assert!(window.records(&guard, &token[split..]).is_none());
        }
        let clean = [b"fixture-boundar".repeat(1200), vec![0, 0xff]].concat();
        for step in [1, 7, CHUNK - 1, CHUNK, CHUNK + 1, 8 * CHUNK] {
            let mut window = MediaWindow::default();
            let mut output = Vec::new();
            for piece in clean.chunks(step) {
                for record in window.records(&guard, piece).unwrap().into_iter().flat_map(|s| s.chunks(CHUNK)) {
                    assert!(record.len() <= CHUNK);
                    output.extend_from_slice(record);
                }
                assert!(window.pending.len() < token.len());
            }
            output.extend(window.pending);
            assert_eq!(output, clean);
        }
    }
    #[test]
    fn playback_urls_are_credential_free_and_bearer_fields_fail_closed() {
        let mut value =
            json!({"DirectStreamUrl":"/Videos/item/stream?api_key=private-bearer&static=true"});
        sanitize_json(&mut value, "private-bearer").unwrap();
        assert_eq!(value["DirectStreamUrl"], "/Videos/item/stream?static=true");
        let mut bearer = json!({"AccessToken":"private-bearer"});
        assert!(sanitize_json(&mut bearer, "private-bearer").is_err());
        let playlist=b"#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key?api_key=private-bearer\"\nsegment.ts?api_key=private-bearer\n";
        let out =
            String::from_utf8(sanitize_manifest(playlist, "private-bearer").unwrap()).unwrap();
        assert!(!out.contains("private-bearer"));
        assert!(!out.contains("api_key"));
        assert!(out.contains("URI=\"key\""));
        assert!(out.ends_with("segment.ts\n"));
    }
    #[test]
    fn binary_sing_and_sports_paths_remain_narrow_and_read_only() {
        let revision = "a".repeat(64);
        for path in [
            format!("/sports/api/v1/logos/{revision}"),
            format!(
                "/Bluefin/Karaoke/00000000000000000000000000000001/{revision}/Stems/accompaniment"
            ),
            format!(
                "/Bluefin/Karaoke/00000000000000000000000000000001/{revision}/Stems/lead-vocal"
            ),
        ] {
            let mut request = HttpRequest {
                method: "GET".into(),
                path,
                headers: vec![],
                body: vec![],
                json_body: None,
            };
            assert!(validate_request(&request, true).is_ok());
            request.method = "POST".into();
            assert!(validate_request(&request, true).is_err());
        }
        for path in [
            "/sports/api/v1/preferences".to_owned(),
            "/sports/api/v1/logos/../secret".into(),
            "/sports/api/v1/logos/https://other.example/a".into(),
            format!(
                "/Bluefin/Karaoke/00000000000000000000000000000000/{revision}/Stems/accompaniment"
            ),
            format!("/Bluefin/Karaoke/00000000000000000000000000000001/{revision}/Stems/other"),
            format!("/Bluefin/Karaoke/00000000000000000000000000000001/{revision}/Preparation"),
        ] {
            let request = HttpRequest {
                method: "GET".into(),
                path,
                headers: vec![],
                body: vec![],
                json_body: None,
            };
            assert!(validate_request(&request, true).is_err());
        }
    }
    #[test]
    fn large_preference_body_allowance_does_not_apply_to_other_routes_or_methods() {
        let mut request = HttpRequest {
            method: "PUT".into(),
            path: "/sports/api/v1/preferences".into(),
            headers: vec![],
            body: vec![b' '; 60_000],
            json_body: None,
        };
        assert!(validate_request(&request, false).is_ok());
        request.body.push(b' ');
        assert!(validate_request(&request, false).is_err());
        request.body.truncate(8193);
        request.method = "POST".into();
        assert!(validate_request(&request, false).is_err());
        request.method = "PUT".into();
        request.path = "/Users/Me".into();
        assert!(validate_request(&request, false).is_err());
    }

    #[test]
    fn compact_json_body_is_only_admitted_for_account_sports_preferences() {
        let mut request = HttpRequest {
            method: "PUT".into(),
            path: "/sports/api/v1/preferences".into(),
            headers: vec![],
            body: vec![],
            json_body: Some(json!({"teams":["nhl:1"],"schema":1})),
        };
        assert!(validate_request(&request, false).is_ok());
        request.body = vec![b'x'];
        assert!(validate_request(&request, false).is_err());
        request.body.clear();
        request.path = "/Users/Me".into();
        assert!(validate_request(&request, false).is_err());
        request.path = "/sports/api/v1/preferences".into();
        request.method = "POST".into();
        assert!(validate_request(&request, false).is_err());
        request.method = "PUT".into();
        request.json_body = Some(json!({"value":"a".repeat(60_000)}));
        assert!(validate_request(&request, false).is_err());
    }
}
