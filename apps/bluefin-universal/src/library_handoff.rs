//! Original-account consent is durable before pairing can acknowledge completion.
//! It contains account identity and a pinned route, never an authorizer session.
use crate::protocol::Result;
use mesh_connect::{
    device_link::Peer,
    library_link::{LibraryRoute, PeerLibraryRoutes},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Collection {
    pub folder_id: uuid::Uuid,
    pub friend_access: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Consent {
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<Collection>,
    pub route: LibraryRoute,
    pub recipient_fingerprint: Option<String>,
    pub completed_registration: Option<String>,
    #[serde(default)]
    pub available: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Intent {
    pub operation: String,
    pub installation: [u8; 32],
    pub peer: Option<Peer>,
    pub consent: Option<Consent>,
    #[serde(default)]
    pub cancelled: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Book {
    pub intents: Vec<Intent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub viewers: Vec<ViewerInvitation>,
}
/// Scope chosen by the issuer before pairing. This creates no offer until the
/// parent operation has committed its exact winning peer. A separate operation
/// keeps library preparation out of device confirmation's ready condition.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ViewerInvitation {
    pub parent: String,
    pub operation: String,
    pub installation: [u8; 32],
    pub consent: Consent,
    pub expires_at_unix_ms: u64,
}
pub(crate) fn operation(value: [u8; 16]) -> String {
    crate::device_link_journal::hex(&value)
}
fn valid_operation(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && value.bytes().any(|b| b != b'0')
}
fn valid_peer(peer: Peer) -> bool {
    peer.endpoint_id != [0; 32] && peer.certificate_sha256 != [0; 32]
}
fn invalid() -> String {
    "The original library-sharing consent is unavailable. It has been retained.".into()
}
impl Book {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.viewers.len() > 32
            || self.viewers.iter().any(|v| {
                !valid_operation(&v.parent)
                    || !valid_operation(&v.operation)
                    || v.parent == v.operation
                    || v.installation == [0; 32]
                    || v.expires_at_unix_ms == 0
                    || v.consent.scope.is_empty()
                    || v.consent.scope.len() > 16_384
                    || v.consent.route.validate().is_err()
                    || v.consent
                        .collection
                        .is_none_or(|c| c.folder_id.is_nil() || c.friend_access)
                    || v.consent.available
                    || v.consent.recipient_fingerprint.is_some()
                    || v.consent.completed_registration.is_some()
                    || !self.intents.iter().any(|i| {
                        i.operation == v.parent
                            && i.installation == v.installation
                            && i.consent.is_none()
                    })
            })
        {
            return Err(invalid());
        }
        let mut parents = std::collections::BTreeSet::new();
        let mut children = std::collections::BTreeSet::new();
        if self.viewers.iter().any(|v| {
            !parents.insert((&v.parent, v.installation))
                || !children.insert(&v.operation)
                || self.intents.iter().any(|i| i.operation == v.operation)
        }) {
            return Err(invalid());
        }
        if self.intents.len() > 512 {
            return Err(invalid());
        }
        let mut seen = std::collections::BTreeSet::new();
        for intent in &self.intents {
            if !valid_operation(&intent.operation)
                || intent.installation == [0; 32]
                || !seen.insert((
                    &intent.operation,
                    intent.installation,
                    intent
                        .consent
                        .as_ref()
                        .map(|consent| (&consent.scope, &consent.route.route_id)),
                ))
                || intent.peer.is_some_and(|peer| !valid_peer(peer))
            {
                return Err(invalid());
            }
            if let Some(consent) = &intent.consent {
                consent.route.validate().map_err(|_| invalid())?;
                if consent.collection.is_some_and(|c| c.folder_id.is_nil())
                    || consent.scope.is_empty()
                    || consent.scope.len() > 16_384
                    || consent
                        .recipient_fingerprint
                        .as_ref()
                        .is_some_and(|value| !mesh_connect::library_link::valid_id(value))
                    || consent
                        .completed_registration
                        .as_ref()
                        .is_some_and(|value| !mesh_connect::library_link::valid_id(value))
                    || (consent.available || consent.completed_registration.is_some())
                        && consent.recipient_fingerprint.is_none()
                    || consent.available && consent.completed_registration.is_some()
                {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }
    pub(crate) fn stage_viewer(&mut self, value: ViewerInvitation) -> Result<()> {
        self.viewers.push(value);
        if let Err(e) = self.validate() {
            self.viewers.pop();
            return Err(e);
        }
        Ok(())
    }
    pub(crate) fn viewer_peer(
        &self,
        value: &ViewerInvitation,
        peers: &[Peer],
        now: u64,
    ) -> Option<Peer> {
        if now >= value.expires_at_unix_ms {
            return None;
        }
        self.intents
            .iter()
            .find(|i| {
                i.operation == value.parent
                    && i.installation == value.installation
                    && !i.cancelled
                    && i.consent.is_none()
            })
            .and_then(|i| i.peer)
            .filter(|peer| peers.contains(peer))
    }
    pub(crate) fn activate_viewer(&mut self, parent: &str, peers: &[Peer], now: u64) -> Result<()> {
        self.validate()?;
        if self.intents.len() >= 512 {
            return Err(invalid());
        }
        let at = self
            .viewers
            .iter()
            .position(|v| v.parent == parent)
            .ok_or_else(invalid)?;
        let value = self.viewers[at].clone();
        let peer = self.viewer_peer(&value, peers, now).ok_or_else(invalid)?;
        // Do not call capture_many here. A new child must not cancel a separate
        // in-flight pairing on the same installation.
        self.intents.push(Intent {
            operation: value.operation,
            installation: value.installation,
            peer: Some(peer),
            consent: Some(value.consent),
            cancelled: false,
        });
        self.viewers.remove(at);
        self.validate()
    }
    /// Replaying capture never replaces the original account, including explicit no-account.
    pub(crate) fn capture(
        &mut self,
        operation: String,
        installation: [u8; 32],
        consent: Option<(String, LibraryRoute)>,
    ) -> Result<()> {
        self.capture_many(operation, installation, consent.into_iter().collect())
    }
    pub(crate) fn capture_many(
        &mut self,
        operation: String,
        installation: [u8; 32],
        consents: Vec<(String, LibraryRoute)>,
    ) -> Result<()> {
        if self
            .intents
            .iter()
            .any(|saved| saved.operation == operation && saved.installation == installation)
        {
            return self.validate();
        }
        if consents.len() > 32 {
            return Err("Too many libraries in one connection.".into());
        }
        for intent in &mut self.intents {
            if intent.installation == installation && intent.peer.is_none() {
                intent.cancelled = true;
            }
        }
        self.intents
            .retain(|intent| !intent.cancelled || intent.peer.is_some());
        self.viewers.retain(|v| {
            self.intents.iter().any(|i| {
                i.operation == v.parent && i.installation == v.installation && !i.cancelled
            })
        });
        let mut next = Vec::new();
        let mut routes = std::collections::BTreeSet::new();
        for (scope, route) in consents {
            if !routes.insert(route.route_id.clone()) {
                continue;
            }
            next.push(Intent {
                operation: operation.clone(),
                installation,
                peer: None,
                cancelled: false,
                consent: Some(Consent {
                    scope,
                    collection: None,
                    route,
                    recipient_fingerprint: None,
                    completed_registration: None,
                    available: false,
                }),
            });
        }
        if next.is_empty() {
            next.push(Intent {
                operation,
                installation,
                peer: None,
                cancelled: false,
                consent: None,
            });
        }
        let original = self.intents.len();
        self.intents.extend(next);
        if let Err(error) = self.validate() {
            self.intents.truncate(original);
            return Err(error);
        }
        Ok(())
    }
    pub(crate) fn bind(
        &mut self,
        operation: &str,
        installation: [u8; 32],
        peer: Peer,
    ) -> Result<bool> {
        if !valid_peer(peer) {
            return Err(invalid());
        }
        let mut matched = false;
        let mut changed = false;
        for intent in self
            .intents
            .iter_mut()
            .filter(|intent| intent.operation == operation && intent.installation == installation)
        {
            matched = true;
            if intent.cancelled || intent.peer.is_some_and(|saved| saved != peer) {
                return Err(invalid());
            }
            changed |= intent.peer.is_none();
            intent.peer = Some(peer);
        }
        if !matched {
            return Err(invalid());
        }
        Ok(changed)
    }
    /// A pre-picker browser could tie several implicit offers to one pairing.
    /// Preserve the confirmed peer and any receipts, but never retry an
    /// unreviewed grant or make device confirmation depend on its approval.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) fn separate_browser_pairing(&mut self) -> Result<()> {
        let mut empty = std::collections::BTreeMap::new();
        for intent in &mut self.intents {
            if !intent.cancelled
                && intent.consent.as_ref().is_some_and(|c| {
                    c.collection.is_none() && !c.available && c.completed_registration.is_none()
                })
            {
                intent.consent = None;
            }
            if intent.consent.is_none() {
                let key = (intent.operation.clone(), intent.installation);
                let binding = (intent.peer, intent.cancelled);
                if empty.insert(key, binding).is_some_and(|old| old != binding) {
                    return Err(invalid());
                }
            }
        }
        self.intents.retain(|i| {
            i.consent.is_some()
                || empty
                    .remove(&(i.operation.clone(), i.installation))
                    .is_some()
        });
        Ok(())
    }

    pub(crate) fn ready(
        &self,
        operation: &str,
        installation: [u8; 32],
        peer: Peer,
    ) -> Result<bool> {
        let values: Vec<_> = self
            .intents
            .iter()
            .filter(|intent| intent.operation == operation && intent.installation == installation)
            .collect();
        if values.is_empty() {
            return Err(invalid());
        }
        Ok(values.iter().all(|intent| {
            intent.peer == Some(peer)
                && !intent.cancelled
                && (intent.consent.as_ref().is_none_or(|consent| {
                    consent.available || consent.completed_registration.is_some()
                }))
        }))
    }
    pub(crate) fn offers(
        &self,
        installation: [u8; 32],
        peers: &[Peer],
        scope: Option<&str>,
    ) -> Vec<PeerLibraryRoutes> {
        let mut offers: Vec<PeerLibraryRoutes> = vec![];
        for intent in &self.intents {
            let (Some(peer), Some(consent)) = (intent.peer, intent.consent.as_ref()) else {
                continue;
            };
            if intent.installation != installation
                || intent.cancelled
                || !peers.contains(&peer)
                || Some(consent.scope.as_str()) != scope
                || consent.available
                || consent.completed_registration.is_some()
            {
                continue;
            }
            if let Some(offer) = offers.iter_mut().find(|offer| offer.peer == peer) {
                if !offer
                    .routes
                    .iter()
                    .any(|route| route.route_id == consent.route.route_id)
                {
                    offer.routes.push(consent.route.clone());
                }
            } else {
                offers.push(PeerLibraryRoutes {
                    peer,
                    routes: vec![consent.route.clone()],
                });
            }
        }
        offers
    }
    pub(crate) fn authorize_notice(
        &mut self,
        installation: [u8; 32],
        peer: Peer,
        route: &LibraryRoute,
        scope: &str,
        fingerprint: &str,
    ) -> Result<Option<String>> {
        if !mesh_connect::library_link::valid_id(fingerprint) {
            return Err(invalid());
        }
        let Some(intent) = self.intents.iter_mut().rev().find(|intent| {
            !intent.cancelled
                && intent.installation == installation
                && intent.peer == Some(peer)
                && intent.consent.as_ref().is_some_and(|consent| {
                    consent.scope == scope
                        && consent.route.route_id == route.route_id
                        && !consent.available
                        && consent.completed_registration.is_none()
                })
        }) else {
            return Ok(None);
        };
        let consent = intent.consent.as_mut().ok_or_else(invalid)?;
        if consent
            .recipient_fingerprint
            .as_ref()
            .is_some_and(|saved| saved != fingerprint)
        {
            return Err(
                "The library recipient key changed. The original consent has been retained.".into(),
            );
        }
        consent.recipient_fingerprint = Some(fingerprint.to_owned());
        Ok(Some(intent.operation.clone()))
    }
    pub(crate) fn complete(
        &mut self,
        operation: &str,
        installation: [u8; 32],
        fingerprint: &str,
        registration: Option<&str>,
        route_id: &str,
    ) -> Result<()> {
        let intent = self
            .intents
            .iter_mut()
            .find(|intent| {
                intent.operation == operation
                    && intent.installation == installation
                    && intent
                        .consent
                        .as_ref()
                        .is_some_and(|consent| consent.route.route_id == route_id)
            })
            .ok_or_else(invalid)?;
        let consent = intent.consent.as_mut().ok_or_else(invalid)?;
        if intent.cancelled
            || consent.recipient_fingerprint.as_deref() != Some(fingerprint)
            || registration.is_some_and(|id| !mesh_connect::library_link::valid_id(id))
            || consent
                .completed_registration
                .as_deref()
                .is_some_and(|saved| Some(saved) != registration)
            || consent.available && registration.is_some()
        {
            return Err(invalid());
        }
        if let Some(registration) = registration {
            consent.completed_registration = Some(registration.to_owned());
        } else {
            consent.available = true;
        }
        Ok(())
    }
    pub(crate) fn cancel_pending_scope(&mut self, scope: &str) {
        self.viewers.retain(|v| v.consent.scope != scope);
        for intent in &mut self.intents {
            if intent.consent.as_ref().is_some_and(|consent| {
                consent.scope == scope
                    && !consent.available
                    && consent.completed_registration.is_none()
            }) {
                intent.cancelled = true;
            }
        }
    }
    pub(crate) fn route_cancelled(
        &self,
        operation: &str,
        installation: [u8; 32],
        route: &str,
    ) -> bool {
        self.intents
            .iter()
            .find(|intent| {
                intent.operation == operation
                    && intent.installation == installation
                    && intent
                        .consent
                        .as_ref()
                        .is_some_and(|consent| consent.route.route_id == route)
            })
            .is_none_or(|intent| intent.cancelled)
    }
    pub(crate) fn reconcile_peers(&mut self, installation: [u8; 32], peers: &[Peer]) -> bool {
        let mut changed = false;
        for intent in &mut self.intents {
            if intent.installation == installation
                && !intent.cancelled
                && intent.peer.is_some_and(|peer| !peers.contains(&peer))
            {
                intent.cancelled = true;
                changed = true;
            }
        }
        changed
    }
    pub(crate) fn cancelled(&self, operation: &str, installation: [u8; 32]) -> bool {
        self.intents
            .iter()
            .find(|intent| intent.operation == operation && intent.installation == installation)
            .is_none_or(|intent| intent.cancelled)
    }
    pub(crate) fn remove_peer(&mut self, peer: Peer) {
        for intent in &mut self.intents {
            if intent.peer == Some(peer) {
                intent.cancelled = true;
            }
        }
    }
    pub(crate) fn pending(&self) -> bool {
        self.intents.iter().any(|intent| {
            !intent.cancelled
                && intent.consent.as_ref().is_some_and(|consent| {
                    !consent.available && consent.completed_registration.is_none()
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn route() -> LibraryRoute {
        LibraryRoute::new(
            mesh_connect::ServerAddress {
                endpoint_id: [11; 32],
                server_certificate_sha256: [12; 32],
                service: "bluefin/connect/1".into(),
                relay_urls: vec![],
                direct_addresses: vec!["127.0.0.1:1001".parse().unwrap()],
            },
            "account".into(),
            "Library".into(),
        )
        .unwrap()
    }
    fn peer() -> Peer {
        Peer {
            endpoint_id: [13; 32],
            certificate_sha256: [14; 32],
        }
    }
    fn viewer(book: &mut Book) -> ViewerInvitation {
        let parent = operation([1; 16]);
        book.capture(parent.clone(), [2; 32], None).unwrap();
        ViewerInvitation {
            parent,
            operation: operation([3; 16]),
            installation: [2; 32],
            consent: Consent {
                scope: "original-session".into(),
                route: route(),
                collection: Some(Collection {
                    folder_id: uuid::Uuid::from_u128(7),
                    friend_access: false,
                }),
                recipient_fingerprint: None,
                completed_registration: None,
                available: false,
            },
            expires_at_unix_ms: 1000,
        }
    }
    #[test]
    fn viewer_waits_for_durable_winner_and_does_not_block_pairing() {
        let mut book = Book::default();
        let value = viewer(&mut book);
        let parent = value.parent.clone();
        let child = value.operation.clone();
        book.stage_viewer(value).unwrap();
        assert!(book.activate_viewer(&parent, &[peer()], 1).is_err());
        book.bind(&parent, [2; 32], peer()).unwrap();
        assert!(book.ready(&parent, [2; 32], peer()).unwrap());
        assert!(book.activate_viewer(&parent, &[], 1).is_err());
        let mut decoded: Book =
            serde_json::from_str(&serde_json::to_string(&book).unwrap()).unwrap();
        decoded.validate().unwrap();
        decoded.activate_viewer(&parent, &[peer()], 1).unwrap();
        assert!(decoded.ready(&parent, [2; 32], peer()).unwrap());
        assert!(!decoded.ready(&child, [2; 32], peer()).unwrap());
        let c = decoded
            .intents
            .iter()
            .find(|i| i.operation == child)
            .unwrap()
            .consent
            .as_ref()
            .unwrap();
        assert_eq!(c.scope, "original-session");
        assert_eq!(c.collection.unwrap().folder_id, uuid::Uuid::from_u128(7));
        assert!(!c.collection.unwrap().friend_access);
        assert!(decoded.viewers.is_empty());
        assert!(decoded.activate_viewer(&parent, &[peer()], 1).is_err());
    }
    #[test]
    fn viewer_rejects_expiry_cancellation_escalation_and_scope_replacement() {
        let mut book = Book::default();
        let mut v = viewer(&mut book);
        v.consent.collection.as_mut().unwrap().friend_access = true;
        assert!(book.stage_viewer(v).is_err());
        assert!(book.viewers.is_empty());
        let v = viewer(&mut book);
        let parent = v.parent.clone();
        book.stage_viewer(v).unwrap();
        book.bind(&parent, [2; 32], peer()).unwrap();
        assert!(book.activate_viewer(&parent, &[peer()], 1000).is_err());
        book.cancel_pending_scope("original-session");
        assert!(book.activate_viewer(&parent, &[peer()], 1).is_err());
        assert!(book.viewers.is_empty());
        let mut fresh = Book::default();
        let v = viewer(&mut fresh);
        let parent = v.parent.clone();
        fresh.stage_viewer(v).unwrap();
        fresh.capture(operation([4; 16]), [2; 32], None).unwrap();
        assert!(fresh.viewers.is_empty());
        assert!(fresh.activate_viewer(&parent, &[peer()], 1).is_err());
    }
    #[test]
    fn viewer_binds_only_the_parent_winner_and_revokes_with_that_peer() {
        let mut book = Book::default();
        let v = viewer(&mut book);
        let parent = v.parent.clone();
        let child = v.operation.clone();
        book.stage_viewer(v).unwrap();
        book.bind(&parent, [2; 32], peer()).unwrap();
        let other = Peer {
            endpoint_id: [15; 32],
            certificate_sha256: [16; 32],
        };
        assert!(book.bind(&parent, [2; 32], other).is_err());
        assert!(book.activate_viewer(&parent, &[other], 1).is_err());
        book.activate_viewer(&parent, &[peer()], 1).unwrap();
        book.remove_peer(peer());
        assert!(book.route_cancelled(&child, [2; 32], &route().route_id));
    }
    #[test]
    fn library_handoff_legacy_browser_finishes_link_without_granting() {
        let mut book = Book::default();
        let op = operation([1; 16]);
        let installation = [2; 32];
        let second = LibraryRoute::new(
            route().server_address,
            "second-account".into(),
            "Second library".into(),
        )
        .unwrap();
        book.capture_many(
            op.clone(),
            installation,
            vec![("first".into(), route()), ("second".into(), second)],
        )
        .unwrap();
        assert_eq!(book.intents.len(), 2);
        book.bind(&op, installation, peer()).unwrap();
        assert!(!book.ready(&op, installation, peer()).unwrap());
        book.separate_browser_pairing().unwrap();
        book.validate().unwrap();
        assert!(book.ready(&op, installation, peer()).unwrap());
        assert_eq!(book.intents.len(), 1);
        assert!(
            book.offers(installation, &[peer()], Some("first"))
                .is_empty()
        );
        let mut other = peer();
        other.endpoint_id = [15; 32];
        assert!(book.bind(&op, installation, other).is_err());
        book.intents[0].cancelled = true;
        book.separate_browser_pairing().unwrap();
        assert!(!book.ready(&op, installation, peer()).unwrap());
    }
    #[test]
    fn library_handoff_preserves_original_scope_and_explicit_absence() {
        let mut book = Book::default();
        let op = operation([1; 16]);
        book.capture(op.clone(), [2; 32], None).unwrap();
        book.capture(op.clone(), [2; 32], Some(("later-account".into(), route())))
            .unwrap();
        assert!(book.bind(&op, [2; 32], peer()).unwrap());
        assert!(!book.bind(&op, [2; 32], peer()).unwrap());
        assert!(book.ready(&op, [2; 32], peer()).unwrap());
        assert!(
            book.offers([2; 32], &[peer()], Some("later-account"))
                .is_empty()
        );
        let op2 = operation([3; 16]);
        book.capture(op2.clone(), [2; 32], Some(("original".into(), route())))
            .unwrap();
        book.bind(&op2, [2; 32], peer()).unwrap();
        assert!(
            book.offers([2; 32], &[peer()], Some("replacement"))
                .is_empty()
        );
        assert_eq!(book.offers([2; 32], &[peer()], Some("original")).len(), 1);
        assert!(!book.ready(&op2, [2; 32], peer()).unwrap());
    }
    #[test]
    fn library_handoff_locks_recipient_and_does_not_regrant_after_completion() {
        let mut book = Book::default();
        let op = operation([3; 16]);
        let key = "15".repeat(32);
        book.capture(op.clone(), [2; 32], Some(("original".into(), route())))
            .unwrap();
        book.bind(&op, [2; 32], peer()).unwrap();
        assert_eq!(
            book.authorize_notice([2; 32], peer(), &route(), "original", &key)
                .unwrap(),
            Some(op.clone())
        );
        assert!(
            book.authorize_notice([2; 32], peer(), &route(), "original", &"16".repeat(32))
                .is_err()
        );
        let encoded = serde_json::to_vec(&book).unwrap();
        let mut restored: Book = serde_json::from_slice(&encoded).unwrap();
        restored
            .complete(
                &op,
                [2; 32],
                &key,
                Some(&"17".repeat(32)),
                &route().route_id,
            )
            .unwrap();
        assert!(restored.ready(&op, [2; 32], peer()).unwrap());
        assert!(
            restored
                .authorize_notice([2; 32], peer(), &route(), "original", &key)
                .unwrap()
                .is_none()
        );
        assert!(
            restored
                .offers([2; 32], &[peer()], Some("original"))
                .is_empty()
        );
    }
    #[test]
    fn library_handoff_verified_availability_and_peer_removal_are_terminal() {
        let mut book = Book::default();
        let op = operation([3; 16]);
        let key = "15".repeat(32);
        book.capture(op.clone(), [2; 32], Some(("original".into(), route())))
            .unwrap();
        book.bind(&op, [2; 32], peer()).unwrap();
        assert!(
            book.complete(&op, [2; 32], &key, None, &route().route_id)
                .is_err()
        );
        book.authorize_notice([2; 32], peer(), &route(), "original", &key)
            .unwrap();
        book.complete(&op, [2; 32], &key, None, &route().route_id)
            .unwrap();
        assert!(book.ready(&op, [2; 32], peer()).unwrap());
        book.remove_peer(peer());
        assert!(!book.ready(&op, [2; 32], peer()).unwrap());
        assert!(!book.pending());
    }
    #[test]
    fn library_handoff_waits_for_every_original_library_and_never_adds_later_sources() {
        let mut book = Book::default();
        let operation = operation([41; 16]);
        let installation = [42; 32];
        let first = route();
        let second = LibraryRoute::new(
            first.server_address.clone(),
            "another-account".into(),
            "Second library".into(),
        )
        .unwrap();
        book.capture_many(
            operation.clone(),
            installation,
            vec![
                ("first".into(), first.clone()),
                ("second".into(), second.clone()),
            ],
        )
        .unwrap();
        book.bind(&operation, installation, peer()).unwrap();
        let key = "43".repeat(32);
        book.authorize_notice(installation, peer(), &first, "first", &key)
            .unwrap();
        book.complete(
            &operation,
            installation,
            &key,
            Some(&"44".repeat(32)),
            &first.route_id,
        )
        .unwrap();
        assert!(!book.ready(&operation, installation, peer()).unwrap());
        let stored = serde_json::to_vec(&book).unwrap();
        let mut restored: Book = serde_json::from_slice(&stored).unwrap();
        restored
            .capture_many(
                operation.clone(),
                installation,
                vec![("later".into(), first.clone())],
            )
            .unwrap();
        assert!(
            restored
                .offers(installation, &[peer()], Some("later"))
                .is_empty()
        );
        restored
            .authorize_notice(installation, peer(), &second, "second", &key)
            .unwrap();
        restored
            .complete(&operation, installation, &key, None, &second.route_id)
            .unwrap();
        assert!(restored.ready(&operation, installation, peer()).unwrap());
    }
}

/// A transport success is not an authorization receipt for this exact recipient.
pub(crate) fn validate_receipt(
    value: &serde_json::Value,
    state: &str,
    registration: &str,
    recipient: &str,
) -> Result<()> {
    if value["state"].as_str() != Some(state)
        || value["registrationId"].as_str() != Some(registration)
        || value["recipientFingerprint"].as_str() != Some(recipient)
    {
        return Err("The library authorization receipt did not match this device.".into());
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn library_handoff_receipt_rejects_transport_success_for_another_registration_or_key() {
    let reply =
        serde_json::json!({"state":"approved","registrationId":"one","recipientFingerprint":"key"});
    assert!(validate_receipt(&reply, "approved", "one", "key").is_ok());
    assert!(validate_receipt(&reply, "removed", "one", "key").is_err());
    assert!(validate_receipt(&reply, "approved", "two", "key").is_err());
    assert!(validate_receipt(&reply, "approved", "one", "different").is_err());
}
