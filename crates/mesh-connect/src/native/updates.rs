//! Single-use, owner-approved Bluefin update delivery. No network message can
//! choose a file, execute a program, enroll a device or create an approval.
//! The platform supplies the approved release and a passkey-bound proof on both
//! ends. A completed transfer is only staging, never an installation receipt.

use super::super::{PqcConnection, PqcEndpoint, mesh_protocol_platform::start_endpoint};
use super::{Duration, Error, MeshRuntime, PeerRoute, Result, SystemTime, UNIX_EPOCH, timeout};
use crate::{device_link::Peer, protocol::MAX_FRAME_BYTES};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::Zeroizing;

const DOMAIN: &[u8] = b"Bluefin Connect owner update v1\0";
const MAX_SOURCES: usize = 4;
const SERVICE: &str = "bluefin/update/1";
const MAX_WINDOW: u64 = 30 * 60;
pub const MAX_PACKAGE: u64 = 512 * 1024 * 1024;

/// For native vault adapters. Use an independent key dedicated to this
/// purpose. A locked vault must refuse the callback rather than return zeros.
pub fn owner_proof(key: &[u8; 32], context: &[u8]) -> Option<[u8; 32]> {
    use hkdf::hmac::{Hmac, KeyInit, Mac};
    if *key == [0; 32]
        || !context.starts_with(DOMAIN)
        || !matches!(context.get(DOMAIN.len()), Some(0..=3))
        || context.len() <= DOMAIN.len() + 97
        || context.len() > DOMAIN.len() + 512
    {
        return None;
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(key).ok()?;
    mac.update(context);
    Some(mac.finalize().into_bytes().into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Ios,
    Tvos,
    Macos,
    Android,
    Linux,
    Windows,
    Web,
    Visionos,
    Watchos,
    SmartTv,
    Server,
}

/// A release selected by local policy from a trusted build, never learned
/// from a discovery announcement. Builds are monotonically increasing.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub platform: Platform,
    pub build: u64,
    pub bytes: u64,
    pub sha256: [u8; 32],
}

fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Expired)?
        .as_secs())
}

#[path = "manifest.rs"]
mod manifest;
#[cfg(not(target_arch = "wasm32"))]
pub use manifest::Publisher;
pub use manifest::{ReleasePolicy, SignedRelease};

impl Release {
    fn validate(&self, platform: Platform, installed: u64) -> Result<()> {
        if self.bytes > MAX_PACKAGE {
            return Err(Error::TooLarge);
        }
        if self.bytes == 0
            || self.sha256 == [0; 32]
            || self.platform != platform
            || installed == 0
            || self.build <= installed
        {
            return Err(Error::InvalidFields);
        }
        Ok(())
    }
}

/// Live local decision for exactly one transfer. Forget, pause and key rotation
/// also cancel pending receives. Keeping the guard alive keeps the slot reserved.
pub struct Approval<'a> {
    runtime: &'a MeshRuntime,
    route: PeerRoute,
    release: Release,
    expiry: u64,
    revoked: tokio::sync::watch::Receiver<()>,
    _slot: tokio::sync::SemaphorePermit<'a>,
}

#[derive(Clone, Copy)]
enum Checkpoint {
    Open = 0,
    Commit = 2,
}

pub struct Offer<'a> {
    approval: Approval<'a>,
    endpoint: PqcEndpoint,
}

/// Snapshots of iroh's selected path on this device. A relay in the address
/// book isn't evidence of relay use. An IP path doesn't identify Wi-Fi vs cellular.
/// Never include a peer address in a transfer receipt or use paths for authorization.
#[derive(Debug, Clone, Copy, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectedPath {
    DirectIp,
    Relay,
    Other,
    Unknown,
}

impl SelectedPath {
    fn observe(conn: &PqcConnection) -> Self {
        let paths = conn.outer.paths();
        let Some(path) = paths.iter().find(|path| path.is_selected()) else {
            return Self::Unknown;
        };
        match path.remote_addr() {
            iroh::TransportAddr::Ip(_) => Self::DirectIp,
            iroh::TransportAddr::Relay(_) => Self::Relay,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, serde::Serialize)]
pub struct TransferPaths {
    pub open: SelectedPath,
    pub commit: SelectedPath,
}

#[derive(Debug)]
pub struct Staged {
    release: Release,
    source: Peer,
    paths: TransferPaths,
}

impl Staged {
    pub fn release(&self) -> &Release {
        &self.release
    }

    pub fn paths(&self) -> TransferPaths {
        self.paths
    }

    pub fn source(&self) -> Peer {
        self.source
    }
}

impl MeshRuntime {
    /// The caller must obtain the target platform and current build from its
    /// trusted device inventory. A peer entry alone cannot release any bytes.
    pub fn approve_update(
        &self,
        peer: Peer,
        policy: &ReleasePolicy,
        manifest: &SignedRelease,
        expiry: u64,
    ) -> Result<Approval<'_>> {
        let revoked = self.update_epoch.subscribe();
        self.ensure_running()?;
        let at = now()?;
        let release = manifest.verify(policy, at)?.clone();
        if expiry > manifest.expires() || !matches!(expiry.checked_sub(at), Some(1..=MAX_WINDOW)) {
            return Err(Error::Expired);
        }
        let route = self
            .state
            .lock()
            .map_err(|_| Error::Closed)?
            .peers
            .get(&peer.endpoint_id)
            .filter(|p| p.route.peer == peer)
            .ok_or(Error::Authentication)?
            .route
            .clone();
        let slot = self.transfers.try_acquire().map_err(|_| Error::TooLarge)?;
        Ok(Approval {
            runtime: self,
            route,
            release,
            expiry,
            revoked,
            _slot: slot,
        })
    }
}

impl<'a> Approval<'a> {
    fn remaining(&self) -> Result<Duration> {
        self.runtime.ensure_running()?;
        if self.revoked.has_changed().unwrap_or(true) {
            return Err(Error::Authentication);
        }
        let duration = Duration::from_secs(self.expiry)
            .checked_sub(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| Error::Expired)?,
            )
            .ok_or(Error::Expired)?;
        Ok(duration)
    }

    // Also cancels a stalled accept, passkey prompt, disk operation or peer
    // read. Dropping a caller future drops its channel and authorization.
    async fn until_revoked<T>(&self, job: impl Future<Output = Result<T>>) -> Result<T> {
        let mut revoke = self.revoked.clone();
        let result = tokio::select! {
            biased;
            _ = revoke.changed() => return Err(Error::Authentication),
            result = timeout(self.remaining()?, job) => result.map_err(|_| Error::Expired)??,
        };
        self.remaining()?;
        Ok(result)
    }

    /// Opt-in listener using the same identity, socket and relay allowlist.
    pub async fn offer(self) -> Result<Offer<'a>> {
        let original = &self.runtime.blobs()?.endpoint;
        let endpoint = self
            .until_revoked(start_endpoint(
                &original.identity,
                self.runtime.update_bind,
                original.relay_policy.allowed.iter().cloned().collect(),
                SERVICE,
            ))
            .await?;
        Ok(Offer {
            approval: self,
            endpoint,
        })
    }

    /// The callback computes a MAC using the unlocked account's dedicated
    /// update key. Never use a library token, a public passkey identifier or
    /// the Remote key. None means locked, withdrawn or unavailable.
    /// The sink must be private, empty temporary storage, discarded on error.
    pub async fn stage<W, F, Fut>(self, temporary: W, prove: F) -> Result<Staged>
    where
        W: AsyncWrite + Unpin,
        F: Fn(Vec<u8>) -> Fut,
        Fut: Future<Output = Option<[u8; 32]>>,
    {
        self.stage_from(&[], temporary, prove).await
    }

    // Approvals enumerate exact pins. Never widen them to the entire roster
    // or take a fallback address from a remote party.
    fn candidates(&self, alternates: &[Peer]) -> Result<Vec<(Peer, crate::ServerAddress)>> {
        if alternates.len() >= MAX_SOURCES {
            return Err(Error::TooLarge);
        }
        let state = self.runtime.state.lock().map_err(|_| Error::Closed)?;
        let mut pins = std::collections::BTreeSet::new();
        let mut direct = vec![];
        let mut relayed = vec![];
        for peer in std::iter::once(self.route.peer).chain(alternates.iter().copied()) {
            if !pins.insert(peer.endpoint_id) {
                return Err(Error::InvalidFields);
            }
            let route = &state
                .peers
                .get(&peer.endpoint_id)
                .filter(|status| status.route.peer == peer)
                .ok_or(Error::Authentication)?
                .route;
            if !route.direct_addresses.is_empty() {
                let mut address = route.address(SERVICE)?;
                address.relay_urls.clear();
                direct.push((peer, address));
            }
            if !route.relay_urls.is_empty() {
                relayed.push((peer, route.address(SERVICE)?));
            }
        }
        direct.extend(relayed);
        Ok(direct)
    }

    /// Try direct hints for all approved sources before allowing relay
    /// hints. Only transport failures during dialing permit a second source.
    /// A pin failure, a denied proof or an interrupted stream ends the job.
    pub async fn stage_from<W, F, Fut>(
        self,
        alternates: &[Peer],
        mut temporary: W,
        prove: F,
    ) -> Result<Staged>
    where
        W: AsyncWrite + Unpin,
        F: Fn(Vec<u8>) -> Fut,
        Fut: Future<Output = Option<[u8; 32]>>,
    {
        self.until_revoked(async {
            let endpoint = &self.runtime.blobs()?.endpoint;
            let mut candidates = self.candidates(alternates)?.into_iter().peekable();
            let (source, mut conn) = loop {
                let (peer, address) = candidates.next().ok_or(Error::Network)?;
                self.remaining()?;
                let dial = endpoint.connect_server(&address);
                let Some(_) = candidates.peek() else {
                    break (peer, dial.await?);
                };
                match timeout(Duration::from_secs(3), dial).await {
                    Ok(Ok(conn)) => break (peer, conn),
                    Err(_) | Ok(Err(Error::Timeout | Error::Network | Error::RelayNotAllowed)) => {
                        continue;
                    }
                    Ok(Err(error)) => return Err(error),
                }
            };
            let open = SelectedPath::observe(&conn);
            self.authenticate(&mut conn, source, false, Checkpoint::Open, &prove)
                .await?;
            let mut left = self.release.bytes;
            let mut digest = Sha256::new();
            let mut buffer = vec![0; left.min(MAX_FRAME_BYTES as u64) as usize];
            while left > 0 {
                self.remaining()?;
                let frame = &mut buffer[..left.min(MAX_FRAME_BYTES as u64) as usize];
                conn.receive_exact_frame(frame).await?;
                self.remaining()?;
                temporary
                    .write_all(frame)
                    .await
                    .map_err(|_| Error::Network)?;
                digest.update(&*frame);
                left -= frame.len() as u64;
            }
            if <[u8; 32]>::from(digest.finalize()) != self.release.sha256 {
                return Err(Error::Checksum);
            }
            temporary.flush().await.map_err(|_| Error::Network)?;
            self.remaining()?;
            // A vault closed during transfer must prevent publication too.
            self.authenticate(&mut conn, source, false, Checkpoint::Commit, &prove)
                .await?;
            let commit = SelectedPath::observe(&conn);
            conn.send_frame(&self.release.sha256).await?;
            if conn.receive_frame().await? != b"verified" {
                return Err(Error::InvalidMessage);
            }
            Ok(Staged {
                release: self.release.clone(),
                source,
                paths: TransferPaths { open, commit },
            })
        })
        .await
    }

    async fn authenticate<F, Fut>(
        &self,
        conn: &mut PqcConnection,
        peer: Peer,
        serving: bool,
        checkpoint: Checkpoint,
        prove: &F,
    ) -> Result<()>
    where
        F: Fn(Vec<u8>) -> Fut,
        Fut: Future<Output = Option<[u8; 32]>>,
    {
        let me = self.runtime.blobs()?.endpoint.endpoint_id();
        let other = peer.endpoint_id;
        let (host, target) = if serving { (me, other) } else { (other, me) };
        let release = crate::protocol::encode(&self.release)?;
        let binding = conn.binding();
        // Role separation prevents reflecting a requester proof. The TLS
        // exporter changes on every reconnect, even for the same artifact.
        for host_proof in [false, true] {
            let context = [
                DOMAIN,
                &[checkpoint as u8 + u8::from(host_proof)],
                &host,
                &target,
                &binding,
                &release,
            ]
            .concat();
            let expected = Zeroizing::new(prove(context).await.ok_or(Error::Authentication)?);
            self.remaining()?;
            if *expected == [0; 32] {
                return Err(Error::Authentication);
            }
            if serving == host_proof {
                conn.send_frame(expected.as_slice()).await?;
            } else {
                let received = Zeroizing::new(conn.receive_frame().await?);
                if !bool::from(received.as_slice().ct_eq(expected.as_slice())) {
                    return Err(Error::Authentication);
                }
            }
        }
        Ok(())
    }
}

impl Offer<'_> {
    pub fn address(&self) -> Result<crate::ServerAddress> {
        self.endpoint.server_address()
    }

    /// Serve a locally selected, already signed package once. A wrong peer
    /// cannot consume the offer or obtain a response to a library request.
    pub async fn send<R, F, Fut>(self, source: R, prove: F) -> Result<()>
    where
        R: AsyncRead + Unpin,
        F: Fn(Vec<u8>) -> Fut,
        Fut: Future<Output = Option<[u8; 32]>>,
    {
        self.send_with_paths(source, prove).await.map(|_| ())
    }

    /// Return local route observations only after the peer confirms the digest.
    pub async fn send_with_paths<R, F, Fut>(self, mut source: R, prove: F) -> Result<TransferPaths>
    where
        R: AsyncRead + Unpin,
        F: Fn(Vec<u8>) -> Fut,
        Fut: Future<Output = Option<[u8; 32]>>,
    {
        let a = &self.approval;
        let result = a
            .until_revoked(async {
                let mut conn = loop {
                    let pending = self.endpoint.incoming().await?;
                    if pending.remote_endpoint_id() != a.route.peer.endpoint_id {
                        pending.refuse();
                        continue;
                    }
                    let conn = pending.authenticate().await?;
                    if conn.peer_device().map(|p| p.certificate_sha256())
                        != Some(a.route.peer.certificate_sha256)
                    {
                        return Err(Error::Authentication);
                    }
                    break conn;
                };
                let open = SelectedPath::observe(&conn);
                a.authenticate(&mut conn, a.route.peer, true, Checkpoint::Open, &prove)
                    .await?;
                let mut block = vec![0; MAX_FRAME_BYTES];
                let mut left = a.release.bytes;
                let mut digest = Sha256::new();
                while left > 0 {
                    let len = left.min(MAX_FRAME_BYTES as u64) as usize;
                    let slice = &mut block[..len];
                    source
                        .read_exact(slice)
                        .await
                        .map_err(|_| Error::InvalidMessage)?;
                    digest.update(&*slice);
                    left -= len as u64;
                    if left == 0
                        && (<[u8; 32]>::from(digest.clone().finalize()) != a.release.sha256
                            || source.read(&mut [0]).await.map_err(|_| Error::Network)? != 0)
                    {
                        return Err(Error::Checksum);
                    }
                    a.remaining()?;
                    conn.send_frame(slice).await?;
                }
                a.authenticate(&mut conn, a.route.peer, true, Checkpoint::Commit, &prove)
                    .await?;
                if conn.receive_frame().await? != a.release.sha256 {
                    return Err(Error::Checksum);
                }
                a.remaining()?;
                let commit = SelectedPath::observe(&conn);
                conn.send_frame(b"verified").await?;
                conn.close().await;
                Ok(TransferPaths { open, commit })
            })
            .await;
        self.endpoint.close().await;
        result
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::native::DeviceIdentity;

    async fn node() -> (MeshRuntime, PeerRoute) {
        let runtime = MeshRuntime::start(
            &DeviceIdentity::generate().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
        )
        .await
        .unwrap();
        let address = runtime.status().await.unwrap().gossip_address;
        let route = PeerRoute {
            peer: Peer {
                endpoint_id: address.endpoint_id,
                certificate_sha256: address.server_certificate_sha256,
            },
            relay_urls: address.relay_urls,
            direct_addresses: address.direct_addresses,
        };
        (runtime, route)
    }

    async fn pair() -> (MeshRuntime, PeerRoute, MeshRuntime, PeerRoute) {
        let (a, ar) = node().await;
        let (b, br) = node().await;
        a.set_peers(vec![br.clone()]).await.unwrap();
        b.set_peers(vec![ar.clone()]).await.unwrap();
        (a, ar, b, br)
    }

    fn release(data: &[u8]) -> Release {
        Release {
            platform: Platform::Ios,
            build: 2,
            bytes: data.len() as u64,
            sha256: Sha256::digest(data).into(),
        }
    }

    fn signed(
        release: &Release,
        platform: Platform,
        installed: u64,
    ) -> (ReleasePolicy, SignedRelease) {
        let signer = Publisher::from_seed([88; 32]).unwrap();
        let now = now().unwrap();
        (
            ReleasePolicy::new(signer.pin().unwrap(), platform, installed).unwrap(),
            signer.sign(release.clone(), now, now + 3600).unwrap(),
        )
    }

    fn approve<'a>(m: &'a MeshRuntime, peer: &PeerRoute, r: &Release) -> Approval<'a> {
        let (policy, manifest) = signed(r, Platform::Ios, 1);
        m.approve_update(peer.peer, &policy, &manifest, now().unwrap() + 300)
            .unwrap()
    }

    async fn proof(context: Vec<u8>) -> Option<[u8; 32]> {
        owner_proof(&[42; 32], &context)
    }

    #[tokio::test]
    async fn real_mesh_streams_a_package_larger_than_blob_and_store_without_a_library() {
        let (a, ar, b, br) = pair().await;
        const LEN: usize = 100_886_681;
        let mut hash = Sha256::new();
        for _ in 0..LEN / MAX_FRAME_BYTES {
            hash.update([7; MAX_FRAME_BYTES]);
        }
        hash.update(vec![7; LEN % MAX_FRAME_BYTES]);
        let plan = Release {
            platform: Platform::Ios,
            build: 2,
            bytes: LEN as u64,
            sha256: hash.finalize().into(),
        };
        let host = approve(&a, &br, &plan).offer().await.unwrap();
        assert_eq!(host.address().unwrap().endpoint_id, ar.peer.endpoint_id);
        assert!(host.address().unwrap().relay_urls.is_empty());
        let (sent, received) = tokio::join!(
            host.send(tokio::io::repeat(7).take(LEN as u64), proof),
            approve(&b, &ar, &plan).stage(tokio::io::sink(), proof)
        );
        sent.unwrap();
        assert_eq!(received.unwrap().release(), &plan);
        assert_eq!(b.status().await.unwrap().cache_reserved_bytes, 0);
        assert_eq!(a.status().await.unwrap().owned_bytes, 0);
    }

    #[tokio::test]
    async fn different_owner_pin_or_duplicate_never_enters_the_route_plan() {
        let (_host, ar, b, _) = pair().await;
        let plan = release(b"fixture");
        let mut changed = ar.peer;
        changed.certificate_sha256[0] ^= 1;
        let approval = approve(&b, &ar, &plan);
        assert!(approval.candidates(&[changed]).is_err());
        assert!(approval.candidates(&[ar.peer]).is_err());
        assert!(approval.candidates(&[ar.peer; MAX_SOURCES]).is_err());
        assert_eq!(owner_proof(&[42; 32], b"remote"), None);
        assert_eq!(owner_proof(&[0; 32], DOMAIN), None);
    }

    #[tokio::test]
    async fn offline_primary_switches_to_a_second_pinned_owner_without_a_relay() {
        let (a, ar, b, br) = pair().await;
        let (offline, primary) = node().await;
        offline.shutdown().await;
        b.set_peers(vec![primary.clone(), ar.clone()])
            .await
            .unwrap();
        let plan = release(b"fixture");
        let receiver = approve(&b, &primary, &plan);
        let mut stale = ar.peer;
        stale.certificate_sha256[0] ^= 1;
        assert!(matches!(
            receiver.candidates(&[stale]),
            Err(Error::Authentication)
        ));
        let host = approve(&a, &br, &plan).offer().await.unwrap();
        let mut sink = Vec::new();
        let alternatives = [ar.peer];
        let (sent, received) = tokio::time::timeout(Duration::from_secs(12), async {
            tokio::join!(
                host.send(&b"fixture"[..], proof),
                receiver.stage_from(&alternatives, &mut sink, proof)
            )
        })
        .await
        .unwrap();
        sent.unwrap();
        assert_eq!(received.unwrap().source(), ar.peer);
        assert_eq!(sink, b"fixture");
    }

    #[tokio::test]
    async fn no_grant_on_a_different_passkey_or_locked_account() {
        let (a, ar, b, br) = pair().await;
        let plan = release(b"fixture");
        for key in [Some([1u8; 32]), None] {
            let mut sink = Vec::<u8>::new();
            let host = approve(&a, &br, &plan).offer().await.unwrap();
            let (sent, received) = tokio::join!(
                host.send(&b"fixture"[..], proof),
                approve(&b, &ar, &plan).stage(&mut sink, |_| async { key })
            );
            assert!(sent.is_err() && received.is_err() && sink.is_empty());
        }
    }

    #[tokio::test]
    async fn locking_after_download_prevents_commit() {
        let (a, ar, b, br) = pair().await;
        let plan = release(b"fixture");
        let host = approve(&a, &br, &plan).offer().await.unwrap();
        let mut sink = Vec::new();
        let lock = |context: Vec<u8>| async move {
            if context[DOMAIN.len()] >= 2 {
                None
            } else {
                proof(context).await
            }
        };
        let (sent, got) = tokio::join!(
            host.send(&b"fixture"[..], proof),
            approve(&b, &ar, &plan).stage(&mut sink, lock)
        );
        assert_eq!(sink, b"fixture");
        assert!(sent.is_err() && matches!(got, Err(Error::Authentication)));
    }

    #[tokio::test]
    async fn withdrawal_interrupts_a_blocked_transfer_and_relink_cannot_revive_it() {
        let (a, ar, b, br) = pair().await;
        let plan = release(&vec![1; MAX_FRAME_BYTES + 10]);
        let host = approve(&a, &br, &plan).offer().await.unwrap();
        let (mut write, read) = tokio::io::duplex(512);
        let (mut input, mut output) = tokio::io::duplex(512);
        let retire = async {
            write.write_all(&vec![1; MAX_FRAME_BYTES]).await.unwrap();
            assert_eq!(output.read_u8().await.unwrap(), 1);
            a.revoke_peer(br.peer.endpoint_id).await.unwrap();
            a.set_peers(vec![br.clone()]).await.unwrap();
            drop(output);
        };
        let (sent, got, ()) = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(
                host.send(read, proof),
                approve(&b, &ar, &plan).stage(&mut input, proof),
                retire
            )
        })
        .await
        .unwrap();
        assert!(sent.is_err() && got.is_err());
    }

    #[tokio::test]
    async fn stale_pin_bad_package_and_unapproved_actions_never_complete() {
        let (a, ar, b, br) = pair().await;
        let plan = release(b"fixture");
        let expiry = now().unwrap() + 90;
        let mut wrong = br.peer;
        wrong.certificate_sha256[0] ^= 1;
        for (peer, platform, build, end) in [
            (wrong, Platform::Ios, 1, expiry),
            (br.peer, Platform::Tvos, 1, expiry),
            (br.peer, Platform::Ios, 2, expiry),
            (br.peer, Platform::Ios, 1, expiry - 90),
            (br.peer, Platform::Ios, 1, expiry + MAX_WINDOW),
        ] {
            assert!(
                {
                    let (policy, manifest) = signed(&plan, platform, build);
                    a.approve_update(peer, &policy, &manifest, end)
                }
                .is_err()
            );
        }
        for data in [&b"short"[..], &b"wrong!!"[..], &b"fixture+"[..]] {
            let host = approve(&a, &br, &plan).offer().await.unwrap();
            let (sent, got) = tokio::join!(
                host.send(data, proof),
                approve(&b, &ar, &plan).stage(tokio::io::sink(), proof)
            );
            assert!(sent.is_err() && got.is_err());
        }
        let stale = approve(&a, &br, &plan);
        a.revoke_peer(br.peer.endpoint_id).await.unwrap();
        a.set_peers(vec![br]).await.unwrap();
        assert!(stale.offer().await.is_err());
    }
}
