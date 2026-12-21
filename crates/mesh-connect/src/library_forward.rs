//! A confirmed peer can carry an existing library session. The hop chooses
//! the destination from its own saved libraries. Only the requesting device
//! and the library terminate the inner authenticated connection.
use super::super::{QuicIo, TlsConnector, TlsStream, handshake_error, tls};
use super::*;
use crate::library_link::{hex, valid_id};
#[cfg(target_arch = "wasm32")]
use n0_future::time::Instant;
use sha2::{Digest, Sha256};
use std::task::Poll;
use tokio::io::{AsyncRead, AsyncWrite};
#[cfg(not(target_arch = "wasm32"))]
use tokio::time::Instant;

const OPEN: &str = "bluefin/library-forward/1/";
const ACCOUNT: &str = "bluefin/connect/1";

#[cfg(not(target_arch = "wasm32"))]
pub(in super::super) trait Pipe: AsyncRead + AsyncWrite + Send + Unpin {}
#[cfg(target_arch = "wasm32")]
pub(in super::super) trait Pipe: AsyncRead + AsyncWrite + Unpin {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Pipe for T {}
#[cfg(target_arch = "wasm32")]
impl<T: AsyncRead + AsyncWrite + Unpin> Pipe for T {}

pub(in super::super) enum Wire {
    // Private while the original socket moves into the inner TLS connector.
    Handshaking,
    Direct(TlsStream<QuicIo>),
    Forwarded(
        Box<tokio_rustls::client::TlsStream<TlsStream<QuicIo>>>,
        Instant,
    ),
}
impl Wire {
    pub(in super::super) fn io(&mut self) -> &mut dyn Pipe {
        match self {
            Self::Handshaking => unreachable!("unpublished channel"),
            Self::Direct(io) => io,
            Self::Forwarded(io, _) => io.as_mut(),
        }
    }
    pub(in super::super) fn quic(&self) -> &QuicIo {
        match self {
            Self::Handshaking => unreachable!("unpublished channel"),
            Self::Direct(io) => io.get_ref().0,
            Self::Forwarded(io, _) => io.get_ref().0.get_ref().0,
        }
    }
}
impl PqcConnection {
    /// Each ordinary response chunk keeps its own length, deadline, and
    /// authorization check. A zero tag is an explicit end, never a short read.
    pub async fn send_response_part(&mut self, binary: bool, data: Option<&[u8]>) -> Result<()> {
        use crate::protocol::{RESPONSE_CHUNK_BYTES, response_chunk};
        if data.is_some_and(|v| v.is_empty() || v.len() > RESPONSE_CHUNK_BYTES) {
            return Err(Error::TooLarge);
        }
        if !binary {
            return match data {
                Some(v) => self.send(&response_chunk(v)).await,
                None => self.send(&serde_json::json!({"version":1,"body":{"type":"response_end"}})).await,
            };
        }
        let mut frame = Vec::with_capacity(1 + data.map_or(0, <[u8]>::len));
        frame.push(u8::from(data.is_some()));
        frame.extend_from_slice(data.unwrap_or_default());
        self.send_frame(&frame).await
    }

    pub async fn receive_response_part(&mut self, binary: bool) -> Result<Option<Vec<u8>>> {
        use crate::protocol::{Envelope, ResponsePart, RESPONSE_CHUNK_BYTES};
        if !binary {
            return self.receive::<Envelope<ResponsePart>>().await?.into_chunk();
        }
        let mut frame = self.receive_frame().await?;
        match frame.as_slice() {
            [0] => Ok(None),
            [1, bytes @ ..] if (1..=RESPONSE_CHUNK_BYTES).contains(&bytes.len()) => {
                frame.remove(0);
                Ok(Some(frame))
            }
            _ => {
                self.poison();
                Err(Error::InvalidMessage)
            }
        }
    }

    /// Bounded binary records on an already authenticated channel. Avoid
    /// serializing ciphertext as decimal arrays or one round trip per frame.
    pub async fn send_storage_block(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() || data.len() > 1_048_604 {
            return Err(Error::TooLarge);
        }
        for chunk in data.chunks(crate::protocol::MAX_FRAME_BYTES) {
            self.send_frame(chunk).await?;
        }
        Ok(())
    }
    pub async fn receive_storage_block(&mut self, size: usize) -> Result<Vec<u8>> {
        if size == 0 || size > 1_048_604 {
            return Err(Error::TooLarge);
        }
        let mut data = Vec::with_capacity(size);
        while data.len() < size {
            let part = self.receive_frame().await?;
            if part.len() != (size - data.len()).min(crate::protocol::MAX_FRAME_BYTES) {
                return Err(Error::InvalidMessage);
            }
            data.extend(part);
        }
        Ok(data)
    }
    pub fn forwarded(&self) -> bool {
        matches!(self.stream, Wire::Forwarded(..))
    }
    /// Only retire between requests. A healthy active stream keeps flowing.
    pub fn retry_direct(&self) -> bool {
        matches!(&self.stream, Wire::Forwarded(_,at) if at.elapsed() > Duration::from_secs(15))
    }
}

#[derive(Clone)]
pub struct LibraryNetwork {
    endpoint: PqcEndpoint,
    state: std::sync::Weak<Mutex<State>>,
    relays: Vec<String>,
}
impl LibraryLinkHost {
    /// Set only from local account state. These addresses are never included in
    /// introductions and cannot be supplied by a forwarding request.
    pub fn routing_libraries(&self, routes: Vec<LibraryRoute>) -> Result<()> {
        State::validate_routes(&routes)?;
        self.state.lock().map_err(|_| Error::Closed)?.transit = routes;
        Ok(())
    }
    pub fn network(&self) -> LibraryNetwork {
        LibraryNetwork {
            endpoint: self.endpoint.clone(),
            state: Arc::downgrade(&self.state),
            relays: self.address.relay_urls.clone(),
        }
    }
}

// The first authenticated hop accepts the original protocol. Beyond it
// only a per-attempt opaque destination tag travels, never a path, grant,
// device list or address. Each host dials only its own authenticated peers.
const NEXT: &str = "bluefin/library-forward/2/";
const BUDGET: u8 = 64;
#[derive(Default)]
pub(super) struct Routing {
    seen: Vec<(String, Instant)>,
    hints: Vec<(Peer, ServerAddress, Instant)>,
}
impl Neighborhood {
    pub(super) fn learn_route(&self, peer: Peer, address: ServerAddress) {
        let Some(shared) = self.0.upgrade() else {
            return;
        };
        let Ok(mut s) = shared.lock() else { return };
        if s.neighbors.member(peer)
            && address.endpoint_id == peer.endpoint_id
            && address.server_certificate_sha256 == peer.certificate_sha256
            && address.service == SERVICE
        {
            s.forwarding
                .hints
                .retain(|(p, _, at)| *p != peer && at.elapsed() < Duration::from_secs(180));
            if s.forwarding.hints.len() < MAX_PEERS {
                s.forwarding.hints.push((peer, address, Instant::now()));
            }
        }
    }
}
fn candidates(s: &State, exclude: [u8; 32], relays: &[String]) -> Vec<(Peer, ServerAddress)> {
    s.neighbors
        .members()
        .into_iter()
        .filter(|p| p.endpoint_id != exclude && p.endpoint_id != s.own.endpoint_id)
        .filter_map(|p| {
            let mut address = ServerAddress {
                endpoint_id: p.endpoint_id,
                server_certificate_sha256: p.certificate_sha256,
                service: SERVICE.into(),
                relay_urls: relays.to_vec(),
                direct_addresses: vec![],
            };
            if let Some((_, a, _)) = s
                .forwarding
                .hints
                .iter()
                .find(|(peer, _, at)| *peer == p && at.elapsed() < Duration::from_secs(180))
            {
                address.direct_addresses.clone_from(&a.direct_addresses);
                if !a.relay_urls.is_empty() {
                    address.relay_urls.clone_from(&a.relay_urls);
                }
            }
            (!address.relay_urls.is_empty() || !address.direct_addresses.is_empty())
                .then_some((p, address))
        })
        .collect()
}
pub(super) enum Request {
    Original(String),
    Transit(String, String, u8),
}
fn tag(nonce: &str, id: &str) -> String {
    hex(&Sha256::new()
        .chain_update(NEXT)
        .chain_update(nonce)
        .chain_update(id)
        .finalize())
}
pub(super) fn target(frame: &[u8]) -> Option<Request> {
    if frame.len() > 180 || frame.first() != Some(&b'"') {
        return None;
    }
    let text: String = crate::protocol::decode(frame).ok()?;
    if let Some(id) = text.strip_prefix(OPEN) {
        return valid_id(id).then(|| Request::Original(id.into()));
    }
    let mut fields = text.strip_prefix(NEXT)?.split('/');
    let nonce = fields.next()?;
    let target = fields.next()?;
    let budget = fields.next()?.parse::<u8>().ok()?;
    (fields.next().is_none()
        && valid_id(nonce)
        && valid_id(target)
        && (1..=BUDGET).contains(&budget))
    .then(|| Request::Transit(nonce.into(), target.into(), budget))
}
enum Leg {
    Exit(iroh::endpoint::Connection, QuicIo),
    Via(Peer, Box<PqcConnection>),
}
async fn exit(listener: &PqcEndpoint, target: &ServerAddress) -> Result<Leg> {
    let destination = destination(listener, target)?;
    let outer = listener
        .endpoint
        .connect(destination, ACCOUNT.as_bytes())
        .await
        .map_err(|_| Error::Network)?;
    if outer.remote_id().as_bytes() != &target.endpoint_id || outer.alpn() != ACCOUNT.as_bytes() {
        return Err(Error::Authentication);
    }
    let (send, recv) = outer.open_bi().await.map_err(|_| Error::Network)?;
    Ok(Leg::Exit(outer, tokio::io::join(recv, send)))
}
async fn onward(
    listener: &PqcEndpoint,
    route: Option<&ServerAddress>,
    peers: &[(Peer, ServerAddress)],
    nonce: &str,
    goal: &str,
    budget: u8,
) -> Result<Leg> {
    let mut direct = route.map(|r| Box::pin(exit(listener, r)));
    let remaining = usize::from(budget - 1);
    let count = remaining.min(peers.len());
    let mut attempts = peers
        .iter()
        .take(count)
        .enumerate()
        .map(|(i, (peer, address))| {
            // Split the entire remaining search budget between branches.
            let allowance = remaining / count + usize::from(i < remaining % count);
            Box::pin(async move {
                #[cfg(target_arch = "wasm32")]
                use n0_future::time::sleep;
                #[cfg(not(target_arch = "wasm32"))]
                use tokio::time::sleep;
                sleep(Duration::from_millis(
                    if route.is_some() { 350 } else { 0 } + 120 * i as u64,
                ))
                .await;
                let mut next = listener.connect_server(address).await?;
                next.send(&format!("{NEXT}{nonce}/{goal}/{allowance}"))
                    .await?;
                if !next.receive::<bool>().await? {
                    return Err(Error::Network);
                }
                Ok::<_, Error>(Leg::Via(*peer, Box::new(next)))
            })
        })
        .collect::<Vec<_>>();
    std::future::poll_fn(|cx| {
        if let Some(f) = &mut direct
            && let Poll::Ready(out) = f.as_mut().poll(cx)
        {
            match out {
                Ok(leg) => return Poll::Ready(Ok(leg)),
                Err(_) => direct = None,
            }
        }
        let mut i = 0;
        while i < attempts.len() {
            match attempts[i].as_mut().poll(cx) {
                Poll::Ready(Ok(leg)) => return Poll::Ready(Ok(leg)),
                Poll::Ready(Err(_)) => drop(attempts.swap_remove(i)),
                Poll::Pending => i += 1,
            }
        }
        if direct.is_none() && attempts.is_empty() {
            Poll::Ready(Err(Error::Network))
        } else {
            Poll::Pending
        }
    })
    .await
}

pub(super) async fn carry(
    connection: &mut PqcConnection,
    listener: &PqcEndpoint,
    state: &Mutex<State>,
    peer: Peer,
    request: Request,
) -> Result<()> {
    let (nonce, goal, budget) = match request {
        Request::Original(id) => {
            let nonce = hex(&Sha256::digest(connection.binding()));
            let goal = tag(&nonce, &id);
            (nonce, goal, BUDGET)
        }
        Request::Transit(n, g, b) => (n, g, b),
    };
    let relays = listener.server_address()?.relay_urls;
    let (route, peers) = {
        let mut s = state.lock().map_err(|_| Error::Closed)?;
        if !s.neighbors.member(peer) {
            return Err(Error::Authentication);
        }
        let seen = &mut s.forwarding.seen;
        seen.retain(|(_, at)| at.elapsed() < Duration::from_secs(30));
        if seen.len() >= 256 || seen.iter().any(|(n, _)| *n == nonce) {
            return Err(Error::Network);
        }
        seen.push((nonce.clone(), Instant::now()));
        let route = s
            .transit
            .iter()
            .map(|r| &r.server_address)
            .find(|r| {
                r.service == ACCOUNT
                    && r.endpoint_id != s.own.endpoint_id
                    && tag(&nonce, &r.identity()) == goal
            })
            .cloned();
        (route, candidates(&s, peer.endpoint_id, &relays))
    };
    let mut leg = timeout(
        Duration::from_secs(10),
        onward(listener, route.as_ref(), &peers, &nonce, &goal, budget),
    )
    .await
    .map_err(|_| Error::Timeout)??;
    let (mut io, next, _lease): (&mut dyn Pipe, _, _) = match &mut leg {
        Leg::Exit(outer, stream) => (stream, None, Some(listener.lease.track(outer)?)),
        Leg::Via(p, hop) => (hop.stream.io(), Some(*p), None),
    };
    let authorized = || {
        state.lock().is_ok_and(|s| {
            s.neighbors.member(peer)
                && match next {
                    Some(p) => s.neighbors.member(p),
                    None => route.as_ref().is_some_and(|r| {
                        s.transit
                            .iter()
                            .any(|v| v.server_address.identity() == r.identity())
                    }),
                }
        })
    };
    if !authorized() {
        return Err(Error::Authentication);
    }
    connection.send(&true).await?;
    let mut copy = std::pin::pin!(tokio::io::copy_bidirectional(
        connection.stream.io(),
        &mut io
    ));
    loop {
        if let Ok(done) = timeout(Duration::from_secs(2), copy.as_mut()).await {
            return done.map(|_| ()).map_err(|_| Error::Network);
        }
        if !authorized() {
            return Err(Error::Authentication);
        }
    }
}
#[cfg(target_arch = "wasm32")]
fn destination(listener: &PqcEndpoint, address: &ServerAddress) -> Result<iroh::EndpointAddr> {
    listener.relay_policy.peer(address)
}
#[cfg(not(target_arch = "wasm32"))]
fn destination(listener: &PqcEndpoint, address: &ServerAddress) -> Result<iroh::EndpointAddr> {
    let address = listener.relay_policy.permitted_routes(address)?;
    let id =
        iroh::EndpointId::from_bytes(&address.endpoint_id).map_err(|_| Error::InvalidIdentity)?;
    let mut addr = iroh::EndpointAddr::new(id);
    for a in address.direct_addresses {
        addr = addr.with_ip_addr(a);
    }
    for r in address.relay_urls {
        addr = addr.with_relay_url(r.parse().map_err(|_| Error::InvalidFields)?);
    }
    Ok(addr)
}

impl LibraryNetwork {
    pub fn knows(&self, address: &ServerAddress) -> bool {
        self.state.upgrade().is_some_and(|s| {
            s.lock().is_ok_and(|s| {
                s.transit
                    .iter()
                    .any(|r| r.server_address.identity() == address.identity())
            })
        })
    }

    async fn via(
        &self,
        client: &PqcEndpoint,
        target: &ServerAddress,
        peer: &ServerAddress,
    ) -> Result<PqcConnection> {
        let mut hop = self.endpoint.connect_server(peer).await?;
        hop.send(&format!("{OPEN}{}", target.identity())).await?;
        if !hop.receive::<bool>().await? {
            return Err(Error::Authentication);
        }
        let Wire::Direct(stream) = std::mem::replace(&mut hop.stream, Wire::Handshaking) else {
            return Err(Error::InvalidFields);
        };
        let config = tls::client(&client.identity, target.server_certificate_sha256, ACCOUNT)?;
        #[cfg(target_arch = "wasm32")]
        let config = {
            let mut config = (*config).clone();
            config.time_provider = Arc::new(super::super::BrowserClock);
            Arc::new(config)
        };
        let name = rustls::pki_types::ServerName::try_from(tls::SERVER_NAME)
            .map_err(|_| Error::InvalidIdentity)?;
        let stream = TlsConnector::from(config)
            .connect(name, stream)
            .await
            .map_err(handshake_error)?;
        tls::check_negotiated(stream.get_ref().1, ACCOUNT)?;
        hop.binding = stream
            .get_ref()
            .1
            .export_keying_material([0; 32], tls::EXPORTER_LABEL, Some(ACCOUNT.as_bytes()))
            .map_err(|_| Error::Authentication)?;
        hop.stream = Wire::Forwarded(Box::new(stream), Instant::now());
        if client.is_closed() || self.endpoint.is_closed() {
            return Err(Error::Closed);
        }
        Ok(hop)
    }

    /// Give the direct path a short head start. The first fully authenticated
    /// connection wins. Dropping the other futures cancels unneeded attempts.
    pub async fn connect(
        &self,
        client: &PqcEndpoint,
        target: &ServerAddress,
    ) -> Result<PqcConnection> {
        if target.service != ACCOUNT || client.is_closed() || self.endpoint.is_closed() {
            return client.connect_server(target).await;
        }
        client.relay_policy.permits(target)?;
        let addresses: Vec<_> = self
            .state
            .upgrade()
            .and_then(|s| {
                s.lock()
                    .ok()
                    .map(|s| candidates(&s, target.endpoint_id, &self.relays))
            })
            .unwrap_or_default()
            .into_iter()
            .map(|(_, a)| a)
            .collect();
        if addresses.is_empty() {
            return client.connect_server(target).await;
        }
        self.race(client, target, &addresses).await
    }

    async fn race(
        &self,
        client: &PqcEndpoint,
        target: &ServerAddress,
        peers: &[ServerAddress],
    ) -> Result<PqcConnection> {
        let mut direct = Some(Box::pin(client.connect_server(target)));
        let mut attempts = peers
            .iter()
            .enumerate()
            .map(|(i, peer)| {
                Box::pin(async move {
                    #[cfg(target_arch = "wasm32")]
                    use n0_future::time::sleep;
                    #[cfg(not(target_arch = "wasm32"))]
                    use tokio::time::sleep;
                    sleep(Duration::from_millis(450 + 200 * i as u64)).await;
                    timeout(Duration::from_secs(12), self.via(client, target, peer)).await
                })
            })
            .collect::<Vec<_>>();
        let mut failure = Error::Network;
        std::future::poll_fn(|cx| {
            if let Some(f) = &mut direct
                && let Poll::Ready(result) = f.as_mut().poll(cx)
            {
                match result {
                    Err(e @ (Error::Network | Error::Timeout | Error::Closed)) => {
                        failure = e;
                        direct = None;
                    }
                    other => return Poll::Ready(other),
                }
            }
            let mut i = 0;
            while i < attempts.len() {
                match attempts[i].as_mut().poll(cx) {
                    Poll::Ready(Ok(Ok(channel))) => return Poll::Ready(Ok(channel)),
                    Poll::Ready(_) => drop(attempts.swap_remove(i)),
                    Poll::Pending => i += 1,
                }
            }
            if direct.is_none() && attempts.is_empty() {
                Poll::Ready(Err(std::mem::replace(&mut failure, Error::Network)))
            } else {
                Poll::Pending
            }
        })
        .await
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn pin(h: &LibraryLinkHost) -> Peer {
        Peer {
            endpoint_id: h.address.endpoint_id,
            certificate_sha256: h.address.server_certificate_sha256,
        }
    }
    async fn device() -> LibraryLinkHost {
        LibraryLinkHost::start_scoped(
            &DeviceIdentity::generate().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            vec![],
            vec![],
        )
        .await
        .unwrap()
    }
    #[tokio::test]
    async fn blind_relays_chain_without_grants_and_stop_on_revocation() {
        let nodes = [
            device().await,
            device().await,
            device().await,
            device().await,
        ];
        // All intermediate edges are reciprocal. Only the exit knows the library.
        for (i, edges) in [vec![1], vec![0, 2], vec![1, 3], vec![2]]
            .into_iter()
            .enumerate()
        {
            let peers = edges.iter().map(|&j| pin(&nodes[j])).collect::<Vec<_>>();
            nodes[i].configure_scoped(peers.clone(), vec![]).unwrap();
            nodes[i].confirmed_devices(&peers).unwrap();
            for j in edges {
                nodes[i]
                    .neighborhood()
                    .learn_route(pin(&nodes[j]), nodes[j].address().clone());
            }
        }
        let key = DeviceIdentity::generate().unwrap();
        let viewer = PqcEndpoint::client(&key).await.unwrap();
        let library = PqcEndpoint::server(
            &DeviceIdentity::generate().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            ACCOUNT,
        )
        .await
        .unwrap();
        let mut target = library.server_address().unwrap();
        nodes[3]
            .routing_libraries(vec![
                LibraryRoute::new(target.clone(), "media".into(), "Test library".into()).unwrap(),
            ])
            .unwrap();
        target.direct_addresses = vec!["127.0.0.1:1".parse().unwrap()];
        let remote = async {
            let mut c = library.accept().await.unwrap();
            assert_eq!(c.peer_device().unwrap().public_key(), key.public_key());
            assert_eq!(c.receive::<u32>().await.unwrap(), 1234);
            c.send(&c.binding()).await.unwrap();
            let _ = c.receive::<bool>().await;
        };
        let local = async {
            let network = nodes[0].network();
            let mut c = network.connect(&viewer, &target).await.unwrap();
            assert!(c.forwarded());
            c.send(&1234u32).await.unwrap();
            assert_eq!(c.receive::<[u8; 32]>().await.unwrap(), c.binding());
            for n in &nodes[..3] {
                assert!(!n.network().knows(&target));
            }
            nodes[2].confirmed_devices(&[pin(&nodes[1])]).unwrap();
            assert!(
                timeout(Duration::from_secs(5), c.receive::<bool>())
                    .await
                    .unwrap()
                    .is_err()
            );
        };
        timeout(Duration::from_secs(14), async {
            tokio::join!(remote, local);
        })
        .await
        .unwrap();
    }
    #[test]
    fn transit_frame_rejects_missing_or_unbounded_budgets() {
        let nonce = "a".repeat(64);
        for limit in ["0", "65", "1/2", "-1", ""] {
            let f = format!("\"{NEXT}{nonce}/{nonce}/{limit}\"");
            assert!(target(f.as_bytes()).is_none());
        }
    }
    #[tokio::test]
    async fn only_reachable_member_forwards_existing_session_then_direct_wins() {
        let caller = device().await;
        let hop = device().await;
        let key = DeviceIdentity::generate().unwrap();
        let viewer = PqcEndpoint::client(&key).await.unwrap();
        let library = PqcEndpoint::server(
            &DeviceIdentity::generate().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            ACCOUNT,
        )
        .await
        .unwrap();
        let target = library.server_address().unwrap();
        let route =
            LibraryRoute::new(target.clone(), "media".into(), "Test library".into()).unwrap();
        let mut unavailable = target.clone();
        unavailable.direct_addresses = vec!["127.0.0.1:1".parse().unwrap()];
        let network = caller.network();
        let peers = [hop.address().clone()];
        hop.configure_scoped(vec![pin(&caller)], vec![]).unwrap();
        hop.confirmed_devices(&[pin(&caller)]).unwrap();
        caller.configure_scoped(vec![pin(&hop)], vec![]).unwrap();
        caller.confirmed_devices(&[pin(&hop)]).unwrap();
        assert!(
            timeout(
                Duration::from_secs(4),
                network.via(&viewer, &unavailable, &peers[0])
            )
            .await
            .unwrap()
            .is_err()
        );
        hop.routing_libraries(vec![route]).unwrap();
        assert!(
            hop.state
                .lock()
                .unwrap()
                .routes_for(pin(&caller))
                .is_empty()
        );
        let remote = async {
            for i in 0..2u32 {
                let mut c = library.accept().await.unwrap();
                assert_eq!(c.peer_device().unwrap().public_key(), key.public_key());
                assert_eq!(c.receive::<u32>().await.unwrap(), i);
                c.send(&c.binding()).await.unwrap();
                let _ = c.receive::<bool>().await;
            }
        };
        let local = async {
            let mut bad = peers[0].clone();
            bad.endpoint_id = DeviceIdentity::generate()
                .unwrap()
                .listener_endpoint_id()
                .unwrap();
            bad.direct_addresses = unavailable.direct_addresses.clone();
            let mut c = network
                .race(&viewer, &unavailable, &[bad, peers[0].clone()])
                .await
                .unwrap();
            assert!(c.forwarded());
            c.send(&0u32).await.unwrap();
            assert_eq!(c.receive::<[u8; 32]>().await.unwrap(), c.binding());
            hop.confirmed_devices(&[]).unwrap();
            assert!(
                timeout(Duration::from_secs(5), c.receive::<bool>())
                    .await
                    .unwrap()
                    .is_err()
            );
            let mut next = network.race(&viewer, &target, &peers).await.unwrap();
            assert!(!next.forwarded());
            next.send(&1u32).await.unwrap();
            assert_eq!(next.receive::<[u8; 32]>().await.unwrap(), next.binding());
            next.send(&true).await.unwrap();
        };
        timeout(Duration::from_secs(15), async {
            tokio::join!(remote, local);
        })
        .await
        .unwrap();
    }
}
