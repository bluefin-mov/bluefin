-- Only a new, reviewed handoff can allow requests and playback transcoding.
-- Legacy shares retain their existing policy. Withdrawal still ends the session.
ALTER TABLE BluefinDeviceAccess ADD COLUMN FriendAccess INTEGER NOT NULL DEFAULT 0
    CHECK(FriendAccess IN (0,1) AND (FriendAccess=0 OR FolderId IS NOT NULL));

CREATE TRIGGER BluefinFriendAccessIsImmutable BEFORE UPDATE OF FriendAccess ON BluefinDeviceAccess
WHEN OLD.State!='pending' AND OLD.FriendAccess!=NEW.FriendAccess
BEGIN SELECT RAISE(ABORT,'friend access is immutable'); END;

-- A friend can sponsor one further level of read-only access. Keep the
-- verified owner and first-hop sessions separate from the final level so
-- that a guest can never be its own authority, even in a cyclic journal.
DROP VIEW BluefinVerifiedSessions;
CREATE VIEW BluefinFirstHopSessions AS
SELECT b.*, t.AuthorityId, t.Generation
FROM BluefinBoundSessions b JOIN BluefinMeshSessions s ON s.Id=b.Id
JOIN BluefinMeshAuthority t ON t.Id=1 AND t.AuthorityId=s.IssuedBy AND t.Generation=s.IssuedGeneration
WHERE s.DeviceId='bluefin-mesh:'||s.Id AND s.Expires>s.Created AND s.Expires-s.Created<=2592000000
 AND ((b.Shared=0 AND EXISTS (SELECT 1 FROM BluefinDirectEnrollments d WHERE d.Id=b.Id))
 OR (b.Shared=1 AND EXISTS (SELECT 1 FROM BluefinDeviceAccess a
   WHERE a.SessionId=b.Id AND (a.ParentSessionId IS NULL OR
   EXISTS (SELECT 1 FROM BluefinDirectEnrollments d WHERE d.Id=a.ParentSessionId)))));

CREATE VIEW BluefinFriendSponsors AS
SELECT p.*, x.ViewerId FROM BluefinFirstHopSessions p
JOIN BluefinDeviceAccess a ON a.SessionId=p.Id AND a.FriendAccess=1
JOIN BluefinScopedViewers x ON x.SessionId=p.Id AND x.FolderId=p.FolderId
WHERE p.Shared=1
 AND EXISTS (SELECT 1 FROM Permissions r WHERE r.UserId=x.ViewerId AND r.Kind=4 AND r.Value!=0)
 AND NOT EXISTS (SELECT 1 FROM Permissions r WHERE r.UserId=x.ViewerId AND r.Kind=2 AND r.Value!=0);

CREATE VIEW BluefinVerifiedSessions AS
SELECT * FROM BluefinFirstHopSessions
UNION ALL
SELECT s.Id,s.DevicePublicKey,s.DeviceId,s.DeviceLabel,s.UserId,
       p.LiveEpoch,a.FolderId,1,max(s.Created,p.ValidFrom),
       min(s.Expires,p.ValidUntil,a.ApprovedExpires),p.AuthorityId,p.Generation
FROM BluefinMeshSessions s
JOIN BluefinDeviceAccess a ON a.SessionId=s.Id AND a.State='consumed'
JOIN BluefinFriendSponsors p ON p.Id=a.ParentSessionId AND p.FolderId=a.FolderId
WHERE s.Revoked=0 AND s.Created>0 AND s.Expires>s.Created AND s.Expires-s.Created<=2592000000
 AND s.DeviceId='bluefin-mesh:'||s.Id AND p.DevicePublicKey!=s.DevicePublicKey
 AND a.FriendAccess=0 AND a.UserId=p.UserId AND s.UserId=p.UserId
 AND a.DevicePublicKey=s.DevicePublicKey AND s.IssuedBy=p.AuthorityId AND s.IssuedGeneration=p.Generation
 AND a.AuthorityId=p.AuthorityId AND a.AuthorityGeneration=p.Generation
 AND NOT EXISTS (SELECT 1 FROM BluefinSessionViewers v WHERE v.SessionId=s.Id
                 AND (v.CanRequest!=0 OR v.CanStore!=0 OR v.ViewerId=p.ViewerId));
