-- Only previously consumed handoffs with a current device, viewer, issuer
-- and explicit folder lists are candidates. Device labels never identify
-- a person. A browser introduction is eligible only through a reviewed
-- local root, never by proximity, pending invitations or an automatic rule.
WITH live AS (
 SELECT a.Id,a.SessionId,a.UserId,a.ParentSessionId,v.ViewerId,
   v.CanRequest,v.CanStore, v.VerifiedKey IS NOT NULL AS Saved,
   json_array(hex(a.Id),s.Id,a.UserId,a.ParentSessionId,v.ViewerId,
     hex(a.AuthorityId),a.AuthorityGeneration,hex(a.DevicePublicKey),
     s.Created,s.Expires,a.ApprovedExpires,v.CanRequest,v.CanStore,
     hex(a.ApprovalRequestId),hex(a.ResolveRequestId),hex(v.VerifiedKey)) AS Binding,
   (SELECT group_concat(f.Id,',' ORDER BY f.Id)
    FROM BaseItems f WHERE f.Type='MediaBrowser.Controller.Entities.CollectionFolder'
     AND f.IsFolder=1 AND CASE WHEN json_valid(f.Data)
       THEN lower(json_extract(f.Data,'$.CollectionType')) IN ('movies','tvshows','music') ELSE 0 END
     AND instr(','||upper(oe.Value)||',',','||f.Id||',')>0
     AND instr(','||upper(ve.Value)||',',','||f.Id||',')>0) AS Folders
 FROM BluefinDeviceAccess a
 JOIN BluefinMeshSessions s ON s.Id=a.SessionId AND s.UserId=a.UserId
 JOIN BluefinMeshAuthority t ON t.Id=1 AND t.AuthorityId=a.AuthorityId AND t.Generation=a.AuthorityGeneration
 JOIN BluefinSessionViewers v ON v.SessionId=a.SessionId
 JOIN Users o ON o.Id=a.UserId JOIN Users u ON u.Id=v.ViewerId
 JOIN Preferences oe ON oe.UserId=o.Id AND oe.Kind=5
 JOIN Preferences ve ON ve.UserId=u.Id AND ve.Kind=5
 LEFT JOIN BluefinPasskeyLibraries k ON k.SessionId=s.Id
 WHERE a.State='consumed' AND s.Revoked=0 AND s.DevicePublicKey=a.DevicePublicKey
 AND s.DeviceId='bluefin-mesh:'||s.Id AND s.Created>0 AND s.Expires-s.Created<=2592000000
 AND s.Created<=?1 AND s.Expires>?1
 AND NOT EXISTS (SELECT 1 FROM BluefinMeshSessionRevocations r WHERE r.SessionId=s.Id)
 AND ((v.VerifiedKey IS NULL AND k.SessionId IS NULL)
   OR (k.Verifier=v.VerifiedKey AND EXISTS (SELECT 1 FROM BluefinPasskeyViewers p
     WHERE p.LibraryId=a.UserId AND p.ViewerId=v.ViewerId AND p.Verifier=k.Verifier)))
 AND NOT EXISTS (SELECT 1 FROM Permissions p WHERE p.UserId IN (o.Id,u.Id)
   AND p.Kind IN (0,2,16) AND p.Value!=0)
 AND EXISTS (SELECT 1 FROM Permissions p WHERE p.UserId=o.Id AND p.Kind=4 AND p.Value!=0)
 AND EXISTS (SELECT 1 FROM Permissions p WHERE p.UserId=u.Id AND p.Kind=4 AND p.Value!=0)
 AND NOT EXISTS (SELECT 1 FROM Preferences e WHERE e.UserId IN (o.Id,u.Id)
   AND e.Kind IN (1,2,4,6) AND e.Value!='')
 AND (o.Id=u.Id OR (
   EXISTS (SELECT 1 FROM Permissions p WHERE p.UserId=u.Id AND p.Kind=1 AND p.Value!=0)
   AND NOT EXISTS (SELECT 1 FROM Permissions p WHERE p.UserId=u.Id AND p.Kind=0 AND p.Value!=0)
   AND NOT EXISTS (SELECT 1 FROM BluefinPasskeys k WHERE k.UserId=u.Id)
   AND NOT EXISTS (SELECT 1 FROM BluefinPasskeyViewers p WHERE p.ViewerId=u.Id AND p.LibraryId!=o.Id)
   AND NOT EXISTS (SELECT 1 FROM BluefinMeshSessions other WHERE other.UserId=u.Id)
   AND NOT EXISTS (SELECT 1 FROM BluefinSessionViewers other WHERE other.ViewerId=u.Id AND other.SessionId!=s.Id)
   AND NOT EXISTS (SELECT 1 FROM Devices other WHERE other.UserId=u.Id AND other.DeviceId!=s.DeviceId)))
 AND ((a.ParentSessionId IS NULL AND EXISTS (
    SELECT 1 FROM BluefinDeviceLinkState d JOIN json_each(d.Peers,'$.library_handoffs') h
    WHERE d.Id=1 AND NOT coalesce(json_extract(d.Peers,'$.mesh_paused'),0)
    AND json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id))
    AND json_extract(h.value,'$.notice.requestId')=lower(hex(a.RegisterRequestId))
    AND json_extract(h.value,'$.approvalRequest')=lower(hex(a.ApprovalRequestId))
    AND json_extract(h.value,'$.peer')=json_extract(h.value,'$.notice.peer')
    AND upper(json_extract(h.value,'$.account'))=a.UserId
    AND json_extract(h.value,'$.approved')=1
    AND NOT coalesce(json_extract(h.value,'$.removed'),0)
    AND NOT coalesce(json_extract(h.value,'$.withdrawn'),0)
    AND EXISTS (SELECT 1 FROM json_each(d.Peers,'$.peers') p
      WHERE p.value=coalesce(json_extract(h.value,'$.introducedBy'),json_extract(h.value,'$.peer')))))
   OR (a.ParentSessionId IS NOT NULL AND a.ApprovedExpires>?1
       AND v.CanRequest=0 AND v.CanStore=0 AND v.ViewerId!=a.UserId))
)
SELECT c.SessionId,c.ViewerId,c.UserId,c.Folders,c.Binding,c.Saved,
 c.ParentSessionId IS NOT NULL AS Child,
 (SELECT json_group_array(json_array(f.Id,f.Path,json_extract(f.Data,'$.CollectionType')) ORDER BY f.Id)
  FROM BaseItems f WHERE f.Type='MediaBrowser.Controller.Entities.CollectionFolder' AND f.IsFolder=1
    AND instr(','||c.Folders||',',','||f.Id||',')>0) AS Collections
FROM live c LEFT JOIN live p ON p.SessionId=c.ParentSessionId
WHERE c.Folders IS NOT NULL AND (c.ParentSessionId IS NULL OR
 (p.ParentSessionId IS NULL AND p.UserId=c.UserId AND p.ViewerId!=c.ViewerId
  AND p.Folders=c.Folders AND p.Id!=c.Id AND
  (SELECT DevicePublicKey FROM BluefinDeviceAccess WHERE Id=p.Id)!=
  (SELECT DevicePublicKey FROM BluefinDeviceAccess WHERE Id=c.Id)))
ORDER BY c.SessionId
