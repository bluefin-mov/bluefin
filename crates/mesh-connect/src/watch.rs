//! Typed signaling for interactive rooms and explicitly selected linked screens.
//! Temporary meetings use ephemeral identity. Linked screens use existing device
//! pins and the installation endpoint, without opening a library session.
use super::*;
use base64_022::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::future::select;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

#[cfg(target_arch = "wasm32")]
use n0_future::time::sleep;
#[cfg(not(target_arch = "wasm32"))]
use tokio::time::{sleep, timeout};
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

/// Each participant explicitly chooses one complementary screen role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenRole {
    View,
    Share,
}

// Only complementary successful local and remote proofs can authorize SDP.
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
            (true, ScreenRole::Share, LinkedProofPhase::Fresh) => LinkedProofPhase::Local,
            (true, ScreenRole::View, LinkedProofPhase::Remote) => LinkedProofPhase::Ready,
            _ => LinkedProofPhase::Closed,
        };
        self.phase != LinkedProofPhase::Closed
    }
    fn remote(&mut self, valid: bool) -> bool {
        self.phase = match (valid, self.role, self.phase) {
            (true, ScreenRole::View, LinkedProofPhase::Fresh) => LinkedProofPhase::Remote,
            (true, ScreenRole::Share, LinkedProofPhase::Local) => LinkedProofPhase::Ready,
            _ => LinkedProofPhase::Closed,
        };
        self.phase != LinkedProofPhase::Closed
    }
    fn revoke(&mut self) { self.phase = LinkedProofPhase::Closed; }
    fn ready(&self) -> bool { self.phase == LinkedProofPhase::Ready }
}

/// One screen exchange with a previously linked installation. Saved identity
/// pins select the peer but grant neither screen capture nor remote input.
/// The caller must obtain fresh display selection before sending a description.
pub struct LinkedScreen {
    purpose: Screen,
    endpoint: PqcEndpoint,
    route: crate::device_link_journal::PeerRoute,
    role: ScreenRole,
    closed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for LinkedScreen {
    fn drop(&mut self) { self.closed.store(true, std::sync::atomic::Ordering::Release); }
}

impl LinkedScreen {
    const SERVICE: &'static str = "bluefin/screen-linked/1";

    pub async fn open(
        identity: &DeviceIdentity,
        relays: Vec<String>,
        route: crate::device_link_journal::PeerRoute,
        role: ScreenRole,
    ) -> Result<Self> {
        route.validate()?;
        let policy = RelayPolicy::allowlist(relays.clone())?;
        if role == ScreenRole::Share {
            // A saved pin without a route cannot authorize address discovery.
            route.address(Self::SERVICE)?;
        }
        let endpoint = match role {
            ScreenRole::View => {
                #[cfg(not(target_arch = "wasm32"))]
                let endpoint = PqcEndpoint::server(identity, ([0, 0, 0, 0], 0).into(), relays, Self::SERVICE).await?;
                #[cfg(target_arch = "wasm32")]
                let endpoint = PqcEndpoint::device_server(identity, relays, Self::SERVICE).await?;
                endpoint
            }
            ScreenRole::Share => {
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
        Ok(Self { purpose: Screen::default(), endpoint, route, role, closed: Default::default() })
    }

    /// Claim synchronously even when the returned future is dropped unpolled.
    /// The callback computes a domain-specific HMAC with the unlocked personal
    /// passkey's nonextractable Remote key. It must return None once locked.
    /// This transport never receives a passkey or PRF secret.
    pub fn channel<'a, F, Fut>(&'a self, prove: F)
        -> impl Future<Output = Result<Channel<Screen>>> + 'a
    where
        F: Fn(Vec<u8>) -> Fut + 'a,
        Fut: Future<Output = Option<[u8; 32]>> + 'a,
    {
        let claimed = self.purpose.claim();
        async move {
            if !claimed || self.endpoint.is_closed() || self.closed.load(std::sync::atomic::Ordering::Acquire) {
                return Err(Error::Closed);
            }
            timeout(Duration::from_secs(120), self.establish(&prove))
                .await.map_err(|_| Error::Timeout)?
        }
    }

    pub async fn close(&self) {
        self.closed.store(true, std::sync::atomic::Ordering::Release);
        self.purpose.claim();
        self.endpoint.close().await;
    }

    fn proof_context(&self, binding: [u8; 32], role: ScreenRole) -> Vec<u8> {
        let local = self.endpoint.endpoint_id();
        let peer = self.route.peer.endpoint_id;
        let (viewer, sharer) = match self.role {
            ScreenRole::View => (local, peer),
            ScreenRole::Share => (peer, local),
        };
        [b"Bluefin linked screen personal passkey v1\0".as_slice(),
         &[match role { ScreenRole::View => 0, ScreenRole::Share => 1 }],
         &viewer, &sharer, &binding].concat()
    }

    async fn establish<F, Fut>(&self, prove: &F) -> Result<Channel<Screen>>
    where
        F: Fn(Vec<u8>) -> Fut,
        Fut: Future<Output = Option<[u8; 32]>>,
    {
        let mut connection = match self.role {
            ScreenRole::Share => self.endpoint.connect_server(&self.route.address(Self::SERVICE)?).await?,
            ScreenRole::View => {
                let pending = self.endpoint.incoming().await?;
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
        let binding = connection.binding();
        let mut authorization = LinkedAuthorization::new(self.role);
        // Distinct fixed-length role and installation context prevents a View
        // response from serving as a Share request. The viewer discloses no
        // personal-key proof until the Share proof has been authenticated.
        let authenticated = async {
            match self.role {
                ScreenRole::Share => {
                    let proof = prove(self.proof_context(binding, ScreenRole::Share)).await;
                    if !authorization.local(proof.is_some()) { return Err(Error::Authentication); }
                    let proof = Zeroizing::new(proof.ok_or(Error::Authentication)?);
                    connection.send_frame(proof.as_slice()).await?;
                    let received = Zeroizing::new(connection.receive_frame().await?);
                    let expected = Zeroizing::new(prove(self.proof_context(binding, ScreenRole::View)).await.ok_or(Error::Authentication)?);
                    if !authorization.remote(bool::from(expected.as_slice().ct_eq(received.as_slice()))) {
                        return Err(Error::Authentication);
                    }
                }
                ScreenRole::View => {
                    let received = Zeroizing::new(connection.receive_frame().await?);
                    let expected = Zeroizing::new(prove(self.proof_context(binding, ScreenRole::Share)).await.ok_or(Error::Authentication)?);
                    if !authorization.remote(bool::from(expected.as_slice().ct_eq(received.as_slice()))) {
                        return Err(Error::Authentication);
                    }
                    let proof = prove(self.proof_context(binding, ScreenRole::View)).await;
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
        Ok(Channel(connection, std::marker::PhantomData, Some(self.closed.clone())))
    }
}

enum Schedule {
    Poll,
    Screen(std::sync::Arc<tokio::sync::Notify>),
    Game(std::sync::Arc<tokio::sync::Notify>),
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
            }
        };
        let write = async {
            while active() {
                let Some((bytes, delay)) = send() else { break; };
                if bytes.is_empty() || bytes.len() > max {
                    break;
                }
                if !matches!(
                    timeout(Duration::from_secs(5), async {
                        tx.write_u16(bytes.len() as u16).await?;
                        tx.write_all(&bytes).await?;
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
                        // Bound sustained game traffic. Notify keeps one permit.
                        sleep(Duration::from_millis(4)).await;
                        wake
                    }
                    Schedule::Screen(wake) => wake,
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
            cell::{Cell, RefCell},
            time::Instant,
        };
        const SAMPLES: usize = 64;
        for (cadence, arrival) in [(50, 137), (25, 137), (0, 137), (0, 17)] {
            let host = Meeting::game(vec![], None).await.unwrap();
            let guest = loopback(&host, Game).await;
            let exchange = async {
                let (server, client) = tokio::join!(host.channel(), guest.channel());
                let input = Cell::new(0u8);
                let acknowledged = Cell::new(0u8);
                let started = RefCell::new([None; SAMPLES + 1]);
                let samples = RefCell::new(Vec::with_capacity(SAMPLES));
                let guest_wake = std::sync::Arc::new(tokio::sync::Notify::new());
                let host_wake = std::sync::Arc::new(tokio::sync::Notify::new());
                let guest_send = || Some((vec![2, input.get(), 15], cadence));
                let guest_receive = |frame: &[u8]| {
                    let id = frame.get(1).copied().unwrap_or(0);
                    if id != 0
                        && let Some(start) = started.borrow_mut()[id as usize].take()
                    {
                        samples
                            .borrow_mut()
                            .push(Instant::now().duration_since(start));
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
                    pixels[1] = acknowledged.get();
                    Some((pixels, cadence))
                };
                let host_receive = |frame: &[u8]| {
                    if let [2, id, 15] = frame {
                        acknowledged.set(*id);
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
                    for id in 1..=SAMPLES {
                        sleep(Duration::from_millis(
                            arrival + (id as u64 * 17 % if arrival == 17 { 7 } else { 23 }),
                        ))
                        .await;
                        started.borrow_mut()[id] = Some(Instant::now());
                        input.set(id as u8);
                        guest_wake.notify_one();
                    }
                    std::future::pending::<()>().await;
                };
                tokio::select! { _=guest_task=>{}, _=host_task=>{}, _=generate=>{} }
                let mut samples = samples.into_inner();
                assert_eq!(samples.len(), SAMPLES, "all inputs must be acknowledged");
                samples.sort_unstable();
                eprintln!(
                    "game loopback cadence={cadence}ms (0=event-driven) arrival_base={arrival}ms samples={SAMPLES} p50={:.3}ms p95={:.3}ms",
                    samples[SAMPLES.div_ceil(2) - 1].as_secs_f64() * 1000.,
                    samples[(SAMPLES * 95).div_ceil(100) - 1].as_secs_f64() * 1000.
                );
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
    use super::*;
    use crate::{device_link::Peer, device_link_journal::PeerRoute};

    // Deterministic mock of the browser's HMAC callback. The real key stays
    // nonextractable in WebCrypto; these synthetic bytes exercise agreement.
    fn proof(context: Vec<u8>) -> impl Future<Output = Option<[u8; 32]>> {
        async move { Some(Sha256::new().chain_update(b"test personal key").chain_update(context).finalize().into()) }
    }

    async fn fixture(wrong_endpoint: bool, wrong_sender_cert: bool, wrong_viewer_cert: bool)
        -> (LinkedScreen, LinkedScreen, PqcEndpoint)
    {
        let viewer_id = DeviceIdentity::generate().unwrap();
        let sender_id = DeviceIdentity::generate().unwrap();
        let owner = PqcEndpoint::client(&viewer_id).await.unwrap();
        let sender_owner = PqcEndpoint::client(&sender_id).await.unwrap();
        let mut peer = Peer {
            endpoint_id: sender_owner.endpoint_id(),
            certificate_sha256: sender_id.certificate_sha256(),
        };
        if wrong_endpoint { peer.endpoint_id = DeviceIdentity::generate().unwrap().listener_endpoint_id().unwrap(); }
        if wrong_sender_cert { peer.certificate_sha256[0] ^= 1; }
        let viewer = LinkedScreen::open(&viewer_id, vec![], PeerRoute {
            peer, relay_urls: vec![], direct_addresses: vec![],
        }, ScreenRole::View).await.unwrap();
        let address = viewer.endpoint.server_address().unwrap();
        let mut route = PeerRoute {
            peer: Peer { endpoint_id: address.endpoint_id, certificate_sha256: address.server_certificate_sha256 },
            relay_urls: address.relay_urls,
            direct_addresses: address.direct_addresses,
        };
        if wrong_viewer_cert { route.peer.certificate_sha256[0] ^= 1; }
        let sender = LinkedScreen::open(&sender_id, vec![], route, ScreenRole::Share).await.unwrap();
        sender_owner.close().await;
        (viewer, sender, owner)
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
            let view_calls = std::sync::atomic::AtomicUsize::new(0);
            let (view, share) = timeout(Duration::from_secs(20), async {
                tokio::join!(viewer.channel(|context| {
                    view_calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    proof(context)
                }), sender.channel(|context| async move {
                    if missing { None } else { Some(Sha256::new().chain_update(b"another test personal key").chain_update(context).finalize().into()) }
                }))
            }).await.unwrap();
            assert!(view.is_err() && share.is_err());
            assert!(view_calls.load(std::sync::atomic::Ordering::Relaxed) <= 1,
                "wrong sender never obtains a viewer-role proof");
            viewer.close().await;
            sender.close().await;
            owner.close().await;
        }
    }

    #[tokio::test]
    async fn linked_screen_context_is_fresh_and_role_bound() {
        let (viewer, sender, owner) = fixture(false, false, false).await;
        let share_proof = std::sync::Mutex::new(None);
        let first_binding = std::sync::Mutex::new(None);
        let (view, share) = timeout(Duration::from_secs(20), async {
            tokio::join!(viewer.channel(proof), sender.channel(|context| {
                assert_eq!(context.len(), 139);
                assert_eq!(&context[..42], b"Bluefin linked screen personal passkey v1\0");
                if context[42] == 1 {
                    *first_binding.lock().unwrap() = Some(context[107..].to_vec());
                }
                let result: [u8;32] = Sha256::new().chain_update(b"test personal key").chain_update(&context).finalize().into();
                if context[42] == 1 { *share_proof.lock().unwrap() = Some(result); }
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
        let old = share_proof.lock().unwrap().unwrap();
        let (view, share) = timeout(Duration::from_secs(20), async {
            tokio::join!(next_view.channel(proof), next_share.channel(|context| {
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
    async fn linked_screen_lock_during_viewer_proof_does_not_grant_channel() {
        let (viewer, sender, owner) = fixture(false, false, false).await;
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let (view, share) = timeout(Duration::from_secs(20), async {
            tokio::join!(viewer.channel(|context| {
                let locked = calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) > 0;
                async move { if locked { None } else { proof(context).await } }
            }), sender.channel(proof))
        }).await.unwrap();
        assert!(view.is_err() && share.is_err());
        viewer.close().await;
        sender.close().await;
        owner.close().await;
    }

}
