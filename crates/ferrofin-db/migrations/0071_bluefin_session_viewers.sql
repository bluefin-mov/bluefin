-- A shared library grants access to content. Only the server chooses the
-- personal account for a device session. Deleting a user must fail closed.
CREATE TABLE BluefinSessionViewers (
    SessionId TEXT PRIMARY KEY NOT NULL REFERENCES BluefinMeshSessions(Id) ON DELETE CASCADE,
    ViewerId TEXT REFERENCES Users(Id) ON DELETE SET NULL,
    VerifiedKey BLOB CHECK(VerifiedKey IS NULL OR length(VerifiedKey)=32),
    VerifiedAt INTEGER,
    CanRequest INTEGER NOT NULL DEFAULT 0 CHECK(CanRequest IN (0,1)),
    CanStore INTEGER NOT NULL DEFAULT 0 CHECK(CanStore IN (0,1))
);
CREATE INDEX BluefinSessionViewersByViewer ON BluefinSessionViewers(ViewerId);

-- An authenticated passkey can recover a viewer on another link. Neither
-- the untrusted remember_library verifier nor a device name proves identity.
CREATE TABLE BluefinPasskeyViewers (
    LibraryId TEXT NOT NULL REFERENCES Users(Id) ON DELETE CASCADE,
    Verifier BLOB NOT NULL CHECK(length(Verifier)=32),
    ViewerId TEXT NOT NULL REFERENCES Users(Id) ON DELETE CASCADE,
    PRIMARY KEY(LibraryId, Verifier),
    UNIQUE(LibraryId, ViewerId)
);

-- Plain account enrollment uses the approving account. Handoffs and
-- delegated shares have independent viewers, including after a withdrawal.
CREATE VIEW BluefinSharedSessions AS
SELECT a.SessionId FROM BluefinDeviceAccess a
WHERE a.State='consumed' AND (
    a.ParentSessionId IS NOT NULL
    OR EXISTS(SELECT 1 FROM BluefinSessionViewers v WHERE v.SessionId=a.SessionId)
    OR EXISTS(SELECT 1 FROM BluefinDeviceLinkState d JOIN json_each(d.Peers,'$.library_handoffs') h
        ON json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id)) WHERE d.Id=1)
);

-- Apply the mint fence to the effective viewer. An unassigned device link
-- must never be able to mint an internal token for the sponsoring account.
DROP TRIGGER BluefinMeshMintFence;
CREATE TRIGGER BluefinMeshMintFence BEFORE INSERT ON Devices
WHEN substr(NEW.DeviceId,1,13)='bluefin-mesh:'
BEGIN
 SELECT CASE WHEN NOT EXISTS (
  SELECT 1 FROM BluefinMeshSessions s
   LEFT JOIN BluefinSharedSessions a ON a.SessionId=s.Id
   LEFT JOIN BluefinSessionViewers v ON v.SessionId=s.Id
   WHERE s.DeviceId=NEW.DeviceId AND s.Revoked=0 AND s.Expires>unixepoch()*1000
   AND lower(CASE WHEN a.SessionId IS NULL THEN s.UserId ELSE v.ViewerId END)=lower(NEW.UserId)
 ) THEN RAISE(ABORT,'mesh device grant unavailable') END;
END;

-- Retire the old internal bearer on first assignment without withdrawing the
-- library. Deleting the current user's device still revokes the entire link.
DROP TRIGGER BluefinMeshDeviceRevoked;
CREATE TRIGGER BluefinMeshDeviceRevoked AFTER DELETE ON Devices
WHEN substr(OLD.DeviceId,1,13)='bluefin-mesh:'
BEGIN
 UPDATE BluefinMeshSessions SET Revoked=1 WHERE DeviceId=OLD.DeviceId
 AND NOT EXISTS(SELECT 1 FROM BluefinSessionViewers v WHERE v.SessionId=BluefinMeshSessions.Id
     AND lower(v.ViewerId) != lower(OLD.UserId));
END;
CREATE TRIGGER BluefinViewerAssigned AFTER INSERT ON BluefinSessionViewers
BEGIN
 DELETE FROM Devices WHERE DeviceId=(SELECT DeviceId FROM BluefinMeshSessions WHERE Id=NEW.SessionId)
 AND lower(UserId) != lower(NEW.ViewerId);
END;

CREATE TRIGGER BluefinViewerChanged AFTER UPDATE OF ViewerId ON BluefinSessionViewers
WHEN NEW.ViewerId IS NOT OLD.ViewerId
BEGIN
 DELETE FROM Devices WHERE DeviceId=(SELECT DeviceId FROM BluefinMeshSessions WHERE Id=NEW.SessionId)
 AND (NEW.ViewerId IS NULL OR lower(UserId) != lower(NEW.ViewerId));
END;
