-- A short code locates the original confidential peer invitation. It grants no
-- account or library permission and is bound to one resolving device.
CREATE TABLE BluefinConnectOffers (
 Id BLOB PRIMARY KEY CHECK(length(Id)=32),
 PublishRequestId BLOB NOT NULL UNIQUE CHECK(length(PublishRequestId)=32),
 PublishHash BLOB NOT NULL CHECK(length(PublishHash)=32),
 AuthorityId BLOB NOT NULL CHECK(length(AuthorityId)=32),
 AuthorityGeneration INTEGER NOT NULL CHECK(AuthorityGeneration>0),
 UserId TEXT NOT NULL REFERENCES Users(Id) ON DELETE CASCADE,
 Invitation TEXT NOT NULL CHECK(length(CAST(Invitation AS BLOB)) BETWEEN 1 AND 2048),
 ShortCode TEXT NOT NULL UNIQUE CHECK(length(ShortCode)=8 AND ShortCode NOT GLOB '*[^0123456789ABCDEFGHJKMNPQRSTVWXYZ]*'),
 Created INTEGER NOT NULL CHECK(Created>0),
 Expires INTEGER NOT NULL CHECK(Expires>Created),
 ResolveRequestId BLOB UNIQUE CHECK(ResolveRequestId IS NULL OR length(ResolveRequestId)=32),
 ResolveRequestHash BLOB CHECK(ResolveRequestHash IS NULL OR length(ResolveRequestHash)=32),
 RecipientKey BLOB CHECK(RecipientKey IS NULL OR length(RecipientKey)=1952),
 CHECK((ResolveRequestId IS NULL AND ResolveRequestHash IS NULL AND RecipientKey IS NULL)
    OR (ResolveRequestId IS NOT NULL AND ResolveRequestHash IS NOT NULL AND RecipientKey IS NOT NULL))
);
CREATE INDEX BluefinConnectOffersExpiry ON BluefinConnectOffers(Expires);
CREATE INDEX BluefinConnectOffersOwner ON BluefinConnectOffers(UserId,Expires);

-- One manual-entry namespace. A writer transaction plus these triggers prevents
-- either allocator from creating a code already owned by the other flow.
CREATE TRIGGER BluefinConnectOfferCodeIsUnique BEFORE INSERT ON BluefinConnectOffers
WHEN EXISTS(SELECT 1 FROM BluefinDeviceAccess WHERE ShortCode=NEW.ShortCode)
BEGIN SELECT RAISE(IGNORE); END;
CREATE TRIGGER BluefinDeviceAccessCodeIsUnique BEFORE INSERT ON BluefinDeviceAccess
WHEN EXISTS(SELECT 1 FROM BluefinConnectOffers WHERE ShortCode=NEW.ShortCode)
BEGIN SELECT RAISE(IGNORE); END;

CREATE TRIGGER BluefinConnectOfferIsImmutable BEFORE UPDATE ON BluefinConnectOffers
WHEN OLD.Id IS NOT NEW.Id OR OLD.PublishRequestId IS NOT NEW.PublishRequestId
 OR OLD.PublishHash IS NOT NEW.PublishHash OR OLD.AuthorityId IS NOT NEW.AuthorityId
 OR OLD.AuthorityGeneration IS NOT NEW.AuthorityGeneration OR OLD.UserId IS NOT NEW.UserId
 OR OLD.Invitation IS NOT NEW.Invitation OR OLD.ShortCode IS NOT NEW.ShortCode
 OR OLD.Created IS NOT NEW.Created OR OLD.Expires IS NOT NEW.Expires
BEGIN SELECT RAISE(ABORT,'connection offer is immutable'); END;

CREATE TRIGGER BluefinConnectOfferRecipientIsImmutable BEFORE UPDATE ON BluefinConnectOffers
WHEN OLD.RecipientKey IS NOT NULL AND (
 OLD.RecipientKey IS NOT NEW.RecipientKey OR OLD.ResolveRequestId IS NOT NEW.ResolveRequestId
 OR OLD.ResolveRequestHash IS NOT NEW.ResolveRequestHash)
BEGIN SELECT RAISE(ABORT,'connection offer recipient is immutable'); END;

CREATE TABLE BluefinConnectOfferLookups (
 Bucket BLOB PRIMARY KEY CHECK(length(Bucket)=32),
 WindowStart INTEGER NOT NULL,
 Attempts INTEGER NOT NULL CHECK(Attempts>0)
);
