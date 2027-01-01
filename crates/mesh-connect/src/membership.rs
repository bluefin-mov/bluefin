//! Public enrollment transcript shared with restricted web installations.
//! The account root, change signer and recovery APIs are native-only.
#[cfg(target_arch = "wasm32")]
use crate::browser::{DeviceIdentity, PqcConnection};
#[cfg(not(target_arch = "wasm32"))]
use crate::native::{DeviceIdentity, PqcConnection};
use crate::{Error, Result, device_link_journal::Profile};
#[cfg(all(feature = "native-account", not(target_arch = "wasm32")))]
use crate::{native::identity::verify_hybrid, protocol::ML_DSA_65_PUBLIC_KEY_BYTES};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha384};
#[path = "membership_consent.rs"]
pub mod consent;
type Id = [u8; 32];
fn require(valid: bool) -> Result<()> {
    valid.then_some(()).ok_or(Error::Authentication)
}
const ACCOUNT: &[u8] = b"bluefin/connect/account/v1\0";
const SESSION: &[u8] = b"bluefin/connect/account/session/v1\0";
const JOIN: &[u8] = b"bluefin/connect/account/join/v1\0";
pub(crate) fn digest(domain: &[u8], fields: &[&[u8]]) -> Id {
    let mut h = Sha384::new();
    h.update(domain);
    for field in fields {
        h.update((field.len() as u64).to_be_bytes());
        h.update(field);
    }
    let mut id = [0; 32];
    id.copy_from_slice(&h.finalize()[..32]);
    id
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PublicKey {
    pub(crate) ed: Id,
    pub(crate) pq: Vec<u8>,
}
impl PublicKey {
    pub fn of(key: &DeviceIdentity) -> Result<Self> {
        Ok(Self {
            ed: key.listener_endpoint_id()?,
            pq: key.public_key(),
        })
    }
    pub fn id(&self) -> Id {
        digest(ACCOUNT, &[&self.ed, &self.pq])
    }
    pub(crate) fn distinct(&self, other: &Self) -> bool {
        self.ed != other.ed && self.pq != other.pq
    }
    #[cfg(all(feature = "native-account", not(target_arch = "wasm32")))]
    pub(crate) fn verify(&self, msg: &[u8], proof: &[u8]) -> Result<()> {
        require(self.pq.len() == ML_DSA_65_PUBLIC_KEY_BYTES && self.ed != [0; 32])?;
        verify_hybrid(&self.ed, &self.pq, msg, proof)
    }
}

/// No platform label, device name or network address can select a role.
/// Only an offline root can add an administrator. Other roles confer no
/// resource grants. A TV, browser or server cannot manage this account.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Administrator = 1,
    Personal = 2,
    Player = 3,
    Server = 4,
    Browser = 5,
}

/// A request proves possession of both independent keys. The live head is a
/// one-use challenge. A short routing code never appears in this transcript.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub(crate) device: PublicKey,
    pub(crate) installation: PublicKey,
    pub(crate) role: Role,
    pub(crate) device_proof: Vec<u8>,
    pub(crate) installation_proof: Vec<u8>,
}
impl Request {
    pub(crate) fn message(&self, head: Id) -> Vec<u8> {
        [
            JOIN,
            &head,
            &self.device.id(),
            &self.installation.id(),
            &[self.role as u8],
        ]
        .concat()
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare(
        head: Id,
        device: &DeviceIdentity,
        installation: &DeviceIdentity,
        role: Role,
    ) -> Result<Self> {
        Self::signed(head, device, installation, role)
    }
    fn signed(
        head: Id,
        device: &DeviceIdentity,
        installation: &DeviceIdentity,
        role: Role,
    ) -> Result<Self> {
        let mut request = Self {
            device: PublicKey::of(device)?,
            installation: PublicKey::of(installation)?,
            role,
            device_proof: Vec::new(),
            installation_proof: Vec::new(),
        };
        require(request.device.distinct(&request.installation))?;
        let message = request.message(head);
        request.device_proof = device.sign_hybrid(&message)?;
        request.installation_proof = installation.sign_hybrid(&message)?;
        Ok(request)
    }
    pub fn device_id(&self) -> Id {
        self.device.id()
    }
    pub fn installation_id(&self) -> Id {
        self.installation.id()
    }
    pub fn role(&self) -> Role {
        self.role
    }
}

pub(crate) fn session_message(account: Id, head: Id, device: Id, binding: Id) -> Vec<u8> {
    [SESSION, &account, &head, &device, &binding].concat()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionProof {
    pub(crate) device: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) browser_enrollment: Option<Id>,
    pub(crate) installation_proof: Vec<u8>,
    pub(crate) device_proof: Vec<u8>,
}
impl SessionProof {
    pub(crate) fn message(&self, account: Id, head: Id, binding: Id) -> Vec<u8> {
        let session = session_message(account, head, self.device, binding);
        match self.browser_enrollment {
            None => session,
            Some(enrolled) => [
                b"bluefin/connect/browser-session/v1\0".as_slice(),
                &enrolled,
                &session,
            ].concat(),
        }
    }

    pub fn create(
        account: Id,
        head: Id,
        device: &DeviceIdentity,
        installation: &DeviceIdentity,
        channel: &PqcConnection,
    ) -> Result<Self> {
        Self::signed(account, head, device, installation, channel, None)
    }

    fn signed(
        account: Id,
        head: Id,
        device: &DeviceIdentity,
        installation: &DeviceIdentity,
        channel: &PqcConnection,
        browser_enrollment: Option<Id>,
    ) -> Result<Self> {
        require(!channel.is_closed())?;
        let mut proof = Self {
            device: PublicKey::of(device)?.id(),
            browser_enrollment,
            installation_proof: Vec::new(),
            device_proof: Vec::new(),
        };
        let message = proof.message(account, head, channel.binding());
        proof.installation_proof = installation.sign_hybrid(&message)?;
        proof.device_proof = device.sign_hybrid(&message)?;
        Ok(proof)
    }
}

/// Sent only to an installation already listed in the receiver's verified
/// snapshot, inside the pinned channel. Neither frame authorizes a resource.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "type", rename_all = "snake_case")]
pub enum BrowserFrame {
    MembershipV1 { account: Id, head: Id, binding: Id },
    VerifiedV1 { binding: Id },
}

impl Profile {
    /// Save the updated journal before returning the public request to the
    /// trusted administrator. Repeating a pending request reuses the member
    /// key, including after a page reload. Neither private key leaves custody.
    pub fn request_browser_membership(&mut self, head: Id) -> Result<Request> {
        require(head != [0; 32])?;
        self.browser_request(head, &DeviceIdentity::from_seed(self.seed)?)
    }

    fn browser_request(&mut self, head: Id, installation: &DeviceIdentity) -> Result<Request> {
        let member = match self.browser_member {
            Some(seed) => DeviceIdentity::from_seed(seed)?,
            None => DeviceIdentity::generate()?,
        };
        let request = Request::signed(head, &member, installation, Role::Browser)?;
        require(request.device.distinct(&request.installation))?;
        self.browser_member = Some(*member.export_seed());
        Ok(request)
    }

    /// Library handoffs already have an installation key. Keep using it so
    /// the TLS peer is the installation approved by the native administrator.
    pub fn request_library_membership(
        &mut self,
        server: String,
        account: Id,
        head: Id,
        installation: &DeviceIdentity,
    ) -> Result<Request> {
        require(
            account != [0; 32]
                && head != [0; 32]
                && server.len() == 64
                && server
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        )?;
        match self.browser_targets.get(&server) {
            Some(saved) => require(*saved == account)?,
            None => require(self.browser_targets.len() < crate::device_link_journal::MAX_PEERS)?,
        }
        let request = self.browser_request(head, installation)?;
        self.browser_targets.insert(server, account);
        Ok(request)
    }

    pub fn browser_account(&self, server: &str) -> Option<Id> {
        self.browser_targets.get(server).copied()
    }

    /// A receipt changes admission even if the server already had a routing pin.
    pub fn browser_pin(&self, server: &str) -> Option<(Id, Option<Id>)> {
        Some((self.browser_account(server)?, self.browser_enrollments.get(server).copied()))
    }

    /// A new transport, including a reconnect, must prove possession against
    /// the active account head. No Javascript input can set the exporter.
    pub async fn admit_browser_library(
        &self,
        server: &str,
        installation: &DeviceIdentity,
        channel: &mut PqcConnection,
    ) -> Result<()> {
        let (expected, enrollment) = self.browser_pin(server).ok_or(Error::Authentication)?;
        let member = DeviceIdentity::from_seed(self.browser_member.ok_or(Error::Authentication)?)?;
        let BrowserFrame::MembershipV1 {
            account,
            head,
            binding,
        } = channel.receive().await?
        else {
            return Err(Error::Authentication);
        };
        require(account == expected && head != [0; 32] && binding == channel.binding())?;
        let proof = SessionProof::signed(account, head, &member, installation, channel, enrollment)?;
        channel.send(&proof).await?;
        require(
            matches!(channel.receive().await?, BrowserFrame::VerifiedV1 { binding: confirmed } if confirmed == binding),
        )
    }

    /// Sign only a real channel exporter, never JavaScript-supplied binding bytes.
    pub fn browser_session(
        &self,
        account: Id,
        head: Id,
        channel: &PqcConnection,
    ) -> Result<SessionProof> {
        let member = DeviceIdentity::from_seed(self.browser_member.ok_or(Error::Authentication)?)?;
        let installation = DeviceIdentity::from_seed(self.seed)?;
        SessionProof::create(account, head, &member, &installation, channel)
    }
}
