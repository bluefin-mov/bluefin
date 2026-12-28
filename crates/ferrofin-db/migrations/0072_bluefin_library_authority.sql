-- DeviceAccess is always a library handoff, even before a viewer has
-- been assigned and after a routing journal has been pruned. DeviceEnroll
-- and independent account login are separate ceremonies. Preserve sessions,
-- receipts and explicit viewer associations, never infer them from a route.
DROP VIEW BluefinSharedSessions;
CREATE VIEW BluefinSharedSessions AS
SELECT SessionId FROM BluefinDeviceAccess WHERE State='consumed';

-- A delegated resource must not outlive its approving session. Existing
-- receipts are immutable. Their advertised end is never an authorization.
UPDATE BluefinMeshSessions AS s
 SET Expires=min(Expires,(SELECT a.ApprovedExpires FROM BluefinDeviceAccess a
       WHERE a.SessionId=s.Id AND a.State='consumed'))
 WHERE EXISTS (SELECT 1 FROM BluefinDeviceAccess a WHERE a.SessionId=s.Id
       AND a.State='consumed' AND a.ParentSessionId IS NOT NULL
       AND a.ApprovedExpires>s.Created AND a.ApprovedExpires<s.Expires);
UPDATE BluefinMeshSessions AS s SET Revoked=1 WHERE Revoked=0 AND EXISTS (
 SELECT 1 FROM BluefinDeviceAccess a WHERE a.SessionId=s.Id
 AND a.State='consumed' AND a.ParentSessionId IS NOT NULL AND (
   a.ApprovedExpires<=s.Created OR
   NOT EXISTS (SELECT 1 FROM BluefinMeshSessions p WHERE p.Id=a.ParentSessionId
    AND p.UserId=s.UserId AND p.Revoked=0 AND p.DevicePublicKey!=s.DevicePublicKey
    AND NOT EXISTS (SELECT 1 FROM BluefinSharedSessions x WHERE x.SessionId=p.Id))
 ));
