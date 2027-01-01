//! Versioned onboarding messages. Account policy and consumption belong to
//! the live application owner; these types cannot authorize an invitation.
use crate::{ConnectInviteV1, Error, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
pub const VERSION: u16 = 1;
pub const MAX_FRAME_BYTES: usize = 65_536;
/// The installation control route has a bounded compact JSON import envelope.
pub const DEVICE_CONTROL_PATH: &str = "/Bluefin/Connect/Devices";
pub const DEVICE_CONTROL_MAX_BYTES: usize = 60_000;
pub const DEVICE_CONTROL_RESPONSE_MAX_BYTES: usize = 16 * 1024 * 1024;
pub const GOSSIP_SERVICE: &str = "bluefin/gossip/1";
pub const ML_DSA_65_PUBLIC_KEY_BYTES: usize = 1_952;
pub const ML_DSA_65_SIGNATURE_BYTES: usize = 3_309;

/// A fixed version envelope keeps future formats from being silently accepted.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope<T> {
    pub version: u16,
    pub body: T,
}
impl<T> Envelope<T> {
    pub fn new(body: T) -> Self {
        Self {
            version: VERSION,
            body,
        }
    }
    pub fn require_version(&self) -> Result<()> {
        if self.version != VERSION {
            return Err(Error::UnsupportedVersion);
        }
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// Publish a private peer invitation using this fresh installation's identity.
    /// Publication does not grant a media account or relax reciprocal pairing.
    ConnectOfferPublish {
        request_id: [u8; 32],
        invitation: String,
    },
    /// Resolve a short code through an independently configured pinned directory.
    ConnectOfferResolve {
        request_id: [u8; 32],
        short_code: String,
    },
    /// Register a durable library-access request for the authenticated device.
    DeviceAccessRegister {
        request_id: [u8; 32],
        device_label: String,
    },
    /// Recover the exact registered device's approved session directly from its NAS.
    DeviceAccessResolve {
        request_id: [u8; 32],
        registration_id: [u8; 32],
    },
    DeviceEnroll {
        request_id: [u8; 32],
        invitation: ConnectInviteV1,
        device_label: String,
    },
    Begin {
        request_id: [u8; 32],
        invitation: ConnectInviteV1,
        device_public_key: Vec<u8>,
        device_label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account_name: Option<String>,
    },
    Finish {
        request_id: [u8; 32],
        challenge_id: String,
        passkey_response: serde_json::Value,
        device_signature: Vec<u8>,
    },
}

/// Explicitly reconcile and retire one saved enrollment attempt without minting
/// a new session. A prior active grant is returned for exact recovery/revocation.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceEnrollResolutionRequest {
    #[serde(rename = "type")]
    kind: DeviceEnrollResolutionKind,
    /// The complete original enrollment body; its canonical digest stays unchanged.
    pub enrollment: Request,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DeviceEnrollResolutionKind {
    DeviceEnrollResolve,
}
impl DeviceEnrollResolutionRequest {
    /// Construct resolution only for an exact saved DeviceEnroll operation.
    ///
    /// # Errors
    /// Rejects any other operation or invalid original enrollment fields.
    pub fn new(enrollment: Request) -> Result<Self> {
        let value = Self {
            kind: DeviceEnrollResolutionKind::DeviceEnrollResolve,
            enrollment,
        };
        value.validate()?;
        Ok(value)
    }
    /// Check the complete nested operation before reaching durable storage.
    ///
    /// # Errors
    /// Rejects non-enrollment operations and malformed original bindings.
    pub fn validate(&self) -> Result<()> {
        if !matches!(self.enrollment, Request::DeviceEnroll { .. }) {
            return Err(Error::InvalidMessage);
        }
        self.enrollment.validate()
    }
}

/// Ephemeral native ceremony input. It is separate from receipted requests so
/// an account password can never enter a Begin/Finish digest or saved receipt.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasskeyOptionsRequest<Password> {
    #[serde(rename = "type")]
    kind: PasskeyOptionsKind,
    /// Correlates this response only; it never creates a session receipt.
    pub request_id: [u8; 32],
    /// The original device's live Begin challenge.
    pub challenge_id: String,
    /// Ephemeral account proof. Servers use their zeroizing secret type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<Password>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PasskeyOptionsKind {
    PasskeyOptions,
}
impl<Password> PasskeyOptionsRequest<Password> {
    /// Constructs an options request; call validate before transport dispatch.
    pub fn new(request_id: [u8; 32], challenge_id: String, password: Option<Password>) -> Self {
        Self {
            kind: PasskeyOptionsKind::PasskeyOptions,
            request_id,
            challenge_id,
            password,
        }
    }
    /// Validates correlation and claim identifiers independently of passwords.
    pub fn validate(&self) -> Result<()> {
        if !valid_id(&self.request_id) || !valid_challenge(&self.challenge_id) {
            return Err(Error::InvalidMessage);
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    ConnectOfferPublished {
        request_id: [u8; 32],
        offer_id: [u8; 32],
        short_code: String,
        expires_at_unix_ms: u64,
    },
    /// The full private v2 capsule still requires reciprocal device pairing.
    ConnectOfferResolved {
        request_id: [u8; 32],
        invitation: String,
        expires_at_unix_ms: u64,
    },
    /// A bound absent, expired or unavailable lookup. Transport errors differ.
    ConnectOfferNotFound { request_id: [u8; 32] },
    /// Stable receipt for a device-key-bound request retained by the NAS.
    DeviceAccessRegistered {
        request_id: [u8; 32],
        registration_id: [u8; 32],
        short_code: String,
        expires_at_unix_ms: u64,
    },
    /// Only an approved result contains the existing protected session descriptor.
    DeviceAccessState {
        request_id: [u8; 32],
        state: DeviceAccessStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<serde_json::Value>,
    },
    /// Exact operation/key proof that no active grant remains. Only produced by
    /// the durable enrollment resolver, never from a generic transport failure.
    DeviceEnrollRejected {
        /// Identifier of the exact saved enrollment operation.
        request_id: [u8; 32],
        /// Canonical fingerprint of that complete original operation.
        request_hash: [u8; 32],
        /// The original one-use owner capability.
        invitation_id: [u8; 32],
        /// SHA-256 of the authenticated installation public key.
        device_fingerprint: [u8; 32],
    },
    BeginResult {
        request_id: [u8; 32],
        challenge_id: String,
        expires_at_unix_ms: u64,
        passkey_options: serde_json::Value,
        device_proof_message: String,
    },
    PasskeyOptionsResult {
        request_id: [u8; 32],
        challenge_id: String,
        passkey_options: serde_json::Value,
    },
    /// An immutable owner receipt proving this exact Finish issued no grant.
    /// Only this bound result permits a client to retire its prepared request.
    FinishRejected {
        request_id: [u8; 32],
        request_hash: [u8; 32],
        challenge_id: String,
        reason: FinishRejectionReason,
    },
    FinishResult {
        request_id: [u8; 32],
        /// An owner-defined public descriptor, never an unbound bearer token.
        session: serde_json::Value,
    },
    Error {
        request_id: [u8; 32],
        code: FailureCode,
    },
}

/// Durable NAS-owned outcome of a paired device's library-access request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceAccessStatus {
    /// An eligible account has not approved this exact device yet.
    Pending,
    /// The exact receiver can recover its already-issued account session.
    Approved,
    /// The request's original lifetime ended before approval.
    Expired,
    /// Approval was denied or its resulting session is no longer available.
    Denied,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishRejectionReason {
    AccountChanged,
    CredentialChanged,
    /// The account no longer permits connection; retire this unissued attempt.
    AccountUnavailable,
    /// The original claim expired without a grant; a new invitation is required.
    ClaimExpired,
}
impl Response {
    /// Verify a terminal no-active-grant proof from the pinned authenticated NAS.
    /// Generic Used, epoch or transport errors never satisfy this proof.
    ///
    /// # Errors
    /// Rejects a different operation, key, request digest, ID or invitation.
    pub fn verified_device_enroll_rejection(
        &self,
        request: &Request,
        device_public_key: &[u8],
    ) -> Result<bool> {
        let Self::DeviceEnrollRejected {
            request_id,
            request_hash,
            invitation_id,
            device_fingerprint,
        } = self
        else {
            return Ok(false);
        };
        let Request::DeviceEnroll {
            request_id: expected_id,
            invitation,
            ..
        } = request
        else {
            return Err(Error::InvalidMessage);
        };
        if device_public_key.len() != ML_DSA_65_PUBLIC_KEY_BYTES
            || request_id != expected_id
            || *request_hash != request.fingerprint()?
            || *invitation_id != invitation.invitation_id
            || *device_fingerprint != <[u8; 32]>::from(Sha256::digest(device_public_key))
        {
            return Err(Error::InvalidMessage);
        }
        Ok(true)
    }

    /// A transport error or a generic denial is never evidence of no grant.
    /// Call this only on a response from the pinned, authenticated owner.
    pub fn verified_finish_rejection(
        &self,
        request: &Request,
    ) -> Result<Option<FinishRejectionReason>> {
        let Self::FinishRejected {
            request_id,
            request_hash,
            challenge_id,
            reason,
        } = self
        else {
            return Ok(None);
        };
        let Request::Finish {
            request_id: expected_id,
            challenge_id: expected_challenge,
            ..
        } = request
        else {
            return Err(Error::InvalidMessage);
        };
        if request_id != expected_id
            || challenge_id != expected_challenge
            || *request_hash != request.fingerprint()?
        {
            return Err(Error::InvalidMessage);
        }
        Ok(Some(*reason))
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureCode {
    Invalid,
    Expired,
    Used,
    Denied,
    RetryLater,
    /// The peer has no trusted distribution profile for in-app passkeys.
    NativeUnavailable,
}
fn valid_device_label(label: &str) -> bool {
    !label.is_empty() && label.len() <= 128 && !label.chars().any(char::is_control)
}
fn valid_id(id: &[u8; 32]) -> bool {
    *id != [0; 32]
}
fn valid_challenge(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl Request {
    /// Canonical digest used by the owner ledger and exact Finish outcome checks.
    /// Password/options requests cannot enter this type or its digest.
    pub fn fingerprint(&self) -> Result<[u8; 32]> {
        self.validate()?;
        Ok(Sha256::digest(serde_json::to_vec(self).map_err(|_| Error::InvalidMessage)?).into())
    }
    pub fn request_id(&self) -> [u8; 32] {
        match self {
            Self::Begin { request_id, .. }
            | Self::Finish { request_id, .. }
            | Self::ConnectOfferResolve { request_id, .. }
            | Self::ConnectOfferPublish { request_id, .. }
            | Self::DeviceAccessRegister { request_id, .. }
            | Self::DeviceAccessResolve { request_id, .. }
            | Self::DeviceEnroll { request_id, .. } => *request_id,
        }
    }
    /// Call after decoding, before invoking the account owner.
    pub fn validate(&self) -> Result<()> {
        if !valid_id(&self.request_id()) {
            return Err(Error::InvalidMessage);
        }
        match self {
            Self::ConnectOfferPublish { invitation, .. } => {
                if invitation.len() > 2048 {
                    return Err(Error::InvalidMessage);
                }
                let invite = crate::ConnectInvite::parse(invitation)?;
                invite.require_service("bluefin/device-link/2")?;
                if invite.intent != crate::InviteIntent::Login
                    || invite.account_hint.is_some()
                    || invite.authority_id != invite.endpoint_id
                {
                    return Err(Error::InvalidMessage);
                }
            }
            Self::ConnectOfferResolve { short_code, .. } => {
                if short_code.len() != 8
                    || !short_code
                        .bytes()
                        .all(|b| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b))
                {
                    return Err(Error::InvalidMessage);
                }
            }
            Self::DeviceAccessRegister { device_label, .. } => {
                if !valid_device_label(device_label) {
                    return Err(Error::InvalidMessage);
                }
            }
            Self::DeviceAccessResolve {
                registration_id, ..
            } => {
                if !valid_id(registration_id) {
                    return Err(Error::InvalidMessage);
                }
            }
            Self::DeviceEnroll {
                invitation,
                device_label,
                ..
            } => {
                invitation.validate()?;
                invitation.require_service(crate::discovery::BLUEFIN_ALPN)?;
                if !matches!(
                    invitation.intent,
                    crate::InviteIntent::DeviceApproval | crate::InviteIntent::DeviceConnect
                ) || !valid_device_label(device_label)
                {
                    return Err(Error::InvalidMessage);
                }
            }
            Self::Begin {
                invitation,
                device_public_key,
                device_label,
                account_name,
                ..
            } => {
                invitation.validate()?;
                invitation.require_service(crate::discovery::BLUEFIN_ALPN)?;
                if matches!(
                    invitation.intent,
                    crate::InviteIntent::DeviceApproval | crate::InviteIntent::DeviceConnect
                ) {
                    return Err(Error::InvalidMessage);
                }
                if let Some(name) = account_name
                    && (invitation.intent == crate::InviteIntent::Login
                        || name.is_empty()
                        || name.len() > 64
                        || name.chars().any(char::is_control))
                {
                    return Err(Error::InvalidMessage);
                }
                if device_public_key.len() != ML_DSA_65_PUBLIC_KEY_BYTES
                    || !valid_device_label(device_label)
                {
                    return Err(Error::InvalidMessage);
                }
            }
            Self::Finish {
                challenge_id,
                device_signature,
                passkey_response,
                ..
            } => {
                if !valid_challenge(challenge_id)
                    || device_signature.len() != ML_DSA_65_SIGNATURE_BYTES
                    || !passkey_response.is_object()
                {
                    return Err(Error::InvalidMessage);
                }
            }
        }
        Ok(())
    }
}
/// Serialization intentionally has no logging and never includes payloads in
/// an error. Framing bounds apply even to application-specific messages.
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value).map_err(|_| Error::InvalidMessage)?;
    if bytes.is_empty() || bytes.len() > MAX_FRAME_BYTES {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    if bytes.is_empty() || bytes.len() > MAX_FRAME_BYTES {
        return Err(Error::TooLarge);
    }
    serde_json::from_slice(bytes).map_err(|_| Error::InvalidMessage)
}

/// Sent as an Accept alternative so earlier servers still return their
/// ordinary JSON response frames. The response must explicitly opt in too.
pub const COMPACT_ACCEPT: &str = "*/*, application/vnd.bluefin.frames-v1;q=0.1";
pub const FRAME_HEADER: &str = "x-bluefin-frames";
pub const PLAYBACK_HEADER: &str = "x-bluefin-owner-playback";

/// Offer the transport alternative only when ordinary HTTP content negotiation
/// is absent or accepts every type. A specific caller preference stays intact.
pub fn offer_compact_response(headers: &mut Vec<(String, String)>) {
    let accepts: Vec<_> = headers.iter().enumerate()
        .filter(|(_, (key, _))| key.eq_ignore_ascii_case("accept"))
        .map(|(index, _)| index).collect();
    match accepts.as_slice() {
        [] => headers.push(("accept".into(), COMPACT_ACCEPT.into())),
        [index] if headers[*index].1.trim() == "*/*" => {
            headers[*index].1 = COMPACT_ACCEPT.into();
        }
        _ => {}
    }
}

/// No response marker means the legacy JSON records used by earlier hosts.
/// Unknown or duplicated markers must never be guessed or treated as EOF.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseEncoding { Legacy, Binary, Zlib }
impl ResponseEncoding {
    pub fn from_headers(headers: &[(String, String)]) -> Result<Self> {
        let mut modes = headers.iter().filter(|(key, _)| key.eq_ignore_ascii_case(FRAME_HEADER));
        match (modes.next(), modes.next()) {
            (None, None) => Ok(Self::Legacy),
            (Some((_, mode)), None) if mode == "binary-v1" => Ok(Self::Binary),
            (Some((_, mode)), None) if mode == "zlib-v1" => Ok(Self::Zlib),
            _ => Err(Error::InvalidMessage),
        }
    }
    pub fn is_binary(self) -> bool { self != Self::Legacy }
    /// Both the encoded input and decoded result keep the existing byte limit.
    /// Require the checksum and explicit end of exactly one complete stream.
    pub fn decode_body(self, bytes: Vec<u8>, limit: usize) -> Result<Vec<u8>> {
        if bytes.len() > limit { return Err(Error::TooLarge); }
        if self != Self::Zlib { return Ok(bytes); }
        use flate2::{Decompress, FlushDecompress, Status};
        let mut decoder = Decompress::new(true);
        let mut output = Vec::new();
        let mut block = [0; RESPONSE_CHUNK_BYTES];
        loop {
            let before_in = decoder.total_in();
            let before_out = decoder.total_out();
            let status = decoder.decompress(&bytes[before_in as usize..], &mut block,
                FlushDecompress::None).map_err(|_| Error::InvalidMessage)?;
            let count = (decoder.total_out() - before_out) as usize;
            if output.len().saturating_add(count) > limit { return Err(Error::TooLarge); }
            output.extend_from_slice(&block[..count]);
            if status == Status::StreamEnd {
                return if decoder.total_in() as usize == bytes.len() { Ok(output) }
                    else { Err(Error::InvalidMessage) };
            }
            if decoder.total_in() == before_in && count == 0 { return Err(Error::InvalidMessage); }
        }
    }
}

/// A proof is only valid for one channel, account session and exact playback
/// operation. No signed command can be reused as a storage or device command.
pub fn playback_message(
    binding: &[u8; 32], session: &str, method: &str, path: &str, body: &[u8],
) -> Vec<u8> {
    let mut bytes = b"bluefin/owner-playback/1\0".to_vec();
    bytes.extend_from_slice(binding);
    for part in [session.as_bytes(), method.as_bytes(), path.as_bytes()] {
        bytes.extend_from_slice(&(part.len() as u64).to_be_bytes());
        bytes.extend_from_slice(part);
    }
    bytes.extend_from_slice(&Sha256::digest(body));
    bytes
}

/// V1 response bodies are JSON arrays of octets. Borrow the send buffer and
/// deserialize directly into the receive buffer. An internally tagged enum
/// would make serde buffer every array element before decoding the tag.
pub const RESPONSE_CHUNK_BYTES: usize = 8192;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PartKind {
    ResponseChunk,
    ResponseEnd,
}

#[derive(Serialize, Deserialize)]
pub struct ResponsePart<B = Vec<u8>> {
    #[serde(rename = "type")]
    kind: PartKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes: Option<B>,
}

pub fn response_chunk(bytes: &[u8]) -> Envelope<ResponsePart<&[u8]>> {
    Envelope::new(ResponsePart {
        kind: PartKind::ResponseChunk,
        bytes: Some(bytes),
    })
}

impl Envelope<ResponsePart> {
    /// None denotes an explicit end. Some(empty) is distinct and media
    /// streams must reject it to prevent a no-progress read.
    pub fn into_chunk(self) -> Result<Option<Vec<u8>>> {
        if self.version != VERSION {
            return Err(Error::InvalidMessage);
        }
        match (self.body.kind, self.body.bytes) {
            (PartKind::ResponseEnd, None) => Ok(None),
            (PartKind::ResponseChunk, Some(bytes)) if bytes.len() <= RESPONSE_CHUNK_BYTES => {
                Ok(Some(bytes))
            }
            (PartKind::ResponseChunk, Some(_)) => Err(Error::TooLarge),
            _ => Err(Error::InvalidMessage),
        }
    }
}

#[cfg(test)]
mod finish_rejection_tests {
    use super::*;
    fn finish() -> Request {
        Request::Finish {
            request_id: [1; 32],
            challenge_id: "a".repeat(64),
            passkey_response: serde_json::json!({"type":"public-key","response":{"signature":"signed"}}),
            device_signature: vec![2; ML_DSA_65_SIGNATURE_BYTES],
        }
    }
    fn rejection(request: &Request) -> Response {
        Response::FinishRejected {
            request_id: request.request_id(),
            request_hash: request.fingerprint().unwrap(),
            challenge_id: "a".repeat(64),
            reason: FinishRejectionReason::AccountChanged,
        }
    }
    #[test]
    fn finish_rejection_requires_exact_request_id_hash_and_challenge() {
        let request = finish();
        let rejected = rejection(&request);
        assert_eq!(
            rejected.verified_finish_rejection(&request).unwrap(),
            Some(FinishRejectionReason::AccountChanged)
        );
        for field in ["request_id", "request_hash", "challenge_id"] {
            let mut wire = serde_json::to_value(&rejected).unwrap();
            wire[field] = if field == "challenge_id" {
                serde_json::json!("b".repeat(64))
            } else {
                serde_json::json!(vec![9u8; 32])
            };
            let wrong: Response = serde_json::from_value(wire).unwrap();
            assert!(
                wrong.verified_finish_rejection(&request).is_err(),
                "{field}"
            );
        }
        let mut changed = finish();
        if let Request::Finish {
            passkey_response, ..
        } = &mut changed
        {
            *passkey_response = serde_json::json!({"different":"credential"});
        }
        assert!(rejected.verified_finish_rejection(&changed).is_err());
        let mut changed = finish();
        if let Request::Finish {
            device_signature, ..
        } = &mut changed
        {
            device_signature[0] ^= 1;
        }
        assert!(rejected.verified_finish_rejection(&changed).is_err());
        let encoded = serde_json::to_value(Envelope::new(rejected)).unwrap();
        assert_eq!(encoded["body"]["type"], "finish_rejected");
        assert_eq!(encoded["body"]["reason"], "account_changed");
    }
    #[test]
    fn generic_finish_errors_and_successes_never_prove_no_grant() {
        let request = finish();
        for code in [
            FailureCode::Denied,
            FailureCode::Used,
            FailureCode::Invalid,
            FailureCode::RetryLater,
        ] {
            assert_eq!(
                Response::Error {
                    request_id: request.request_id(),
                    code
                }
                .verified_finish_rejection(&request)
                .unwrap(),
                None
            );
        }
        assert_eq!(
            Response::FinishResult {
                request_id: request.request_id(),
                session: serde_json::json!({"kind":"session"})
            }
            .verified_finish_rejection(&request)
            .unwrap(),
            None
        );
        let mut malformed = serde_json::to_value(rejection(&request)).unwrap();
        malformed["reason"] = serde_json::json!("unknown");
        assert!(serde_json::from_value::<Response>(malformed).is_err());
    }

    #[test]
    fn claim_expired_is_a_bound_terminal_receipt_not_a_generic_expiry() {
        let request = finish();
        let rejected = Response::FinishRejected {
            request_id: request.request_id(),
            request_hash: request.fingerprint().unwrap(),
            challenge_id: "a".repeat(64),
            reason: FinishRejectionReason::ClaimExpired,
        };
        let wire = serde_json::to_value(&rejected).unwrap();
        assert_eq!(wire["reason"], "claim_expired");
        let restored: Response = serde_json::from_value(wire).unwrap();
        assert_eq!(
            restored.verified_finish_rejection(&request).unwrap(),
            Some(FinishRejectionReason::ClaimExpired)
        );
        assert_eq!(
            Response::Error {
                request_id: request.request_id(),
                code: FailureCode::Expired
            }
            .verified_finish_rejection(&request)
            .unwrap(),
            None
        );
        let mut changed = finish();
        if let Request::Finish { request_id, .. } = &mut changed {
            *request_id = [8; 32];
        }
        assert!(restored.verified_finish_rejection(&changed).is_err());
    }
}
