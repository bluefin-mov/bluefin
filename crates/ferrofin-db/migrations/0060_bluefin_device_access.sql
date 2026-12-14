-- A durable request locator is not an account credential. Account approval and
-- the receiver's authenticated installation key are both required to consume it.
CREATE TABLE BluefinDeviceAccess (
 Id BLOB PRIMARY KEY CHECK(length(Id)=32),
 RegisterRequestId BLOB NOT NULL UNIQUE CHECK(length(RegisterRequestId)=32),
 RegisterRequestHash BLOB NOT NULL CHECK(length(RegisterRequestHash)=32),
 AuthorityId BLOB NOT NULL CHECK(length(AuthorityId)=32),
 AuthorityGeneration INTEGER NOT NULL CHECK(AuthorityGeneration>0),
 DevicePublicKey BLOB NOT NULL CHECK(length(DevicePublicKey)=1952),
 DeviceLabel TEXT NOT NULL CHECK(length(CAST(DeviceLabel AS BLOB)) BETWEEN 1 AND 128),
 ShortCode TEXT NOT NULL UNIQUE CHECK(length(ShortCode)=8 AND ShortCode NOT GLOB '*[^0123456789ABCDEFGHJKMNPQRSTVWXYZ]*'),
 Created INTEGER NOT NULL CHECK(Created>0),
 Expires INTEGER NOT NULL CHECK(Expires>0),
 State TEXT NOT NULL CHECK(State IN ('pending','approved','consumed','denied')),
 UserId TEXT REFERENCES Users(Id) ON DELETE CASCADE,
 ApprovalRequestId BLOB UNIQUE CHECK(ApprovalRequestId IS NULL OR length(ApprovalRequestId)=32),
 ApprovedExpires INTEGER CHECK(ApprovedExpires IS NULL OR ApprovedExpires>0),
 SessionId TEXT UNIQUE CHECK(SessionId IS NULL OR length(SessionId)=64),
 ResolveRequestId BLOB UNIQUE CHECK(ResolveRequestId IS NULL OR length(ResolveRequestId)=32),
 ResolveRequestHash BLOB CHECK(ResolveRequestHash IS NULL OR length(ResolveRequestHash)=32),
 CHECK(
  (State='pending' AND UserId IS NULL AND ApprovalRequestId IS NULL AND ApprovedExpires IS NULL AND SessionId IS NULL AND ResolveRequestId IS NULL AND ResolveRequestHash IS NULL)
  OR (State='approved' AND UserId IS NOT NULL AND ApprovalRequestId IS NOT NULL AND ApprovedExpires IS NOT NULL AND SessionId IS NULL AND ResolveRequestId IS NULL AND ResolveRequestHash IS NULL)
  OR (State='consumed' AND UserId IS NOT NULL AND ApprovalRequestId IS NOT NULL AND ApprovedExpires IS NOT NULL AND SessionId IS NOT NULL AND ResolveRequestId IS NOT NULL AND ResolveRequestHash IS NOT NULL)
  OR State='denied'
 )
);
CREATE INDEX BluefinDeviceAccessExpiry ON BluefinDeviceAccess(State,Expires);
CREATE INDEX BluefinDeviceAccessApprovedExpiry ON BluefinDeviceAccess(State,ApprovedExpires);
CREATE INDEX BluefinDeviceAccessRecipient ON BluefinDeviceAccess(DevicePublicKey,State,Expires);

CREATE TRIGGER BluefinDeviceAccessIdentityIsImmutable BEFORE UPDATE ON BluefinDeviceAccess
WHEN OLD.Id IS NOT NEW.Id
 OR OLD.RegisterRequestId IS NOT NEW.RegisterRequestId
 OR OLD.RegisterRequestHash IS NOT NEW.RegisterRequestHash
 OR OLD.AuthorityId IS NOT NEW.AuthorityId
 OR OLD.AuthorityGeneration IS NOT NEW.AuthorityGeneration
 OR OLD.DevicePublicKey IS NOT NEW.DevicePublicKey
 OR OLD.DeviceLabel IS NOT NEW.DeviceLabel
 OR OLD.ShortCode IS NOT NEW.ShortCode
 OR OLD.Created IS NOT NEW.Created
BEGIN SELECT RAISE(ABORT,'device access identity is immutable'); END;

CREATE TRIGGER BluefinDeviceAccessApprovalIsImmutable BEFORE UPDATE ON BluefinDeviceAccess
WHEN OLD.UserId IS NOT NULL
 AND (OLD.UserId IS NOT NEW.UserId OR OLD.ApprovalRequestId IS NOT NEW.ApprovalRequestId)
BEGIN SELECT RAISE(ABORT,'device access approval is immutable'); END;

CREATE TRIGGER BluefinDeviceAccessGrantIsImmutable BEFORE UPDATE ON BluefinDeviceAccess
WHEN OLD.SessionId IS NOT NULL
 AND (OLD.SessionId IS NOT NEW.SessionId OR OLD.ResolveRequestId IS NOT NEW.ResolveRequestId
      OR OLD.ResolveRequestHash IS NOT NEW.ResolveRequestHash)
BEGIN SELECT RAISE(ABORT,'device access grant is immutable'); END;

CREATE TRIGGER BluefinDeviceAccessStateIsTerminal BEFORE UPDATE OF State ON BluefinDeviceAccess
WHEN (OLD.State IN ('consumed','denied') AND NEW.State!=OLD.State)
 OR (OLD.State='approved' AND NEW.State='pending')
BEGIN SELECT RAISE(ABORT,'device access request is terminal'); END;

CREATE TABLE BluefinDeviceAccessLookups (
 UserId TEXT PRIMARY KEY REFERENCES Users(Id) ON DELETE CASCADE,
 WindowStart INTEGER NOT NULL,
 Attempts INTEGER NOT NULL CHECK(Attempts>0)
);
