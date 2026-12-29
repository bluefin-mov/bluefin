//! Routing is confined to this journal's lifetime. Only the Connect transport's
//! mutual personal passkey check can turn a route into a screen channel.
use super::{DeviceIdentity, Owner, ensure_current, relays};
use crate::{
    device_link_journal::{PeerRoute, hex},
    linked_screen::{Grant, Role, Selection},
};
use mesh_connect::{
    browser::watch::{LinkedScreen, ScreenInbox, ScreenRole, ScreenIntent, ProtectedScreen},
    device_link::Peer,
};
use std::{
    time::Duration,
    sync::{Arc, Weak},
};
use tokio::sync::watch;

// Connect temporarily takes the journal out of its slot while awaiting a
// receipt. A weak view of the last committed pins stays usable across those
// waits. Only the journal owns the directory and its authority to start.
thread_local! {
    static SAVED: watch::Sender<Weak<Directory>> = watch::channel(Weak::new()).0;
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

    pub fn reachable(&self) -> bool {
        self.can_dial
    }

    /// A presentation-cache key, never accepted as a routing argument.
    pub fn display_key(&self) -> String {
        format!("{}{}", hex(&self.peer.endpoint_id), hex(&self.peer.certificate_sha256))
    }

    pub fn select(self, role: Role) -> Option<ScreenRoute> {
        let selection = Selection::new(self.peer.endpoint_id, self.peer.certificate_sha256, role)?;
        let owner = self.directory.upgrade()?;
        if ensure_current().is_err() || owner.epoch.has_changed().is_err() {
            return None;
        }
        let current = owner.peers.iter().find(|p| **p == self.peer)?;
        // A viewer dials the saved address. An incoming request is matched
        // to a local certificate pin and must still pass personal authentication.
        let route = match role {
            Role::Share => PeerRoute {
                peer: *current,
                relay_urls: Vec::new(),
                direct_addresses: Vec::new(),
            },
            Role::View => owner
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

/// A local display selection is scoped to the currently unlocked journal.
/// This snapshot cannot open a route or authorize remote input. Each arriving
/// connection must independently authenticate before borrowing the display.
pub struct HostWindow {
    directory: Weak<Directory>,
    epoch: watch::Receiver<()>,
}

impl HostWindow {
    pub fn snapshot() -> Option<Self> {
        let directory = SAVED.with(|slot| slot.borrow().clone());
        let epoch = directory.upgrade()?.epoch.clone();
        let window = Self { directory, epoch };
        window.current().then_some(window)
    }

    fn current(&self) -> bool {
        self.directory.strong_count() != 0 && self.epoch.has_changed().is_ok() && ensure_current().is_ok()
    }

    pub fn includes(&self, key: &str) -> bool {
        self.current() && self.directory.upgrade().is_some_and(|d| {
            d.peers.iter().any(|peer| {
                key.len() == 128 && key.starts_with(&hex(&peer.endpoint_id))
                    && key.ends_with(&hex(&peer.certificate_sha256))
            })
        })
    }

    pub async fn revoked(&self) {
        let _ = self.epoch.clone().changed().await;
    }
}

impl Owner {
    fn enabled_for_remote(&self) -> bool {
        // Persistence is not personal authorization. Keep restricted
        // installations out of both the incoming inbox and host snapshots.
        ensure_current().is_ok()
            && !super::restricted_browser()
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
        SAVED.with(|slot| slot.send_replace(Arc::downgrade(&directory)));
        self.remote_directory = Some(directory);
    }

    pub(super) fn revoke_remote(&mut self) {
        self.remote_directory = None;
        SAVED.with(|slot| slot.send_replace(Weak::new()));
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
                directory: Weak::clone(&directory),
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
        if self.grant.role() != Role::View { return None; }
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

/// Only constructed after the live Connect pins and the same personal
/// passkey have both been verified. Cannot be cloned or serialized.
pub struct IncomingScreen {
    pub display_key: String,
    pub preview: bool,
    pub route: ScreenRoute,
    pub link: LinkedScreen,
    pub channel: ProtectedScreen,
}

impl RemoteTarget {
    /// Watch the journal without polling the UI. One inbound service on the
    /// existing Connect endpoint replaces one listener per device or request.
    pub async fn listen<F, Fut>(
        available: impl Fn() -> bool,
        prove: F,
        platform: impl Fn() -> u8,
        identified: impl Fn(&str, u8),
        offer: impl Fn(IncomingScreen),
    ) where
        F: Fn(Vec<u8>) -> Fut,
        Fut: std::future::Future<Output = Option<[u8; 32]>>,
    {
        use futures_util::future::select;
        let mut saved = SAVED.with(watch::Sender::subscribe);
        while ensure_current().is_ok() {
            let directory = saved.borrow_and_update().upgrade();
            let Some(owner) = directory else {
                if saved.changed().await.is_err() { break; }
                continue;
            };
            let Ok(urls) = relays().await else { break };
            if owner.epoch.has_changed().is_err() { continue; }
            let Ok(inbox) = ScreenInbox::listen(&owner.identity, urls).await else {
                n0_future::time::sleep(Duration::from_secs(2)).await;
                continue;
            };
            {
                let serve = async {
                    while ensure_current().is_ok() && owner.epoch.has_changed().is_ok() {
                        let Ok((peer, link)) = inbox.next(&owner.peers).await else {
                            n0_future::time::sleep(Duration::from_millis(250)).await;
                            continue;
                        };
                        if !available() { continue; }
                        let target = Self { peer, can_dial: false, directory: Arc::downgrade(&owner) };
                        let display_key = target.display_key();
                        let Some(route) = target.select(Role::Share) else { continue };
                        let handshake = link.channel(&prove);
                        let Ok(Ok(channel)) = n0_future::time::timeout(Duration::from_secs(8), handshake).await else {
                            n0_future::time::sleep(Duration::from_millis(250)).await;
                            continue;
                        };
                        if !route.current() || !available() { continue; }
                        let Some((peer, request)) = channel.introduce(platform(), None).await else { continue };
                        if route.current() && available() {
                            identified(&display_key, peer);
                            // Discovery never opens a dialog or owns a media channel.
                            if let Some((intent, channel)) = request {
                                let preview = intent == ScreenIntent::Preview;
                                offer(IncomingScreen { display_key, preview, route, link, channel });
                            }
                        }
                    }
                };
                let retired = saved.changed();
                futures_util::pin_mut!(serve, retired);
                let _ = select(retired, serve).await;
            }
            inbox.close().await;
        }
    }
}
