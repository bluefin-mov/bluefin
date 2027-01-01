//! Durable device access through an already pinned library owner.
//!
//! The short code locates a request. Only an authenticated account can approve
//! it, and only the original PQ-authenticated installation can obtain its grant.
//! No receiving-device listener, invitation secret, or live approving client is
//! needed once approval has committed.
use super::*;
use axum::extract::DefaultBodyLimit;
use bluefin_mesh_connect::protocol::DeviceAccessStatus;
use sqlx::sqlite::SqliteRow;

const ACCESS_WINDOW_MS: i64 = 2 * 60 * 60 * 1000;
const MAX_PENDING_PER_DEVICE: i64 = 4;
const LOOKUP_WINDOW_MS: i64 = 60_000;
const MAX_LOOKUPS_PER_WINDOW: i64 = 12;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn invalid_code() -> ApiError {
    ApiError::BadRequest("This connection code is unavailable or expired.".into())
}

fn id(value: &str) -> Result<[u8; 32], ApiError> {
    if !id_valid(value) {
        return Err(failed());
    }
    let mut bytes = [0; 32];
    for (at, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[at * 2..at * 2 + 2], 16).map_err(|_| failed())?;
    }
    if bytes == [0; 32] {
        return Err(failed());
    }
    Ok(bytes)
}

fn array(value: Vec<u8>) -> Result<[u8; 32], ApiError> {
    value.try_into().map_err(|_| failed())
}

fn canonical_code(value: &str) -> Result<String, ApiError> {
    bluefin_mesh_connect::library_link::normalize_short_code(value).map_err(|_| invalid_code())
}

fn new_code() -> Result<String, ApiError> {
    let bytes = random()?;
    let mut value = 0u64;
    for byte in &bytes[..5] {
        value = (value << 8) | u64::from(*byte);
    }
    Ok((0..8)
        .rev()
        .map(|shift| char::from(ALPHABET[((value >> (shift * 5)) & 31) as usize]))
        .collect())
}

fn display_code(code: &str) -> String {
    format!("{}-{}", &code[..4], &code[4..])
}

fn registered_reply(row: &SqliteRow) -> Result<Value, ApiError> {
    let response = Response::DeviceAccessRegistered {
        request_id: array(row.get("RegisterRequestId"))?,
        registration_id: array(row.get("Id"))?,
        short_code: display_code(&row.get::<String, _>("ShortCode")),
        expires_at_unix_ms: u64::try_from(row.get::<i64, _>("Expires")).map_err(storage)?,
    };
    serde_json::to_value(Envelope::new(response)).map_err(storage)
}

fn access_reply(
    request_id: [u8; 32],
    status: DeviceAccessStatus,
    session: Option<Value>,
) -> Result<Value, ApiError> {
    serde_json::to_value(Envelope::new(Response::DeviceAccessState {
        request_id,
        state: status,
        session,
    }))
    .map_err(storage)
}

fn approval_reply(row: &SqliteRow) -> Value {
    json!({
        "state":"approved",
        "friendAccess":row.get::<bool, _>("FriendAccess"),
        "folderId":row.get::<Option<String>, _>("FolderId"),
        "registrationId":hex(&row.get::<Vec<u8>, _>("Id")),
        "recipientFingerprint":hex(&digest(&row.get::<Vec<u8>, _>("DevicePublicKey"))),
        "expiresAtUnixMs":row.get::<Option<i64>, _>("ApprovedExpires").unwrap_or_else(|| row.get("Expires"))
    })
}

// The database owns the eligible set. Never take the caller's library name,
// route or claim of access as evidence. Resolve under the writer transaction
// again at approval, including retries of a journalled handoff.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderChoice {
    folder_id: Uuid,
    name: Option<String>,
    collection_type: String,
}

async fn folder_choices(
    db: &mut sqlx::SqliteConnection,
    user: Uuid,
) -> Result<Vec<FolderChoice>, ApiError> {
    let rows = sqlx::query(
        "SELECT FolderId,Name,CollectionType FROM BluefinEligibleFolders
         WHERE UserId=? ORDER BY Name,FolderId",
    )
    .bind(guid_to_db(user))
    .fetch_all(db)
    .await
    .map_err(storage)?;
    rows.into_iter()
        .map(|row| {
            let folder_id =
                Uuid::parse_str(&row.get::<String, _>("FolderId")).map_err(|_| failed())?;
            if folder_id.is_nil() {
                return Err(failed());
            }
            Ok(FolderChoice {
                folder_id,
                name: row.get("Name"),
                collection_type: row.get("CollectionType"),
            })
        })
        .collect()
}

async fn select_folder(
    db: &mut sqlx::SqliteConnection,
    user: Uuid,
    choice: Option<Uuid>,
) -> Result<FolderChoice, ApiError> {
    let mut folders = folder_choices(db, user).await?;
    let selected = match choice {
        Some(id) => folders.into_iter().find(|f| f.folder_id == id),
        None if folders.len() == 1 => folders.pop(),
        None => None,
    };
    selected.ok_or_else(|| {
        ApiError::Forbidden("Choose one available movie, TV or music library.".into())
    })
}

impl Service {
    pub(crate) async fn local_folder_choices(&self, user: Uuid) -> Result<Value, ApiError> {
        let mut db = self.db.pool().acquire().await.map_err(storage)?;
        Ok(json!({"libraries":folder_choices(&mut db, user).await?}))
    }

    pub(crate) async fn local_folder_selection(
        &self,
        user: Uuid,
        choice: Option<Uuid>,
    ) -> Result<Uuid, ApiError> {
        let mut db = self.db.pool().acquire().await.map_err(storage)?;
        Ok(select_folder(&mut db, user, choice).await?.folder_id)
    }

    // Freeze even an unambiguous implicit selection before native review.
    // The reviewed body, replay digest and eventual approval must agree.
    pub(crate) async fn review_folder(
        &self,
        user: Uuid,
        body: &[u8],
    ) -> Result<(Value, Vec<u8>), ApiError> {
        let mut input: ApproveInput = serde_json::from_slice(body).map_err(|_| failed())?;
        let mut db = self.db.pool().acquire().await.map_err(storage)?;
        let folder = select_folder(&mut db, user, input.folder_id).await?;
        input.folder_id = Some(folder.folder_id);
        Ok((json!(folder), serde_json::to_vec(&input).map_err(storage)?))
    }
}

impl Service {
    fn access_authority_matches(&self, row: &SqliteRow) -> bool {
        row.get::<Vec<u8>, _>("AuthorityId") == self.authority
            && u64::try_from(row.get::<i64, _>("AuthorityGeneration")).ok() == Some(self.generation)
    }

    // The caller holds this process's mesh gate. The SQL epoch check also fences
    // a replaced process before any durable effect.
    pub(super) async fn register_access(
        &self,
        state: &AppState,
        device: DeviceRequest<'_>,
        label: &str,
    ) -> Result<Value, ApiError> {
        crate::mesh_transport::require_network(state)?;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        if let Some(row) =
            sqlx::query("SELECT * FROM BluefinDeviceAccess WHERE RegisterRequestId=?")
                .bind(device.request_id.to_vec())
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage)?
        {
            if row.get::<Vec<u8>, _>("DevicePublicKey") != device.peer
                || row.get::<Vec<u8>, _>("RegisterRequestHash") != device.request_hash
                || !self.access_authority_matches(&row)
            {
                return Err(failed());
            }
            let response = registered_reply(&row)?;
            tx.commit().await.map_err(storage)?;
            return Ok(response);
        }

        let occupied: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM BluefinMeshReceipts WHERE RequestId=?)",
        )
        .bind(device.request_id.to_vec())
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        if occupied {
            return Err(failed());
        }
        let at = now();
        let active: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM BluefinDeviceAccess
             WHERE (State='pending' AND Expires>?) OR (State='approved' AND ApprovedExpires>?)",
        )
        .bind(at)
        .bind(at)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        let own: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM BluefinDeviceAccess
             WHERE DevicePublicKey=? AND ((State='pending' AND Expires>?) OR (State='approved' AND ApprovedExpires>?))",
        )
        .bind(device.peer)
        .bind(at).bind(at)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        let retained: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM BluefinDeviceAccess")
            .fetch_one(&mut *tx)
            .await
            .map_err(storage)?;
        if active >= MAX_PENDING as i64 || own >= MAX_PENDING_PER_DEVICE || retained >= MAX_RECORDS
        {
            return Err(ApiError::ServiceUnavailable(
                "There are too many pending device connections. Try again later.".into(),
            ));
        }
        let expires = at.checked_add(ACCESS_WINDOW_MS).ok_or_else(failed)?;
        for _ in 0..8 {
            let registration = random()?;
            if registration == [0; 32] {
                continue;
            }
            let short_code = new_code()?;
            let changed = sqlx::query(
                "INSERT INTO BluefinDeviceAccess
                 (Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,
                  DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State)
                 VALUES(?,?,?,?,?,?,?,?,?,?,'pending')
                 ON CONFLICT(ShortCode) DO NOTHING",
            )
            .bind(registration.to_vec())
            .bind(device.request_id.to_vec())
            .bind(device.request_hash.to_vec())
            .bind(self.authority.to_vec())
            .bind(i64::try_from(self.generation).map_err(storage)?)
            .bind(device.peer)
            .bind(label)
            .bind(short_code)
            .bind(at)
            .bind(expires)
            .execute(&mut *tx)
            .await
            .map_err(storage)?
            .rows_affected();
            if changed == 1 {
                let row = sqlx::query("SELECT * FROM BluefinDeviceAccess WHERE Id=?")
                    .bind(registration.to_vec())
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(storage)?;
                let response = registered_reply(&row)?;
                tx.commit().await.map_err(storage)?;
                return Ok(response);
            }
        }
        Err(ApiError::ServiceUnavailable(
            "Please retry the connection shortly.".into(),
        ))
    }

    pub(super) async fn resolve_access(
        &self,
        state: &AppState,
        device: DeviceRequest<'_>,
        registration: [u8; 32],
    ) -> Result<Value, ApiError> {
        crate::mesh_transport::require_network(state)?;
        let row = sqlx::query("SELECT * FROM BluefinDeviceAccess WHERE Id=?")
            .bind(registration.to_vec())
            .fetch_optional(self.db.pool())
            .await
            .map_err(storage)?
            .ok_or_else(failed)?;
        if row.get::<Vec<u8>, _>("DevicePublicKey") != device.peer {
            return Err(failed());
        }
        let denied = || access_reply(device.request_id, DeviceAccessStatus::Denied, None);
        if !self.access_authority_matches(&row) {
            return denied();
        }
        let saved_state: String = row.get("State");
        if saved_state == "denied" {
            return denied();
        }
        let deadline = if saved_state == "approved" {
            row.get::<Option<i64>, _>("ApprovedExpires")
                .ok_or_else(failed)?
        } else {
            row.get::<i64, _>("Expires")
        };
        if saved_state != "consumed" && deadline <= now() {
            // Only an unapproved request may renew automatically. A grant whose
            // delivery retention elapsed must never become a new enrollment.
            return if saved_state == "pending" {
                access_reply(device.request_id, DeviceAccessStatus::Expired, None)
            } else {
                denied()
            };
        }
        if saved_state == "pending" {
            return access_reply(device.request_id, DeviceAccessStatus::Pending, None);
        }

        // Match the existing account owner's mesh -> policy -> writer lock order.
        let _policy_gate = state.account_gate.lock().await;
        let user_text = row.get::<Option<String>, _>("UserId").ok_or_else(failed)?;
        let user = Uuid::parse_str(&user_text).map_err(|_| failed())?;
        match self.account_allowed(state, user).await {
            Ok(()) => {}
            Err(ApiError::Unauthorized(_) | ApiError::Forbidden(_)) => return denied(),
            Err(error) => return Err(error),
        }

        if saved_state == "consumed" {
            if row.get::<Option<Vec<u8>>, _>("ResolveRequestId").as_deref()
                != Some(device.request_id.as_slice())
                || row
                    .get::<Option<Vec<u8>>, _>("ResolveRequestHash")
                    .as_deref()
                    != Some(device.request_hash.as_slice())
            {
                return denied();
            }
            let session = row
                .get::<Option<String>, _>("SessionId")
                .ok_or_else(failed)?;
            let active: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM BluefinCurrentSessions s
                 WHERE s.Id=?1 AND s.DevicePublicKey=?2 AND s.UserId=?3 AND s.Shared=1
                   AND s.ValidUntil>?4 AND (EXISTS (SELECT 1 FROM BluefinEligibleFolders f
                     WHERE f.UserId=s.UserId AND f.FolderId=s.FolderId)
                   OR EXISTS (SELECT 1 FROM BluefinRetainedGrants g
                     WHERE g.SessionId=s.Id AND g.ScopeId=s.FolderId)))",
            )
            .bind(&session)
            .bind(device.peer)
            .bind(&user_text)
            .bind(now())
            .fetch_one(self.db.pool())
            .await
            .map_err(storage)?;
            if !active {
                return denied();
            }
            let receipt = sqlx::query(
                "SELECT DevicePublicKey,RequestHash,Response FROM BluefinMeshReceipts WHERE RequestId=?",
            )
            .bind(device.request_id.to_vec())
            .fetch_optional(self.db.pool()).await.map_err(storage)?
            .ok_or_else(failed)?;
            if receipt.get::<Vec<u8>, _>("DevicePublicKey") != device.peer
                || receipt.get::<Vec<u8>, _>("RequestHash") != device.request_hash
            {
                return Err(failed());
            }
            let saved: Value =
                serde_json::from_str(&receipt.get::<String, _>("Response")).map_err(storage)?;
            if saved["body"]["type"] != "device_access_state"
                || saved["body"]["state"] != "approved"
                || saved["body"]["session"]["id"] != session
            {
                return Err(failed());
            }
            return Ok(saved);
        }
        if saved_state != "approved" {
            return denied();
        }

        let created = now();
        let expires = if row.get::<Option<String>, _>("ParentSessionId").is_some() {
            deadline.min(created.checked_add(SESSION_MS).ok_or_else(failed)?)
        } else {
            created.checked_add(SESSION_MS).ok_or_else(failed)?
        };
        let session_id = hex(&random()?);
        let session = self
            .descriptor(state, &session_id, user, expires)
            .await?;
        let response = access_reply(
            device.request_id,
            DeviceAccessStatus::Approved,
            Some(session),
        )?;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        let changed = sqlx::query(
            "UPDATE BluefinDeviceAccess
             SET State='consumed',SessionId=?,ResolveRequestId=?,ResolveRequestHash=?
             WHERE Id=? AND State='approved' AND UserId=? AND DevicePublicKey=? AND ApprovedExpires>?
               AND AuthorityId=? AND AuthorityGeneration=?
               AND EXISTS (SELECT 1 FROM BluefinEligibleFolders f
                 WHERE f.UserId=BluefinDeviceAccess.UserId AND f.FolderId=BluefinDeviceAccess.FolderId)
               AND (ParentSessionId IS NULL OR EXISTS (
                 SELECT 1 FROM BluefinCurrentSessions p WHERE p.Id=BluefinDeviceAccess.ParentSessionId
                 AND p.UserId=BluefinDeviceAccess.UserId AND p.ValidUntil>=?
                 AND p.DevicePublicKey!=BluefinDeviceAccess.DevicePublicKey
                 AND (p.Shared=0 OR (BluefinDeviceAccess.FriendAccess=0 AND EXISTS (
                     SELECT 1 FROM BluefinFriendSponsors b WHERE b.Id=p.Id
                     AND b.FolderId=BluefinDeviceAccess.FolderId)))))
               AND NOT EXISTS(SELECT 1 FROM Permissions WHERE UserId=BluefinDeviceAccess.UserId AND Kind=? AND Value!=0)
               AND EXISTS(SELECT 1 FROM Permissions WHERE UserId=BluefinDeviceAccess.UserId AND Kind=? AND Value!=0)",
        )
        .bind(&session_id).bind(device.request_id.to_vec()).bind(device.request_hash.to_vec())
        .bind(registration.to_vec()).bind(user_text).bind(device.peer).bind(now())
        .bind(self.authority.to_vec()).bind(i64::try_from(self.generation).map_err(storage)?)
        .bind(expires)
        .bind(i32::from(PermissionKind::IsDisabled))
        .bind(i32::from(PermissionKind::EnableRemoteAccess))
        .execute(&mut *tx).await.map_err(storage)?.rows_affected();
        if changed != 1 {
            return denied();
        }
        self.insert_session(
            &mut tx,
            &session_id,
            user,
            device.peer,
            &row.get::<String, _>("DeviceLabel"),
            created,
        )
        .await?;
        sqlx::query("UPDATE BluefinMeshSessions SET Expires=? WHERE Id=?")
            .bind(expires).bind(&session_id).execute(&mut *tx).await.map_err(storage)?;
        sqlx::query(
            "INSERT INTO BluefinMeshReceipts(RequestId,DevicePublicKey,RequestHash,Response)
             VALUES(?,?,?,?)",
        )
        .bind(device.request_id.to_vec())
        .bind(device.peer)
        .bind(device.request_hash.to_vec())
        .bind(serde_json::to_string(&response).map_err(storage)?)
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(response)
    }

    /// The installation owner explicitly selected this account for a local
    /// device pairing. This returns a route, never the owner's bearer session.
    pub(crate) async fn local_library_route(
        &self,
        state: &AppState,
        user: Uuid,
    ) -> Result<bluefin_mesh_connect::library_link::LibraryRoute, ApiError> {
        let _gate = self.gate.lock().await;
        let _policy_gate = state.account_gate.lock().await;
        self.live().await?;
        self.account_allowed(state, user).await?;
        crate::mesh_transport::require_network(state)?;
        bluefin_mesh_connect::library_link::LibraryRoute::new(
            self.current_address(),
            user.simple().to_string(),
            "Library".into(),
        )
        .map_err(|_| failed())
    }

    /// Only the local owner worker calls this after verified paired-channel
    /// delivery and durable original-account consent. Match all registration
    /// bindings again before reusing the normal atomic approval operation.
    pub(crate) async fn approve_local_library_handoff(
        &self,
        state: &AppState,
        user: Uuid,
        notice: &bluefin_mesh_connect::library_link::RegistrationNotice,
        approval_request: &str,
        folder_id: Option<Uuid>,
    ) -> Result<(), ApiError> {
        let expected = self.local_library_route(state, user).await?;
        if notice.route.route_id != expected.route_id {
            return Err(failed());
        }
        let register_request: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT RegisterRequestId FROM BluefinDeviceAccess WHERE Id=?")
                .bind(id(&notice.registration_id)?.to_vec())
                .fetch_optional(self.db.pool())
                .await
                .map_err(storage)?;
        if register_request.as_deref() != Some(id(&notice.request_id)?.as_slice()) {
            return Err(failed());
        }
        self.approve_access(
            state,
            user,
            None,
            ApproveInput {
                folder_id: Some(folder_id.ok_or_else(failed)?),
                friend_access: false,
                registration_id: notice.registration_id.clone(),
                request_id: approval_request.to_owned(),
                recipient_fingerprint: notice.recipient_fingerprint.clone(),
            },
        )
        .await?;
        Ok(())
    }

    /// Withdraw exactly the original local-owner handoff, including a grant
    /// already consumed while peer removal was being committed.
    pub(crate) async fn withdraw_local_library_handoff(
        &self,
        state: &AppState,
        user: Uuid,
        notice: &bluefin_mesh_connect::library_link::RegistrationNotice,
        approval_request: &str,
    ) -> Result<(), ApiError> {
        let expected = self.local_library_route(state, user).await?;
        if notice.route.route_id != expected.route_id {
            return Err(failed());
        }
        let registered: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT RegisterRequestId FROM BluefinDeviceAccess WHERE Id=?")
                .bind(id(&notice.registration_id)?.to_vec())
                .fetch_optional(self.db.pool())
                .await
                .map_err(storage)?;
        if registered.as_deref() != Some(id(&notice.request_id)?.as_slice()) {
            return Err(failed());
        }
        self.withdraw_access(
            state,
            user,
            None,
            ApproveInput {
                folder_id: None,
                friend_access: false,
                registration_id: notice.registration_id.clone(),
                request_id: approval_request.to_owned(),
                recipient_fingerprint: notice.recipient_fingerprint.clone(),
            },
        )
        .await?;
        Ok(())
    }

    async fn preview_access(
        &self,
        state: &AppState,
        user: Uuid,
        code: &str,
    ) -> Result<Value, ApiError> {
        let code = canonical_code(code)?;
        let _gate = self.gate.lock().await;
        let _policy_gate = state.account_gate.lock().await;
        self.live().await?;
        self.account_allowed(state, user).await?;
        crate::mesh_transport::require_network(state)?;
        let at = now();
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        let attempts: i64 = sqlx::query_scalar(
            "INSERT INTO BluefinDeviceAccessLookups(UserId,WindowStart,Attempts) VALUES(?,?,1)
             ON CONFLICT(UserId) DO UPDATE SET
               Attempts=CASE WHEN WindowStart<=? THEN 1 ELSE Attempts+1 END,
               WindowStart=CASE WHEN WindowStart<=? THEN excluded.WindowStart ELSE WindowStart END
             RETURNING Attempts",
        )
        .bind(guid_to_db(user))
        .bind(at)
        .bind(at - LOOKUP_WINDOW_MS)
        .bind(at - LOOKUP_WINDOW_MS)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        if attempts > MAX_LOOKUPS_PER_WINDOW {
            tx.commit().await.map_err(storage)?;
            return Err(ApiError::ServiceUnavailable(
                "Too many connection code lookups. Try again shortly.".into(),
            ));
        }
        let row = sqlx::query(
            "SELECT * FROM BluefinDeviceAccess WHERE ShortCode=? AND Expires>?
             AND State IN ('pending','approved') AND (UserId IS NULL OR UserId=?)",
        )
        .bind(code)
        .bind(at)
        .bind(guid_to_db(user))
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        let row = row.ok_or_else(invalid_code)?;
        if !self.access_authority_matches(&row) {
            return Err(invalid_code());
        }
        Ok(json!({
            "registrationId":hex(&row.get::<Vec<u8>, _>("Id")),
            "recipientFingerprint":hex(&digest(&row.get::<Vec<u8>, _>("DevicePublicKey"))),
            "libraries":self.local_folder_choices(user).await?["libraries"],
            "deviceLabel":row.get::<String, _>("DeviceLabel"),
            "expiresAtUnixMs":row.get::<i64, _>("Expires")
        }))
    }

    async fn withdraw_access(
        &self,
        state: &AppState,
        user: Uuid,
        friend_parent: Option<&str>,
        input: ApproveInput,
    ) -> Result<Value, ApiError> {
        let registration = id(&input.registration_id)?;
        let operation = id(&input.request_id)?;
        let fingerprint = id(&input.recipient_fingerprint)?;
        let _gate = self.gate.lock().await;
        let _policy_gate = state.account_gate.lock().await;
        self.live().await?;
        self.account_allowed(state, user).await?;
        crate::mesh_transport::require_network(state)?;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        let row = sqlx::query("SELECT * FROM BluefinDeviceAccess WHERE Id=?")
            .bind(registration.to_vec())
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage)?
            .ok_or_else(failed)?;
        let own = guid_to_db(user);
        if friend_parent.is_some()
            && row.get::<Option<String>, _>("ParentSessionId").as_deref() != friend_parent
        {
            return Err(failed());
        }
        if !self.access_authority_matches(&row)
            || digest(&row.get::<Vec<u8>, _>("DevicePublicKey")) != fingerprint
            || row
                .get::<Option<String>, _>("UserId")
                .as_ref()
                .is_some_and(|saved| saved != &own)
            || row
                .get::<Option<Vec<u8>>, _>("ApprovalRequestId")
                .as_deref()
                .is_some_and(|saved| saved != operation.as_slice())
        {
            return Err(failed());
        }
        let saved_state: String = row.get("State");
        let session = row.get::<Option<String>, _>("SessionId");
        let mut targets = Vec::new();
        let mut bearers = vec![];
        if saved_state == "consumed" {
            let session = session.ok_or_else(failed)?;
            // The sponsor owns the grant, but playback belongs to the private viewer.
            // Read that binding before revocation, including on a cleanup retry.
            let (device, viewer) = sqlx::query_as::<_, (String, Option<String>)>(
                "SELECT s.DeviceId,v.ViewerId FROM BluefinMeshSessions s
                 LEFT JOIN BluefinSessionViewers v ON v.SessionId=s.Id
                 WHERE s.Id=? AND s.UserId=? AND s.DevicePublicKey=?",
            )
            .bind(&session)
            .bind(&own)
            .bind(row.get::<Vec<u8>, _>("DevicePublicKey"))
            .fetch_one(&mut *tx)
            .await
            .map_err(storage)?;
            bearers = sqlx::query_as::<_, ferrofin_db::entities::security::DeviceEntity>(
                "SELECT * FROM Devices WHERE DeviceId=?",
            )
            .bind(&device)
            .fetch_all(&mut *tx)
            .await
            .map_err(storage)?;
            sqlx::query("UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id=? AND UserId=?")
                .bind(&session)
                .bind(&own)
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
            targets.push((device, viewer));
            // The delegation trigger also retires the read-only viewers
            // introduced by this friend. Include already retired children
            // so a retry after interrupted cleanup ends stale Now Playing
            // entries too. Match the exact sponsor, session and device.
            let children = sqlx::query_as::<_, (String, Option<String>)>(
                "SELECT s.DeviceId,v.ViewerId FROM BluefinDeviceAccess a
                 JOIN BluefinMeshSessions s ON s.Id=a.SessionId AND s.UserId=a.UserId
                     AND s.DevicePublicKey=a.DevicePublicKey
                 JOIN BluefinSessionViewers v ON v.SessionId=s.Id
                 WHERE a.ParentSessionId=? AND a.UserId=? AND a.State='consumed'
                     AND s.Revoked=1",
            )
            .bind(&session)
            .bind(&own)
            .fetch_all(&mut *tx)
            .await
            .map_err(storage)?;
            targets.extend(children);
        } else if matches!(saved_state.as_str(), "pending" | "approved" | "denied") {
            // A cancellation may win before the approval POST. This tombstone
            // binds the original account and operation, so a late POST cannot grant.
            sqlx::query("UPDATE BluefinDeviceAccess SET State='denied',UserId=?,ApprovalRequestId=? WHERE Id=?")
                .bind(&own).bind(operation.to_vec()).bind(registration.to_vec())
                .execute(&mut *tx).await.map_err(storage)?;
        } else {
            return Err(failed());
        }
        tx.commit().await.map_err(storage)?;
        if !targets.is_empty() {
            self.revocations.send_replace(());
        }
        for bearer in &bearers {
            state.devices.delete_device(bearer).await?;
        }
        // A handoff without an assigned viewer has no guest playback to close.
        for (device, viewer) in targets {
            if let Some(viewer) = viewer
                && let Ok(viewer) = Uuid::parse_str(&viewer)
                && viewer != user
                && !viewer.is_nil()
            {
                self.close_device_sessions(state, viewer, &device).await?;
            }
        }
        Ok(
            json!({"state":"removed","registrationId":input.registration_id,"recipientFingerprint":input.recipient_fingerprint}),
        )
    }

    async fn approve_access(
        &self,
        state: &AppState,
        user: Uuid,
        parent: Option<&str>,
        input: ApproveInput,
    ) -> Result<Value, ApiError> {
        let registration = id(&input.registration_id)?;
        let operation = id(&input.request_id)?;
        let fingerprint = id(&input.recipient_fingerprint)?;
        let _gate = self.gate.lock().await;
        let _policy_gate = state.account_gate.lock().await;
        self.live().await?;
        self.account_allowed(state, user).await?;
        crate::mesh_transport::require_network(state)?;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        let row = sqlx::query("SELECT * FROM BluefinDeviceAccess WHERE Id=?")
            .bind(registration.to_vec())
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage)?
            .ok_or_else(failed)?;
        if !self.access_authority_matches(&row)
            || digest(&row.get::<Vec<u8>, _>("DevicePublicKey")) != fingerprint
        {
            return Err(failed());
        }
        let own = guid_to_db(user);
        // Check the exact parent again inside the writer transaction, including
        // on replay. A friend may issue only a read-only child of this folder.
        let folder = guid_to_db(
            select_folder(&mut tx, user, input.folder_id)
                .await?
                .folder_id,
        );
        let mut approved_expires = now().checked_add(SESSION_MS).ok_or_else(failed)?;
        if let Some(session) = parent {
            let end: i64 = sqlx::query_scalar(
                "SELECT ValidUntil FROM BluefinCurrentSessions p WHERE p.Id=? AND p.UserId=?
                 AND p.ValidUntil>? AND p.DevicePublicKey!=?
                 AND (p.Shared=0 OR (?=0 AND EXISTS (
                     SELECT 1 FROM BluefinFriendSponsors b WHERE b.Id=p.Id AND b.FolderId=?)))")
                .bind(session).bind(&own).bind(now()).bind(row.get::<Vec<u8>, _>("DevicePublicKey"))
                .bind(input.friend_access).bind(&folder)
                .fetch_optional(&mut *tx).await.map_err(storage)?.ok_or_else(failed)?;
            approved_expires = approved_expires.min(end);
        }
        let saved_state: String = row.get("State");
        if matches!(saved_state.as_str(), "approved" | "consumed")
            && row.get::<bool, _>("FriendAccess") == input.friend_access
            && row.get::<Option<String>, _>("FolderId").as_deref() == Some(folder.as_str())
            && row.get::<Option<String>, _>("ParentSessionId").as_deref() == parent
            && row.get::<Option<String>, _>("UserId").as_deref() == Some(own.as_str())
            && row
                .get::<Option<Vec<u8>>, _>("ApprovalRequestId")
                .as_deref()
                == Some(operation.as_slice())
        {
            let result = approval_reply(&row);
            tx.commit().await.map_err(storage)?;
            return Ok(result);
        }
        if saved_state != "pending" || row.get::<i64, _>("Expires") <= now() {
            return Err(used());
        }
        let reused: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM BluefinDeviceAccess WHERE ApprovalRequestId=?)",
        )
        .bind(operation.to_vec())
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        if reused {
            return Err(failed());
        }
        let changed = sqlx::query(
            "UPDATE BluefinDeviceAccess SET State='approved',UserId=?,ApprovalRequestId=?,ApprovedExpires=?,ParentSessionId=?,FolderId=?,FriendAccess=?
             WHERE Id=? AND State='pending' AND Expires>?
               AND NOT EXISTS(SELECT 1 FROM Permissions WHERE UserId=? AND Kind=? AND Value!=0)
               AND EXISTS(SELECT 1 FROM Permissions WHERE UserId=? AND Kind=? AND Value!=0)",
        )
        .bind(&own).bind(operation.to_vec()).bind(approved_expires).bind(parent).bind(&folder).bind(input.friend_access).bind(registration.to_vec()).bind(now())
        .bind(&own).bind(i32::from(PermissionKind::IsDisabled))
        .bind(&own).bind(i32::from(PermissionKind::EnableRemoteAccess))
        .execute(&mut *tx).await.map_err(storage)?.rows_affected();
        if changed != 1 {
            return Err(failed());
        }
        let updated = sqlx::query("SELECT * FROM BluefinDeviceAccess WHERE Id=?")
            .bind(registration.to_vec())
            .fetch_one(&mut *tx)
            .await
            .map_err(storage)?;
        let result = approval_reply(&updated);
        tx.commit().await.map_err(storage)?;
        Ok(result)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewInput {
    short_code: String,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApproveInput {
    #[serde(default)]
    friend_access: bool,
    folder_id: Option<Uuid>,
    registration_id: String,
    request_id: String,
    recipient_fingerprint: String,
}

fn own_account(auth: &ferrofin_traits::options::AuthorizationInfo) -> Result<Uuid, ApiError> {
    if auth.is_api_key {
        return Err(failed());
    }
    auth.user
        .as_ref()
        .and_then(|user| Uuid::parse_str(&user.id).ok())
        .ok_or_else(failed)
}

async fn preview(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(input): Json<PreviewInput>,
) -> Result<Json<Value>, ApiError> {
    let user = own_account(&auth)?;
    Ok(Json(
        owner(&state)?
            .preview_access(&state, user, &input.short_code)
            .await?,
    ))
}

// Only the authenticated transport supplies GrantParent. Resolve the
// library separately from the effective viewer for a read-only introduction.
async fn grant_account(
    state: &AppState,
    auth: &ferrofin_traits::options::AuthorizationInfo,
    parent: Option<&axum::Extension<crate::mesh_transport::GrantParent>>,
) -> Result<Uuid, ApiError> {
    let user = own_account(auth)?;
    let Some(session) = parent else { return Ok(user) };
    let library: String = sqlx::query_scalar(
        "SELECT p.UserId FROM BluefinCurrentSessions p
         WHERE p.Id=?1 AND p.ValidUntil>?2 AND ((p.Shared=0 AND p.UserId=?3)
           OR EXISTS (SELECT 1 FROM BluefinFriendSponsors b WHERE b.Id=p.Id AND b.ViewerId=?3))",
    )
    .bind(&session.0.0).bind(now()).bind(guid_to_db(user))
    .fetch_optional(owner(state)?.db.pool()).await.map_err(storage)?.ok_or_else(failed)?;
    Uuid::parse_str(&library).map_err(|_| failed())
}

// A browser must be able to name the collection before sending a share
// offer. A friend sees only the collection in their own narrowed policy.
async fn libraries(
    State(state): State<AppState>,
    parent: Option<axum::Extension<crate::mesh_transport::GrantParent>>,
    RequireAuth(auth): RequireAuth,
) -> Result<Json<Value>, ApiError> {
    let library = grant_account(&state, &auth, parent.as_ref()).await?;
    let user = own_account(&auth)?;
    let service = owner(&state)?;
    service.account_allowed(&state, user).await?;
    let mut result = service.local_folder_choices(user).await?;
    result["allowFriendAccess"] = json!(library == user);
    Ok(Json(result))
}

async fn approve(
    State(state): State<AppState>,
    parent: Option<axum::Extension<crate::mesh_transport::GrantParent>>,
    RequireAuth(auth): RequireAuth,
    Json(input): Json<ApproveInput>,
) -> Result<Json<Value>, ApiError> {
    let user = grant_account(&state, &auth, parent.as_ref()).await?;
    Ok(Json(
        owner(&state)?.approve_access(&state, user, parent.as_ref().map(|p| p.0.0.as_str()), input).await?,
    ))
}

async fn withdraw(
    State(state): State<AppState>,
    parent: Option<axum::Extension<crate::mesh_transport::GrantParent>>,
    RequireAuth(auth): RequireAuth,
    Json(input): Json<ApproveInput>,
) -> Result<Json<Value>, ApiError> {
    let library = grant_account(&state, &auth, parent.as_ref()).await?;
    let friend = if own_account(&auth)? == library {
        None
    } else {
        Some(parent.as_ref().ok_or_else(failed)?.0.0.as_str())
    };
    Ok(Json(
        owner(&state)?
            .withdraw_access(&state, library, friend, input)
            .await?,
    ))
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/Bluefin/Accounts/Mesh/DeviceAccess/Libraries",
            get(libraries),
        )
        .route("/Bluefin/Accounts/Mesh/DeviceAccess/Preview", post(preview))
        .route("/Bluefin/Accounts/Mesh/DeviceAccess/Approve", post(approve))
        .route(
            "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw",
            post(withdraw),
        )
        .layer(DefaultBodyLimit::max(2048))
}
