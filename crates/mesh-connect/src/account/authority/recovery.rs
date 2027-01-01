//! Offline recovery is native only. The public account and current checkpoint
//! must come from independent custody, even when the kit is authentic.
use super::*;
use crate::native::identity::HYBRID_BYTES;
use ledger::{Checkpoint, History};

// The exact age file is signed under both keys, including the recipient header.
// Tag the encrypted seed too. Removing the outer proof must never produce an
// old, migratable 32-byte plaintext.
const ARCHIVE: &[u8] = b"bluefin/connect/account/recovery-archive/v1\0";
const PAYLOAD: &[u8] = b"bluefin/connect/account/recovery-seed/v1\0";
const MAX_ARCHIVE: usize = 8192;

fn message(account: Id, wrapped: &[u8]) -> Vec<u8> {
    [ARCHIVE, &account, wrapped].concat()
}

impl Root {
    pub fn create() -> Result<(Self, Recovery)> {
        let root = Self(DeviceIdentity::generate()?);
        let kit = root.backup()?;
        Ok((root, kit))
    }

    fn backup(&self) -> Result<Recovery> {
        let key = age::pq::Identity::generate();
        let wrapped = {
            let seed = self.0.export_seed();
            let mut plain = Zeroizing::new(Vec::with_capacity(PAYLOAD.len() + seed.len()));
            plain.extend_from_slice(PAYLOAD);
            plain.extend_from_slice(seed.as_ref());
            age::encrypt(&key.to_public(), &plain).map_err(|_| Error::Crypto)?
        };
        let proof = self
            .0
            .sign_hybrid(&message(self.public()?.id(), &wrapped))?;
        let archive = [ARCHIVE, &proof, &wrapped].concat();
        require(archive.len() <= MAX_ARCHIVE)?;
        Ok(Recovery {
            archive,
            credential: key.to_string(),
        })
    }

    /// Open only a signed archive. Legacy imports use [Recovery::upgrade_legacy].
    pub fn recover(expected: Id, archive: &[u8], credential: &SecretString) -> Result<Self> {
        require(archive.len() <= MAX_ARCHIVE)?;
        let (proof, wrapped) = archive
            .strip_prefix(ARCHIVE)
            .and_then(|body| body.split_at_checked(HYBRID_BYTES))
            .filter(|(_, data)| !data.is_empty())
            .ok_or(Error::Authentication)?;
        let root = decrypt(expected, wrapped, credential, PAYLOAD)?;
        root.public()?.verify(&message(expected, wrapped), proof)?;
        Ok(root)
    }
}

fn decrypt(expected: Id, wrapped: &[u8], credential: &SecretString, prefix: &[u8]) -> Result<Root> {
    require(
        (1..=MAX_ARCHIVE).contains(&wrapped.len()) && credential.expose_secret().len() <= 4096,
    )?;
    let key: age::pq::Identity = credential
        .expose_secret()
        .parse()
        .map_err(|_| Error::Authentication)?;
    let plain = Zeroizing::new(age::decrypt(&key, wrapped).map_err(|_| Error::Authentication)?);
    let bytes = plain.strip_prefix(prefix).ok_or(Error::Authentication)?;
    let seed = Zeroizing::new(Id::try_from(bytes).map_err(|_| Error::Authentication)?);
    let root = Root(DeviceIdentity::from_seed(*seed)?);
    require(root.public()?.id() == expected)?;
    Ok(root)
}

impl Recovery {
    /// Explicit native migration after local verification. Verify the entire
    /// independently pinned history and recover only its original root. Export
    /// and reopen both new pieces separately before retiring either old piece.
    /// This creates no local membership and does not revoke other offline copies.
    pub fn upgrade_legacy(&self, trusted: Checkpoint, history: &History) -> Result<Self> {
        let account = history.verify(trusted)?;
        let root = decrypt(account.id(), &self.archive, &self.credential, b"")?;
        require(root.public()? == account.root)?;
        root.backup()
    }
}

// Only for an exact, authenticated pending v1 setup on the original installation.
// Never return a root or use this check to authorize a replacement.
pub(super) fn verify_legacy_pending(
    expected: Id,
    archive: &[u8],
    credential: &SecretString,
) -> Result<()> {
    drop(decrypt(expected, archive, credential, b"")?);
    Ok(())
}
