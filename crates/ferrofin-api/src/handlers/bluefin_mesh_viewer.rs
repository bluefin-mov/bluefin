//! A library handoff authorizes media, not access to the issuer's profile.
//! Restoring the sealed session from a passkey restores the same viewer.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Viewer {
    pub(crate) library: Uuid,
    pub(crate) folder: Uuid,
    pub(crate) user: Uuid,
    pub(crate) requests: bool,
    pub(crate) friend_access: bool,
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
            "SELECT v.SessionId, v.ViewerId, v.CanRequest, v.CanStore, a.FriendAccess,
                    coalesce(f.FolderId,g.ScopeId) AS FolderId, x.ViewerId IS NOT NULL AS scoped,
                    CASE WHEN g.ViewerId IS NULL AND v.ViewerId=a.UserId THEN g.Folders END AS Isolate
             FROM BluefinDeviceAccess a
             LEFT JOIN BluefinSessionViewers v ON v.SessionId=a.SessionId
             LEFT JOIN BluefinEligibleFolders f ON f.UserId=a.UserId AND f.FolderId=a.FolderId
             LEFT JOIN BluefinScopedViewers x ON x.SessionId=a.SessionId
             LEFT JOIN BluefinRetainedGrants g ON g.SessionId=a.SessionId AND g.Registration=a.Id
             WHERE a.SessionId=? AND a.State='consumed'",
        )
        .bind(session)
        .fetch_optional(self.db.pool())
        .await
        .map_err(storage)?;
        // Account sign-in already authenticates a viewer directly.
        let Some(row) = row else { return Ok(None) };
        let friend = row.get::<bool, _>("FriendAccess");
        let folder = row
            .get::<Option<String>, _>("FolderId")
            .and_then(|id| Uuid::parse_str(&id).ok())
            .ok_or_else(failed)?;
        let isolate = row.get::<Option<String>, _>("Isolate");
        if isolate.is_none() && row.get::<Option<String>, _>("SessionId").is_some() {
            let user = row
                .get::<Option<String>, _>("ViewerId")
                .and_then(|v| Uuid::parse_str(&v).ok())
                .ok_or_else(failed)?;
            if user == library || !row.get::<bool, _>("scoped") {
                return Err(failed());
            }
            self.account_allowed(state, user).await?;
            return Ok(Some(Viewer {
                library,
                folder,
                user,
                requests: row.get("CanRequest"),
                friend_access: friend,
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
        policy.enable_all_folders = false;
        policy.enabled_folders = match &isolate {
            None => vec![folder],
            Some(ids) => ids
                .split(',')
                .map(Uuid::parse_str)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| failed())?,
        };
        policy.blocked_media_folders = None;
        policy.enable_all_channels = false;
        policy.enabled_channels.clear();
        policy.enable_live_tv_access = false;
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
        if isolate.is_some() {
            // A v71 link could point at the library user. Only a freshly
            // authenticated device may finish moving its own binding to an
            // isolated viewer. Never expose the sponsor during this transition.
            self.isolate_retained_viewer(session, library, folder, user)
                .await?;
            return Ok(Some(Viewer {
                library,
                folder,
                user,
                requests: row.get("CanRequest"),
                storage: row.get("CanStore"),
                friend_access: false,
            }));
        }
        let count = sqlx::query(
            "INSERT INTO BluefinSessionViewers (SessionId,ViewerId,CanRequest,CanStore)
             SELECT s.Id,?,a.FriendAccess,a.FriendAccess FROM BluefinCurrentSessions s
             JOIN BluefinDeviceAccess a ON a.SessionId=s.Id AND a.UserId=s.UserId
             JOIN BluefinEligibleFolders f ON f.UserId=s.UserId AND f.FolderId=a.FolderId
             WHERE s.Id=? AND s.UserId=? AND s.Shared=1 AND s.ValidUntil>?",
        )
        .bind(guid_to_db(user))
        .bind(session)
        .bind(guid_to_db(library))
        .bind(now())
        .execute(self.db.writer())
        .await
        .map_err(storage)?
        .rows_affected();
        if count != 1 || !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM BluefinScopedViewers WHERE SessionId=? AND ViewerId=?)"
        ).bind(session).bind(guid_to_db(user)).fetch_one(self.db.pool()).await.map_err(storage)? {
            return Err(failed());
        }
        Ok(Some(Viewer {
            library,
            folder,
            user,
            requests: friend,
            friend_access: friend,
            storage: friend,
        }))
    }
}

impl Service {
    async fn isolate_retained_viewer(
        &self,
        session: &str,
        library: Uuid,
        scope: Uuid,
        user: Uuid,
    ) -> Result<(), ApiError> {
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        let owner = guid_to_db(library);
        let private = guid_to_db(user);
        let eligible: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM BluefinCurrentSessions s
             JOIN BluefinRetainedGrants g ON g.SessionId=s.Id AND g.ScopeId=s.FolderId
             WHERE s.Id=? AND s.UserId=? AND g.ScopeId=? AND g.ViewerId IS NULL AND s.Shared=1)",
        )
        .bind(session)
        .bind(&owner)
        .bind(guid_to_db(scope))
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        if !eligible || library == user {
            return Err(failed());
        }
        // Update only an existing, verified association for this exact
        // sealed library. Never infer common ownership across devices.
        sqlx::query(
            "UPDATE BluefinPasskeyViewers SET ViewerId=? WHERE LibraryId=? AND ViewerId=?
            AND Verifier IN (SELECT v.VerifiedKey FROM BluefinSessionViewers v
              JOIN BluefinPasskeyLibraries b ON b.SessionId=v.SessionId AND b.Verifier=v.VerifiedKey
              WHERE v.SessionId=? AND v.ViewerId=?)",
        )
        .bind(&private)
        .bind(&owner)
        .bind(&owner)
        .bind(session)
        .bind(&owner)
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        sqlx::query(
            "UPDATE BluefinRetainedGrants SET ViewerId=? WHERE SessionId=? AND ViewerId IS NULL",
        )
        .bind(&private)
        .bind(session)
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        // The standard viewer trigger retires the previous internal token.
        sqlx::query("UPDATE BluefinSessionViewers SET ViewerId=? WHERE SessionId=? AND ViewerId=?")
            .bind(&private)
            .bind(session)
            .bind(&owner)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        let ready: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM BluefinScopedViewers x JOIN BluefinCurrentSessions s
              ON s.Id=x.SessionId AND s.FolderId=x.FolderId JOIN BluefinSessionViewers v ON v.SessionId=s.Id
              WHERE x.SessionId=? AND x.ViewerId=? AND s.UserId=? AND (v.VerifiedKey IS NULL OR
              EXISTS (SELECT 1 FROM BluefinPasskeyViewers p WHERE p.LibraryId=s.UserId
              AND p.Verifier=v.VerifiedKey AND p.ViewerId=x.ViewerId)))")
            .bind(session).bind(private).bind(owner).fetch_one(&mut *tx).await.map_err(storage)?;
        if !ready {
            return Err(failed());
        }
        tx.commit().await.map_err(storage)
    }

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
             FROM BluefinCurrentSessions s JOIN BluefinSessionViewers v ON v.SessionId=s.Id
             LEFT JOIN BluefinPasskeyLibraries b ON b.SessionId=s.Id
             LEFT JOIN BluefinPasskeyViewers p ON p.LibraryId=s.UserId AND p.Verifier=?1
             WHERE s.Id=?2 AND s.DevicePublicKey=?3 AND s.Shared=1 AND s.ValidUntil>?4",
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
        // A passkey may restore a viewer with the same scope. It cannot
        // switch to the sponsor or attach a different collection.
        if known.is_none() && (current == library || stored.is_none()) {
            return Ok(());
        }
        if known.as_ref() == Some(&library) || current == library {
            return Err(failed());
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
        if !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM BluefinScopedViewers WHERE SessionId=? AND ViewerId=?)",
        )
        .bind(session)
        .bind(user)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?
        {
            return Err(failed());
        }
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
        // A retained sponsor alias has no private profile until isolation commits.
        let rows = sqlx::query(
            "SELECT json_extract(h.value,'$.peer.endpoint_id') AS endpoint,s.ValidFrom AS Created,v.VerifiedAt,v.VerifiedKey
             FROM BluefinCurrentSessions s JOIN BluefinSessionViewers v ON v.SessionId=s.Id
             JOIN BluefinScopedViewers x ON x.SessionId=s.Id AND x.ViewerId=v.ViewerId AND x.FolderId=s.FolderId
             JOIN BluefinDeviceAccess a ON a.SessionId=s.Id AND a.State='consumed'
             JOIN BluefinDeviceLinkState d ON d.Id=1 JOIN json_each(d.Peers,'$.library_handoffs') h
                ON json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id))
             WHERE s.Shared=1 AND s.ValidUntil>?1 AND s.UserId=?2 AND a.ParentSessionId IS NULL
               AND v.VerifiedKey IS NOT NULL AND v.VerifiedAt>?3
               AND json_extract(h.value,'$.introducedBy') IS NULL
               AND json_extract(h.value,'$.approved')=1 AND json_extract(h.value,'$.withdrawn')=0
               AND json_extract(h.value,'$.removed')=0 AND coalesce(json_extract(d.Peers,'$.mesh_paused'),0)=0
               AND EXISTS (SELECT 1 FROM json_each(d.Peers,'$.peers') p WHERE p.value=json_extract(h.value,'$.peer'))"
        ).bind(now()).bind(&account).bind(now()-300_000)
          .fetch_all(&mut *tx).await.map_err(storage)?;
        let mut profiles = Vec::new();
        // Legacy LinkAccount commands cannot turn a handoff into account
        // membership. Enroll the device through the account ceremony.
        if confirm.is_some() {
            return Err(failed());
        }
        for r in rows {
            let key: Vec<u8> = r.get("VerifiedKey");
            let alias = hex(&Sha256::new()
                .chain_update(b"bluefin/access-label/v1")
                .chain_update(library.as_bytes())
                .chain_update(&key)
                .finalize()[..6]);
            let endpoint: [u8; 32] =
                serde_json::from_str(&r.get::<String, _>("endpoint")).map_err(storage)?;
            profiles.push(
                json!({"endpoint":endpoint,"account":alias,"created":r.get::<i64,_>("Created"),
                "verified":r.get::<i64,_>("VerifiedAt"),"owner":false}),
            );
        }
        tx.commit().await.map_err(storage)?;
        Ok(json!({"profiles":profiles,"linked":false}))
    }
}
