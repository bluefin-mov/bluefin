-- Fresh installations authenticate with their own device key to publish a
-- pairing invitation. These records confer no account or library permission.
CREATE TABLE BluefinDeviceConnectOffers (
 Id BLOB PRIMARY KEY CHECK(length(Id)=32),
 PublishRequestId BLOB NOT NULL UNIQUE CHECK(length(PublishRequestId)=32),
 PublishHash BLOB NOT NULL CHECK(length(PublishHash)=32),
 PublisherKey BLOB NOT NULL CHECK(length(PublisherKey)=1952),
 AuthorityId BLOB NOT NULL CHECK(length(AuthorityId)=32),
 AuthorityGeneration INTEGER NOT NULL CHECK(AuthorityGeneration>0),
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
CREATE INDEX BluefinDeviceConnectOffersExpiry ON BluefinDeviceConnectOffers(Expires);
CREATE INDEX BluefinDeviceConnectOffersPublisher ON BluefinDeviceConnectOffers(PublisherKey,Expires);
CREATE TABLE BluefinConnectOfferPublications (
 Bucket BLOB PRIMARY KEY CHECK(length(Bucket)=32),
 WindowStart INTEGER NOT NULL,
 Attempts INTEGER NOT NULL CHECK(Attempts>0)
);
CREATE TRIGGER BluefinDeviceConnectOfferCodeIsUnique BEFORE INSERT ON BluefinDeviceConnectOffers
WHEN EXISTS(SELECT 1 FROM BluefinDeviceAccess WHERE ShortCode=NEW.ShortCode)
 OR EXISTS(SELECT 1 FROM BluefinConnectOffers WHERE ShortCode=NEW.ShortCode)
BEGIN SELECT RAISE(IGNORE); END;
CREATE TRIGGER BluefinAccountOfferCodeExcludesDeviceOffer BEFORE INSERT ON BluefinConnectOffers
WHEN EXISTS(SELECT 1 FROM BluefinDeviceConnectOffers WHERE ShortCode=NEW.ShortCode)
BEGIN SELECT RAISE(IGNORE); END;
CREATE TRIGGER BluefinAccessCodeExcludesDeviceOffer BEFORE INSERT ON BluefinDeviceAccess
WHEN EXISTS(SELECT 1 FROM BluefinDeviceConnectOffers WHERE ShortCode=NEW.ShortCode)
BEGIN SELECT RAISE(IGNORE); END;
CREATE TRIGGER BluefinDeviceConnectOfferIsImmutable BEFORE UPDATE ON BluefinDeviceConnectOffers
WHEN OLD.Id IS NOT NEW.Id OR OLD.PublishRequestId IS NOT NEW.PublishRequestId
 OR OLD.PublishHash IS NOT NEW.PublishHash OR OLD.PublisherKey IS NOT NEW.PublisherKey
 OR OLD.AuthorityId IS NOT NEW.AuthorityId OR OLD.AuthorityGeneration IS NOT NEW.AuthorityGeneration
 OR OLD.Invitation IS NOT NEW.Invitation OR OLD.ShortCode IS NOT NEW.ShortCode
 OR OLD.Created IS NOT NEW.Created OR OLD.Expires IS NOT NEW.Expires
BEGIN SELECT RAISE(ABORT,'device connection offer is immutable'); END;
CREATE TRIGGER BluefinDeviceConnectOfferRecipientIsImmutable BEFORE UPDATE ON BluefinDeviceConnectOffers
WHEN OLD.RecipientKey IS NOT NULL AND (
 OLD.RecipientKey IS NOT NEW.RecipientKey OR OLD.ResolveRequestId IS NOT NEW.ResolveRequestId
 OR OLD.ResolveRequestHash IS NOT NEW.ResolveRequestHash)
BEGIN SELECT RAISE(ABORT,'device connection offer recipient is immutable'); END;
CREATE VIEW BluefinAllConnectOffers AS
 SELECT 0 AS OfferSource,Id,PublishRequestId,PublishHash,NULL AS PublisherKey,AuthorityId,AuthorityGeneration,
 UserId,Invitation,ShortCode,Created,Expires,ResolveRequestId,ResolveRequestHash,RecipientKey FROM BluefinConnectOffers
 UNION ALL
 SELECT 1 AS OfferSource,Id,PublishRequestId,PublishHash,PublisherKey,AuthorityId,AuthorityGeneration,
 NULL AS UserId,Invitation,ShortCode,Created,Expires,ResolveRequestId,ResolveRequestHash,RecipientKey FROM BluefinDeviceConnectOffers;
