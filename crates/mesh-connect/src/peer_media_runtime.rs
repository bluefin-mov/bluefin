//! Independently authorized reads of locally owned media resources.
//! A recipient profile is approved out of band by the local owner. A share
//! address or grant ID alone is insufficient to authorize any read.

use super::{DeviceIdentity, PqcConnection, PqcEndpoint, RelayPolicy, SystemTime};
#[path = "native/media_group.rs"]
mod group;
use crate::{
    Error, Result, ServerAddress, protocol,
    resource_grant::{Grant, Liveness, MediaRead, Scope, Subject},
};
#[cfg(target_arch = "wasm32")]
use n0_future::{
    task::{JoinHandle, spawn},
    time::{Instant, timeout},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(target_arch = "wasm32")]
use std::future::Future;
use std::net::SocketAddr;
use std::{sync::Arc, time::Duration};
use subtle::ConstantTimeEq;
use tokio::sync::Mutex;
#[cfg(not(target_arch = "wasm32"))]
use tokio::{
    task::{JoinHandle, spawn},
    time::{Instant, timeout},
};

const SERVICE: &str = "bluefin/peer-media/2";
pub const MAX_READ: usize = protocol::MAX_FRAME_BYTES - 1;
const SEND_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_LIFETIME: Duration = Duration::from_secs(30 * 60);

/// A bounded wire read. Construction checks the exclusive end without overflow.
/// This is a size constraint, not evidence of permission to read the resource.
///
/// ```
/// use mesh_connect::native::peer_media::{MAX_READ, MediaReadRange};
/// for count in 1..=MAX_READ {
///     let last = u64::MAX - count as u64;
///     for offset in [0, last] {
///         let range = MediaReadRange::new(offset, count).unwrap();
///         assert_eq!((range.offset(), range.count()), (offset, count));
///     }
///     assert!(MediaReadRange::new(last + 1, count).is_err());
/// }
/// ```
///
/// Even a valid range must go through the checked constructor.
///
/// ```compile_fail,E0451
/// use mesh_connect::native::peer_media::MediaReadRange;
/// let _ = MediaReadRange { offset: 0, count: 1 };
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct MediaReadRange {
    offset: u64,
    count: usize,
}
impl MediaReadRange {
    pub fn new(offset: u64, count: usize) -> Result<Self> {
        if count == 0 || count > MAX_READ || offset.checked_add(count as u64).is_none() {
            return Err(Error::InvalidFields);
        }
        Ok(Self { offset, count })
    }
    pub fn offset(&self) -> u64 {
        self.offset
    }
    pub fn count(&self) -> usize {
        self.count
    }
    fn payload(self, frame: Vec<u8>) -> Result<MediaPayload> {
        if frame.first() != Some(&1) || frame.len() <= 1 || frame.len() > self.count + 1 {
            return Err(Error::Authentication);
        }
        Ok(MediaPayload { frame })
    }
}

/// An immutable view of one validated response. The wire header stays outside
/// the view and the payload remains in its original allocation until dropped.
/// The caller may transfer this owner into a bounded HTTP body or copy it at
/// the browser boundary. Keeping this value does not extend the remote grant.
///
/// ```compile_fail,E0382
/// use mesh_connect::native::peer_media::MediaPayload;
/// fn release_twice(payload: MediaPayload) {
///     drop(payload);
///     drop(payload);
/// }
/// ```
#[must_use]
pub struct MediaPayload {
    frame: Vec<u8>,
}
impl MediaPayload {
    pub fn as_slice(&self) -> &[u8] {
        &self.frame[1..]
    }
    pub fn len(&self) -> usize {
        self.frame.len() - 1
    }
    pub fn is_empty(&self) -> bool {
        false
    }
}
impl AsRef<[u8]> for MediaPayload {
    fn as_ref(&self) -> &[u8] {
        self.as_slice()
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipient {
    endpoint_id: [u8; 32],
    certificate_sha256: [u8; 32],
}

impl Recipient {
    /// The local standalone principal is derived from this device's PQ key.
    /// It is independent of any NAS account, bearer token, or relay identity.
    pub fn from_device(device: &DeviceIdentity) -> Result<Self> {
        Ok(Self {
            endpoint_id: device.listener_endpoint_id()?,
            certificate_sha256: device.certificate_sha256(),
        })
    }

    /// Construct only after the application has matched this exact saved peer.
    /// This value selects a recipient; it grants no resource by itself.
    pub fn from_linked_peer(peer: crate::device_link::Peer) -> Result<Self> {
        if peer.endpoint_id == [0; 32] || peer.certificate_sha256 == [0; 32] {
            return Err(Error::InvalidFields);
        }
        Ok(Self {
            endpoint_id: peer.endpoint_id,
            certificate_sha256: peer.certificate_sha256,
        })
    }

    fn subject(self) -> Subject {
        let mut hash = Sha256::new();
        hash.update(b"bluefin/standalone-media-principal/v1\0");
        hash.update(self.certificate_sha256);
        Subject {
            account: hash.finalize().into(),
            endpoint: self.endpoint_id,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Share {
    pub address: ServerAddress,
    grant_id: [u8; 32],
}

impl Share {
    /// Validate a typed media grant without treating its address as authority.
    pub fn validate(&self) -> Result<()> {
        self.address.validate()?;
        if self.address.service != SERVICE || self.grant_id == [0; 32] {
            return Err(Error::InvalidFields);
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    grant_id: [u8; 32],
    offset: u64,
    count: usize,
}

#[cfg(not(target_arch = "wasm32"))]
type Reader = dyn Fn(u64, &mut [u8]) -> std::io::Result<usize> + Send + Sync;
#[cfg(target_arch = "wasm32")]
type Reader =
    dyn Fn(u64, usize) -> std::pin::Pin<Box<dyn Future<Output = std::io::Result<Vec<u8>>>>>;

struct Authority {
    signer: DeviceIdentity,
    grant: Grant,
    owner: Subject,
    issued_at: SystemTime,
    started: Instant,
    deadline: Instant,
    live: Mutex<Liveness>,
    read: Box<Reader>,
    retirement: tokio::sync::watch::Sender<bool>,
    channels: Arc<tokio::sync::Semaphore>,
}

impl Authority {
    fn retired(&self) -> bool {
        self.retired_at(Instant::now(), SystemTime::now())
    }

    // A monotonic clock can pause during suspend. An observed expiry on
    // either owner clock must survive a clock correction and a reconnect.
    fn retired_at(&self, now: Instant, wall: SystemTime) -> bool {
        if *self.retirement.borrow() {
            return true;
        }
        if now < self.deadline
            && wall
                .duration_since(self.issued_at)
                .is_ok_and(|age| age.as_millis() < u128::from(self.grant.expires_ms))
        {
            return false;
        }
        self.retirement.send_replace(true);
        true
    }
}

pub struct PeerMediaHost {
    share: Share,
    group: Arc<group::Group>,
    authority: Arc<Authority>,
    worker: JoinHandle<()>,
}

impl PeerMediaHost {
    /// The caller must supply a current independent ownership lookup and a
    /// reader over exactly that local resource. Readers must be bounded local
    /// reads, with no network calls or catalog lookups under the grant fence.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn start(
        identity: &DeviceIdentity,
        bind: SocketAddr,
        relays: Vec<String>,
        approved: Recipient,
        resource: [u8; 32],
        lifetime: Duration,
        read: impl Fn(u64, &mut [u8]) -> std::io::Result<usize> + Send + Sync + 'static,
    ) -> Result<Self> {
        validate_input(approved, resource, lifetime)?;
        Self::start_group(
            identity,
            Some(bind),
            relays,
            approved,
            resource,
            lifetime,
            Box::new(read),
        )
        .await
    }

    /// Browser files are read asynchronously in bounded slices. The supplied
    /// reader must retain exactly the explicitly selected local File/Blob,
    /// never a provider URL, peer cache or network fetch.
    #[cfg(target_arch = "wasm32")]
    pub async fn start<F>(
        identity: &DeviceIdentity,
        relays: Vec<String>,
        approved: Recipient,
        resource: [u8; 32],
        lifetime: Duration,
        read: impl Fn(u64, usize) -> F + 'static,
    ) -> Result<Self>
    where
        F: Future<Output = std::io::Result<Vec<u8>>> + 'static,
    {
        validate_input(approved, resource, lifetime)?;
        Self::start_group(
            identity,
            None,
            relays,
            approved,
            resource,
            lifetime,
            Box::new(move |offset, count| Box::pin(read(offset, count))),
        )
        .await
    }

    async fn start_group(
        identity: &DeviceIdentity,
        bind: Option<SocketAddr>,
        relays: Vec<String>,
        approved: Recipient,
        resource: [u8; 32],
        lifetime: Duration,
        read: Box<Reader>,
    ) -> Result<Self> {
        let authority = authority(identity, approved, resource, lifetime, read)?;
        let group = group::register(identity, bind, relays, &authority).await?;
        let grant_id = authority.grant.id;
        let address = match group.endpoint.ready_peer_address().await {
            Ok(address) => address,
            Err(error) => {
                authority.retirement.send_replace(true);
                group::retire(&group, &grant_id).await;
                return Err(error);
            }
        };
        let deadline = authority.deadline;
        let mut retired = authority.retirement.subscribe();
        let expiring = Arc::downgrade(&authority);
        let retiring_group = Arc::downgrade(&group);
        let worker = spawn(async move {
            let _ = timeout(
                deadline.saturating_duration_since(Instant::now()),
                retired.wait_for(|done| *done),
            )
            .await;
            if let Some(authority) = expiring.upgrade() {
                authority.retirement.send_replace(true);
            }
            if let Some(group) = retiring_group.upgrade() {
                group::retire(&group, &grant_id).await;
            }
        });
        Ok(Self {
            share: Share { address, grant_id },
            group,
            authority,
            worker,
        })
    }

    pub fn share(&self) -> &Share {
        &self.share
    }

    /// Selects this owned host for revocation without exposing mutable grant state.
    /// Matching the identifier does not authorize any media read.
    pub fn matches_grant(&self, grant_id: &[u8; 32]) -> bool {
        bool::from(self.share.grant_id.ct_eq(grant_id))
    }

    pub fn is_active(&self) -> bool {
        !self.worker.is_finished() && !self.authority.retired()
    }

    pub async fn revoke(mut self) {
        *self.authority.live.lock().await = Liveness::Revoked;
        self.authority.retirement.send_replace(true);
        self.worker.abort();
        group::retire(&self.group, &self.share.grant_id).await;
        let _ = (&mut self.worker).await;
    }
}

impl Drop for PeerMediaHost {
    fn drop(&mut self) {
        self.authority.retirement.send_replace(true);
        self.group.remove(&self.share.grant_id);
        self.worker.abort();
    }
}

fn authority(
    identity: &DeviceIdentity,
    approved: Recipient,
    resource: [u8; 32],
    lifetime: Duration,
    read: Box<Reader>,
) -> Result<Arc<Authority>> {
    let owner = Recipient::from_device(identity)?.subject();
    let mut id = [0; 32];
    getrandom::fill(&mut id).map_err(|_| Error::Randomness)?;
    if id == [0; 32] {
        return Err(Error::Randomness);
    }
    let issued_at = SystemTime::now();
    if issued_at <= SystemTime::UNIX_EPOCH {
        return Err(Error::Expired);
    }
    let started = Instant::now();
    Ok(Arc::new(Authority {
        signer: identity.clone(),
        grant: Grant {
            id,
            issuer: owner,
            subject: approved.subject(),
            resource,
            scope: Scope::MediaRead,
            generation: 1,
            not_before_ms: 0,
            expires_ms: lifetime.as_millis() as u64,
        },
        owner,
        issued_at,
        started,
        deadline: started + lifetime,
        live: Mutex::new(Liveness::Active { generation: 1 }),
        read,
        retirement: tokio::sync::watch::channel(false).0,
        channels: Arc::new(tokio::sync::Semaphore::new(4)),
    }))
}

/// Server authorization for the first read on this channel. The lifetime is
/// relative to issuance, bounded by both clocks on the owner.
/// The compact offer is a locator. Never accept a signed receipt as a bearer.
fn statement(g: &Grant, binding: &[u8; 32]) -> Vec<u8> {
    [
        b"bluefin/peer-media/2/grant\0".as_slice(),
        binding,
        &[g.scope.service() as u8, g.scope as u8],
        &g.id,
        &g.issuer.account,
        &g.issuer.endpoint,
        &g.subject.account,
        &g.subject.endpoint,
        &g.resource,
        &g.generation.to_be_bytes(),
        &g.not_before_ms.to_be_bytes(),
        &g.expires_ms.to_be_bytes(),
    ]
    .concat()
}

fn receipt(signer: &DeviceIdentity, g: &Grant, binding: &[u8; 32]) -> Result<Vec<u8>> {
    let proof = signer.sign_hybrid(&statement(g, binding))?;
    Ok([&[2u8][..], &g.resource, &g.expires_ms.to_be_bytes(), &proof].concat())
}

fn verify_receipt(
    raw: &[u8],
    binding: &[u8; 32],
    public: &[u8],
    issuer: Subject,
    subject: Subject,
    id: [u8; 32],
) -> Result<[u8; 32]> {
    if raw.len() != 41 + super::identity::HYBRID_BYTES || raw[0] != 2 {
        return Err(Error::Authentication);
    }
    let resource = raw[1..33].try_into().map_err(|_| Error::Authentication)?;
    let expires_ms = u64::from_be_bytes(raw[33..41].try_into().map_err(|_| Error::Authentication)?);
    if resource == [0; 32] || expires_ms == 0 || expires_ms > MAX_LIFETIME.as_millis() as u64 {
        return Err(Error::Authentication);
    }
    let grant = Grant {
        id,
        issuer,
        subject,
        resource,
        scope: Scope::MediaRead,
        generation: 1,
        not_before_ms: 0,
        expires_ms,
    };
    super::identity::verify_hybrid(
        &issuer.endpoint,
        public,
        &statement(&grant, binding),
        &raw[41..],
    )?;
    Ok(resource)
}

async fn serve_reads(
    connection: &mut PqcConnection,
    authority: &Authority,
    mut first: Option<Read>,
) -> Result<()> {
    let peer = Recipient {
        endpoint_id: *connection.outer.remote_id().as_bytes(),
        certificate_sha256: connection
            .peer_device()
            .ok_or(Error::Authentication)?
            .certificate_sha256(),
    }
    .subject();
    let mut sent_receipt = false;
    loop {
        let request: Read = match first.take() {
            Some(request) => request,
            None => connection.receive().await?,
        };
        // A revoke waits for this bounded emission before returning. Subsequent
        // reads cannot emit bytes. The deadline cancels a send still in flight.
        let live = authority.live.lock().await;
        let now_ms = authority.started.elapsed().as_millis() as u64;
        let range = MediaReadRange::new(request.offset, request.count).ok();
        let allowed = !authority.retired()
            && bool::from(request.grant_id.ct_eq(&authority.grant.id))
            && range.is_some()
            && authority
                .grant
                .permit::<MediaRead>(
                    authority.owner,
                    peer,
                    authority.grant.resource,
                    now_ms,
                    *live,
                )
                .is_some();
        let range = range.filter(|_| allowed);
        let mut frame = vec![0; range.as_ref().map_or(1, |range| range.count() + 1)];
        if let Some(range) = range {
            if !sent_receipt {
                let proof = receipt(&authority.signer, &authority.grant, &connection.binding())?;
                if authority.retired() {
                    return Err(Error::Expired);
                }
                timeout(SEND_TIMEOUT, connection.send_frame(&proof))
                    .await
                    .map_err(|_| Error::Timeout)??;
                if authority.retired() {
                    return Err(Error::Expired);
                }
                sent_receipt = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            match (authority.read)(range.offset(), &mut frame[1..]) {
                Ok(n) if n > 0 && n <= request.count => {
                    frame[0] = 1;
                    frame.truncate(n + 1);
                }
                _ => frame.truncate(1),
            }
            #[cfg(target_arch = "wasm32")]
            match timeout(
                SEND_TIMEOUT,
                (authority.read)(range.offset(), range.count()),
            )
            .await
            {
                Ok(Ok(bytes)) if !bytes.is_empty() && bytes.len() <= request.count => {
                    frame.truncate(1);
                    frame[0] = 1;
                    frame.extend_from_slice(&bytes);
                }
                _ => frame.truncate(1),
            }
        }
        // A local browser slice may have yielded, and a native file read may
        // have blocked. Never poll a positive send with an already expired
        // deadline: a zero timeout can still poll an immediately ready future.
        if frame[0] == 1
            && (authority.retired()
                || authority
                    .grant
                    .permit::<MediaRead>(
                        authority.owner,
                        peer,
                        authority.grant.resource,
                        authority.started.elapsed().as_millis() as u64,
                        *live,
                    )
                    .is_none())
        {
            return Err(Error::Expired);
        }
        let deadline = (Instant::now() + SEND_TIMEOUT).min(authority.deadline);
        timeout(
            deadline.saturating_duration_since(Instant::now()),
            connection.send_frame(&frame),
        )
        .await
        .map_err(|_| Error::Timeout)??;
        drop(live);
        if frame[0] == 0 {
            // Exit after the client receives the denial or a short drain. An
            // immediate outer QUIC close could discard the queued frame.
            let _ = timeout(SEND_TIMEOUT, connection.receive::<Read>()).await;
            return Err(Error::Authentication);
        }
    }
}

pub struct PeerMediaReader {
    endpoint: PqcEndpoint,
    connection: PqcConnection,
    grant_id: [u8; 32],
    address: ServerAddress,
    owns_endpoint: bool,
    verified_resource: Option<[u8; 32]>,
}

impl PeerMediaReader {
    pub async fn connect(
        identity: &DeviceIdentity,
        policy: RelayPolicy,
        share: &Share,
    ) -> Result<Self> {
        share.validate()?;
        #[cfg(not(target_arch = "wasm32"))]
        let endpoint = PqcEndpoint::client_with_policy(identity, policy).await?;
        #[cfg(target_arch = "wasm32")]
        let endpoint = PqcEndpoint::device_client_with_policy(identity, policy).await?;
        let connection = match endpoint.connect_server(&share.address).await {
            Ok(connection) => connection,
            Err(error) => {
                endpoint.close().await;
                return Err(error);
            }
        };
        Ok(Self {
            endpoint,
            connection,
            grant_id: share.grant_id,
            address: share.address.clone(),
            owns_endpoint: true,
            verified_resource: None,
        })
    }

    /// Open another bounded read stream on this exact recipient endpoint and
    /// immutable grant. Closing it never closes its factory or sibling stream.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn fork(&self) -> Result<Self> {
        let connection = self.endpoint.connect_server(&self.address).await?;
        Ok(Self {
            endpoint: self.endpoint.clone(),
            connection,
            grant_id: self.grant_id,
            address: self.address.clone(),
            owns_endpoint: false,
            verified_resource: None,
        })
    }

    /// Immediately interrupt a browser read when its local playback owner stops.
    #[cfg(target_arch = "wasm32")]
    pub fn cancel_handle(&self) -> super::CancelHandle {
        self.connection.cancel_handle()
    }

    /// Compatibility adapter for callers that need a standalone vector.
    /// Streaming callers can retain the frame allocation with `read_payload`.
    pub async fn read(&mut self, offset: u64, count: usize) -> Result<Vec<u8>> {
        Ok(self.read_payload(offset, count).await?.as_slice().to_vec())
    }

    pub async fn read_payload(&mut self, offset: u64, count: usize) -> Result<MediaPayload> {
        self.read_range(MediaReadRange::new(offset, count)?).await
    }

    /// Available only after verifying the first response on this connection.
    pub fn verified_resource(&self) -> Option<[u8; 32]> {
        self.verified_resource
    }

    fn check_approval(&self, frame: &[u8]) -> Result<[u8; 32]> {
        let super::library_link::forward::Wire::Direct(stream, _) = &self.connection.stream else {
            return Err(Error::Authentication);
        };
        let cert = stream
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|certs| certs.first())
            .ok_or(Error::Authentication)?;
        let public = super::tls::certificate_key(cert).map_err(|_| Error::Authentication)?;
        let issuer = Recipient {
            endpoint_id: self.address.endpoint_id,
            certificate_sha256: self.address.server_certificate_sha256,
        }
        .subject();
        let subject = Recipient::from_device(&self.endpoint.identity)?.subject();
        verify_receipt(
            frame,
            &self.connection.binding(),
            &public,
            issuer,
            subject,
            self.grant_id,
        )
    }

    pub async fn read_range(&mut self, range: MediaReadRange) -> Result<MediaPayload> {
        if self.address.service != SERVICE {
            return Err(Error::InvalidFields);
        }
        self.connection
            .send(&Read {
                grant_id: self.grant_id,
                offset: range.offset(),
                count: range.count(),
            })
            .await?;
        if self.verified_resource.is_none() {
            let approval = self.connection.receive_frame().await?;
            match self.check_approval(&approval) {
                Ok(resource) => self.verified_resource = Some(resource),
                Err(e) => {
                    self.connection.poison();
                    return Err(e);
                }
            }
        }
        let frame = self.connection.receive_frame().await?;
        match range.payload(frame) {
            Ok(payload) => Ok(payload),
            Err(error) => {
                self.connection.poison();
                Err(error)
            }
        }
    }

    pub async fn close(mut self) {
        self.connection.close().await;
        if self.owns_endpoint {
            self.endpoint.close().await;
        }
    }
}

fn validate_input(approved: Recipient, resource: [u8; 32], lifetime: Duration) -> Result<()> {
    if lifetime.as_millis() == 0
        || lifetime > MAX_LIFETIME
        || approved.certificate_sha256 == [0; 32]
        || approved.endpoint_id == [0; 32]
        || resource == [0; 32]
    {
        return Err(Error::InvalidFields);
    }
    Ok(())
}

#[cfg(test)]
mod resource_tests {
    use super::*;
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn suspended_media_grant_retires_once_on_either_owner_clock() {
        let owner = DeviceIdentity::generate().unwrap();
        let recipient = Recipient::from_device(&DeviceIdentity::generate().unwrap()).unwrap();
        let ttl = Duration::from_secs(10);
        let issue = || authority(&owner, recipient, [1; 32], ttl, Box::new(|_, _| Ok(0))).unwrap();
        let a = issue();
        let end = a.issued_at + ttl;
        assert!(!a.retired_at(a.started, end - Duration::from_millis(1)));
        assert!(a.retired_at(a.started, end));
        assert!(a.retired_at(a.started, a.issued_at));
        assert!(*a.retirement.subscribe().borrow());

        let b = issue();
        assert!(b.retired_at(b.deadline, b.issued_at));
        let c = issue();
        assert!(c.retired_at(c.started, c.issued_at - Duration::from_secs(1)));
    }

    #[test]
    fn read_range_bounds_are_checked_before_transport() {
        assert!(MediaReadRange::new(0, 0).is_err());
        assert!(MediaReadRange::new(0, MAX_READ + 1).is_err());
        assert!(MediaReadRange::new(u64::MAX, 1).is_err());
        assert!(MediaReadRange::new(u64::MAX - MAX_READ as u64, MAX_READ).is_ok());
        assert!(MediaReadRange::new(0, MAX_READ).is_ok());
    }
    #[test]
    fn owned_payload_keeps_the_allocation_and_hides_the_header() {
        let mut frame = Vec::with_capacity(128);
        frame.extend_from_slice(&[1, 23, 45, 67]);
        let address = frame.as_ptr().wrapping_add(1);
        let payload = MediaReadRange::new(7, 3).unwrap().payload(frame).unwrap();
        assert_eq!(payload.as_slice().as_ptr(), address);
        assert_eq!(payload.as_ref(), &[23, 45, 67]);
        assert_eq!(payload.len(), 3);
        assert!(!payload.is_empty());
        // A short read at EOF is legal, but a response cannot exceed its reservation.
        assert!(
            MediaReadRange::new(7, 8)
                .unwrap()
                .payload(vec![1, 2])
                .is_ok()
        );
        for frame in [
            vec![],
            vec![0],
            vec![1],
            vec![0, 7],
            vec![2, 7],
            vec![1, 2, 3, 4, 5],
        ] {
            assert!(MediaReadRange::new(7, 3).unwrap().payload(frame).is_err());
        }
    }
}

#[cfg(test)]
mod receipt_tests {
    use super::*;
    #[test]
    fn signed_read_cannot_cross_a_channel_recipient_grant_or_resource() {
        let signer = DeviceIdentity::generate().unwrap();
        let issuer = Recipient::from_device(&signer).unwrap().subject();
        let subject = Recipient::from_device(&DeviceIdentity::generate().unwrap())
            .unwrap()
            .subject();
        let grant = Grant {
            id: [1; 32],
            issuer,
            subject,
            resource: [2; 32],
            scope: Scope::MediaRead,
            generation: 1,
            not_before_ms: 0,
            expires_ms: 10000,
        };
        let binding = [3; 32];
        let mut proof = receipt(&signer, &grant, &binding).unwrap();
        let verify = |b: &[u8], channel, viewer, id| {
            verify_receipt(b, channel, &signer.public_key(), issuer, viewer, id)
        };
        assert_eq!(
            verify(&proof, &binding, subject, grant.id).unwrap(),
            grant.resource
        );
        assert!(verify(&proof, &[4; 32], subject, grant.id).is_err());
        assert!(verify(&proof, &binding, issuer, grant.id).is_err());
        assert!(verify(&proof, &binding, subject, [5; 32]).is_err());
        for index in [1, 40, 41, 105] {
            proof[index] ^= 1;
            assert!(verify(&proof, &binding, subject, grant.id).is_err());
            proof[index] ^= 1;
        }
    }
}
