//! Native Remote with opt-in, separately granted services over a personally authenticated Connect channel.
//! No raw networking, device discovery, credential persistence or OS input.
use mesh_connect::{
    Error, Result,
    device_link::Peer,
    device_link_journal::PeerRoute,
    native::{
        DeviceIdentity,
        rooms::{
            LinkedScreen, ScreenInbox, ScreenRole,
            native_avc::{Audio, MAX_IN_FLIGHT, RENDERED, Sample, has_frame_credit},
        },
    },
};
use ring::{hkdf, hmac};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tokio::sync::Notify;
use zeroize::Zeroizing;

#[cfg(any(target_os = "macos", target_abi = "macabi"))]
pub use bluefin_remote_mac_capture::Encoder;

pub use mesh_connect::native::rooms::native_avc::Permissions;
mod approval;
mod browser;
#[path = "../../../bluefin-gpui/desktop/host/src/protocol.rs"]
mod protocol;
mod services;
pub use services::Services;

pub struct Owner {
    device: DeviceIdentity,
    // Membership authority or a single-purpose passkey proof.
    // A pairing secret or a library credential cannot authorize a screen.
    authority: Authority,
}
#[cfg(feature = "apple-core")]
use mesh_connect::account::authority::{ledger::Ledger, Role};
#[cfg(feature = "apple-core")]
use mesh_connect::native::rooms::personal::Policy;

enum Authority {
    Native(Zeroizing<[u8; 32]>),
    #[cfg(feature = "apple-core")]
    Personal {
        ledger: Arc<Ledger>,
        policy: tokio::sync::watch::Receiver<Policy>,
        review: Option<personal_review::Details>,
    },
    Browser([u8; 32]),
}
impl Owner {
    /// Use an enrolled first-party member after the platform has reopened its
    /// protected ledger and independently confirmed the current account head.
    /// The resource owner supplies a live, explicitly approved screen policy.
    /// Membership alone never enables capture or input. Retiring the policy
    /// ends the stream. This constructor does not enroll or recover an account.
    #[cfg(feature = "apple-core")]
    pub fn personal(
        device: DeviceIdentity,
        ledger: Arc<Ledger>,
        policy: tokio::sync::watch::Receiver<Policy>,
    ) -> Result<Self> {
        let member = ledger.device_id()?;
        if !matches!(ledger.account().active_role(&member), Some(Role::Personal | Role::Administrator))
            || ledger.account().active_installation(&member) != Some(device.public_key().as_slice())
            || ledger.checkpoint() != policy.borrow().current
            || !matches!(policy.has_changed(), Ok(false))
        {
            return Err(Error::Authentication);
        }
        Ok(Self {
            device,
            authority: Authority::Personal { ledger, policy, review: None },
        })
    }

    /// Public pin chosen by the owner at build time. It can never be used
    /// as a symmetric proof key or to enroll unattended sharing.
    pub fn browser(device: DeviceIdentity, pin: [u8; 32]) -> Result<Self> {
        if pin == [0; 32] {
            return Err(Error::Authentication);
        }
        Ok(Self {
            device,
            authority: Authority::Browser(pin),
        })
    }
    fn root(&self) -> Option<&[u8]> {
        match &self.authority {
            Authority::Native(key) => Some(key.as_slice()),
            Authority::Browser(_) => None,
            #[cfg(feature = "apple-core")]
            Authority::Personal { .. } => None,
        }
    }
    pub fn new(device: DeviceIdentity, remote: Zeroizing<[u8; 32]>) -> Result<Self> {
        if *remote == [0; 32] {
            return Err(Error::Authentication);
        }
        Ok(Self {
            device,
            authority: Authority::Native(remote),
        })
    }
    /// Derive an independent verifier for one ordered viewer and host. Never
    /// persist the personal proof root, installation seed or a live transcript.
    /// Both installations use their existing Connect certificate pins.
    pub fn saved_share_key(&self, peer: Peer, hosting: bool) -> Result<Zeroizing<[u8; 32]>> {
        let local = self.pin()?;
        if peer.endpoint_id == local.endpoint_id
            || peer.endpoint_id == [0; 32]
            || peer.certificate_sha256 == [0; 32]
            || peer.certificate_sha256 == local.certificate_sha256
        {
            return Err(Error::Authentication);
        }
        let (viewer, host) = if hosting {
            (peer, local)
        } else {
            (local, peer)
        };
        let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, b"Bluefin Remote saved share v1");
        let root = salt.extract(self.root().ok_or(Error::Authentication)?);
        let mut key = Zeroizing::new([0; 32]);
        root.expand(
            &[
                &viewer.endpoint_id,
                &viewer.certificate_sha256,
                &host.endpoint_id,
                &host.certificate_sha256,
            ],
            hkdf::HKDF_SHA256,
        )
        .map_err(|_| Error::Crypto)?
        .fill(key.as_mut())
        .map_err(|_| Error::Crypto)?;
        Ok(key)
    }

    fn proof(&self, context: &[u8]) -> Option<[u8; 32]> {
        let prefix = b"Bluefin linked screen personal passkey v5\0";
        if context.len() != prefix.len() + 97
            || !context.starts_with(prefix)
            || context[prefix.len()] > 1
        {
            return None;
        }
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.root()?);
        hmac::sign(&key, context).as_ref().try_into().ok()
    }
    fn matches_review(&self, peer: Peer, role: ScreenRole, requested: Permissions) -> bool {
        #[cfg(feature = "apple-core")]
        if let Authority::Personal { review: Some(details), .. } = &self.authority {
            return details.peer == peer && details.role == role
                && requested.bits() & !details.requested.bits() == 0;
        }
        let _ = (peer, role, requested);
        true
    }
    pub fn pin(&self) -> Result<Peer> {
        Ok(Peer {
            endpoint_id: self.device.listener_endpoint_id()?,
            certificate_sha256: self.device.certificate_sha256(),
        })
    }
}

/// One outstanding credit per compressed frame. Drop raw frames when credits
/// are exhausted. Dropping an already encoded delta would corrupt the stream.
#[derive(Default)]
struct Queue {
    data: VecDeque<Vec<u8>>,
    encoding: VecDeque<Instant>,
    submitted: VecDeque<Instant>,
    receipts: u8,
    min_us: Option<u64>,
    fps: u32,
    acknowledged: u64,
    last_rtt_us: u64,
    extras: services::Realtime,
}
impl Queue {
    fn window(&self) -> usize {
        let Some(min) = self.min_us else { return 2 };
        let period = 1_000_000_u64.div_ceil(u64::from(self.fps.max(1)));
        let baseline = min
            .div_ceil(period)
            .saturating_add(1)
            .clamp(2, u64::from(MAX_IN_FLIGHT));
        // With a short frame interval the two hardware slots can consume the
        // whole window, even when compression and peer consumption keep up.
        // Allow one overlapping packet only while the peer is keeping up.
        if period <= 16_667 && self.last_rtt_us < 2 * period {
            return (baseline as usize).max(3);
        }
        baseline as usize
    }
    fn available(&self, encoding: usize) -> bool {
        let limit = self.window();
        has_frame_credit(
            encoding.saturating_add(self.encoding.len()),
            self.submitted.len(),
            limit,
        )
    }
}

#[derive(Default)]
pub struct Call {
    browser: browser::Gate,
    claimed: AtomicBool,
    stopped: AtomicBool,
    connected: AtomicBool,
    encoder_claimed: AtomicBool,
    state: Mutex<Queue>,
    wake: Arc<Notify>,
    stop: Notify,
}

#[derive(Debug, Clone, Copy)]
pub struct Path {
    pub relayed: Option<bool>,
    pub handshake_us: u64,
}

struct Retire<'a>(&'a Call);
impl Drop for Retire<'_> {
    fn drop(&mut self) {
        self.0.revoke()
    }
}

impl Call {
    pub fn revoke(&self) {
        self.stopped.store(true, Ordering::Release);
        self.browser.cancel();
        self.stop.notify_one();
        self.wake.notify_one();
        if let Ok(mut q) = self.state.lock() {
            // A producer may have observed connected() before taking this lock.
            q.fps = 0;
            q.data.clear();
            q.encoding.clear();
            q.submitted.clear();
            q.receipts = 0;
            q.extras = services::Realtime::default();
        }
    }
    pub fn ended(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    pub fn connected(&self) -> bool {
        !self.ended() && self.connected.load(Ordering::Acquire)
    }
    pub fn receipts(&self) -> (u64, u64) {
        self.state
            .lock()
            .map_or((0, 0), |q| (q.acknowledged, q.last_rtt_us))
    }
    fn next(&self) -> Option<Vec<u8>> {
        let mut q = self.state.lock().ok()?;
        if self.ended() {
            return None;
        }
        if q.receipts > 0 {
            q.receipts -= 1;
            return Some(RENDERED.to_vec());
        }
        // The signed grant always precedes media. Receipts precede input.
        if !q.data.front().is_some_and(|v| v.first() == Some(&1))
            && let Some(packet) = q.extras.pop()
        {
            // An expired input edge or withdrawn grant is terminal, not a
            // clean disconnect eligible for a new viewer attempt. Unlock
            // before revoke clears the rest of the call's owned queues.
            if packet.is_none() {
                drop(q);
                self.revoke();
            }
            return packet;
        }
        Some(q.data.pop_front().unwrap_or_default())
    }
    fn ack(&self, bytes: &[u8]) -> bool {
        if self.ended() {
            return false;
        }
        if bytes == [0] {
            return true;
        }
        if bytes != RENDERED {
            return false;
        }
        let Ok(mut q) = self.state.lock() else {
            return false;
        };
        let Some(t) = q.submitted.pop_front() else {
            return false;
        };
        let us = t.elapsed().as_micros() as u64;
        q.last_rtt_us = us;
        q.min_us = Some(q.min_us.map_or(us, |old| old.min(us)));
        q.acknowledged += 1;
        true
    }
    /// Only a live, single host-side producer can obtain a slot.
    pub fn can_encode(&self) -> bool {
        self.connected()
            && self
                .state
                .lock()
                .is_ok_and(|q| q.fps != 0 && q.available(0))
    }
    fn claim_encoder(&self) -> bool {
        self.state.lock().is_ok_and(|q| {
            self.connected() && q.fps != 0 && !self.encoder_claimed.swap(true, Ordering::AcqRel)
        })
    }
    /// Reserve transport capacity before hardware sees the raw picture. Its
    /// completion transfers the same credit, including its admission time.
    fn reserve_encoding(&self) -> bool {
        let Ok(mut q) = self.state.lock() else {
            return false;
        };
        if !self.connected() || q.fps == 0 || !q.available(0) {
            return false;
        }
        q.encoding.push_back(Instant::now());
        true
    }
    // The serial capture producer cancels the newest reservation when
    // VideoToolbox refuses an input before accepting ownership.
    fn cancel_encoding(&self) {
        if let Ok(mut q) = self.state.lock() {
            q.encoding.pop_back();
        }
    }
    // Ordered delivery retires the oldest reservation even when the encoded
    // picture cannot be sent. It will never have a renderer acknowledgement.
    fn discard_encoding(&self) -> bool {
        self.state.lock().is_ok_and(|mut q| {
            self.connected() && q.fps != 0 && q.encoding.pop_front().is_some()
        })
    }
    fn complete_encoding(&self, frame: Vec<u8>) -> bool {
        if Sample::parse(&frame).is_none() {
            return false;
        }
        let Ok(mut q) = self.state.lock() else {
            return false;
        };
        if !self.connected() || q.fps == 0 {
            return false;
        }
        let Some(admitted) = q.encoding.pop_front() else {
            return false;
        };
        q.submitted.push_back(admitted);
        q.data.push_back(frame);
        self.wake.notify_one();
        true
    }
    /// The capture queue is serial. An unexpected full queue after encode
    /// retires the call instead of silently losing a required reference frame.
    pub fn submit(&self, frame: Vec<u8>) -> bool {
        if !self.connected() || Sample::parse(&frame).is_none() {
            return false;
        }
        let Ok(mut q) = self.state.lock() else {
            return false;
        };
        if self.ended()
            || q.fps == 0
            || !has_frame_credit(
                q.encoding.len(),
                q.submitted.len(),
                usize::from(MAX_IN_FLIGHT),
            )
        {
            return false;
        }
        q.submitted.push_back(Instant::now());
        q.data.push_back(frame);
        self.wake.notify_one();
        true
    }
    fn deliver(&self, bytes: &[u8], decode: &mut impl FnMut(Sample<'_>) -> bool) -> bool {
        if self.ended() {
            return false;
        }
        if bytes == [0] || matches!(bytes, [1, 0..=3]) {
            return true;
        }
        let Some(sample) = Sample::parse(bytes) else {
            return false;
        };
        if !decode(sample) {
            return false;
        }
        let Ok(mut q) = self.state.lock() else {
            return false;
        };
        if self.ended() || q.receipts >= MAX_IN_FLIGHT {
            return false;
        }
        q.extras.decoded = true;
        q.receipts += 1;
        self.wake.notify_one();
        true
    }
    async fn until_stopped<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        tokio::select! {
            biased;
            _ = self.stop.notified() => Err(Error::Closed),
            result = work => result,
        }
    }
    #[allow(clippy::too_many_arguments)]
    async fn run(
        &self,
        owner: &Owner,
        link: &LinkedScreen,
        role: ScreenRole,
        peer: Peer,
        ready: impl FnOnce(Path),
        mut decode: impl FnMut(Sample<'_>, &dyn Fn() -> Option<bool>) -> bool,
        mut services: Services<impl FnMut(i64, &[u8]) -> bool>,
    ) -> Result<()> {
        if !owner.matches_review(peer, role, services.allowed) {
            return Err(Error::Authentication);
        }
        let start = Instant::now();
        // Keep the large Connect handshake off the capture and UI worker stacks.
        let channel = match &owner.authority {
            #[cfg(feature = "apple-core")]
            Authority::Personal { ledger, policy, .. } => {
                Box::pin(link.personal_channel(ledger, policy.clone())).await?
            }
            Authority::Native(_) => {
                Box::pin(link.channel(|ctx| {
                    std::future::ready(if self.ended() {
                        None
                    } else {
                        owner.proof(&ctx)
                    })
                }))
                .await?
            }
            Authority::Browser(pin) => {
                let spec = browser::Scope::new(*pin, owner.pin()?, peer, role, services.allowed)?;
                Box::pin(link.interactive_channel(|ctx| self.browser.prove(spec, ctx))).await?
            }
        };
        let stream = channel
            .negotiate_native(services.allowed)
            .await
            .ok_or(Error::Authentication)?;
        {
            let mut q = self.state.lock().map_err(|_| Error::Closed)?;
            if self.ended() {
                return Err(Error::Closed);
            }
            q.extras.allowed = stream.permissions();
            if role == ScreenRole::Share {
                q.data.push_back(stream.permissions().display().to_vec());
            }
            self.connected.store(true, Ordering::Release);
        }
        // The local adapter can use only the intersection, even after a
        // successful authentication with a more permissive local offer.
        services.allowed = stream.permissions();
        let mut accepted = true;
        ready(Path {
            relayed: stream.relayed(),
            handshake_us: start.elapsed().as_micros() as u64,
        });
        stream
            .run(
                || self.next(),
                |bytes, path| {
                    if self.ended() {
                        return false;
                    }
                    accepted = match (role, bytes) {
                        (ScreenRole::View, [12, ..]) => {
                            Audio::parse(bytes).is_some_and(|a| (services.receive)(a.pts_us, a.pcm))
                        }
                        (ScreenRole::Share, [4, action @ ..]) => services.input(action),
                        (ScreenRole::View, _) => self.deliver(bytes, &mut |s| decode(s, path)),
                        (ScreenRole::Share, _) => self.ack(bytes),
                    };
                    accepted
                },
                self.wake.clone(),
            )
            .await;
        // A failed local adapter or release must never look like an ordinary
        // disconnect to a host waiting to re-open an approved share.
        if !services.finish() || !accepted || self.ended() {
            return Err(Error::Closed);
        }
        Ok(())
    }
    /// The caller supplies the exact reviewed peer after local display selection.
    pub async fn host(
        &self,
        owner: &Owner,
        peer: Peer,
        relays: Vec<String>,
        fps: u32,
        listening: impl FnOnce(PeerRoute),
        ready: impl FnOnce(Path),
    ) -> Result<()> {
        Box::pin(self.host_with(
            owner,
            peer,
            relays,
            fps,
            listening,
            ready,
            Services::disabled(),
        ))
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn host_with(
        &self,
        owner: &Owner,
        peer: Peer,
        relays: Vec<String>,
        fps: u32,
        listening: impl FnOnce(PeerRoute),
        ready: impl FnOnce(Path),
        services: Services<impl FnMut(i64, &[u8]) -> bool>,
    ) -> Result<()> {
        if self.claimed.swap(true, Ordering::AcqRel) {
            return Err(Error::Closed);
        }
        let retire = Retire(self);
        if self.ended()
            || !(1..=1000).contains(&fps)
            || peer.endpoint_id == [0; 32]
            || peer.certificate_sha256 == [0; 32]
            || peer.endpoint_id == owner.pin()?.endpoint_id
            || !owner.matches_review(peer, ScreenRole::Share, services.allowed)
        {
            return Err(Error::InvalidFields);
        }
        {
            let mut q = self.state.lock().map_err(|_| Error::Closed)?;
            if self.ended() {
                return Err(Error::Closed);
            }
            q.fps = fps;
        }
        let inbox = self
            .until_stopped(ScreenInbox::listen(&owner.device, relays))
            .await?;
        let result = self
            .until_stopped(async {
                listening(inbox.peer_route()?);
                let link = loop {
                    match Box::pin(inbox.next(&[peer])).await {
                        // The inbox already refused an unrelated outer identity.
                        // Only the selected device gets a single authentication attempt.
                        Err(Error::Authentication) => continue,
                        Ok((_, link)) => break link,
                        Err(error) => return Err(error),
                    }
                };
                self.run(
                    owner,
                    &link,
                    ScreenRole::Share,
                    peer,
                    ready,
                    |_, _| false,
                    services,
                )
                .await
            })
            .await;
        // Stop capture before awaiting transport cleanup, even on a peer
        // disconnect. Close only the screen lease, outside the stop race.
        drop(retire);
        inbox.close().await;
        result
    }
    pub async fn view(
        &self,
        owner: &Owner,
        route: PeerRoute,
        relays: Vec<String>,
        ready: impl FnOnce(Path),
        decode: impl FnMut(Sample<'_>, &dyn Fn() -> Option<bool>) -> bool,
    ) -> Result<()> {
        Box::pin(self.view_with(owner, route, relays, ready, decode, Services::disabled())).await
    }

    pub async fn view_with(
        &self,
        owner: &Owner,
        route: PeerRoute,
        relays: Vec<String>,
        ready: impl FnOnce(Path),
        decode: impl FnMut(Sample<'_>, &dyn Fn() -> Option<bool>) -> bool,
        services: Services<impl FnMut(i64, &[u8]) -> bool>,
    ) -> Result<()> {
        if self.claimed.swap(true, Ordering::AcqRel) {
            return Err(Error::Closed);
        }
        let retire = Retire(self);
        if self.ended() {
            return Err(Error::Closed);
        }
        if !owner.matches_review(route.peer, ScreenRole::View, services.allowed) {
            return Err(Error::Authentication);
        }
        let peer = route.peer;
        let link = self
            .until_stopped(Box::pin(LinkedScreen::open(
                &owner.device,
                relays,
                route,
                ScreenRole::View,
            )))
            .await?;
        let result = self
            .until_stopped(self.run(
                owner,
                &link,
                ScreenRole::View,
                peer,
                ready,
                decode,
                services,
            ))
            .await;
        drop(retire);
        link.close().await;
        result
    }
}

mod bridge;

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{Duration, timeout};

    fn owner(key: u8) -> Owner {
        Owner::new(
            DeviceIdentity::generate().unwrap(),
            Zeroizing::new([key; 32]),
        )
        .unwrap()
    }

    pub(super) fn keyframe() -> Vec<u8> {
        let mut idr = vec![11, 1, 0, 0, 0, 0, 0, 0, 0, 1];
        idr.extend([
            0, 0, 0, 2, 0x67, 1, 0, 0, 0, 2, 0x68, 1, 0, 0, 0, 2, 0x65, 1,
        ]);
        idr
    }

    // Use the same wildcard binding as the Apple mesh and ScreenInbox. Keep the
    // mesh alive across calls so the confirmed route belongs to the installation.
    async fn pair(host: &Owner, viewer: &Owner) -> (PeerRoute, PeerRoute) {
        use mesh_connect::native::{
            RelayPolicy,
            device_link::{ClaimAction, ClaimState, DeviceLinkHost, claim},
        };

        let issuer = DeviceLinkHost::issue(&host.device, ([0; 4], 0).into(), vec![])
            .await
            .unwrap();
        let invite = issuer.invitation();
        let request = |action| {
            claim(
                invite,
                &viewer.device,
                RelayPolicy::direct_only(),
                [1; 16],
                action,
            )
        };
        assert_eq!(
            request(ClaimAction::Prepare).await.unwrap().0,
            ClaimState::Prepared
        );
        assert_eq!(
            request(ClaimAction::Confirm).await.unwrap().0,
            ClaimState::Pending
        );
        let recipient = issuer.seal(None).unwrap().peer.unwrap();
        assert_eq!(recipient, viewer.pin().unwrap());
        issuer.seal(Some(recipient)).unwrap();
        let (state, sender) = request(ClaimAction::Confirm).await.unwrap();
        assert_eq!(state, ClaimState::Confirmed);
        assert_eq!(sender, host.pin().unwrap());
        assert_eq!(
            request(ClaimAction::Acknowledge).await.unwrap(),
            (ClaimState::Confirmed, sender)
        );
        assert!(issuer.status().unwrap().replaceable);
        let observed = issuer.peer_address().unwrap().unwrap();
        let to_host = PeerRoute {
            peer: sender,
            direct_addresses: invite.direct_addresses.clone(),
            relay_urls: invite.relay_urls.clone(),
        };
        let to_viewer = PeerRoute {
            peer: recipient,
            direct_addresses: observed.direct_addresses,
            relay_urls: observed.relay_urls,
        };
        issuer.retire().await;
        (to_host, to_viewer)
    }

    enum Case {
        DisconnectViewer,
        WrongKey,
        StopHost,
    }

    async fn call_once(a: &Owner, b: &Owner, pin: Peer, saved: &PeerRoute, case: Case) {
        let host = Call::default();
        let viewer = Call::default();
        let denied = matches!(case, Case::WrongKey);
        let (tx, rx) = tokio::sync::oneshot::channel();
        let hosting = host.host(
            a,
            pin,
            vec![],
            60,
            |bound| {
                assert_eq!(bound.peer, saved.peer);
                assert!(
                    saved
                        .direct_addresses
                        .iter()
                        .any(|addr| bound.direct_addresses.contains(addr))
                );
                tx.send(()).unwrap();
            },
            |path| {
                assert!(!denied && host.can_encode());
                assert_eq!(path.relayed, Some(false));
                assert!(host.submit(keyframe()));
            },
        );
        let mut decoded = 0;
        let viewing = async {
            rx.await.unwrap();
            if matches!(case, Case::DisconnectViewer) {
                // A second screen listener must leave the first lease intact.
                let duplicate = Call::default();
                let result = duplicate
                    .host(a, pin, vec![], 60, |_| panic!(), |_| panic!())
                    .await;
                assert!(matches!(result, Err(Error::ServiceInUse)));
                assert!(duplicate.ended() && !host.ended());

                // The same personal key on another device grants no access
                // and its refused connection must leave the host listening.
                let other = Call::default();
                assert!(
                    other
                        .view(
                            &owner(4),
                            saved.clone(),
                            vec![],
                            |_| panic!(),
                            |_, _| panic!()
                        )
                        .await
                        .is_err()
                );
                assert!(other.ended() && !host.ended());
            }
            let view = viewer.view(
                b,
                saved.clone(),
                vec![],
                |_| assert!(!denied && viewer.connected()),
                |sample, _| {
                    assert_eq!(sample.pts_us, 1);
                    decoded += 1;
                    if matches!(case, Case::StopHost) {
                        host.revoke();
                    }
                    true
                },
            );
            if matches!(case, Case::DisconnectViewer) {
                // Drop the viewer future mid-stream, without an explicit stop.
                tokio::select! {
                    result = view => panic!("viewer ended before receipt: {result:?}"),
                    _ = async {
                        while host.receipts().0 == 0 {
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                    } => {}
                }
            } else {
                assert_eq!(view.await.is_err(), denied);
            }
        };
        let (result, ()) = tokio::join!(hosting, viewing);
        match case {
            Case::WrongKey => assert!(matches!(result, Err(Error::Authentication))),
            Case::DisconnectViewer => {
                result.unwrap();
                assert_eq!(host.receipts().0, 1);
            }
            Case::StopHost => assert!(matches!(result, Err(Error::Closed))),
        }
        assert_eq!(decoded, usize::from(!denied));
        for call in [&host, &viewer] {
            assert!(call.ended() && !call.connected() && !call.can_encode());
            assert!(!call.submit(keyframe()));
            let q = call.state.lock().unwrap();
            assert_eq!(q.fps, 0);
            assert!(q.data.is_empty() && q.submitted.is_empty() && q.receipts == 0);
        }
    }

    #[tokio::test]
    async fn confirmed_route_survives_disconnect_denial_and_listener_restart() {
        use mesh_connect::native::mesh_runtime::MeshRuntime;
        timeout(Duration::from_secs(90), async {
            let bind = ([0; 4], 0).into();
            let a = owner(4);
            let b = owner(4);
            let server = MeshRuntime::start(&a.device, bind, vec![]).await.unwrap();
            let client = MeshRuntime::start(&b.device, bind, vec![]).await.unwrap();
            let (saved, recipient) = pair(&a, &b).await;
            server.set_peers(vec![recipient.clone()]).await.unwrap();
            client.set_peers(vec![saved.clone()]).await.unwrap();

            call_once(&a, &b, recipient.peer, &saved, Case::DisconnectViewer).await;
            let wrong = Owner::new(b.device.clone(), Zeroizing::new([3; 32])).unwrap();
            call_once(&a, &wrong, recipient.peer, &saved, Case::WrongKey).await;
            call_once(&a, &b, recipient.peer, &saved, Case::StopHost).await;
            assert_eq!(server.status().await.unwrap().peers[0].route, recipient);
            server.shutdown().await;

            // Keep the old direct hint stale, even if the OS reuses ports.
            let old_port = saved.direct_addresses[0].port();
            let retired = (std::net::Ipv4Addr::UNSPECIFIED, old_port);
            let reserved = timeout(Duration::from_secs(3), async {
                loop {
                    match tokio::net::UdpSocket::bind(retired).await {
                        Ok(socket) => break socket,
                        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                        Err(e) => panic!("could not reserve retired port: {e}"),
                    }
                }
            })
            .await
            .expect("the final Connect lease must release its socket");
            let stale = Call::default();
            let stop = async {
                // Revoke after the stale dial actually reaches the retired port.
                let mut packet = [0; 2048];
                reserved.recv_from(&mut packet).await.unwrap();
                stale.revoke();
            };
            let (dial, ()) = timeout(Duration::from_secs(5), async {
                tokio::join!(
                    stale.view(&b, saved.clone(), vec![], |_| panic!(), |_, _| panic!()),
                    stop
                )
            })
            .await
            .expect("stop must interrupt a stale direct dial");
            assert!(matches!(dial, Err(Error::Closed)));
            assert!(stale.ended() && !stale.connected());

            let seed = a.device.export_seed();
            drop(a);
            let restored = Owner::new(
                DeviceIdentity::from_seed(*seed).unwrap(),
                Zeroizing::new([4; 32]),
            )
            .unwrap();
            let server = MeshRuntime::start(&restored.device, bind, vec![])
                .await
                .unwrap();
            server.set_peers(vec![recipient.clone()]).await.unwrap();
            let refreshed = client
                .probe_discovered_peer(&server.device_announcement().unwrap())
                .await
                .unwrap();
            assert_eq!(refreshed.peer, saved.peer);
            assert!(
                refreshed
                    .direct_addresses
                    .iter()
                    .all(|addr| addr.port() != old_port)
            );
            assert_eq!(client.status().await.unwrap().peers[0].route, saved);
            client.set_peers(vec![refreshed.clone()]).await.unwrap();
            call_once(&restored, &b, recipient.peer, &refreshed, Case::StopHost).await;
            server.shutdown().await;
            client.shutdown().await;
        })
        .await
        .expect("paired calls and installation cleanup must be bounded");
    }

    #[tokio::test]
    async fn direct_link_requires_matching_owner_and_releases_on_revoke() {
        for same in [false, true] {
            let host = Call::default();
            let viewer = Call::default();
            let a = owner(4);
            let b = owner(if same { 4 } else { 3 });
            let (tx, rx) = tokio::sync::oneshot::channel();
            let ready = AtomicBool::new(false);
            let received = AtomicBool::new(false);
            let host_task = host.host(
                &a,
                b.pin().unwrap(),
                vec![],
                120,
                |route| {
                    let _ = tx.send(route);
                },
                |path| {
                    assert!(same);
                    assert_eq!(path.relayed, Some(false));
                    ready.store(true, Ordering::Release);
                    assert!(host.can_encode());
                    assert!(host.submit(keyframe()));
                },
            );
            let view_task = async {
                let route = rx.await.unwrap();
                viewer
                    .view(
                        &b,
                        route,
                        vec![],
                        |_| assert!(same),
                        |sample, path| {
                            assert_eq!(path(), Some(false));
                            assert_eq!(sample.pts_us, 1);
                            received.store(true, Ordering::Release);
                            viewer.revoke();
                            true
                        },
                    )
                    .await
            };
            let (x, y) = timeout(Duration::from_secs(30), async {
                tokio::join!(host_task, view_task)
            })
            .await
            .unwrap();
            if !same {
                assert!(x.is_err() && y.is_err())
            }
            assert_eq!(received.load(Ordering::Acquire), same);
            assert_eq!(ready.load(Ordering::Acquire), same);
            assert!(host.ended() && viewer.ended() && !host.can_encode());
        }
    }

    #[tokio::test]
    async fn invalid_or_self_pin_cannot_start_listening() {
        let host = owner(4);
        let local = host.pin().unwrap();
        let peer = owner(4).pin().unwrap();
        for invalid in [
            Peer {
                endpoint_id: [0; 32],
                ..peer
            },
            Peer {
                certificate_sha256: [0; 32],
                ..peer
            },
            Peer {
                endpoint_id: local.endpoint_id,
                ..peer
            },
        ] {
            let call = Call::default();
            let result = call
                .host(&host, invalid, vec![], 60, |_| panic!(), |_| panic!())
                .await;
            assert!(matches!(result, Err(Error::InvalidFields)));
            assert!(call.ended());
        }
    }

    #[tokio::test]
    async fn stop_while_listening_ends_call_and_cannot_be_reused() {
        let host = Call::default();
        let a = owner(4);
        let b = owner(4);
        let pin = b.pin().unwrap();
        let outcome = host
            .host(&a, pin, vec![], 60, |_| host.revoke(), |_| panic!())
            .await;
        assert!(outcome.is_err());
        assert!(
            host.host(&a, pin, vec![], 60, |_| panic!(), |_| panic!())
                .await
                .is_err()
        );
    }
    #[test]
    fn recovery_capability_is_pair_role_certificate_and_owner_specific() {
        let a = owner(7);
        let b = owner(7);
        let other = owner(7);
        let host = a.pin().unwrap();
        let viewer = b.pin().unwrap();
        let grant = a.saved_share_key(viewer, true).unwrap();
        assert!(grant.as_slice() == b.saved_share_key(host, false).unwrap().as_slice());
        assert!(grant.as_slice() != a.root().unwrap());
        assert!(grant.as_slice() != a.saved_share_key(viewer, false).unwrap().as_slice());
        assert!(grant.as_slice() != other.saved_share_key(host, false).unwrap().as_slice());
        let mut changed = viewer;
        changed.certificate_sha256[0] ^= 1;
        assert!(grant.as_slice() != a.saved_share_key(changed, true).unwrap().as_slice());
        let stranger = Owner::new(b.device, Zeroizing::new([9; 32])).unwrap();
        assert!(grant.as_slice() != stranger.saved_share_key(host, false).unwrap().as_slice());
        assert!(a.saved_share_key(host, true).is_err());
    }

    #[tokio::test]
    async fn restored_host_uses_fresh_peer_proof_and_rejects_other_owner() {
        let a = owner(4);
        let b = owner(4);
        use mesh_connect::native::mesh_runtime::MeshRuntime;
        let server = MeshRuntime::start(&a.device, ([0; 4], 0).into(), vec![])
            .await
            .unwrap();
        let client = MeshRuntime::start(&b.device, ([0; 4], 0).into(), vec![])
            .await
            .unwrap();
        let (route, peer) = pair(&a, &b).await;
        server.set_peers(vec![peer]).await.unwrap();
        client.set_peers(vec![route.clone()]).await.unwrap();
        let view_pin = b.pin().unwrap();
        let host_pin = a.pin().unwrap();
        let key = a.saved_share_key(view_pin, true).unwrap();
        let viewer = b.saved_share_key(host_pin, false).unwrap();
        let restored = Owner::new(
            DeviceIdentity::from_seed(*a.device.export_seed()).unwrap(),
            key,
        )
        .unwrap();
        drop(a);
        let wrong = Owner::new(
            DeviceIdentity::from_seed(*b.device.export_seed()).unwrap(),
            Zeroizing::new([1; 32]),
        )
        .unwrap();
        let b = Owner::new(b.device, viewer).unwrap();
        timeout(Duration::from_secs(60), async {
            call_once(&restored, &wrong, view_pin, &route, Case::WrongKey).await;
            call_once(&restored, &b, view_pin, &route, Case::StopHost).await;
        })
        .await
        .unwrap();
        server.shutdown().await;
        client.shutdown().await;
    }

    #[tokio::test]
    async fn signed_rights_gate_pcm_and_held_input_on_direct_connect() {
        for (host_bits, view_bits) in [(0, 3), (1, 2), (2, 3), (3, 1), (3, 3), (1, 1)] {
            let fail_button = (host_bits, view_bits) == (1, 1);
            let a = owner(7);
            let b = owner(7);
            let host = Call::default();
            let viewer = Call::default();
            let want = Permissions::new(host_bits & view_bits).unwrap();
            let (tx, rx) = tokio::sync::oneshot::channel();
            let mut events = Vec::new();
            let mut pcm = 0;
            let heard = Notify::new();
            let hosting = host.host_with(
                &a,
                b.pin().unwrap(),
                vec![],
                60,
                |route| {
                    tx.send(route).unwrap();
                },
                |path| {
                    assert_eq!(path.relayed, Some(false));
                    assert_eq!(host.permissions(), want);
                    assert!(!host.input(&[1]));
                    assert!(host.submit(keyframe()));
                },
                Services::new(Permissions::new(host_bits).unwrap(), |_, bytes| {
                    events.push(bytes.to_vec());
                    if bytes == [1] && !fail_button {
                        host.revoke();
                    }
                    !(fail_button && bytes == [3, 1, 1])
                }),
            );
            let viewing = async {
                viewer
                    .view_with(
                        &b,
                        rx.await.unwrap(),
                        vec![],
                        |_| {
                            assert_eq!(viewer.permissions(), want);
                            assert!(!viewer.input(&[1]));
                        },
                        |s, _| {
                            assert_eq!(s.pts_us, 1);
                            true
                        },
                        Services::new(Permissions::new(view_bits).unwrap(), |pts, bytes| {
                            assert_eq!(pts, 22);
                            assert_eq!(bytes, &[11; 1920]);
                            pcm += 1;
                            heard.notify_one();
                            true
                        }),
                    )
                    .await
            };
            let controller = async {
                while host.receipts().0 == 0 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                // Start sound after the signed display has cleared the wire.
                // On an overloaded builder the initial signature can exceed
                // the 40 ms audio queue lifetime. Never lengthen that budget.
                assert_eq!(host.audio(22, &[11; 1920]), want.audio());
                if want.audio() {
                    heard.notified().await;
                }
                assert!(!viewer.audio(33, &[0; 8]));
                if want.input() {
                    for action in [&[4, 0, 12, 23, 34][..], &[2, 4, 1], &[3, 1, 1], &[1]] {
                        assert!(viewer.input(action));
                    }
                } else {
                    assert!(!viewer.input(&[2, 4, 1]));
                    viewer.revoke();
                }
            };
            let (result, _, ()) = timeout(Duration::from_secs(15), async {
                tokio::join!(hosting, viewing, controller)
            })
            .await
            .unwrap();
            if fail_button {
                assert!(matches!(result, Err(Error::Closed)));
            }
            assert!(viewer.ended() && host.ended());
            assert!(!viewer.input(&[1]) && !host.audio(32, &[0; 4]));
            assert_eq!(host.permissions().bits() | viewer.permissions().bits(), 0);
            assert_eq!(pcm, usize::from(want.audio()));
            if want.input() {
                assert_eq!(
                    events,
                    [
                        vec![4, 0, 12, 23, 34],
                        vec![2, 4, 1],
                        vec![3, 1, 1],
                        vec![1]
                    ]
                );
            } else {
                assert!(events.is_empty());
            }
        }
    }
}

#[cfg(all(test, feature = "apple-core"))]
mod personal_tests;

#[cfg(feature = "apple-core")]
pub mod personal_review;

#[cfg(all(test, feature = "apple-core"))]
mod personal_abi_tests;

#[cfg(feature = "apple-core")]
pub mod personal_custody;

#[cfg(all(test,feature="apple-core"))]
mod personal_join_tests;

#[cfg(feature="apple-core")]
pub mod personal_join_bridge;

#[cfg(feature="apple-core")]
pub mod personal_bootstrap_bridge;

#[cfg(all(test,feature="apple-core"))]
mod personal_bootstrap_tests;
