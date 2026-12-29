-- A login must retain its consumed invitation or approved signup. A library
-- handoff has a different issuer record and cannot sponsor another session.
-- Bind issuance to the durable authority, independently of the process epoch.
ALTER TABLE BluefinMeshSessions ADD COLUMN IssuedBy BLOB
 CHECK(IssuedBy IS NULL OR length(IssuedBy)=32);
ALTER TABLE BluefinMeshSessions ADD COLUMN IssuedGeneration INTEGER
 CHECK(IssuedGeneration IS NULL OR IssuedGeneration>0);

CREATE INDEX BluefinInviteOutcome ON BluefinMeshInvites(OutcomeId,Intent);
CREATE INDEX BluefinSignupSession ON BluefinMeshSignups(SessionId);
CREATE VIEW BluefinEnrollmentProofs AS
SELECT i.OutcomeId AS SessionId,i.UserId,i.ClaimedDevice AS Peer,i.ClaimAuthorityGeneration AS Generation
FROM BluefinMeshInvites i
WHERE i.Intent='login' AND i.State='consumed' AND i.OutcomeId IS NOT NULL
UNION ALL
SELECT u.SessionId,u.UserId,u.DevicePublicKey,i.ClaimAuthorityGeneration
FROM BluefinMeshSignups u JOIN BluefinMeshInvites i ON i.Id=u.InvitationId
WHERE u.State='approved' AND u.SessionId IS NOT NULL AND i.Intent='signup'
 AND i.State='consumed' AND i.OutcomeId=u.Id AND i.ClaimedDevice=u.DevicePublicKey;

-- Older direct approvals lacked a generation. Accept those only under the
-- original generation. Never bind a bare session, viewer or bearer token.
UPDATE BluefinMeshSessions AS s SET (IssuedBy,IssuedGeneration)=(
 SELECT AuthorityId,Generation FROM BluefinMeshAuthority WHERE Id=1)
WHERE EXISTS (SELECT 1 FROM BluefinBoundSessions b
 JOIN BluefinMeshAuthority t ON t.Id=1 WHERE b.Id=s.Id AND (b.Shared=1 OR
 EXISTS (SELECT 1 FROM BluefinEnrollmentProofs p WHERE p.SessionId=s.Id AND p.UserId=s.UserId
 AND p.Peer=s.DevicePublicKey AND COALESCE(p.Generation,1)=t.Generation)));

CREATE VIEW BluefinDirectEnrollments AS
SELECT s.Id FROM BluefinMeshSessions s
JOIN BluefinMeshAuthority t ON t.Id=1 AND t.AuthorityId=s.IssuedBy AND t.Generation=s.IssuedGeneration
WHERE s.Revoked=0 AND s.DeviceId='bluefin-mesh:'||s.Id
 AND s.Created>0 AND s.Expires>s.Created AND s.Expires-s.Created<=2592000000
 AND EXISTS (SELECT 1 FROM BluefinEnrollmentProofs p WHERE p.SessionId=s.Id
  AND p.UserId=s.UserId AND p.Peer=s.DevicePublicKey
  AND (p.Generation IS NULL OR p.Generation=t.Generation))
 AND NOT EXISTS (SELECT 1 FROM BluefinDeviceAccess a WHERE a.SessionId=s.Id)
 AND NOT EXISTS (SELECT 1 FROM BluefinSessionViewers v WHERE v.SessionId=s.Id);

CREATE VIEW BluefinVerifiedSessions AS
SELECT b.*, t.AuthorityId, t.Generation
FROM BluefinBoundSessions b JOIN BluefinMeshSessions s ON s.Id=b.Id
JOIN BluefinMeshAuthority t ON t.Id=1 AND t.AuthorityId=s.IssuedBy AND t.Generation=s.IssuedGeneration
WHERE s.DeviceId='bluefin-mesh:'||s.Id AND s.Expires>s.Created AND s.Expires-s.Created<=2592000000
 AND ((b.Shared=0 AND EXISTS (SELECT 1 FROM BluefinDirectEnrollments d WHERE d.Id=b.Id))
 OR (b.Shared=1 AND EXISTS (SELECT 1 FROM BluefinDeviceAccess a
   WHERE a.SessionId=b.Id AND (a.ParentSessionId IS NULL OR
   EXISTS (SELECT 1 FROM BluefinDirectEnrollments d WHERE d.Id=a.ParentSessionId)))));

-- The clock is evaluated for each SQLite statement, including background
-- listeners. Rust also checks its own clock at admission and on response reads.
CREATE VIEW BluefinCurrentSessions AS SELECT * FROM BluefinVerifiedSessions
WHERE ValidFrom<=CAST(unixepoch('subsec')*1000 AS INTEGER)
 AND ValidUntil>CAST(unixepoch('subsec')*1000 AS INTEGER);

-- Apply the same decision inside the token writer. No bearer may be
-- issued to the sponsor of a handoff, even before a viewer is assigned.
DROP TRIGGER BluefinMeshMintFence;
CREATE TRIGGER BluefinMeshMintFence BEFORE INSERT ON Devices
WHEN substr(NEW.DeviceId,1,13)='bluefin-mesh:'
BEGIN
 SELECT CASE WHEN NOT EXISTS (
  SELECT 1 FROM BluefinCurrentSessions s
  LEFT JOIN BluefinScopedViewers v ON v.SessionId=s.Id AND v.FolderId=s.FolderId
  WHERE s.DeviceId=NEW.DeviceId
   AND lower(CASE WHEN s.Shared=0 THEN s.UserId ELSE v.ViewerId END)=lower(NEW.UserId)
 ) THEN RAISE(ABORT,'mesh device grant unavailable') END;
END;
