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
        if peer.len() != 1952 || !id_valid(session) {
            return Err(failed());
        }
        let viewer = admitted.viewer.map(|v| guid_to_db(v.user));
        let allowed: bool = sqlx::query_scalar(
            r#"WITH RECURSIVE path(session, user, parent, expires, depth) AS (
                SELECT s.Id,s.UserId,a.ParentSessionId,s.Expires,0
                FROM BluefinMeshSessions s LEFT JOIN BluefinDeviceAccess a ON a.SessionId=s.Id
                WHERE s.Id=?1 AND s.Revoked=0 AND s.Expires>?3
                UNION ALL
                SELECT s.Id,s.UserId,a.ParentSessionId,min(path.expires,s.Expires),path.depth+1
                FROM path JOIN BluefinMeshSessions s ON s.Id=path.parent AND s.UserId=path.user
                LEFT JOIN BluefinDeviceAccess a ON a.SessionId=s.Id
                WHERE path.depth=0 AND s.Revoked=0 AND s.Expires>?3
                  AND s.DevicePublicKey!=?2
                  AND NOT EXISTS(SELECT 1 FROM BluefinSharedSessions x WHERE x.SessionId=s.Id)
            ) SELECT EXISTS (
                SELECT 1 FROM BluefinMeshSessions s
                JOIN BluefinMeshAuthority authority ON authority.Id=1
                JOIN Users owner ON owner.Id=s.UserId
                JOIN Users effective ON effective.Id=COALESCE(?6,s.UserId)
                LEFT JOIN BluefinSharedSessions shared ON shared.SessionId=s.Id
                LEFT JOIN BluefinSessionViewers v ON v.SessionId=shared.SessionId
                WHERE s.Id=?1 AND s.DevicePublicKey=?2 AND s.Revoked=0 AND s.Expires>?3
                  AND (shared.SessionId IS NOT NULL)=?12
                  AND authority.LiveEpoch=?4 AND s.UserId=?5 AND s.DeviceId=?11
                  AND EXISTS (SELECT 1 FROM path WHERE parent IS NULL)
                  AND ((?6 IS NULL AND shared.SessionId IS NULL)
                    OR (?6 IS NOT NULL AND shared.SessionId IS NOT NULL
                        AND v.ViewerId=?6 AND v.CanRequest=?7 AND v.CanStore=?8
                        AND EXISTS (SELECT 1 FROM BluefinScopedViewers x
                          WHERE x.SessionId=s.Id AND x.ViewerId=?6)))
                  AND EXISTS (SELECT 1 FROM Permissions p
                    WHERE p.UserId=owner.Id AND p.Kind=?9 AND p.Value!=0)
                  AND NOT EXISTS (SELECT 1 FROM Permissions p
                    WHERE p.UserId=owner.Id AND p.Kind=?10 AND p.Value!=0)
                  AND EXISTS (SELECT 1 FROM Permissions p
                    WHERE p.UserId=effective.Id AND p.Kind=?9 AND p.Value!=0)
                  AND NOT EXISTS (SELECT 1 FROM Permissions p
                    WHERE p.UserId=effective.Id AND p.Kind=?10 AND p.Value!=0)
            )"#,
        )
        .bind(session)
        .bind(peer)
        .bind(now())
        .bind(self.epoch.as_slice())
        .bind(guid_to_db(admitted.library_user))
        .bind(viewer)
        .bind(admitted.viewer.is_some_and(|v| v.requests))
        .bind(admitted.viewer.is_some_and(|v| v.storage))
        .bind(i32::from(PermissionKind::EnableRemoteAccess))
        .bind(i32::from(PermissionKind::IsDisabled))
        .bind(&admitted.device_id)
        .bind(admitted.shared)
        .fetch_one(self.db.pool())
        .await
        .map_err(storage)?;
        if allowed { Ok(()) } else { Err(failed()) }
    }
}
