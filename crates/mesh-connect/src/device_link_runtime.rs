//! Transport adapters for the same durable /2 enrollment state machine.
use super::{DeviceIdentity, PqcConnection, PqcEndpoint, RelayPolicy};
use crate::MAX_DEVICE_INVITE_SECONDS;
#[cfg(not(target_arch = "wasm32"))]
use crate::device_link::Delivery;
use crate::device_link::{
    Claim, DELIVERY_RETENTION_MS, Enrollment, MAX_CONNECTIONS, Receipt, Reservation, SavedReceipt,
    validate_claim_window,
};
pub use crate::device_link::{
    ClaimAction, ClaimState, IssueState, IssueStatus, IssuerSnapshot, Peer, SERVICE,
};
use crate::{
    ConnectInvite, DEFAULT_CONNECT_WINDOW_SECONDS, Error, InviteIntent, Result, ServerAddress,
};
#[cfg(target_arch = "wasm32")]
use n0_future::{
    task::{JoinHandle, JoinSet, spawn},
    time::{Instant, SystemTime, sleep_until, timeout},
};
use std::{
    future::Future,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
#[cfg(not(target_arch = "wasm32"))]
use std::{net::SocketAddr, time::SystemTime};
use subtle::ConstantTimeEq;
#[cfg(not(target_arch = "wasm32"))]
use tokio::{
    task::{JoinHandle, JoinSet, spawn},
    time::{Instant, sleep_until, timeout},
};

#[path = "device_link_manual.rs"]
mod manual;
pub use manual::web_match;
pub use manual::{manual_code, normalize_manual_code, resolve_manual_code};

struct Authority {
    receipts: Vec<SavedReceipt>,
    last_receipt: Option<Instant>,
    deadline: Instant,
    delivery_deadline: Instant,
    invitation_id: [u8; 32],
    secret: [u8; 32],
    enrollment: Mutex<Enrollment>,
    route_policy: RelayPolicy,
    peer_address: Mutex<Option<ServerAddress>>,
    durable: bool,
    manual_worker: Mutex<Option<JoinHandle<()>>>,
    revision: AtomicU64,
    persisted_revision: AtomicU64,
    active_receipts: AtomicU64,
}

impl Authority {
    fn deadline_for(&self, enrollment: Enrollment) -> Instant {
        if enrollment.has_confirmed() {
            self.delivery_deadline
        } else {
            self.deadline
        }
    }
}

pub struct DeviceLinkHost {
    invitation: ConnectInvite,
    authority: Arc<Authority>,
    endpoint: PqcEndpoint,
    worker: JoinHandle<()>,
    bind_address: Option<std::net::SocketAddr>,
}

impl DeviceLinkHost {
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn issue(
        identity: &DeviceIdentity,
        bind: SocketAddr,
        relays: Vec<String>,
    ) -> Result<Self> {
        Self::issue_with_lifetime(identity, bind, relays, DEFAULT_CONNECT_WINDOW_SECONDS).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn issue_with_lifetime(
        identity: &DeviceIdentity,
        bind: SocketAddr,
        relays: Vec<String>,
        lifetime_seconds: u64,
    ) -> Result<Self> {
        if !(30..=MAX_DEVICE_INVITE_SECONDS).contains(&lifetime_seconds) {
            return Err(Error::InvalidFields);
        }
        let endpoint = PqcEndpoint::bind_server(identity, bind, relays, SERVICE).await?;
        Self::issue_endpoint(endpoint, lifetime_seconds, false).await
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn issue(identity: &DeviceIdentity, relays: Vec<String>) -> Result<Self> {
        Self::issue_with_lifetime(identity, relays, DEFAULT_CONNECT_WINDOW_SECONDS).await
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn issue_with_lifetime(
        identity: &DeviceIdentity,
        relays: Vec<String>,
        lifetime_seconds: u64,
    ) -> Result<Self> {
        if !(30..=MAX_DEVICE_INVITE_SECONDS).contains(&lifetime_seconds) {
            return Err(Error::InvalidFields);
        }
        let endpoint = PqcEndpoint::device_server(identity, relays, SERVICE).await?;
        Self::issue_endpoint(endpoint, lifetime_seconds, false).await
    }

    /// Receipt delivery is gated by explicit protected-journal acknowledgment.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn issue_durable_with_lifetime(
        identity: &DeviceIdentity,
        bind: SocketAddr,
        relays: Vec<String>,
        lifetime_seconds: u64,
    ) -> Result<Self> {
        if !(30..=MAX_DEVICE_INVITE_SECONDS).contains(&lifetime_seconds) {
            return Err(Error::InvalidFields);
        }
        let endpoint = PqcEndpoint::bind_server(identity, bind, relays, SERVICE).await?;
        Self::issue_endpoint(endpoint, lifetime_seconds, true).await
    }
    #[cfg(target_arch = "wasm32")]
    pub async fn issue_durable_with_lifetime(
        identity: &DeviceIdentity,
        relays: Vec<String>,
        lifetime_seconds: u64,
    ) -> Result<Self> {
        if !(30..=MAX_DEVICE_INVITE_SECONDS).contains(&lifetime_seconds) {
            return Err(Error::InvalidFields);
        }
        let endpoint = PqcEndpoint::device_server(identity, relays, SERVICE).await?;
        Self::issue_endpoint(endpoint, lifetime_seconds, true).await
    }

    fn new_invitation(address: ServerAddress, lifetime_seconds: u64) -> Result<ConnectInvite> {
        if !(30..=MAX_DEVICE_INVITE_SECONDS).contains(&lifetime_seconds) {
            return Err(Error::InvalidFields);
        }
        let invitation = ConnectInvite {
            authority_id: address.endpoint_id,
            authority_generation: 1,
            authority_epoch: random()?,
            endpoint_id: address.endpoint_id,
            server_certificate_sha256: address.server_certificate_sha256,
            invitation_id: random()?,
            secret: random()?,
            expires_at_unix_ms: now_ms()?
                .checked_add(lifetime_seconds * 1_000)
                .ok_or(Error::Expired)?,
            service: address.service,
            intent: InviteIntent::Login,
            account_hint: None,
            relay_urls: address.relay_urls,
            direct_addresses: address.direct_addresses,
        };
        invitation.validate()?;
        Ok(invitation)
    }

    /// Mint a durable issuer without constructing a socket or connecting to a
    /// library. The independent receiver policy still validates every hint.
    /// Commit this exact snapshot before restoring its listener.
    #[cfg(any(target_arch = "wasm32", test))]
    pub fn local_invitation(
        identity: &DeviceIdentity,
        relays: Vec<String>,
        lifetime_seconds: u64,
    ) -> Result<IssuerSnapshot> {
        if relays.is_empty() || relays.len() > 2 {
            return Err(Error::InvalidFields);
        }
        let policy = RelayPolicy::allowlist(relays)?;
        let address = ServerAddress {
            endpoint_id: identity.listener_endpoint_id()?,
            server_certificate_sha256: identity.certificate_sha256(),
            service: SERVICE.into(),
            relay_urls: policy.allowed.into_iter().collect(),
            direct_addresses: Vec::new(),
        };
        let snapshot = IssuerSnapshot {
            version: 1,
            invitation: Self::new_invitation(address, lifetime_seconds)?,
            revision: 1,
            enrollment: Enrollment::Open,
            peer_address: None,
            bind_address: None,
            receipts: Vec::new(),
        };
        snapshot.validate()?;
        Ok(snapshot)
    }

    async fn issue_endpoint(
        endpoint: PqcEndpoint,
        lifetime_seconds: u64,
        durable: bool,
    ) -> Result<Self> {
        #[cfg(target_arch = "wasm32")]
        let address = endpoint.server_address()?;
        #[cfg(not(target_arch = "wasm32"))]
        let address = match endpoint.ready_peer_address().await {
            Ok(address) => address,
            Err(error) => {
                endpoint.close().await;
                return Err(error);
            }
        };
        let invitation = Self::new_invitation(address, lifetime_seconds)?;
        let authority = Arc::new(Authority {
            receipts: Vec::new(),
            last_receipt: None,
            invitation_id: invitation.invitation_id,
            secret: invitation.secret,
            deadline: Instant::now() + Duration::from_secs(lifetime_seconds),
            delivery_deadline: Instant::now()
                + Duration::from_secs(lifetime_seconds)
                + Duration::from_millis(DELIVERY_RETENTION_MS),
            enrollment: Mutex::new(Enrollment::Open),
            route_policy: endpoint.relay_policy.clone(),
            peer_address: Mutex::new(None),
            durable,
            revision: AtomicU64::new(1),
            persisted_revision: AtomicU64::new(if durable { 0 } else { 1 }),
            active_receipts: AtomicU64::new(0),
            manual_worker: Mutex::new(None),
        });
        #[cfg(not(target_arch = "wasm32"))]
        let bind_address = endpoint
            .endpoint
            .bound_sockets()
            .into_iter()
            .find(|address| address.is_ipv4())
            .or_else(|| endpoint.endpoint.bound_sockets().into_iter().next());
        #[cfg(target_arch = "wasm32")]
        let bind_address = None;
        authority.start_manual(&invitation);
        let worker = spawn(serve(endpoint.clone(), Arc::clone(&authority)));
        Ok(Self {
            invitation,
            authority,
            endpoint,
            worker,
            bind_address,
        })
    }

    /// Restore the exact prior authority; never mint a replacement invitation.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn restore(
        identity: &DeviceIdentity,
        bind: SocketAddr,
        relays: Vec<String>,
        snapshot: IssuerSnapshot,
    ) -> Result<Self> {
        snapshot.validate()?;
        Self::validate_restore_identity(identity, &snapshot)?;
        let endpoint = PqcEndpoint::bind_server(
            identity,
            snapshot.bind_address.unwrap_or(bind),
            relays,
            SERVICE,
        )
        .await?;
        Self::restore_endpoint(endpoint, snapshot)
    }
    #[cfg(target_arch = "wasm32")]
    pub async fn restore(
        identity: &DeviceIdentity,
        relays: Vec<String>,
        snapshot: IssuerSnapshot,
    ) -> Result<Self> {
        snapshot.validate()?;
        Self::validate_restore_identity(identity, &snapshot)?;
        let endpoint = PqcEndpoint::device_server(identity, relays, SERVICE).await?;
        Self::restore_endpoint(endpoint, snapshot)
    }
    fn validate_restore_identity(
        identity: &DeviceIdentity,
        snapshot: &IssuerSnapshot,
    ) -> Result<()> {
        if snapshot.invitation.endpoint_id != identity.listener_endpoint_id()?
            || snapshot.invitation.server_certificate_sha256 != identity.certificate_sha256()
        {
            return Err(Error::Authentication);
        }
        Ok(())
    }
    fn restore_endpoint(endpoint: PqcEndpoint, snapshot: IssuerSnapshot) -> Result<Self> {
        let now = now_ms()?;
        let remaining = snapshot.invitation.expires_at_unix_ms.saturating_sub(now);
        let delivery_remaining = snapshot
            .invitation
            .expires_at_unix_ms
            .checked_add(DELIVERY_RETENTION_MS)
            .ok_or(Error::Expired)?
            .saturating_sub(now);
        let authority = Arc::new(Authority {
            last_receipt: snapshot
                .receipts
                .iter()
                .map(|r| r.until)
                .max()
                .map(|until| {
                    Instant::now()
                        + Duration::from_millis(
                            until
                                .saturating_sub(now)
                                .min(MAX_DEVICE_INVITE_SECONDS * 1_000 + DELIVERY_RETENTION_MS),
                        )
                }),
            receipts: snapshot.receipts,
            invitation_id: snapshot.invitation.invitation_id,
            secret: snapshot.invitation.secret,
            deadline: Instant::now()
                + Duration::from_millis(remaining.min(MAX_DEVICE_INVITE_SECONDS * 1_000)),
            delivery_deadline: Instant::now()
                + Duration::from_millis(
                    delivery_remaining
                        .min(MAX_DEVICE_INVITE_SECONDS * 1_000 + DELIVERY_RETENTION_MS),
                ),
            enrollment: Mutex::new(snapshot.enrollment),
            route_policy: endpoint.relay_policy.clone(),
            peer_address: Mutex::new(snapshot.peer_address),
            durable: true,
            revision: AtomicU64::new(snapshot.revision),
            persisted_revision: AtomicU64::new(snapshot.revision),
            active_receipts: AtomicU64::new(0),
            manual_worker: Mutex::new(None),
        });
        authority.start_manual(&snapshot.invitation);
        let worker = spawn(serve(endpoint.clone(), authority.clone()));
        Ok(Self {
            invitation: snapshot.invitation,
            authority,
            endpoint,
            worker,
            bind_address: snapshot.bind_address,
        })
    }
    /// Capture before a protected store CAS, then call persisted with that exact
    /// object. Callers must repeat if a concurrent network phase advances it.
    pub fn snapshot(&self) -> Result<IssuerSnapshot> {
        let enrollment = self
            .authority
            .enrollment
            .lock()
            .map_err(|_| Error::Closed)?;
        Ok(IssuerSnapshot {
            version: 1,
            invitation: self.invitation.clone(),
            revision: self.authority.revision.load(Ordering::Acquire),
            enrollment: *enrollment,
            peer_address: self
                .authority
                .peer_address
                .lock()
                .map_err(|_| Error::Closed)?
                .clone(),
            bind_address: self.bind_address,
            receipts: self.authority.receipts.clone(),
        })
    }
    /// Only the exact latest snapshot can authorize a wire receipt. A stale
    /// revision returns InvalidMessage so the adapter can save the newer one.
    pub fn persisted(&self, snapshot: &IssuerSnapshot) -> Result<()> {
        snapshot.validate()?;
        if snapshot.invitation != self.invitation {
            return Err(Error::Authentication);
        }
        let enrollment = self
            .authority
            .enrollment
            .lock()
            .map_err(|_| Error::Closed)?;
        let revision = self.authority.revision.load(Ordering::Acquire);
        if snapshot.revision < revision {
            return Err(Error::InvalidMessage);
        }
        if snapshot.revision != revision
            || snapshot.enrollment != *enrollment
            || snapshot.bind_address != self.bind_address
            || snapshot.receipts != self.authority.receipts
            || snapshot.peer_address
                != *self
                    .authority
                    .peer_address
                    .lock()
                    .map_err(|_| Error::Closed)?
        {
            return Err(Error::Authentication);
        }
        self.authority
            .persisted_revision
            .store(revision, Ordering::Release);
        Ok(())
    }
    fn saved_status(&self, enrollment: Enrollment) -> IssueStatus {
        let mut status =
            enrollment.status(Instant::now() >= self.authority.deadline_for(enrollment));
        if self.authority.durable
            && (self.authority.persisted_revision.load(Ordering::Acquire)
                < self.authority.revision.load(Ordering::Acquire)
                || self.authority.active_receipts.load(Ordering::Acquire) != 0)
        {
            status.replaceable = false;
        }
        status
    }

    /// Prepare a successor for the protected journal. Only an already sealed,
    /// saved result can be carried over. Keep serving the old host until the
    /// caller has durably saved the successor.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn next_invitation(&self, seconds: u64) -> Result<IssuerSnapshot> {
        let previous = self.snapshot()?;
        if !self.authority.durable
            || self.authority.persisted_revision.load(Ordering::Acquire) != previous.revision
        {
            return Err(Error::InvalidMessage);
        }
        let next = IssuerSnapshot {
            version: 1,
            invitation: Self::new_invitation(self.endpoint.server_address()?, seconds)?,
            revision: 1,
            enrollment: Enrollment::Open,
            peer_address: None,
            bind_address: previous.bind_address,
            receipts: previous.unfinished_receipts(now_ms()?)?,
        };
        next.validate()?;
        Ok(next)
    }

    /// A restart between the journal write and listener swap can leave the
    /// previous listener live. Never let an unrelated snapshot displace it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn can_resume_next(&self, next: &IssuerSnapshot) -> Result<bool> {
        next.validate()?;
        let previous = self.snapshot()?;
        let now = now_ms()?;
        Ok(self.authority.durable
            && next.revision == 1
            && next.enrollment == Enrollment::Open
            && next.invitation.endpoint_id == previous.invitation.endpoint_id
            && next.invitation.server_certificate_sha256
                == previous.invitation.server_certificate_sha256
            && next.bind_address == previous.bind_address
            && next
                .receipts
                .iter()
                .filter(|r| r.until > now)
                .eq(previous.unfinished_receipts(now)?.iter()))
    }

    pub fn serving_receipts(&self) -> bool {
        self.authority
            .last_receipt
            .is_some_and(|last| last > Instant::now())
    }

    pub fn invitation(&self) -> &ConnectInvite {
        &self.invitation
    }

    pub fn status(&self) -> Result<IssueStatus> {
        let enrollment = self
            .authority
            .enrollment
            .lock()
            .map_err(|_| Error::Closed)?;
        Ok(self.saved_status(*enrollment))
    }

    /// Actual paths observed on the authenticated, confirmed peer's channel.
    /// These are bounded reconnect hints, never pairing or resource authority.
    /// The application persists them only alongside the same confirmed pins.
    pub fn peer_address(&self) -> Result<Option<ServerAddress>> {
        let Some(peer) = self.status()?.peer else {
            return Ok(None);
        };
        let saved = self
            .authority
            .peer_address
            .lock()
            .map_err(|_| Error::Closed)?;
        Ok(saved
            .as_ref()
            .filter(|address| {
                address.endpoint_id == peer.endpoint_id
                    && address.server_certificate_sha256 == peer.certificate_sha256
            })
            .cloned())
    }

    /// Serialize retirement with confirmation and return the winning peer
    /// even if confirmation arrived after the caller's last status poll.
    pub fn seal(&self, saved_peer: Option<Peer>) -> Result<IssueStatus> {
        let mut enrollment = self
            .authority
            .enrollment
            .lock()
            .map_err(|_| Error::Closed)?;
        let before = *enrollment;
        enrollment.seal(saved_peer)?;
        self.authority.stop_manual();
        if *enrollment != before {
            self.authority.revision.fetch_add(1, Ordering::AcqRel);
        }
        Ok(self.saved_status(*enrollment))
    }

    pub async fn retire(mut self) {
        self.worker.abort();
        if let Some(manual) = self.authority.stop_manual() {
            let _ = manual.await;
        }
        let _ = (&mut self.worker).await;
        self.endpoint.close().await;
    }
}

impl Drop for DeviceLinkHost {
    fn drop(&mut self) {
        self.authority.stop_manual();
        self.worker.abort();
    }
}

/// Each phase is retried using the same request ID and authenticated device.
/// The owner never sends the final confirmation before its peer is saved.
pub async fn claim(
    invitation: &ConnectInvite,
    device: &DeviceIdentity,
    policy: RelayPolicy,
    request_id: [u8; 16],
    action: ClaimAction,
) -> Result<(ClaimState, Peer)> {
    invitation.require_service(SERVICE)?;
    validate_claim_window(invitation, action, now_ms()?)?;
    if invitation.account_hint.is_some()
        || invitation.authority_id != invitation.endpoint_id
        || request_id == [0; 16]
    {
        return Err(Error::InvalidFields);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let endpoint = PqcEndpoint::client_with_policy(device, policy).await?;
    #[cfg(target_arch = "wasm32")]
    let endpoint = PqcEndpoint::device_client_with_policy(device, policy).await?;
    let mut result = claim_once(&endpoint, invitation, request_id, action).await;
    if matches!(result, Err(Error::Network | Error::Timeout)) {
        // The exact request can be replayed after a dropped reply without
        // spending the invitation twice or admitting a different device.
        endpoint.network_change().await;
        sleep_until(Instant::now() + Duration::from_millis(500)).await;
        result = match now_ms().and_then(|now| validate_claim_window(invitation, action, now)) {
            Ok(()) => claim_once(&endpoint, invitation, request_id, action).await,
            Err(error) => Err(error),
        };
    }
    endpoint.close().await;
    result
}

async fn claim_once(
    endpoint: &PqcEndpoint,
    invitation: &ConnectInvite,
    request_id: [u8; 16],
    action: ClaimAction,
) -> Result<(ClaimState, Peer)> {
    let mut connection = match action {
        ClaimAction::Prepare => endpoint.connect(invitation).await?,
        ClaimAction::Confirm | ClaimAction::Acknowledge => {
            endpoint
                .connect_server(&invitation.server_address())
                .await?
        }
    };
    let response = async {
        connection
            .send(&Claim {
                invitation_id: invitation.invitation_id,
                secret: invitation.secret,
                request_id,
                action,
            })
            .await?;
        let receipt: Receipt = connection.receive().await?;
        if receipt.invitation_id != invitation.invitation_id || receipt.request_id != request_id {
            return Err(Error::InvalidMessage);
        }
        match (action, receipt.state) {
            (ClaimAction::Prepare, ClaimState::Prepared)
            | (
                ClaimAction::Confirm | ClaimAction::Acknowledge,
                ClaimState::Pending | ClaimState::Confirmed,
            ) => {}
            _ => return Err(Error::InvalidMessage),
        }
        Ok((
            receipt.state,
            Peer {
                endpoint_id: invitation.endpoint_id,
                certificate_sha256: invitation.server_certificate_sha256,
            },
        ))
    }
    .await;
    connection.close().await;
    response
}

#[cfg(not(target_arch = "wasm32"))]
impl IssuerSnapshot {
    fn unfinished_receipts(&self, now: u64) -> Result<Vec<SavedReceipt>> {
        let mut saved: Vec<_> = self
            .receipts
            .iter()
            .filter(|r| r.until > now)
            .cloned()
            .collect();
        match self.enrollment {
            Enrollment::SealedPeer(reservation, Delivery::AwaitingReceipt) => {
                let until = self
                    .invitation
                    .expires_at_unix_ms
                    .checked_add(DELIVERY_RETENTION_MS)
                    .ok_or(Error::Expired)?;
                if until > now {
                    saved.push(SavedReceipt {
                        invitation_id: self.invitation.invitation_id,
                        secret: self.invitation.secret,
                        reservation,
                        until,
                    });
                }
            }
            Enrollment::Sealed | Enrollment::SealedPeer(_, Delivery::Delivered) => (),
            _ => return Err(Error::InvalidMessage),
        }
        Ok(saved)
    }
}

async fn serve(endpoint: PqcEndpoint, authority: Arc<Authority>) {
    let mut tasks = JoinSet::new();
    enum Event {
        Expired,
        Completed,
        Incoming(Box<Result<super::PendingConnection>>),
    }
    loop {
        let deadline_at = match authority.enrollment.lock() {
            Ok(enrollment) => authority.deadline_for(*enrollment),
            Err(_) => break,
        };
        let deadline = sleep_until(
            authority
                .last_receipt
                .map_or(deadline_at, |last| deadline_at.max(last)),
        );
        let mut deadline = std::pin::pin!(deadline);
        let incoming = endpoint.incoming();
        let mut incoming = std::pin::pin!(incoming);
        let event = std::future::poll_fn(|cx| {
            if deadline.as_mut().poll(cx).is_ready() {
                return std::task::Poll::Ready(Event::Expired);
            }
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
            Event::Expired => {
                let retain = authority.enrollment.lock().ok().is_some_and(|enrollment| {
                    enrollment.has_confirmed() && Instant::now() < authority.delivery_deadline
                });
                if retain {
                    continue;
                } else {
                    break;
                }
            }
            Event::Completed => (),
            Event::Incoming(incoming) => {
                let Ok(incoming) = *incoming else { break };
                if tasks.len() >= MAX_CONNECTIONS {
                    incoming.refuse();
                    continue;
                }
                let authority = Arc::clone(&authority);
                tasks.spawn(async move {
                    if let Ok(mut connection) = incoming.authenticate().await {
                        let _ = accept(&mut connection, &authority).await;
                        connection.close().await;
                    }
                });
            }
        }
    }
    tasks.shutdown().await;
    endpoint.close().await;
}

// A committed final acknowledgement is not yet a delivered network receipt.
// The owner's next status poll must not retire its transport during that gap.
struct ActiveReceipt<'a>(&'a AtomicU64);
impl Drop for ActiveReceipt<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
async fn accept(connection: &mut PqcConnection, authority: &Authority) -> Result<()> {
    authority.active_receipts.fetch_add(1, Ordering::AcqRel);
    let _receipt = ActiveReceipt(&authority.active_receipts);
    let claim: Claim = connection.receive().await?;
    let peer = Peer {
        endpoint_id: *connection.outer.remote_id().as_bytes(),
        certificate_sha256: connection
            .peer_device()
            .ok_or(Error::Authentication)?
            .certificate_sha256(),
    };
    if claim.invitation_id != authority.invitation_id {
        // Only replay a committed response to its originally authenticated
        // claimant. This branch cannot prepare, alter a grant or admit a peer.
        let saved = authority
            .receipts
            .iter()
            .find(|r| r.invitation_id == claim.invitation_id)
            .ok_or(Error::Authentication)?;
        if !bool::from(claim.secret.ct_eq(&saved.secret))
            || saved.reservation.peer != peer
            || saved.reservation.request_id != claim.request_id
            || matches!(claim.action, ClaimAction::Prepare)
            || now_ms()? >= saved.until
        {
            return Err(Error::Authentication);
        }
        return send_receipt(connection, &claim, ClaimState::Confirmed).await;
    }
    if !bool::from(claim.secret.ct_eq(&authority.secret)) || claim.request_id == [0; 16] {
        return Err(Error::Authentication);
    }
    let (state, revision) = {
        let mut enrollment = authority.enrollment.lock().map_err(|_| Error::Closed)?;
        let before = *enrollment;
        let mut changed = false;
        let at = Instant::now();
        let state = enrollment.claim_at(
            Reservation {
                peer,
                request_id: claim.request_id,
            },
            claim.action,
            at >= authority.deadline,
            at >= authority.delivery_deadline,
        )?;
        if before == Enrollment::Open {
            // Prepare reserves this invitation for the exact saved claimant.
            authority.stop_manual();
        }
        if enrollment.status(false).peer == Some(peer) {
            if let Some(address) = observed_peer_address(connection, &authority.route_policy, peer)
            {
                let mut saved = authority.peer_address.lock().map_err(|_| Error::Closed)?;
                changed = *saved != Some(address.clone());
                *saved = Some(address);
            }
        }
        if changed || *enrollment != before {
            authority.revision.fetch_add(1, Ordering::AcqRel);
        }
        (state, authority.revision.load(Ordering::Acquire))
    };
    if authority.durable {
        timeout(Duration::from_secs(25), async {
            while authority.persisted_revision.load(Ordering::Acquire) < revision {
                if Instant::now() >= authority.delivery_deadline {
                    return Err(Error::Expired);
                }
                sleep_until(Instant::now() + Duration::from_millis(25)).await;
            }
            Ok(())
        })
        .await
        .map_err(|_| Error::Timeout)??;
    }
    send_receipt(connection, &claim, state).await
}

async fn send_receipt(
    connection: &mut PqcConnection,
    claim: &Claim,
    state: ClaimState,
) -> Result<()> {
    let receipt = Receipt {
        invitation_id: claim.invitation_id,
        request_id: claim.request_id,
        state,
    };
    timeout(Duration::from_secs(2), connection.send(&receipt))
        .await
        .map_err(|_| Error::Timeout)??;
    // Wait for the client to read the receipt or close its stream before closing
    // outer QUIC, which could otherwise discard a successfully queued receipt.
    let _ = timeout(Duration::from_secs(2), connection.receive::<Receipt>()).await;
    Ok(())
}

fn observed_peer_address(
    connection: &PqcConnection,
    policy: &RelayPolicy,
    peer: Peer,
) -> Option<ServerAddress> {
    let mut direct_addresses = Vec::new();
    let mut relay_urls = Vec::new();
    for path in connection.outer.paths().iter() {
        match path.remote_addr() {
            iroh::TransportAddr::Ip(address)
                if address.port() != 0
                    && !address.ip().is_unspecified()
                    && !address.ip().is_multicast() =>
            {
                if let std::net::SocketAddr::V6(v6) = address {
                    if v6.scope_id() != 0 || v6.flowinfo() != 0 {
                        continue;
                    }
                }
                direct_addresses.push(*address);
            }
            iroh::TransportAddr::Relay(relay) => {
                let relay = relay.to_string();
                if policy.allowed.contains(&relay) {
                    relay_urls.push(relay);
                }
            }
            _ => (),
        }
    }
    direct_addresses.sort();
    direct_addresses.dedup();
    direct_addresses.truncate(4);
    relay_urls.sort();
    relay_urls.dedup();
    relay_urls.truncate(2);
    let address = ServerAddress {
        endpoint_id: peer.endpoint_id,
        server_certificate_sha256: peer.certificate_sha256,
        service: SERVICE.into(),
        relay_urls,
        direct_addresses,
    };
    address.validate().ok()?;
    Some(address)
}

fn random() -> Result<[u8; 32]> {
    let mut value = [0; 32];
    getrandom::fill(&mut value).map_err(|_| Error::Randomness)?;
    if value == [0; 32] {
        return Err(Error::Randomness);
    }
    Ok(value)
}

fn now_ms() -> Result<u64> {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|_| Error::Expired)?
        .as_millis()
        .try_into()
        .map_err(|_| Error::Expired)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_dropped_reply_retries_the_same_device_link_request() {
        let issuer = DeviceIdentity::from_seed([37; 32]).unwrap();
        let receiver = DeviceIdentity::from_seed([38; 32]).unwrap();
        let mut host = DeviceLinkHost::issue(&issuer, ([127, 0, 0, 1], 0).into(), vec![])
            .await
            .unwrap();
        host.worker.abort();
        let _ = (&mut host.worker).await;

        let endpoint = host.endpoint.clone();
        let serve = tokio::spawn(async move {
            let mut first = endpoint.accept().await.unwrap();
            let request: Claim = first.receive().await.unwrap();
            first.abort();

            let mut second = endpoint.accept().await.unwrap();
            let retry: Claim = second.receive().await.unwrap();
            assert_eq!(request.invitation_id, retry.invitation_id);
            assert_eq!(request.secret, retry.secret);
            assert_eq!(request.request_id, retry.request_id);
            assert!(matches!(retry.action, ClaimAction::Prepare));
            second
                .send(&Receipt {
                    invitation_id: retry.invitation_id,
                    request_id: retry.request_id,
                    state: ClaimState::Prepared,
                })
                .await
                .unwrap();
            let _ = timeout(Duration::from_secs(2), second.receive::<Receipt>()).await;
        });
        let result = timeout(
            Duration::from_secs(15),
            claim(
                host.invitation(),
                &receiver,
                RelayPolicy::direct_only(),
                [1; 16],
                ClaimAction::Prepare,
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result.0, ClaimState::Prepared);
        assert_eq!(result.1.endpoint_id, issuer.listener_endpoint_id().unwrap());
        serve.await.unwrap();
        host.endpoint.close().await;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "native/peer_relay_tests.rs"]
mod peer_relay_tests;
