-- Preserve the authenticated approving session for onward library shares.
-- Independent logins and owner-issued local approvals have no parent.
ALTER TABLE BluefinDeviceAccess ADD COLUMN ParentSessionId TEXT
    CHECK(ParentSessionId IS NULL OR length(ParentSessionId)=64);
CREATE INDEX BluefinDeviceAccessParent ON BluefinDeviceAccess(ParentSessionId)
    WHERE ParentSessionId IS NOT NULL;
CREATE TRIGGER BluefinDeviceParentIsImmutable BEFORE UPDATE OF ParentSessionId ON BluefinDeviceAccess
WHEN OLD.State!='pending' AND OLD.ParentSessionId IS NOT NEW.ParentSessionId
BEGIN SELECT RAISE(ABORT,'device access parent is immutable'); END;

CREATE TRIGGER BluefinDelegationRevoke AFTER UPDATE OF Revoked ON BluefinMeshSessions
WHEN OLD.Revoked=0 AND NEW.Revoked!=0
BEGIN
    UPDATE BluefinDeviceAccess SET State='denied'
        WHERE ParentSessionId=OLD.Id AND State='approved';
    UPDATE BluefinMeshSessions SET Revoked=1 WHERE Revoked=0 AND Id IN
        (SELECT SessionId FROM BluefinDeviceAccess WHERE ParentSessionId=OLD.Id AND State='consumed');
END;
CREATE TRIGGER BluefinDelegationDelete AFTER DELETE ON BluefinMeshSessions
BEGIN
    UPDATE BluefinDeviceAccess SET State='denied'
        WHERE ParentSessionId=OLD.Id AND State='approved';
    UPDATE BluefinMeshSessions SET Revoked=1 WHERE Revoked=0 AND Id IN
        (SELECT SessionId FROM BluefinDeviceAccess WHERE ParentSessionId=OLD.Id AND State='consumed');
END;
