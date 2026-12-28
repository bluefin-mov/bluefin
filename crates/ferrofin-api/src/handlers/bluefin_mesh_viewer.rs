//! A library handoff authorizes media, not access to the issuer's profile.
//! Restoring the sealed session from a passkey restores the same viewer.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Viewer {
    pub(crate) library: Uuid,
    pub(crate) user: Uuid,
    pub(crate) requests: bool,
    pub(crate) storage: bool,
}

impl Service {
    // Called under the mesh gate after checking the device key and session.
    pub(super) async fn session_viewer(
        &self,
        state: &AppState,
        session: &str,
        library: Uuid,
    ) -> Result<Option<Viewer>, ApiError> {
        let row = sqlx::query(
            "SELECT v.SessionId, v.ViewerId, v.CanRequest, v.CanStore
             FROM BluefinSharedSessions a LEFT JOIN BluefinSessionViewers v ON v.SessionId=a.SessionId
             WHERE a.SessionId=?",
        ).bind(session).fetch_optional(self.db.pool()).await.map_err(storage)?;
        // Account sign-in already authenticates a viewer directly.
        let Some(row) = row else { return Ok(None) };
        if row.get::<Option<String>, _>("SessionId").is_some() {
            let user = row
                .get::<Option<String>, _>("ViewerId")
                .and_then(|v| Uuid::parse_str(&v).ok())
                .ok_or_else(failed)?;
            // Explicitly linked devices belonging to the library user.
            if user == library && !row.get::<bool, _>("CanRequest") {
                return Ok(None);
            }
            self.account_allowed(state, user).await?;
            return Ok(Some(Viewer {
                library,
                user,
                requests: row.get("CanRequest"),
                storage: row.get("CanStore"),
            }));
        }

        // Start with the library's visibility restrictions and a fresh,
        // inaccessible password. Never copy credentials or personal settings.
        let source = state
            .users
            .get_user_by_id(library)
            .await?
            .ok_or_else(failed)?;
        let mut policy = state
            .users
            .get_user_dto(&source, None)
            .await?
            .policy
            .ok_or_else(failed)?;
        policy.is_administrator = false;
        policy.is_hidden = true;
        policy.enable_shared_device_control = false;
        policy.enable_remote_control_of_other_users = false;
        policy.enable_collection_management = false;
        policy.enable_subtitle_management = false;
        policy.enable_lyric_management = false;
        policy.enable_live_tv_management = false;
        policy.enable_content_downloading = false;
        policy.enable_content_deletion = false;
        policy.enable_content_deletion_from_folders.clear();
        policy.enable_public_sharing = false;
        policy.enable_media_conversion = false;
        policy.invalid_login_attempt_count = 0;
        let name = format!("Viewer-{}", Uuid::new_v4().simple());
        let account = state
            .users
            .create_signup_user(&name, &hex(&random()?))
            .await?;
        let user = Uuid::parse_str(&account.id).map_err(|_| failed())?;
        policy.authentication_provider_id = account.authentication_provider_id;
        policy.password_reset_provider_id = account.password_reset_provider_id;
        state.users.update_policy(user, &policy).await?;
        let count = sqlx::query(
            "INSERT INTO BluefinSessionViewers (SessionId,ViewerId)
             SELECT Id,? FROM BluefinMeshSessions WHERE Id=? AND UserId=? AND Revoked=0 AND Expires>?",
        ).bind(guid_to_db(user)).bind(session).bind(guid_to_db(library)).bind(now())
          .execute(self.db.writer()).await.map_err(storage)?.rows_affected();
        if count != 1 {
            return Err(failed());
        }
        Ok(Some(Viewer {
            library,
            user,
            requests: false,
            storage: false,
        }))
    }
}

impl Service {
    // The storage status command is already signed by the passkey reader over
    // this connection's exporter, session, length and exact command. Call only
    // after verifying that signature and the live device session. A public
    // verifier from an offer is not a credential.
    pub(super) async fn prove_viewer(
        &self,
        session: &str,
        peer: &[u8],
        key: &[u8; 32],
    ) -> Result<(), ApiError> {
        let _guard = self.gate.lock().await;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        let row = sqlx::query(
            "SELECT s.UserId, v.ViewerId, v.VerifiedKey, b.Verifier, p.ViewerId AS known
             FROM BluefinMeshSessions s JOIN BluefinSessionViewers v ON v.SessionId=s.Id
             LEFT JOIN BluefinPasskeyLibraries b ON b.SessionId=s.Id
             LEFT JOIN BluefinPasskeyViewers p ON p.LibraryId=s.UserId AND p.Verifier=?1
             WHERE s.Id=?2 AND s.DevicePublicKey=?3 AND s.Revoked=0 AND s.Expires>?4",
        )
        .bind(key.as_slice())
        .bind(session)
        .bind(peer)
        .bind(now())
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?;
        let Some(row) = row else { return Ok(()) };
        let library: String = row.get("UserId");
        let current = row
            .get::<Option<String>, _>("ViewerId")
            .ok_or_else(failed)?;
        let existing = row.get::<Option<Vec<u8>>, _>("VerifiedKey");
        let stored = row.get::<Option<Vec<u8>>, _>("Verifier");
        let known = row.get::<Option<String>, _>("known");
        if existing.as_deref().is_some_and(|v| v != key)
            || stored.as_deref().is_some_and(|v| v != key)
        {
            return Err(failed());
        }
        // Only the operating system owner can enroll the library's account.
        // An unsigned offer or new browser cannot take it over.
        if known.is_none() && (current == library || stored.is_none()) {
            return Ok(());
        }
        let user = known.as_ref().unwrap_or(&current);
        if *user != current && (existing.is_some() || current == library) {
            return Err(failed());
        }
        if known.is_none() {
            sqlx::query(
                "INSERT INTO BluefinPasskeyViewers(LibraryId,Verifier,ViewerId) VALUES(?,?,?)",
            )
            .bind(&library)
            .bind(key.as_slice())
            .bind(user)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        }
        sqlx::query("UPDATE BluefinSessionViewers SET ViewerId=?,VerifiedKey=?,VerifiedAt=? WHERE SessionId=?")
            .bind(user).bind(key.as_slice()).bind(now()).bind(session)
            .execute(&mut *tx).await.map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(())
    }

    // Local OS control only. Return short, library-scoped confirmation labels,
    // never public keys, passkey identifiers, device keys or bearer material.
    pub(crate) async fn local_profiles(
        &self,
        library: Uuid,
        confirm: Option<&str>,
    ) -> Result<Value, ApiError> {
        let _guard = self.gate.lock().await;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        let account = guid_to_db(library);
        let rows = sqlx::query(
            "SELECT s.Id,json_extract(h.value,'$.peer.endpoint_id') AS endpoint,s.Created,v.VerifiedAt,v.VerifiedKey,v.ViewerId
             FROM BluefinMeshSessions s JOIN BluefinSessionViewers v ON v.SessionId=s.Id
             JOIN BluefinDeviceAccess a ON a.SessionId=s.Id AND a.State='consumed'
             JOIN BluefinDeviceLinkState d ON d.Id=1 JOIN json_each(d.Peers,'$.library_handoffs') h
                ON json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id))
             WHERE s.Revoked=0 AND s.Expires>?1 AND s.UserId=?2 AND a.ParentSessionId IS NULL
               AND v.VerifiedKey IS NOT NULL AND v.VerifiedAt>?3 AND v.ViewerId IS NOT NULL
               AND json_extract(h.value,'$.introducedBy') IS NULL
               AND json_extract(h.value,'$.approved')=1 AND json_extract(h.value,'$.withdrawn')=0
               AND json_extract(h.value,'$.removed')=0 AND coalesce(json_extract(d.Peers,'$.mesh_paused'),0)=0
               AND EXISTS (SELECT 1 FROM json_each(d.Peers,'$.peers') p WHERE p.value=json_extract(h.value,'$.peer'))"
        ).bind(now()).bind(&account).bind(now()-300_000)
          .fetch_all(&mut *tx).await.map_err(storage)?;
        let mut profiles = Vec::new();
        let mut matched = false;
        for r in rows {
            let key: Vec<u8> = r.get("VerifiedKey");
            let session: String = r.get("Id");
            let alias = hex(&Sha256::new()
                .chain_update(b"bluefin/access-label/v1")
                .chain_update(library.as_bytes())
                .chain_update(&key)
                .finalize()[..6]);
            let current: String = r.get("ViewerId");
            if confirm == Some(alias.as_str()) {
                if matched || current == account {
                    return Err(failed());
                }
                if let Some(operator) = managed_storage::owner_pin()?
                    && operator != hex(&key)
                {
                    return Err(failed());
                }
                // Never transfer an established account, or replace a
                // different owner. This is a first-run enrollment only.
                let count = sqlx::query("UPDATE BluefinPasskeyViewers SET ViewerId=?1
                    WHERE LibraryId=?1 AND Verifier=?2 AND ViewerId=?3
                    AND NOT EXISTS(SELECT 1 FROM BluefinPasskeyViewers WHERE LibraryId=?1 AND ViewerId=?1)
                    AND NOT EXISTS(SELECT 1 FROM UserData WHERE UserId=?3)
                    AND NOT EXISTS(SELECT 1 FROM BluefinSessionViewers WHERE ViewerId=?3 AND SessionId!=?4)")
                    .bind(&account).bind(&key).bind(&current).bind(&session)
                    .execute(&mut *tx).await.map_err(storage)?.rows_affected();
                if count != 1 {
                    return Err(failed());
                }
                sqlx::query("UPDATE BluefinSessionViewers SET ViewerId=? WHERE SessionId=?")
                    .bind(&account)
                    .bind(&session)
                    .execute(&mut *tx)
                    .await
                    .map_err(storage)?;
                matched = true;
            }
            let endpoint: [u8; 32] =
                serde_json::from_str(&r.get::<String, _>("endpoint")).map_err(storage)?;
            profiles.push(
                json!({"endpoint":endpoint,"account":alias,"created":r.get::<i64,_>("Created"),
                "verified":r.get::<i64,_>("VerifiedAt"),"owner":current==account}),
            );
        }
        if confirm.is_some() && !matched {
            return Err(failed());
        }
        tx.commit().await.map_err(storage)?;
        Ok(json!({"profiles":profiles,"linked":matched}))
    }
}

// "Mark as my device" requires the pinned owner's signed command. Only
// personal hardware without another verified account may be attached.
impl Service {
    pub(super) async fn enroll_viewer(
        &self,
        library: Uuid,
        registration: &str,
        enabled: bool,
    ) -> Result<(), ApiError> {
        let _gate = self.gate.lock().await;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        let library = guid_to_db(library);
        let session: String = sqlx::query_scalar(
            "SELECT s.Id FROM BluefinDeviceAccess a JOIN BluefinMeshSessions s ON a.SessionId=s.Id
             JOIN BluefinDeviceLinkState d ON d.Id=1 JOIN json_each(d.Peers,'$.library_handoffs') h
               ON json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id))
             WHERE s.UserId=? AND s.Revoked=0 AND s.Expires>? AND lower(hex(a.Id))=?
               AND a.ParentSessionId IS NULL AND a.State='consumed'
               AND json_extract(h.value,'$.introducedBy') IS NULL
               AND json_extract(h.value,'$.removed')=0 AND json_extract(h.value,'$.withdrawn')=0
               AND NOT EXISTS(SELECT 1 FROM BluefinPasskeyLibraries b WHERE b.SessionId=s.Id)
               AND NOT EXISTS(SELECT 1 FROM BluefinSessionViewers v WHERE v.SessionId=s.Id
                  AND (v.VerifiedKey IS NOT NULL OR v.CanRequest=1 OR v.CanStore=1))",
        )
        .bind(&library)
        .bind(now())
        .bind(registration)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        .ok_or_else(failed)?;
        if enabled {
            sqlx::query(
                "INSERT INTO BluefinSessionViewers(SessionId,ViewerId) VALUES(?,?)
                ON CONFLICT(SessionId) DO UPDATE SET ViewerId=excluded.ViewerId",
            )
            .bind(&session)
            .bind(&library)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        } else {
            // The next access provisions an empty viewer before a token can be minted.
            sqlx::query("DELETE FROM BluefinSessionViewers WHERE SessionId=? AND ViewerId=?")
                .bind(&session)
                .bind(&library)
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
        }
        tx.commit().await.map_err(storage)?;
        Ok(())
    }
}
