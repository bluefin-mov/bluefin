//! Native credential envelopes. The platform owns a separate, random wrapping
//! key. Neither this module nor its key type is compiled into the browser.
//! The journal owner provides serialization, durable replacement and rollback
//! protection. Encryption alone cannot detect replay of a complete old vault.
use crate::{Error, Result};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use sha2::Sha384;
use zeroize::Zeroizing;

const DOMAIN: &[u8] = b"bluefin/connect/vault/aes256gcm/v1";
const MAGIC: &[u8; 5] = b"BFCV\x01";
const HEADER: usize = MAGIC.len() + 32 + 12;
const MAX: usize = 512 * 1024;
pub const OVERHEAD: usize = HEADER + 16;

#[derive(Clone, Copy)]
pub enum Record {
    Installation,
    Account(u64),
    Devices(u64),
    Libraries(u64),
    ServerIdentity,
    Membership(u64),
    MemberSecret,
    MembershipAnchor,
    MembershipDelivery(u64),
}

impl Record {
    fn context(self) -> [u8; 9] {
        let (kind, revision) = match self {
            Self::Installation => (1, 0),
            Self::Account(n) => (2, n),
            Self::Devices(n) => (3, n),
            Self::Libraries(n) => (4, n),
            Self::ServerIdentity => (5, 0),
            Self::Membership(n) => (6, n),
            Self::MemberSecret => (7, 0),
            Self::MembershipAnchor => (8, 0),
            Self::MembershipDelivery(n) => (9, n),
        };
        let mut bytes = [kind; 9];
        bytes[1..].copy_from_slice(&revision.to_be_bytes());
        bytes
    }
}

pub struct VaultKey(Zeroizing<[u8; 32]>);

impl VaultKey {
    pub fn generate() -> Result<Self> {
        let mut bytes = Zeroizing::new([0; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|_| Error::Randomness)?;
        Self::from_bytes(bytes)
    }

    pub fn from_bytes(bytes: Zeroizing<[u8; 32]>) -> Result<Self> {
        if *bytes == [0; 32] {
            return Err(Error::InvalidIdentity);
        }
        Ok(Self(bytes))
    }

    /// For the platform's isolated wrapping-key store only.
    pub fn for_storage(&self) -> &[u8; 32] {
        &self.0
    }

    fn key(&self, salt: &[u8], record: Record) -> Result<LessSafeKey> {
        let kdf = hkdf::Hkdf::<Sha384>::new(Some(salt), self.0.as_ref());
        let mut derived = Zeroizing::new([0u8; 32]);
        kdf.expand_multi_info(&[DOMAIN, &record.context()], derived.as_mut())
            .map_err(|_| Error::Crypto)?;
        let key = UnboundKey::new(&AES_256_GCM, derived.as_ref()).map_err(|_| Error::Crypto)?;
        Ok(LessSafeKey::new(key))
    }

    pub fn seal(&self, record: Record, plain: &[u8]) -> Result<Vec<u8>> {
        if plain.is_empty() || plain.len() > MAX {
            return Err(Error::InvalidFields);
        }
        let mut header = [0; HEADER];
        header[..MAGIC.len()].copy_from_slice(MAGIC);
        getrandom::fill(&mut header[MAGIC.len()..]).map_err(|_| Error::Randomness)?;
        let (prefix, nonce) = header.split_at(HEADER - 12);
        let key = self.key(&prefix[MAGIC.len()..], record)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Error::Crypto)?;
        let mut envelope = Zeroizing::new(Vec::with_capacity(OVERHEAD + plain.len()));
        envelope.extend_from_slice(&header);
        envelope.extend_from_slice(plain);
        let tag = key
            .seal_in_place_separate_tag(nonce, Aad::from(header), &mut envelope[HEADER..])
            .map_err(|_| Error::Crypto)?;
        envelope.extend_from_slice(tag.as_ref());
        Ok(std::mem::take(&mut *envelope))
    }

    pub fn open(&self, record: Record, envelope: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        if !(OVERHEAD + 1..=OVERHEAD + MAX).contains(&envelope.len())
            || !envelope.starts_with(MAGIC)
        {
            return Err(Error::Authentication);
        }
        let (header, sealed) = envelope.split_at(HEADER);
        let (prefix, nonce) = header.split_at(HEADER - 12);
        let key = self.key(&prefix[MAGIC.len()..], record)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Error::Crypto)?;
        let mut plain = Zeroizing::new(sealed.to_vec());
        let len = key
            .open_in_place(nonce, Aad::from(header), &mut plain)
            .map_err(|_| Error::Authentication)?
            .len();
        plain.truncate(len);
        Ok(plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_v1_hkdf_sha384_aes256gcm_fixture() {
        // Node crypto.hkdfSync + createCipheriv, with a synthetic key, salt and IV.
        // Freeze the v1 context and byte order independently of seal().
        let key = VaultKey::from_bytes(Zeroizing::new([1; 32])).unwrap();
        let mut envelope = b"BFCV\x01".to_vec();
        envelope.extend_from_slice(&[2; 32]);
        envelope.extend_from_slice(&[3; 12]);
        envelope.extend_from_slice(&[
            92, 142, 226, 153, 76, 177, 77, 138, 225, 202, 68, 48, 222, 192, 92, 155, 225, 243,
            245, 236, 58, 35, 65,
        ]);
        let record = Record::Account(0x0102_0304_0506_0708);
        assert_eq!(&**key.open(record, &envelope).unwrap(), b"fixture");
    }

    #[test]
    fn every_vault_purpose_is_isolated_at_the_same_revision() {
        let key = VaultKey::generate().unwrap();
        let contexts = [
            Record::Installation,
            Record::Account(1),
            Record::Devices(1),
            Record::Libraries(1),
            Record::ServerIdentity,
            Record::Membership(1),
            Record::MemberSecret,
            Record::MembershipAnchor,
            Record::MembershipDelivery(1),
        ];
        for (source, kind) in contexts.iter().enumerate() {
            let sealed = key.seal(*kind, b"fixture").unwrap();
            for (target, destination) in contexts.iter().enumerate() {
                assert_eq!(key.open(*destination, &sealed).is_ok(), source == target);
            }
        }
        assert!(key.seal(Record::MemberSecret, &[]).is_err());
        let bytes = vec![7; MAX + 1];
        assert!(key.seal(Record::MemberSecret, &bytes).is_err());
        let sealed = key.seal(Record::Membership(1), &bytes[..MAX]).unwrap();
        assert_eq!(sealed.len(), MAX + OVERHEAD);
        assert!(key.open(Record::Membership(1), &sealed).is_ok());
        assert!(key.open(Record::Membership(2), &sealed).is_err());
    }

    #[test]
    fn envelope_authenticates_every_byte_the_store_and_revision() {
        let key = VaultKey::generate().unwrap();
        let plain = b"disposable fixture";
        let kind = Record::Account(7);
        let sealed = key.seal(kind, plain).unwrap();
        assert_ne!(key.seal(kind, plain).unwrap(), sealed);
        assert_eq!(&**key.open(kind, &sealed).unwrap(), plain);
        assert!(VaultKey::generate().unwrap().open(kind, &sealed).is_err());
        for other in [
            Record::Account(8),
            Record::Libraries(7),
            Record::Devices(7),
            Record::Installation,
        ] {
            assert!(key.open(other, &sealed).is_err());
        }
        for i in 0..sealed.len() {
            assert!(key.open(kind, &sealed[..i]).is_err());
            let mut changed = sealed.clone();
            changed[i] ^= 1;
            assert!(key.open(kind, &changed).is_err());
        }
    }
}
