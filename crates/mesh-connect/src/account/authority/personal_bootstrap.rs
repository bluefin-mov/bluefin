//! Explicit first-owner creation. Recovery custody is established before a
//! first Administrator ledger can be committed. Never inferred from pairing.
use super::{
    ledger::{Checkpoint, History, Ledger},
    *,
};
use crate::account::vault::{OVERHEAD, Record, VaultKey};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroize;

const MAX: usize = 128 * 1024;
const DOMAIN: &str = "native-personal-bootstrap-v1";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    domain: String,
    member: Id,
    installation: Id,
    target: Checkpoint,
    root: PublicKey,
    first: Change,
    archive: Vec<u8>,
}
impl Drop for Saved {
    fn drop(&mut self) {
        self.member.zeroize();
    }
}

fn private(path: &Path, basename: &str) -> Result<()> {
    require(
        path.is_absolute()
            && path.file_name().is_some_and(|n| n == basename)
            && !path
                .components()
                .any(|p| matches!(p, std::path::Component::ParentDir)),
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
fn regular(path: &Path) -> Result<std::fs::Metadata> {
    let meta = path
        .symlink_metadata()
        .map_err(|_| Error::CredentialStore)?;
    require(meta.is_file() && !meta.file_type().is_symlink())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        require(meta.permissions().mode() & 0o077 == 0 && meta.nlink() == 1)?;
    }
    Ok(meta)
}
fn read(path: &Path) -> Result<Vec<u8>> {
    private(path, "pending-bootstrap.sealed")?;
    let meta = regular(path)?;
    require(meta.len() <= (MAX + OVERHEAD) as u64)?;
    let mut bytes = vec![];
    File::open(path)
        .map_err(|_| Error::CredentialStore)?
        .take((MAX + OVERHEAD + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::CredentialStore)?;
    require(bytes.len() as u64 == meta.len())?;
    Ok(bytes)
}
fn sync_parent(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path.parent().ok_or(Error::CredentialStore)?)
        .and_then(|d| d.sync_all())
        .map_err(|_| Error::CredentialStore)?;
    Ok(())
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    private(path, "pending-bootstrap.sealed")?;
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
    sync_parent(path)?;
    require(read(path)? == bytes)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Details {
    pub current: Checkpoint,
    pub member: Id,
    pub installation: Id,
}

/// Contains a fresh local member, never an open root or a recovery credential.
/// The sealed pending record is kept until independent publication succeeds.
pub struct Bootstrap {
    saved: Saved,
    installation: DeviceIdentity,
    path: PathBuf,
    sealed: Id,
    cleaned: AtomicBool,
}
impl Bootstrap {
    /// Call only after explicit native consent to create a NEW personal account.
    /// protect must durably save the exact target and independently protected
    /// recovery archive/credential before returning success. No ledger exists yet.
    pub fn create(
        path: &Path,
        key: &VaultKey,
        installation: DeviceIdentity,
        protect: impl FnOnce(Details, &[u8], &str) -> Result<()>,
    ) -> Result<Self> {
        private(path, "pending-bootstrap.sealed")?;
        require(
            matches!(path.with_file_name("membership.redb").symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        )?;
        // Refuse an existing pending transaction before creating any new root.
        require(
            matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        )?;
        let (root, kit) = Root::create()?;
        let public = root.public()?;
        let account = Account::new(public.clone(), public.id())?;
        let member = DeviceIdentity::generate()?;
        let request =
            Request::prepare(account.head(), &member, &installation, Role::Administrator)?;
        let first = root.approve(&account, Action::Enroll(Box::new(request)))?;
        drop(root);
        let target = Checkpoint {
            account: account.id(),
            head: account.verify_change(&first)?,
            sequence: 1,
        };
        let saved = Saved {
            domain: DOMAIN.into(),
            member: *member.export_seed(),
            installation: PublicKey::of(&installation)?.id(),
            target,
            root: public,
            first,
            archive: kit.archive,
        };
        let clear = Zeroizing::new(serde_json::to_vec(&saved).map_err(|_| Error::InvalidFields)?);
        let sealed = key.seal(Record::MemberSecret, &clear)?;
        write_new(path, &sealed)?;
        let value = Self {
            saved,
            installation,
            path: path.into(),
            sealed: digest(DOMAIN.as_bytes(), &[&sealed]),
            cleaned: AtomicBool::new(false),
        };
        protect(
            value.details()?,
            &value.saved.archive,
            kit.credential.expose_secret(),
        )?;
        Ok(value)
    }
    /// The target and credential must come from independent protected custody,
    /// never from a peer, the pending file, or a library login. Proves that the
    /// exact pending account still has usable independently held root recovery.
    pub fn reopen(
        path: &Path,
        key: &VaultKey,
        installation: DeviceIdentity,
        trusted: Checkpoint,
        archive: &[u8],
        credential: &str,
    ) -> Result<Self> {
        require(!credential.is_empty() && credential.len() <= 4096)?;
        let sealed = read(path)?;
        let clear = key.open(Record::MemberSecret, &sealed)?;
        let saved: Saved = serde_json::from_slice(&clear).map_err(|_| Error::Authentication)?;
        require(
            saved.domain == DOMAIN
                && saved.target == trusted
                && trusted.sequence == 1
                && saved.installation == PublicKey::of(&installation)?.id()
                && !archive.is_empty()
                && archive.len() <= 8192
                && saved.archive == archive,
        )?;
        let recovery = SecretString::from(credential.to_owned());
        drop(Root::recover(trusted.account, archive, &recovery)?);
        let value = Self {
            saved,
            installation,
            path: path.into(),
            sealed: digest(DOMAIN.as_bytes(), &[&sealed]),
            cleaned: AtomicBool::new(false),
        };
        value.validate()?;
        Ok(value)
    }
    /// Explicit cancellation only while no membership database exists. The
    /// native CAS must refuse staged/published state and clear only this exact
    /// un-staged setup's protected recovery/target. No root recovery is needed.
    pub fn discard_pending(
        path: &Path,
        key: &VaultKey,
        installation: DeviceIdentity,
        discard: impl FnOnce(Details) -> Result<()>,
    ) -> Result<()> {
        require(
            matches!(path.with_file_name("membership.redb").symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        )?;
        let sealed = read(path)?;
        let clear = key.open(Record::MemberSecret, &sealed)?;
        let saved: Saved = serde_json::from_slice(&clear).map_err(|_| Error::Authentication)?;
        require(
            saved.domain == DOMAIN
                && saved.target.sequence == 1
                && saved.installation == PublicKey::of(&installation)?.id(),
        )?;
        let value = Self {
            saved,
            installation,
            path: path.into(),
            sealed: digest(DOMAIN.as_bytes(), &[&sealed]),
            cleaned: AtomicBool::new(false),
        };
        value.validate()?;
        discard(value.details()?)?;
        require(
            matches!(path.with_file_name("membership.redb").symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        )?;
        require(read(path)? == sealed)?;
        std::fs::remove_file(path).map_err(|_| Error::CredentialStore)?;
        sync_parent(path)
    }
    fn validate(&self) -> Result<()> {
        let account = self.history().verify(self.saved.target)?;
        let member = DeviceIdentity::from_seed(self.saved.member)?;
        let id = PublicKey::of(&member)?.id();
        require(
            account.active_role(&id) == Some(Role::Administrator)
                && account.personal_installation(id, &self.installation),
        )
    }
    fn history(&self) -> History {
        // Serialize through the public history representation; no secrets.
        History::initial(self.saved.root.clone(), self.saved.first.clone())
    }
    pub fn details(&self) -> Result<Details> {
        Ok(Details {
            current: self.saved.target,
            member: PublicKey::of(&DeviceIdentity::from_seed(self.saved.member)?)?.id(),
            installation: self.saved.installation,
        })
    }
    /// Cleanup status is separate from successful durable account publication.
    pub fn cleanup_complete(&self) -> bool {
        self.cleaned.load(Ordering::Acquire)
    }
    /// Stage performs native CAS from absent account to this exact pending
    /// checkpoint/history. It must also accept the identical staged retry.
    /// Publish atomically commits only that independently staged target.
    pub fn commit(
        &self,
        path: &Path,
        key: VaultKey,
        stage: impl FnOnce(Checkpoint, &[u8]) -> Result<()>,
        publish: impl FnOnce(Checkpoint) -> Result<()>,
    ) -> Result<Checkpoint> {
        private(path, "membership.redb")?;
        require(path.parent() == self.path.parent())?;
        let sealed = read(&self.path)?;
        require(digest(DOMAIN.as_bytes(), &[&sealed]) == self.sealed)?;
        // A mismatched native wrapping key must fail before staging or writing
        // a ledger that the original protected key could no longer reopen.
        drop(key.open(Record::MemberSecret, &sealed)?);
        self.validate()?;
        let public = serde_json::to_vec(&self.history()).map_err(|_| Error::InvalidFields)?;
        stage(self.saved.target, &public)?;
        let ledger = match path.symlink_metadata() {
            Ok(_) => {
                regular(path)?;
                Ledger::open(path, key, self.saved.target, &self.installation)?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ledger::join(
                path,
                key,
                DeviceIdentity::from_seed(self.saved.member)?,
                &self.installation,
                self.saved.target,
                self.saved.root.clone(),
                [Ok(self.saved.first.clone())],
            )?,
            Err(_) => return Err(Error::CredentialStore),
        };
        require(
            ledger.device_id()? == self.details()?.member
                && ledger.checkpoint() == self.saved.target,
        )?;
        drop(ledger);
        sync_parent(path)?;
        publish(self.saved.target)?;
        // Publication is the success boundary. Cleanup failure must never make
        // the native caller abandon an already published account. Report it
        // separately, and never delete substituted pending material.
        let cleanup = (|| -> Result<()> {
            require(digest(DOMAIN.as_bytes(), &[&read(&self.path)?]) == self.sealed)?;
            std::fs::remove_file(&self.path).map_err(|_| Error::CredentialStore)?;
            sync_parent(&self.path)
        })();
        self.cleaned.store(cleanup.is_ok(), Ordering::Release);
        Ok(self.saved.target)
    }
}
