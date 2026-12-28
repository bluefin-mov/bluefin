//! Owner-side approval for a single authenticated operation. Neither an
//! incoming request nor a browser can supply the trusted key or mint a pending
//! ticket. Hold the ticket on the resource owner until consumption.
use super::{DeviceIdentity, identity::verify_hybrid};
use crate::{Error, Result, resource_grant::Scope, trust::current_review};
use sha2::{Digest, Sha384};

/// Identity and request digests are built locally from authenticated state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Intent {
    pub principal: [u8; 32],
    pub session: [u8; 32],
    pub scope: Scope,
    pub resource: [u8; 32],
}

#[must_use]
pub struct Pending {
    intent: Intent,
    challenge: [u8; 32],
    issued: u64,
}

/// No wire encoding for either type. A reviewer can only answer a challenge
/// created locally and a receipt cannot be reused to authorize another effect.
#[must_use]
pub struct Receipt(Vec<u8>);

impl Pending {
    pub fn new(intent: Intent, now_ms: u64) -> Result<Self> {
        if [intent.principal, intent.session, intent.resource].contains(&[0; 32]) || now_ms == 0 {
            return Err(Error::InvalidFields);
        }
        let mut challenge = [0u8; 32];
        getrandom::fill(&mut challenge).map_err(|_| Error::Randomness)?;
        Ok(Self {
            intent,
            challenge,
            issued: now_ms,
        })
    }

    pub fn current(&self, now_ms: u64) -> bool {
        current_review(self.issued, now_ms)
    }

    fn message(&self) -> [u8; 48] {
        Sha384::new()
            .chain_update(b"bluefin/authority/native-review/v1\0")
            .chain_update(self.challenge)
            .chain_update(self.issued.to_be_bytes())
            .chain_update(self.intent.principal)
            .chain_update(self.intent.session)
            .chain_update([self.intent.scope as u8])
            .chain_update(self.intent.resource)
            .finalize()
            .into()
    }

    /// Only call from the trusted native confirmation surface.
    pub fn approve(&self, owner: &DeviceIdentity, now_ms: u64) -> Result<Receipt> {
        if !self.current(now_ms) {
            return Err(Error::Expired);
        }
        Ok(Receipt(owner.sign_hybrid(&self.message())?))
    }

    /// Consume under the resource owner's lock. Always recheck session,
    /// parent grant and authorization at the protected handler as well.
    pub fn consume(
        self,
        owner: &DeviceIdentity,
        expected: Intent,
        proof: Receipt,
        now_ms: u64,
    ) -> Result<()> {
        if self.intent != expected || !self.current(now_ms) {
            return Err(Error::Authentication);
        }
        verify_hybrid(
            &owner.listener_endpoint_id()?,
            &owner.public_key(),
            &self.message(),
            &proof.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_is_one_intent_session_challenge_and_native_owner() {
        let owner = DeviceIdentity::generate().unwrap();
        let other = DeviceIdentity::generate().unwrap();
        let intent = Intent {
            principal: [1; 32],
            session: [2; 32],
            scope: Scope::LibraryShare,
            resource: [3; 32],
        };
        let new = || Pending::new(intent, 10).unwrap();
        let ticket = new();
        let proof = ticket.approve(&owner, 10).unwrap();
        assert!(new().consume(&owner, intent, proof, 11).is_err());
        for changed in [
            Intent {
                principal: [2; 32],
                ..intent
            },
            Intent {
                session: [3; 32],
                ..intent
            },
            Intent {
                scope: Scope::RemoteInput,
                ..intent
            },
            Intent {
                resource: [4; 32],
                ..intent
            },
        ] {
            let t = new();
            let proof = t.approve(&owner, 11).unwrap();
            assert!(t.consume(&owner, changed, proof, 12).is_err());
        }
        for offset in [0, 64] {
            let t = new();
            let mut proof = t.approve(&owner, 10).unwrap();
            proof.0[offset] ^= 1;
            assert!(t.consume(&owner, intent, proof, 11).is_err());
        }
        let proof = ticket.approve(&other, 10).unwrap();
        assert!(ticket.consume(&owner, intent, proof, 11).is_err());
        for now in [9, 10, 120009, 120010, u64::MAX] {
            let ticket = new();
            let proof = ticket.approve(&owner, 10).unwrap();
            assert_eq!(
                ticket.consume(&owner, intent, proof, now).is_ok(),
                (10..120010).contains(&now)
            );
        }
    }
}
