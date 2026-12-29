//! Opt-in storage over the existing authenticated Connect channel.
//! The operator pins a passkey verifier locally. No remote first-claim,
//! arbitrary paths, URLs, peer-supplied account IDs, or LAN control port.
use super::*;
use bluefin_mesh_connect::native::PqcConnection;
use std::{
    fs,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
};
#[path = "bluefin_storage_capacity.rs"]
mod capacity;

const BLOCK: u64 = 1_048_604; // AES-GCM media block including nonce and tag
const MAX_FILES: usize = 128;
const MAX_SAFE_BYTES: u64 = 9_007_199_254_740_991;
const UNLIMITED: u64 = u64::MAX;

// Only an explicit operator policy can remove the limit. Missing, malformed
// or out-of-range numeric values must not turn a capped host into an open one.
fn read_quota<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    match Value::deserialize(d)? {
        Value::String(v) if v == "unlimited" => Ok(UNLIMITED),
        v => v.as_u64().filter(|n| (BLOCK..=MAX_SAFE_BYTES).contains(n))
            .ok_or_else(|| serde::de::Error::custom("invalid download quota")),
    }
}

fn quota_value(n: u64) -> Option<u64> {
    (n != UNLIMITED).then_some(n)
}

static WRITER: Mutex<()> = Mutex::const_new(());
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Command {
    #[serde(rename = "type")]
    _kind: String,
    binding: [u8; 32],
    session: String,
    command: String,
    key: Vec<u8>,
    signature: Vec<u8>,
    length: usize,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    Account {},
    Capacity {},
    Copies { after: Uuid },
    Status {},
    Resources {
        device: Option<String>,
        enabled: bool,
    },
    OwnedResources {
        enabled: bool,
    },
    Limit {
        bytes: u64,
    },
    Enroll {
        device: String,
        enabled: bool,
    },
    Start {
        id: Uuid,
    },
    Append {
        id: Uuid,
        part: u32,
    },
    Finish {
        id: Uuid,
        bytes: u64,
    },
    Index {
        id: Uuid,
    },
    Read {
        id: Uuid,
        part: u32,
    },
    Delete {
        id: Uuid,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    account: Uuid,
    verifier: String,
    #[serde(deserialize_with = "read_quota")]
    quota: u64,
}

fn viewer_space(user: Uuid) -> String {
    hex(&Sha256::new().chain_update(b"bluefin/storage/viewer/1").chain_update(user.as_bytes()).finalize())
}

impl Policy {
    fn load() -> Result<(Self, PathBuf), ApiError> {
        let root = PathBuf::from(std::env::var_os("BLUEFIN_MANAGED_STORAGE").ok_or_else(failed)?);
        if !root.is_absolute() || !root.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(failed());
        }
        let p: Self = serde_json::from_slice(&fs::read(root.join("policy.json")).map_err(storage)?)
            .map_err(storage)?;
        if !id_valid(&p.verifier)
            || p.account.is_nil()
        {
            return Err(failed());
        }
        Ok((p, root))
    }
}
#[cfg(test)]
fn proof(r: &Command, policy: &Policy) -> bool {
    storage_signature(r) && hex(&digest(&r.key)) == policy.verifier
}
fn storage_signature(r: &Command) -> bool {
    if r.key.len() != 1952 {
        return false;
    }
    let message = format!(
        "bluefin/storage/1\n{}\n{}\n{}\n{}",
        hex(&r.binding),
        r.session,
        r.length,
        r.command
    );
    verify_device_signature(&r.key, message.as_bytes(), &r.signature).is_ok()
}
/// Opt-in only for an operator-pinned passkey on the same library account.
/// A peer introduction or a stored public verifier cannot confer this right.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlaybackProof {
    key: Vec<u8>,
    signature: Vec<u8>,
}

impl PlaybackProof {
    pub(crate) fn verifies(&self, verifier: &str, message: &[u8]) -> bool {
        use bluefin_mesh_connect::protocol::{ML_DSA_65_PUBLIC_KEY_BYTES, ML_DSA_65_SIGNATURE_BYTES};
        self.key.len() == ML_DSA_65_PUBLIC_KEY_BYTES
            && self.signature.len() == ML_DSA_65_SIGNATURE_BYTES
            && hex(&digest(&self.key)) == verifier
            && verify_device_signature(&self.key, message, &self.signature).is_ok()
    }
}

impl Service {
    /// Called only after normal peer authorization and handoff revocation
    /// checks. Recheck the local pin for each signed request, including seeks.
    pub(crate) async fn playback_pin(&self, session: &str) -> Option<String> {
        if std::env::var_os("BLUEFIN_OWNER_PLAYBACK").as_deref() != Some(std::ffi::OsStr::new("1")) {
            return None;
        }
        let (policy, _) = Policy::load().ok()?;
        let user: String = sqlx::query_scalar(
            "SELECT s.UserId FROM BluefinCurrentSessions s
             JOIN BluefinPasskeyLibraries b ON b.SessionId=s.Id
             JOIN BluefinDeviceAccess a ON a.SessionId=s.Id AND a.State='consumed'
             JOIN BluefinDeviceLinkState d ON d.Id=1
             JOIN json_each(d.Peers,'$.library_handoffs') h
               ON json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id))
             WHERE s.Id=?1 AND s.Shared=1 AND a.ParentSessionId IS NULL
               AND lower(hex(b.Verifier))=?2 AND json_extract(h.value,'$.introducedBy') IS NOT NULL"
        ).bind(session).bind(&policy.verifier).fetch_optional(self.db.pool()).await.ok()??;
        (Uuid::parse_str(&user).ok()? == policy.account).then_some(policy.verifier)
    }
}

fn endpoint(s: &str) -> Result<[u8; 32], ApiError> {
    if !id_valid(s) {
        return Err(failed());
    }
    let mut id = [0; 32];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(storage)?
    }
    Ok(id)
}
fn inventory(root: &Path, own: &Path) -> std::io::Result<(u64, Vec<Value>)> {
    let mut total = 0u64;
    let mut copies = Vec::new();
    for d in fs::read_dir(root)? {
        let d = d?;
        if !d.file_type()?.is_dir() || !id_valid(&d.file_name().to_string_lossy()) {
            continue;
        }
        for f in fs::read_dir(d.path())? {
            let f = f?;
            if !f.file_type()?.is_file() {
                continue;
            }
            let len = f.metadata()?.len();
            total = total.saturating_add(len);
            if d.path() == own
                && let Some(stem) = f.file_name().to_string_lossy().strip_suffix(".data")
                && let Ok(id) = Uuid::parse_str(stem)
            {
                copies.push(
                    json!({"id":id,"size":len,"ready":own.join(format!("{id}.index")).is_file()}),
                );
            }
        }
    }
    Ok((total, copies))
}
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = fs::File::create_new(path)?;
    if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_data()) {
        drop(f);
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}
// The operator's ceiling is immutable through Connect. Lowering the
// working limit never deletes files or prevents reads and cleanup.
fn limit(root: &Path, ceiling: u64) -> Result<u64, ApiError> {
    match fs::read_to_string(root.join("download-limit")) {
        Ok(s) => Ok(s.parse::<u64>().map_err(storage)?.min(ceiling)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ceiling),
        Err(e) => Err(storage(e)),
    }
}
fn record(
    root: &Path,
    space: &str,
    quota: u64,
    op: Action,
    data: &[u8],
) -> Result<(Value, Vec<u8>), ApiError> {
    if !id_valid(space) {
        return Err(failed());
    }
    let own = root.join(space);
    if !own.exists() {
        fs::create_dir(&own).map_err(storage)?
    }
    if !own.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(failed());
    }
    let quota = match &op {
        Action::Limit { bytes } if quota != UNLIMITED && (BLOCK..=quota).contains(bytes) => {
            let temp = root.join(format!("download-limit-{}", Uuid::new_v4()));
            write_new(&temp, bytes.to_string().as_bytes()).map_err(storage)?;
            if let Err(e) = fs::rename(&temp, root.join("download-limit")) {
                let _ = fs::remove_file(temp);
                return Err(storage(e));
            }
            *bytes
        }
        Action::Limit { .. } => return Err(failed()),
        _ => limit(root, quota)?,
    };
    let (used, mut items) = match &op {
        // An uncapped block upload must not walk the entire shared store.
        Action::Append { .. } | Action::Finish { .. } | Action::Start { .. }
            if quota == UNLIMITED => (0, Vec::new()),
        Action::Read { .. } | Action::Index { .. } | Action::Delete { .. } => (0, Vec::new()),
        _ => inventory(root, &own).map_err(storage)?,
    };
    let file = |id: Uuid| own.join(format!("{id}.data"));
    let meta = |id: Uuid| own.join(format!("{id}.index"));
    if !data.is_empty() && used.saturating_add(data.len() as u64) > quota {
        return Err(failed());
    }
    let mut result = Vec::new();
    match op {
        Action::Status {} | Action::Limit { .. } | Action::Copies { .. } => {
            // A bounded response, even on a host without a file count limit.
            items.sort_unstable_by(|a,b| a["id"].as_str().cmp(&b["id"].as_str()));
            if let Action::Copies { after } = op {
                let cursor = after.to_string();
                items.retain(|item| item["id"].as_str() > Some(cursor.as_str()));
            }
            let more = items.len() > MAX_FILES;
            items.truncate(MAX_FILES);
            return Ok((json!({"used":used,"quota":quota_value(quota),"unlimited":quota==UNLIMITED,
                "items":items,"more":more}), result));
        }
        Action::Start { id } if items.len() < MAX_FILES && !meta(id).exists() => {
            write_new(&file(id), &[]).map_err(storage)?
        }
        Action::Append { id, part }
            if !meta(id).exists() && data.len() > 28 && data.len() <= BLOCK as usize =>
        {
            let mut f = fs::OpenOptions::new()
                .append(true)
                .open(file(id))
                .map_err(storage)?;
            if f.metadata().map_err(storage)?.len() != u64::from(part) * BLOCK {
                return Err(failed());
            }
            f.write_all(data).map_err(storage)?;
        }
        Action::Finish { id, bytes } if bytes > 0 && data.len() > 28 && data.len() <= 8192 => {
            let f = fs::File::open(file(id)).map_err(storage)?;
            if f.metadata().map_err(storage)?.len() != bytes {
                return Err(failed());
            }
            f.sync_data().map_err(storage)?;
            write_new(&meta(id), data).map_err(storage)?;
        }
        Action::Index { id } => {
            result = fs::read(meta(id)).map_err(storage)?;
            if result.len() > 8192 {
                return Err(failed());
            }
        }
        Action::Read { id, part } if meta(id).is_file() => {
            let mut f = fs::File::open(file(id)).map_err(storage)?;
            f.seek(std::io::SeekFrom::Start(u64::from(part) * BLOCK))
                .map_err(storage)?;
            f.take(BLOCK).read_to_end(&mut result).map_err(storage)?;
            if result.len() <= 28 {
                return Err(failed());
            }
        }
        Action::Delete { id } => {
            if meta(id).exists() {
                fs::remove_file(meta(id)).map_err(storage)?
            }
            fs::remove_file(file(id)).map_err(storage)?;
        }
        _ => return Err(failed()),
    }
    Ok((json!({}), result))
}

/// A device can check its own membership using its active authenticated
/// session. The local identifier is only for comparison with the owner UI.
/// URL parameters and device IDs from the caller cannot select another peer.
pub(crate) async fn membership(
    axum::extract::State(state): axum::extract::State<AppState>,
    parent: Option<axum::Extension<crate::mesh_transport::GrantParent>>,
    _auth: crate::auth::RequireAuth,
) -> Result<axum::Json<Value>, ApiError> {
    let session = parent.ok_or_else(failed)?.0.0;
    let service = state.mesh_accounts().ok_or_else(failed)?;
    let read_only = service.library_read_only(&session).await?;
    let (policy, root) = Policy::load()?;
    let row=sqlx::query("SELECT s.UserId, json_extract(h.value,'$.peer.endpoint_id') AS device,
        json_extract(h.value,'$.operation') AS operation,
        json_extract(h.value,'$.introducedBy') IS NULL AS direct
        FROM BluefinCurrentSessions s JOIN BluefinDeviceAccess a ON a.SessionId=s.Id AND a.State='consumed'
        JOIN BluefinDeviceLinkState d ON d.Id=1 JOIN json_each(d.Peers,'$.library_handoffs') h
        ON json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id))
        WHERE s.Id=?1 AND s.ValidUntil>?2 AND a.ParentSessionId IS NULL")
        .bind(&session).bind(now()).fetch_optional(service.db.pool()).await.map_err(storage)?.ok_or_else(failed)?;
    if Uuid::parse_str(&row.get::<String, _>("UserId")).ok() != Some(policy.account) {
        return Err(failed());
    }
    let endpoint: [u8; 32] =
        serde_json::from_str(&row.try_get::<String, _>("device").map_err(storage)?)
            .map_err(storage)?;
    let operation: [u8; 16] =
        serde_json::from_str(&row.try_get::<String, _>("operation").map_err(storage)?)
            .map_err(storage)?;
    let direct = row.get::<bool, _>("direct");
    let device = hex(&endpoint);
    let member = member_path(
        &root,
        &policy,
        &json!({"device":device,"registration":hex(&operation)}),
    )?;
    Ok(axum::Json(
        json!({"label":&device[..12],"direct":direct,"owned":direct&&member.is_file(),
        "resources":direct&&!read_only,"quota":quota_value(limit(&root,policy.quota)?)}),
    ))
}

impl Service {
    pub(crate) async fn storage_command(
        &self,
        state: &AppState,
        peer: &[u8],
        origin: &str,
        conn: &mut PqcConnection,
        r: Command,
    ) -> Result<(), ApiError> {
        if r.binding != conn.binding()
            || !id_valid(&r.session)
            || r.command.len() > 1024
            || r.length > BLOCK as usize
        {
            return Err(failed());
        }
        let op: Action = serde_json::from_str(&r.command).map_err(storage)?;
        if (r.length != 0) != matches!(op, Action::Append { .. } | Action::Finish { .. }) {
            return Err(failed());
        }
        let signed = storage_signature(&r);
        if matches!(op, Action::Account {} | Action::Capacity {}) && !signed { return Err(failed()); }
        if signed && matches!(op, Action::Status {} | Action::Account {} | Action::Capacity {}) {
            self.authorization(state, peer, &r.session, origin).await?;
            self.library_read_only(&r.session).await?;
            self.prove_viewer(&r.session, peer, &digest(&r.key)).await?;
            if matches!(op, Action::Account {}) {
                return conn.send(&json!({"confirmed":true,"length":0})).await.map_err(storage);
            }
            if std::env::var_os("BLUEFIN_MANAGED_STORAGE").is_none() {
                return conn.send(&json!({"writable":false,"length":0,"access":null})).await.map_err(storage);
            }
        }
        let (policy, root) = Policy::load()?;
        let verifier = hex(&digest(&r.key));
        let admin = signed && verifier == policy.verifier;
        let check = || async {
            let auth = self.authorization(state, peer, &r.session, origin).await?;
            let read_only = self.library_read_only(&r.session).await?;
            // Browser shares are outside the NAS's local device roster.
            // Only the verified viewer can use their own encrypted namespace.
            // This path can never act as the pinned storage administrator.
            if let Some(viewer) = auth.viewer.filter(|v| v.friend_access) {
                if viewer.library != policy.account || !viewer.storage || !signed {
                    return Err(failed());
                }
                let confirmed: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM BluefinSessionViewers v
                     JOIN BluefinScopedViewers x ON x.SessionId=v.SessionId AND x.ViewerId=v.ViewerId
                     WHERE v.SessionId=? AND v.ViewerId=? AND v.VerifiedKey=? AND v.CanStore=1)")
                    .bind(&r.session).bind(guid_to_db(viewer.user)).bind(digest(&r.key).as_slice())
                    .fetch_one(self.db.pool()).await.map_err(storage)?;
                if !confirmed {
                    return Err(failed());
                }
                return Ok((false, true, Some(viewer.user)));
            }
            let row=sqlx::query("SELECT s.UserId, json_extract(h.value,'$.introducedBy') IS NULL AS direct,
             EXISTS(SELECT 1 FROM BluefinPasskeyLibraries b
               JOIN BluefinSessionViewers v ON v.SessionId=b.SessionId AND v.VerifiedKey=b.Verifier
               JOIN BluefinScopedViewers x ON x.SessionId=v.SessionId AND x.ViewerId=v.ViewerId
               WHERE b.SessionId=s.Id AND lower(hex(b.Verifier))=?2) AS bound
             FROM BluefinCurrentSessions s JOIN BluefinDeviceAccess a ON a.SessionId=s.Id AND a.State='consumed'
             JOIN BluefinDeviceLinkState d ON d.Id=1 JOIN json_each(d.Peers,'$.library_handoffs') h
             ON json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id))
             WHERE s.Id=?1 AND a.ParentSessionId IS NULL")
             .bind(&r.session).bind(&policy.verifier).fetch_optional(self.db.pool()).await.map_err(storage)?.ok_or_else(failed)?;
            if Uuid::parse_str(&row.get::<String, _>("UserId")).ok() != Some(policy.account) {
                return Err(failed());
            }
            // This service has its own operator pin. A verified, directly
            // bound storage administrator still uses a scoped media viewer.
            let owner = admin
                && row.get::<bool, _>("direct")
                && row.get::<bool, _>("bound")
                && auth.viewer.is_some_and(|v| v.library == policy.account && v.user != policy.account);
            let personal = if signed && let Some(v) = auth.viewer
                && v.storage  {
                let confirmed:bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM BluefinSessionViewers
                    WHERE SessionId=? AND ViewerId=? AND VerifiedKey=? AND CanStore=1)")
                    .bind(&r.session).bind(guid_to_db(v.user)).bind(digest(&r.key).as_slice())
                    .fetch_one(self.db.pool()).await.map_err(storage)?;
                confirmed.then_some(v.user)
            } else {None};
            Ok::<_, ApiError>((owner, owner || personal.is_some() || (!read_only && row.get::<bool, _>("direct")), personal))
        };
        let (owner, writer, personal) = check().await?;
        let links = state.device_links().ok_or_else(failed)?;
        let space = if owner {
            policy.verifier.clone()
        } else if let Some(user) = personal {
            viewer_space(user)
        } else {
            hex(&Sha256::new()
                .chain_update(b"bluefin/storage/writer/1")
                .chain_update(peer)
                .finalize())
        };
        if matches!(op, Action::Capacity {}) {
            // Use the exact same authorization and private namespace as a write.
            // A relayed catalog alone never grants disk space.
            let reply = if writer {
                let media = true;
                let mut info = capacity::report(self, root, space, policy.quota, media).await?;
                info["personal"] = json!(personal.is_some());
                if check().await? != (owner, true, personal) { return Err(failed()); }
                info
            } else {
                json!({"writable":false,"length":0})
            };
            return conn.send(&reply).await.map_err(storage);
        }
        let mut extra = Value::Null;
        let op = match op {
            Action::Resources { device, enabled } if owner => {
                links
                    .set_direct_resources(
                        state,
                        Some(policy.account),
                        enabled,
                        device.as_deref().map(endpoint).transpose()?,
                    )
                    .await?;
                Action::Status {}
            }
            Action::OwnedResources { enabled } if owner => {
                let view = links.storage_devices(policy.account).await?;
                let mut grants = Vec::new();
                for item in view["devices"].as_array().ok_or_else(failed)? {
                    if item["direct"] == true
                        && item["active"] == true
                        && member_path(&root, &policy, item)?.is_file()
                    {
                        grants.push((
                            item["device"].as_str().ok_or_else(failed)?.to_owned(),
                            item["registration"].as_str().ok_or_else(failed)?.to_owned(),
                        ));
                    }
                }
                links
                    .set_owned_resources(state, policy.account, enabled, &grants)
                    .await?;
                Action::Status {}
            }
            Action::Limit { .. } if !owner => return Err(failed()),
            Action::Enroll { device, enabled } if owner => {
                let view = links.storage_devices(policy.account).await?;
                let entry = view["devices"]
                    .as_array()
                    .ok_or_else(failed)?
                    .iter()
                    .find(|d| d["direct"] == true && d["device"] == device && d["active"] == true)
                    .ok_or_else(failed)?;
                let path = member_path(&root, &policy, entry)?;
                // This action enrolls storage only. It cannot change the
                // viewer, account membership or media scope.
                if enabled {
                    if !path.exists() {
                        write_new(&path, b"1").map_err(storage)?
                    }
                } else if path.exists() {
                    fs::remove_file(path).map_err(storage)?
                }
                Action::Status {}
            }
            Action::Resources { .. } | Action::OwnedResources { .. } | Action::Enroll { .. } => {
                return Err(failed());
            }
            a => a,
        };
        if matches!(op, Action::Status {} | Action::Limit { .. }) && owner {
            extra = links.storage_devices(policy.account).await?;
            extra["ceiling"] = json!(quota_value(policy.quota));
            for item in extra["devices"].as_array_mut().ok_or_else(failed)? {
                item["owned"] =
                    json!(item["direct"] == true && member_path(&root, &policy, item)?.is_file());
                item.as_object_mut()
                    .ok_or_else(failed)?
                    .remove("registration");
            }
        }
        let (mut view, data) = if writer {
            let data = if r.length > 0 {
                let body = tokio::time::timeout(
                    std::time::Duration::from_secs(120),
                    conn.receive_storage_block(r.length),
                )
                .await
                .map_err(|_| failed())?
                .map_err(storage)?;
                if check().await? != (owner, true, personal) {
                    return Err(failed());
                }
                body
            } else {
                Vec::new()
            };
            let lock = WRITER.lock().await;
            if check().await? != (owner, true, personal) {
                return Err(failed());
            }
            tokio::task::spawn_blocking(move || {
                let _lock = lock;
                record(&root, &space, policy.quota, op, &data)
            })
            .await
            .map_err(storage)??
        } else if matches!(op, Action::Status {}) {
            (json!({}), Vec::new())
        } else {
            return Err(failed());
        };
        view["access"] = extra;
        view["writable"] = json!(writer);
        view["length"] = json!(data.len());
        conn.send(&view).await.map_err(storage)?;
        if !data.is_empty() {
            conn.send_storage_block(&data).await.map_err(storage)?
        }
        Ok(())
    }
}
fn member_path(root: &Path, p: &Policy, item: &Value) -> Result<PathBuf, ApiError> {
    let id = item["device"].as_str().ok_or_else(failed)?;
    let registration = item["registration"].as_str().ok_or_else(failed)?;
    Ok(root.join(format!(
        "member-{}",
        hex(&digest(
            format!("{}:{}:{}:{}", p.account, p.verifier, id, registration).as_bytes()
        ))
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owner_playback_requires_the_pin_and_exact_authenticated_operation() {
        use bluefin_mesh_connect::{native::DeviceIdentity, protocol::playback_message};
        let identity = DeviceIdentity::generate().unwrap();
        let key = identity.public_key();
        let verifier = hex(&digest(&key));
        let message = playback_message(&[1;32], "session", "POST", "/play", b"{}");
        let signature = identity.sign(&message).unwrap();
        let proof = PlaybackProof { key, signature };
        assert!(proof.verifies(&verifier, &message));
        assert!(!proof.verifies(&"0".repeat(64), &message));
        for other in [
            playback_message(&[2;32], "session", "POST", "/play", b"{}"),
            playback_message(&[1;32], "other", "POST", "/play", b"{}"),
            playback_message(&[1;32], "session", "GET", "/play", b"{}"),
            playback_message(&[1;32], "session", "POST", "/different", b"{}"),
            playback_message(&[1;32], "session", "POST", "/play", b"[]"),
        ] { assert!(!proof.verifies(&verifier, &other)); }
    }

    #[test]
    fn mesh_unlimited_is_opt_in_and_copies_paginate_in_the_viewer_space() {
        let root = tempfile::tempdir().unwrap();
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let policy = |quota:Value| serde_json::from_value::<Policy>(json!({
            "account":Uuid::new_v4(), "verifier":a, "quota":quota
        }));
        assert_eq!(policy(json!("unlimited")).unwrap().quota, UNLIMITED);
        assert_eq!(policy(json!(BLOCK)).unwrap().quota, BLOCK);
        for v in [json!(null),json!(0),json!("0"),json!(u64::MAX)] {
            assert!(policy(v).is_err());
        }
        let run = |who: &str, op:Action| record(root.path(), who, UNLIMITED, op, &[]).unwrap().0;
        for _ in 0..=MAX_FILES {
            run(&a, Action::Start { id:Uuid::new_v4() });
        }
        let page = run(&a, Action::Status {});
        assert_eq!(page["unlimited"], true);
        assert!(page["quota"].is_null());
        assert_eq!(page["items"].as_array().unwrap().len(), MAX_FILES);
        assert_eq!(page["more"], true);
        let after = serde_json::from_value(page["items"][MAX_FILES-1]["id"].clone()).unwrap();
        let tail = run(&a, Action::Copies { after });
        assert_eq!(tail["items"].as_array().unwrap().len(), 1);
        assert_eq!(tail["more"], false);
        assert_eq!(run(&b, Action::Copies { after })["items"], json!([]));
        assert!(record(root.path(), &a, BLOCK*2, Action::Start { id:Uuid::new_v4() }, &[]).is_err());
    }

    #[test]
    fn store_is_scoped_sequential_and_quota_bound() {
        let root = tempfile::tempdir().unwrap();
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let id = Uuid::new_v4();
        let run =
            |key: &str, cmd: Action, bytes: &[u8]| record(root.path(), key, BLOCK * 2, cmd, bytes);
        assert!(run("../", Action::Start { id }, &[]).is_err());
        assert!(run(&a, Action::Start { id }, &[]).is_ok());
        assert!(run(&a, Action::Start { id }, &[]).is_err());
        let block = vec![21; BLOCK as usize];
        assert!(run(&a, Action::Append { id, part: 1 }, &block).is_err());
        assert!(run(&a, Action::Append { id, part: 0 }, &block).is_ok());
        assert!(run(&a, Action::Read { id, part: 0 }, &[]).is_err());
        assert!(
            run(
                &a,
                Action::Finish {
                    id,
                    bytes: BLOCK + 1
                },
                &[1; 32]
            )
            .is_err()
        );
        assert!(run(&a, Action::Finish { id, bytes: BLOCK }, &[1; 32]).is_ok());
        assert!(run(&b, Action::Index { id }, &[]).is_err());
        assert!(run(&b, Action::Read { id, part: 0 }, &[]).is_err());
        assert!(run(&b, Action::Delete { id }, &[]).is_err());
        assert!(run(&a, Action::Limit { bytes: BLOCK * 3 }, &[]).is_err());
        assert!(run(&a, Action::Limit { bytes: BLOCK }, &[]).is_ok());
        assert!(run(&b, Action::Start { id }, &[]).is_ok());
        assert!(run(&b, Action::Append { id, part: 0 }, &[2; 35]).is_err());
        assert_eq!(
            run(&a, Action::Read { id, part: 0 }, &[]).ok().unwrap().1,
            block
        );
        assert!(run(&a, Action::Delete { id }, &[]).is_ok());
        assert!(run(&b, Action::Append { id, part: 0 }, &[2; 35]).is_ok());
    }
    #[test]
    fn owner_binding_is_not_a_bearer_or_a_transitive_identity() {
        let p = Policy {
            account: Uuid::new_v4(),
            verifier: "a".repeat(64),
            quota: BLOCK,
        };
        let r = Command {
            _kind: "managed_storage".into(),
            binding: [0; 32],
            session: "a".repeat(64),
            command: r#"{"op":"status"}"#.into(),
            key: vec![],
            signature: vec![],
            length: 0,
        };
        assert!(!proof(&r, &p));
        assert!(serde_json::from_str::<Action>(&r.command).is_ok());
        assert!(serde_json::from_str::<Action>(r#"{"op":"status","owner":true}"#).is_err());
        let path = |operation: &str| {
            member_path(
                Path::new("/local"),
                &p,
                &json!({"device":"id","registration":operation}),
            )
            .ok()
            .unwrap()
        };
        assert_ne!(path("original"), path("repaired"));
    }
}
