//! Confirmed-peer transport for durable NAS library enrollment.
use super::{DeviceIdentity, PqcConnection, PqcEndpoint, RelayPolicy};
use crate::{
    Error, Result, ServerAddress,
    device_link::Peer,
    library_link::{
        Exchange, ExchangeResult, LibraryAvailabilityNotice, LibraryRoute, MAX_NOTICES, MAX_PEERS,
        MAX_ROUTES, PeerLibraryRoutes, Registration, RegistrationNotice, SERVICE,
    },
};
#[cfg(target_arch = "wasm32")]
use n0_future::{
    task::{JoinHandle, JoinSet, spawn},
    time::timeout,
};
#[cfg(not(target_arch = "wasm32"))]
use std::net::SocketAddr;
use std::{
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};
#[cfg(not(target_arch = "wasm32"))]
use tokio::{
    task::{JoinHandle, JoinSet, spawn},
    time::timeout,
};

#[path = "library_neighbors.rs"]
mod neighbors;
pub use neighbors::Neighborhood;
#[path = "library_forward.rs"]
pub(super) mod forward;
pub use forward::LibraryNetwork;

struct State {
    neighbors: neighbors::Neighbors,
    transit: Vec<LibraryRoute>,
    forwarding: forward::Routing,
    own: Peer,
    peers: Vec<Peer>,
    routes: Vec<LibraryRoute>,
    offers: Option<Vec<PeerLibraryRoutes>>,
    notices: Vec<RegistrationNotice>,
    acknowledged: Vec<(Peer, String)>,
    available: Vec<LibraryAvailabilityNotice>,
    available_acknowledged: Vec<LibraryAvailabilityNotice>,
}
impl State {
    fn validate_peers(&self, peers: &[Peer]) -> Result<()> {
        if peers.len() > MAX_PEERS {
            return Err(Error::TooLarge);
        }
        let mut endpoints = std::collections::BTreeSet::new();
        for peer in peers {
            if peer.endpoint_id == [0; 32]
                || peer.certificate_sha256 == [0; 32]
                || peer.endpoint_id == self.own.endpoint_id
                || !endpoints.insert(peer.endpoint_id)
            {
                return Err(Error::InvalidFields);
            }
        }
        Ok(())
    }
    fn validate_routes(routes: &[LibraryRoute]) -> Result<()> {
        if routes.len() > MAX_ROUTES {
            return Err(Error::TooLarge);
        }
        let mut ids = std::collections::BTreeSet::new();
        for route in routes {
            route.validate()?;
            if !ids.insert(&route.route_id) {
                return Err(Error::InvalidFields);
            }
        }
        Ok(())
    }
    fn routes_for(&self, peer: Peer) -> &[LibraryRoute] {
        match &self.offers {
            None => &self.routes,
            Some(offers) => offers
                .iter()
                .find(|offer| offer.peer == peer)
                .map(|offer| offer.routes.as_slice())
                .unwrap_or(&[]),
        }
    }
    fn prune(&mut self) {
        self.neighbors.retain(&self.peers);
        self.prune_hints();
        self.notices = std::mem::take(&mut self.notices)
            .into_iter()
            .filter(|notice| {
                self.peers.contains(&notice.peer)
                    && self
                        .routes_for(notice.peer)
                        .iter()
                        .any(|route| route.route_id == notice.route.route_id)
            })
            .collect();
        self.available = std::mem::take(&mut self.available)
            .into_iter()
            .filter(|notice| {
                self.peers.contains(&notice.peer)
                    && self
                        .routes_for(notice.peer)
                        .iter()
                        .any(|route| route.route_id == notice.route.route_id)
            })
            .collect();
        self.available_acknowledged = std::mem::take(&mut self.available_acknowledged)
            .into_iter()
            .filter(|notice| {
                self.peers.contains(&notice.peer)
                    && self
                        .routes_for(notice.peer)
                        .iter()
                        .any(|route| route.route_id == notice.route.route_id)
            })
            .collect();
        self.acknowledged
            .retain(|(peer, _)| self.peers.contains(peer));
    }
    fn configure(&mut self, peers: Vec<Peer>, routes: Vec<LibraryRoute>) -> Result<()> {
        self.validate_peers(&peers)?;
        Self::validate_routes(&routes)?;
        self.peers = peers;
        self.routes = routes;
        self.offers = None;
        self.prune();
        Ok(())
    }
    fn configure_scoped(&mut self, peers: Vec<Peer>, offers: Vec<PeerLibraryRoutes>) -> Result<()> {
        self.validate_peers(&peers)?;
        if offers.len() > MAX_PEERS {
            return Err(Error::TooLarge);
        }
        let mut endpoints = std::collections::BTreeSet::new();
        for offer in &offers {
            if !peers.contains(&offer.peer) || !endpoints.insert(offer.peer.endpoint_id) {
                return Err(Error::Authentication);
            }
            Self::validate_routes(&offer.routes)?;
        }
        self.peers = peers;
        self.routes.clear();
        self.offers = Some(offers);
        self.prune();
        Ok(())
    }
    fn accept(&mut self, peer: Peer, request: &Exchange) -> Result<ExchangeResult> {
        if !self.peers.contains(&peer) || request.sender != peer || request.recipient != self.own {
            return Err(Error::Authentication);
        }
        request.validate()?;
        super::verify_signature(
            &request.enrollment_public_key,
            &request.proof()?,
            &request.signature,
        )?;
        let fingerprint = request.fingerprint();
        let routes = self.routes_for(peer).to_vec();
        let mut acknowledged = Vec::new();
        // Validate all input before mutating the bounded inbox.
        let mut notices = Vec::new();
        for registration in &request.registrations {
            let route = routes
                .iter()
                .find(|route| route.route_id == registration.route_id)
                .ok_or(Error::Authentication)?;
            if let Some(prior) = self
                .notices
                .iter()
                .find(|notice| notice.registration_id == registration.registration_id)
            {
                if prior.peer != peer
                    || prior.recipient_fingerprint != fingerprint
                    || prior.request_id != registration.request_id
                    || prior.route.route_id != route.route_id
                {
                    return Err(Error::Authentication);
                }
            } else if !self
                .acknowledged
                .iter()
                .any(|(saved, id)| *saved == peer && id == &registration.registration_id)
            {
                notices.push(RegistrationNotice {
                    peer,
                    route: route.clone(),
                    request_id: registration.request_id.clone(),
                    registration_id: registration.registration_id.clone(),
                    recipient_fingerprint: fingerprint.clone(),
                });
            }
            acknowledged.push(registration.registration_id.clone());
        }
        let mut available = Vec::new();
        for id in &request.available_routes {
            let route = routes
                .iter()
                .find(|route| &route.route_id == id)
                .ok_or(Error::Authentication)?;
            let notice = LibraryAvailabilityNotice {
                peer,
                route: route.clone(),
                recipient_fingerprint: fingerprint.clone(),
            };
            if !self
                .available
                .iter()
                .chain(self.available_acknowledged.iter())
                .any(|prior| availability_matches(prior, &notice))
            {
                available.push(notice);
            }
        }
        if self.available.len() + available.len() > MAX_NOTICES {
            return Err(Error::TooLarge);
        }
        // Renewal replaces only the same paired device's registration for this
        // exact route and enrollment key. Unrelated requests remain untouched.
        let retained: Vec<_> = self
            .notices
            .iter()
            .filter(|prior| {
                !notices.iter().any(|next| {
                    prior.peer == next.peer
                        && prior.route.route_id == next.route.route_id
                        && prior.recipient_fingerprint == next.recipient_fingerprint
                })
            })
            .cloned()
            .collect();
        if retained.len() + notices.len() > MAX_NOTICES {
            return Err(Error::TooLarge);
        }
        self.notices = retained;
        self.notices.extend(notices);
        self.available.extend(available);
        Ok(ExchangeResult {
            routes,
            acknowledged,
        })
    }
}

fn availability_matches(
    left: &LibraryAvailabilityNotice,
    right: &LibraryAvailabilityNotice,
) -> bool {
    left.peer == right.peer
        && left.route.route_id == right.route.route_id
        && left.recipient_fingerprint == right.recipient_fingerprint
}

/// Application-owned listener. Poll and persist notices independently of views.
/// Dropping the authorizer after NAS approval cannot affect receiver enrollment.
pub struct LibraryLinkHost {
    endpoint: PqcEndpoint,
    address: ServerAddress,
    state: Arc<Mutex<State>>,
    worker: JoinHandle<()>,
    probe_worker: Mutex<Option<JoinHandle<()>>>,
}
impl LibraryLinkHost {
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn start(
        identity: &DeviceIdentity,
        bind: SocketAddr,
        relays: Vec<String>,
        peers: Vec<Peer>,
        routes: Vec<LibraryRoute>,
    ) -> Result<Self> {
        let endpoint = PqcEndpoint::bind_server(identity, bind, relays, SERVICE).await?;
        Self::start_endpoint(endpoint, peers, routes).await
    }
    #[cfg(target_arch = "wasm32")]
    pub async fn start(
        identity: &DeviceIdentity,
        relays: Vec<String>,
        peers: Vec<Peer>,
        routes: Vec<LibraryRoute>,
    ) -> Result<Self> {
        let endpoint = PqcEndpoint::device_server(identity, relays, SERVICE).await?;
        Self::start_endpoint(endpoint, peers, routes).await
    }
    async fn start_endpoint(
        endpoint: PqcEndpoint,
        peers: Vec<Peer>,
        routes: Vec<LibraryRoute>,
    ) -> Result<Self> {
        let address = match endpoint.ready_peer_address().await {
            Ok(address) => address,
            Err(error) => {
                endpoint.close().await;
                return Err(error);
            }
        };
        let mut state = State {
            own: Peer {
                endpoint_id: address.endpoint_id,
                certificate_sha256: address.server_certificate_sha256,
            },
            peers: vec![],
            routes: vec![],
            offers: None,
            notices: vec![],
            acknowledged: vec![],
            available: vec![],
            available_acknowledged: vec![],
            neighbors: Default::default(),
            transit: Vec::new(),
            forwarding: Default::default(),
        };
        if let Err(error) = state.configure(peers, routes) {
            endpoint.close().await;
            return Err(error);
        }
        let state = Arc::new(Mutex::new(state));
        let worker = spawn(serve(endpoint.clone(), state.clone()));
        Ok(Self {
            endpoint,
            address,
            state,
            worker,
            probe_worker: Mutex::new(None),
        })
    }
    pub fn address(&self) -> &ServerAddress {
        &self.address
    }
    pub fn configure(&self, peers: Vec<Peer>, routes: Vec<LibraryRoute>) -> Result<()> {
        self.state
            .lock()
            .map_err(|_| Error::Closed)?
            .configure(peers, routes)
    }
    /// Replace route visibility atomically using peer-specific original consent.
    pub fn configure_scoped(&self, peers: Vec<Peer>, offers: Vec<PeerLibraryRoutes>) -> Result<()> {
        self.state
            .lock()
            .map_err(|_| Error::Closed)?
            .configure_scoped(peers, offers)
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn start_scoped(
        identity: &DeviceIdentity,
        bind: SocketAddr,
        relays: Vec<String>,
        peers: Vec<Peer>,
        offers: Vec<PeerLibraryRoutes>,
    ) -> Result<Self> {
        let host = Self::start(identity, bind, relays, vec![], vec![]).await?;
        if let Err(error) = host.configure_scoped(peers, offers) {
            host.retire().await;
            return Err(error);
        }
        Ok(host)
    }
    #[cfg(target_arch = "wasm32")]
    pub async fn start_scoped(
        identity: &DeviceIdentity,
        relays: Vec<String>,
        peers: Vec<Peer>,
        offers: Vec<PeerLibraryRoutes>,
    ) -> Result<Self> {
        let host = Self::start(identity, relays, vec![], vec![]).await?;
        if let Err(error) = host.configure_scoped(peers, offers) {
            host.retire().await;
            return Err(error);
        }
        Ok(host)
    }
    pub fn notices(&self) -> Result<Vec<RegistrationNotice>> {
        Ok(self
            .state
            .lock()
            .map_err(|_| Error::Closed)?
            .notices
            .clone())
    }
    /// Call only after durable application journal commit or successful approval.
    pub fn acknowledge(&self, ids: &[String]) -> Result<()> {
        if ids.len() > MAX_NOTICES || ids.iter().any(|id| !crate::library_link::valid_id(id)) {
            return Err(Error::InvalidFields);
        }
        let mut state = self.state.lock().map_err(|_| Error::Closed)?;
        let removed: Vec<_> = state
            .notices
            .iter()
            .filter(|notice| ids.contains(&notice.registration_id))
            .map(|notice| (notice.peer, notice.registration_id.clone()))
            .collect();
        state
            .notices
            .retain(|notice| !ids.contains(&notice.registration_id));
        state.acknowledged.extend(removed);
        if state.acknowledged.len() > MAX_NOTICES {
            let excess = state.acknowledged.len() - MAX_NOTICES;
            state.acknowledged.drain(..excess);
        }
        Ok(())
    }
    /// Pending authenticated reports of already verified library access.
    pub fn available(&self) -> Result<Vec<LibraryAvailabilityNotice>> {
        Ok(self
            .state
            .lock()
            .map_err(|_| Error::Closed)?
            .available
            .clone())
    }
    /// Acknowledge only after persisting completion for the original peer and account.
    pub fn acknowledge_available(&self, notices: &[LibraryAvailabilityNotice]) -> Result<()> {
        if notices.len() > MAX_NOTICES {
            return Err(Error::TooLarge);
        }
        for notice in notices {
            notice.route.validate()?;
            if !crate::library_link::valid_id(&notice.recipient_fingerprint) {
                return Err(Error::InvalidFields);
            }
        }
        let mut state = self.state.lock().map_err(|_| Error::Closed)?;
        let removed: Vec<_> = state
            .available
            .iter()
            .filter(|notice| notices.iter().any(|ack| availability_matches(notice, ack)))
            .cloned()
            .collect();
        state
            .available
            .retain(|notice| !notices.iter().any(|ack| availability_matches(notice, ack)));
        state.available_acknowledged.extend(removed);
        if state.available_acknowledged.len() > MAX_NOTICES {
            let excess = state.available_acknowledged.len() - MAX_NOTICES;
            state.available_acknowledged.drain(..excess);
        }
        Ok(())
    }
    pub async fn retire(mut self) {
        if let Ok(Some(task)) = self.probe_worker.get_mut().map(Option::take) {
            task.abort();
        }
        self.worker.abort();
        let _ = (&mut self.worker).await;
        self.endpoint.close().await;
    }
}
impl Drop for LibraryLinkHost {
    fn drop(&mut self) {
        if let Ok(Some(task)) = self.probe_worker.get_mut().map(Option::take) {
            task.abort();
        }
        self.worker.abort();
    }
}

/// Exchange routes and exact NAS registrations with one persisted paired peer.
/// The separate enrollment identity proves that pair and account keys are bound
/// by this explicit handoff, without assuming that the two keys are equal.
pub async fn exchange(
    pairing: &DeviceIdentity,
    enrollment: &DeviceIdentity,
    policy: RelayPolicy,
    peer: Peer,
    address: ServerAddress,
    registrations: Vec<Registration>,
) -> Result<ExchangeResult> {
    exchange_with_available(
        pairing,
        enrollment,
        policy,
        peer,
        address,
        registrations,
        vec![],
    )
    .await
}

/// Report access verified through the receiver's existing protected session.
/// This proof is bound to both peers and the receiver's independent enrollment key.
pub async fn exchange_with_available(
    pairing: &DeviceIdentity,
    enrollment: &DeviceIdentity,
    policy: RelayPolicy,
    peer: Peer,
    address: ServerAddress,
    registrations: Vec<Registration>,
    available_routes: Vec<String>,
) -> Result<ExchangeResult> {
    exchange_in_network(
        pairing,
        enrollment,
        policy,
        peer,
        address,
        registrations,
        available_routes,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn exchange_in_network(
    pairing: &DeviceIdentity,
    enrollment: &DeviceIdentity,
    policy: RelayPolicy,
    peer: Peer,
    mut address: ServerAddress,
    registrations: Vec<Registration>,
    available_routes: Vec<String>,
    network: Option<Neighborhood>,
) -> Result<ExchangeResult> {
    if address.endpoint_id != peer.endpoint_id
        || address.server_certificate_sha256 != peer.certificate_sha256
    {
        return Err(Error::Authentication);
    }
    address.service = SERVICE.to_owned();
    address.validate()?;
    let sender = Peer {
        endpoint_id: pairing.listener_endpoint_id()?,
        certificate_sha256: pairing.certificate_sha256(),
    };
    let mut request = Exchange::unsigned(sender, peer, enrollment.public_key(), registrations)?;
    request.available_routes = available_routes;
    request.signature = enrollment.sign(&request.proof()?)?;
    #[cfg(not(target_arch = "wasm32"))]
    let endpoint = PqcEndpoint::client_with_policy(pairing, policy).await?;
    #[cfg(target_arch = "wasm32")]
    let endpoint = PqcEndpoint::device_client_with_policy(pairing, policy).await?;
    // A sleeping browser must not monopolize the queue ahead of an active
    // handoff. Only bound background reads. Registration delivery, receipts
    // and legacy clients retain the full exchange window.
    let seconds = if network.is_some()
        && request.registrations.is_empty()
        && request.available_routes.is_empty()
    {
        8
    } else {
        35
    };
    let result = timeout(Duration::from_secs(seconds), async {
        let mut connection = endpoint.connect_server(&address).await?;
        let result = async {
            if !request.registrations.is_empty() {
                request.installation_proof =
                    pairing.sign_hybrid(&installation_message(&request, connection.binding())?)?;
            }
            connection.send(&request).await?;
            let response: ExchangeResult = connection.receive().await?;
            response.validate()?;
            if response.acknowledged.iter().any(|id| {
                !request
                    .registrations
                    .iter()
                    .any(|r| &r.registration_id == id)
            }) {
                return Err(Error::InvalidMessage);
            }
            if let Some(network) = network.filter(|n| n.enabled(peer)) {
                network.learn_route(
                    peer,
                    address.clone(),
                    super::direct_selected(&connection.outer),
                    enrollment.certificate_sha256(),
                    &response.routes,
                );
                let _ = timeout(
                    Duration::from_secs(1),
                    network.exchange(&mut connection, peer),
                )
                .await;
            } else {
                connection.send(&true).await?;
            }
            Ok(response)
        }
        .await;
        connection.close().await;
        result
    })
    .await
    .map_err(|_| Error::Timeout)
    .and_then(|value| value);
    endpoint.close().await;
    result
}

// The registration digest covers both pins, the exact registrations, route
// notices and the separate enrollment key. Bind the paired installation's
// approval to this TLS exporter so a retry must re-sign on its new channel.
fn installation_message(request: &Exchange, binding: [u8; 32]) -> Result<Vec<u8>> {
    Ok([
        b"bluefin/library-link/approve/v2\0".as_slice(),
        &binding,
        &request.proof()?,
    ]
    .concat())
}

fn check_installation(request: &Exchange, peer: Peer, key: &[u8], binding: [u8; 32]) -> Result<()> {
    if request.sender != peer {
        return Err(Error::Authentication);
    }
    if request.registrations.is_empty() && request.installation_proof.is_empty() {
        return Ok(());
    }
    super::identity::verify_hybrid(
        &peer.endpoint_id,
        key,
        &installation_message(request, binding)?,
        &request.installation_proof,
    )
}

async fn serve(endpoint: PqcEndpoint, state: Arc<Mutex<State>>) {
    let mut tasks = JoinSet::new();
    enum Event {
        Completed,
        Incoming(Box<Result<super::PendingConnection>>),
    }
    loop {
        let incoming = endpoint.incoming();
        let mut incoming = std::pin::pin!(incoming);
        let event = std::future::poll_fn(|cx| {
            if !tasks.is_empty() {
                let completed = tasks.join_next();
                let mut completed = std::pin::pin!(completed);
                if completed.as_mut().poll(cx).is_ready() {
                    return std::task::Poll::Ready(Event::Completed);
                }
            }
            incoming
                .as_mut()
                .poll(cx)
                .map(|incoming| Event::Incoming(Box::new(incoming)))
        })
        .await;
        match event {
            Event::Completed => (),
            Event::Incoming(incoming) => {
                let Ok(incoming) = *incoming else { break };
                let admitted = state
                    .lock()
                    .ok()
                    .is_some_and(|state| state.known_endpoint(incoming.remote_endpoint_id()));
                if !admitted || tasks.len() >= 8 {
                    incoming.refuse();
                    continue;
                }
                let state = state.clone();
                let endpoint = endpoint.clone();
                tasks.spawn(async move {
                    if let Ok(mut connection) = incoming.authenticate().await {
                        if let Ok(Ok(Some((peer, id)))) =
                            timeout(Duration::from_secs(35), accept(&mut connection, &state)).await
                        {
                            let _ =
                                forward::carry(&mut connection, &endpoint, &state, peer, id).await;
                        }
                        connection.close().await;
                    }
                });
            }
        }
    }
    tasks.shutdown().await;
}
async fn accept(
    connection: &mut PqcConnection,
    state: &Mutex<State>,
) -> Result<Option<(Peer, forward::Request)>> {
    let peer = Peer {
        endpoint_id: *connection.outer.remote_id().as_bytes(),
        certificate_sha256: connection
            .peer_device()
            .ok_or(Error::Authentication)?
            .certificate_sha256(),
    };
    let frame = connection.receive_frame().await?;
    if let Some(id) = forward::target(&frame) {
        return Ok(Some((peer, id)));
    }
    if !state
        .lock()
        .map_err(|_| Error::Closed)?
        .peers
        .contains(&peer)
    {
        timeout(
            Duration::from_secs(2),
            neighbors::presence(connection, state, peer, &frame),
        )
        .await
        .map_err(|_| Error::Timeout)??;
        return Ok(None);
    }
    let request: Exchange = crate::protocol::decode(&frame)?;
    check_installation(
        &request,
        peer,
        connection
            .peer_device()
            .ok_or(Error::Authentication)?
            .public_key(),
        connection.binding(),
    )?;
    let reply = state
        .lock()
        .map_err(|_| Error::Closed)?
        .accept(peer, &request)?;
    connection.send(&reply).await?;
    // Leave the reply readable until the receiver confirms it or closes.
    let _ = timeout(
        Duration::from_secs(2),
        neighbors::receipt(connection, state, peer),
    )
    .await;
    Ok(None)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    fn peer(identity: &DeviceIdentity) -> Peer {
        Peer {
            endpoint_id: identity.listener_endpoint_id().unwrap(),
            certificate_sha256: identity.certificate_sha256(),
        }
    }
    #[test]
    fn exact_registration_needs_both_paired_keys_on_this_channel() {
        let sender = DeviceIdentity::generate().unwrap();
        let owner = DeviceIdentity::generate().unwrap();
        let enroll = DeviceIdentity::generate().unwrap();
        let mut request = Exchange::unsigned(
            peer(&sender),
            peer(&owner),
            enroll.public_key(),
            vec![Registration {
                route_id: "1".repeat(64),
                request_id: "2".repeat(64),
                registration_id: "3".repeat(64),
            }],
        )
        .unwrap();
        let check = |r: &Exchange, binding| {
            check_installation(r, peer(&sender), &sender.public_key(), binding)
        };
        request.signature = enroll.sign(&request.proof().unwrap()).unwrap();
        assert!(check(&request, [1; 32]).is_err());
        let message = installation_message(&request, [1; 32]).unwrap();
        request.installation_proof = sender.sign_hybrid(&message).unwrap();
        check(&request, [1; 32]).unwrap();
        assert!(check(&request, [2; 32]).is_err());
        assert!(
            check_installation(&request, peer(&sender), &enroll.public_key(), [1; 32]).is_err()
        );
        for offset in [0, 64] {
            request.installation_proof[offset] ^= 1;
            assert!(check(&request, [1; 32]).is_err());
            request.installation_proof[offset] ^= 1;
        }
        request.registrations[0].route_id = "4".repeat(64);
        assert!(check(&request, [1; 32]).is_err());
        request.installation_proof.clear();
        request.registrations.clear();
        check(&request, [1; 32]).unwrap();
    }
    fn state(owner: &DeviceIdentity, receiver: &DeviceIdentity) -> State {
        let route = LibraryRoute::new(
            ServerAddress {
                endpoint_id: [41; 32],
                server_certificate_sha256: [42; 32],
                service: "bluefin/connect/1".to_owned(),
                relay_urls: vec![],
                direct_addresses: vec!["127.0.0.1:1".parse().unwrap()],
            },
            "account".to_owned(),
            "Library".to_owned(),
        )
        .unwrap();
        State {
            own: peer(owner),
            peers: vec![peer(receiver)],
            routes: vec![route],
            offers: None,
            notices: vec![],
            acknowledged: vec![],
            available: vec![],
            available_acknowledged: vec![],
            neighbors: Default::default(),
            transit: Vec::new(),
            forwarding: Default::default(),
        }
    }
    #[test]
    fn account_key_proof_is_bound_to_both_peers_and_exact_nas_registration() {
        let owner = DeviceIdentity::generate().unwrap();
        let receiver = DeviceIdentity::generate().unwrap();
        let enrollment = DeviceIdentity::generate().unwrap();
        let mut state = state(&owner, &receiver);
        let registration = Registration {
            route_id: state.routes[0].route_id.clone(),
            request_id: "43".repeat(32),
            registration_id: "44".repeat(32),
        };
        let mut request = Exchange::unsigned(
            peer(&receiver),
            peer(&owner),
            enrollment.public_key(),
            vec![registration],
        )
        .unwrap();
        request.signature = enrollment.sign(&request.proof().unwrap()).unwrap();
        state.accept(peer(&receiver), &request).unwrap();
        assert_eq!(state.notices.len(), 1);
        request.registrations[0].registration_id = "45".repeat(32);
        assert!(
            state.accept(peer(&receiver), &request).is_err(),
            "a registration cannot inherit another proof"
        );
        request.registrations[0].registration_id = "44".repeat(32);
        request.recipient.endpoint_id = [46; 32];
        assert!(
            state.accept(peer(&receiver), &request).is_err(),
            "a different authorizer cannot reuse this proof"
        );
        request.recipient = peer(&owner);
        request.enrollment_public_key = receiver.public_key();
        assert!(
            state.accept(peer(&receiver), &request).is_err(),
            "pairing key is not implicitly the library key"
        );
        assert_eq!(state.notices.len(), 1);
    }
    fn signed(
        owner: &DeviceIdentity,
        receiver: &DeviceIdentity,
        enrollment: &DeviceIdentity,
        registrations: Vec<Registration>,
    ) -> Exchange {
        let mut request = Exchange::unsigned(
            peer(receiver),
            peer(owner),
            enrollment.public_key(),
            registrations,
        )
        .unwrap();
        request.signature = enrollment.sign(&request.proof().unwrap()).unwrap();
        request
    }
    #[test]
    fn original_peer_scope_prevents_other_saved_peers_from_receiving_or_registering_the_route() {
        let owner = DeviceIdentity::from_seed([61; 32]).unwrap();
        let receiver = DeviceIdentity::from_seed([62; 32]).unwrap();
        let other = DeviceIdentity::from_seed([63; 32]).unwrap();
        let enrollment = DeviceIdentity::from_seed([64; 32]).unwrap();
        let mut state = state(&owner, &receiver);
        let route = state.routes[0].clone();
        state
            .configure_scoped(
                vec![peer(&receiver), peer(&other)],
                vec![PeerLibraryRoutes {
                    peer: peer(&receiver),
                    routes: vec![route.clone()],
                }],
            )
            .unwrap();
        assert_eq!(
            state
                .accept(
                    peer(&receiver),
                    &signed(&owner, &receiver, &enrollment, vec![])
                )
                .unwrap()
                .routes
                .len(),
            1
        );
        assert!(
            state
                .accept(peer(&other), &signed(&owner, &other, &enrollment, vec![]))
                .unwrap()
                .routes
                .is_empty()
        );
        let registration = Registration {
            route_id: route.route_id.clone(),
            request_id: "65".repeat(32),
            registration_id: "66".repeat(32),
        };
        assert!(
            state
                .accept(
                    peer(&other),
                    &signed(&owner, &other, &enrollment, vec![registration.clone()])
                )
                .is_err()
        );
        state
            .accept(
                peer(&receiver),
                &signed(&owner, &receiver, &enrollment, vec![registration]),
            )
            .unwrap();
        assert_eq!(state.notices.len(), 1);
        state
            .configure_scoped(vec![peer(&receiver), peer(&other)], vec![])
            .unwrap();
        assert!(
            state.notices.is_empty(),
            "withdrawn original consent removes unprocessed notices"
        );
    }
    #[test]
    fn renewed_registration_supersedes_only_the_same_peer_route_and_enrollment_identity() {
        let owner = DeviceIdentity::from_seed([71; 32]).unwrap();
        let receiver = DeviceIdentity::from_seed([72; 32]).unwrap();
        let enrollment = DeviceIdentity::from_seed([73; 32]).unwrap();
        let other_key = DeviceIdentity::from_seed([74; 32]).unwrap();
        let mut state = state(&owner, &receiver);
        let route_id = state.routes[0].route_id.clone();
        for (key, id) in [(&enrollment, "75"), (&other_key, "76"), (&enrollment, "77")] {
            let registration = Registration {
                route_id: route_id.clone(),
                request_id: id.repeat(32),
                registration_id: id.repeat(32),
            };
            state
                .accept(
                    peer(&receiver),
                    &signed(&owner, &receiver, key, vec![registration]),
                )
                .unwrap();
        }
        assert_eq!(state.notices.len(), 2);
        assert!(
            state
                .notices
                .iter()
                .any(|notice| notice.registration_id == "76".repeat(32))
        );
        assert!(
            state
                .notices
                .iter()
                .any(|notice| notice.registration_id == "77".repeat(32))
        );
        assert!(
            !state
                .notices
                .iter()
                .any(|notice| notice.registration_id == "75".repeat(32))
        );
    }
    #[test]
    fn verified_availability_binds_both_peers_enrollment_key_and_offered_route_without_registration()
     {
        let owner = DeviceIdentity::from_seed([81; 32]).unwrap();
        let receiver = DeviceIdentity::from_seed([82; 32]).unwrap();
        let enrollment = DeviceIdentity::from_seed([83; 32]).unwrap();
        let other = DeviceIdentity::from_seed([84; 32]).unwrap();
        let mut state = state(&owner, &receiver);
        let route = state.routes[0].clone();
        state
            .configure_scoped(
                vec![peer(&receiver), peer(&other)],
                vec![PeerLibraryRoutes {
                    peer: peer(&receiver),
                    routes: vec![route.clone()],
                }],
            )
            .unwrap();
        let mut request = signed(&owner, &receiver, &enrollment, vec![]);
        request.available_routes = vec![route.route_id.clone()];
        assert!(
            state.accept(peer(&receiver), &request).is_err(),
            "availability cannot reuse an empty proof"
        );
        request.signature = enrollment.sign(&request.proof().unwrap()).unwrap();
        state.accept(peer(&receiver), &request).unwrap();
        state.accept(peer(&receiver), &request).unwrap();
        assert_eq!(state.available.len(), 1, "exact delivery is idempotent");
        assert!(
            state.notices.is_empty(),
            "already available creates no registration or grant"
        );
        request.sender = peer(&other);
        request.signature = enrollment.sign(&request.proof().unwrap()).unwrap();
        assert!(
            state.accept(peer(&other), &request).is_err(),
            "other saved peer has no route consent"
        );
        request.sender = peer(&receiver);
        request.enrollment_public_key = other.public_key();
        assert!(
            state.accept(peer(&receiver), &request).is_err(),
            "enrollment identity is signed"
        );
        state
            .configure_scoped(vec![peer(&receiver), peer(&other)], vec![])
            .unwrap();
        assert!(
            state.available.is_empty(),
            "removed consent cannot complete a pending handoff"
        );
    }
}
