//! A pinned, durable directory for short peer-connection codes.
//! Full invitations are confidential, are never logged, and retain v2 checks.
use super::*;
use axum::extract::DefaultBodyLimit;
use sqlx::sqlite::SqliteRow;

const OFFER_MS: i64 = 2 * 60 * 60 * 1000;
const LOOKUP_MS: i64 = 60_000;
const PER_KEY_LOOKUPS: i64 = 12;
const GLOBAL_LOOKUPS: i64 = 256;
const MAX_OWN_OFFERS: i64 = 8;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublishInput {
    request_id: String,
    invitation: String,
}

fn request_id(text: &str) -> Result<[u8; 32], ApiError> {
    if !id_valid(text) {
        return Err(failed());
    }
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).map_err(|_| failed())?;
    }
    if bytes == [0; 32] {
        return Err(failed());
    }
    Ok(bytes)
}

fn offer_reply(row: &SqliteRow) -> Value {
    let code: String = row.get("ShortCode");
    json!({"requestId":hex(&row.get::<Vec<u8>,_>("PublishRequestId")),
        "offerId":hex(&row.get::<Vec<u8>,_>("Id")),
        "shortCode":format!("{}-{}", &code[..4], &code[4..]),
        "expiresAtUnixMs":row.get::<i64,_>("Expires")})
}

fn unavailable(request_id: [u8; 32]) -> Result<Value, ApiError> {
    serde_json::to_value(Envelope::new(Response::ConnectOfferNotFound { request_id }))
        .map_err(storage)
}

fn resolved(row: &SqliteRow, request_id: [u8; 32]) -> Result<Value, ApiError> {
    serde_json::to_value(Envelope::new(Response::ConnectOfferResolved {
        request_id,
        invitation: row.get("Invitation"),
        expires_at_unix_ms: u64::try_from(row.get::<i64, _>("Expires")).map_err(storage)?,
    }))
    .map_err(storage)
}

async fn allowed_in_transaction(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    user: &str,
) -> Result<bool, ApiError> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM Users u WHERE u.Id=?
      AND NOT EXISTS(SELECT 1 FROM Permissions p WHERE p.UserId=u.Id AND p.Kind=? AND p.Value!=0)
      AND EXISTS(SELECT 1 FROM Permissions p WHERE p.UserId=u.Id AND p.Kind=? AND p.Value!=0))",
    )
    .bind(user)
    .bind(i32::from(PermissionKind::IsDisabled))
    .bind(i32::from(PermissionKind::EnableRemoteAccess))
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)
}

async fn offer_allowed_in_transaction(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    row: &SqliteRow,
) -> Result<bool, ApiError> {
    match row.get::<Option<String>, _>("UserId") {
        Some(user) => allowed_in_transaction(tx, &user).await,
        None => Ok(row.get::<i64, _>("OfferSource") == 1
            && row
                .get::<Option<Vec<u8>>, _>("PublisherKey")
                .is_some_and(|key| key.len() == 1952)),
    }
}

impl Service {
    fn offer_authority_matches(&self, row: &SqliteRow) -> bool {
        row.get::<Vec<u8>, _>("AuthorityId") == self.authority
            && u64::try_from(row.get::<i64, _>("AuthorityGeneration")).ok() == Some(self.generation)
    }

    async fn publish_offer(
        &self,
        state: &AppState,
        user: Uuid,
        input: PublishInput,
    ) -> Result<Value, ApiError> {
        let operation = request_id(&input.request_id)?;
        let at = now();
        let invite =
            ConnectInvite::parse_at(&input.invitation, u64::try_from(at).map_err(storage)?)
                .map_err(|_| {
                    ApiError::BadRequest(
                        "Use a current Bluefin device connection invitation.".into(),
                    )
                })?;
        invite
            .require_service(bluefin_mesh_connect::device_link::SERVICE)
            .map_err(|_| failed())?;
        if invite.intent != InviteIntent::Login
            || invite.account_hint.is_some()
            || invite.authority_id != invite.endpoint_id
            || invite.expires_at_unix_ms > u64::try_from(at + OFFER_MS).map_err(storage)?
        {
            return Err(failed());
        }
        let canonical = invite.to_code().map_err(|_| failed())?;
        let hash = digest(canonical.as_bytes());
        let expires = i64::try_from(invite.expires_at_unix_ms).map_err(storage)?;
        let _permit = self
            .operations
            .try_acquire()
            .map_err(|_| ApiError::ServiceUnavailable("Please retry shortly.".into()))?;
        let _gate = self.gate.lock().await;
        let _policy_gate = state.account_gate.lock().await;
        self.live().await?;
        self.account_allowed(state, user).await?;
        crate::mesh_transport::require_network(state)?;
        let own = guid_to_db(user);
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        if !allowed_in_transaction(&mut tx, &own).await? {
            return Err(failed());
        }
        if let Some(row) =
            sqlx::query("SELECT * FROM BluefinConnectOffers WHERE PublishRequestId=?")
                .bind(operation.to_vec())
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage)?
        {
            if row.get::<String, _>("UserId") != own
                || row.get::<Vec<u8>, _>("PublishHash") != hash
                || !self.offer_authority_matches(&row)
                || row.get::<i64, _>("Expires") <= now()
            {
                return Err(failed());
            }
            let result = offer_reply(&row);
            tx.commit().await.map_err(storage)?;
            return Ok(result);
        }
        // Retired records cannot authorize anything; discard their bearer material.
        sqlx::query("DELETE FROM BluefinConnectOffers WHERE Expires<=?")
            .bind(now())
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM BluefinConnectOffers")
            .fetch_one(&mut *tx)
            .await
            .map_err(storage)?;
        let owned: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM BluefinConnectOffers WHERE UserId=?")
                .bind(&own)
                .fetch_one(&mut *tx)
                .await
                .map_err(storage)?;
        if total >= MAX_PENDING as i64 || owned >= MAX_OWN_OFFERS {
            return Err(ApiError::ServiceUnavailable(
                "Too many pending connection codes. Try again shortly.".into(),
            ));
        }
        if expires <= now() {
            return Err(used());
        }
        for _ in 0..8 {
            let id = random()?;
            if id == [0; 32] {
                continue;
            }
            let entropy = random()?;
            let code: String = entropy[..8]
                .iter()
                .map(|b| char::from(ALPHABET[usize::from(b & 31)]))
                .collect();
            let inserted = sqlx::query("INSERT INTO BluefinConnectOffers
              (Id,PublishRequestId,PublishHash,AuthorityId,AuthorityGeneration,UserId,Invitation,ShortCode,Created,Expires)
              VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(ShortCode) DO NOTHING")
                .bind(id.to_vec()).bind(operation.to_vec()).bind(hash.to_vec()).bind(self.authority.to_vec())
                .bind(i64::try_from(self.generation).map_err(storage)?).bind(&own).bind(&canonical)
                .bind(&code).bind(at).bind(expires).execute(&mut *tx).await.map_err(storage)?.rows_affected();
            if inserted == 1 {
                let row = sqlx::query("SELECT * FROM BluefinConnectOffers WHERE Id=?")
                    .bind(id.to_vec())
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(storage)?;
                let response = offer_reply(&row);
                tx.commit().await.map_err(storage)?;
                return Ok(response);
            }
        }
        Err(ApiError::ServiceUnavailable(
            "Please retry the connection shortly.".into(),
        ))
    }

    /// Called under the service gate with a transport-verified ML-DSA key.
    pub(super) async fn resolve_offer(
        &self,
        state: &AppState,
        device: DeviceRequest<'_>,
        raw_code: &str,
    ) -> Result<Value, ApiError> {
        crate::mesh_transport::require_network(state)?;
        let code = bluefin_mesh_connect::library_link::normalize_short_code(raw_code)
            .map_err(|_| failed())?;
        let _policy_gate = state.account_gate.lock().await;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        let at = now();
        if let Some(row) =
            sqlx::query("SELECT * FROM BluefinAllConnectOffers WHERE ResolveRequestId=?")
                .bind(device.request_id.to_vec())
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage)?
        {
            if row.get::<Vec<u8>, _>("RecipientKey") != device.peer
                || row.get::<Vec<u8>, _>("ResolveRequestHash") != device.request_hash
                || row.get::<String, _>("ShortCode") != code
            {
                return Err(failed());
            }
            let valid = self.offer_authority_matches(&row)
                && row.get::<i64, _>("Expires") > at
                && offer_allowed_in_transaction(&mut tx, &row).await?;
            let result = if valid {
                resolved(&row, device.request_id)?
            } else {
                unavailable(device.request_id)?
            };
            tx.commit().await.map_err(storage)?;
            return Ok(result);
        }

        // A global bucket bounds rotating-identity attacks; per-key buckets
        // prevent one client from consuming all ordinary lookup capacity.
        sqlx::query("DELETE FROM BluefinConnectOfferLookups WHERE WindowStart<? AND Bucket!=?")
            .bind(at - 2 * LOOKUP_MS)
            .bind(vec![0u8; 32])
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        for (bucket, maximum) in [
            ([0u8; 32], GLOBAL_LOOKUPS),
            (digest(device.peer), PER_KEY_LOOKUPS),
        ] {
            let attempts: i64 = sqlx::query_scalar(
                "INSERT INTO BluefinConnectOfferLookups(Bucket,WindowStart,Attempts)
              VALUES(?,?,1) ON CONFLICT(Bucket) DO UPDATE SET
              WindowStart=CASE WHEN WindowStart<=? THEN excluded.WindowStart ELSE WindowStart END,
              Attempts=CASE WHEN WindowStart<=? THEN 1 ELSE Attempts+1 END RETURNING Attempts",
            )
            .bind(bucket.to_vec())
            .bind(at)
            .bind(at - LOOKUP_MS)
            .bind(at - LOOKUP_MS)
            .fetch_one(&mut *tx)
            .await
            .map_err(storage)?;
            if attempts > maximum {
                tx.commit().await.map_err(storage)?;
                return Err(ApiError::ServiceUnavailable(
                    "Too many code lookups. Please wait a minute and retry.".into(),
                ));
            }
        }
        let row =
            sqlx::query("SELECT * FROM BluefinAllConnectOffers WHERE ShortCode=? AND Expires>?")
                .bind(&code)
                .bind(at)
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage)?;
        let Some(row) = row else {
            tx.commit().await.map_err(storage)?;
            return unavailable(device.request_id);
        };
        if !self.offer_authority_matches(&row)
            || row.get::<Option<Vec<u8>>, _>("RecipientKey").is_some()
            || !offer_allowed_in_transaction(&mut tx, &row).await?
        {
            tx.commit().await.map_err(storage)?;
            return unavailable(device.request_id);
        }
        let update = match row.get::<i64, _>("OfferSource") {
            0 => {
                "UPDATE BluefinConnectOffers SET RecipientKey=?,ResolveRequestId=?,ResolveRequestHash=? WHERE Id=? AND RecipientKey IS NULL AND Expires>?"
            }
            1 => {
                "UPDATE BluefinDeviceConnectOffers SET RecipientKey=?,ResolveRequestId=?,ResolveRequestHash=? WHERE Id=? AND RecipientKey IS NULL AND Expires>?"
            }
            _ => return Err(failed()),
        };
        let changed = sqlx::query(update)
            .bind(device.peer)
            .bind(device.request_id.to_vec())
            .bind(device.request_hash.to_vec())
            .bind(row.get::<Vec<u8>, _>("Id"))
            .bind(now())
            .execute(&mut *tx)
            .await
            .map_err(storage)?
            .rows_affected();
        let result = if changed == 1 {
            resolved(&row, device.request_id)?
        } else {
            unavailable(device.request_id)?
        };
        tx.commit().await.map_err(storage)?;
        Ok(result)
    }
}

async fn publish(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Json(input): Json<PublishInput>,
) -> Result<Json<Value>, ApiError> {
    if auth.is_api_key {
        return Err(failed());
    }
    let user = auth
        .user
        .as_ref()
        .and_then(|user| Uuid::parse_str(&user.id).ok())
        .ok_or_else(failed)?;
    Ok(Json(
        owner(&state)?.publish_offer(&state, user, input).await?,
    ))
}

/// Release builders fetch this descriptor only from their configured trusted
/// HTTPS origin, then ship the pin to every client in that release.
async fn directory(
    State(state): State<AppState>,
) -> Result<Json<bluefin_mesh_connect::connect_directory::ConnectDirectory>, ApiError> {
    crate::mesh_transport::require_network(&state)?;
    let mut address = owner(&state)?.address().clone();
    address
        .direct_addresses
        .retain(|address| match address.ip() {
            std::net::IpAddr::V4(ip) => {
                !ip.is_private() && !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified()
            }
            std::net::IpAddr::V6(ip) => {
                !ip.is_loopback()
                    && !ip.is_unspecified()
                    && !ip.is_unique_local()
                    && !ip.is_unicast_link_local()
            }
        });
    let config = bluefin_mesh_connect::connect_directory::ConnectDirectory {
        version: 1,
        server_address: address,
    };
    config.validate().map_err(|_| {
        ApiError::ServiceUnavailable(
            "Configure a public approved relay before publishing connection codes.".into(),
        )
    })?;
    Ok(Json(config))
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/Bluefin/Connect/Offers", post(publish))
        .route("/Bluefin/Connect/Directory", get(directory))
        .layer(DefaultBodyLimit::max(4096))
}

#[path = "bluefin_device_connect_offers.rs"]
mod device_publication;
