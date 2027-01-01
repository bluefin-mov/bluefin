//! Independent installation identity and durable claim journal. No account authority.
type Result<T> = std::result::Result<T, String>;
use crate::{
    ConnectInvite, Error, ServerAddress,
    device_link::{Peer, SERVICE},
};
use serde::{Deserialize, Serialize};
#[cfg(any(target_arch = "wasm32", test))]
use serde_json::{Value, json};
use std::net::SocketAddr;
use zeroize::Zeroize;

pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_PEERS: usize = 64;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerRoute {
    pub peer: Peer,
    pub relay_urls: Vec<String>,
    pub direct_addresses: Vec<SocketAddr>,
}

impl PeerRoute {
    /// A saved pairing may have no currently usable route. It remains a pin,
    /// not permission to guess an address or contact an unapproved relay.
    pub fn validate(&self) -> crate::Result<()> {
        if self.peer.endpoint_id == [0; 32] || self.peer.certificate_sha256 == [0; 32] {
            return Err(Error::InvalidFields);
        }
        if self.relay_urls.is_empty() && self.direct_addresses.is_empty() {
            return Ok(());
        }
        self.address(crate::device_link::SERVICE).map(|_| ())
    }

    pub fn address(&self, service: &str) -> crate::Result<ServerAddress> {
        let address = ServerAddress {
            endpoint_id: self.peer.endpoint_id,
            server_certificate_sha256: self.peer.certificate_sha256,
            service: service.into(),
            relay_urls: self.relay_urls.clone(),
            direct_addresses: self.direct_addresses.clone(),
        };
        if service == crate::protocol::GOSSIP_SERVICE
            && address.relay_urls.is_empty()
            && address.direct_addresses.is_empty()
        {
            // A group roster is authorization for this saved pin, even when
            // no dial route is currently known. The transport still refuses
            // an outbound connection without a validated route.
            self.validate()?;
        } else {
            address.validate()?;
        }
        Ok(address)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationGroup {
    pub topic: [u8; 32],
    pub label: String,
    pub peers: Vec<[u8; 32]>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Preparing,
    Confirming,
    Acknowledging,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    pub invitation: ConnectInvite,
    pub request_id: [u8; 16],
    pub phase: Phase,
}
impl Pending {
    pub fn peer(&self) -> Peer {
        Peer {
            endpoint_id: self.invitation.endpoint_id,
            certificate_sha256: self.invitation.server_certificate_sha256,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u8,
    /// Local, protected pre-claim. Never included in public status or discovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_lookup: Option<ManualLookup>,
    pub seed: [u8; 32],
    /// Separate from the installation key. This field stays inside the encrypted journal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) browser_member: Option<[u8; 32]>,
    // Routing pins only. The resource owner still verifies the signed history.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) browser_targets: std::collections::BTreeMap<String, [u8; 32]>,
    // The signed enrollment head received on the paired consent channel.
    // Legacy routing pins are preserved until this particular NAS is reviewed.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) browser_enrollments: std::collections::BTreeMap<String, [u8; 32]>,
    pub peers: Vec<Peer>,
    pub pending: Option<Pending>,
    pub issue: Option<[u8; 16]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer_state: Option<crate::device_link::IssuerSnapshot>,
    // Only a freshly issued browser invitation starts at zero. Older saved
    // invitations retain QR/link access but have no trusted attempt history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numeric_attempts: Option<u8>,
    #[serde(default)]
    pub notification_groups: Vec<NotificationGroup>,
    #[serde(default)]
    pub mesh_paused: bool,
    #[serde(default)]
    pub peer_routes: Vec<PeerRoute>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManualLookup {
    pub code: String,
    pub request_id: [u8; 16],
    pub deadline: u64,
}
impl Drop for ManualLookup {
    fn drop(&mut self) {
        self.code.zeroize();
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        self.seed.zeroize();
        self.browser_member.zeroize();
    }
}
impl Profile {
    pub fn new(seed: [u8; 32]) -> Self {
        Self {
            version: 1,
            seed,
            browser_member: None,
            browser_targets: Default::default(),
            browser_enrollments: Default::default(),
            peers: Vec::new(),
            pending: None,
            manual_lookup: None,
            issue: None,
            issuer_state: None,
            numeric_attempts: None,
            notification_groups: Vec::new(),
            mesh_paused: false,
            peer_routes: Vec::new(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.version != 1
            || self.seed == [0; 32]
            || self.browser_member.is_some_and(|k| k == [0; 32] || k == self.seed)
            || self.browser_targets.len() > MAX_PEERS
            || self.browser_enrollments.iter().any(|(server, head)| {
                *head == [0; 32] || !self.browser_targets.contains_key(server)
            })
            || self.browser_member.is_none() && !self.browser_targets.is_empty()
            || self.browser_targets.iter().any(|(server, account)| {
                *account == [0; 32] || server.len() != 64
                    || !server.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            || self.peers.len() > MAX_PEERS
            || self.numeric_attempts.is_some_and(|n| {
                self.issuer_state.is_none() || n > crate::device_link::MAX_MATCH_ATTEMPTS
            })
            || self.issue == Some([0; 16])
            || self.pending.is_some() && self.issue.is_some()
        {
            return Err(
                "The saved device-link identity is invalid. It has not been replaced.".into(),
            );
        }
        if let Some(lookup) = &self.manual_lookup {
            if self.issue.is_some() || self.pending.is_some() || lookup.request_id == [0; 16]
                || lookup.deadline == 0 || lookup.code.len() != 30
                || !lookup.code.bytes().enumerate().all(|(i, b)| {
                    if matches!(i, 5 | 11 | 17 | 23) { b == b'-' }
                    else { b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b) }
                })
            {
                return Err("Invalid saved pairing code.".into());
            }
        }
        if let Some(snapshot)=&self.issuer_state {
            if self.issue.is_none() || self.pending.is_some() {return Err("The saved issuer has no operation owner.".into());}
            snapshot.validate().map_err(|_| "The saved issuer state is invalid.")?;
        }
        let mut ids = std::collections::BTreeSet::new();
        for peer in &self.peers {
            if peer.endpoint_id == [0; 32]
                || peer.certificate_sha256 == [0; 32]
                || !ids.insert(peer.endpoint_id)
            {
                return Err("The saved device list is invalid.".into());
            }
        }
        if self.notification_groups.len() > 32 || self.peer_routes.len() > MAX_PEERS {
            return Err("The saved mesh policy exceeds the installation limit.".into());
        }
        let mut topics = std::collections::BTreeSet::new();
        for group in &self.notification_groups {
            if group.topic == [0; 32]
                || !topics.insert(group.topic)
                || group.label.trim().is_empty()
                || group.label.len() > 160
                || group.label.chars().any(char::is_control)
                || group.peers.len() > MAX_PEERS
            {
                return Err("Invalid saved notification scope.".into());
            }
            let mut selected = std::collections::BTreeSet::new();
            if group
                .peers
                .iter()
                .any(|peer| !ids.contains(peer) || !selected.insert(*peer))
            {
                return Err("Notification scopes must select confirmed peers.".into());
            }
        }
        let mut routes = std::collections::BTreeSet::new();
        for route in &self.peer_routes {
            if !self.peers.contains(&route.peer) || !routes.insert(route.peer.endpoint_id) {
                return Err("Saved routes must retain the confirmed device pins.".into());
            }
            route
                .address(SERVICE)
                .map_err(|_| "Invalid saved device route.")?;
        }
        if let Some(pending) = &self.pending {
            pending
                .invitation
                .require_service(SERVICE)
                .map_err(|_| "The saved invitation is invalid.")?;
            if pending.request_id == [0; 16]
                || pending.invitation.account_hint.is_some()
                || pending.invitation.authority_id != pending.invitation.endpoint_id
                || pending.phase == Phase::Acknowledging && !self.peers.contains(&pending.peer())
            {
                return Err(
                    "The saved claim is invalid. Resume with the original installation.".into(),
                );
            }
        }
        Ok(())
    }
    #[cfg(any(target_arch = "wasm32", test))]
    /// Apply to a private candidate copy. Persist before permitting the
    /// transport step, including a delivery whose network write can fail.
    pub fn record_numeric_match(
        &mut self,
        invitation_id: [u8; 32],
        step: crate::device_link::MatchStep,
        now: u64,
    ) -> bool {
        use crate::device_link::{Enrollment, MAX_MATCH_ATTEMPTS, MatchStep};
        let Some(snapshot) = &self.issuer_state else { return false };
        if self.issue.is_none()
            || snapshot.invitation.invitation_id != invitation_id
            || snapshot.invitation.expires_at_unix_ms <= now
            || !matches!(snapshot.enrollment, Enrollment::Open)
        {
            return false;
        }
        self.numeric_attempts = match (step, self.numeric_attempts) {
            (MatchStep::Attempt, Some(n)) if n < MAX_MATCH_ATTEMPTS => Some(n + 1),
            (MatchStep::Deliver, Some(1..=MAX_MATCH_ATTEMPTS)) => None,
            _ => return false,
        };
        true
    }

    #[cfg(any(target_arch = "wasm32", test))]
    pub fn decode(text: &str) -> Result<Self> {
        if text.is_empty() || text.len() > MAX_BYTES {
            return Err("Device journal size limit.".into());
        }
        let profile: Self =
            serde_json::from_str(text).map_err(|_| "The device journal could not be read.")?;
        profile.validate()?;
        Ok(profile)
    }
    #[cfg(any(target_arch = "wasm32", test))]
    pub fn encode(&self) -> Result<String> {
        self.validate()?;
        let text =
            serde_json::to_string(self).map_err(|_| "The device journal could not be saved.")?;
        if text.len() > MAX_BYTES {
            return Err("Device journal size limit.".into());
        }
        Ok(text)
    }
    pub fn remember(&mut self, peer: Peer) -> Result<()> {
        if peer.endpoint_id == [0; 32] || peer.certificate_sha256 == [0; 32] {
            return Err("Invalid device identity.".into());
        }
        if let Some(existing) = self
            .peers
            .iter()
            .find(|p| p.endpoint_id == peer.endpoint_id)
        {
            return if *existing == peer {
                Ok(())
            } else {
                Err("This device's identity changed. Verify it before linking again.".into())
            };
        }
        if self.peers.len() >= MAX_PEERS {
            return Err("Remove a linked device before adding another.".into());
        }
        self.peers.push(peer);
        Ok(())
    }
    /// Route hints may be saved only after the exact pairing was committed.
    /// Relay hints do not become application relay permission.
    pub fn remember_route(
        &mut self,
        peer: Peer,
        relay_urls: Vec<String>,
        direct_addresses: Vec<std::net::SocketAddr>,
    ) -> Result<bool> {
        if !self.peers.contains(&peer) {
            return Err("Confirm the device before saving its routes.".into());
        }
        let route = PeerRoute {
            peer,
            relay_urls,
            direct_addresses,
        };
        route
            .address(SERVICE)
            .map_err(|_| "Invalid saved device route.")?;
        if let Some(saved) = self
            .peer_routes
            .iter_mut()
            .find(|saved| saved.peer.endpoint_id == peer.endpoint_id)
        {
            if *saved == route {
                return Ok(false);
            }
            *saved = route;
        } else {
            self.peer_routes.push(route);
        }
        self.validate()?;
        Ok(true)
    }
    pub fn forget(&mut self, endpoint: [u8; 32]) -> bool {
        let before = self.peers.len();
        self.peers.retain(|peer| peer.endpoint_id != endpoint);
        self.peer_routes
            .retain(|route| route.peer.endpoint_id != endpoint);
        for group in &mut self.notification_groups {
            group.peers.retain(|peer| *peer != endpoint);
        }
        self.peers.len() != before
    }
    #[cfg(any(target_arch = "wasm32", test))]
    pub fn public(&self) -> Value {
        json!({"schema":1,"peers":self.peers.iter().map(|peer| json!({
            "id":hex(&peer.endpoint_id),"certificate":hex(&peer.certificate_sha256),
            "sharingLabel":sharing_label(peer),
            "label":format!("Bluefin {}",&hex(&peer.endpoint_id)[..8])})).collect::<Vec<_>>(),
            "pending":self.pending.as_ref().map(|p| json!({"phase":p.phase,
                "expiresAtUnixMs":p.invitation.expires_at_unix_ms}))
                .or_else(|| self.manual_lookup.as_ref().map(|lookup| json!({
                    "phase":"preparing","resolving":true,"expiresAtUnixMs":lookup.deadline
                }))),"issuing":self.issue.is_some()})
    }
}
// Match the native sharing display. Keep Remote's separate legacy label
// and never use a short display alias to authorize access.
#[cfg(any(target_arch = "wasm32", test))]
fn sharing_label(peer: &Peer) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::new()
        .chain_update(peer.endpoint_id)
        .chain_update(peer.certificate_sha256)
        .finalize();
    format!("Bluefin {}", hex(&digest[..6]))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_lookup_survives_reload_without_exposing_code_or_claiming_a_peer() {
        let mut saved = Profile::new([1; 32]);
        let code = "01234-56789-ABCDE-FGHJK-MNPQRS";
        saved.manual_lookup = Some(ManualLookup { code: code.into(), request_id: [2;16], deadline: 123 });
        let mut restored = Profile::decode(&saved.encode().unwrap()).unwrap();
        assert_eq!(restored.manual_lookup.as_ref().unwrap().code, code);
        assert_eq!(restored.public()["pending"]["resolving"], true);
        assert!(!restored.public().to_string().contains(code));
        assert!(restored.peers.is_empty());
        restored.issue = Some([3;16]);
        assert!(restored.validate().is_err());
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    #[test]
    fn numeric_attempts_and_consumption_survive_issuer_restart() {
        use crate::device_link::{MAX_MATCH_ATTEMPTS, MatchStep::*};
        use crate::native::{DeviceIdentity, device_link::DeviceLinkHost};
        let mut profile = Profile::new([43; 32]);
        let snapshot = DeviceLinkHost::local_invitation(
            &DeviceIdentity::from_seed(profile.seed).unwrap(),
            vec!["https://relay.example/".into()],
            300,
        ).unwrap();
        let id = snapshot.invitation.invitation_id;
        let deadline = snapshot.invitation.expires_at_unix_ms;
        profile.issue = Some([5; 16]);
        profile.issuer_state = Some(snapshot);
        let reload = |p: &Profile| Profile::decode(&p.encode().unwrap()).unwrap();
        assert!(!reload(&profile).record_numeric_match(id, Attempt, deadline - 1));
        profile.numeric_attempts = Some(0);
        assert!(!profile.record_numeric_match(id, Deliver, deadline - 1));
        assert!(!profile.record_numeric_match([0; 32], Attempt, deadline - 1));
        assert!(!profile.record_numeric_match(id, Attempt, deadline));
        for attempt in 1..=MAX_MATCH_ATTEMPTS {
            assert!(profile.record_numeric_match(id, Attempt, deadline - 1));
            profile = reload(&profile);
            assert_eq!(profile.numeric_attempts, Some(attempt));
            assert!(!profile.public().to_string().contains("numeric_attempts"));
        }
        assert!(!profile.record_numeric_match(id, Attempt, deadline - 1));
        assert!(!profile.record_numeric_match(id, Deliver, deadline));
        assert!(profile.record_numeric_match(id, Deliver, deadline - 1));
        profile = reload(&profile);
        assert!(!profile.record_numeric_match(id, Deliver, deadline - 1));
        assert!(!profile.record_numeric_match(id, Attempt, deadline - 1));
        assert!(profile.peers.is_empty());
        profile.numeric_attempts = Some(MAX_MATCH_ATTEMPTS + 1);
        assert!(profile.encode().is_err());
    }

    fn peer(n: u8) -> Peer {
        Peer {
            endpoint_id: [n; 32],
            certificate_sha256: [n + 1; 32],
        }
    }
    #[test]
    fn older_journals_gain_no_implicit_mesh_permissions_and_forget_prunes_scopes() {
        let mut old = serde_json::to_value(Profile::new([42; 32])).unwrap();
        for key in ["notification_groups", "mesh_paused", "peer_routes"] {
            old.as_object_mut().unwrap().remove(key);
        }
        let mut profile = Profile::decode(&old.to_string()).unwrap();
        assert!(profile.notification_groups.is_empty());
        assert!(profile.peer_routes.is_empty());
        profile.remember(peer(3)).unwrap();
        assert!(
            profile
                .remember_route(peer(5), vec!["https://relay.example/".into()], vec![])
                .is_err()
        );
        assert!(
            profile
                .remember_route(peer(3), vec!["https://relay.example/".into()], vec![])
                .unwrap()
        );
        assert!(
            !profile
                .remember_route(peer(3), vec!["https://relay.example/".into()], vec![])
                .unwrap()
        );
        profile.notification_groups.push(NotificationGroup {
            topic: [8; 32],
            label: "Explicit group".into(),
            peers: vec![peer(3).endpoint_id],
        });
        let mut decoded = Profile::decode(&profile.encode().unwrap()).unwrap();
        assert!(decoded.forget(peer(3).endpoint_id));
        decoded.validate().unwrap();
        assert!(decoded.peer_routes.is_empty());
        assert!(decoded.notification_groups[0].peers.is_empty());
    }
    #[test]
    fn device_public_view_contains_no_seed_or_account_authority() {
        let mut value = Profile::new([42; 32]);
        value.remember(peer(3)).unwrap();
        let public = value.public().to_string();
        assert!(!public.contains("seed"));
        assert!(!public.contains("account"));
        assert_eq!(
            Profile::decode(&value.encode().unwrap()).unwrap().peers,
            vec![peer(3)]
        );
    }
    #[test]
    fn sharing_alias_uses_both_pins_without_revealing_the_endpoint_prefix() {
        let first = peer(3);
        let mut second = first;
        second.endpoint_id[31] ^= 1;
        let mut rotated = first;
        rotated.certificate_sha256[31] ^= 1;
        let mut profile = Profile::new([42; 32]);
        profile.remember(first).unwrap();
        let display = profile.public();
        assert_eq!(display["peers"][0]["sharingLabel"], "Bluefin 505a9c6ac70b");
        assert_ne!(sharing_label(&first), sharing_label(&second));
        assert_ne!(sharing_label(&first), sharing_label(&rotated));
    }

    #[test]
    fn duplicate_or_changed_peer_keys_cannot_replace_an_existing_link() {
        let mut value = Profile::new([42; 32]);
        value.remember(peer(3)).unwrap();
        value.remember(peer(3)).unwrap();
        assert_eq!(value.peers.len(), 1);
        assert!(
            value
                .remember(Peer {
                    certificate_sha256: [7; 32],
                    ..peer(3)
                })
                .is_err()
        );
        value.peers.push(peer(3));
        assert!(value.validate().is_err());
    }
    #[test]
    fn corrupt_identity_never_becomes_a_fresh_identity() {
        assert!(Profile::decode("{}").is_err());
        assert!(Profile::new([0; 32]).encode().is_err());
        let mut value = Profile::new([42; 32]);
        for n in 1..=64 {
            value.remember(peer(n)).unwrap();
        }
        assert!(value.remember(peer(65)).is_err());
    }
}
