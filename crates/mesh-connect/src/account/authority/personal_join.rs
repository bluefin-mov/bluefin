//! Explicit native joining of an existing independently anchored account.
//! Neither pairing nor an NAS session is membership. No account root is created.
//! The native caller obtains local verification at both confirmation boundaries.
use super::ledger::{Checkpoint, Ledger};
use super::*;
use crate::{
    account::vault::{OVERHEAD, Record, VaultKey},
    device_link::Peer,
    native::PqcEndpoint,
};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use zeroize::Zeroize;

pub const SERVICE: &str = "bluefin/personal-consent/1";
const MAX_CHANGES: u64 = 16384;
const MAX_PENDING: usize = 16384;
const MAX_HISTORY: usize = 8 * 1024 * 1024;
const REVIEW: &[u8] = b"bluefin/connect/personal-join/review/v1\0";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    v: u8,
    domain: String,
    member: [u8; 32],
    installation: Id,
    trusted: Checkpoint,
    administrator: Peer,
}
impl Drop for Saved {
    fn drop(&mut self) {
        self.member.zeroize()
    }
}
fn private_parent(path: &Path) -> Result<()> {
    require(
        path.is_absolute()
            && path
                .file_name()
                .is_some_and(|v| v == "pending-personal.sealed")
            && !path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
    )?;
    let parent = path.parent().ok_or(Error::CredentialStore)?;
    let meta = parent
        .symlink_metadata()
        .map_err(|_| Error::CredentialStore)?;
    require(
        meta.is_dir()
            && !meta.file_type().is_symlink()
            && parent.canonicalize().map_err(|_| Error::CredentialStore)? == parent,
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        require(meta.permissions().mode() & 0o077 == 0)?;
    }
    Ok(())
}
fn read(path: &Path) -> Result<Vec<u8>> {
    private_parent(path)?;
    let meta = path
        .symlink_metadata()
        .map_err(|_| Error::CredentialStore)?;
    require(
        meta.is_file()
            && !meta.file_type().is_symlink()
            && meta.len() <= (MAX_PENDING + OVERHEAD) as u64,
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        require(meta.permissions().mode() & 0o077 == 0 && meta.nlink() == 1)?;
    }
    let mut bytes = vec![];
    File::open(path)
        .map_err(|_| Error::CredentialStore)?
        .take((MAX_PENDING + OVERHEAD + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::CredentialStore)?;
    require(bytes.len() as u64 == meta.len())?;
    Ok(bytes)
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    private_parent(path)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|_| Error::CredentialStore)?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| Error::CredentialStore)?;
    drop(file);
    #[cfg(unix)]
    File::open(path.parent().ok_or(Error::CredentialStore)?)
        .and_then(|d| d.sync_all())
        .map_err(|_| Error::CredentialStore)?;
    require(read(path)? == bytes)
}

/// An encrypted durable pending member, not an account, session or resource grant.
/// No seed export, serialization or Clone. Retry uses this same member key.
pub struct Viewer {
    member: DeviceIdentity,
    installation: DeviceIdentity,
    trusted: Checkpoint,
    administrator: Peer,
    path: PathBuf,
    sealed_digest: Id,
}
impl Viewer {
    pub async fn endpoint(&self, policy: crate::native::RelayPolicy) -> Result<PqcEndpoint> {
        PqcEndpoint::client_with_policy(&self.installation, policy).await
    }
    /// The native person explicitly starts joining this already trusted account.
    /// Generate only a local member key; reuse the selected paired installation.
    pub fn prepare(
        path: &Path,
        key: &VaultKey,
        installation: DeviceIdentity,
        trusted: Checkpoint,
        administrator: Peer,
    ) -> Result<Self> {
        require(
            (1..=MAX_CHANGES).contains(&trusted.sequence)
                && trusted.account != [0; 32]
                && trusted.head != [0; 32]
                && administrator.endpoint_id != [0; 32]
                && administrator.certificate_sha256 != [0; 32]
                && administrator.endpoint_id != installation.listener_endpoint_id()?,
        )?;
        let member = DeviceIdentity::generate()?;
        let saved = Saved {
            v: 1,
            domain: "native-personal-join-v1".into(),
            member: *member.export_seed(),
            installation: PublicKey::of(&installation)?.id(),
            trusted,
            administrator,
        };
        let plain = Zeroizing::new(serde_json::to_vec(&saved).map_err(|_| Error::InvalidFields)?);
        let sealed = key.seal(Record::MemberSecret, &plain)?;
        write_new(path, &sealed)?;
        Self::reopen(path, key, installation, trusted, administrator)
    }
    pub fn reopen(
        path: &Path,
        key: &VaultKey,
        installation: DeviceIdentity,
        trusted: Checkpoint,
        administrator: Peer,
    ) -> Result<Self> {
        let sealed = read(path)?;
        let sealed_digest = digest(b"bluefin/native-personal-pending/v1", &[&sealed]);
        let clear = key.open(Record::MemberSecret, &sealed)?;
        let saved: Saved = serde_json::from_slice(&clear).map_err(|_| Error::Authentication)?;
        require(
            saved.v == 1
                && saved.domain == "native-personal-join-v1"
                && saved.installation == PublicKey::of(&installation)?.id()
                && saved.trusted == trusted
                && saved.administrator == administrator,
        )?;
        Ok(Self {
            member: DeviceIdentity::from_seed(saved.member)?,
            installation,
            trusted,
            administrator,
            path: path.into(),
            sealed_digest,
        })
    }
    pub fn recover_enrollment(
        &self,
        path: &Path,
        key: VaultKey,
        target: Checkpoint,
        public: &[u8],
        publish: impl FnOnce(Checkpoint) -> Result<()>,
    ) -> Result<Checkpoint> {
        require(!public.is_empty() && public.len() <= MAX_HISTORY)?;
        let history: ledger::History =
            serde_json::from_slice(public).map_err(|_| Error::InvalidFields)?;
        let account = history.verify_extension(self.trusted, target)?;
        let member = PublicKey::of(&self.member)?.id();
        require(
            account.active_role(&member) == Some(Role::Personal)
                && account.personal_installation(member, &self.installation),
        )?;
        let local = match path.symlink_metadata() {
            Ok(meta) => {
                require(meta.is_file() && !meta.file_type().is_symlink())?;
                Ledger::open(path, key, target, &self.installation)?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let value: serde_json::Value =
                    serde_json::from_slice(public).map_err(|_| Error::InvalidFields)?;
                let root: PublicKey = serde_json::from_value(value["root"].clone())
                    .map_err(|_| Error::InvalidFields)?;
                let changes: Vec<Change> = serde_json::from_value(value["changes"].clone())
                    .map_err(|_| Error::InvalidFields)?;
                Ledger::join(
                    path,
                    key,
                    self.member.clone(),
                    &self.installation,
                    target,
                    root,
                    changes.into_iter().map(Ok),
                )?
            }
            Err(_) => return Err(Error::CredentialStore),
        };
        require(local.device_id()? == member)?;
        publish(target)?;
        self.clear_pending()?;
        Ok(target)
    }

    fn clear_pending(&self) -> Result<()> {
        match self.path.symlink_metadata() {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(Error::CredentialStore),
            Ok(_) => {}
        }
        require(
            digest(b"bluefin/native-personal-pending/v1", &[&read(&self.path)?])
                == self.sealed_digest,
        )?;
        std::fs::remove_file(&self.path).map_err(|_| Error::CredentialStore)?;
        #[cfg(unix)]
        File::open(self.path.parent().ok_or(Error::CredentialStore)?)
            .and_then(|dir| dir.sync_all())
            .map_err(|_| Error::CredentialStore)?;
        Ok(())
    }

    /// Endpoint must belong to this existing installation. The route comes from
    /// its protected pairing journal and must match the saved administrator pin.
    pub async fn connect(
        &self,
        endpoint: &PqcEndpoint,
        route: &crate::device_link_journal::PeerRoute,
    ) -> Result<(PqcConnection, Offer)> {
        require(
            route.peer == self.administrator
                && endpoint.endpoint_id() == self.installation.listener_endpoint_id()?
                && endpoint.certificate_sha256() == self.installation.certificate_sha256(),
        )?;
        let mut channel = endpoint.connect_server(&route.address(SERVICE)?).await?;
        let offer = self.receive_offer(&mut channel).await?;
        Ok((channel, offer))
    }
    async fn receive_offer(&self, channel: &mut PqcConnection) -> Result<Offer> {
        let greeting: Greeting = channel.receive().await?;
        require(
            greeting.current.account == self.trusted.account
                && greeting.current.sequence >= self.trusted.sequence
                && greeting.current.sequence <= MAX_CHANGES,
        )?;
        let mut account = Account::new(greeting.root.clone(), self.trusted.account)?;
        let mut changes = vec![];
        let mut budget = 0usize;
        for i in 1..=greeting.current.sequence {
            let change: Change = channel.receive().await?;
            budget = budget
                .checked_add(crate::protocol::encode(&change)?.len())
                .ok_or(Error::TooLarge)?;
            require(budget <= MAX_HISTORY)?;
            account.apply(&change)?;
            if i == self.trusted.sequence {
                require(account.head() == self.trusted.head)?;
            }
            changes.push(change);
        }
        require(account.head() == greeting.current.head)?;
        account.verify_administrator_session(
            channel,
            self.administrator.endpoint_id,
            &greeting.proof,
        )?;
        let request = Request::prepare(
            greeting.current.head,
            &self.member,
            &self.installation,
            Role::Personal,
        )?;
        let details = JoinDetails::new(
            greeting.current,
            self.administrator,
            &request,
            channel.binding(),
        );
        Ok(Offer {
            viewer: Self {
                member: self.member.clone(),
                installation: self.installation.clone(),
                trusted: self.trusted,
                administrator: self.administrator,
                path: self.path.clone(),
                sealed_digest: self.sealed_digest,
            },
            current: greeting.current,
            root: greeting.root,
            changes,
            request,
            details,
        })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Greeting {
    current: Checkpoint,
    root: PublicKey,
    proof: SessionProof,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    current: Checkpoint,
    change: Option<Change>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct JoinDetails {
    pub current: Checkpoint,
    pub paired: Peer,
    pub member: Id,
    pub installation: Id,
    pub decision: Id,
}
impl JoinDetails {
    fn new(current: Checkpoint, paired: Peer, request: &Request, binding: Id) -> Self {
        let member = request.device_id();
        let installation = request.installation_id();
        let decision = digest(
            REVIEW,
            &[
                &current.account,
                &current.head,
                &current.sequence.to_be_bytes(),
                &paired.endpoint_id,
                &paired.certificate_sha256,
                &member,
                &installation,
                &binding,
            ],
        );
        Self {
            current,
            paired,
            member,
            installation,
            decision,
        }
    }
}
pub struct Offer {
    viewer: Viewer,
    current: Checkpoint,
    root: PublicKey,
    changes: Vec<Change>,
    request: Request,
    details: JoinDetails,
}
impl Offer {
    pub fn details(&self) -> JoinDetails {
        self.details
    }
    /// Called after native local verification/consent to the exact account and
    /// paired administrator. No request is sent by merely opening the offer.
    pub async fn confirm(
        self,
        confirmed: JoinDetails,
        channel: &mut PqcConnection,
    ) -> Result<Enrollment> {
        require(
            confirmed == self.details
                && !channel.is_closed()
                && JoinDetails::new(
                    self.current,
                    self.viewer.administrator,
                    &self.request,
                    channel.binding(),
                ) == self.details,
        )?;
        channel.send(&self.request).await?;
        let receipt: Receipt = channel.receive().await?;
        let mut account = Account::new(self.root.clone(), self.current.account)?;
        let mut changes = self.changes;
        for change in &changes {
            account.apply(change)?;
        }
        if let Some(change) = receipt.change {
            require(receipt.current.sequence == self.current.sequence + 1)?;
            account.apply(&change)?;
            changes.push(change);
        } else {
            require(receipt.current == self.current)?;
        }
        require(
            account.id() == receipt.current.account
                && account.head() == receipt.current.head
                && account.active_role(&PublicKey::of(&self.viewer.member)?.id())
                    == Some(Role::Personal)
                && account.personal_installation(
                    PublicKey::of(&self.viewer.member)?.id(),
                    &self.viewer.installation,
                ),
        )?;
        channel.send(&1u8).await?;
        Ok(Enrollment {
            viewer: self.viewer,
            current: receipt.current,
            root: self.root,
            changes,
        })
    }
}
pub struct Enrollment {
    viewer: Viewer,
    current: Checkpoint,
    root: PublicKey,
    changes: Vec<Change>,
}
impl Enrollment {
    pub fn checkpoint(&self) -> Checkpoint {
        self.current
    }
    pub fn public_enrollment(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(&serde_json::json!({"root":self.root,"changes":self.changes}))
            .map_err(|_| Error::InvalidFields)
    }
    /// The platform stages a separately protected old->new anchor intent before
    /// effect, then publishes the new checkpoint only after durable join. A
    /// failure keeps the encrypted pending member; never generate a replacement.
    pub fn commit(
        self,
        path: &Path,
        key: VaultKey,
        stage: impl FnOnce(Checkpoint, Checkpoint, &[u8]) -> Result<()>,
        publish: impl FnOnce(Checkpoint) -> Result<()>,
    ) -> Result<Checkpoint> {
        let public = self.public_enrollment()?;
        stage(self.viewer.trusted, self.current, &public)?;
        let ledger = Ledger::join(
            path,
            key,
            self.viewer.member.clone(),
            &self.viewer.installation,
            self.current,
            self.root,
            self.changes.into_iter().map(Ok),
        )?;
        require(ledger.checkpoint() == self.current)?;
        publish(self.current)?;
        // Removal occurs only after both durable stores confirm completion.
        self.viewer.clear_pending()?;
        Ok(self.current)
    }
}

/// One exact live request. Dropping it is cancellation, not enrollment.
pub struct HostReview {
    request: Request,
    details: JoinDetails,
    started: Instant,
    already: bool,
}
impl HostReview {
    /// Administrator ledger is already opened from native independent custody.
    /// The expected peer is the native caller's saved, explicitly selected pin.
    pub async fn receive(
        ledger: &Ledger,
        installation: &DeviceIdentity,
        peer: Peer,
        channel: &mut PqcConnection,
    ) -> Result<Self> {
        require(
            ledger.account().active_role(&ledger.device_id()?) == Some(Role::Administrator)
                && channel
                    .peer_device()
                    .is_some_and(|device| device.certificate_sha256() == peer.certificate_sha256),
        )?;
        let current = ledger.checkpoint();
        let proof = ledger.prove(installation, channel)?;
        channel
            .send(&Greeting {
                current,
                root: ledger.public_root(),
                proof,
            })
            .await?;
        require(current.sequence <= MAX_CHANGES)?;
        let mut budget = 0usize;
        for i in 1..=current.sequence {
            // Charge the exact frame we send, encoding each signed change once.
            let frame = crate::protocol::encode(&ledger.change(i)?)?;
            budget = budget.checked_add(frame.len()).ok_or(Error::TooLarge)?;
            require(budget <= MAX_HISTORY)?;
            channel.send_frame(&frame).await?;
        }
        let request: Request = channel.receive().await?;
        let already = ledger.account().validate_personal_join(
            ledger.device_id()?,
            &request,
            peer,
            channel,
        )?;
        let details = JoinDetails::new(current, peer, &request, channel.binding());
        Ok(Self {
            request,
            details,
            started: Instant::now(),
            already,
        })
    }
    pub fn details(&self) -> JoinDetails {
        self.details
    }
    /// Native person confirms the exact request before any approval signature.
    /// Stage must durably record the signed transition outside ledger backups;
    /// publish updates that independent checkpoint before network acknowledgement.
    /// Cancellation is honored before stage. After stage the approved transition
    /// must be reconciled, never silently rolled back or replaced by new keys.
    pub async fn approve(
        self,
        confirmed: JoinDetails,
        ledger: &mut Ledger,
        channel: &mut PqcConnection,
        stage: impl FnOnce(Checkpoint, Checkpoint, &Change) -> Result<()>,
        publish: impl FnOnce(Checkpoint) -> Result<()>,
    ) -> Result<Checkpoint> {
        require(
            confirmed == self.details
                && ledger.checkpoint() == self.details.current
                && !channel.is_closed()
                && self.started.elapsed() < Duration::from_secs(120)
                && JoinDetails::new(
                    ledger.checkpoint(),
                    self.details.paired,
                    &self.request,
                    channel.binding(),
                ) == self.details,
        )?;
        require(
            ledger.account().validate_personal_join(
                ledger.device_id()?,
                &self.request,
                self.details.paired,
                channel,
            )? == self.already,
        )?;
        let change = if self.already {
            None
        } else {
            let change = ledger.approve(Action::Enroll(Box::new(self.request)))?;
            let current = ledger.successor(&change)?;
            stage(ledger.checkpoint(), current, &change)?;
            ledger.commit(&change)?;
            publish(current)?;
            Some(change)
        };
        let current = ledger.checkpoint();
        channel.send(&Receipt { current, change }).await?;
        require(channel.receive::<u8>().await? == 1)?;
        Ok(current)
    }
}

/// Reconcile only a transition already held in independent native custody.
/// Never call with a pending record fetched from a server or inferred from DB.
/// Both crash positions converge to the same previously confirmed signed tip.
pub fn reconcile(
    path: &Path,
    key: VaultKey,
    installation: &DeviceIdentity,
    prior: Checkpoint,
    target: Checkpoint,
    pending: &Change,
) -> Result<Ledger> {
    reconcile_enrollment(path, key, installation, prior, target, pending, Role::Personal)
}

/// Only consume a Browser transition staged by native custody. The Personal
/// recovery entry point deliberately cannot finish this approval, or vice versa.
pub fn reconcile_browser(
    path: &Path,
    key: VaultKey,
    installation: &DeviceIdentity,
    prior: Checkpoint,
    target: Checkpoint,
    pending: &Change,
) -> Result<Ledger> {
    reconcile_enrollment(path, key, installation, prior, target, pending, Role::Browser)
}

fn reconcile_enrollment(
    path: &Path,
    key: VaultKey,
    installation: &DeviceIdentity,
    prior: Checkpoint,
    target: Checkpoint,
    pending: &Change,
    role: Role,
) -> Result<Ledger> {
    require(
        target.account == prior.account
            && prior.sequence.checked_add(1) == Some(target.sequence)
            && matches!(&pending.action,Action::Enroll(request) if request.role()==role),
    )?;
    let copy = VaultKey::from_bytes(Zeroizing::new(*key.for_storage()))?;
    if let Ok(ledger) = Ledger::open(path, copy, target, installation) {
        require(ledger.device_id()? == pending.signer)?;
        require(
            serde_json::to_vec(&ledger.change(target.sequence)?)
                .map_err(|_| Error::InvalidFields)?
                == serde_json::to_vec(pending).map_err(|_| Error::InvalidFields)?,
        )?;
        let mut account = Account::new(ledger.public_root(), prior.account)?;
        let mut budget = 0usize;
        for i in 1..=target.sequence {
            let change = ledger.change(i)?;
            budget = budget
                .checked_add(crate::protocol::encode(&change)?.len())
                .ok_or(Error::TooLarge)?;
            require(budget <= MAX_HISTORY)?;
            account.apply(&change)?;
            if i == prior.sequence {
                require(account.head() == prior.head)?;
            }
        }
        require(account.head() == target.head)?;
        return Ok(ledger);
    }
    let mut ledger = Ledger::open(path, key, prior, installation)?;
    require(ledger.device_id()? == pending.signer)?;
    require(ledger.successor(pending)? == target)?;
    ledger.commit(pending)?;
    Ok(ledger)
}
