//! Detached release metadata. The platform supplies the publisher fingerprint
//! and installed build independently, never from the offered release or peer.
//! A pin is scoped to a single product and distribution channel.
use super::super::super::identity;
use super::{Error, Platform, Release, Result};
use crate::protocol::ML_DSA_65_PUBLIC_KEY_BYTES;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha384};

const KEY: &[u8] = b"bluefin/release/publisher/v1\0";
const MESSAGE: &[u8] = b"bluefin/release/manifest/v1\0";

/// No Deserialize. Only the local updater can choose the trust policy.
pub struct ReleasePolicy {
    publisher: [u8; 32],
    platform: Platform,
    installed: u64,
}
impl ReleasePolicy {
    pub fn new(publisher: [u8; 32], platform: Platform, installed: u64) -> Result<Self> {
        if publisher == [0; 32] || installed == 0 {
            return Err(Error::InvalidFields);
        }
        Ok(Self {
            publisher,
            platform,
            installed,
        })
    }
}

fn fingerprint(ed: &[u8; 32], pq: &[u8]) -> Result<[u8; 32]> {
    if *ed == [0; 32] || pq.len() != ML_DSA_65_PUBLIC_KEY_BYTES {
        return Err(Error::InvalidIdentity);
    }
    let digest = Sha384::new()
        .chain_update(KEY)
        .chain_update(ed)
        .chain_update(pq)
        .finalize();
    Ok(digest[..32].try_into().expect("SHA-384"))
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct SignedRelease {
    version: u8,
    release: Release,
    issued: u64,
    expires: u64,
    ed: [u8; 32],
    pq: Vec<u8>,
    proof: Vec<u8>,
}
impl SignedRelease {
    pub fn expires(&self) -> u64 {
        self.expires
    }

    fn message(&self, pin: &[u8; 32]) -> Result<Vec<u8>> {
        let body = crate::protocol::encode(&self.release)?;
        Ok([
            MESSAGE,
            &[self.version],
            pin,
            &self.issued.to_be_bytes(),
            &self.expires.to_be_bytes(),
            &body,
        ]
        .concat())
    }

    /// Verify against the platform's current protected state again immediately
    /// before installation. A staging receipt does not carry authority.
    pub fn verify(&self, policy: &ReleasePolicy, now: u64) -> Result<&Release> {
        if self.version != 1 || fingerprint(&self.ed, &self.pq)? != policy.publisher {
            return Err(Error::Authentication);
        }
        self.release.validate(policy.platform, policy.installed)?;
        if !crate::trust::fresh_release(
            policy.installed,
            self.release.build,
            self.issued,
            self.expires,
            now,
        ) {
            return Err(Error::Expired);
        }
        identity::verify_hybrid(
            &self.ed,
            &self.pq,
            &self.message(&policy.publisher)?,
            &self.proof,
        )?;
        Ok(&self.release)
    }
}

/// For an offline release process. Never reuse an installation or account seed.
#[cfg(not(target_arch = "wasm32"))]
pub struct Publisher(identity::DeviceIdentity);
#[cfg(not(target_arch = "wasm32"))]
impl Publisher {
    pub fn from_seed(seed: [u8; 32]) -> Result<Self> {
        Ok(Self(identity::DeviceIdentity::from_seed(seed)?))
    }
    pub fn pin(&self) -> Result<[u8; 32]> {
        fingerprint(&self.0.listener_endpoint_id()?, &self.0.public_key())
    }
    pub fn sign(&self, release: Release, issued: u64, expires: u64) -> Result<SignedRelease> {
        let pin = self.pin()?;
        let policy = ReleasePolicy::new(pin, release.platform, 1)?;
        let mut signed = SignedRelease {
            version: 1,
            release,
            issued,
            expires,
            ed: self.0.listener_endpoint_id()?,
            pq: self.0.public_key(),
            proof: Vec::new(),
        };
        signed.proof = self.0.sign_hybrid(&signed.message(&pin)?)?;
        signed.verify(&policy, issued)?;
        Ok(signed)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    #[test]
    fn independent_pin_exact_payload_and_both_signatures_are_required() {
        let publisher = Publisher::from_seed([23; 32]).unwrap();
        let pin = publisher.pin().unwrap();
        let release = Release {
            platform: Platform::Web,
            build: 9,
            bytes: 40,
            sha256: [11; 32],
        };
        let signed = publisher.sign(release.clone(), 20, 50).unwrap();
        let policy = ReleasePolicy::new(pin, Platform::Web, 8).unwrap();
        let encoded = crate::protocol::encode(&signed).unwrap();
        let decoded: SignedRelease = crate::protocol::decode(&encoded).unwrap();
        assert_eq!(decoded.verify(&policy, 20).unwrap(), &release);
        for invalid in [
            ReleasePolicy::new([1; 32], Platform::Web, 8).unwrap(),
            ReleasePolicy::new(pin, Platform::Ios, 8).unwrap(),
            ReleasePolicy::new(pin, Platform::Web, 9).unwrap(),
            ReleasePolicy::new(pin, Platform::Web, 10).unwrap(),
        ] {
            assert!(decoded.verify(&invalid, 21).is_err());
        }
        for now in [0, 19, 50, u64::MAX] {
            assert!(decoded.verify(&policy, now).is_err());
        }
        for mutate in [
            (|m: &mut SignedRelease| m.proof.truncate(64)) as fn(&mut SignedRelease),
            |m| m.proof[0] ^= 1,
            |m| m.proof[64] ^= 1,
            |m| m.pq[0] ^= 1,
            |m| m.ed[0] ^= 1,
            |m| m.release.sha256[0] ^= 1,
            |m| m.release.bytes += 1,
            |m| m.release.build += 1,
            |m| m.issued -= 1,
            |m| m.expires += 1,
            |m| m.version += 1,
        ] {
            let mut forged = decoded.clone();
            mutate(&mut forged);
            assert!(forged.verify(&policy, 21).is_err());
        }
        assert!(publisher.sign(release, 20, u64::MAX).is_err());
    }
}
