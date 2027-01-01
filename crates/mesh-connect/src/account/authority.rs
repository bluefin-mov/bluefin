//! Native-only account authority. An installation key authenticates transport,
//! a separate device key proves membership, and neither is the account root.
//! A trusted native UI must verify the person locally before issuing a change.
//! Persist a verified change with compare-and-swap on the old head before
//! publication. The owner must supply its own pinned account and current head.
//! Network replicas are only sources of signed candidate records.
pub use crate::membership::{PublicKey, Request, Role, SessionProof};
use crate::membership::{digest, session_message};
use crate::{
    Error, Result,
    native::{DeviceIdentity, PqcConnection},
    protocol::ML_DSA_65_PUBLIC_KEY_BYTES,
    resource_grant::Subject,
};
use age::secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

pub mod ledger;
pub mod operation;
pub mod personal_join;
pub mod personal_bootstrap;

type Id = [u8; 32];

const CHANGE: &[u8] = b"bluefin/connect/account/change/v1\0";

const SCREEN_RECEIPT: &[u8] = b"Bluefin personal screen lease v1\0";
const VOTE: &[u8] = b"bluefin/connect/account/recovery-vote/v1\0";
const MAX_TRUSTEES: usize = 8;
const MAX_ENTRIES: usize = 1024;

fn require(valid: bool) -> Result<()> {
    if valid {
        Ok(())
    } else {
        Err(Error::Authentication)
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Enroll(Box<Request>),
    Revoke(Id),
    /// A root or a previously configured quorum replaces all old memberships.
    Recover(Box<Request>),
    /// Only the offline root can select recovery administrators. Use an empty
    /// list and a zero threshold to disable device recovery.
    RecoveryPolicy {
        administrators: Vec<Id>,
        threshold: u8,
    },
}

impl Action {
    // Restrict issuance only. Signed history must still replay unchanged.
    fn require_non_browser_enrollment(&self) -> Result<()> {
        require(!matches!(self, Self::Enroll(r) if r.role() == Role::Browser))
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vote {
    administrator: Id,
    proof: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    previous: Id,
    signer: Id,
    action: Action,
    votes: Vec<Vote>,
    proof: Vec<u8>,
}
impl Change {
    fn message(&self, account: Id) -> Vec<u8> {
        let (tag, subject) = match &self.action {
            Action::Enroll(r) => (1, r.message(self.previous)),
            Action::Revoke(id) => (2, id.to_vec()),
            Action::Recover(r) => (3, r.message(self.previous)),
            Action::RecoveryPolicy {
                administrators,
                threshold,
            } => {
                let mut transcript = vec![*threshold];
                for id in administrators {
                    transcript.extend_from_slice(id);
                }
                (4, transcript)
            }
        };
        [
            CHANGE,
            &account,
            &self.previous,
            &self.signer,
            &[tag],
            &subject,
        ]
        .concat()
    }
}

/// Keep the archive and the credential in separate offline locations.
/// Neither is a device key. No secret conversion is exported through account::call.
///
/// ```compile_fail,E0277
/// use mesh_connect::account::authority::Recovery;
/// fn send_kit(kit: &Recovery) { let _ = serde_json::to_vec(kit); }
/// ```
pub struct Recovery {
    pub archive: Vec<u8>,
    pub credential: SecretString,
}

/// No Clone, serde, Debug or seed export for an open account root.
/// Use the public key in serialized records.
///
/// ```no_run
/// use mesh_connect::account::authority::Root;
/// fn public_record(root: &Root) { let _ = serde_json::to_vec(&root.public().unwrap()); }
/// ```
/// ```compile_fail,E0277
/// use mesh_connect::account::authority::Root;
/// fn send_root(root: &Root) { let _ = serde_json::to_vec(root); }
/// ```
/// ```compile_fail,E0599
/// use mesh_connect::account::authority::Root;
/// fn export_seed(root: &Root) { let _ = root.export_seed(); }
/// ```
pub struct Root(DeviceIdentity);
impl Root {
    pub fn create() -> Result<(Self, Recovery)> {
        let root = Self(DeviceIdentity::generate()?);
        let key = age::pq::Identity::generate();
        let seed = root.0.export_seed();
        let archive = age::encrypt(&key.to_public(), seed.as_ref()).map_err(|_| Error::Crypto)?;
        let credential = key.to_string();
        Ok((
            root,
            Recovery {
                archive,
                credential,
            },
        ))
    }
    pub fn public(&self) -> Result<PublicKey> {
        PublicKey::of(&self.0)
    }
    pub fn recover(expected: Id, archive: &[u8], credential: &SecretString) -> Result<Self> {
        require(
            !archive.is_empty()
                && archive.len() <= 8192
                && credential.expose_secret().len() <= 4096,
        )?;
        let key: age::pq::Identity = credential
            .expose_secret()
            .parse()
            .map_err(|_| Error::Authentication)?;
        let plain = Zeroizing::new(age::decrypt(&key, archive).map_err(|_| Error::Authentication)?);
        let seed =
            Zeroizing::new(<Id>::try_from(plain.as_slice()).map_err(|_| Error::Authentication)?);
        let root = Self(DeviceIdentity::from_seed(*seed)?);
        require(root.public()?.id() == expected)?;
        Ok(root)
    }
    pub fn approve(&self, account: &Account, action: Action) -> Result<Change> {
        action.require_non_browser_enrollment()?;
        require(self.public()? == account.root)?;
        account.sign(&self.0, action, Vec::new())
    }
}

struct Member {
    device: PublicKey,
    installation: PublicKey,
    role: Role,
    revoked: bool,
}

pub struct Account {
    root: PublicKey,
    head: Id,
    devices: BTreeMap<Id, Member>,
    recovery: Option<(Vec<Id>, u8)>,
}
impl Account {
    /// Start only from an independently pinned root. A recovery archive or a
    /// replica must never choose the expected account or rollback checkpoint.
    pub fn new(root: PublicKey, expected: Id) -> Result<Self> {
        require(root.id() == expected && root.pq.len() == ML_DSA_65_PUBLIC_KEY_BYTES)?;
        Ok(Self {
            root,
            head: expected,
            devices: BTreeMap::new(),
            recovery: None,
        })
    }
    pub fn id(&self) -> Id {
        self.root.id()
    }
    pub fn head(&self) -> Id {
        self.head
    }
    /// Used only to select the membership to verify on an authenticated
    /// transport. A matching key is never sufficient for account admission.
    pub fn active_installation(&self, device: &Id) -> Option<&[u8]> {
        self.devices
            .get(device)
            .filter(|d| !d.revoked)
            .map(|d| d.installation.pq.as_slice())
    }
    pub(crate) fn active_installation_id(&self, device: &Id) -> Option<Id> {
        self.devices.get(device).filter(|m| !m.revoked).map(|m| m.installation.id())
    }
    pub fn active_role(&self, device: &Id) -> Option<Role> {
        self.devices
            .get(device)
            .filter(|d| !d.revoked)
            .map(|d| d.role)
    }
    pub fn approve(&self, administrator: &DeviceIdentity, action: Action) -> Result<Change> {
        action.require_non_browser_enrollment()?;
        self.approve_as_administrator(administrator, action)
    }
    fn approve_browser(
        &self,
        administrator: &DeviceIdentity,
        request: Request,
        paired_installation: Id,
    ) -> Result<Change> {
        require(
            request.role() == Role::Browser && request.installation_id() == paired_installation,
        )?;
        self.approve_as_administrator(administrator, Action::Enroll(Box::new(request)))
    }
    fn approve_as_administrator(
        &self,
        administrator: &DeviceIdentity,
        action: Action,
    ) -> Result<Change> {
        require(
            self.active_role(&PublicKey::of(administrator)?.id()) == Some(Role::Administrator),
        )?;
        self.sign(administrator, action, Vec::new())
    }
    fn vote_message(&self, replacement: &Request) -> Vec<u8> {
        [VOTE, &self.id(), &replacement.message(self.head)].concat()
    }
    fn trustee(&self, id: &Id) -> Result<&PublicKey> {
        let (allowed, _) = self.recovery.as_ref().ok_or(Error::Authentication)?;
        require(allowed.contains(id) && self.active_role(id) == Some(Role::Administrator))?;
        Ok(&self.devices.get(id).ok_or(Error::Authentication)?.device)
    }
    /// Confirm the exact replacement on each independent native device.
    /// A vote is valid for this account head and these two fresh keys only.
    pub fn vote(&self, signer: &DeviceIdentity, replacement: &Request) -> Result<Vote> {
        let administrator = PublicKey::of(signer)?.id();
        self.trustee(&administrator)?;
        require(replacement.role == Role::Administrator)?;
        let message = replacement.message(self.head);
        replacement
            .device
            .verify(&message, &replacement.device_proof)?;
        replacement
            .installation
            .verify(&message, &replacement.installation_proof)?;
        Ok(Vote {
            administrator,
            proof: signer.sign_hybrid(&self.vote_message(replacement))?,
        })
    }
    /// The initiating trustee contributes the final approval by signing the
    /// change. Additional votes must come from different named trustees.
    pub fn replace_with_votes(
        &self,
        signer: &DeviceIdentity,
        replacement: Request,
        votes: Vec<Vote>,
    ) -> Result<Change> {
        self.sign(signer, Action::Recover(Box::new(replacement)), votes)
    }
    fn sign(&self, signer: &DeviceIdentity, action: Action, votes: Vec<Vote>) -> Result<Change> {
        let mut next = Change {
            previous: self.head,
            signer: PublicKey::of(signer)?.id(),
            action,
            votes,
            proof: Vec::new(),
        };
        self.validate(&next)?;
        next.proof = signer.sign_hybrid(&next.message(self.id()))?;
        Ok(next)
    }
    fn validate(&self, change: &Change) -> Result<&PublicKey> {
        require(change.previous == self.head)?;
        let root = change.signer == self.id();
        let key = if root {
            &self.root
        } else {
            let current = self
                .devices
                .get(&change.signer)
                .ok_or(Error::Authentication)?;
            require(!current.revoked && current.role == Role::Administrator)?;
            &current.device
        };
        require(change.votes.is_empty() || (!root && matches!(change.action, Action::Recover(_))))?;
        match &change.action {
            Action::RecoveryPolicy {
                administrators,
                threshold,
            } => {
                require(
                    root && administrators.len() <= MAX_TRUSTEES
                        && usize::from(*threshold) <= administrators.len()
                        && (*threshold == 0) == administrators.is_empty(),
                )?;
                for (i, id) in administrators.iter().enumerate() {
                    require(
                        !administrators[..i].contains(id)
                            && self.active_role(id) == Some(Role::Administrator),
                    )?;
                }
            }
            Action::Revoke(id) => {
                let role = self.active_role(id).ok_or(Error::Authentication)?;
                require(*id != change.signer && (root || role != Role::Administrator))?;
            }
            Action::Enroll(r) | Action::Recover(r) => {
                let reset = matches!(change.action, Action::Recover(_));
                if reset {
                    require(r.role == Role::Administrator)?;
                    if !root {
                        self.trustee(&change.signer)?;
                        let (_, threshold) = self.recovery.as_ref().ok_or(Error::Authentication)?;
                        require(change.votes.len() + 1 == usize::from(*threshold))?;
                        let statement = self.vote_message(r);
                        for (i, vote) in change.votes.iter().enumerate() {
                            require(
                                vote.administrator != change.signer
                                    && !change.votes[..i]
                                        .iter()
                                        .any(|v| v.administrator == vote.administrator),
                            )?;
                            self.trustee(&vote.administrator)?
                                .verify(&statement, &vote.proof)?;
                        }
                    }
                } else {
                    require(root || r.role != Role::Administrator)?;
                }
                require(self.devices.len() < MAX_ENTRIES && r.device.distinct(&r.installation))?;
                for k in [&r.device, &r.installation] {
                    require(
                        k.distinct(&self.root)
                            && self
                                .devices
                                .values()
                                .all(|d| d.device.distinct(k) && d.installation.distinct(k)),
                    )?;
                }
                let message = r.message(self.head);
                r.device.verify(&message, &r.device_proof)?;
                r.installation.verify(&message, &r.installation_proof)?;
            }
        }
        Ok(key)
    }
    /// Use only inside the resource owner's serialized state transition.
    /// Stale branches never merge, even when each signature is valid.
    pub fn apply(&mut self, change: &Change) -> Result<()> {
        let head = self.verify_change(change)?;
        self.advance(change, head);
        Ok(())
    }
    fn verify_change(&self, change: &Change) -> Result<Id> {
        let message = change.message(self.id());
        self.validate(change)?.verify(&message, &change.proof)?;
        Ok(digest(CHANGE, &[&message, &change.proof]))
    }
    fn advance(&mut self, change: &Change, head: Id) {
        match &change.action {
            Action::RecoveryPolicy {
                administrators,
                threshold,
            } => {
                self.recovery = (*threshold > 0).then(|| (administrators.clone(), *threshold));
            }
            Action::Revoke(id) => {
                self.devices.get_mut(id).expect("validated member").revoked = true
            }
            Action::Enroll(r) | Action::Recover(r) => {
                if matches!(change.action, Action::Recover(_)) {
                    self.recovery = None;
                    for entry in self.devices.values_mut() {
                        entry.revoked = true;
                    }
                }
                self.devices.insert(
                    r.device.id(),
                    Member {
                        device: r.device.clone(),
                        installation: r.installation.clone(),
                        role: r.role,
                        revoked: false,
                    },
                );
            }
        }
        self.head = head;
    }
    pub fn personal_installation(&self, device: Id, installation: &DeviceIdentity) -> bool {
        let Ok(public) = PublicKey::of(installation) else { return false; };
        self.devices.get(&device).is_some_and(|member| !member.revoked
            && matches!(member.role, Role::Personal | Role::Administrator)
            && member.installation == public)
    }

    /// Validate an exact native Personal enrollment request without signing or
    /// granting anything. The paired installation comes from the live pinned TLS channel.
    pub fn validate_personal_join(&self, administrator: Id, request: &Request, peer: crate::device_link::Peer, connection: &PqcConnection) -> Result<bool> {
        require(self.active_role(&administrator)==Some(Role::Administrator) && request.role==Role::Personal && !connection.is_closed())?;
        let paired=connection.peer_device().ok_or(Error::Authentication)?;
        require(paired.certificate_sha256()==peer.certificate_sha256
            && request.installation.ed==peer.endpoint_id && request.installation.pq==paired.public_key())?;
        let message=request.message(self.head);
        request.device.verify(&message,&request.device_proof)?;
        request.installation.verify(&message,&request.installation_proof)?;
        if let Some(role)=self.active_role(&request.device_id()) {
            require(role==Role::Personal && self.devices.get(&request.device_id()).is_some_and(|member|member.installation==request.installation))?;
            return Ok(true);
        }
        self.validate(&Change{previous:self.head,signer:administrator,action:Action::Enroll(Box::new(request.clone())),votes:vec![],proof:vec![]})?;
        Ok(false)
    }

    pub fn verify_administrator_session(&self, connection:&PqcConnection, endpoint:Id, proof:&SessionProof)->Result<()> {
        self.verify_personal_session(connection,endpoint,proof)?;
        require(self.active_role(&proof.device)==Some(Role::Administrator))
    }

    /// Verify both the current personal member and its installation on a
    /// domain-separated public consent receipt. Neither peer keys nor roles
    /// are imported from the signed payload.
    pub fn verify_personal_receipt(&self, endpoint: Id, payload: &[u8], proof: &[u8]) -> Result<()> {
        require(!payload.is_empty() && payload.len() <= 16384 && (38..=16384).contains(&proof.len()))?;
        let id = Id::try_from(&proof[..32]).map_err(|_| Error::Authentication)?;
        let n = u32::from_be_bytes(proof[32..36].try_into().map_err(|_|Error::Authentication)?) as usize;
        require(n > 0 && n < proof.len()-36)?;
        let member = self.devices.get(&id).ok_or(Error::Authentication)?;
        require(!member.revoked && matches!(member.role, Role::Personal | Role::Administrator)
            && member.installation.ed == endpoint)?;
        let message = [SCREEN_RECEIPT, payload].concat();
        member.installation.verify(&message, &proof[36..36+n])?;
        member.device.verify(&message, &proof[36+n..])
    }

    /// Used only after the caller establishes the separately pinned PQ TLS
    /// route. The supplied proof is bound to this exact live channel exporter.
    pub fn verify_personal_session(&self, connection: &PqcConnection, endpoint: Id, proof: &SessionProof) -> Result<()> {
        require(!connection.is_closed())?;
        self.authenticate_personal(
            proof,
            connection.binding(),
            endpoint,
            &connection.peer_installation_key()?,
        )
    }

    pub fn personal_endpoint(&self, endpoint: Id) -> bool {
        self.devices.values().filter(|member| !member.revoked
            && matches!(member.role, Role::Personal | Role::Administrator)
            && member.installation.ed == endpoint).count() == 1
    }

    /// For a pinned outgoing channel the peer certificate is obtained from
    /// the TLS stream, while incoming channels carry an authenticated device.
    /// Both also need current membership and both proofs of key possession.
    pub(crate) fn authenticate_personal(
        &self,
        proof: &SessionProof,
        binding: Id,
        endpoint: Id,
        certificate_key: &[u8],
    ) -> Result<()> {
        let member = self.devices.get(&proof.device).ok_or(Error::Authentication)?;
        require(!member.revoked
            && matches!(member.role, Role::Administrator | Role::Personal)
            && member.installation.ed == endpoint
            && member.installation.pq == certificate_key)?;
        let message = session_message(self.id(), self.head, proof.device, binding);
        member.installation.verify(&message, &proof.installation_proof)?;
        member.device.verify(&message, &proof.device_proof)
    }

    /// The server checks the authenticated installation as well as the device
    /// signature. A TLS exporter is unique to this connection and service.
    pub fn authenticate<'a>(
        &'a self,
        connection: &'a PqcConnection,
        proof: &SessionProof,
    ) -> Result<Session<'a>> {
        let peer = connection.peer_device().ok_or(Error::Authentication)?;
        let d = self
            .devices
            .get(&proof.device)
            .ok_or(Error::Authentication)?;
        require(!connection.is_closed() && !d.revoked && peer.public_key() == d.installation.pq)?;
        let message = session_message(self.id(), self.head, proof.device, connection.binding());
        d.installation.verify(&message, &proof.installation_proof)?;
        d.device.verify(&message, &proof.device_proof)?;
        Ok(Session {
            connection,
            member: d,
            account: self,
        })
    }
}

/// A session identifies one member under a borrowed owner snapshot. It is
/// deliberately not a resource permit. Drop before applying any new change.
pub struct Session<'a> {
    connection: &'a PqcConnection,
    member: &'a Member,
    account: &'a Account,
}
impl Session<'_> {
    pub fn subject(&self) -> Result<Subject> {
        require(!self.connection.is_closed())?;
        Ok(Subject {
            account: self.account.id(),
            endpoint: self.member.installation.ed,
        })
    }
    pub fn role(&self) -> Role {
        self.member.role
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::PqcEndpoint;
    fn key() -> DeviceIdentity {
        DeviceIdentity::generate().unwrap()
    }
    fn enroll(a: &Account, d: &DeviceIdentity, i: &DeviceIdentity, r: Role) -> Action {
        Action::Enroll(Box::new(Request::prepare(a.head(), d, i, r).unwrap()))
    }
    fn setup() -> (Account, DeviceIdentity, Recovery) {
        let (root, backup) = Root::create().unwrap();
        let public = root.public().unwrap();
        let id = public.id();
        let mut a = Account::new(public, id).unwrap();
        let admin = key();
        let first = root
            .approve(&a, enroll(&a, &admin, &key(), Role::Administrator))
            .unwrap();
        a.apply(&first).unwrap();
        (a, admin, backup)
    }
    #[test]
    fn approvals_are_explicit_nontransferable_and_serialized() {
        let (mut a, admin, _) = setup();
        let player = key();
        let install = key();
        let pid = PublicKey::of(&player).unwrap().id();
        assert!(Request::prepare(a.head(), &player, &player, Role::Personal).is_err());
        assert!(
            a.approve(&player, enroll(&a, &player, &install, Role::Player))
                .is_err()
        );
        assert!(
            a.approve(&admin, enroll(&a, &player, &install, Role::Administrator))
                .is_err()
        );
        let change = a
            .approve(&admin, enroll(&a, &player, &install, Role::Player))
            .unwrap();
        let concurrent = a
            .approve(&admin, enroll(&a, &key(), &key(), Role::Personal))
            .unwrap();
        for bit in [0, 64] {
            let mut invalid = change.clone();
            invalid.proof[bit] ^= 1;
            assert!(a.apply(&invalid).is_err());
        }
        let mut other = change.clone();
        let Action::Enroll(request) = &mut other.action else {
            panic!()
        };
        request.role = Role::Administrator;
        assert!(a.apply(&other).is_err());
        a.apply(&serde_json::from_slice(&serde_json::to_vec(&change).unwrap()).unwrap())
            .unwrap();
        assert!(a.apply(&concurrent).is_err());
        assert!(a.apply(&change).is_err());
        assert_eq!(
            a.active_role(&pid).map(|r| r as u8),
            Some(Role::Player as u8)
        );
        assert!(
            a.approve(&player, enroll(&a, &key(), &key(), Role::Personal))
                .is_err()
        );
        let revoke = a.approve(&admin, Action::Revoke(pid)).unwrap();
        a.apply(&revoke).unwrap();
        assert!(a.active_role(&pid).is_none());
        assert!(
            a.approve(&admin, enroll(&a, &player, &key(), Role::Personal))
                .is_err()
        );
        assert!(
            a.approve(&admin, enroll(&a, &key(), &install, Role::Server))
                .is_err()
        );
    }
    #[test]
    fn offline_replacement_keeps_the_account_and_retires_all_old_keys() {
        let (mut a, admin, mut recovery) = setup();
        let id = a.id();
        let other = Root::create().unwrap().1;
        assert!(Root::recover(id, &other.archive, &recovery.credential).is_err());
        assert!(Root::recover([1; 32], &recovery.archive, &recovery.credential).is_err());
        let root = Root::recover(id, &recovery.archive, &recovery.credential).unwrap();
        *recovery.archive.last_mut().unwrap() ^= 1;
        assert!(Root::recover(id, &recovery.archive, &recovery.credential).is_err());
        let new = key();
        let action = Action::Recover(Box::new(
            Request::prepare(a.head(), &new, &key(), Role::Administrator).unwrap(),
        ));
        assert!(a.approve(&admin, action.clone()).is_err());
        let change = root.approve(&a, action).unwrap();
        a.apply(&change).unwrap();
        assert_eq!(id, a.id());
        assert!(
            a.active_role(&PublicKey::of(&admin).unwrap().id())
                .is_none()
        );
        assert!(
            a.approve(&admin, enroll(&a, &key(), &key(), Role::Player))
                .is_err()
        );
        assert!(
            a.approve(&new, enroll(&a, &key(), &key(), Role::Player))
                .is_ok()
        );
    }
    #[test]
    fn recovery_requires_distinct_named_administrators_on_the_same_head() {
        let (mut a, first, recovery) = setup();
        let root = Root::recover(a.id(), &recovery.archive, &recovery.credential).unwrap();
        let second = key();
        let third = key();
        let tv = key();
        for (device, role) in [
            (&second, Role::Administrator),
            (&third, Role::Administrator),
            (&tv, Role::Player),
        ] {
            let change = root.approve(&a, enroll(&a, device, &key(), role)).unwrap();
            a.apply(&change).unwrap();
        }
        let id = |d| PublicKey::of(d).unwrap().id();
        let policy = |devices| Action::RecoveryPolicy {
            administrators: devices,
            threshold: 2,
        };
        assert!(root.approve(&a, policy(vec![id(&first), id(&tv)])).is_err());
        assert!(
            root.approve(&a, policy(vec![id(&first), id(&first)]))
                .is_err()
        );
        let opt = policy(vec![id(&first), id(&second), id(&third)]);
        assert!(a.approve(&first, opt.clone()).is_err());
        a.apply(&root.approve(&a, opt).unwrap()).unwrap();
        let replacement = key();
        let request =
            Request::prepare(a.head(), &replacement, &key(), Role::Administrator).unwrap();
        assert!(a.vote(&tv, &request).is_err());
        assert!(
            a.replace_with_votes(&first, request.clone(), vec![])
                .is_err()
        );
        assert!(
            a.replace_with_votes(
                &first,
                request.clone(),
                vec![a.vote(&first, &request).unwrap()]
            )
            .is_err()
        );
        let vote = a.vote(&second, &request).unwrap();
        let other = Request::prepare(a.head(), &key(), &key(), Role::Administrator).unwrap();
        assert!(
            a.replace_with_votes(&first, other, vec![vote.clone()])
                .is_err()
        );
        let change = a.replace_with_votes(&first, request, vec![vote]).unwrap();
        let mut stripped = change.clone();
        stripped.votes.clear();
        assert!(a.apply(&stripped).is_err());
        a.apply(&change).unwrap();
        assert!(a.recovery.is_none());
        assert!(a.active_role(&id(&first)).is_none());
        assert!(a.active_role(&id(&third)).is_none());
        assert!(a.active_role(&id(&replacement)) == Some(Role::Administrator));
        assert!(a.apply(&change).is_err());
    }
    #[tokio::test]
    async fn browser_needs_a_fresh_admin_signature_for_the_exact_live_grant() {
        use crate::resource_grant::{Grant, Liveness, RemoteView, Scope};
        use operation::Check;
        let (mut account, admin, _) = setup();
        let device = key();
        let install = key();
        let request = Request::prepare(account.head(), &device, &install, Role::Browser).unwrap();
        let add = account
            .approve_browser(&admin, request, PublicKey::of(&install).unwrap().id())
            .unwrap();
        account.apply(&add).unwrap();
        let server = PqcEndpoint::server(
            &key(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            "bluefin/connect/1",
        )
        .await
        .unwrap();
        let client = PqcEndpoint::client(&install).await.unwrap();
        let address = server.server_address().unwrap();
        let (c, s) = tokio::join!(client.connect_server(&address), server.accept());
        let (c, s) = (c.unwrap(), s.unwrap());
        let proof =
            SessionProof::create(account.id(), account.head(), &device, &install, &c).unwrap();
        let session = account.authenticate(&s, &proof).unwrap();
        let owner = Subject {
            account: account.id(),
            endpoint: [9; 32],
        };
        let g = Grant {
            id: [3; 32],
            issuer: owner,
            subject: session.subject().unwrap(),
            resource: [4; 32],
            scope: Scope::RemoteView,
            generation: 1,
            not_before_ms: 1,
            expires_ms: u64::MAX,
        };
        let check = || Check {
            owner,
            resource: g.resource,
            payload: [7; 32],
            grant: &g,
            live: Liveness::Active { generation: 1 },
            now_ms: 100,
        };
        let pending = || session.request_review::<RemoteView>(&check()).unwrap();
        let request = pending();
        assert!(
            account
                .review_operation(&device, request.request(), 100)
                .is_err()
        );
        let bytes = crate::protocol::encode(request.request()).unwrap();
        let approve = |p: &operation::Pending<RemoteView>| {
            account.review_operation(&admin, p.request(), 100).unwrap()
        };
        let reviewed = account
            .review_operation(&admin, &crate::protocol::decode(&bytes).unwrap(), 100)
            .unwrap();
        assert!(session.redeem(pending(), reviewed, check()).is_err());
        for wrong in [
            Check {
                now_ms: 120100,
                ..check()
            },
            Check {
                payload: [8; 32],
                ..check()
            },
            Check {
                live: Liveness::Revoked,
                ..check()
            },
            Check {
                live: Liveness::Active { generation: 2 },
                ..check()
            },
        ] {
            let p = pending();
            let d = approve(&p);
            assert!(session.redeem(p, d, wrong).is_err());
        }
        let approved = approve(&request);
        assert_eq!(
            session
                .redeem(request, approved, check())
                .unwrap()
                .resource(),
            g.resource
        );
        let old = pending();
        let decision = approve(&old);
        let change = account
            .approve(&admin, enroll(&account, &key(), &key(), Role::Player))
            .unwrap();
        account.apply(&change).unwrap();
        assert!(
            account
                .review_operation(&admin, old.request(), 100)
                .is_err()
        );
        let fresh =
            SessionProof::create(account.id(), account.head(), &device, &install, &c).unwrap();
        assert!(
            account
                .authenticate(&s, &fresh)
                .unwrap()
                .redeem(old, decision, check())
                .is_err()
        );
        drop((c, s));
        tokio::join!(client.close(), server.close());
    }

    #[tokio::test]
    async fn real_session_requires_device_and_installation_and_cannot_cross_connections() {
        let (mut a, admin, _) = setup();
        let device = key();
        let install = key();
        let change = a
            .approve(&admin, enroll(&a, &device, &install, Role::Personal))
            .unwrap();
        a.apply(&change).unwrap();
        let host = key();
        let host_install = key();
        let host_change = a
            .approve(&admin, enroll(&a, &host, &host_install, Role::Personal))
            .unwrap();
        a.apply(&host_change).unwrap();
        let server = PqcEndpoint::server(
            &host_install,
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            "bluefin/connect/1",
        )
        .await
        .unwrap();
        let client = PqcEndpoint::client(&install).await.unwrap();
        let address = server.server_address().unwrap();
        let (c, s) = tokio::join!(client.connect_server(&address), server.accept());
        let (mut c, mut s) = (c.unwrap(), s.unwrap());
        let proof = SessionProof::create(a.id(), a.head(), &device, &install, &c).unwrap();
        let (sent, received) = tokio::join!(c.send(&proof), s.receive::<SessionProof>());
        sent.unwrap();
        let proof = received.unwrap();
        let peer = a.authenticate(&s, &proof).unwrap();
        assert_eq!(peer.subject().unwrap().account, a.id());
        assert_eq!(
            peer.subject().unwrap().endpoint,
            install.listener_endpoint_id().unwrap()
        );
        // Both sides share an exporter. Each must verify the opposite installation.
        let client_id = install.listener_endpoint_id().unwrap();
        let host_id = host_install.listener_endpoint_id().unwrap();
        let mut reply = SessionProof::create(a.id(), a.head(), &host, &host_install, &s).unwrap();
        a.verify_personal_session(&s, client_id, &proof).unwrap();
        a.verify_personal_session(&c, host_id, &reply).unwrap();
        assert!(a.verify_personal_session(&c, client_id, &proof).is_err());
        assert!(a.verify_personal_session(&s, host_id, &reply).is_err());

        let wrong = SessionProof::create(a.id(), a.head(), &device, &key(), &c).unwrap();
        assert!(a.authenticate(&s, &wrong).is_err());
        let (second, another) = tokio::join!(client.connect_server(&address), server.accept());
        let second = second.unwrap();
        let another = another.unwrap();
        assert!(a.authenticate(&another, &proof).is_err());
        assert!(a.verify_personal_session(&second, host_id, &reply).is_err());
        let mut renewed =
            SessionProof::create(a.id(), a.head(), &host, &host_install, &another).unwrap();
        a.verify_personal_session(&second, host_id, &renewed)
            .unwrap();
        // Neither half of the previous session can complete a new one.
        std::mem::swap(
            &mut reply.installation_proof,
            &mut renewed.installation_proof,
        );
        assert!(a.verify_personal_session(&second, host_id, &reply).is_err());
        assert!(
            a.verify_personal_session(&second, host_id, &renewed)
                .is_err()
        );
        let revoked = a.approve(&admin, Action::Revoke(proof.device)).unwrap();
        a.apply(&revoked).unwrap();
        assert!(a.authenticate(&s, &proof).is_err());
        let fresh = SessionProof::create(a.id(), a.head(), &device, &install, &second).unwrap();
        assert!(a.authenticate(&another, &fresh).is_err());
        drop((c, s, second, another));
        tokio::join!(client.close(), server.close());
    }
}
