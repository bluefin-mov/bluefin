//! Reciprocal introductions between confirmed devices, with live presence proofs.
//! Only public key pins cross this channel. No service addresses, account keys,
//! registrations or grants. A verified neighbor never enters State::peers.
use super::*;
#[cfg(target_arch = "wasm32")]
use n0_future::time::Instant;
#[cfg(not(target_arch = "wasm32"))]
use tokio::time::Instant;

const LEASE: Duration = Duration::from_secs(90);
const RETRY: Duration = Duration::from_secs(8);
const LIMIT: usize = 16;
const HELLO: &str = "bluefin/neighbors/1";
const PROBE: &str = "bluefin/presence/1";

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Introduction {
    protocol: String,
    contacts: Vec<Peer>,
}
struct Contact {
    peer: Peer,
    seen: Instant,
    via: Vec<Peer>,
    // Preserve the original roster even if this host already has an offer for a recipient.
    complete: Option<Vec<Peer>>,
}
#[derive(Default)]
pub(super) struct Neighbors {
    confirmed: Vec<Peer>,
    contacts: Vec<Contact>,
    verified: Vec<(Peer, Instant)>,
    attempts: Vec<(Peer, Instant)>,
    last_probe: Option<[u8; 32]>,
}
impl Neighbors {
    pub(super) fn member(&self, peer: Peer) -> bool {
        self.confirmed.contains(&peer)
            || (self.referred(peer)
                && self
                    .verified
                    .iter()
                    .any(|(p, t)| *p == peer && t.elapsed() < LEASE))
    }
    pub(super) fn members(&self) -> Vec<Peer> {
        let mut result = Vec::new();
        for p in self
            .contacts
            .iter()
            .filter(|c| c.seen.elapsed() < LEASE)
            .map(|c| c.peer)
            .chain(self.verified.iter().map(|v| v.0))
            .chain(self.confirmed.iter().copied())
        {
            if self.member(p) && !result.contains(&p) {
                result.push(p);
            }
        }
        result
    }
    pub(super) fn retain(&mut self, peers: &[Peer]) {
        self.confirmed.retain(|p| peers.contains(p));
        self.contacts
            .retain(|c| self.confirmed.contains(&c.peer) && c.seen.elapsed() < LEASE);
        self.verified.retain(|(p, t)| {
            t.elapsed() < LEASE && self.contacts.iter().any(|c| c.via.contains(p))
        });
        self.attempts.retain(|(_, t)| t.elapsed() < RETRY);
    }
    fn referred(&self, peer: Peer) -> bool {
        self.contacts
            .iter()
            .any(|c| c.seen.elapsed() < LEASE && c.via.contains(&peer))
    }
    fn remember(&mut self, peer: Peer) {
        self.verified.retain(|(old, _)| *old != peer);
        if self.referred(peer) && self.verified.len() < LIMIT {
            self.verified.push((peer, Instant::now()));
        }
    }
    fn roster(&self, recipient: Peer) -> Introduction {
        Introduction {
            protocol: HELLO.into(),
            // Share saved pins on the first exchange. A phone may have only a
            // few seconds before suspension. Requiring the other endpoint to
            // have polled this host first made discovery depend on dial order.
            // Neither provisional pairings nor transitively learned contacts
            // are allowed to introduce another device.
            contacts: self
                .confirmed
                .iter()
                .copied()
                .filter(|p| *p != recipient)
                .take(LIMIT)
                .collect(),
        }
    }
}

impl State {
    fn introduce(&mut self, peer: Peer, message: Introduction) -> Result<()> {
        if message.protocol != HELLO
            || message.contacts.len() > LIMIT
            || !self.neighbors.confirmed.contains(&peer)
            || message.contacts.contains(&peer)
        {
            return Err(Error::Authentication);
        }
        self.validate_peers(&message.contacts)?;
        let complete = (message.contacts.len() < LIMIT).then(|| message.contacts.clone());
        let others = message
            .contacts
            .into_iter()
            .filter(|p| {
                !self
                    .peers
                    .iter()
                    .any(|direct| direct.endpoint_id == p.endpoint_id)
            })
            .collect();
        self.neighbors.contacts.retain(|c| c.peer != peer);
        self.neighbors.contacts.push(Contact {
            peer,
            seen: Instant::now(),
            via: others,
            complete,
        });
        self.neighbors.retain(&self.peers);
        Ok(())
    }
    pub(super) fn known_endpoint(&self, id: [u8; 32]) -> bool {
        self.peers.iter().any(|p| p.endpoint_id == id)
            || self
                .neighbors
                .contacts
                .iter()
                .any(|c| c.seen.elapsed() < LEASE && c.via.iter().any(|p| p.endpoint_id == id))
    }
    fn candidate(&mut self) -> Option<Peer> {
        let n = &mut self.neighbors;
        n.retain(&self.peers);
        if n.attempts.len() >= LIMIT || n.verified.len() >= LIMIT {
            return None;
        }
        // Either peer may have the only usable route. Do not pin dialing
        // to one side or let a sleeping first contact monopolize attempts
        // when a discovery pass lasts longer than the retry interval.
        let mut eligible = n
            .contacts
            .iter()
            .flat_map(|c| &c.via)
            .copied()
            .filter(|p| {
                !self
                    .peers
                    .iter()
                    .any(|direct| direct.endpoint_id == p.endpoint_id)
                    && !n.attempts.iter().any(|(v, _)| v == p)
                    && !n
                        .verified
                        .iter()
                        .any(|(v, t)| v == p && t.elapsed() < LEASE / 2)
            })
            .collect::<Vec<_>>();
        eligible.sort_unstable_by_key(|p| p.endpoint_id);
        let candidate = *eligible
            .iter()
            .find(|p| n.last_probe.is_none_or(|last| p.endpoint_id > last))
            .or_else(|| eligible.first())?;
        n.last_probe = Some(candidate.endpoint_id);
        n.attempts.push((candidate, Instant::now()));
        Some(candidate)
    }
}

/// Scoped to the lifetime of a host and its confirmed links. Callers must
/// release their host map lock before doing any transport work.
#[derive(Clone)]
pub struct Neighborhood(pub(super) std::sync::Weak<Mutex<State>>);

impl LibraryLinkHost {
    pub fn neighborhood(&self) -> Neighborhood {
        Neighborhood(Arc::downgrade(&self.state))
    }
    pub fn confirmed_devices(&self, peers: &[Peer]) -> Result<()> {
        let mut state = self.state.lock().map_err(|_| Error::Closed)?;
        state.validate_peers(peers)?;
        if peers.iter().any(|p| !state.peers.contains(p)) {
            return Err(Error::Authentication);
        }
        state.neighbors.confirmed = peers.to_vec();
        state.neighbors.retain(peers);
        state.prune_hints();
        drop(state);
        self.schedule_neighbor();
        Ok(())
    }
    /// Count confirmed links that actually completed the roster protocol recently.
    /// Saved links alone do not imply present reachability.
    pub fn recent_direct_contacts(&self) -> usize {
        self.state.lock().map_or(0, |s| {
            s.neighbors
                .contacts
                .iter()
                .filter(|c| s.neighbors.confirmed.contains(&c.peer) && c.seen.elapsed() < LEASE)
                .count()
        })
    }

    /// Short-lived, mutually authenticated contacts and the directly
    /// paired peer that introduced each one. Discovery alone grants nothing.
    pub fn verified_neighbors(&self) -> Vec<(Peer, Peer)> {
        let Ok(mut state) = self.state.lock() else {
            return vec![];
        };
        let State {
            neighbors, peers, ..
        } = &mut *state;
        neighbors.retain(peers);
        neighbors
            .verified
            .iter()
            .filter_map(|(peer, _)| {
                let via = neighbors.contacts.iter().find(|c| c.via.contains(peer))?;
                Some((*peer, via.peer))
            })
            .collect()
    }

    pub fn introduction_withdrawn(&self, via: Peer, recipient: Peer) -> bool {
        // Silence, a suspended phone and a truncated roster are not withdrawals.
        self.state.lock().is_ok_and(|s| s.neighbors.contacts.iter().any(|c|
            c.peer == via && c.seen.elapsed() < LEASE
                && c.complete.as_ref().is_some_and(|peers| !peers.contains(&recipient))))
    }
    pub fn reachable_neighbors(&self) -> usize {
        self.state
            .lock()
            .map(|mut s| {
                let State {
                    neighbors, peers, ..
                } = &mut *s;
                neighbors.retain(peers);
                neighbors.verified.len()
            })
            .unwrap_or_default()
    }
    pub(super) fn schedule_neighbor(&self) {
        if self.address.relay_urls.is_empty() {
            return;
        }
        let Ok(mut worker) = self.probe_worker.lock() else {
            return;
        };
        if worker.as_ref().is_some_and(|task| !task.is_finished()) {
            return;
        }
        let Some(peer) = self.state.lock().ok().and_then(|mut s| s.candidate()) else {
            return;
        };
        let endpoint = self.endpoint.clone();
        let state = self.state.clone();
        // A contact cannot supply a URL, a LAN address, or an alternate ALPN.
        let address = ServerAddress {
            endpoint_id: peer.endpoint_id,
            server_certificate_sha256: peer.certificate_sha256,
            service: SERVICE.into(),
            direct_addresses: vec![],
            relay_urls: self.address.relay_urls.clone(),
        };
        *worker = Some(spawn(async move {
            let _ = timeout(
                Duration::from_secs(5),
                probe(&endpoint, &state, peer, &address),
            )
            .await;
        }));
    }
}
async fn probe(
    endpoint: &PqcEndpoint,
    state: &Mutex<State>,
    peer: Peer,
    address: &ServerAddress,
) -> Result<()> {
    if address.endpoint_id != peer.endpoint_id
        || address.server_certificate_sha256 != peer.certificate_sha256
    {
        return Err(Error::Authentication);
    }
    let mut connection = endpoint.connect_server(address).await?;
    connection.send(&PROBE).await?;
    if connection.receive::<String>().await? != PROBE {
        return Err(Error::Authentication);
    }
    state
        .lock()
        .map_err(|_| Error::Closed)?
        .neighbors
        .remember(peer);
    connection.send(&true).await?;
    connection.close().await;
    Ok(())
}

impl Neighborhood {
    pub(super) fn enabled(&self, peer: Peer) -> bool {
        self.0.upgrade().is_some_and(|s| {
            s.lock()
                .is_ok_and(|s| s.neighbors.confirmed.contains(&peer))
        })
    }
    pub(super) async fn exchange(&self, connection: &mut PqcConnection, peer: Peer) -> Result<()> {
        // The optional extension starts after the final v1 reply. Older hosts
        // close after the receipt. Their valid library reply is still used.
        connection.send(&HELLO).await?;
        let remote = connection.receive::<Introduction>().await?;
        let reply = {
            let state = self.0.upgrade().ok_or(Error::Closed)?;
            let mut state = state.lock().map_err(|_| Error::Closed)?;
            state.introduce(peer, remote)?;
            state.neighbors.roster(peer)
        };
        connection.send(&reply).await?;
        let _ = connection.receive::<bool>().await?;
        Ok(())
    }
}
pub(super) async fn receipt(
    connection: &mut PqcConnection,
    state: &Mutex<State>,
    peer: Peer,
) -> Result<()> {
    let reply = connection.receive::<serde_json::Value>().await?;
    if reply.as_str() != Some(HELLO) {
        return Ok(());
    }
    let roster = {
        let state = state.lock().map_err(|_| Error::Closed)?;
        if !state.neighbors.confirmed.contains(&peer) {
            return Ok(());
        }
        state.neighbors.roster(peer)
    };
    connection.send(&roster).await?;
    let remote = connection.receive::<Introduction>().await?;
    state
        .lock()
        .map_err(|_| Error::Closed)?
        .introduce(peer, remote)?;
    connection.send(&true).await
}
pub(super) async fn presence(
    connection: &mut PqcConnection,
    state: &Mutex<State>,
    peer: Peer,
    frame: &[u8],
) -> Result<()> {
    if crate::protocol::decode::<String>(frame)? != PROBE {
        return Err(Error::Authentication);
    }
    {
        let mut state = state.lock().map_err(|_| Error::Closed)?;
        if !state.neighbors.referred(peer) {
            return Err(Error::Authentication);
        }
        state.neighbors.remember(peer);
    }
    connection.send(&PROBE).await?;
    let _ = timeout(Duration::from_secs(1), connection.receive::<bool>()).await;
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    async fn host(key: &DeviceIdentity) -> LibraryLinkHost {
        LibraryLinkHost::start_scoped(key, "127.0.0.1:0".parse().unwrap(), vec![], vec![], vec![])
            .await
            .unwrap()
    }
    fn pin(host: &LibraryLinkHost) -> Peer {
        Peer {
            endpoint_id: host.address.endpoint_id,
            certificate_sha256: host.address.server_certificate_sha256,
        }
    }
    fn trust(host: &LibraryLinkHost, contacts: Vec<Peer>) {
        host.configure_scoped(contacts.clone(), vec![]).unwrap();
        host.confirmed_devices(&contacts).unwrap();
    }
    async fn visit(source: &LibraryLinkHost, key: &DeviceIdentity, destination: &LibraryLinkHost) {
        let user = DeviceIdentity::generate().unwrap();
        let reply = exchange_in_network(
            key,
            &user,
            RelayPolicy::direct_only(),
            pin(destination),
            destination.address.clone(),
            vec![],
            vec![],
            Some(source.neighborhood()),
        )
        .await
        .unwrap();
        assert!(reply.routes.is_empty());
    }

    #[tokio::test]
    async fn mutual_introduction_authenticates_directly_but_cannot_grant_a_library() {
        let ka = DeviceIdentity::generate().unwrap();
        let kb = DeviceIdentity::generate().unwrap();
        let kc = DeviceIdentity::generate().unwrap();
        let (a, b, c) = (host(&ka).await, host(&kb).await, host(&kc).await);
        trust(&a, vec![pin(&b)]);
        trust(&b, vec![pin(&a), pin(&c)]);
        trust(&c, vec![pin(&b)]);
        assert_eq!(a.recent_direct_contacts(), 0);
        visit(&a, &ka, &b).await;
        assert_eq!(a.recent_direct_contacts(), 1);
        assert!(a.state.lock().unwrap().neighbors.referred(pin(&c)));
        assert_eq!(a.reachable_neighbors(), 0);
        assert_eq!(b.recent_direct_contacts(), 1);
        assert!(
            probe(&a.endpoint, &a.state, pin(&c), c.address())
                .await
                .is_err()
        );
        visit(&c, &kc, &b).await;
        assert!(c.state.lock().unwrap().neighbors.referred(pin(&a)));
        // No third exchange with the intermediary is needed.
        assert!(b.state.lock().unwrap().neighbors.roster(pin(&a)).contacts == vec![pin(&c)]);
        let mut forged = pin(&c);
        forged.certificate_sha256[0] ^= 1;
        assert!(
            probe(&a.endpoint, &a.state, forged, c.address())
                .await
                .is_err()
        );
        timeout(
            Duration::from_secs(6),
            probe(&a.endpoint, &a.state, pin(&c), c.address()),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!((a.reachable_neighbors(), c.reachable_neighbors()), (1, 1));
        assert!(!c.state.lock().unwrap().peers.contains(&pin(&a)));
        let user = DeviceIdentity::generate().unwrap();
        assert!(
            exchange(
                &ka,
                &user,
                RelayPolicy::direct_only(),
                pin(&c),
                c.address.clone(),
                vec![]
            )
            .await
            .is_err()
        );
        assert!(c.notices().unwrap().is_empty());
        assert!(!a.introduction_withdrawn(pin(&b), pin(&c)));
        trust(&b, vec![pin(&a)]);
        visit(&a, &ka, &b).await;
        assert!(a.introduction_withdrawn(pin(&b), pin(&c)));
        assert!(
            b.state
                .lock()
                .unwrap()
                .neighbors
                .roster(pin(&a))
                .contacts
                .is_empty()
        );
        assert!(
            a.state
                .lock()
                .unwrap()
                .neighbors
                .roster(pin(&b))
                .contacts
                .is_empty()
        );
        trust(&a, vec![]);
        assert_eq!(a.recent_direct_contacts(), 0);
        assert_eq!(a.reachable_neighbors(), 0);
        assert!(!a.state.lock().unwrap().known_endpoint(pin(&c).endpoint_id));
        a.retire().await;
        b.retire().await;
        c.retire().await;
    }

    #[tokio::test]
    async fn slow_discovery_rotates_past_a_sleeping_contact_in_both_directions() {
        let local = host(&DeviceIdentity::generate().unwrap()).await;
        let linked = host(&DeviceIdentity::generate().unwrap()).await;
        let first = Peer {
            endpoint_id: [1; 32],
            certificate_sha256: [2; 32],
        };
        let second = Peer {
            endpoint_id: [255; 32],
            certificate_sha256: [3; 32],
        };
        trust(&local, vec![pin(&linked)]);
        {
            let mut state = local.state.lock().unwrap();
            state
                .introduce(
                    pin(&linked),
                    Introduction {
                        protocol: HELLO.into(),
                        contacts: vec![first, second],
                    },
                )
                .unwrap();
            assert_eq!(state.candidate(), Some(first));
            state.neighbors.attempts.clear();
            assert_eq!(state.candidate(), Some(second));
            assert!(state.neighbors.verified.is_empty());
        }
        local.retire().await;
        linked.retire().await;
    }

    #[tokio::test]
    async fn provisional_profile_and_legacy_receipts_do_not_disclose_contacts() {
        let ka = DeviceIdentity::generate().unwrap();
        let kb = DeviceIdentity::generate().unwrap();
        let a = host(&ka).await;
        let b = host(&kb).await;
        trust(&a, vec![pin(&b)]);
        b.configure_scoped(vec![pin(&a)], vec![]).unwrap();
        visit(&a, &ka, &b).await;
        assert!(a.state.lock().unwrap().neighbors.contacts.is_empty());
        assert!(b.state.lock().unwrap().neighbors.contacts.is_empty());
        assert!(b.confirmed_devices(&[pin(&b)]).is_err());
        b.confirmed_devices(&[pin(&a)]).unwrap();
        exchange(
            &ka,
            &ka,
            RelayPolicy::direct_only(),
            pin(&b),
            b.address.clone(),
            vec![],
        )
        .await
        .unwrap();
        assert!(b.state.lock().unwrap().neighbors.contacts.is_empty());
        a.retire().await;
        b.retire().await;
    }
}
