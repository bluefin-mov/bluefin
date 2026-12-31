-- An operator can explicitly carry an existing v71 roster across the
-- single-collection cutover. No normal invitation writes these tables.
-- ScopeId denotes a frozen set, never a real CollectionFolder or a wildcard.
CREATE TABLE BluefinRetainedGrants (
 SessionId TEXT PRIMARY KEY NOT NULL REFERENCES BluefinMeshSessions(Id) ON DELETE CASCADE,
 Registration BLOB NOT NULL UNIQUE REFERENCES BluefinDeviceAccess(Id) ON DELETE CASCADE,
 ScopeId TEXT NOT NULL UNIQUE CHECK(length(ScopeId)=36),
 Folders TEXT NOT NULL CHECK(length(Folders)>=36 AND length(Folders)<=9471),
 ViewerId TEXT REFERENCES Users(Id) ON DELETE CASCADE,
 CanRequest INTEGER NOT NULL CHECK(CanRequest IN (0,1)),
 CanStore INTEGER NOT NULL CHECK(CanStore IN (0,1))
);
CREATE TRIGGER BluefinRetainedScopeIsFixed BEFORE UPDATE ON BluefinRetainedGrants
WHEN OLD.ViewerId IS NOT NULL OR NEW.ViewerId IS NULL OR NEW.SessionId!=OLD.SessionId
 OR NEW.Registration!=OLD.Registration OR NEW.ScopeId!=OLD.ScopeId OR NEW.Folders!=OLD.Folders
 OR NEW.CanRequest!=OLD.CanRequest OR NEW.CanStore!=OLD.CanStore
BEGIN SELECT RAISE(ABORT,'reviewed library scope is immutable'); END;

-- A missing or changed collection cannot be restored by reusing its id.
CREATE TRIGGER BluefinRetainedFolderRemoved BEFORE DELETE ON BaseItems
WHEN OLD.Type='MediaBrowser.Controller.Entities.CollectionFolder'
BEGIN
 UPDATE BluefinMeshSessions SET Revoked=1 WHERE Revoked=0 AND Id IN
 (SELECT SessionId FROM BluefinRetainedGrants WHERE instr(','||Folders||',',','||OLD.Id||',')>0);
END;
CREATE TRIGGER BluefinRetainedFolderChanged BEFORE UPDATE OF Id,Type,IsFolder,Data,Path ON BaseItems
WHEN OLD.Type='MediaBrowser.Controller.Entities.CollectionFolder' AND (
 OLD.Id IS NOT NEW.Id OR OLD.Type IS NOT NEW.Type OR OLD.IsFolder IS NOT NEW.IsFolder
 OR OLD.Path IS NOT NEW.Path OR
 CASE WHEN json_valid(OLD.Data) THEN json_extract(OLD.Data,'$.CollectionType') END IS NOT
 CASE WHEN json_valid(NEW.Data) THEN json_extract(NEW.Data,'$.CollectionType') END)
BEGIN
 UPDATE BluefinMeshSessions SET Revoked=1 WHERE Revoked=0 AND Id IN
 (SELECT SessionId FROM BluefinRetainedGrants WHERE instr(','||Folders||',',','||OLD.Id||',')>0);
END;

-- The exact allow list remains subject to the host's live restrictions.
-- A sponsor alias is allowed only as an unprovisioned session. The mint
-- fence and delivery views below require a separate restricted viewer.
CREATE VIEW BluefinRetainedBindings AS
SELECT s.Id,s.DevicePublicKey,s.DeviceId,s.DeviceLabel,s.UserId,t.LiveEpoch,
 g.ScopeId AS FolderId,1 AS Shared,s.Created AS ValidFrom,s.Expires AS ValidUntil,
 t.AuthorityId,t.Generation,a.ParentSessionId,a.ApprovedExpires,g.ViewerId,g.Folders
FROM BluefinRetainedGrants g
JOIN BluefinMeshSessions s ON s.Id=g.SessionId
JOIN BluefinDeviceAccess a ON a.SessionId=s.Id AND a.Id=g.Registration
JOIN BluefinMeshAuthority t ON t.Id=1 AND t.AuthorityId=s.IssuedBy AND t.Generation=s.IssuedGeneration
JOIN BluefinSessionViewers v ON v.SessionId=s.Id
WHERE s.Revoked=0 AND s.Created>0 AND s.Expires>s.Created AND s.Expires-s.Created<=2592000000
 AND s.DeviceId='bluefin-mesh:'||s.Id AND a.UserId=s.UserId AND a.DevicePublicKey=s.DevicePublicKey
 AND a.AuthorityId=t.AuthorityId AND a.AuthorityGeneration=t.Generation
 AND a.State='consumed' AND a.FolderId IS NULL AND a.FriendAccess=0
 AND v.CanRequest=g.CanRequest AND v.CanStore=g.CanStore
 AND (a.ParentSessionId IS NULL OR (v.CanRequest=0 AND v.CanStore=0))
 AND NOT EXISTS (SELECT 1 FROM json_each('["'||replace(g.Folders,',','","')||'"]') f
   WHERE NOT EXISTS (SELECT 1 FROM BluefinEligibleFolders e
     WHERE e.UserId=s.UserId AND e.FolderId=f.value))
 AND ((g.ViewerId IS NULL AND v.ViewerId=s.UserId AND a.ParentSessionId IS NULL)
 OR (g.ViewerId=v.ViewerId AND v.ViewerId!=s.UserId
 AND EXISTS (SELECT 1 FROM Preferences e WHERE e.UserId=v.ViewerId AND e.Kind=5 AND upper(e.Value)=g.Folders)
 AND EXISTS (SELECT 1 FROM Permissions p WHERE p.UserId=v.ViewerId AND p.Kind=4 AND p.Value!=0)
 AND NOT EXISTS (SELECT 1 FROM Permissions p WHERE p.UserId=v.ViewerId
     AND p.Kind IN (0,2,3,5,6,10,11,13,15,16,17,18,21,22,23) AND p.Value!=0)
 AND NOT EXISTS (SELECT 1 FROM Preferences p WHERE p.UserId=v.ViewerId
     AND p.Kind IN (1,2,4,6) AND p.Value!='')));

DROP VIEW BluefinScopedViewers;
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
     AND p.Kind IN (1,2,4) AND p.Value!='')
UNION ALL
SELECT Id,ViewerId,FolderId FROM BluefinRetainedBindings WHERE ViewerId IS NOT NULL;

-- An existing child still depends on its original live parent. A retained
-- grant cannot be a Friend sponsor or authorize a new introduction.
DROP VIEW BluefinVerifiedSessions;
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
                 AND (v.CanRequest!=0 OR v.CanStore!=0 OR v.ViewerId=p.ViewerId))
UNION ALL
SELECT b.Id,b.DevicePublicKey,b.DeviceId,b.DeviceLabel,b.UserId,b.LiveEpoch,b.FolderId,b.Shared,
 CASE WHEN b.ParentSessionId IS NULL THEN b.ValidFrom ELSE max(b.ValidFrom,p.ValidFrom) END,
 CASE WHEN b.ParentSessionId IS NULL THEN b.ValidUntil
      ELSE min(b.ValidUntil,p.ValidUntil,b.ApprovedExpires) END,b.AuthorityId,b.Generation
FROM BluefinRetainedBindings b LEFT JOIN BluefinRetainedBindings p ON p.Id=b.ParentSessionId
WHERE b.ParentSessionId IS NULL OR (p.Id IS NOT NULL AND p.ParentSessionId IS NULL
 AND p.UserId=b.UserId AND p.DevicePublicKey!=b.DevicePublicKey AND p.Folders=b.Folders
 AND p.ViewerId IS NOT b.ViewerId);
