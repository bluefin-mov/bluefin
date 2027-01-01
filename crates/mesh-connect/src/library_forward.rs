//! A confirmed peer can carry an existing library session. The hop chooses
//! the destination from its own saved libraries. Only the requesting device
//! and the library terminate the inner authenticated connection.
use super::super::{QuicIo, TlsConnector, TlsStream, handshake_error, tls};
use super::*;
use crate::library_link::{hex, valid_id};
#[cfg(target_arch = "wasm32")]
use n0_future::time::{Instant, sleep};
use sha2::{Digest, Sha256};
use std::task::Poll;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
#[cfg(not(target_arch = "wasm32"))]
use tokio::time::{Instant, sleep};

/// A single frame whose exact extent is fixed locally by the authenticated
/// block or update length. Never size an allocation from a peer's prefix.
struct FrameSlot<'a>(&'a mut [u8]);

impl<'a> FrameSlot<'a> {
    fn new(bytes: &'a mut [u8]) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > crate::protocol::MAX_FRAME_BYTES {
            return Err(Error::TooLarge);
        }
        Ok(Self(bytes))
    }

    async fn fill(self, io: &mut (impl AsyncRead + Unpin + ?Sized)) -> Result<()> {
        let size = io.read_u32().await.map_err(handshake_error)? as usize;
        if size == 0 || size > crate::protocol::MAX_FRAME_BYTES {
            return Err(Error::TooLarge);
        }
        if size != self.0.len() {
            return Err(Error::InvalidMessage);
        }
        io.read_exact(self.0).await.map_err(handshake_error)?;
        Ok(())
    }
}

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

pub(in super::super) struct ForwardAuthorization {
    host: Neighborhood,
    peer: Peer,
}
impl ForwardAuthorization {
    fn active(&self) -> bool {
        self.host.0.upgrade().is_some_and(|s| {
            s.lock()
                .is_ok_and(|state| state.neighbors.member(self.peer))
        })
    }
}

pub(in super::super) enum Wire {
    // Private while the original socket moves into the inner TLS connector.
    Handshaking,
    Direct(TlsStream<QuicIo>, Instant),
    Forwarded(
        Box<tokio_rustls::client::TlsStream<TlsStream<QuicIo>>>,
        Instant,
        ForwardAuthorization,
    ),
}
impl Wire {
    pub(in super::super) fn authorized(&self) -> bool {
        !matches!(self, Self::Forwarded(_, _, lease) if !lease.active())
    }

    pub(in super::super) fn direct(io: TlsStream<QuicIo>) -> Self {
        Self::Direct(io, Instant::now())
    }

    pub(in super::super) fn io(&mut self) -> &mut dyn Pipe {
        match self {
            Self::Handshaking => unreachable!("unpublished channel"),
            Self::Direct(io, _) => io,
            Self::Forwarded(io, ..) => io.as_mut(),
        }
    }
    pub(in super::super) fn quic(&self) -> &QuicIo {
        match self {
            Self::Handshaking => unreachable!("unpublished channel"),
            Self::Direct(io, _) => io.get_ref().0,
            Self::Forwarded(io, ..) => io.get_ref().0.get_ref().0,
        }
    }
}
// Keep the existing binary-v1 wire format. The tag travels in the length
// prefix write, so an already authorized media slice can go straight to TLS.
async fn write_binary_part(
    io: &mut (impl AsyncWrite + Unpin + ?Sized),
    data: Option<&[u8]>,
) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut header = [0; 5];
    let len = 1 + data.map_or(0, <[u8]>::len);
    header[..4].copy_from_slice(&(len as u32).to_be_bytes());
    header[4] = u8::from(data.is_some());
    crate::framing::write_prefixed(io, &header, data.unwrap_or_default())
        .await
        .map_err(handshake_error)?;
    io.flush().await.map_err(handshake_error)
}

async fn read_binary_part(
    io: &mut (impl AsyncRead + Unpin + ?Sized),
    scratch: &mut Vec<u8>,
) -> Result<bool> {
    use tokio::io::AsyncReadExt;
    let length = io.read_u32().await.map_err(handshake_error)? as usize;
    if !(1..=1 + crate::protocol::RESPONSE_CHUNK_BYTES).contains(&length) {
        return Err(Error::TooLarge);
    }
    match (io.read_u8().await.map_err(handshake_error)?, length - 1) {
        (0, 0) => Ok(false),
        (1, size) if size > 0 => {
            scratch.resize(size, 0);
            io.read_exact(scratch).await.map_err(handshake_error)?;
            Ok(true)
        }
        _ => Err(Error::InvalidMessage),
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
                None => {
                    self.send(&serde_json::json!({"version":1,"body":{"type":"response_end"}}))
                        .await
                }
            };
        }
        if self.failed || !self.stream.authorized() {
            return Err(Error::Closed);
        }
        let result = timeout(
            super::super::FRAME_TIMEOUT,
            write_binary_part(self.stream.io(), data),
        )
        .await
        .unwrap_or(Err(Error::Timeout));
        if result.is_err() {
            self.poison();
        }
        result
    }

    pub async fn receive_response_part(&mut self, binary: bool) -> Result<Option<Vec<u8>>> {
        let mut bytes = Vec::new();
        let has_data = self
            .receive_response_part_into(binary, &mut bytes)
            .await?
            .is_some();
        Ok(has_data.then_some(bytes))
    }

    /// One reusable buffer per response. Callers cannot refill it until they
    /// have finished with the borrowed record. Never pool across accounts.
    pub async fn receive_response_part_into<'a>(
        &mut self,
        binary: bool,
        scratch: &'a mut Vec<u8>,
    ) -> Result<Option<&'a [u8]>> {
        use crate::protocol::{Envelope, ResponsePart};
        if !binary {
            let Some(bytes) = self
                .receive::<Envelope<ResponsePart>>()
                .await?
                .into_chunk()?
            else {
                return Ok(None);
            };
            *scratch = bytes;
            return Ok(Some(scratch));
        }
        if self.failed || !self.stream.authorized() {
            return Err(Error::Closed);
        }
        let result = timeout(
            super::super::FRAME_TIMEOUT,
            read_binary_part(self.stream.io(), scratch),
        )
        .await
        .unwrap_or(Err(Error::Timeout));
        match result {
            Ok(true) => Ok(Some(scratch)),
            Ok(false) => Ok(None),
            Err(error) => {
                self.poison();
                Err(error)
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
        let mut data = vec![0; size];
        for frame in data.chunks_mut(crate::protocol::MAX_FRAME_BYTES) {
            self.receive_exact_frame(frame).await?;
        }
        Ok(data)
    }

    pub(in super::super) async fn receive_exact_frame(&mut self, bytes: &mut [u8]) -> Result<()> {
        let slot = FrameSlot::new(bytes)?;
        if self.failed || !self.stream.authorized() {
            return Err(Error::Closed);
        }
        // Cancellation may consume only part of a record. Only a complete,
        // still-authorized read makes the connection reusable.
        self.failed = true;
        match timeout(super::super::FRAME_TIMEOUT, slot.fill(self.stream.io()))
            .await
            .unwrap_or(Err(Error::Timeout))
        {
            Ok(()) if self.stream.authorized() => {
                self.failed = false;
                Ok(())
            }
            result => {
                self.poison();
                result.and(Err(Error::Closed))
            }
        }
    }

    pub fn forwarded(&self) -> bool {
        matches!(self.stream, Wire::Forwarded(..))
    }
    /// Called only between requests. Iroh upgrades a live direct channel
    /// in place, but switching to or from a forwarding peer needs a new one.
    pub fn retry_direct(&self) -> bool {
        match &self.stream {
            Wire::Direct(_, _) if super::super::direct_selected(&self.outer) => false,
            Wire::Forwarded(_, at, _) | Wire::Direct(_, at) => {
                at.elapsed() >= Duration::from_secs(15)
            }
            Wire::Handshaking => false,
        }
    }

    /// Reconsider an idle, fully consumed session. Keep its authenticated
    /// transport until a better one is ready. No application bytes are replayed.
    pub async fn upgrade_library_path(
        &mut self,
        client: &PqcEndpoint,
        target: &ServerAddress,
        network: Option<&LibraryNetwork>,
    ) -> Result<()> {
        #[cfg(target_arch = "wasm32")]
        let upgraded = self.forwarded()
            && iroh::EndpointId::from_bytes(&target.endpoint_id)
                .is_ok_and(|id| client.lease.rtc().active(id));
        #[cfg(not(target_arch = "wasm32"))]
        let upgraded = false;
        if target.service != ACCOUNT || (!upgraded && !self.retry_direct()) {
            return Ok(());
        }
        client.relay_policy.permits(target)?;
        let next = match &mut self.stream {
            Wire::Forwarded(_, at, _) => {
                *at = Instant::now();
                match timeout(PREFERENCE_WINDOW, client.connect_server(target)).await {
                    Ok(Ok(channel)) => Some(channel),
                    Ok(Err(Error::Network | Error::Timeout | Error::Closed)) | Err(_) => None,
                    Ok(Err(e)) => return Err(e),
                }
            }
            Wire::Direct(_, at) => {
                *at = Instant::now();
                let Some(network) = network else {
                    return Ok(());
                };
                network.direct_peer(client, target).await
            }
            Wire::Handshaking => unreachable!("unpublished channel"),
        };
        if let Some(channel) = next
            && super::super::direct_selected(&channel.outer)
            && (self.forwarded() || !super::super::direct_selected(&self.outer))
        {
            *self = channel;
        }
        Ok(())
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
    hints: Vec<RouteHint>,
}

const HINT_LIFETIME: Duration = Duration::from_secs(180);

struct RouteHint {
    peer: Peer,
    address: ServerAddress,
    observed: Instant,
    direct: bool,
    enrollment: [u8; 32],
    offered: Vec<String>,
}

impl State {
    pub(super) fn prune_hints(&mut self) {
        self.forwarding.hints.retain(|hint| {
            hint.observed.elapsed() < HINT_LIFETIME && self.neighbors.member(hint.peer)
        });
    }
}

impl Neighborhood {
    pub(super) fn learn_route(
        &self,
        peer: Peer,
        address: ServerAddress,
        direct: bool,
        enrollment: [u8; 32],
        offered: &[LibraryRoute],
    ) {
        let Some(shared) = self.0.upgrade() else {
            return;
        };
        let Ok(mut s) = shared.lock() else { return };
        if s.neighbors.member(peer)
            && address.endpoint_id == peer.endpoint_id
            && address.server_certificate_sha256 == peer.certificate_sha256
            && address.service == SERVICE
        {
            s.prune_hints();
            s.forwarding.hints.retain(|hint| hint.peer != peer);
            if s.forwarding.hints.len() < MAX_PEERS {
                s.forwarding.hints.push(RouteHint {
                    peer,
                    address,
                    observed: Instant::now(),
                    direct,
                    enrollment,
                    offered: offered
                        .iter()
                        .map(|route| route.server_address.identity())
                        .collect(),
                });
            }
        }
    }
}
struct Candidate {
    peer: Peer,
    address: ServerAddress,
    direct: bool,
}

fn has_ip_hint(address: &ServerAddress) -> bool {
    !cfg!(target_arch = "wasm32") && !address.direct_addresses.is_empty()
}

fn candidates(s: &State, exclude: [u8; 32], relays: &[String]) -> Vec<Candidate> {
    let mut routes: Vec<_> = s
        .neighbors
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
            let mut direct = false;
            if let Some(hint) = s
                .forwarding
                .hints
                .iter()
                .find(|hint| hint.peer == p && hint.observed.elapsed() < HINT_LIFETIME)
            {
                let a = &hint.address;
                direct = hint.direct || has_ip_hint(a);
                address.direct_addresses.clone_from(&a.direct_addresses);
                if !a.relay_urls.is_empty() {
                    address.relay_urls.clone_from(&a.relay_urls);
                }
            }
            (!address.relay_urls.is_empty() || !address.direct_addresses.is_empty()).then_some(
                Candidate {
                    peer: p,
                    address,
                    direct,
                },
            )
        })
        .collect();
    // Preserve contact order within each group, including verified neighbors.
    routes.sort_by_key(|p| !p.direct);
    routes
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
// Delay only the fallback dials. A relay is useful for traversal and as a
// last resort, but winning the TLS handshake does not make it a direct path.
const HEAD_START: Duration = Duration::from_millis(450);
const PREFERENCE_WINDOW: Duration = Duration::from_millis(1200);

async fn prefer_direct<T>(
    target: Option<impl Future<Output = Result<T>>>,
    peers: impl Iterator<Item = (bool, impl Future<Output = Result<T>>)>,
    direct: impl Fn(&T) -> bool,
    closed: impl Fn(&T) -> bool,
) -> Result<T> {
    let mut target = target.map(Box::pin);
    let mut peers = peers
        .map(|(hint, f)| (hint, Box::pin(f)))
        .collect::<Vec<_>>();
    let mut deadline = std::pin::pin!(sleep(PREFERENCE_WINDOW));
    let mut fallback = None;
    let mut failure = Error::Network;
    std::future::poll_fn(|cx| {
        if let Some(f) = &mut target
            && let Poll::Ready(result) = f.as_mut().poll(cx)
        {
            target = None;
            match result {
                Ok(channel) => fallback = Some(channel),
                Err(e @ (Error::Network | Error::Timeout | Error::Closed)) => failure = e,
                Err(e) => return Poll::Ready(Err(e)),
            }
        }
        // An established relay can upgrade in place while the peers dial.
        if fallback.as_ref().is_some_and(&closed) {
            fallback = None;
        }
        if fallback.as_ref().is_some_and(&direct) {
            return Poll::Ready(Ok(fallback.take().unwrap()));
        }
        let mut i = 0;
        while i < peers.len() {
            if fallback.is_some() && !peers[i].0 {
                i += 1;
                continue;
            }
            match peers[i].1.as_mut().poll(cx) {
                Poll::Ready(result) => {
                    drop(peers.swap_remove(i));
                    if let Ok(channel) = result
                        && !closed(&channel)
                    {
                        if direct(&channel) {
                            return Poll::Ready(Ok(channel));
                        }
                        fallback.get_or_insert(channel);
                    }
                }
                Poll::Pending => i += 1,
            }
        }
        if fallback.is_some()
            && (!peers.iter().any(|p| p.0) || deadline.as_mut().poll(cx).is_ready())
        {
            return Poll::Ready(Ok(fallback.take().unwrap()));
        }
        if target.is_none() && peers.is_empty() {
            Poll::Ready(Err(std::mem::replace(&mut failure, Error::Network)))
        } else {
            Poll::Pending
        }
    })
    .await
}

async fn delay_target(endpoint: &PqcEndpoint, target: &ServerAddress, peers: &[Candidate]) -> bool {
    if has_ip_hint(target) || !peers.iter().any(|p| p.direct) {
        return false;
    }
    // The descriptor may list only a relay after a successful hole punch.
    let Ok(id) = iroh::EndpointId::from_bytes(&target.endpoint_id) else {
        return false;
    };
    #[cfg(target_arch = "wasm32")]
    if endpoint.lease.rtc().active(id) {
        return false;
    }
    !endpoint.endpoint.remote_info(id).await.is_some_and(|info| {
        info.addrs().any(|a| {
            !a.addr().is_relay() && matches!(a.usage(), iroh::endpoint::TransportAddrUsage::Active)
        })
    })
}

async fn stagger(first: bool, i: usize) {
    let delay =
        Duration::from_millis(150 * i as u64) + if first { Duration::ZERO } else { HEAD_START };
    if !delay.is_zero() {
        sleep(delay).await;
    }
}

async fn onward(
    listener: &PqcEndpoint,
    route: Option<&ServerAddress>,
    peers: &[Candidate],
    nonce: &str,
    goal: &str,
    budget: u8,
) -> Result<Leg> {
    let remaining = usize::from(budget - 1);
    let count = remaining.min(peers.len());
    let peers = &peers[..count];
    let delay = match route {
        Some(r) => delay_target(listener, r, peers).await,
        None => false,
    };
    let target = route.map(|r| async move {
        stagger(!delay, 0).await;
        exit(listener, r).await
    });
    let attempts = peers.iter().enumerate().map(|(i, peer)| {
        // Split the entire remaining search budget between branches.
        let allowance = remaining / count + usize::from(i < remaining % count);
        (peer.direct, async move {
            stagger(route.is_none() || (delay && peer.direct), i).await;
            let mut next = listener.connect_server(&peer.address).await?;
            next.send(&format!("{NEXT}{nonce}/{goal}/{allowance}"))
                .await?;
            if !next.receive::<bool>().await? {
                return Err(Error::Network);
            }
            Ok(Leg::Via(peer.peer, Box::new(next)))
        })
    });
    prefer_direct(
        target,
        attempts,
        |leg| super::super::direct_selected(leg.outer()),
        |leg| leg.outer().close_reason().is_some(),
    )
    .await
}

impl Leg {
    fn outer(&self) -> &iroh::endpoint::Connection {
        match self {
            Self::Exit(outer, _) => outer,
            Self::Via(_, channel) => &channel.outer,
        }
    }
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
    listener.destination(address)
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

    /// The receiver may need its paired device to reach the library before
    /// it has a session. This transient offer is never an exit or a grant.
    pub fn offered_to(&self, target: &ServerAddress, enrollment: [u8; 32]) -> bool {
        let identity = target.identity();
        self.state.upgrade().is_some_and(|s| {
            s.lock().is_ok_and(|s| {
                s.forwarding.hints.iter().any(|hint| {
                    hint.enrollment == enrollment
                        && hint.observed.elapsed() < HINT_LIFETIME
                        && s.neighbors.member(hint.peer)
                        && hint.offered.contains(&identity)
                })
            })
        })
    }

    async fn via(
        &self,
        client: &PqcEndpoint,
        target: &ServerAddress,
        peer: &ServerAddress,
    ) -> Result<PqcConnection> {
        let lease = ForwardAuthorization {
            host: Neighborhood(self.state.clone()),
            peer: Peer {
                endpoint_id: peer.endpoint_id,
                certificate_sha256: peer.server_certificate_sha256,
            },
        };
        let mut hop = self.endpoint.connect_server(peer).await?;
        if !lease.active() {
            return Err(Error::Closed);
        }
        hop.send(&format!("{OPEN}{}", target.identity())).await?;
        if !hop.receive::<bool>().await? {
            return Err(Error::Authentication);
        }
        let Wire::Direct(stream, _) = std::mem::replace(&mut hop.stream, Wire::Handshaking) else {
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
        hop.stream = Wire::Forwarded(Box::new(stream), Instant::now(), lease);
        if client.is_closed() || self.endpoint.is_closed() || hop.is_closed() {
            return Err(Error::Closed);
        }
        Ok(hop)
    }

    fn peers(&self, target: &ServerAddress) -> Vec<Candidate> {
        self.state
            .upgrade()
            .and_then(|s| {
                s.lock()
                    .ok()
                    .map(|s| candidates(&s, target.endpoint_id, &self.relays))
            })
            .unwrap_or_default()
    }

    pub async fn connect(
        &self,
        client: &PqcEndpoint,
        target: &ServerAddress,
    ) -> Result<PqcConnection> {
        // This entry point is exclusively for library traffic. Remote and
        // other services must use their own proof and admission paths.
        if target.service != ACCOUNT {
            return Err(Error::ServiceMismatch);
        }
        if client.is_closed() || self.endpoint.is_closed() {
            return client.connect_server(target).await;
        }
        client.relay_policy.permits(target)?;
        let peers = self.peers(target);
        if peers.is_empty() {
            return client.connect_server(target).await;
        }
        self.race(client, target, &peers).await
    }

    async fn direct_peer(
        &self,
        client: &PqcEndpoint,
        target: &ServerAddress,
    ) -> Option<PqcConnection> {
        let peers = self.peers(target);
        let attempts = peers
            .iter()
            .filter(|p| p.direct)
            .enumerate()
            .map(|(i, peer)| {
                (true, async move {
                    stagger(true, i).await;
                    self.via(client, target, &peer.address).await
                })
            });
        timeout(
            PREFERENCE_WINDOW,
            prefer_direct(
                None::<std::future::Ready<_>>,
                attempts,
                |c| super::super::direct_selected(&c.outer),
                PqcConnection::is_closed,
            ),
        )
        .await
        .ok()?
        .ok()
    }

    async fn race(
        &self,
        client: &PqcEndpoint,
        target: &ServerAddress,
        peers: &[Candidate],
    ) -> Result<PqcConnection> {
        let delay = delay_target(client, target, peers).await;
        let library = async {
            stagger(!delay, 0).await;
            client.connect_server(target).await
        };
        let attempts = peers.iter().enumerate().map(|(i, peer)| {
            (peer.direct, async move {
                stagger(delay && peer.direct, i).await;
                timeout(
                    Duration::from_secs(12),
                    self.via(client, target, &peer.address),
                )
                .await
                .map_err(|_| Error::Timeout)?
            })
        });
        prefer_direct(
            Some(library),
            attempts,
            |c| super::super::direct_selected(&c.outer),
            PqcConnection::is_closed,
        )
        .await
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn direct_and_nested_tls_keep_application_markers_out_of_forwarded_bytes() {
        use crate::library_link::SERVICE;
        use tokio::io::{AsyncWriteExt, copy_bidirectional, duplex};
        use tokio_rustls::TlsAcceptor;

        // Observe only post-handshake bytes, across arbitrary read boundaries.
        async fn observe(
            from: &mut impl Pipe,
            to: &mut impl Pipe,
            received: impl Future<Output = ()>,
            marker: &[u8],
        ) {
            let mut seen = Vec::new();
            let copy = async {
                loop {
                    let start = seen.len();
                    assert_ne!(from.read_buf(&mut seen).await.unwrap(), 0);
                    to.write_all(&seen[start..]).await.unwrap();
                    to.flush().await.unwrap();
                }
            };
            tokio::select! {
                () = received => {},
                () = copy => unreachable!(),
            }
            assert!(seen.len() >= marker.len());
            assert!(!seen.windows(marker.len()).any(|w| w == marker));
        }

        async fn channel(
            client_io: impl Pipe,
            server_io: impl Pipe,
            service: &str,
        ) -> (impl Pipe, impl Pipe) {
            let client = DeviceIdentity::generate().unwrap();
            let server = DeviceIdentity::generate().unwrap();
            let name = rustls::pki_types::ServerName::try_from(tls::SERVER_NAME).unwrap();
            let dial = tls::client(&client, server.certificate_sha256(), service).unwrap();
            let listen = tls::server(&server, service).unwrap();
            let (a, b) = tokio::try_join!(
                TlsConnector::from(dial).connect(name, client_io),
                TlsAcceptor::from(listen).accept(server_io),
            )
            .unwrap();
            tls::check_negotiated(a.get_ref().1, service).unwrap();
            tls::check_negotiated(b.get_ref().1, service).unwrap();
            (a, b)
        }

        async fn exchange(hop: impl Pipe, mut peer: impl Pipe) {
            let (mut exit, destination) = duplex(4096);
            let (mut client, mut server) = tokio::select! {
                pair = channel(hop, destination, ACCOUNT) => pair,
                _ = copy_bidirectional(&mut peer, &mut exit) => panic!("early close"),
            };

            const REQUEST: &[u8] = br#"{"request":"synthetic-viewer-01234567"}"#;
            client.write_u32(REQUEST.len() as u32).await.unwrap();
            client.write_all(REQUEST).await.unwrap();
            client.flush().await.unwrap();
            let receive = async {
                let mut bytes = [0; REQUEST.len()];
                FrameSlot::new(&mut bytes)
                    .unwrap()
                    .fill(&mut server)
                    .await
                    .unwrap();
                assert_eq!(&bytes, REQUEST);
            };
            observe(&mut peer, &mut exit, receive, REQUEST).await;

            let response = b"synthetic-library-response-abcdef";
            write_binary_part(&mut server, Some(response))
                .await
                .unwrap();
            let receive = async {
                let mut bytes = Vec::new();
                assert!(read_binary_part(&mut client, &mut bytes).await.unwrap());
                assert_eq!(bytes, response);
            };
            observe(&mut exit, &mut peer, receive, response).await;
        }

        timeout(Duration::from_secs(5), async {
            // First observe below account TLS, then after a peer terminates hop TLS.
            let (a, b) = duplex(4096);
            exchange(a, b).await;
            let (a, b) = duplex(4096);
            let (hop, peer) = channel(a, b, SERVICE).await;
            exchange(hop, peer).await;
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn binary_records_keep_wire_format_and_reuse_one_response_buffer() {
        use crate::protocol::RESPONSE_CHUNK_BYTES as MAX;
        let full = vec![42; MAX];
        let mut wire = Vec::new();
        write_binary_part(&mut wire, Some(&full)).await.unwrap();
        write_binary_part(&mut wire, Some(&[9])).await.unwrap();
        write_binary_part(&mut wire, None).await.unwrap();
        assert_eq!(&wire[..4], &((MAX + 1) as u32).to_be_bytes());
        assert_eq!(wire[4], 1);
        assert_eq!(&wire[5..5 + MAX], &full);
        assert_eq!(&wire[5 + MAX..], &[0, 0, 0, 2, 1, 9, 0, 0, 0, 1, 0]);
        let mut reader = wire.as_slice();
        let mut buffer = Vec::new();
        assert!(read_binary_part(&mut reader, &mut buffer).await.unwrap());
        assert_eq!(buffer, full);
        let allocation = buffer.as_ptr();
        assert!(read_binary_part(&mut reader, &mut buffer).await.unwrap());
        assert_eq!(buffer, [9]);
        assert_eq!(allocation, buffer.as_ptr());
        assert!(!read_binary_part(&mut reader, &mut buffer).await.unwrap());
        assert!(reader.is_empty());
    }

    #[tokio::test]
    async fn binary_records_reject_invalid_lengths_tags_and_short_reads() {
        for record in [
            &[0, 0, 0, 0][..],
            &[0, 1, 0, 0],
            &[0, 0, 0, 1, 1],
            &[0, 0, 0, 2, 0, 1],
            &[0, 0, 0, 1, 2],
            &[0, 0, 0, 2, 1],
            &[0, 0, 0, 1],
        ] {
            let mut reader = record;
            assert!(
                read_binary_part(&mut reader, &mut Vec::new())
                    .await
                    .is_err()
            );
        }
    }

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
    async fn relay_is_a_backup_for_a_direct_peer_but_not_another_relay() {
        use std::future::ready;
        let selected = |path: &&str| *path != "relay";
        let open = |_: &&str| false;
        let peer = async {
            tokio::task::yield_now().await;
            Ok("peer")
        };
        assert_eq!(
            prefer_direct(
                Some(ready(Ok("relay"))),
                [(true, peer)].into_iter(),
                selected,
                open
            )
            .await
            .unwrap(),
            "peer"
        );
        for (target, hint) in [("library", true), ("relay", false)] {
            let unused = async { panic!("no speculative peer dial needed") };
            assert_eq!(
                prefer_direct(
                    Some(ready(Ok(target))),
                    [(hint, unused)].into_iter(),
                    selected,
                    open
                )
                .await
                .unwrap(),
                target
            );
        }
        let offline = ready(Err(Error::Network));
        assert_eq!(
            prefer_direct(
                Some(ready(Ok("relay"))),
                [(true, offline)].into_iter(),
                selected,
                open
            )
            .await
            .unwrap(),
            "relay"
        );
        assert!(matches!(
            prefer_direct(
                Some(ready(Err(Error::Authentication))),
                [(true, ready(Ok("peer")))].into_iter(),
                selected,
                open
            )
            .await,
            Err(Error::Authentication)
        ));
    }

    #[tokio::test]
    async fn library_network_never_dials_remote_or_accepts_it_as_a_transit_destination() {
        let host = device().await;
        let network = host.network();
        let viewer = PqcEndpoint::client(&DeviceIdentity::generate().unwrap())
            .await
            .unwrap();
        let mut library = host.address().clone();
        library.service = ACCOUNT.into();
        let route =
            LibraryRoute::new(library.clone(), "media".into(), "Test library".into()).unwrap();
        host.routing_libraries(vec![route.clone()]).unwrap();
        for service in [
            "bluefin/screen-linked/1",
            "bluefin/screen-linked/2",
            "bluefin/screen-linked/4",
            "bluefin/screen-linked/5",
            "bluefin/screen/1",
        ] {
            let mut remote = route.clone();
            remote.server_address.service = service.into();
            assert!(!network.knows(&remote.server_address));
            assert!(matches!(
                network.connect(&viewer, &remote.server_address).await,
                Err(Error::ServiceMismatch)
            ));
            assert!(host.routing_libraries(vec![remote]).is_err());
            assert!(network.knows(&library));
        }
    }

    #[tokio::test]
    async fn received_offers_route_only_the_bound_enrollment_and_never_become_transit() {
        let pairing = DeviceIdentity::generate().unwrap();
        let enrollment = DeviceIdentity::generate().unwrap();
        let host = device().await;
        let receiver = LibraryLinkHost::start_scoped(
            &pairing,
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            vec![pin(&host)],
            vec![],
        )
        .await
        .unwrap();
        let library = PqcEndpoint::server(
            &DeviceIdentity::generate().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            ACCOUNT,
        )
        .await
        .unwrap();
        let mut address = library.server_address().unwrap();
        let route =
            LibraryRoute::new(address.clone(), "media".into(), "Test library".into()).unwrap();
        host.routing_libraries(vec![route.clone()]).unwrap();
        host.configure_scoped(
            vec![pin(&receiver)],
            vec![PeerLibraryRoutes {
                peer: pin(&receiver),
                routes: vec![route],
            }],
        )
        .unwrap();
        host.confirmed_devices(&[pin(&receiver)]).unwrap();
        receiver.confirmed_devices(&[pin(&host)]).unwrap();
        let network = receiver.network();
        let key = enrollment.certificate_sha256();
        assert!(!network.offered_to(&address, key));
        exchange_in_network(
            &pairing,
            &enrollment,
            RelayPolicy::direct_only(),
            pin(&host),
            host.address().clone(),
            vec![],
            vec![],
            Some(receiver.neighborhood()),
        )
        .await
        .unwrap();
        assert!(network.offered_to(&address, key));
        assert!(!network.knows(&address));
        assert!(!network.offered_to(&address, pairing.certificate_sha256()));
        let mut substitute = address.clone();
        substitute.server_certificate_sha256 = [3; 32];
        assert!(!network.offered_to(&substitute, key));
        // The original server routes are stale on the receiver. The offering
        // peer has a live route and cannot substitute its own enrollment key.
        address.direct_addresses = vec!["127.0.0.1:1".parse().unwrap()];
        assert!(network.offered_to(&address, key));
        let viewer = PqcEndpoint::client(&enrollment).await.unwrap();
        let (server, client) = timeout(Duration::from_secs(12), async {
            tokio::join!(library.accept(), network.connect(&viewer, &address))
        })
        .await
        .unwrap();
        let server = server.unwrap();
        let client = client.unwrap();
        assert!(client.forwarded());
        assert_eq!(server.peer_device().unwrap().certificate_sha256(), key);
        assert_eq!(server.binding(), client.binding());
        receiver.confirmed_devices(&[]).unwrap();
        receiver.confirmed_devices(&[pin(&host)]).unwrap();
        assert!(!network.offered_to(&address, key));
    }

    #[tokio::test]
    async fn local_withdrawal_closes_the_forwarded_route_and_idle_upgrade_keeps_the_original_pin() {
        let caller = device().await;
        let hop = device().await;
        for (from, to) in [(&caller, &hop), (&hop, &caller)] {
            from.configure_scoped(vec![pin(to)], vec![]).unwrap();
            from.confirmed_devices(&[pin(to)]).unwrap();
            from.neighborhood()
                .learn_route(pin(to), to.address().clone(), true, [0; 32], &[]);
        }
        let library = PqcEndpoint::server(
            &DeviceIdentity::generate().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            ACCOUNT,
        )
        .await
        .unwrap();
        let target = library.server_address().unwrap();
        hop.routing_libraries(vec![
            LibraryRoute::new(target.clone(), "media".into(), "Test library".into()).unwrap(),
        ])
        .unwrap();
        let key = DeviceIdentity::generate().unwrap();
        let viewer = PqcEndpoint::client(&key).await.unwrap();
        let network = caller.network();
        let remote = async {
            let revoked = library.accept().await.unwrap();
            let mut forwarded = library.accept().await.unwrap();
            assert_eq!(forwarded.receive::<u32>().await.unwrap(), 1);
            forwarded.send(&forwarded.binding()).await.unwrap();
            let mut direct = library.accept().await.unwrap();
            assert_eq!(direct.peer_device().unwrap().public_key(), key.public_key());
            assert_eq!(direct.receive::<u32>().await.unwrap(), 2);
            direct.send(&direct.binding()).await.unwrap();
            let _ = direct.receive::<bool>().await;
            drop(revoked);
        };
        let local = async {
            let mut revoked = network.via(&viewer, &target, hop.address()).await.unwrap();
            caller.confirmed_devices(&[]).unwrap();
            assert!(revoked.is_closed());
            assert!(matches!(revoked.send(&0u32).await, Err(Error::Closed)));
            assert!(network.peers(&target).is_empty());
            caller.confirmed_devices(&[pin(&hop)]).unwrap();
            let mut channel = network.via(&viewer, &target, hop.address()).await.unwrap();
            let original = channel.binding();
            let expire = |c: &mut PqcConnection| {
                let Wire::Forwarded(_, at, _) = &mut c.stream else {
                    panic!("expected peer")
                };
                *at -= Duration::from_secs(16);
            };
            let mut unavailable = target.clone();
            unavailable.direct_addresses = vec!["127.0.0.1:1".parse().unwrap()];
            expire(&mut channel);
            channel
                .upgrade_library_path(&viewer, &unavailable, Some(&network))
                .await
                .unwrap();
            assert!(channel.forwarded());
            assert_eq!(original, channel.binding());
            channel.send(&1u32).await.unwrap();
            assert_eq!(channel.receive::<[u8; 32]>().await.unwrap(), original);
            expire(&mut channel);
            channel
                .upgrade_library_path(&viewer, &target, Some(&network))
                .await
                .unwrap();
            assert!(!channel.forwarded());
            assert_ne!(original, channel.binding());
            channel.send(&2u32).await.unwrap();
            assert_eq!(
                channel.receive::<[u8; 32]>().await.unwrap(),
                channel.binding()
            );
            channel.send(&true).await.unwrap();
        };
        timeout(Duration::from_secs(15), async {
            tokio::join!(remote, local);
        })
        .await
        .unwrap();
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
                nodes[i].neighborhood().learn_route(
                    pin(&nodes[j]),
                    nodes[j].address().clone(),
                    true,
                    [0; 32],
                    &[],
                );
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
            let peer = |address: ServerAddress| Candidate {
                peer: Peer {
                    endpoint_id: address.endpoint_id,
                    certificate_sha256: address.server_certificate_sha256,
                },
                address,
                direct: true,
            };
            let mut c = network
                .race(&viewer, &unavailable, &[peer(bad), peer(peers[0].clone())])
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
            let mut next = network
                .race(&viewer, &target, &[peer(peers[0].clone())])
                .await
                .unwrap();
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod exact_frame_tests {
    use super::{Error, FrameSlot};
    use crate::protocol::MAX_FRAME_BYTES;

    #[tokio::test]
    async fn reads_only_the_reserved_frame_and_reuses_space_for_the_tail() {
        let mut input = &[0, 0, 0, 3, 1, 2, 3, 0, 0, 0, 1, 4, 9][..];
        let mut bytes = [0; 3];
        FrameSlot::new(&mut bytes)
            .unwrap()
            .fill(&mut input)
            .await
            .unwrap();
        assert_eq!(bytes, [1, 2, 3]);
        FrameSlot::new(&mut bytes[..1])
            .unwrap()
            .fill(&mut input)
            .await
            .unwrap();
        assert_eq!(bytes, [4, 2, 3]);
        assert_eq!(input, [9]);
    }

    #[tokio::test]
    async fn invalid_lengths_never_consume_the_payload() {
        assert!(matches!(FrameSlot::new(&mut []), Err(Error::TooLarge)));
        assert!(FrameSlot::new(&mut vec![0; MAX_FRAME_BYTES + 1]).is_err());
        for length in [0u32, 1, 3, MAX_FRAME_BYTES as u32 + 1, u32::MAX] {
            let mut input = length.to_be_bytes().to_vec();
            input.extend_from_slice(&[7, 8]);
            let mut wire = input.as_slice();
            let mut bytes = [0; 2];
            assert!(
                FrameSlot::new(&mut bytes)
                    .unwrap()
                    .fill(&mut wire)
                    .await
                    .is_err()
            );
            assert_eq!(wire, [7, 8]);
            assert_eq!(bytes, [0, 0]);
        }
        for bytes in [&[0, 0][..], &[0, 0, 0, 2, 1][..]] {
            assert!(
                FrameSlot::new(&mut [0; 2])
                    .unwrap()
                    .fill(&mut &*bytes)
                    .await
                    .is_err()
            );
        }
    }
}
