-- Admission and ongoing reads must observe the same issuer, authenticated
-- installation, owner and delegation. Only a direct account session can
-- sponsor a child. A direct handoff's ApprovedExpires is a redemption
-- deadline. A delegated handoff's deadline also bounds its use.
CREATE VIEW BluefinBoundSessions AS
SELECT s.Id, s.DevicePublicKey, s.DeviceId, s.DeviceLabel, s.UserId,
       authority.LiveEpoch, a.FolderId, a.SessionId IS NOT NULL AS Shared,
       CASE WHEN a.ParentSessionId IS NULL THEN s.Created
            ELSE max(s.Created, parent.Created) END AS ValidFrom,
       CASE WHEN a.ParentSessionId IS NULL THEN s.Expires
            ELSE min(s.Expires, parent.Expires, a.ApprovedExpires) END AS ValidUntil
FROM BluefinMeshSessions s
JOIN BluefinMeshAuthority authority ON authority.Id=1
LEFT JOIN BluefinDeviceAccess a ON a.SessionId=s.Id
LEFT JOIN BluefinMeshSessions parent ON parent.Id=a.ParentSessionId
WHERE s.Revoked=0 AND s.Created>0
 AND ((a.SessionId IS NULL AND NOT EXISTS
       (SELECT 1 FROM BluefinSessionViewers v WHERE v.SessionId=s.Id))
      OR (a.State='consumed' AND a.UserId=s.UserId AND a.DevicePublicKey=s.DevicePublicKey
          AND a.AuthorityId=authority.AuthorityId AND a.AuthorityGeneration=authority.Generation
          AND a.FolderId IS NOT NULL
          AND (a.ParentSessionId IS NULL OR
              (parent.Revoked=0 AND parent.Created>0 AND parent.UserId=s.UserId
               AND parent.DevicePublicKey!=s.DevicePublicKey
               AND NOT EXISTS (SELECT 1 FROM BluefinDeviceAccess p WHERE p.SessionId=parent.Id)
               AND NOT EXISTS (SELECT 1 FROM BluefinSessionViewers p WHERE p.SessionId=parent.Id)))));

-- Removing a grant (including by cascading cleanup) must not reclassify
-- its still-live child as an independent login.
CREATE TRIGGER BluefinRetireGrantSession BEFORE DELETE ON BluefinDeviceAccess
WHEN OLD.SessionId IS NOT NULL
BEGIN
 UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id=OLD.SessionId AND Revoked=0;
END;
