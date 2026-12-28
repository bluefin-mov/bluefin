-- A library account may own many collections. A handoff names exactly one.
ALTER TABLE BluefinDeviceAccess ADD COLUMN FolderId TEXT
    CHECK(FolderId IS NULL OR length(FolderId)=36);
CREATE INDEX BluefinDeviceAccessFolder ON BluefinDeviceAccess(FolderId,State);

-- Only ordinary media collections are shareable. Never treat an untyped
-- folder, a virtual view or private photos as an ordinary movie library.
CREATE VIEW BluefinMediaFolders AS
SELECT Id,Name,lower(json_extract(Data,'$.CollectionType')) AS CollectionType
FROM BaseItems
WHERE Type='MediaBrowser.Controller.Entities.CollectionFolder' AND IsFolder=1
  AND CASE WHEN json_valid(Data) THEN lower(json_extract(Data,'$.CollectionType'))
      IN ('movies','tvshows','music') ELSE 0 END;

-- Permissions 16 = all folders, preferences 5 = enabled and 2 = blocked.
-- Only canonical enabled entries authorize. A nonempty legacy exclusion
-- policy must be converted to an explicit allow list before sharing.
CREATE VIEW BluefinEligibleFolders AS
SELECT u.Id AS UserId,f.Id AS FolderId,f.Name,f.CollectionType
FROM Users u JOIN BluefinMediaFolders f
WHERE NOT EXISTS (SELECT 1 FROM Preferences p WHERE p.UserId=u.Id AND p.Kind=2 AND p.Value!='')
  AND (EXISTS (SELECT 1 FROM Permissions p WHERE p.UserId=u.Id AND p.Kind=16 AND p.Value!=0)
    OR EXISTS (SELECT 1 FROM Preferences p WHERE p.UserId=u.Id AND p.Kind=5
      AND instr(','||upper(p.Value)||',',','||f.Id||',')>0));

-- Retain the exact, explicitly restricted single-folder case. The current
-- size of an unrestricted catalog is never evidence of past consent.
UPDATE BluefinDeviceAccess AS a SET FolderId=(
 SELECT f.FolderId FROM BluefinEligibleFolders f
 JOIN Preferences e ON e.UserId=f.UserId AND e.Kind=5 AND upper(e.Value)=f.FolderId
 WHERE f.UserId=a.UserId AND NOT EXISTS (SELECT 1 FROM Permissions p
    WHERE p.UserId=a.UserId AND p.Kind=16 AND p.Value!=0)
) WHERE State IN ('approved','consumed');

-- Check viewer policy as well as sponsor policy on every admission and
-- throughout a response. The viewer may never be the sponsoring account.
CREATE VIEW BluefinScopedViewers AS
SELECT a.SessionId,v.ViewerId,a.FolderId
FROM BluefinDeviceAccess a
JOIN BluefinSessionViewers v ON v.SessionId=a.SessionId AND v.ViewerId!=a.UserId
JOIN BluefinEligibleFolders f ON f.UserId=a.UserId AND f.FolderId=a.FolderId
JOIN Preferences e ON e.UserId=v.ViewerId AND e.Kind=5 AND upper(e.Value)=a.FolderId
WHERE a.State='consumed'
 AND NOT EXISTS (SELECT 1 FROM Permissions p WHERE p.UserId=v.ViewerId
     AND p.Kind IN (0,6,15,16) AND p.Value!=0)
 AND NOT EXISTS (SELECT 1 FROM Preferences p WHERE p.UserId=v.ViewerId
     AND p.Kind IN (1,2,4) AND p.Value!='');

UPDATE BluefinDeviceAccess SET State='denied' WHERE State='approved' AND FolderId IS NULL;
UPDATE BluefinMeshSessions SET Revoked=1 WHERE Revoked=0 AND Id IN
 (SELECT a.SessionId FROM BluefinDeviceAccess a WHERE a.State='consumed' AND
  (a.FolderId IS NULL OR (EXISTS (SELECT 1 FROM BluefinSessionViewers v WHERE v.SessionId=a.SessionId)
   AND NOT EXISTS (SELECT 1 FROM BluefinScopedViewers x WHERE x.SessionId=a.SessionId))));

CREATE TRIGGER BluefinFolderIsImmutable BEFORE UPDATE OF FolderId ON BluefinDeviceAccess
WHEN OLD.State!='pending' AND OLD.FolderId IS NOT NEW.FolderId
BEGIN SELECT RAISE(ABORT,'library selection is immutable'); END;

-- A replacement collection can reuse the deterministic directory id.
-- Revocation on removal or reclassification is therefore terminal.
CREATE TRIGGER BluefinRetireDeletedFolder BEFORE DELETE ON BaseItems
WHEN OLD.Type='MediaBrowser.Controller.Entities.CollectionFolder'
BEGIN
 UPDATE BluefinDeviceAccess SET State='denied' WHERE FolderId=OLD.Id AND State='approved';
 UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id IN
    (SELECT SessionId FROM BluefinDeviceAccess WHERE FolderId=OLD.Id AND State='consumed');
END;
CREATE TRIGGER BluefinRetireChangedFolder BEFORE UPDATE OF Id,Type,IsFolder,Data,Path ON BaseItems
WHEN OLD.Type='MediaBrowser.Controller.Entities.CollectionFolder' AND (
 OLD.Id IS NOT NEW.Id OR OLD.Type IS NOT NEW.Type OR OLD.IsFolder IS NOT NEW.IsFolder
 OR OLD.Path IS NOT NEW.Path OR
 CASE WHEN json_valid(OLD.Data) THEN json_extract(OLD.Data,'$.CollectionType') END IS NOT
 CASE WHEN json_valid(NEW.Data) THEN json_extract(NEW.Data,'$.CollectionType') END)
BEGIN
 UPDATE BluefinDeviceAccess SET State='denied' WHERE FolderId=OLD.Id AND State='approved';
 UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id IN
    (SELECT SessionId FROM BluefinDeviceAccess WHERE FolderId=OLD.Id AND State='consumed');
END;
