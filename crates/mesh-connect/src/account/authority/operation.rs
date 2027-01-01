//! One-shot, independently signed review of an authenticated member's grant.
//! The verifier retains the pending challenge. Only the public request and
//! signed decision travel over the authenticated native account channel.
use super::*;
use crate::resource_grant::{Grant, Liveness, Operation, Permit, Scope};
use crate::trust::current_review;
use std::marker::PhantomData;

const REVIEW: &[u8] = b"bluefin/connect/account/operation/v1\0";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub account: Id,
    pub head: Id,
    pub member: Id,
    pub endpoint: Id,
    pub owner_account: Id,
    pub owner: Id,
    pub resource: Id,
    pub operation: u8,
    pub payload: Id,
    grant: Id,
    generation: u64,
    start: u64,
    end: u64,
    binding: Id,
    nonce: Id,
    issued_ms: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    signer: Id,
    proof: Vec<u8>,
}

// The grant issuer and the administrator reviewing the operation can differ.
// Check the authenticated member against the reviewer at both trust boundaries.
fn reviewer_allowed(scope: Scope, member: Id, signer: Id) -> bool {
    !matches!(scope, Scope::AccountOwner | Scope::AccountAdmin)
        && (scope != Scope::DeviceEnroll || signer != member)
}

impl Review {
    fn message(&self, signer: Id) -> Result<Vec<u8>> {
        let encoded = crate::protocol::encode(self)?;
        Ok([REVIEW, &signer, &encoded].concat())
    }
}

/// Deliberately neither serializable nor cloneable. Never reconstruct a
/// pending request from a browser-supplied challenge.
#[must_use]
pub struct Pending<O: Operation>(Review, PhantomData<O>);
impl<O: Operation> Pending<O> {
    pub fn request(&self) -> &Review {
        &self.0
    }
}

/// Values supplied by the resource owner, under its current revocation fence.
pub struct Check<'a> {
    pub owner: Subject,
    pub resource: Id,
    pub payload: Id,
    pub grant: &'a Grant,
    pub live: Liveness,
    pub now_ms: u64,
}
impl Session<'_> {
    fn review<O: Operation>(&self, check: &Check<'_>, nonce: Id, issued_ms: u64) -> Result<Review> {
        let peer = self.subject()?;
        require(
            check.payload != [0; 32] && issued_ms != 0 && current_review(issued_ms, check.now_ms),
        )?;
        // Account membership changes and recovery have their own root and
        // quorum protocols. An operation approval can never replace those.
        require(!matches!(
            O::SCOPE,
            Scope::AccountOwner | Scope::AccountAdmin
        ))?;
        let g = check.grant;
        require(
            g.permit::<O>(check.owner, peer, check.resource, check.now_ms, check.live)
                .is_some(),
        )?;
        Ok(Review {
            account: self.account.id(),
            head: self.account.head(),
            member: self.member.device.id(),
            endpoint: peer.endpoint,
            owner_account: check.owner.account,
            owner: check.owner.endpoint,
            resource: check.resource,
            operation: O::SCOPE as u8,
            payload: check.payload,
            grant: g.id,
            generation: g.generation,
            start: g.not_before_ms,
            end: g.expires_ms,
            binding: self.connection.binding(),
            nonce,
            issued_ms,
        })
    }

    pub fn request_review<O: Operation>(&self, check: &Check<'_>) -> Result<Pending<O>> {
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|_| Error::Randomness)?;
        Ok(Pending(
            self.review::<O>(check, nonce, check.now_ms)?,
            PhantomData,
        ))
    }

    /// Resolve once, with the current grant and authenticated session. Both
    /// the grant and owner snapshot must stay borrowed through the effect.
    pub fn redeem<'a, O: Operation>(
        &'a self,
        pending: Pending<O>,
        decision: Decision,
        check: Check<'a>,
    ) -> Result<Permit<'a, O>> {
        let request = pending.0;
        require(request == self.review::<O>(&check, request.nonce, request.issued_ms)?)?;
        require(reviewer_allowed(O::SCOPE, request.member, decision.signer))?;
        require(self.account.active_role(&decision.signer) == Some(Role::Administrator))?;
        let admin = self
            .account
            .devices
            .get(&decision.signer)
            .ok_or(Error::Authentication)?;
        admin
            .device
            .verify(&request.message(decision.signer)?, &decision.proof)?;
        check
            .grant
            .permit::<O>(
                check.owner,
                self.subject()?,
                check.resource,
                check.now_ms,
                check.live,
            )
            .ok_or(Error::Authentication)
    }
}

impl Account {
    /// The trusted native reviewer displays and confirms the action, target
    /// and exact payload locally. Reject a request from any other account head.
    pub fn review_operation(
        &self,
        admin: &DeviceIdentity,
        request: &Review,
        now_ms: u64,
    ) -> Result<Decision> {
        let signer = PublicKey::of(admin)?.id();
        require(self.active_role(&signer) == Some(Role::Administrator))?;
        require(self.id() == request.account && self.head() == request.head)?;
        let member = self
            .devices
            .get(&request.member)
            .ok_or(Error::Authentication)?;
        require(!member.revoked && member.installation.ed == request.endpoint)?;
        let scope = Scope::decode(request.operation).ok_or(Error::Authentication)?;
        require(reviewer_allowed(scope, request.member, signer))?;
        require(
            request.issued_ms >= request.start
                && request.issued_ms != 0
                && request.generation != 0
                && now_ms < request.end
                && current_review(request.issued_ms, now_ms),
        )?;
        Ok(Decision {
            signer,
            proof: admin.sign_hybrid(&request.message(signer)?)?,
        })
    }
}

#[test]
fn device_enrollment_review_requires_an_independent_signer() {
    let member = [1; 32];
    let mut other = member;
    other[31] = 2;
    assert!(!reviewer_allowed(Scope::DeviceEnroll, member, member));
    assert!(reviewer_allowed(Scope::DeviceEnroll, member, other));
    assert!(reviewer_allowed(Scope::RemoteView, member, member));
    assert!(!reviewer_allowed(Scope::AccountAdmin, member, other));
    assert!(!reviewer_allowed(Scope::AccountOwner, member, other));
}
