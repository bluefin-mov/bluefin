-- Restore the unchanged approval evidence with no new single-folder or
-- Friend grant. The reviewed set is enforced separately, including on reads.
INSERT INTO BluefinDeviceAccess(Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,
 DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State,UserId,ApprovalRequestId,ApprovedExpires,
 SessionId,ResolveRequestId,ResolveRequestHash,ParentSessionId)
SELECT Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,
 DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State,UserId,ApprovalRequestId,ApprovedExpires,
 SessionId,ResolveRequestId,ResolveRequestHash,ParentSessionId FROM temp.ReviewedAccess;

UPDATE BluefinMeshSessions AS s
SET (IssuedBy,IssuedGeneration)=(SELECT a.AuthorityId,a.AuthorityGeneration
 FROM temp.ReviewedAccess a WHERE a.SessionId=s.Id AND a.DevicePublicKey=s.DevicePublicKey AND a.UserId=s.UserId)
WHERE s.Revoked=0 AND s.Id IN (SELECT SessionId FROM temp.ReviewedAccess);
