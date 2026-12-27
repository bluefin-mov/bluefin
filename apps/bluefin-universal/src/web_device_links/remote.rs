//! Routing is confined to this journal's lifetime. Only the Connect transport's
//! mutual personal passkey check can turn a route into a screen channel.
use super::{DeviceIdentity, Owner, ensure_current, relays};
use crate::{
    device_link_journal::{PeerRoute, hex},
    linked_screen::{Grant, Role, Selection},
};
use mesh_connect::{
    browser::watch::{LinkedScreen, ScreenRole},
    device_link::Peer,
};
use std::{
    cell::RefCell,
    sync::{Arc, Weak},
};
use tokio::sync::watch;

// Connect temporarily takes the journal out of its slot while awaiting a
// receipt. A weak view of the last committed pins stays usable across those
// waits. Only the journal owns the directory and its authority to start.
thread_local! {
    static SAVED: RefCell<Weak<Directory>> = const { RefCell::new(Weak::new()) };
}

pub(super) struct Directory {
    identity: DeviceIdentity,
    peers: Vec<Peer>,
    routes: Vec<PeerRoute>,
    epoch: watch::Receiver<()>,
}

/// Cloneable presentation data. Never contains a local key, address or grant.
#[derive(Clone)]
pub struct RemoteTarget {
    peer: Peer,
    can_dial: bool,
    directory: Weak<Directory>,
}
impl RemoteTarget {
    /// Read only the current Connect pins. Do not wait for library queries,
    /// which can finish while the journal is busy reconciling a receipt.
    pub fn saved() -> Vec<Self> {
        targets()
    }

    pub fn can_share(&self) -> bool {
        self.can_dial
    }

    pub fn label(&self) -> String {
        format!("Bluefin {}", &hex(&self.peer.endpoint_id)[..8])
    }

    pub fn select(self, role: Role) -> Option<ScreenRoute> {
        let selection = Selection::new(self.peer.endpoint_id, self.peer.certificate_sha256, role)?;
        let owner = self.directory.upgrade()?;
        if ensure_current().is_err() || owner.epoch.has_changed().is_err() {
            return None;
        }
        let current = owner.peers.iter().find(|p| **p == self.peer)?;
        // The listener only needs the saved pin. The outbound side must
        // have an actual previously authenticated route for that pin.
        let route = match role {
            Role::View => PeerRoute {
                peer: *current,
                relay_urls: Vec::new(),
                direct_addresses: Vec::new(),
            },
            Role::Share => owner
                .routes
                .iter()
                .find(|r| r.peer == *current && dialable(r))?
                .clone(),
        };
        let grant = selection.admit(current.endpoint_id, current.certificate_sha256, true)?;
        Some(ScreenRoute {
            route,
            identity: owner.identity.clone(),
            epoch: owner.epoch.clone(),
            grant,
        })
    }
}

impl Owner {
    fn enabled_for_remote(&self) -> bool {
        ensure_current().is_ok()
            && self.remember
            && !self.profile.mesh_paused
            && !self.protocols_suspended
    }
    pub(super) fn publish_remote(&mut self) {
        if !self.enabled_for_remote()
            || self.profile.peers.is_empty()
            || self.remote_directory.is_some()
        {
            return;
        }
        let Ok(identity) = DeviceIdentity::from_seed(self.profile.seed) else {
            return;
        };
        let directory = Arc::new(Directory {
            identity,
            peers: self.profile.peers.clone(),
            routes: self.profile.peer_routes.clone(),
            epoch: self.remote_epoch.subscribe(),
        });
        SAVED.with(|slot| *slot.borrow_mut() = Arc::downgrade(&directory));
        self.remote_directory = Some(directory);
    }

    pub(super) fn revoke_remote(&mut self) {
        self.remote_directory = None;
        // Dropping the sole sender invalidates pending UI actions as well as
        // the active connection, even if the same peer is immediately readded.
        self.remote_epoch = watch::channel(()).0;
    }
}

fn dialable(route: &PeerRoute) -> bool {
    !route.relay_urls.is_empty() || !route.direct_addresses.is_empty()
}

pub(crate) fn targets() -> Vec<RemoteTarget> {
    SAVED.with(|slot| {
        let directory = slot.borrow();
        let Some(saved) = directory
            .upgrade()
            .filter(|d| ensure_current().is_ok() && d.epoch.has_changed().is_ok())
        else {
            return Vec::new();
        };
        saved
            .peers
            .iter()
            .map(|&peer| RemoteTarget {
                peer,
                can_dial: saved.routes.iter().any(|r| r.peer == peer && dialable(r)),
                directory: directory.clone(),
            })
            .collect()
    })
}

/// Non-cloneable and never exported to JavaScript.
pub struct ScreenRoute {
    route: PeerRoute,
    identity: DeviceIdentity,
    epoch: watch::Receiver<()>,
    grant: Grant,
}
impl ScreenRoute {
    pub fn current(&self) -> bool {
        self.grant.current(
            self.route.peer.endpoint_id,
            self.route.peer.certificate_sha256,
            ensure_current().is_ok() && self.epoch.has_changed().is_ok(),
        )
    }
    pub async fn revoked(&self) {
        let _ = self.epoch.clone().changed().await;
    }
    pub async fn open(&self) -> Option<LinkedScreen> {
        let relays = relays().await.ok()?;
        if !self.current() {
            return None;
        }
        let role = match self.grant.role() {
            Role::View => ScreenRole::View,
            Role::Share => ScreenRole::Share,
        };
        LinkedScreen::open(&self.identity, relays, self.route.clone(), role)
            .await
            .ok()
    }
}
impl Drop for ScreenRoute {
    fn drop(&mut self) {
        self.grant.revoke();
    }
}
