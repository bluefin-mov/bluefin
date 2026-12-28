//! Account-library handoff between already confirmed device peers.
//!
//! These messages carry pinned routes and a bound enrollment-key proof, never
//! account sessions. The NAS alone decides whether its owner may approve a
//! registration. A short code is a lookup hint, not a grant or a transport pin.
use crate::{Error, Result, ServerAddress, device_link::Peer};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A service separate from the strict device-pairing protocol.
pub const SERVICE: &str = "bluefin/library-link/1";
/// Bound all route and per-exchange registration collections.
pub const MAX_ROUTES: usize = 16;
/// Bound admitted peers and undrained requests independently of network traffic.
pub const MAX_PEERS: usize = 64;
pub const MAX_NOTICES: usize = 256;
const VERSION: u16 = 1;

/// A pinned library account offered by an already authorized peer.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryRoute {
    pub route_id: String,
    pub server_address: ServerAddress,
    pub user_id: String,
    pub label: String,
}
impl LibraryRoute {
    pub fn new(server_address: ServerAddress, user_id: String, label: String) -> Result<Self> {
        let route_id = route_id(&server_address, &user_id);
        let route = Self {
            route_id,
            server_address,
            user_id,
            label,
        };
        route.validate()?;
        Ok(route)
    }
    pub fn validate(&self) -> Result<()> {
        self.server_address.validate()?;
        if self.server_address.service != "bluefin/connect/1"
            || self.user_id.is_empty()
            || self.user_id.len() > 128
            || !self
                .user_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || self.label.is_empty()
            || self.label.len() > 128
            || self.label.chars().any(char::is_control)
            || self.route_id != route_id(&self.server_address, &self.user_id)
        {
            return Err(Error::InvalidFields);
        }
        Ok(())
    }
}
fn route_id(server: &ServerAddress, user_id: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"bluefin/library-route/v1\n");
    hash.update(server.identity().as_bytes());
    hash.update(b"\n");
    hash.update(user_id.as_bytes());
    hex(&hash.finalize())
}
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}
pub fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && id.bytes().any(|b| b != b'0')
}

/// Routes offered under the original consent for one confirmed peer.
/// A library selected for one pairing is never disclosed to another saved peer.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PeerLibraryRoutes {
    pub peer: Peer,
    pub routes: Vec<LibraryRoute>,
}

/// NAS registration persisted by the receiver before notifying its paired peer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Registration {
    pub route_id: String,
    pub request_id: String,
    pub registration_id: String,
}
impl Registration {
    pub fn validate(&self) -> Result<()> {
        if !valid_id(&self.route_id)
            || !valid_id(&self.request_id)
            || !valid_id(&self.registration_id)
        {
            return Err(Error::InvalidFields);
        }
        Ok(())
    }
}

/// Only a live confirmed-peer channel plus the independent account-key proof
/// constructs an incoming notice. The application persists it before approval.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegistrationNotice {
    pub peer: Peer,
    pub route: LibraryRoute,
    pub request_id: String,
    pub registration_id: String,
    pub recipient_fingerprint: String,
}

/// Signed report that this receiver verified existing access to the offered route.
/// It completes handoff work without issuing or transferring any account session.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryAvailabilityNotice {
    pub peer: Peer,
    pub route: LibraryRoute,
    pub recipient_fingerprint: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Exchange {
    pub version: u16,
    pub sender: Peer,
    pub recipient: Peer,
    pub enrollment_public_key: Vec<u8>,
    pub registrations: Vec<Registration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_routes: Vec<String>,
    pub signature: Vec<u8>,
    /// Registration changes need the independently paired installation's
    /// signature as well as the enrollment-key proof. Discovery stays read-only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub installation_proof: Vec<u8>,
}
impl Exchange {
    pub(crate) fn unsigned(
        sender: Peer,
        recipient: Peer,
        enrollment_public_key: Vec<u8>,
        registrations: Vec<Registration>,
    ) -> Result<Self> {
        let value = Self {
            version: VERSION,
            sender,
            recipient,
            enrollment_public_key,
            registrations,
            available_routes: vec![],
            signature: vec![],
            installation_proof: vec![],
        };
        value.validate()?;
        Ok(value)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        if self.version != VERSION {
            return Err(Error::UnsupportedVersion);
        }
        if self.sender.endpoint_id == [0; 32]
            || self.recipient.endpoint_id == [0; 32]
            || self.sender.certificate_sha256 == [0; 32]
            || self.recipient.certificate_sha256 == [0; 32]
            || self.enrollment_public_key.len() != crate::protocol::ML_DSA_65_PUBLIC_KEY_BYTES
            || self.registrations.len() > MAX_ROUTES
            || self.available_routes.len() > MAX_ROUTES
        {
            return Err(Error::InvalidFields);
        }
        let mut seen = std::collections::BTreeSet::new();
        for registration in &self.registrations {
            registration.validate()?;
            if !seen.insert(&registration.registration_id) {
                return Err(Error::InvalidFields);
            }
        }
        let mut routes = std::collections::BTreeSet::new();
        if self
            .available_routes
            .iter()
            .any(|id| !valid_id(id) || !routes.insert(id))
        {
            return Err(Error::InvalidFields);
        }
        Ok(())
    }
    pub(crate) fn proof(&self) -> Result<[u8; 32]> {
        self.validate()?;
        // Preserve the original proof for peers that send no availability report.
        let bytes = if self.available_routes.is_empty() {
            serde_json::to_vec(&(
                "bluefin/library-link/enrollment-key/v1",
                self.version,
                self.sender,
                self.recipient,
                &self.enrollment_public_key,
                &self.registrations,
            ))
        } else {
            serde_json::to_vec(&(
                "bluefin/library-link/enrollment-key/availability/v1",
                self.version,
                self.sender,
                self.recipient,
                &self.enrollment_public_key,
                &self.registrations,
                &self.available_routes,
            ))
        }
        .map_err(|_| Error::InvalidMessage)?;
        Ok(Sha256::digest(bytes).into())
    }
    pub(crate) fn fingerprint(&self) -> String {
        hex(&Sha256::digest(&self.enrollment_public_key))
    }
}

/// The receiver keeps registrations until the NAS resolves them. An exchange
/// acknowledgement means delivery only, and is never treated as a session.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExchangeResult {
    pub routes: Vec<LibraryRoute>,
    pub acknowledged: Vec<String>,
}
impl ExchangeResult {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.routes.len() > MAX_ROUTES || self.acknowledged.len() > MAX_ROUTES {
            return Err(Error::TooLarge);
        }
        let mut seen = std::collections::BTreeSet::new();
        for route in &self.routes {
            route.validate()?;
            if !seen.insert(&route.route_id) {
                return Err(Error::InvalidFields);
            }
        }
        if self.acknowledged.iter().any(|id| !valid_id(id)) {
            return Err(Error::InvalidFields);
        }
        Ok(())
    }
}

/// Normalize a bounded eight-symbol Crockford code for server lookup.
/// Common transcription aliases do not add authorization or change its entropy.
pub fn normalize_short_code(code: &str) -> Result<String> {
    if code.len() > 32 || !code.is_ascii() {
        return Err(Error::InvalidFields);
    }
    let value: String = code
        .bytes()
        .filter(|b| *b != b'-' && !b.is_ascii_whitespace())
        .map(|b| match b.to_ascii_uppercase() {
            b'O' => '0',
            b'I' | b'L' => '1',
            b => char::from(b),
        })
        .collect();
    if value.len() != 8
        || !value
            .bytes()
            .all(|b| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b))
    {
        return Err(Error::InvalidFields);
    }
    Ok(value)
}
