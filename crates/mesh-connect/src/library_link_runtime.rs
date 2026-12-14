//! Confirmed-peer transport for durable NAS library enrollment.
use super::{DeviceIdentity, PqcConnection, PqcEndpoint, RelayPolicy};
use crate::{Error, Result, ServerAddress, device_link::Peer,
    library_link::{Exchange, ExchangeResult, LibraryRoute, Registration, RegistrationNotice,
        MAX_NOTICES, MAX_PEERS, MAX_ROUTES, SERVICE}};
use std::{future::Future, sync::{Arc, Mutex}, time::Duration};
#[cfg(not(target_arch = "wasm32"))]
use std::net::SocketAddr;
#[cfg(not(target_arch = "wasm32"))]
use tokio::{task::{JoinHandle, JoinSet, spawn}, time::timeout};
#[cfg(target_arch = "wasm32")]
use n0_future::{task::{JoinHandle, JoinSet, spawn}, time::timeout};

struct State {
    own: Peer,
    peers: Vec<Peer>,
    routes: Vec<LibraryRoute>,
    notices: Vec<RegistrationNotice>,
    acknowledged: Vec<(Peer, String)>,
}
impl State {
    fn configure(&mut self, peers: Vec<Peer>, routes: Vec<LibraryRoute>) -> Result<()> {
        if peers.len() > MAX_PEERS || routes.len() > MAX_ROUTES {return Err(Error::TooLarge);}
        let mut endpoints = std::collections::BTreeSet::new();
        for peer in &peers {
            if peer.endpoint_id == [0;32] || peer.certificate_sha256 == [0;32]
                || peer.endpoint_id == self.own.endpoint_id || !endpoints.insert(peer.endpoint_id)
            {return Err(Error::InvalidFields);}
        }
        let mut route_ids = std::collections::BTreeSet::new();
        for route in &routes {
            route.validate()?;
            if !route_ids.insert(&route.route_id) {return Err(Error::InvalidFields);}
        }
        self.notices.retain(|notice| peers.contains(&notice.peer)
            && routes.iter().any(|route| route.route_id == notice.route.route_id));
        self.acknowledged.retain(|(peer,_)| peers.contains(peer));
        self.peers = peers;
        self.routes = routes;
        Ok(())
    }
    fn accept(&mut self, peer: Peer, request: &Exchange) -> Result<ExchangeResult> {
        if !self.peers.contains(&peer) || request.sender != peer || request.recipient != self.own {
            return Err(Error::Authentication);
        }
        request.validate()?;
        super::verify_signature(&request.enrollment_public_key, &request.proof()?, &request.signature)?;
        let fingerprint = request.fingerprint();
        let mut acknowledged = Vec::new();
        // Validate all input before mutating the bounded inbox.
        let mut notices = Vec::new();
        for registration in &request.registrations {
            let route = self.routes.iter().find(|route| route.route_id == registration.route_id)
                .ok_or(Error::Authentication)?;
            if let Some(prior) = self.notices.iter().find(|notice| notice.registration_id == registration.registration_id) {
                if prior.peer != peer || prior.recipient_fingerprint != fingerprint
                    || prior.request_id != registration.request_id || prior.route.route_id != route.route_id
                {return Err(Error::Authentication);}
            } else if !self.acknowledged.iter().any(|(saved,id)| *saved == peer && id == &registration.registration_id) {
                notices.push(RegistrationNotice {peer,route:route.clone(),request_id:registration.request_id.clone(),
                    registration_id:registration.registration_id.clone(),recipient_fingerprint:fingerprint.clone()});
            }
            acknowledged.push(registration.registration_id.clone());
        }
        if self.notices.len() + notices.len() > MAX_NOTICES {return Err(Error::TooLarge);}
        self.notices.extend(notices);
        Ok(ExchangeResult {routes:self.routes.clone(),acknowledged})
    }
}

/// Application-owned listener. Poll and persist notices independently of views.
/// Dropping the authorizer after NAS approval cannot affect receiver enrollment.
pub struct LibraryLinkHost {
    endpoint: PqcEndpoint,
    address: ServerAddress,
    state: Arc<Mutex<State>>,
    worker: JoinHandle<()>,
}
impl LibraryLinkHost {
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn start(identity: &DeviceIdentity, bind: SocketAddr, relays: Vec<String>, peers: Vec<Peer>, routes: Vec<LibraryRoute>) -> Result<Self> {
        let endpoint = PqcEndpoint::bind_server(identity, bind, relays, SERVICE).await?;
        Self::start_endpoint(endpoint, peers, routes).await
    }
    #[cfg(target_arch = "wasm32")]
    pub async fn start(identity: &DeviceIdentity, relays: Vec<String>, peers: Vec<Peer>, routes: Vec<LibraryRoute>) -> Result<Self> {
        let endpoint = PqcEndpoint::device_server(identity, relays, SERVICE).await?;
        Self::start_endpoint(endpoint, peers, routes).await
    }
    async fn start_endpoint(endpoint: PqcEndpoint, peers: Vec<Peer>, routes: Vec<LibraryRoute>) -> Result<Self> {
        let address = match endpoint.ready_peer_address().await {
            Ok(address) => address,
            Err(error) => {endpoint.close().await; return Err(error);}
        };
        let mut state = State {own:Peer {endpoint_id:address.endpoint_id,certificate_sha256:address.server_certificate_sha256},
            peers:vec![],routes:vec![],notices:vec![],acknowledged:vec![]};
        if let Err(error) = state.configure(peers, routes) {endpoint.close().await;return Err(error);}
        let state = Arc::new(Mutex::new(state));
        let worker = spawn(serve(endpoint.clone(), state.clone()));
        Ok(Self {endpoint,address,state,worker})
    }
    pub fn address(&self) -> &ServerAddress {&self.address}
    pub fn configure(&self, peers: Vec<Peer>, routes: Vec<LibraryRoute>) -> Result<()> {
        self.state.lock().map_err(|_| Error::Closed)?.configure(peers, routes)
    }
    pub fn notices(&self) -> Result<Vec<RegistrationNotice>> {
        Ok(self.state.lock().map_err(|_| Error::Closed)?.notices.clone())
    }
    /// Call only after durable application journal commit or successful approval.
    pub fn acknowledge(&self, ids: &[String]) -> Result<()> {
        if ids.len() > MAX_NOTICES || ids.iter().any(|id| !crate::library_link::valid_id(id)) {return Err(Error::InvalidFields);}
        let mut state = self.state.lock().map_err(|_| Error::Closed)?;
        let removed: Vec<_> = state.notices.iter().filter(|notice| ids.contains(&notice.registration_id))
            .map(|notice| (notice.peer,notice.registration_id.clone())).collect();
        state.notices.retain(|notice| !ids.contains(&notice.registration_id));
        state.acknowledged.extend(removed);
        if state.acknowledged.len() > MAX_NOTICES {
            let excess = state.acknowledged.len() - MAX_NOTICES;
            state.acknowledged.drain(..excess);
        }
        Ok(())
    }
    pub async fn retire(mut self) {
        self.worker.abort();
        let _ = (&mut self.worker).await;
        self.endpoint.close().await;
    }
}
impl Drop for LibraryLinkHost {
    fn drop(&mut self) {self.worker.abort();}
}

/// Exchange routes and exact NAS registrations with one persisted paired peer.
/// The separate enrollment identity proves that pair and account keys are bound
/// by this explicit handoff, without assuming that the two keys are equal.
pub async fn exchange(pairing: &DeviceIdentity, enrollment: &DeviceIdentity, policy: RelayPolicy,
    peer: Peer, mut address: ServerAddress, registrations: Vec<Registration>) -> Result<ExchangeResult> {
    if address.endpoint_id != peer.endpoint_id || address.server_certificate_sha256 != peer.certificate_sha256 {
        return Err(Error::Authentication);
    }
    address.service = SERVICE.to_owned();
    address.validate()?;
    let sender = Peer {endpoint_id:pairing.listener_endpoint_id()?,certificate_sha256:pairing.certificate_sha256()};
    let mut request = Exchange::unsigned(sender,peer,enrollment.public_key(),registrations)?;
    request.signature = enrollment.sign(&request.proof()?)?;
    #[cfg(not(target_arch = "wasm32"))]
    let endpoint = PqcEndpoint::client_with_policy(pairing, policy).await?;
    #[cfg(target_arch = "wasm32")]
    let endpoint = PqcEndpoint::device_client_with_policy(pairing, policy).await?;
    let result = timeout(Duration::from_secs(35), async {
        let mut connection = endpoint.connect_server(&address).await?;
        let result = async {
            connection.send(&request).await?;
            let response: ExchangeResult = connection.receive().await?;
            response.validate()?;
            if response.acknowledged.iter().any(|id| !request.registrations.iter().any(|r| &r.registration_id == id)) {
                return Err(Error::InvalidMessage);
            }
            connection.send(&true).await?;
            Ok(response)
        }.await;
        connection.close().await;
        result
    }).await.map_err(|_| Error::Timeout).and_then(|value| value);
    endpoint.close().await;
    result
}

async fn serve(endpoint: PqcEndpoint, state: Arc<Mutex<State>>) {
    let mut tasks = JoinSet::new();
    enum Event {Completed, Incoming(Box<Result<super::PendingConnection>>)}
    loop {
        let incoming = endpoint.incoming();
        let mut incoming = std::pin::pin!(incoming);
        let event = std::future::poll_fn(|cx| {
            if !tasks.is_empty() {
                let completed = tasks.join_next();
                let mut completed = std::pin::pin!(completed);
                if completed.as_mut().poll(cx).is_ready() {return std::task::Poll::Ready(Event::Completed);}
            }
            incoming.as_mut().poll(cx).map(|incoming| Event::Incoming(Box::new(incoming)))
        }).await;
        match event {
            Event::Completed => (),
            Event::Incoming(incoming) => {
                let Ok(incoming) = *incoming else {break};
                let admitted = state.lock().ok().is_some_and(|state| state.peers.iter()
                    .any(|peer| peer.endpoint_id == incoming.remote_endpoint_id()));
                if !admitted || tasks.len() >= 8 {incoming.refuse(); continue;}
                let state = state.clone();
                tasks.spawn(async move {
                    if let Ok(mut connection) = incoming.authenticate().await {
                        let _ = timeout(Duration::from_secs(35), accept(&mut connection,&state)).await;
                        connection.close().await;
                    }
                });
            }
        }
    }
    tasks.shutdown().await;
}
async fn accept(connection: &mut PqcConnection, state: &Mutex<State>) -> Result<()> {
    let peer = Peer {endpoint_id:*connection.outer.remote_id().as_bytes(),
        certificate_sha256:connection.peer_device().ok_or(Error::Authentication)?.certificate_sha256()};
    let request: Exchange = connection.receive().await?;
    let reply = state.lock().map_err(|_| Error::Closed)?.accept(peer, &request)?;
    connection.send(&reply).await?;
    // Leave the reply readable until the receiver confirms it or closes.
    let _ = timeout(Duration::from_secs(2),connection.receive::<bool>()).await;
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    fn peer(identity: &DeviceIdentity) -> Peer {Peer {endpoint_id:identity.listener_endpoint_id().unwrap(),certificate_sha256:identity.certificate_sha256()}}
    fn state(owner: &DeviceIdentity, receiver: &DeviceIdentity) -> State {
        let route = LibraryRoute::new(ServerAddress {endpoint_id:[41;32],server_certificate_sha256:[42;32],
            service:"bluefin/connect/1".to_owned(),relay_urls:vec![],direct_addresses:vec!["127.0.0.1:1".parse().unwrap()]},
            "account".to_owned(),"Library".to_owned()).unwrap();
        State {own:peer(owner),peers:vec![peer(receiver)],routes:vec![route],notices:vec![],acknowledged:vec![]}
    }
    #[test]
    fn account_key_proof_is_bound_to_both_peers_and_exact_nas_registration() {
        let owner = DeviceIdentity::generate().unwrap();
        let receiver = DeviceIdentity::generate().unwrap();
        let enrollment = DeviceIdentity::generate().unwrap();
        let mut state = state(&owner,&receiver);
        let registration = Registration {route_id:state.routes[0].route_id.clone(),request_id:"43".repeat(32),registration_id:"44".repeat(32)};
        let mut request = Exchange::unsigned(peer(&receiver),peer(&owner),enrollment.public_key(),vec![registration]).unwrap();
        request.signature = enrollment.sign(&request.proof().unwrap()).unwrap();
        state.accept(peer(&receiver),&request).unwrap();
        assert_eq!(state.notices.len(),1);
        request.registrations[0].registration_id = "45".repeat(32);
        assert!(state.accept(peer(&receiver),&request).is_err(),"a registration cannot inherit another proof");
        request.registrations[0].registration_id = "44".repeat(32);
        request.recipient.endpoint_id = [46;32];
        assert!(state.accept(peer(&receiver),&request).is_err(),"a different authorizer cannot reuse this proof");
        request.recipient = peer(&owner);
        request.enrollment_public_key = receiver.public_key();
        assert!(state.accept(peer(&receiver),&request).is_err(),"pairing key is not implicitly the library key");
        assert_eq!(state.notices.len(),1);
    }
}
