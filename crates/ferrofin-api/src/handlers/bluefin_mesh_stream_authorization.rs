//! Revalidate a response against current durable policy without resolving a
//! token or rebuilding an account DTO for every eight kilobytes of media.
use super::*;

impl Service {
    /// One SQL statement observes session, account and viewer changes in the
    /// same database snapshot. It is checked before each existing response
    /// record, without a TTL or a cached allow decision. Reads do not take the
    /// mutation gate, and cannot enroll viewers or mint internal tokens.
    pub(crate) async fn authorize_stream_part(
        &self,
        peer: &[u8],
        session: &str,
        admitted: &MeshAuthorization,
    ) -> Result<(), ApiError> {
        self.authorize_record::<true>(peer, session, admitted).await
    }

    // The read pool has no on-acquire hooks. An idle handle can execute
    // the fresh statement directly, without an extra worker ping. Never
    // hold the handle across network I/O, or reuse the previous decision.
    // The ordinary queued path still owns capacity and acquisition timeouts.
    pub(super) async fn authorize_record<const IDLE_FIRST: bool>(
        &self,
        peer: &[u8],
        session: &str,
        admitted: &MeshAuthorization,
    ) -> Result<(), ApiError> {
        if peer.len() != 1952
            || !id_valid(session)
            || !admitted
                .scope
                .matches_viewer(admitted.viewer.map(|v| v.folder.as_u128()))
        {
            return Err(failed());
        }
        self.check_membership(peer, session, admitted.library_user, admitted.viewer)?;
        let viewer = admitted.viewer.map(|v| guid_to_db(v.user));
        // SQLite can replan an indexed comparison when its parameter is
        // rebound. Recompiling this compound view on every 8 KiB record
        // dominates the read. Scalar subqueries keep the plan reusable.
        // All values are still bound afresh, and every execution observes
        // current membership, viewer rights and session validity.
        let query = sqlx::query_as::<_, (i64, i64)>(
            r#"SELECT s.ValidFrom, s.ValidUntil FROM BluefinVerifiedSessions s
                JOIN Users owner ON owner.Id=s.UserId
                JOIN Users effective ON effective.Id=COALESCE((SELECT ?6),s.UserId)
                LEFT JOIN BluefinSessionViewers v ON v.SessionId=s.Id
                WHERE s.Id=(SELECT ?1) AND s.DevicePublicKey=(SELECT ?2) AND s.FolderId IS (SELECT ?3)
                  AND s.AuthorityId=(SELECT ?13) AND s.Generation=(SELECT ?14)
                  AND s.Shared=(SELECT ?12) AND s.LiveEpoch=(SELECT ?4) AND s.UserId=(SELECT ?5)
                  AND s.DeviceId=(SELECT ?11)
                  AND (((SELECT ?6) IS NULL
                  AND s.Shared=0)
                    OR ((SELECT ?6) IS NOT NULL
                  AND s.Shared=1 AND v.ViewerId=(SELECT ?6)
                        AND v.CanRequest=(SELECT ?7) AND v.CanStore=(SELECT ?8)
                        AND EXISTS (SELECT 1 FROM BluefinScopedViewers x
                          WHERE x.SessionId=s.Id AND x.ViewerId=(SELECT ?6) AND x.FolderId=(SELECT ?3))))
                  AND EXISTS (SELECT 1 FROM Permissions p
                    WHERE p.UserId=owner.Id AND p.Kind=(SELECT ?9) AND p.Value!=0)
                  AND NOT EXISTS (SELECT 1 FROM Permissions p
                    WHERE p.UserId=owner.Id AND p.Kind=(SELECT ?10) AND p.Value!=0)
                  AND EXISTS (SELECT 1 FROM Permissions p
                    WHERE p.UserId=effective.Id AND p.Kind=(SELECT ?9) AND p.Value!=0)
                  AND NOT EXISTS (SELECT 1 FROM Permissions p
                    WHERE p.UserId=effective.Id AND p.Kind=(SELECT ?10) AND p.Value!=0)
            "#,
        )
        .bind(session)
        .bind(peer)
        .bind(admitted.viewer.map(|v| guid_to_db(v.folder)))
        .bind(self.epoch.as_slice())
        .bind(guid_to_db(admitted.library_user))
        .bind(viewer)
        .bind(admitted.viewer.is_some_and(|v| v.requests))
        .bind(admitted.viewer.is_some_and(|v| v.storage))
        .bind(i32::from(PermissionKind::EnableRemoteAccess))
        .bind(i32::from(PermissionKind::IsDisabled))
        .bind(&admitted.device_id)
        .bind(admitted.scope.shared())
        .bind(self.authority.as_slice())
        .bind(i64::try_from(self.generation).map_err(storage)?);
        let pool = self.db.pool();
        let (start, end) = match IDLE_FIRST.then(|| pool.try_acquire()).flatten() {
            Some(mut reader) => query.fetch_optional(&mut *reader).await,
            None => query.fetch_optional(pool).await,
        }
        .map_err(storage)?
        .ok_or_else(failed)?;
        if !session_current(start, end, now()) {
            return Err(failed());
        }
        // Custody can expire or a signed withdrawal can land while SQL is
        // pending. Recheck the exact binding before releasing this record.
        self.check_membership(peer, session, admitted.library_user, admitted.viewer)
    }
}
