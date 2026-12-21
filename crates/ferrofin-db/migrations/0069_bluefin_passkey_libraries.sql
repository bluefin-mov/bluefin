-- Each participating library holds only its own sealed session, a private
-- rendezvous listener and a verifier. No passkey ID, PRF or peer identity.
CREATE TABLE BluefinPasskeyLibraries (
    SessionId TEXT PRIMARY KEY NOT NULL REFERENCES BluefinMeshSessions(Id) ON DELETE CASCADE,
    Listener BLOB NOT NULL UNIQUE CHECK(length(Listener)=32),
    Verifier BLOB NOT NULL CHECK(length(Verifier)=32),
    Sealed TEXT NOT NULL CHECK(length(Sealed) BETWEEN 64 AND 16384)
);
CREATE TRIGGER BluefinPasskeyLibraryRevoke AFTER UPDATE OF Revoked ON BluefinMeshSessions
WHEN NEW.Revoked != 0
BEGIN
    DELETE FROM BluefinPasskeyLibraries WHERE SessionId = NEW.Id;
END;
