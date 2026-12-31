//! Typed signaling for interactive rooms and explicitly selected linked screens.
//! Temporary meetings use ephemeral identity. Linked screens use existing device
//! pins and the installation endpoint, without opening a library session.
use super::*;
#[cfg(all(feature = "native-account", not(target_arch = "wasm32")))]
#[path = "personal_screen.rs"]
pub mod personal;
use crate::resource_grant::{self as grant, Operation, Scope};
use base64_022::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::future::select;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

#[cfg(target_arch = "wasm32")]
use n0_future::time::{Instant, sleep};
#[cfg(not(target_arch = "wasm32"))]
use tokio::time::{Instant, sleep, timeout};
#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> Option<u64> {
    Some(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_millis() as u64,
    )
}
const MAX: usize = 16_384;
pub struct Watch;
pub struct Game;

// Shared by all references to a screen meeting. No path resets this bit.
#[derive(Default)]
pub struct Screen(std::sync::atomic::AtomicBool);

impl Screen {
    fn claim(&self) -> bool {
        !self.0.swap(true, std::sync::atomic::Ordering::AcqRel)
    }
    fn available(&self) -> bool {
        !self.0.load(std::sync::atomic::Ordering::Acquire)
    }
}

// A direction carries one description, with heartbeats before or after it.
#[derive(Default)]
struct Direction {
    described: bool,
}

impl Direction {
    fn accept(&mut self, frame: &[u8]) -> bool {
        if frame == [0] {
            return true;
        }
        if self.described || frame.is_empty() || frame.len() > MAX {
            return false;
        }
        self.described = true;
        true
    }
}

pub struct Meeting<P = Watch> {
    purpose: P,
    prefix: &'static str,
    endpoint: PqcEndpoint,
    remote: Option<ServerAddress>,
    key: Zeroizing<[u8; 32]>,
    media: [u8; 32],
}
pub struct Channel<P = Watch>(PqcConnection, std::marker::PhantomData<P>, Option<std::sync::Arc<std::sync::atomic::AtomicBool>>);

/// A viewer initiates a request. A host can accept only on a pinned, authenticated link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenRole {
    View,
    Share,
}

// The viewer proves ownership first. A host never answers an unverified viewer.
// Failed or out-of-order transitions are terminal, including later retries.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LinkedProofPhase { Fresh, Local, Remote, Ready, Closed }
struct LinkedAuthorization {
    role: ScreenRole,
    phase: LinkedProofPhase,
}
impl LinkedAuthorization {
    fn new(role: ScreenRole) -> Self { Self { role, phase: LinkedProofPhase::Fresh } }
    fn local(&mut self, available: bool) -> bool {
        self.phase = match (available, self.role, self.phase) {
            (true, ScreenRole::View, LinkedProofPhase::Fresh) => LinkedProofPhase::Local,
            (true, ScreenRole::Share, LinkedProofPhase::Remote) => LinkedProofPhase::Ready,
            _ => LinkedProofPhase::Closed,
        };
        self.phase != LinkedProofPhase::Closed
    }
    fn remote(&mut self, valid: bool) -> bool {
        self.phase = match (valid, self.role, self.phase) {
            (true, ScreenRole::Share, LinkedProofPhase::Fresh) => LinkedProofPhase::Remote,
            (true, ScreenRole::View, LinkedProofPhase::Local) => LinkedProofPhase::Ready,
            _ => LinkedProofPhase::Closed,
        };
        self.phase != LinkedProofPhase::Closed
    }
    fn revoke(&mut self) { self.phase = LinkedProofPhase::Closed; }
    fn ready(&self) -> bool { self.phase == LinkedProofPhase::Ready }
}

/// One screen exchange with a previously linked installation. Saved identity
/// pins select the peer but grant neither screen capture nor remote input.
/// The caller must obtain fresh display selection before sending media.
pub struct LinkedScreen {
    // One pending connection belongs to an inbox. Retiring this request
    // must not tear down the listener or the installation's other services.
    incoming: Option<std::sync::Mutex<Option<PendingConnection>>>,
    purpose: Screen,
    endpoint: PqcEndpoint,
    route: crate::device_link_journal::PeerRoute,
    role: ScreenRole,
    closed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for LinkedScreen {
    fn drop(&mut self) { self.closed.store(true, std::sync::atomic::Ordering::Release); }
}

/// One service lease on the existing Connect installation, irrespective of
/// peer count. No discovery, pairing, library grant or OS capability.
pub struct ScreenInbox(PqcEndpoint);

impl ScreenInbox {
    /// Current installation hints for a previously authorized device directory.
    /// These hints convey no screen permission.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn peer_route(&self) -> Result<crate::device_link_journal::PeerRoute> {
        let a = self.0.server_address()?;
        Ok(crate::device_link_journal::PeerRoute {
            peer: crate::device_link::Peer {
                endpoint_id: a.endpoint_id,
                certificate_sha256: a.server_certificate_sha256,
            },
            relay_urls: a.relay_urls,
            direct_addresses: a.direct_addresses,
        })
    }

    pub async fn listen(identity: &DeviceIdentity, relays: Vec<String>) -> Result<Self> {
        #[cfg(not(target_arch = "wasm32"))]
        let endpoint = PqcEndpoint::server(identity, ([0, 0, 0, 0], 0).into(), relays, LinkedScreen::SERVICE).await?;
        #[cfg(target_arch = "wasm32")]
        let endpoint = PqcEndpoint::device_server(identity, relays, LinkedScreen::SERVICE).await?;
        Ok(Self(endpoint))
    }

    /// The outer id only selects a candidate. The caller still has to prove
    /// both certificate pins and both passkey proofs via LinkedScreen::channel.
    pub async fn next(&self, peers: &[crate::device_link::Peer])
        -> Result<(crate::device_link::Peer, LinkedScreen)>
    {
        let pending = self.0.incoming().await?;
        let id = pending.remote_endpoint_id();
        let Some(&peer) = peers.iter().find(|peer| peer.endpoint_id == id && id != self.0.endpoint_id()) else {
            pending.refuse();
            return Err(Error::Authentication);
        };
        let route = crate::device_link_journal::PeerRoute { peer, relay_urls: vec![], direct_addresses: vec![] };
        route.validate()?;
        Ok((peer, LinkedScreen {
            incoming: Some(std::sync::Mutex::new(Some(pending))),
            purpose: Screen::default(),
            endpoint: self.0.clone(),
            route,
            role: ScreenRole::Share,
            closed: Default::default(),
        }))
    }

    pub async fn close(&self) { self.0.close().await; }
}

impl LinkedScreen {
    const SERVICE: &'static str = "bluefin/screen-linked/5";

    pub async fn open(
        identity: &DeviceIdentity,
        relays: Vec<String>,
        route: crate::device_link_journal::PeerRoute,
        role: ScreenRole,
    ) -> Result<Self> {
        route.validate()?;
        let policy = RelayPolicy::allowlist(relays.clone())?;
        let endpoint = match role {
            ScreenRole::Share => ScreenInbox::listen(identity, relays).await?.0,
            ScreenRole::View => {
                // Do not guess a route for a remembered but unreachable pin.
                route.address(Self::SERVICE)?;
                #[cfg(not(target_arch = "wasm32"))]
                let endpoint = PqcEndpoint::client_with_policy(identity, policy).await?;
                #[cfg(target_arch = "wasm32")]
                let endpoint = PqcEndpoint::device_client_with_policy(identity, policy).await?;
                endpoint
            }
        };
        if endpoint.endpoint_id() == route.peer.endpoint_id {
            endpoint.close().await;
            return Err(Error::Authentication);
        }
        Ok(Self { incoming: None, purpose: Screen::default(), endpoint, route, role, closed: Default::default() })
    }

    /// Claim synchronously even when the returned future is dropped unpolled.
    /// The callback computes a domain-specific HMAC with the unlocked personal
    /// passkey's nonextractable Remote key. It must return None once locked.
    /// This transport never receives a passkey or PRF secret.
    pub fn channel<'a, F, Fut>(&'a self, prove: F)
        -> impl Future<Output = Result<ProtectedScreen>> + 'a
    where
        F: Fn(Vec<u8>) -> Fut + 'a,
        Fut: Future<Output = Option<[u8; 32]>> + 'a,
    {
        self.channel_with_deadline(prove, false)
    }

    /// The local prover returns a MAC for its role and only a SHA-256
    /// commitment to the opposite role. Never export the peer response.
    /// Two serial, user-verified browser assertions can take longer than an
    /// unlocked native provider. This bounds admission only, never playback.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn interactive_channel<'a, F, Fut>(&'a self, prove: F)
        -> impl Future<Output = Result<ProtectedScreen>> + 'a
    where
        F: Fn(Vec<u8>) -> Fut + 'a,
        Fut: Future<Output = Option<[u8; 32]>> + 'a,
    {
        self.channel_with_deadline(prove, true)
    }

    fn channel_with_deadline<'a, F, Fut>(&'a self, prove: F, interactive: bool)
        -> impl Future<Output = Result<ProtectedScreen>> + 'a
    where
        F: Fn(Vec<u8>) -> Fut + 'a,
        Fut: Future<Output = Option<[u8; 32]>> + 'a,
    {
        let claimed = self.purpose.claim();
        async move {
            if !claimed || self.endpoint.is_closed() || self.closed.load(std::sync::atomic::Ordering::Acquire) {
                return Err(Error::Closed);
            }
            timeout(Duration::from_secs(if interactive { 150 } else { 20 }), self.establish(&prove, interactive))
                .await.map_err(|_| Error::Timeout)?
        }
    }

    pub async fn close(&self) {
        self.closed.store(true, std::sync::atomic::Ordering::Release);
        self.purpose.claim();
        if let Some(slot) = &self.incoming {
            if let Ok(mut slot) = slot.lock() {
                if let Some(pending) = slot.take() { pending.refuse(); }
            }
        } else {
            self.endpoint.close().await;
        }
    }

    fn proof_context(&self, binding: [u8; 32], role: ScreenRole) -> Vec<u8> {
        let local = self.endpoint.endpoint_id();
        let peer = self.route.peer.endpoint_id;
        let (viewer, sharer) = match self.role {
            ScreenRole::View => (local, peer),
            ScreenRole::Share => (peer, local),
        };
        [b"Bluefin linked screen personal passkey v5\0".as_slice(),
         &[match role { ScreenRole::View => 0, ScreenRole::Share => 1 }],
         &viewer, &sharer, &binding].concat()
    }

    async fn pinned_channel(&self) -> Result<PqcConnection> {
        let connection = match self.role {
            ScreenRole::View => self.endpoint.connect_server(&self.route.address(Self::SERVICE)?).await?,
            ScreenRole::Share => {
                let pending = match &self.incoming {
                    Some(slot) => slot.lock().map_err(|_| Error::Closed)?.take().ok_or(Error::Closed)?,
                    None => self.endpoint.incoming().await?,
                };
                if pending.remote_endpoint_id() != self.route.peer.endpoint_id {
                    pending.refuse();
                    return Err(Error::Authentication);
                }
                let mut connection = pending.authenticate().await?;
                if connection.peer_device().map(|peer| peer.certificate_sha256())
                    != Some(self.route.peer.certificate_sha256)
                {
                    connection.abort();
                    return Err(Error::Authentication);
                }
                connection
            }
        };
        Ok(connection)
    }

    async fn establish<F, Fut>(&self, prove: &F, interactive: bool) -> Result<ProtectedScreen>
    where
        F: Fn(Vec<u8>) -> Fut,
        Fut: Future<Output = Option<[u8; 32]>>,
    {
        let mut connection = self.pinned_channel().await?;
        // Only a pinned native peer can enter the interactive path.
        // A web build never requests an interactive receive deadline.
        macro_rules! receive_proof {
            () => {{
                #[cfg(not(target_arch = "wasm32"))]
                let result = if interactive {
                    connection.receive_before(Duration::from_secs(72)).await
                } else {
                    connection.receive_frame().await
                };
                #[cfg(target_arch = "wasm32")]
                let result = connection.receive_frame().await;
                let mut data = Zeroizing::new(result?);
                if data.len() != 32 { return Err(Error::Authentication); }
                if interactive {
                    use sha2::{Digest, Sha256};
                    let commitment = Sha256::digest(data.as_slice());
                    data.copy_from_slice(&commitment);
                }
                data
            }};
        }
        let binding = connection.binding();
        let mut authorization = LinkedAuthorization::new(self.role);
        // Distinct fixed-length role and installation context prevents a Share
        // response from serving as a View request. The host discloses no
        // personal-key proof until the viewer has authenticated.
        let authenticated = async {
            match self.role {
                ScreenRole::View => {
                    let proof = prove(self.proof_context(binding, ScreenRole::View)).await;
                    if !authorization.local(proof.is_some()) { return Err(Error::Authentication); }
                    let proof = Zeroizing::new(proof.ok_or(Error::Authentication)?);
                    connection.send_frame(proof.as_slice()).await?;
                    let received = receive_proof!();
                    let expected = Zeroizing::new(prove(self.proof_context(binding, ScreenRole::Share)).await.ok_or(Error::Authentication)?);
                    if !authorization.remote(bool::from(expected.as_slice().ct_eq(received.as_slice()))) {
                        return Err(Error::Authentication);
                    }
                }
                ScreenRole::Share => {
                    let received = receive_proof!();
                    let expected = Zeroizing::new(prove(self.proof_context(binding, ScreenRole::View)).await.ok_or(Error::Authentication)?);
                    if !authorization.remote(bool::from(expected.as_slice().ct_eq(received.as_slice()))) {
                        return Err(Error::Authentication);
                    }
                    let proof = prove(self.proof_context(binding, ScreenRole::Share)).await;
                    if !authorization.local(proof.is_some()) { return Err(Error::Authentication); }
                    let proof = Zeroizing::new(proof.ok_or(Error::Authentication)?);
                    connection.send_frame(proof.as_slice()).await?;
                }
            }
            Ok(())
        }.await;
        if let Err(error) = authenticated {
            authorization.revoke();
            connection.abort();
            return Err(error);
        }
        if !authorization.ready() || self.closed.load(std::sync::atomic::Ordering::Acquire) {
            authorization.revoke();
            connection.abort();
            return Err(Error::Authentication);
        }
        let permission = ScreenProof::new(self, &connection)?;
        Ok(ProtectedScreen(connection, self.role, self.closed.clone(), permission))
    }
}

// Only mutual personal authentication can produce this type. Temporary meetings cannot.
pub struct ProtectedScreen(
    PqcConnection,
    ScreenRole,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
    ScreenProof,
);

/// Host approvals are signed once per choice. A relay or a viewer cannot
/// transplant a display grant into another channel, role, device or service.
struct ScreenProof {
    host: [u8; 32],
    viewer: [u8; 32],
    binding: [u8; 32],
    signer: Option<DeviceIdentity>,
    host_key: Vec<u8>,
    #[cfg(all(feature = "native-account", not(target_arch = "wasm32")))]
    lease: Option<personal::Lease>,
}
impl ScreenProof {
    fn new(link: &LinkedScreen, connection: &PqcConnection) -> Result<Self> {
        let local = link.endpoint.endpoint_id();
        let remote = link.route.peer.endpoint_id;
        let binding = connection.binding();
        match link.role {
            ScreenRole::Share => Ok(Self {
                host: local, viewer: remote, binding,
                signer: Some(link.endpoint.identity.clone()), host_key: vec![],
                #[cfg(all(feature = "native-account", not(target_arch = "wasm32")))]
                lease: None,
            }),
            ScreenRole::View => {
                let library_link::forward::Wire::Direct(stream, _) = &connection.stream else {
                    return Err(Error::Authentication);
                };
                let cert = stream.get_ref().1.peer_certificates()
                    .and_then(|certs| certs.first()).ok_or(Error::Authentication)?;
                let host_key = tls::certificate_key(cert).map_err(|_| Error::Authentication)?;
                Ok(Self { host: remote, viewer: local, binding, signer: None, host_key,
                    #[cfg(all(feature = "native-account", not(target_arch = "wasm32")))]
                    lease: None,
                })
            }
        }
    }

    fn permitted(&self, frame: &[u8]) -> bool {
        #[cfg(all(feature = "native-account", not(target_arch = "wasm32")))]
        if let Some(lease) = &self.lease {
            return lease.permits(frame);
        }
        let _ = frame;
        true
    }

    fn message(&self, grant: &[u8]) -> Vec<u8> {
        [b"bluefin/screen-linked/5/permission\0".as_slice(), &self.host, &self.viewer,
         &self.binding, grant].concat()
    }

    fn seal(&self, bytes: &mut Vec<u8>) -> Result<()> {
        if matches!(bytes.first(), Some(1 | 10)) {
            let proof = self.signer.as_ref().ok_or(Error::Authentication)?
                .sign_hybrid(&self.message(bytes))?;
            bytes.extend_from_slice(&proof);
        }
        Ok(())
    }

    fn open<'a>(&self, bytes: &'a [u8]) -> Result<&'a [u8]> {
        if !matches!(bytes.first(), Some(1 | 10)) { return Ok(bytes); }
        if self.signer.is_some() || bytes.len() != 2 + identity::HYBRID_BYTES {
            return Err(Error::Authentication);
        }
        let (grant, proof) = bytes.split_at(2);
        identity::verify_hybrid(&self.host, &self.host_key, &self.message(grant), proof)?;
        Ok(grant)
    }
}

/// A device description has no authority. Only a mutually verified channel
/// can carry it. No address, local username or machine hostname is exchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ScreenIntent {
    Identify = 0,
    Controls = 1,
    Preview = 2,
}

impl ScreenIntent {
    fn decode([intent, platform]: [u8; 2]) -> Option<(Self, u8)> {
        if !(1..=9).contains(&platform) { return None; }
        let intent = match intent {
            0 => Self::Identify, 1 => Self::Controls, 2 => Self::Preview,
            _ => return None,
        };
        Some((intent, platform))
    }
}

const VIDEO_LIMIT: usize = 2 * 1024 * 1024;
const INPUT_LIMIT: usize = 6;

/// App-scoped actions are independent of desktop input. No keys, text,
/// arbitrary destinations, library operations or OS handles cross this API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum AppCommand {
    Home = 1,
    Movies = 2,
    Series = 3,
    Music = 4,
    Playback = 5,
}

impl AppCommand {
    pub fn decode(code: u8) -> Option<Self> {
        Some(match code {
            1 => Self::Home,
            2 => Self::Movies,
            3 => Self::Series,
            4 => Self::Music,
            5 => Self::Playback,
            _ => return None,
        })
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct MediaGrant {
    app: u8,
    flags: Option<u8>,
    picture: bool,
}

impl MediaGrant {
    fn allows<O: Operation>(&self) -> bool {
        match O::SCOPE {
            Scope::AppControl => self.flags.is_none() && self.app & 1 != 0,
            Scope::AppPreview => self.flags.is_none() && self.app & 2 != 0,
            Scope::RemoteView => self.flags.is_some(),
            Scope::RemoteInput => self.picture && self.flags.is_some_and(|flags| flags & 1 != 0),
            Scope::RemoteAudio => self.flags.is_some_and(|flags| flags & 2 != 0),
            // No clipboard, files, administration, or inherited future rights.
            _ => false,
        }
    }

    // One ordered, full-duplex TLS stream. No screen or OS input precedes the
    // sharer's single grant. Either end treats a grammar violation as terminal.
    fn accept(&mut self, from: ScreenRole, bytes: &[u8]) -> bool {
        use ScreenRole::{Share, View};
        match (from, bytes) {
            (_, [0]) => true,
            // Authentication alone enables no app commands or preview.
            (Share, [10, bit @ (1 | 2)]) if self.flags.is_none() && self.app & bit == 0 => {
                self.app |= bit;
                true
            }
            (View, [6, code]) | (Share, [7 | 8, code]) =>
                self.allows::<grant::AppControl>() && AppCommand::decode(*code).is_some(),
            (Share, [1, flags @ 0..=3]) if self.flags.is_none() => {
                // Never let an app picture unlock the desktop input path.
                self.picture = false;
                self.flags = Some(*flags);
                true
            }
            // A renderer may acknowledge decoding without receiving input authority.
            // Receipts replenish only codec capacity. They cannot reach the OS adapter.
            (View, [5, 2]) => self.flags.is_some() && self.picture,
            // A final app receipt may cross a desktop grant in flight.
            (View, [5, 9]) => self.app & 2 != 0 && (self.flags.is_some() || self.picture),
            (View, [5, 3]) => self.allows::<grant::RemoteAudio>(),
            (View, [4, action @ ..]) => {
                self.allows::<grant::RemoteInput>()
                    && matches!(action, [0 | 1] | [2 | 3, _, _] | [4, _, _, _, _] | [5, _])
            }
            (Share, [3, 1 | 2, ..]) => self.allows::<grant::RemoteAudio>()
                && (11..=4096).contains(&bytes.len()),
            (Share, [kind @ (2 | 9), key @ 0..=1, ..])
                if ((*kind == 2 && self.allows::<grant::RemoteView>())
                    || (*kind == 9 && self.allows::<grant::AppPreview>()))
                && (13..=VIDEO_LIMIT).contains(&bytes.len()) => {
                let vp8 = &bytes[10..];
                if *key == 0 {
                    return self.picture && vp8[0] & 1 == 1;
                }
                if vp8.len() < 10 || vp8[0] & 1 != 0 || vp8[3..6] != [0x9d, 0x01, 0x2a] {
                    return false;
                }
                let width = u16::from_le_bytes([vp8[6], vp8[7]]) & 0x3fff;
                let height = u16::from_le_bytes([vp8[8], vp8[9]]) & 0x3fff;
                if !(1..=4096).contains(&width) || !(1..=4096).contains(&height)
                    || u32::from(width) * u32::from(height) > 4096 * 2304 {
                    return false;
                }
                self.picture = true;
                true
            }
            _ => false,
        }
    }
}

#[derive(Default)]
struct MediaBudget {
    start: u64,
    messages: u32,
    bytes: usize,
}

impl MediaBudget {
    fn admit(&mut self, from: ScreenRole, size: usize) -> bool {
        let now = now_ms().unwrap_or(0);
        if now == 0 { return false; }
        if now.saturating_sub(self.start) >= 1000 {
            *self = Self { start: now, ..Self::default() };
        }
        let (limit, per_second) = match from {
            ScreenRole::View => (INPUT_LIMIT, 512),
            ScreenRole::Share => (VIDEO_LIMIT, 256),
        };
        if size == 0 || size > limit || self.messages >= per_second
            || self.bytes + size > 16 * 1024 * 1024 {
            return false;
        }
        self.messages += 1;
        self.bytes += size;
        true
    }
}

// Batch small messages to avoid an executor wake for every audio packet.
// With less than one slice carried over and at most one further slice
// before yielding, even an always-ready half handles at most 64 KiB of
// payload and four complete frames before the other half gets a poll.
const MEDIA_SLICE: usize = 32 * 1024;

#[derive(Default)]
struct MediaTurn {
    frames: u8,
    bytes: usize,
}

impl MediaTurn {
    async fn finish(&mut self, bytes: usize) {
        self.frames += 1;
        self.bytes += bytes;
        if self.frames == 4 || self.bytes >= MEDIA_SLICE {
            *self = Self::default();
            tokio::task::yield_now().await;
        }
    }
}

// A large picture keeps one length, one deadline and one final flush.
async fn read_screen_body(
    rx: &mut (impl tokio::io::AsyncRead + Unpin),
    buf: &mut [u8],
) -> std::io::Result<()> {
    for (i, chunk) in buf.chunks_mut(MEDIA_SLICE).enumerate() {
        if i != 0 {
            tokio::task::yield_now().await;
        }
        rx.read_exact(chunk).await?;
    }
    Ok(())
}

use crate::framing::write_prefixed;

async fn write_screen_frame(
    tx: &mut (impl tokio::io::AsyncWrite + Unpin),
    frame: &[u8],
    active: impl Fn() -> bool,
) -> std::io::Result<()> {
    let len = u32::try_from(frame.len()).map_err(|_| std::io::ErrorKind::InvalidInput)?;
    let (first, rest) = frame.split_at(frame.len().min(MEDIA_SLICE));
    write_prefixed(tx, &len.to_be_bytes(), first).await?;
    for chunk in rest.chunks(MEDIA_SLICE) {
        tokio::task::yield_now().await;
        if !active() {
            return Err(std::io::ErrorKind::ConnectionAborted.into());
        }
        tx.write_all(chunk).await?;
    }
    tx.flush().await
}

impl ProtectedScreen {
    /// The viewer selects the request, the host may only echo its type.
    /// Discovery consumes the channel and cannot return a streaming handle.
    pub async fn introduce(mut self, platform: u8, request: Option<ScreenIntent>)
        -> Option<(u8, Option<(ScreenIntent, Self)>)>
    {
        use std::sync::atomic::Ordering;
        if !self.3.permitted(&[]) || self.2.load(Ordering::Acquire) || !(1..=9).contains(&platform) { return None; }
        let io = self.0.stream.io();
        let exchange = async {
            let mut hello = [0; 2];
            match (self.1, request) {
                (ScreenRole::View, Some(intent)) => {
                    io.write_all(&[intent as u8, platform]).await.ok()?;
                    io.flush().await.ok()?;
                    io.read_exact(&mut hello).await.ok()?;
                    let (reply, peer) = ScreenIntent::decode(hello)?;
                    if reply != intent { return None; }
                    Some((intent, peer))
                }
                (ScreenRole::Share, None) => {
                    io.read_exact(&mut hello).await.ok()?;
                    let (intent, peer) = ScreenIntent::decode(hello)?;
                    io.write_all(&[intent as u8, platform]).await.ok()?;
                    io.flush().await.ok()?;
                    Some((intent, peer))
                }
                _ => None,
            }
        };
        let (intent, peer) = timeout(Duration::from_secs(4), exchange).await.ok()??;
        // Dropping a protected stream can discard the final QUIC write.
        // Use the normal Connect drain before retiring a discovery reply.
        if intent == ScreenIntent::Identify && self.1 == ScreenRole::Share {
            timeout(Duration::from_secs(2), self.0.close()).await.ok()?;
        }
        if !self.3.permitted(&[]) || self.2.load(Ordering::Acquire) { return None; }
        Some((peer, match intent {
            ScreenIntent::Identify => None,
            ScreenIntent::Controls | ScreenIntent::Preview => Some((intent, self)),
        }))
    }

    pub async fn run_screen(
        self,
        send: impl FnMut() -> Option<Vec<u8>>,
        receive: impl FnMut(&[u8]) -> bool,
        wake: std::sync::Arc<tokio::sync::Notify>,
    ) {
        let mut state = MediaGrant::default();
        self.run_frames(send, receive, wake, move |role, bytes| state.accept(role, bytes)).await
    }

    async fn run_frames(
        mut self,
        mut send: impl FnMut() -> Option<Vec<u8>>,
        mut receive: impl FnMut(&[u8]) -> bool,
        wake: std::sync::Arc<tokio::sync::Notify>,
        policy: impl FnMut(ScreenRole, &[u8]) -> bool,
    ) {
        let local = self.1;
        let peer = match local {
            ScreenRole::Share => ScreenRole::View,
            ScreenRole::View => ScreenRole::Share,
        };
        let revoked = self.2.clone();
        let active = || !revoked.load(std::sync::atomic::Ordering::Acquire);
        let grant = std::sync::Mutex::new(policy);
        let accept = |role, frame: &[u8]| {
            self.3.permitted(frame) && active() && grant.lock().is_ok_and(|mut g| g(role, frame))
        };
        let (mut rx, mut tx) = tokio::io::split(self.0.stream.io());
        let read = async {
            let mut buf = Vec::new();
            let mut budget = MediaBudget::default();
            let mut turn = MediaTurn::default();
            while active() {
                let Ok(Ok(len)) = timeout(Duration::from_secs(5), rx.read_u32()).await else { break };
                let len = len as usize;
                if !budget.admit(peer, len) { break; }
                buf.resize(len, 0);
                let body = read_screen_body(&mut rx, &mut buf);
                if !matches!(timeout(Duration::from_secs(3), body).await, Ok(Ok(()))) { break; }
                let Ok(frame) = self.3.open(&buf) else { break };
                if !accept(peer, frame) || !receive(frame) { break; }
                turn.finish(len).await;
            }
        };
        let write = async {
            let mut budget = MediaBudget::default();
            let mut turn = MediaTurn::default();
            while active() {
                let Some(mut bytes) = send() else { break };
                if bytes.is_empty() {
                    // Repeated empty notifications also consume a turn.
                    turn.finish(0).await;
                    let notified = wake.notified();
                    let heartbeat = sleep(Duration::from_secs(1));
                    futures_util::pin_mut!(notified, heartbeat);
                    if matches!(select(notified, heartbeat).await, futures_util::future::Either::Left(_)) {
                        continue;
                    }
                    bytes.push(0);
                }
                if !accept(local, &bytes) || self.3.seal(&mut bytes).is_err()
                    || !budget.admit(local, bytes.len()) || !active() { break; }
                let frame = write_screen_frame(&mut tx, &bytes, active);
                let sent = timeout(Duration::from_secs(3), frame).await;
                if !matches!(sent, Ok(Ok(()))) {
                    break;
                }
                turn.finish(bytes.len()).await;
            }
        };
        futures_util::pin_mut!(read, write);
        // A healthy call lives only while both authenticated directions and
        // the owner's grant remain active. Keep the per-operation deadlines.
        let _ = select(read, write).await;
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "native_avc.rs"]
pub mod native_avc;

enum Schedule {
    Poll,
    Screen(std::sync::Arc<tokio::sync::Notify>),
    Game(std::sync::Arc<tokio::sync::Notify>),
}

// One spare send lets an input follow an idle heartbeat, or a release
// follow a press, without a timer tick. Each send still costs 4 ms at
// sustained load. Idle time can never accumulate a larger burst.
struct GamePacer(Instant);

impl GamePacer {
    const INTERVAL: Duration = Duration::from_millis(4);

    fn sent(&mut self, now: Instant) {
        self.0 = self.0.max(now) + Self::INTERVAL;
    }

    fn delay(&self, now: Instant) -> Duration {
        self.0.saturating_duration_since(now + Self::INTERVAL)
    }

    async fn pace(&mut self) {
        self.sent(Instant::now());
        loop {
            let delay = self.delay(Instant::now());
            if delay.is_zero() {
                break;
            }
            // Browser timers use whole milliseconds and can fire early.
            sleep(Duration::from_millis(delay.as_nanos().div_ceil(1_000_000) as u64)).await;
        }
    }
}

impl Meeting<Screen> {
    /// A single-use screen signaling invite grants no library or input access.
    pub async fn screen(relays: Vec<String>, code: Option<&str>) -> Result<Self> {
        Self::new(
            Screen::default(),
            relays,
            code,
            "display",
            "bfs1-",
            "bluefin/screen/1",
            b"bluefin/screen/signal/1",
        )
        .await
    }

    pub fn invitation(&self) -> Option<String> {
        if !self.purpose.available() {
            return None;
        }
        self.code()
    }

    /// Claim before returning the future, including when it is never polled.
    /// Dropping it cancels the exchange, but leaves close() available.
    pub fn channel(&self) -> impl Future<Output = Result<Channel<Screen>>> + '_ {
        let claimed = self.purpose.claim();
        async move {
            if !claimed {
                return Err(Error::Closed);
            }
            self.establish().await
        }
    }
}

impl Meeting<Game> {
    pub fn invitation(&self) -> Option<String> {
        self.code()
    }
    pub async fn channel(&self) -> Result<Channel<Game>> {
        self.establish().await
    }
    pub async fn game(relays: Vec<String>, code: Option<&str>) -> Result<Self> {
        Self::new(
            Game,
            relays,
            code,
            "controls",
            "bfg1-",
            "bluefin/game/1",
            b"bluefin/game/controls/1",
        )
        .await
    }
}

impl Meeting<Watch> {
    pub fn invitation(&self) -> Option<String> {
        self.code()
    }
    pub async fn channel(&self) -> Result<Channel<Watch>> {
        self.establish().await
    }
    #[cfg(any(target_arch = "wasm32", test))]
    pub async fn open(relays: Vec<String>, code: Option<&str>, media: &str) -> Result<Self> {
        Self::new(
            Watch,
            relays,
            code,
            media,
            "bfw1-",
            "bluefin/watch/1",
            b"bluefin/watch/media/1",
        )
        .await
    }
}

impl<P> Meeting<P> {
    async fn new(
        purpose: P,
        relays: Vec<String>,
        code: Option<&str>,
        media: &str,
        prefix: &'static str,
        service: &str,
        domain: &[u8],
    ) -> Result<Self> {
        let identity = DeviceIdentity::generate()?;
        let mut key = Zeroizing::new([0; 32]);
        let (endpoint, remote) = if let Some(text) = code {
            let text = text
                .trim()
                .strip_prefix(prefix)
                .filter(|v| v.len() == 128)
                .ok_or(Error::InvalidCode)?;
            let bytes = Zeroizing::new(
                URL_SAFE_NO_PAD
                    .decode(text)
                    .map_err(|_| Error::InvalidCode)?,
            );
            if bytes.len() != 96 {
                return Err(Error::InvalidCode);
            }
            key.copy_from_slice(&bytes[64..]);
            let remote = ServerAddress {
                endpoint_id: bytes[..32].try_into().map_err(|_| Error::InvalidCode)?,
                server_certificate_sha256: bytes[32..64]
                    .try_into()
                    .map_err(|_| Error::InvalidCode)?,
                service: service.into(),
                relay_urls: relays.clone(),
                direct_addresses: Vec::new(),
            };
            remote.validate().map_err(|_| Error::InvalidCode)?;
            (
                PqcEndpoint::client_with_policy(&identity, RelayPolicy::allowlist(relays)?).await?,
                Some(remote),
            )
        } else {
            getrandom::fill(&mut *key).map_err(|_| Error::Randomness)?;
            #[cfg(not(target_arch = "wasm32"))]
            let ep =
                PqcEndpoint::server(&identity, ([0, 0, 0, 0], 0).into(), relays, service).await?;
            #[cfg(target_arch = "wasm32")]
            let ep = PqcEndpoint::device_server(&identity, relays, service).await?;
            ep.ready_peer_address().await?;
            (ep, None)
        };
        let media = Sha256::new()
            .chain_update(domain)
            .chain_update(&*key)
            .chain_update(media.as_bytes())
            .finalize()
            .into();
        Ok(Self {
            purpose,
            prefix,
            endpoint,
            remote,
            key,
            media,
        })
    }
    fn code(&self) -> Option<String> {
        if self.remote.is_some() || self.is_closed() {
            return None;
        }
        let mut bytes = Zeroizing::new([0u8; 96]);
        bytes[..32].copy_from_slice(&self.endpoint.endpoint_id());
        bytes[32..64].copy_from_slice(&self.endpoint.certificate_sha256());
        bytes[64..].copy_from_slice(&*self.key);
        Some(format!(
            "{}{}",
            self.prefix,
            URL_SAFE_NO_PAD.encode(&*bytes)
        ))
    }
    pub fn is_closed(&self) -> bool {
        self.endpoint.is_closed()
    }
    pub async fn close(&self) {
        self.endpoint.close().await
    }
    async fn establish(&self) -> Result<Channel<P>> {
        // The guest sends the bearer secret only after pinning the host.
        // Never send titles, URLs, paths or any device/profile information.
        let mut channel = if let Some(peer) = &self.remote {
            self.endpoint.connect_server(peer).await?
        } else {
            self.endpoint.incoming().await?.authenticate().await?
        };
        let proof = Zeroizing::new([self.key.as_slice(), &self.media].concat());
        if self.remote.is_some() {
            channel.send_frame(&proof).await?;
            if channel.receive_frame().await? != [1] {
                return Err(Error::InvalidMessage);
            }
        } else {
            let bytes = Zeroizing::new(
                timeout(Duration::from_secs(5), channel.receive_frame())
                    .await
                    .map_err(|_| Error::Timeout)??,
            );
            if !bool::from(proof.as_slice().ct_eq(bytes.as_slice())) {
                return Err(Error::Authentication);
            }
            channel.send_frame(&[1]).await?;
        }
        Ok(Channel(channel, std::marker::PhantomData, None))
    }
}

impl Channel<Watch> {
    /// Independent reads and writes avoid making each voice packet wait
    /// for a round trip. Closing either half releases the whole channel.
    pub async fn run(
        self,
        send: impl FnMut() -> Option<(Vec<u8>, u64)>,
        receive: impl FnMut(&[u8]) -> bool,
    ) {
        self.run_inner(send, receive, Schedule::Poll).await
    }
}

impl Channel<Screen> {
    /// A completed WebRTC description can arrive just after a heartbeat.
    /// Wake the writer immediately, keeping the full SDP size and rate limits.
    pub async fn run_screen(
        self,
        mut send: impl FnMut() -> Option<Vec<u8>>,
        mut receive: impl FnMut(&[u8]) -> bool,
        wake: std::sync::Arc<tokio::sync::Notify>,
    ) {
        let mut outbound = Direction::default();
        let mut inbound = Direction::default();
        self.run_inner(
            || {
                send()
                    .filter(|frame| outbound.accept(frame))
                    .map(|frame| (frame, 1000))
            },
            |frame| inbound.accept(frame) && receive(frame),
            Schedule::Screen(wake),
        )
        .await
    }
}

impl Channel<Game> {
    /// Game-only bounded event-driven exchange. Producers retain their latest
    /// state and notify after replacing it, rather than queueing obsolete frames.
    pub async fn run_game(
        self,
        mut send: impl FnMut() -> Option<Vec<u8>>,
        receive: impl FnMut(&[u8]) -> bool,
        wake: std::sync::Arc<tokio::sync::Notify>,
    ) {
        self.run_inner(
            || send().map(|frame| (frame, 1000)),
            receive,
            Schedule::Game(wake),
        )
        .await
    }
}

impl<P> Channel<P> {
    async fn run_inner(
        mut self,
        mut send: impl FnMut() -> Option<(Vec<u8>, u64)>,
        mut receive: impl FnMut(&[u8]) -> bool,
        schedule: Schedule,
    ) {
        let (max, rate) = match schedule {
            Schedule::Game(_) => (2048, 256),
            Schedule::Poll | Schedule::Screen(_) => (MAX, 80),
        };
        let revoked = self.2.clone();
        let active = || revoked.as_ref().is_none_or(|state| !state.load(std::sync::atomic::Ordering::Acquire));
        let (mut rx, mut tx) = tokio::io::split(self.0.stream.io());
        let read = async {
            let mut buf = vec![0u8; max];
            let mut start = now_ms().unwrap_or(0);
            let mut frames = 0;
            loop {
                let Ok(Ok(n)) = timeout(Duration::from_secs(12), rx.read_u16()).await else {
                    break;
                };
                let n = n as usize;
                if n == 0 || n > max {
                    break;
                }
                if !matches!(
                    timeout(Duration::from_secs(5), rx.read_exact(&mut buf[..n])).await,
                    Ok(Ok(_))
                ) {
                    break;
                }
                let now = now_ms().unwrap_or(0);
                if now.saturating_sub(start) >= 1000 {
                    start = now;
                    frames = 0
                }
                frames += 1;
                if frames > rate || !active() || !receive(&buf[..n]) {
                    break;
                }
                // A ready backlog must not hide a pending control or reply.
                tokio::task::yield_now().await;
            }
        };
        let write = async {
            let mut game = GamePacer(Instant::now());
            while active() {
                let Some((bytes, delay)) = send() else { break; };
                if bytes.is_empty() || bytes.len() > max {
                    break;
                }
                if !matches!(
                    timeout(Duration::from_secs(5), async {
                        write_prefixed(&mut tx, &(bytes.len() as u16).to_be_bytes(), &bytes).await?;
                        tx.flush().await
                    })
                    .await,
                    Ok(Ok(()))
                ) {
                    break;
                }
                let wake = match &schedule {
                    Schedule::Poll => {
                        sleep(Duration::from_millis(delay.clamp(25, 500))).await;
                        continue;
                    }
                    Schedule::Game(wake) => {
                        // Notify retains one permit while the sender is paced.
                        game.pace().await;
                        wake
                    }
                    Schedule::Screen(wake) => {
                        tokio::task::yield_now().await;
                        wake
                    }
                };
                let notified = wake.notified();
                let heartbeat = sleep(Duration::from_millis(delay));
                futures_util::pin_mut!(notified, heartbeat);
                let _ = select(notified, heartbeat).await;
            }
        };
        futures_util::pin_mut!(read, write);
        let _ = select(read, write).await;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn game_pacing_allows_two_edges_but_bounds_sustained_wakes() {
        let start = Instant::now();
        let mut pacer = GamePacer(start);
        for now in [start, start + Duration::from_secs(60)] {
            pacer.sent(now);
            assert!(pacer.delay(now).is_zero());
            pacer.sent(now);
            assert_eq!(pacer.delay(now), Duration::from_millis(4));
            assert_eq!(pacer.delay(now + Duration::from_millis(3)), Duration::from_millis(1));
            let mut t = now;
            for _ in 0..250 {
                t += pacer.delay(t);
                assert!(pacer.delay(t).is_zero());
                pacer.sent(t);
            }
            assert_eq!(t - now, Duration::from_secs(1));
        }
    }

    #[tokio::test]
    async fn room_prefix_and_payload_survive_partial_writes() {
        // One byte of capacity splits even a game length prefix.
        let (mut tx, mut rx) = tokio::io::duplex(1);
        let frames = [vec![1], vec![4; 6], vec![2; 257], vec![5; 2048]];
        let writer = async {
            for frame in &frames {
                write_prefixed(&mut tx, &(frame.len() as u16).to_be_bytes(), frame).await.unwrap();
                tx.flush().await.unwrap();
            }
            tx.shutdown().await.unwrap();
        };
        let reader = async {
            for expected in &frames {
                let len = rx.read_u16().await.unwrap() as usize;
                assert_eq!(len, expected.len());
                let mut bytes = vec![0; len];
                rx.read_exact(&mut bytes).await.unwrap();
                assert_eq!(&bytes, expected);
            }
            assert_eq!(rx.read(&mut [0]).await.unwrap(), 0);
        };
        tokio::join!(writer, reader);
    }

    #[tokio::test]
    async fn screen_frame_preserves_boundaries_across_short_writes() {
        // Three bytes forces a partial header and a split payload.
        let (mut tx, mut rx) = tokio::io::duplex(3);
        let frames = [vec![0], vec![6, 2], vec![4; 6], vec![9; 7], vec![2; 4097]];
        let writer = async {
            for frame in &frames {
                write_screen_frame(&mut tx, frame, || true).await.unwrap();
            }
            tx.shutdown().await.unwrap();
        };
        let reader = async {
            for expected in &frames {
                let len = rx.read_u32().await.unwrap() as usize;
                assert_eq!(len, expected.len());
                let mut frame = vec![0; len];
                rx.read_exact(&mut frame).await.unwrap();
                assert_eq!(&frame, expected);
            }
            assert_eq!(rx.read(&mut [0]).await.unwrap(), 0);
        };
        tokio::join!(writer, reader);
    }

    #[tokio::test]
    async fn ready_media_yields_for_controls_by_count_and_size() {
        let mut turn = MediaTurn::default();
        for batch in [&[1, 1, 1, 1][..], &[MEDIA_SLICE - 1, 1], &[VIDEO_LIMIT]] {
            let (last, others) = batch.split_last().unwrap();
            for size in others {
                assert!(futures_util::poll!(std::pin::pin!(turn.finish(*size))).is_ready());
            }
            let boundary = turn.finish(*last);
            futures_util::pin_mut!(boundary);
            assert!(futures_util::poll!(boundary.as_mut()).is_pending());
            boundary.await;
        }
    }

    #[tokio::test]
    async fn large_screen_write_gives_reverse_input_a_turn() {
        let frame = vec![2; VIDEO_LIMIT];
        let mut wire = Vec::new();
        let active = std::cell::Cell::new(true);
        {
            let write = write_screen_frame(&mut wire, &frame, || active.get());
            futures_util::pin_mut!(write);
            // The sink is always ready. Revocation between polls must stop
            // emission before any more of the picture is submitted.
            assert!(futures_util::poll!(write.as_mut()).is_pending());
            active.set(false);
            assert_eq!(write.await.unwrap_err().kind(), std::io::ErrorKind::ConnectionAborted);
        }
        assert_eq!(wire.len(), MEDIA_SLICE + 4);
    }

    #[tokio::test]
    async fn large_picture_yields_in_both_directions_without_reframing() {
        let frame: Vec<_> = (0..VIDEO_LIMIT).map(|i| (i % 251) as u8).collect();
        let mut wire = Vec::new();
        write_screen_frame(&mut wire, &frame, || true).await.unwrap();
        let mut rx = wire.as_slice();
        assert_eq!(rx.read_u32().await.unwrap() as usize, frame.len());
        let mut decoded = vec![0; frame.len()];
        {
            let read = read_screen_body(&mut rx, &mut decoded);
            futures_util::pin_mut!(read);
            for _ in 1..frame.len().div_ceil(MEDIA_SLICE) {
                assert!(futures_util::poll!(read.as_mut()).is_pending());
            }
            read.await.unwrap();
        }
        assert_eq!(decoded, frame);
        assert!(rx.is_empty());
    }

    #[tokio::test]
    async fn screen_frame_fails_closed_on_write_zero() {
        for frame in [&[0][..], &[2; 7][..]] {
            let mut full = std::io::Cursor::new(&mut [][..]);
            let error = write_screen_frame(&mut full, frame, || true).await.unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::WriteZero);
        }
    }

    async fn loopback<P>(host: &Meeting<P>, purpose: P) -> Meeting<P> {
        Meeting {
            purpose,
            endpoint: PqcEndpoint::client(&DeviceIdentity::generate().unwrap())
                .await
                .unwrap(),
            remote: Some(host.endpoint.server_address().unwrap()),
            key: host.key.clone(),
            media: host.media,
            prefix: host.prefix,
        }
    }

    #[test]
    fn simultaneous_screen_claims_have_one_winner() {
        let screen = Screen::default();
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let claim = || {
                start.wait();
                screen.claim()
            };
            let other = scope.spawn(claim);
            assert_ne!(claim(), other.join().unwrap());
        });
        assert!(!screen.claim());
    }

    #[tokio::test]
    async fn game_and_watch_keep_their_first_peer_while_accepting_another() {
        let game = Meeting::game(vec![], None).await.unwrap();
        let watch = Meeting::open(vec![], None, "fixture").await.unwrap();
        let exchange = async {
            let mut peers = Vec::new();
            for _ in 0..2 {
                let player = loopback(&game, Game).await;
                let viewer = loopback(&watch, Watch).await;
                let (a, b) = tokio::join!(game.channel(), player.channel());
                let (c, d) = tokio::join!(watch.channel(), viewer.channel());
                peers.push((
                    a.unwrap(),
                    b.unwrap(),
                    c.unwrap(),
                    d.unwrap(),
                    player,
                    viewer,
                ));
            }
            for (game_host, game_peer, watch_host, watch_peer, player, viewer) in peers {
                assert!(!game_host.0.is_closed() && !game_peer.0.is_closed());
                assert!(!watch_host.0.is_closed() && !watch_peer.0.is_closed());
                player.close().await;
                viewer.close().await;
            }
        };
        timeout(Duration::from_secs(30), exchange).await.unwrap();
        game.close().await;
        watch.close().await;
    }

    #[tokio::test]
    async fn screen_invites_are_isolated_and_exchange_signals() {
        let viewer = Meeting::screen(vec![], None).await.unwrap();
        let code = viewer.invitation().unwrap();
        assert!(code.starts_with("bfs1-"));
        assert!(matches!(
            Meeting::game(vec![], Some(&code)).await,
            Err(Error::InvalidCode)
        ));
        for prefix in ["bfg1-", "bfw1-"] {
            let other = code.replace("bfs1-", prefix);
            assert!(matches!(
                Meeting::screen(vec![], Some(&other)).await,
                Err(Error::InvalidCode)
            ));
        }
        // Supply a loopback route in place of the browser relay.
        let sender = loopback(&viewer, Screen::default()).await;
        let exchange = async {
            let (viewer, sender) = tokio::join!(viewer.channel(), sender.channel());
            // Wait for the initial heartbeat before publishing, exercising a
            // notification while both writers are idle. Real SDP can exceed
            // the smaller game frame limit.
            let offer = vec![3; MAX];
            let send_offer = std::cell::Cell::new(false);
            let send_answer = std::cell::Cell::new(false);
            let offer_ready = std::sync::Arc::new(tokio::sync::Notify::new());
            let answer_ready = std::sync::Arc::new(tokio::sync::Notify::new());
            let mut answered = false;
            let receive = viewer.unwrap().run_screen(
                || {
                    Some(if send_answer.replace(false) {
                        b"answer".to_vec()
                    } else {
                        vec![0]
                    })
                },
                |frame| {
                    if frame == offer {
                        send_answer.set(true);
                        answer_ready.notify_one();
                    }
                    true
                },
                answer_ready.clone(),
            );
            let share = sender.unwrap().run_screen(
                || {
                    Some(if send_offer.replace(false) {
                        offer.clone()
                    } else {
                        vec![0]
                    })
                },
                |frame| {
                    if frame == [0] {
                        send_offer.set(true);
                        offer_ready.notify_one();
                    }
                    answered = frame == b"answer";
                    !answered
                },
                offer_ready.clone(),
            );
            let started = std::time::Instant::now();
            tokio::select! { _ = receive => {}, _ = share => {} }
            assert!(answered);
            eprintln!(
                "screen signaling round trip after pairing: {:?}",
                started.elapsed()
            );
        };
        timeout(Duration::from_secs(15), exchange).await.unwrap();
        assert!(viewer.invitation().is_none());
        for meeting in [&viewer, &sender] {
            assert!(matches!(meeting.channel().await, Err(Error::Closed)));
            meeting.close().await;
        }
    }

    #[tokio::test]
    async fn canceled_screen_admission_cannot_be_retried() {
        for poll in [false, true] {
            let viewer = Meeting::screen(vec![], None).await.unwrap();
            {
                let mut first = std::pin::pin!(viewer.channel());
                assert!(matches!(viewer.channel().await, Err(Error::Closed)));
                if poll {
                    assert!(futures_util::poll!(first.as_mut()).is_pending());
                }
            }
            assert!(viewer.invitation().is_none());
            assert!(matches!(viewer.channel().await, Err(Error::Closed)));
            viewer.close().await;
            assert!(viewer.is_closed());
        }
    }

    #[test]
    fn descriptions_are_one_shot_per_direction() {
        let mut direction = Direction::default();
        assert!(direction.accept(&[0]));
        assert!(!direction.accept(&[]));
        assert!(!direction.accept(&[0; MAX + 1]));
        assert!(direction.accept(&[3; MAX]));
        assert!(direction.accept(&[0]));
        assert!(!direction.accept(&[1]));
    }

    /// Compares only direct-channel input-to-frame acknowledgement timing.
    /// Excludes pairing, device input, rendering, relay transit and display latency.
    #[tokio::test]
    #[ignore = "manual wall-clock benchmark, run alone with --nocapture"]
    async fn game_room_loopback_latency() {
        use std::{
            cell::RefCell,
            collections::VecDeque,
            time::Instant,
        };
        const SAMPLES: usize = 64;
        // The last schedule injects pairs, e.g. two edges in one input tick.
        let schedules = [
            (50, 137, 1), (25, 137, 1), (0, 137, 1), (0, 17, 1), (0, 17, 2),
        ];
        let schedules: &[(u64, u64, usize)] = if std::env::var_os("BLUEFIN_PROFILE_GAME").is_some() {
            &[(0, 17, 1), (0, 1, 1), (0, 17, 2)]
        } else {
            &schedules
        };
        for &(cadence, arrival, batch) in schedules {
            let host = Meeting::game(vec![], None).await.unwrap();
            let guest = loopback(&host, Game).await;
            let exchange = async {
                let (server, client) = tokio::join!(host.channel(), guest.channel());
                // This measures every input, even if the executor was delayed
                // across two arrivals. A single latest-value slot loses samples.
                // Each side queues at most SAMPLES distinct IDs. Re-arm the
                // coalescing wake while work remains. Zero is an idle frame.
                let input = RefCell::new(VecDeque::with_capacity(SAMPLES));
                let acknowledged = RefCell::new(VecDeque::with_capacity(SAMPLES));
                let next = |queue: &RefCell<VecDeque<u8>>, wake: &tokio::sync::Notify| {
                    let mut pending = queue.borrow_mut();
                    let id = pending.pop_front().unwrap_or(0);
                    if !pending.is_empty() {
                        wake.notify_one();
                    }
                    id
                };
                let started = RefCell::new([None; SAMPLES + 1]);
                let samples = RefCell::new(Vec::with_capacity(SAMPLES));
                let guest_wake = std::sync::Arc::new(tokio::sync::Notify::new());
                let host_wake = std::sync::Arc::new(tokio::sync::Notify::new());
                let stamps = RefCell::new([[None; 3]; SAMPLES + 1]);
                let guest_send = || {
                    let id = next(&input, &guest_wake);
                    stamps.borrow_mut()[id as usize][0] = Some(Instant::now());
                    Some((vec![2, id, 15], cadence))
                };
                let guest_receive = |frame: &[u8]| {
                    let id = frame.get(1).copied().unwrap_or(0);
                    if id != 0 {
                        assert_eq!(id as usize, samples.borrow().len() + 1);
                        let start = started.borrow_mut()[id as usize].take().unwrap();
                        let now = Instant::now();
                        let [Some(sent), Some(received), Some(replied)] = stamps.borrow()[id as usize]
                        else { panic!("missing controller stage") };
                        samples.borrow_mut().push([
                            now - start, sent - start, received - sent,
                            replied - received, now - replied,
                        ]);
                    }
                    samples.borrow().len() < SAMPLES
                };
                let guest_task = async {
                    let channel = client.unwrap();
                    if cadence == 0 {
                        channel
                            .run_game(
                                || guest_send().map(|(bytes, _)| bytes),
                                guest_receive,
                                guest_wake.clone(),
                            )
                            .await;
                    } else {
                        channel
                            .run_inner(guest_send, guest_receive, Schedule::Poll)
                            .await;
                    }
                };
                let host_send = || {
                    let mut pixels = vec![0; 257];
                    pixels[0] = 2;
                    pixels[1] = next(&acknowledged, &host_wake);
                    stamps.borrow_mut()[pixels[1] as usize][2] = Some(Instant::now());
                    Some((pixels, cadence))
                };
                let host_receive = |frame: &[u8]| {
                    if let [2, id, 15] = frame && *id != 0 {
                        stamps.borrow_mut()[*id as usize][1] = Some(Instant::now());
                        acknowledged.borrow_mut().push_back(*id);
                        host_wake.notify_one();
                    }
                    true
                };
                let host_task = async {
                    let channel = server.unwrap();
                    if cadence == 0 {
                        channel
                            .run_game(
                                || host_send().map(|(bytes, _)| bytes),
                                host_receive,
                                host_wake.clone(),
                            )
                            .await;
                    } else {
                        channel
                            .run_inner(host_send, host_receive, Schedule::Poll)
                            .await;
                    }
                };
                // Input arrivals are independent of either sender's cadence.
                // Each run uses identical frame sizes and deterministic load.
                let generate = async {
                    for tick in 1..=SAMPLES / batch {
                        sleep(Duration::from_millis(
                            arrival + (tick as u64 * 17 % if arrival == 17 { 7 } else if arrival == 1 { 4 } else { 23 }),
                        ))
                        .await;
                        for id in (tick - 1) * batch + 1..=tick * batch {
                            started.borrow_mut()[id] = Some(Instant::now());
                            input.borrow_mut().push_back(id as u8);
                        }
                        guest_wake.notify_one();
                    }
                    std::future::pending::<()>().await;
                };
                tokio::select! { _=guest_task=>{}, _=host_task=>{}, _=generate=>{} }
                let mut samples = samples.into_inner();
                assert_eq!(samples.len(), SAMPLES, "all inputs must be acknowledged");
                for (i, stage) in ["round_trip", "wake", "outbound", "reply", "return"].iter().enumerate() {
                    samples.sort_unstable_by_key(|s| s[i]);
                    let ms = |p: usize| samples[(SAMPLES * p).div_ceil(100) - 1][i].as_secs_f64() * 1000.;
                    eprintln!(
                        "game loopback cadence={cadence}ms (0=event-driven) arrival_base={arrival}ms batch={batch} samples={SAMPLES} stage={stage} p50={:.3}ms p95={:.3}ms p99={:.3}ms max={:.3}ms",
                        ms(50), ms(95), ms(99), ms(100),
                    );
                }
            };
            timeout(Duration::from_secs(30), exchange).await.unwrap();
            host.close().await;
            guest.close().await;
        }
    }

    #[tokio::test]
    async fn game_room_on_loopback() {
        let host = Meeting::game(vec![], None).await.unwrap();
        let code = host.invitation().unwrap();
        assert!(code.starts_with("bfg1-"));
        assert!(matches!(
            Meeting::game(vec![], Some(&code.replace("bfg1-", "bfw1-"))).await,
            Err(Error::InvalidCode)
        ));
        // Keep this entirely offline. The test supplies the direct route
        // in memory, while public invitations use the configured relays.
        let guest = loopback(&host, Game).await;
        let exchange = async {
            let (server, client) = tokio::join!(host.channel(), guest.channel());
            let got_vote = std::cell::Cell::new(false);
            let mut got_score = false;
            let wake = std::sync::Arc::new(tokio::sync::Notify::new());
            let send_vote = client.unwrap().run_game(
                || Some(vec![1, 1, 4]),
                |frame| {
                    got_score = frame == [1, 1, 1, 4, 0, 0];
                    !got_score
                },
                Default::default(),
            );
            let send_score = server.unwrap().run_game(
                || Some(vec![1, 1, 1, if got_vote.get() { 4 } else { 0 }, 0, 0]),
                |frame| {
                    got_vote.set(frame == [1, 1, 4]);
                    wake.notify_one();
                    true
                },
                wake.clone(),
            );
            tokio::select! { _=send_vote=>{}, _=send_score=>{} }
            assert!(got_vote.get() && got_score);
        };
        timeout(Duration::from_secs(15), exchange).await.unwrap();
        host.close().await;
        guest.close().await;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod linked_tests {
    #[tokio::test]
    #[ignore = "requires a synthetic 600-frame VP8 IVF stream in BLUEFIN_IVF"]
    async fn linked_screen_protected_paced_video_and_reverse_input() {
        use std::{collections::VecDeque, sync::{Arc, Mutex}, time::Instant};
        let file = std::fs::read(std::env::var_os("BLUEFIN_IVF").unwrap()).unwrap();
        assert_eq!(&file[..4], b"DKIF");
        assert_eq!(&file[8..12], b"VP80");
        let mut tail = &file[32..];
        let mut encoded = vec![];
        while !tail.is_empty() {
            let size = u32::from_le_bytes(tail[..4].try_into().unwrap()) as usize;
            let body = &tail[12..12+size];
            let mut frame = vec![2, 1 - (body[0] & 1)];
            frame.extend_from_slice(&tail[4..12]);
            frame.extend_from_slice(body);
            encoded.push(frame);
            tail = &tail[12+size..];
        }
        assert_eq!(encoded.len(), 600);
        let (viewer, sender, owner) = fixture(false, false, false).await;
        let (view, share) = tokio::join!(viewer.channel(proof),sender.channel(proof));
        let video = Arc::new(tokio::sync::Notify::new());
        let input = Arc::new(tokio::sync::Notify::new());
        let outbound = Mutex::new(VecDeque::from([vec![1,1]]));
        let feedback = Mutex::new(VecDeque::new());
        let stamps = Mutex::new(Vec::new());
        let control_stamps = Mutex::new(VecDeque::<Instant>::new());
        let mut control_delays = Vec::new();
        let mut delays = Vec::new();
        let mut received = 0;
        let mut controls = 0;
        let mut granted = false;
        let start = Instant::now();
        {
            let host = share.unwrap().run_screen(
                || Some(outbound.lock().unwrap().pop_front().unwrap_or_default()),
                |data| {
                    if data == [0] { return true; }
                    assert_eq!(data, [4, 4, 0, 0, 0, controls]);
                    let sent = control_stamps.lock().unwrap().pop_front().unwrap();
                    control_delays.push(sent.elapsed().as_micros());
                    controls += 1;
                    controls != 60
                }, video.clone());
            let client = view.unwrap().run_screen(
                || Some(feedback.lock().unwrap().pop_front().unwrap_or_default()),
                |data| {
                    if data == [0] { return true; }
                    if !granted {
                        assert_eq!(data, [1,1]);
                        granted = true;
                        return true;
                    }
                    assert_eq!(data, &encoded[received]);
                    let sent: Instant = stamps.lock().unwrap()[received];
                    delays.push(sent.elapsed().as_micros());
                    received += 1;
                    if received % 10 == 0 {
                        control_stamps.lock().unwrap().push_back(Instant::now());
                        feedback.lock().unwrap().push_back(vec![4, 4, 0, 0, 0, (received / 10 - 1) as u8]);
                        input.notify_one();
                    }
                    true
                }, input.clone());
            let pace = async {
                for (i, frame) in encoded.iter().enumerate() {
                    tokio::time::sleep_until((start+Duration::from_secs_f64((i+1) as f64/60.)).into()).await;
                    stamps.lock().unwrap().push(Instant::now());
                    outbound.lock().unwrap().push_back(frame.clone());
                    video.notify_one();
                }
            };
            timeout(Duration::from_secs(20), async { tokio::join!(host,client,pace); }).await.unwrap();
        }
        let elapsed = start.elapsed().as_secs_f64();
        assert_eq!(received,600);
        assert_eq!(controls,60);
        control_delays.sort_unstable();
        println!("REVERSE controls={controls} enqueue_to_verified_p50_us={} p95_us={} max_us={}",
            control_delays[29], control_delays[56], control_delays[59]);
        delays.sort_unstable();
        println!("LOOPBACK source=720p60 frames={} controls={} seconds={:.3} fps={:.2} payload_bytes={} enqueue_to_verified_p50_us={} p95_us={} p99_us={} max_us={}",
            received,controls,elapsed,received as f64/elapsed,encoded.iter().map(Vec::len).sum::<usize>(),delays[299],delays[569],delays[593],delays[599]);
        viewer.close().await;
        sender.close().await;
        owner.close().await;
    }

    use super::*;
    use crate::{device_link::Peer, device_link_journal::PeerRoute};

    // Deterministic mock of the browser's HMAC callback. The real key stays
    // nonextractable in WebCrypto; these synthetic bytes exercise agreement.
    fn proof(context: Vec<u8>) -> impl Future<Output = Option<[u8; 32]>> {
        async move { Some(Sha256::new().chain_update(b"test personal key").chain_update(context).finalize().into()) }
    }

    #[cfg(all(feature = "native-account", feature = "update-host"))]
    #[tokio::test]
    async fn personal_screen_requires_both_members_an_exact_live_grant_and_host_choice() {
        use crate::account::{authority::{Action, Request, Role, ledger::Ledger}, vault::VaultKey};
        use grant::{Grant, Liveness, Subject};
        let temp = tempfile::tempdir().unwrap();
        let (viewer, host, owner) = fixture(false, false, false).await;
        let host_key = &host.endpoint.identity;
        let peer_key = &viewer.endpoint.identity;
        let (mut authority, _) = Ledger::create(&temp.path().join("host"), VaultKey::generate().unwrap(), host_key).unwrap();
        let member = DeviceIdentity::generate().unwrap();
        let request = Request::prepare(authority.checkpoint().head, &member, peer_key, Role::Personal).unwrap();
        let change = authority.approve(Action::Enroll(Box::new(request))).unwrap();
        let current = authority.commit(&change).unwrap();
        let other = Ledger::join(&temp.path().join("viewer"), VaultKey::generate().unwrap(), member, peer_key,
            current, authority.public_root(), (1..=2).map(|i| authority.change(i))).unwrap();
        let subject = |endpoint| Subject { account: current.account, endpoint };
        let view = Grant {
            id: [8;32], issuer: subject(host.endpoint.endpoint_id()), subject: subject(viewer.endpoint.endpoint_id()),
            resource: host.endpoint.endpoint_id(), generation: 1, scope: Scope::RemoteView,
            not_before_ms: now_ms().unwrap()-1, expires_ms: now_ms().unwrap()+60000,
        };
        let policy = || personal::Policy { current, grants: vec![(view, Liveness::Active { generation: 1 })] };
        let (publisher, receiver) = tokio::sync::watch::channel(policy());
        let (a,b) = tokio::join!(viewer.personal_channel(&other, receiver.clone()), host.personal_channel(&authority, receiver));
        let (a,b) = (a.unwrap(),b.unwrap());
        assert!(b.3.permitted(&[1,0]));
        assert!(!a.3.permitted(&[1,1]) && !a.3.permitted(&[1,2]));
        assert!(!b.3.permitted(&[4,0]) && !b.3.permitted(&[10,1]));
        assert!(!MediaGrant::default().allows::<grant::RemoteView>());
        let mut stale = policy();
        stale.grants[0].1 = Liveness::Revoked;
        publisher.send(stale).unwrap();
        publisher.send(policy()).unwrap();
        assert!(!a.3.permitted(&[1,0]) && !b.3.permitted(&[0]));
        drop((a,b));
        tokio::join!(host.close(), viewer.close(), owner.close());
    }

    async fn fixture(wrong_endpoint: bool, wrong_sender_cert: bool, wrong_viewer_cert: bool)
        -> (LinkedScreen, LinkedScreen, PqcEndpoint)
    {
        let viewer_id = DeviceIdentity::generate().unwrap();
        let sender_id = DeviceIdentity::generate().unwrap();
        let owner = PqcEndpoint::client(&viewer_id).await.unwrap();
        let sender_owner = PqcEndpoint::client(&sender_id).await.unwrap();
        let mut peer = Peer {
            endpoint_id: owner.endpoint_id(),
            certificate_sha256: viewer_id.certificate_sha256(),
        };
        if wrong_endpoint { peer.endpoint_id = DeviceIdentity::generate().unwrap().listener_endpoint_id().unwrap(); }
        if wrong_viewer_cert { peer.certificate_sha256[0] ^= 1; }
        let sender = LinkedScreen::open(&sender_id, vec![], PeerRoute {
            peer, relay_urls: vec![], direct_addresses: vec![],
        }, ScreenRole::Share).await.unwrap();
        let address = sender.endpoint.server_address().unwrap();
        let mut route = PeerRoute {
            peer: Peer { endpoint_id: address.endpoint_id, certificate_sha256: address.server_certificate_sha256 },
            relay_urls: address.relay_urls,
            direct_addresses: address.direct_addresses,
        };
        if wrong_sender_cert { route.peer.certificate_sha256[0] ^= 1; }
        let viewer = LinkedScreen::open(&viewer_id, vec![], route, ScreenRole::View).await.unwrap();
        sender_owner.close().await;
        (viewer, sender, owner)
    }

    #[tokio::test]
    async fn linked_inbox_only_presents_verified_requests_and_reuses_the_installation() {
        let host_id = DeviceIdentity::generate().unwrap();
        let client_id = DeviceIdentity::generate().unwrap();
        let owner = PqcEndpoint::client(&host_id).await.unwrap();
        let client = PqcEndpoint::client(&client_id).await.unwrap();
        let inbox = ScreenInbox::listen(&host_id, vec![]).await.unwrap();
        assert_eq!(owner.endpoint_id(), inbox.0.endpoint_id());
        let server = inbox.0.server_address().unwrap();
        let viewer = Peer {
            endpoint_id: client.endpoint_id(),
            certificate_sha256: client.certificate_sha256(),
        };
        let route = PeerRoute {
            peer: Peer {
                endpoint_id: server.endpoint_id,
                certificate_sha256: server.server_certificate_sha256,
            },
            relay_urls: server.relay_urls,
            direct_addresses: server.direct_addresses,
        };
        // One listener serves a changing set of pins. A refused connection
        // cannot retire the listener or leak a host proof to another owner.
        for case in 0..5 {
            let link = LinkedScreen::open(&client_id, vec![], route.clone(), ScreenRole::View).await.unwrap();
            let mut pin = viewer;
            if case == 1 { pin.certificate_sha256[0] ^= 1; }
            let pins = if case == 0 { vec![] } else { vec![pin] };
            let issued = std::sync::atomic::AtomicBool::new(false);
            let host = async {
                let (peer, link) = inbox.next(&pins).await?;
                let channel = link.channel(|context| {
                    if context[42] == 1 { issued.store(true, std::sync::atomic::Ordering::Relaxed); }
                    proof(context)
                }).await?;
                Ok::<_, Error>((peer, link, channel))
            };
            let (seen, attempted) = timeout(Duration::from_secs(15), async {
                tokio::join!(host, link.channel(|context| async move {
                    if case == 2 { Some([19; 32]) } else { proof(context).await }
                }))
            }).await.unwrap();
            assert_eq!(issued.load(std::sync::atomic::Ordering::Relaxed), case >= 3);
            if case < 3 {
                assert!(seen.is_err() && attempted.is_err());
            } else {
                let (peer, inbound, mut receiver) = seen.unwrap();
                assert_eq!(peer, viewer);
                let mut sender = attempted.unwrap();
                sender.0.send_frame(&[6, 2]).await.unwrap();
                assert_eq!(receiver.0.receive_frame().await.unwrap(), [6, 2]);
                assert!(matches!(inbound.channel(proof).await, Err(Error::Closed)));
                inbound.close().await;
                assert!(!inbox.0.is_closed());
            }
            link.close().await;
        }
        inbox.close().await;
        assert!(!owner.is_closed() && !client.is_closed());
        owner.close().await;
        client.close().await;
    }

    #[test]
    fn remote_rights_do_not_inherit_other_actions() {
        for flags in 0..=u8::MAX {
            let mut state = MediaGrant::default();
            assert!(!state.accept(ScreenRole::View, &[1, flags]));
            assert_eq!(state.accept(ScreenRole::Share, &[1, flags]), flags < 4);
            assert!(!state.allows::<grant::RemoteInput>());
            state.picture = true;
            assert_eq!(state.allows::<grant::RemoteView>(), flags < 4);
            assert_eq!(state.allows::<grant::RemoteInput>(), matches!(flags, 1 | 3));
            assert_eq!(state.allows::<grant::RemoteAudio>(), matches!(flags, 2 | 3));
            assert!(!state.allows::<grant::RemoteAdmin>());
            assert!(!state.allows::<grant::RemoteClipboard>());
            assert!(!state.allows::<grant::RemoteFileRead>());
            assert!(!state.allows::<grant::RemoteFileTransfer>());
            assert!(!state.allows::<grant::MediaRead>());
            assert!(!state.allows::<grant::AppControl>());
        }
    }

    #[tokio::test]
    async fn remote_approval_requires_the_exact_host_channel_and_choice() {
        let (viewer, sender, owner) = fixture(false, false, false).await;
        let (view, share) = tokio::join!(viewer.channel(proof),sender.channel(proof));
        let mut view = view.unwrap();
        let share = share.unwrap();
        let mut frame = vec![1, 0];
        assert!(view.3.open(&frame).is_err());
        share.3.seal(&mut frame).unwrap();
        assert_eq!(view.3.open(&frame).unwrap(), &[1, 0]);
        frame[1] = 1;
        assert!(view.3.open(&frame).is_err());
        frame[1] = 0;
        view.3.binding[0] ^= 1;
        assert!(view.3.open(&frame).is_err());
        viewer.close().await;
        sender.close().await;
        owner.close().await;
    }

    #[test]
    fn app_video_has_no_desktop_authority_even_during_upgrade() {
        use ScreenRole::{Share, View};
        let mut g = MediaGrant::default();
        let mut frame = [9,1,0,0,0,0,0,0,0,0,0,0,0,0x9d,1,0x2a,1,0,1,0];
        assert!(!g.accept(View, &frame));
        assert!(!g.accept(Share, &frame));
        assert!(!g.accept(View, &[10, 2]));
        assert!(g.accept(Share, &[10, 2]));
        assert!(!g.accept(Share, &[10, 2]));
        assert!(g.accept(Share, &frame));
        assert!(!g.accept(View, &[6, 1]));
        assert!(g.accept(Share, &[10, 1]));
        assert!(g.accept(View, &[6, 1]));
        assert!(g.accept(View, &[5, 9]));
        assert!(!g.accept(View, &[5, 2]));
        assert!(!g.accept(View, &[4, 0]));
        assert!(g.accept(Share, &[1, 1]));
        assert!(!g.accept(Share, &frame));
        assert!(!g.accept(View, &[4, 0]));
        frame[0] = 2;
        assert!(g.accept(Share, &frame));
        assert!(g.accept(View, &[4, 0]));
    }

    #[tokio::test]
    async fn authenticated_discovery_cannot_start_media() {
        for intent in [ScreenIntent::Identify, ScreenIntent::Controls, ScreenIntent::Preview] {
            let (viewer, sender, _owner) = fixture(false, false, false).await;
            let (view, share) = tokio::join!(viewer.channel(proof), sender.channel(proof));
            let (view, share) = tokio::join!(view.unwrap().introduce(2, Some(intent)), share.unwrap().introduce(7, None));
            for (message, platform) in [(view, 7), (share, 2)] {
                let (device, media) = message.unwrap_or_else(|| panic!("no introduction for {intent:?} from {platform}"));
                assert_eq!(device, platform);
                assert_eq!(media.map(|(kind, _)| kind), (intent != ScreenIntent::Identify).then_some(intent));
            }
            viewer.close().await;
            sender.close().await;
        }
    }

    #[test]
    fn app_commands_are_one_way_and_cannot_become_input() {
        use ScreenRole::{Share, View};
        let mut grant = MediaGrant::default();
        assert!(!grant.accept(View, &[6, 1]));
        assert!(!grant.accept(View, &[10, 1]));
        assert!(grant.accept(Share, &[10, 1]));
        for code in 0..=255 {
            let initial = grant;
            for role in [Share, View] {
                assert_eq!(grant.accept(role, &[6, code]), role == View && (1..=5).contains(&code));
                assert_eq!(grant.accept(role, &[7, code]), role == Share && (1..=5).contains(&code));
                assert_eq!(grant.accept(role, &[8, code]), role == Share && (1..=5).contains(&code));
                assert!(!grant.accept(role, &[6, code, 0]));
                assert!(!grant.accept(role, &[8, code, 0]));
            }
            assert_eq!(grant, initial);
        }
        assert!(!grant.accept(View, &[4, 0]));
        assert!(grant.accept(Share, &[1, 1]));
        assert!(!grant.accept(View, &[6, 1]));
        assert!(!grant.accept(Share, &[7, 1]));
        assert!(!grant.accept(Share, &[8, 1]));
        assert!(!grant.accept(View, &[4, 0]));
    }

    #[tokio::test]
    async fn linked_screen_pins_both_peers_and_keeps_installation_owner() {
        let (viewer, sender, owner) = fixture(false, false, false).await;
        let (view, share) = timeout(Duration::from_secs(20), async {
            tokio::join!(viewer.channel(proof), sender.channel(proof))
        }).await.unwrap();
        let mut view = view.unwrap();
        let mut share = share.unwrap();
        share.0.send_frame(b"description").await.unwrap();
        assert_eq!(view.0.receive_frame().await.unwrap(), b"description");
        assert!(matches!(viewer.channel(proof).await, Err(Error::Closed)));
        assert!(matches!(sender.channel(proof).await, Err(Error::Closed)));
        viewer.close().await;
        assert!(!owner.is_closed(), "screen retirement preserves the installation's other services");
        assert!(view.0.is_closed());
        let callbacks = std::sync::atomic::AtomicUsize::new(0);
        timeout(Duration::from_secs(2), view.run_screen(|| {
            callbacks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Some(vec![0])
        }, |_| {
            callbacks.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            true
        }, std::sync::Arc::default())).await.unwrap();
        assert_eq!(callbacks.load(std::sync::atomic::Ordering::Relaxed), 0);
        let peer_ended = timeout(Duration::from_secs(3), share.0.receive_frame()).await;
        assert!(matches!(peer_ended, Ok(Err(_))));
        sender.close().await;
        owner.close().await;
    }

    #[tokio::test]
    async fn linked_screen_rejects_wrong_endpoint_and_either_wrong_certificate() {
        for (wrong_endpoint, wrong_sender, wrong_viewer) in [(true,false,false),(false,true,false),(false,false,true)] {
            let (viewer, sender, owner) = fixture(wrong_endpoint, wrong_sender, wrong_viewer).await;
            let (view, share) = timeout(Duration::from_secs(20), async {
                tokio::join!(viewer.channel(proof), sender.channel(proof))
            }).await.unwrap();
            assert!(view.is_err() && share.is_err());
            viewer.close().await;
            sender.close().await;
            assert!(!owner.is_closed());
            owner.close().await;
        }
    }

    #[tokio::test]
    async fn linked_screen_dropped_claim_and_close_cannot_reconnect() {
        let (viewer, sender, owner) = fixture(false, false, false).await;
        let pending = viewer.channel(proof);
        drop(pending);
        assert!(matches!(viewer.channel(proof).await, Err(Error::Closed)));
        sender.close().await;
        assert!(matches!(sender.channel(proof).await, Err(Error::Closed)));
        viewer.close().await;
        assert!(!owner.is_closed());
        owner.close().await;
    }
    #[tokio::test]
    async fn linked_screen_refuses_missing_or_different_personal_key() {
        for missing in [false, true] {
            let (viewer, sender, owner) = fixture(false, false, false).await;
            let share_calls = std::sync::atomic::AtomicUsize::new(0);
            let (view, share) = timeout(Duration::from_secs(20), async {
                tokio::join!(viewer.channel(|context| async move {
                    if missing { None } else { Some(Sha256::new().chain_update(b"another test personal key").chain_update(context).finalize().into()) }
                }), sender.channel(|context| {
                    share_calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    proof(context)
                }))
            }).await.unwrap();
            assert!(view.is_err() && share.is_err());
            assert!(share_calls.load(std::sync::atomic::Ordering::Relaxed) <= 1,
                "wrong viewer never obtains a host-role proof");
            viewer.close().await;
            sender.close().await;
            owner.close().await;
        }
    }

    #[tokio::test]
    async fn linked_screen_context_is_fresh_and_role_bound() {
        let (viewer, sender, owner) = fixture(false, false, false).await;
        let view_proof = std::sync::Mutex::new(None);
        let first_binding = std::sync::Mutex::new(None);
        let (view, share) = timeout(Duration::from_secs(20), async {
            tokio::join!(sender.channel(proof), viewer.channel(|context| {
                assert_eq!(context.len(), 139);
                assert_eq!(&context[..42], b"Bluefin linked screen personal passkey v5\0");
                if context[42] == 0 {
                    *first_binding.lock().unwrap() = Some(context[107..].to_vec());
                }
                let result: [u8;32] = Sha256::new().chain_update(b"test personal key").chain_update(&context).finalize().into();
                if context[42] == 0 { *view_proof.lock().unwrap() = Some(result); }
                async move { Some(result) }
            }))
        }).await.unwrap();
        let view = view.unwrap();
        let share = share.unwrap();
        let retained_sender = PqcEndpoint::client(&sender.endpoint.identity).await.unwrap();
        let viewer_identity = viewer.endpoint.identity.clone();
        let sender_identity = sender.endpoint.identity.clone();
        let viewer_route = viewer.route.clone();
        let sender_route = sender.route.clone();
        viewer.close().await;
        sender.close().await;
        drop((view, share));
        let next_view = LinkedScreen::open(&viewer_identity, vec![], viewer_route, ScreenRole::View).await.unwrap();
        let next_share = LinkedScreen::open(&sender_identity, vec![], sender_route, ScreenRole::Share).await.unwrap();
        let old = view_proof.lock().unwrap().unwrap();
        let (view, share) = timeout(Duration::from_secs(20), async {
            tokio::join!(next_share.channel(proof), next_view.channel(|context| {
                assert_ne!(&context[107..], first_binding.lock().unwrap().as_ref().unwrap());
                async move { Some(old) }
            }))
        }).await.unwrap();
        assert!(view.is_err() && share.is_err(), "prior TLS proof cannot authorize another connection");
        next_view.close().await;
        next_share.close().await;
        retained_sender.close().await;
        owner.close().await;
    }

    #[tokio::test]
    async fn linked_screen_lock_during_host_proof_does_not_grant_channel() {
        let (viewer, sender, owner) = fixture(false, false, false).await;
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let (view, share) = timeout(Duration::from_secs(20), async {
            tokio::join!(sender.channel(|context| {
                let locked = calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) > 0;
                async move { if locked { None } else { proof(context).await } }
            }), viewer.channel(proof))
        }).await.unwrap();
        assert!(view.is_err() && share.is_err());
        viewer.close().await;
        sender.close().await;
        owner.close().await;
    }

}
