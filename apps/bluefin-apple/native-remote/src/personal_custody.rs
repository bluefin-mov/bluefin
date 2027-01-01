//! Native custody of an explicitly authorized existing account. No bootstrap
//! root, browser/NAS login conversion, credential export or inferred trust pin.
use super::*;
use mesh_connect::{
    account::authority::{Account, Change, PublicKey, ledger::Checkpoint},
    account::vault::VaultKey,
    resource_grant::{Grant, Liveness, Scope, Subject},
};
use personal_review::{Details, NativeApproval, PersonalReview};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Component, Path},
    sync::Weak,
};

const MAX_ENROLLMENT: usize = 8 * 1024 * 1024;
const MAX_RECEIPT: usize = 32 * 1024;
const MAX_LEASE_MS: u64 = 4 * 60 * 60 * 1000;
fn require(value: bool) -> Result<()> {
    if value {
        Ok(())
    } else {
        Err(Error::Authentication)
    }
}
fn now() -> Result<u64> {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Authentication)?
            .as_millis(),
    )
    .map_err(|_| Error::Authentication)
}
fn pin(device: &DeviceIdentity) -> Result<Peer> {
    Ok(Peer {
        endpoint_id: device.listener_endpoint_id()?,
        certificate_sha256: device.certificate_sha256(),
    })
}
pub(super) fn checked_path(path: &Path, existing: bool) -> Result<()> {
    require(
        path.is_absolute()
            && path.file_name().is_some_and(|n| n == "membership.redb")
            && !path
                .components()
                .any(|part| matches!(part, Component::ParentDir)),
    )?;
    let parent = path.parent().ok_or(Error::CredentialStore)?;
    let metadata = parent
        .symlink_metadata()
        .map_err(|_| Error::CredentialStore)?;
    require(
        metadata.is_dir()
            && !metadata.file_type().is_symlink()
            && parent.canonicalize().map_err(|_| Error::CredentialStore)? == parent,
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        require(metadata.permissions().mode() & 0o077 == 0)?;
    }
    if existing {
        let meta = path
            .symlink_metadata()
            .map_err(|_| Error::CredentialStore)?;
        require(meta.is_file() && !meta.file_type().is_symlink())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            require(meta.permissions().mode() & 0o077 == 0 && meta.nlink() == 1)?;
        }
    } else {
        require(!path.try_exists().map_err(|_| Error::CredentialStore)?)?;
    }
    Ok(())
}

struct Life(Mutex<Option<Vec<Weak<PolicyCore>>>>);
impl Life {
    fn active(&self) -> bool {
        self.0.lock().is_ok_and(|state| state.is_some())
    }
    fn register(&self, core: &Arc<PolicyCore>) -> Result<()> {
        let mut state = self.0.lock().map_err(|_| Error::Authentication)?;
        let policies = state.as_mut().ok_or(Error::Authentication)?;
        policies.retain(|policy| policy.strong_count() > 0);
        require(policies.len() < 64)?;
        policies.push(Arc::downgrade(core));
        Ok(())
    }
    fn retire(&self) {
        if let Ok(mut state) = self.0.lock() {
            if let Some(policies) = state.take() {
                for policy in policies {
                    if let Some(policy) = policy.upgrade() {
                        policy.revoke();
                    }
                }
            }
        }
    }
}

/// The platform keeps its process lease, wrapping key and independent checkpoint
/// in native protected storage. This value never creates or recovers an account.
pub struct Custody {
    device: DeviceIdentity,
    ledger: Arc<Ledger>,
    current: Checkpoint,
    life: Arc<Life>,
}
impl Drop for Custody {
    fn drop(&mut self) {
        self.life.retire();
    }
}
impl Custody {
    /// Public candidate records cannot choose the independent trusted checkpoint.
    /// The member key already belongs to the exact owner-authorized enrollment.
    pub fn enroll(
        path: &Path,
        key: VaultKey,
        installation: &DeviceIdentity,
        member: DeviceIdentity,
        trusted: Checkpoint,
        public: &[u8],
    ) -> Result<()> {
        require(
            !public.is_empty()
                && public.len() <= MAX_ENROLLMENT
                && (1..=16384).contains(&trusted.sequence),
        )?;
        let payload: serde_json::Value =
            serde_json::from_slice(public).map_err(|_| Error::InvalidFields)?;
        let object = payload.as_object().ok_or(Error::InvalidFields)?;
        require(
            object.len() == 2 && object.contains_key("root") && object.contains_key("changes"),
        )?;
        let root: PublicKey =
            serde_json::from_value(object["root"].clone()).map_err(|_| Error::InvalidFields)?;
        let records = object["changes"].as_array().ok_or(Error::InvalidFields)?;
        require(records.len() as u64 == trusted.sequence)?;
        let changes: Vec<Change> = records
            .iter()
            .map(|v| serde_json::from_value(v.clone()).map_err(|_| Error::InvalidFields))
            .collect::<Result<_>>()?;
        let mut account = Account::new(root.clone(), trusted.account)?;
        for change in &changes {
            account.apply(change)?;
        }
        require(
            account.head() == trusted.head
                && account.personal_installation(PublicKey::of(&member)?.id(), installation),
        )?;
        checked_path(path, false)?;
        let ledger = Ledger::join(
            path,
            key,
            member,
            installation,
            trusted,
            root,
            changes.into_iter().map(Ok),
        )?;
        require(ledger.checkpoint() == trusted)
    }
    pub fn reopen(
        path: &Path,
        key: VaultKey,
        device: DeviceIdentity,
        trusted: Checkpoint,
    ) -> Result<Self> {
        checked_path(path, true)?;
        let ledger = Arc::new(Ledger::open(path, key, trusted, &device)?);
        require(
            ledger
                .account()
                .personal_installation(ledger.device_id()?, &device),
        )?;
        Ok(Self {
            device,
            ledger,
            current: trusted,
            life: Arc::new(Life(Mutex::new(Some(vec![])))),
        })
    }
    /// Call only after fresh native local verification and explicit consent to
    /// this viewer/rights/lifetime plus the OS-selected display and input access.
    /// This issues only the local owner's screen scopes, never library/admin/file permissions.
    pub fn share_policy(
        &self,
        viewer: Peer,
        rights: Permissions,
        lifetime_ms: u64,
    ) -> Result<NativePolicy> {
        require(
            self.life.active()
                && (1..=MAX_LEASE_MS).contains(&lifetime_ms)
                && self.ledger.account().personal_endpoint(viewer.endpoint_id),
        )?;
        let host = pin(&self.device)?;
        require(host.endpoint_id != viewer.endpoint_id && viewer.certificate_sha256 != [0; 32])?;
        let issued = now()?;
        let expires = issued
            .checked_add(lifetime_ms)
            .ok_or(Error::Authentication)?;
        let mut nonce = [0; 32];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| Error::Randomness)?;
        let payload = serde_json::to_vec(
            &serde_json::json!({"v":1,"current":self.current,"host":host,"viewer":viewer,
            "rights":rights.bits(),"issued_ms":issued,"expires_ms":expires,"nonce":nonce}),
        )
        .map_err(|_| Error::InvalidFields)?;
        let proof = self
            .ledger
            .sign_personal_screen_receipt(&self.device, &payload)?;
        let mut receipt = Vec::new();
        receipt.extend(b"BFP1");
        receipt.extend((payload.len() as u32).to_be_bytes());
        receipt.extend(&payload);
        receipt.extend(proof);
        self.policy(host, viewer, rights, issued, expires, nonce, receipt)
    }
    /// Verify a signed public receipt against the native account anchor and the
    /// exact saved host pin/local viewer. An unverified JSON grant is never imported.
    pub fn view_policy(&self, expected_host: Peer, receipt: &[u8]) -> Result<NativePolicy> {
        require(
            self.life.active()
                && (9..=MAX_RECEIPT).contains(&receipt.len())
                && receipt.starts_with(b"BFP1"),
        )?;
        let n = u32::from_be_bytes(receipt[4..8].try_into().map_err(|_| Error::InvalidFields)?)
            as usize;
        require(n > 0 && n < receipt.len() - 8)?;
        let payload = &receipt[8..8 + n];
        let proof = &receipt[8 + n..];
        self.ledger
            .account()
            .verify_personal_receipt(expected_host.endpoint_id, payload, proof)?;
        let value: serde_json::Value =
            serde_json::from_slice(payload).map_err(|_| Error::InvalidFields)?;
        let map = value.as_object().ok_or(Error::InvalidFields)?;
        require(
            map.len() == 8
                && [
                    "v",
                    "current",
                    "host",
                    "viewer",
                    "rights",
                    "issued_ms",
                    "expires_ms",
                    "nonce",
                ]
                .iter()
                .all(|key| map.contains_key(*key))
                && serde_json::to_vec(&value).map_err(|_| Error::InvalidFields)? == payload
                && value["v"] == 1,
        )?;
        let current: Checkpoint =
            serde_json::from_value(value["current"].clone()).map_err(|_| Error::InvalidFields)?;
        let host: Peer =
            serde_json::from_value(value["host"].clone()).map_err(|_| Error::InvalidFields)?;
        let viewer: Peer =
            serde_json::from_value(value["viewer"].clone()).map_err(|_| Error::InvalidFields)?;
        let rights = Permissions::new(
            value["rights"]
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or(Error::InvalidFields)?,
        )
        .ok_or(Error::InvalidFields)?;
        let issued = value["issued_ms"].as_u64().ok_or(Error::InvalidFields)?;
        let expires = value["expires_ms"].as_u64().ok_or(Error::InvalidFields)?;
        let nonce: [u8; 32] =
            serde_json::from_value(value["nonce"].clone()).map_err(|_| Error::InvalidFields)?;
        require(
            current == self.current
                && host == expected_host
                && viewer == pin(&self.device)?
                && host.endpoint_id != viewer.endpoint_id
                && nonce != [0; 32]
                && issued > 0
                && issued <= now()?
                && now()? < expires
                && expires
                    .checked_sub(issued)
                    .is_some_and(|age| age > 0 && age <= MAX_LEASE_MS),
        )?;
        self.policy(
            host,
            viewer,
            rights,
            issued,
            expires,
            nonce,
            receipt.to_vec(),
        )
    }
    fn policy(
        &self,
        host: Peer,
        viewer: Peer,
        rights: Permissions,
        issued: u64,
        expires: u64,
        nonce: [u8; 32],
        receipt: Vec<u8>,
    ) -> Result<NativePolicy> {
        let owner = Subject {
            account: self.current.account,
            endpoint: host.endpoint_id,
        };
        let subject = Subject {
            account: self.current.account,
            endpoint: viewer.endpoint_id,
        };
        let scopes = [
            Some(Scope::RemoteView),
            rights.input().then_some(Scope::RemoteInput),
            rights.audio().then_some(Scope::RemoteAudio),
        ];
        let grants = scopes
            .into_iter()
            .flatten()
            .map(|scope| {
                let id = ring::digest::digest(
                    &ring::digest::SHA256,
                    &[nonce.as_slice(), &[scope as u8]].concat(),
                )
                .as_ref()
                .try_into()
                .unwrap();
                (
                    Grant {
                        id,
                        issuer: owner,
                        subject,
                        resource: host.endpoint_id,
                        generation: 1,
                        scope,
                        not_before_ms: issued,
                        expires_ms: expires,
                    },
                    Liveness::Active { generation: 1 },
                )
            })
            .collect();
        let (sender, _) = tokio::sync::watch::channel(Policy {
            current: self.current,
            grants,
        });
        let core = Arc::new(PolicyCore {
            sender,
            receipt,
            host,
            viewer,
            rights,
            expires,
        });
        self.life.register(&core)?;
        Ok(NativePolicy {
            core,
            life: self.life.clone(),
            local: pin(&self.device)?,
        })
    }
    pub fn prepare(
        &self,
        policy: &NativePolicy,
        peer: Peer,
        role: ScreenRole,
        rights: Permissions,
    ) -> Result<NativeReview> {
        require(
            self.life.active()
                && Arc::ptr_eq(&self.life, &policy.life)
                && policy.core.live()
                && rights.bits() & !policy.core.rights.bits() == 0,
        )?;
        let local = pin(&self.device)?;
        require(match role {
            ScreenRole::View => policy.core.viewer == local && policy.core.host == peer,
            ScreenRole::Share => policy.core.host == local && policy.core.viewer == peer,
        })?;
        let review = PersonalReview::from_existing(
            self.device.clone(),
            self.ledger.clone(),
            self.current,
            policy.core.sender.subscribe(),
            peer,
            role,
            rights,
        )?;
        Ok(NativeReview {
            review: Mutex::new(Some(review)),
            life: self.life.clone(),
        })
    }
}
const POLICY_SERVICE: &str = "bluefin/personal-remote-policy/1";
pub(super) fn io<T: Send>(effect: impl FnOnce(&tokio::runtime::Runtime) -> Result<T> + Send) -> Result<T> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("bluefin-personal-policy".into())
            .stack_size(4 * 1024 * 1024)
            .spawn_scoped(scope, || {
                let runtime =
                    mesh_connect::account::compat::runtime().map_err(|_| Error::Closed)?;
                effect(runtime)
            })
            .map_err(|_| Error::Closed)?
            .join()
            .map_err(|_| Error::Closed)?
    })
}
pub struct NativePolicyServer {
    route: Vec<u8>,
    stop: tokio::sync::watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
    core: Weak<PolicyCore>,
}
impl NativePolicyServer {
    pub fn stop(&self) {
        self.stop.send_replace(true);
        if let Some(core) = self.core.upgrade() {
            core.revoke()
        }
    }
    pub fn route(&self) -> Result<&[u8]> {
        require(!self.task.is_finished() && self.core.upgrade().is_some_and(|core| core.live()))?;
        Ok(&self.route)
    }
}
impl Drop for NativePolicyServer {
    fn drop(&mut self) {
        self.stop()
    }
}
impl Custody {
    pub fn listen(&self, policy: &NativePolicy, relays: Vec<String>) -> Result<NativePolicyServer> {
        require(
            self.life.active()
                && Arc::ptr_eq(&self.life, &policy.life)
                && policy.core.live()
                && policy.core.host == pin(&self.device)?,
        )?;
        let device = self.device.clone();
        let ledger = self.ledger.clone();
        let life = self.life.clone();
        let core = Arc::downgrade(&policy.core);
        io(move |runtime| {
            runtime.block_on(async move {
            let endpoint=mesh_connect::native::PqcEndpoint::server(&device,([0,0,0,0],0).into(),relays,POLICY_SERVICE).await?;
            let address=endpoint.server_address()?;
            let route=serde_json::to_vec(&PeerRoute{peer:pin(&device)?,relay_urls:address.relay_urls,direct_addresses:address.direct_addresses}).map_err(|_|Error::InvalidFields)?;
            let active=core.upgrade().ok_or(Error::Closed)?;
            let expires=active.expires;let viewer=active.viewer;let mut changes=active.sender.subscribe();drop(active);
            let (stop,mut stopped)=tokio::sync::watch::channel(false);
            let task_core=core.clone();
            let task=tokio::spawn(async move {
                let lifetime=std::time::Duration::from_millis(expires.saturating_sub(now().unwrap_or(u64::MAX)));
                let until=tokio::time::Instant::now()+lifetime;
                loop {
                    if !life.active() || !task_core.upgrade().is_some_and(|core|core.live()) {break}
                    let mut channel=tokio::select! {
                        biased;
                        _=stopped.changed()=>break,
                        _=changes.changed()=>break,
                        _=tokio::time::sleep_until(until)=>break,
                        result=endpoint.accept()=>match result{Ok(channel)=>channel,Err(_)=>continue},
                    };
                    let effect=async {
                        let peer=channel.peer_device().ok_or(Error::Authentication)?;
                        require(peer.certificate_sha256()==viewer.certificate_sha256)?;
                        let proof:mesh_connect::account::authority::SessionProof=channel.receive().await?;
                        {let session=ledger.account().authenticate(&channel,&proof)?;
                            require(matches!(session.role(),Role::Personal|Role::Administrator)
                                && session.subject()?.endpoint==viewer.endpoint_id)?;}
                        let core=task_core.upgrade().ok_or(Error::Closed)?;
                        require(life.active() && core.live())?;
                        let proof=ledger.prove(&device,&channel)?;
                        channel.send(&(proof,core.receipt.clone())).await?;
                        let accepted:u8=channel.receive().await?;
                        require(accepted==1 && life.active() && core.live())?;
                        Ok::<(),Error>(())
                    };
                    let _outcome=tokio::select!{biased;
                        _=stopped.changed()=>Err(Error::Closed),
                        _=changes.changed()=>Err(Error::Closed),
                        result=tokio::time::timeout_at(until.min(tokio::time::Instant::now()+std::time::Duration::from_secs(5)),effect)=>result.unwrap_or(Err(Error::Timeout)),
                    };
                    channel.close().await;
                }
                endpoint.close().await;
            });
            Ok(NativePolicyServer{route,stop,task,core})
        })
        })
    }
    pub fn fetch(
        &self,
        expected: Peer,
        route: PeerRoute,
        relays: Vec<String>,
        timeout_ms: u32,
    ) -> Result<NativePolicy> {
        require(
            self.life.active() && (1..=20_000).contains(&timeout_ms) && route.peer == expected,
        )?;
        let address = route.address(POLICY_SERVICE)?;
        io(|runtime| {
            runtime.block_on(async {
                let endpoint = mesh_connect::native::PqcEndpoint::client_with_policy(
                    &self.device,
                    mesh_connect::native::RelayPolicy::allowlist(relays)?,
                )
                .await?;
                let result = tokio::time::timeout(
                    std::time::Duration::from_millis(u64::from(timeout_ms)),
                    async {
                        let mut channel = endpoint.connect_server(&address).await?;
                        let effect = async {
                            require(self.life.active())?;
                            let local = self.ledger.prove(&self.device, &channel)?;
                            channel.send(&local).await?;
                            let (proof, receipt): (
                                mesh_connect::account::authority::SessionProof,
                                Vec<u8>,
                            ) = channel.receive().await?;
                            require(receipt.len() <= MAX_RECEIPT && self.life.active())?;
                            self.ledger.account().verify_personal_session(
                                &channel,
                                expected.endpoint_id,
                                &proof,
                            )?;
                            let policy = self.view_policy(expected, &receipt)?;
                            channel.send(&1u8).await?;
                            Ok::<_, Error>(policy)
                        }
                        .await;
                        channel.close().await;
                        effect
                    },
                )
                .await
                .map_err(|_| Error::Timeout)
                .and_then(|v| v);
                endpoint.close().await;
                result
            })
        })
    }
}

struct PolicyCore {
    sender: tokio::sync::watch::Sender<Policy>,
    receipt: Vec<u8>,
    host: Peer,
    viewer: Peer,
    rights: Permissions,
    expires: u64,
}
impl PolicyCore {
    fn live(&self) -> bool {
        now().is_ok_and(|now| now < self.expires) && !self.sender.borrow().grants.is_empty()
    }
    fn revoke(&self) {
        let current = { self.sender.borrow().current };
        self.sender.send_replace(Policy {
            current,
            grants: vec![],
        });
    }
}
pub struct NativePolicy {
    core: Arc<PolicyCore>,
    life: Arc<Life>,
    local: Peer,
}
impl NativePolicy {
    pub fn details(&self) -> Result<Details> {
        require(self.life.active() && self.core.live())?;
        let hosting = self.core.host == self.local;
        Ok(Details {
            current: self.core.sender.borrow().current,
            peer: if hosting {
                self.core.viewer
            } else {
                self.core.host
            },
            role: if hosting {
                ScreenRole::Share
            } else {
                ScreenRole::View
            },
            requested: self.core.rights,
        })
    }
    pub fn receipt(&self) -> Result<&[u8]> {
        require(self.life.active() && self.core.live())?;
        Ok(&self.core.receipt)
    }
    pub fn revoke(&self) {
        self.core.revoke();
    }
}
pub struct NativeReview {
    review: Mutex<Option<PersonalReview>>,
    life: Arc<Life>,
}
impl NativeReview {
    pub fn details(&self) -> Result<Details> {
        require(self.life.active())?;
        self.review
            .lock()
            .map_err(|_| Error::Authentication)?
            .as_ref()
            .map(|r| r.details())
            .ok_or(Error::Authentication)
    }
    pub fn confirm(&self, details: Details) -> Result<Box<NativeApproval>> {
        self.confirm_parsed(Ok(details))
    }
    fn confirm_parsed(&self, details: Result<Details>) -> Result<Box<NativeApproval>> {
        let review = self
            .review
            .lock()
            .map_err(|_| Error::Authentication)?
            .take()
            .ok_or(Error::Authentication)?;
        require(self.life.active())?;
        NativeApproval::confirm(review, details?)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeCheckpoint {
    pub account: [u8; 32],
    pub head: [u8; 32],
    pub sequence: u64,
}
impl From<NativeCheckpoint> for Checkpoint {
    fn from(v: NativeCheckpoint) -> Self {
        Self {
            account: v.account,
            head: v.head,
            sequence: v.sequence,
        }
    }
}
impl From<Checkpoint> for NativeCheckpoint {
    fn from(v: Checkpoint) -> Self {
        Self {
            account: v.account,
            head: v.head,
            sequence: v.sequence,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativePeer {
    pub endpoint_id: [u8; 32],
    pub certificate_sha256: [u8; 32],
}
impl From<NativePeer> for Peer {
    fn from(v: NativePeer) -> Self {
        Self {
            endpoint_id: v.endpoint_id,
            certificate_sha256: v.certificate_sha256,
        }
    }
}
impl From<Peer> for NativePeer {
    fn from(v: Peer) -> Self {
        Self {
            endpoint_id: v.endpoint_id,
            certificate_sha256: v.certificate_sha256,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeDetails {
    pub checkpoint: NativeCheckpoint,
    pub peer: NativePeer,
    pub role: u8,
    pub rights: u8,
    pub reserved: [u8; 6],
}
impl From<Details> for NativeDetails {
    fn from(v: Details) -> Self {
        Self {
            checkpoint: v.current.into(),
            peer: v.peer.into(),
            role: if v.role == ScreenRole::View { 0 } else { 1 },
            rights: v.requested.bits(),
            reserved: [0; 6],
        }
    }
}
impl NativeDetails {
    fn details(self) -> Result<Details> {
        require(self.reserved == [0; 6])?;
        Ok(Details {
            current: self.checkpoint.into(),
            peer: self.peer.into(),
            role: match self.role {
                0 => ScreenRole::View,
                1 => ScreenRole::Share,
                _ => return Err(Error::InvalidFields),
            },
            requested: Permissions::new(self.rights).ok_or(Error::InvalidFields)?,
        })
    }
}
fn closed<T>(f: impl FnOnce() -> Result<T>) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()?.ok()
}
unsafe fn bytes<'a>(p: *const u8, n: usize, max: usize) -> Result<&'a [u8]> {
    require(!p.is_null() && n > 0 && n <= max)?;
    Ok(unsafe { std::slice::from_raw_parts(p, n) })
}
unsafe fn key(p: *const [u8; 32]) -> Result<Zeroizing<[u8; 32]>> {
    unsafe { p.as_ref() }
        .map(|v| Zeroizing::new(*v))
        .ok_or(Error::InvalidFields)
}
unsafe fn path<'a>(p: *const u8, n: usize) -> Result<&'a Path> {
    let v = unsafe { bytes(p, n, 4096) }?;
    let s = std::str::from_utf8(v).map_err(|_| Error::InvalidFields)?;
    require(!s.contains('\0'))?;
    Ok(Path::new(s))
}
/// Native-only pointers stay live/readable for the blocking call. No private inputs are returned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_enroll(
    installation: *const [u8; 32],
    member: *const [u8; 32],
    wrapping: *const [u8; 32],
    p: *const u8,
    n: usize,
    trusted: *const NativeCheckpoint,
    public: *const u8,
    len: usize,
) -> bool {
    closed(|| {
        let tip = unsafe { trusted.as_ref() }.ok_or(Error::InvalidFields)?;
        Custody::enroll(
            unsafe { path(p, n) }?,
            VaultKey::from_bytes(unsafe { key(wrapping) }?)?,
            &DeviceIdentity::from_seed(*unsafe { key(installation) }?)?,
            DeviceIdentity::from_seed(*unsafe { key(member) }?)?,
            (*tip).into(),
            unsafe { bytes(public, len, MAX_ENROLLMENT) }?,
        )
    })
    .is_some()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_open(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    p: *const u8,
    n: usize,
    trusted: *const NativeCheckpoint,
) -> *mut Custody {
    closed(|| {
        let tip = unsafe { trusted.as_ref() }.ok_or(Error::InvalidFields)?;
        Custody::reopen(
            unsafe { path(p, n) }?,
            VaultKey::from_bytes(unsafe { key(wrapping) }?)?,
            DeviceIdentity::from_seed(*unsafe { key(installation) }?)?,
            (*tip).into(),
        )
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_close(p: *mut Custody) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_share_policy(
    p: *const Custody,
    viewer: *const NativePeer,
    rights: u8,
    lifetime_ms: u64,
) -> *mut NativePolicy {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let peer = unsafe { viewer.as_ref() }.ok_or(Error::InvalidFields)?;
        p.share_policy(
            (*peer).into(),
            Permissions::new(rights).ok_or(Error::InvalidFields)?,
            lifetime_ms,
        )
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_view_policy(
    p: *const Custody,
    host: *const NativePeer,
    receipt: *const u8,
    n: usize,
) -> *mut NativePolicy {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let host = unsafe { host.as_ref() }.ok_or(Error::InvalidFields)?;
        p.view_policy((*host).into(), unsafe { bytes(receipt, n, MAX_RECEIPT) }?)
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
/// Null output/zero capacity returns public receipt length. Short output returns zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_policy_copy(
    p: *const NativePolicy,
    output: *mut u8,
    capacity: usize,
) -> usize {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let data = p.receipt()?;
        if output.is_null() {
            require(capacity == 0)?;
            return Ok(data.len());
        }
        require(capacity >= data.len())?;
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), output, data.len()) };
        Ok(data.len())
    })
    .unwrap_or(0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_policy_revoke(p: *const NativePolicy) {
    if let Some(p) = unsafe { p.as_ref() } {
        p.revoke()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_policy_free(p: *mut NativePolicy) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_prepare(
    p: *const Custody,
    policy: *const NativePolicy,
    peer: *const NativePeer,
    role: u8,
    rights: u8,
) -> *mut NativeReview {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let policy = unsafe { policy.as_ref() }.ok_or(Error::InvalidFields)?;
        let peer = unsafe { peer.as_ref() }.ok_or(Error::InvalidFields)?;
        p.prepare(
            policy,
            (*peer).into(),
            match role {
                0 => ScreenRole::View,
                1 => ScreenRole::Share,
                _ => return Err(Error::InvalidFields),
            },
            Permissions::new(rights).ok_or(Error::InvalidFields)?,
        )
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_review_details(
    p: *const NativeReview,
    out: *mut NativeDetails,
) -> bool {
    closed(|| {
        require(!out.is_null())?;
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        unsafe { out.write(p.details()?.into()) };
        Ok(())
    })
    .is_some()
}
/// Native UI first verifies the person and displays/confirms these exact details.
/// The review is consumed even when details mismatch. Approval uses the existing runner/free ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_review_confirm(
    p: *const NativeReview,
    details: *const NativeDetails,
) -> *mut NativeApproval {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let details = unsafe { details.as_ref() }
            .ok_or(Error::InvalidFields)
            .and_then(|v| (*v).details());
        p.confirm_parsed(details)
    })
    .map_or(std::ptr::null_mut(), Box::into_raw)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_review_free(p: *mut NativeReview) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) })
    }
}

/// Invalidates active/pending work without freeing the handle; safe during a
/// retained blocking fetch. Free only after all borrowed native calls return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_retire(p: *const Custody) {
    if let Some(p) = unsafe { p.as_ref() } {
        p.life.retire()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_policy_listen(
    p: *const Custody,
    policy: *const NativePolicy,
    relays: *const u8,
    n: usize,
) -> *mut NativePolicyServer {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let policy = unsafe { policy.as_ref() }.ok_or(Error::InvalidFields)?;
        let relays = serde_json::from_slice(unsafe { bytes(relays, n, 4096) }?)
            .map_err(|_| Error::InvalidFields)?;
        p.listen(policy, relays)
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_policy_server_route(
    p: *const NativePolicyServer,
    out: *mut u8,
    capacity: usize,
) -> usize {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let bytes = p.route()?;
        if out.is_null() {
            require(capacity == 0)?;
            return Ok(bytes.len());
        }
        require(capacity >= bytes.len())?;
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
        Ok(bytes.len())
    })
    .unwrap_or(0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_policy_server_stop(p: *const NativePolicyServer) {
    if let Some(p) = unsafe { p.as_ref() } {
        p.stop()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_policy_server_free(p: *mut NativePolicyServer) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) })
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_fetch_policy(
    p: *const Custody,
    host: *const NativePeer,
    route: *const u8,
    n: usize,
    relays: *const u8,
    m: usize,
    timeout_ms: u32,
) -> *mut NativePolicy {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let host = unsafe { host.as_ref() }.ok_or(Error::InvalidFields)?;
        let route = serde_json::from_slice(unsafe { bytes(route, n, 8192) }?)
            .map_err(|_| Error::InvalidFields)?;
        let relays = serde_json::from_slice(unsafe { bytes(relays, m, 4096) }?)
            .map_err(|_| Error::InvalidFields)?;
        p.fetch((*host).into(), route, relays, timeout_ms)
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}

/// Verified UI metadata only; it neither selects nor confirms a review.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_policy_details(
    p: *const NativePolicy,
    out: *mut NativeDetails,
) -> bool {
    closed(|| {
        require(!out.is_null())?;
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        unsafe { out.write(p.details()?.into()) };
        Ok(())
    })
    .is_some()
}
