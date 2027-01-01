//! Native account storage in a private directory selected by the platform.
//! The platform keeps its wrapping key and trusted checkpoint independently.
//! A missing checkpoint must go through recovery, never automatic re-creation.
use super::*;
use crate::account::vault::{Record, VaultKey};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use std::{fs::OpenOptions, path::Path};

const TABLE: TableDefinition<u64, &[u8]> = TableDefinition::new("connect.membership.v1");
const ROOT: u64 = 0;
const SECRET: u64 = u64::MAX;
const TIP: u64 = u64::MAX - 1;
const LIMIT: u64 = 16_384;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub account: Id,
    pub head: Id,
    pub sequence: u64,
}

/// Public candidate history for a resource owner. Never use a checkpoint
/// supplied alongside it as a trust anchor. This contains no local credentials.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    root: PublicKey,
    changes: Vec<Change>,
}
impl History {
    pub(super) fn initial(root: PublicKey, first: Change) -> Self {
        Self { root, changes: vec![first] }
    }
    pub fn verify(&self, expected: Checkpoint) -> Result<Account> {
        self.verify_extension(expected, expected)
    }

    /// Check both externally trusted checkpoints in one signed replay. A
    /// larger sequence alone does not establish descent from a trusted head.
    pub fn verify_extension(&self, previous: Checkpoint, expected: Checkpoint) -> Result<Account> {
        require(
            previous.account == expected.account
                && (1..=LIMIT).contains(&expected.sequence)
                && (1..=expected.sequence).contains(&previous.sequence)
                && self.changes.len() as u64 == expected.sequence,
        )?;
        let mut account = Account::new(self.root.clone(), expected.account)?;
        for (index, change) in self.changes.iter().enumerate() {
            account.apply(change)?;
            if index as u64 + 1 == previous.sequence {
                require(account.head() == previous.head)?;
            }
        }
        require(account.head() == expected.head)?;
        Ok(account)
    }
}

/// Explicit replacement after local verification. The prior pin must come from
/// independent current custody. Never take it from a recovery file or replica.
/// On retry, pending must be the exact encrypted bytes retained by stage.
pub struct OfflineRestore<'a> {
    pub prior: Checkpoint,
    pub history: History,
    pub kit: &'a Recovery,
    pub pending: Option<&'a [u8]>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplacementIntent {
    prior: Checkpoint,
    member: Id,
    change: Change,
}

impl Drop for ReplacementIntent {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.member.zeroize();
    }
}

impl OfflineRestore<'_> {
    /// Stage must durably compare-and-swap the independently held prior to the
    /// exact pending target and bytes, accepting only an identical retry.
    /// Publish must commit that staged target with its signed public history.
    /// Neither callback may expose the pending bytes to peers. Keep the new
    /// wrapping key and installation available until reconciliation succeeds.
    pub fn commit(
        mut self,
        path: &Path,
        key: VaultKey,
        installation: &DeviceIdentity,
        stage: impl FnOnce(Checkpoint, Checkpoint, &[u8]) -> Result<()>,
        publish: impl FnOnce(Checkpoint, &[u8]) -> Result<()>,
    ) -> Result<Checkpoint> {
        use super::personal_bootstrap::{private, regular, sync_parent};
        private(path, "membership.redb")?;
        for name in ["pending-personal.sealed", "pending-bootstrap.sealed"] {
            require(matches!(path.with_file_name(name).symlink_metadata(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound))?;
        }
        let existing = match path.symlink_metadata() {
            Ok(_) => {
                require(self.pending.is_some())?;
                regular(path)?;
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Err(Error::CredentialStore),
        };
        require(
            self.prior.sequence < LIMIT
                && installation.export_seed().as_ref() != key.for_storage().as_slice(),
        )?;
        let account = self.history.verify(self.prior)?;
        let root = Root::recover(self.prior.account, &self.kit.archive, &self.kit.credential)?;
        require(root.public()? == account.root)?;
        let (intent, sealed) = if let Some(bytes) = self.pending {
            require(bytes.len() <= 128 * 1024)?;
            let clear = key.open(Record::MemberSecret, bytes)?;
            let intent: ReplacementIntent =
                serde_json::from_slice(&clear).map_err(|_| Error::Authentication)?;
            require(intent.prior == self.prior)?;
            (intent, bytes.to_vec())
        } else {
            let member = DeviceIdentity::generate()?;
            let request =
                Request::prepare(self.prior.head, &member, installation, Role::Administrator)?;
            let intent = ReplacementIntent {
                prior: self.prior,
                member: *member.export_seed(),
                change: root.approve(&account, Action::Recover(Box::new(request)))?,
            };
            let clear =
                Zeroizing::new(serde_json::to_vec(&intent).map_err(|_| Error::InvalidFields)?);
            let sealed = key.seal(Record::MemberSecret, &clear)?;
            (intent, sealed)
        };
        drop(root);
        let member = DeviceIdentity::from_seed(intent.member)?;
        let Action::Recover(request) = &intent.change.action else {
            return Err(Error::Authentication);
        };
        require(
            intent.change.signer == self.prior.account
                && request.device == PublicKey::of(&member)?
                && request.installation == PublicKey::of(installation)?,
        )?;
        let target = Checkpoint {
            account: self.prior.account,
            head: account.verify_change(&intent.change)?,
            sequence: self.prior.sequence + 1,
        };
        self.history.changes.push(intent.change.clone());
        let public = serde_json::to_vec(&self.history).map_err(|_| Error::InvalidFields)?;
        require(public.len() <= 8 * 1024 * 1024)?;
        require(sealed.len() <= 128 * 1024)?;
        stage(self.prior, target, &sealed)?;
        if !existing {
            let copy = VaultKey::from_bytes(Zeroizing::new(*key.for_storage()))?;
            drop(Ledger::join(
                path,
                copy,
                member,
                installation,
                target,
                self.history.root,
                self.history.changes.into_iter().map(Ok),
            )?);
        }
        let ledger = Ledger::open(path, key, target, installation)?;
        require(
            ledger.device_id()? == request.device.id()
                && ledger.account().active_role(&request.device.id()) == Some(Role::Administrator),
        )?;
        sync_parent(path)?;
        publish(target, &public)?;
        Ok(target)
    }
}

pub struct Ledger {
    db: Database,
    key: VaultKey,
    account: Account,
    device: DeviceIdentity,
    sequence: u64,
}

fn storage<T, E>(result: std::result::Result<T, E>) -> Result<T> {
    result.map_err(|_| Error::CredentialStore)
}

fn encode<T: Serialize>(key: &VaultKey, index: u64, value: &T) -> Result<Vec<u8>> {
    let plain = Zeroizing::new(serde_json::to_vec(value).map_err(|_| Error::InvalidFields)?);
    key.seal(Record::Membership(index), &plain)
}

fn decode<T: serde::de::DeserializeOwned>(key: &VaultKey, index: u64, bytes: &[u8]) -> Result<T> {
    let plain = key.open(Record::Membership(index), bytes)?;
    serde_json::from_slice(&plain).map_err(|_| Error::Authentication)
}

impl Ledger {
    /// For a new person after local verification. Reuse the installation's
    /// existing transport key. Generate a distinct member key and offline root.
    /// The caller must save the recovery kit before considering setup complete.
    pub fn create(
        path: &Path,
        key: VaultKey,
        installation: &DeviceIdentity,
    ) -> Result<(Self, Recovery)> {
        let (root, kit) = Root::create()?;
        let public = root.public()?;
        let account = Account::new(public.clone(), public.id())?;
        let device = DeviceIdentity::generate()?;
        let request = Request::prepare(account.head(), &device, installation, Role::Administrator)?;
        let first = root.approve(&account, Action::Enroll(Box::new(request)))?;
        drop(root);
        let head = account.verify_change(&first)?;
        let expected = Checkpoint {
            account: account.id(),
            head,
            sequence: 1,
        };
        let ledger = Self::join(
            path,
            key,
            device,
            installation,
            expected,
            public,
            [Ok(first)],
        )?;
        Ok((ledger, kit))
    }

    /// Recover to a fresh installation after native user verification. The
    /// current checkpoint must come from independent custody, not the archive
    /// or the server supplying the history. Publish the new checkpoint only
    /// after this returns and the host has protected its new wrapping key.
    /// No old member credential, root key or resource grant is imported.
    pub fn restore(
        path: &Path,
        key: VaultKey,
        installation: &DeviceIdentity,
        trusted: Checkpoint,
        history: History,
        kit: &Recovery,
    ) -> Result<Self> {
        require(trusted.sequence < LIMIT)?;
        let account = history.verify(trusted)?;
        let member = DeviceIdentity::generate()?;
        let request = Request::prepare(trusted.head, &member, installation, Role::Administrator)?;
        let root = Root::recover(trusted.account, &kit.archive, &kit.credential)?;
        let replacement = root.approve(&account, Action::Recover(Box::new(request)))?;
        drop(root);
        Self::install_replacement(path, key, member, installation, account, history, replacement)
    }

    /// Complete a locally verified replacement without importing an offline
    /// root. Recheck the named trustees against the independently pinned prior
    /// history. Never accept a peer's proposed successor as a trust anchor.
    pub fn restore_with_trustees(
        path: &Path,
        key: VaultKey,
        member: DeviceIdentity,
        installation: &DeviceIdentity,
        trusted: Checkpoint,
        history: History,
        replacement: Change,
    ) -> Result<Self> {
        require(trusted.sequence < LIMIT && replacement.signer != trusted.account)?;
        let account = history.verify(trusted)?;
        Self::install_replacement(path, key, member, installation, account, history, replacement)
    }

    fn install_replacement(
        path: &Path,
        key: VaultKey,
        member: DeviceIdentity,
        installation: &DeviceIdentity,
        account: Account,
        history: History,
        replacement: Change,
    ) -> Result<Self> {
        let Action::Recover(request) = &replacement.action else {
            return Err(Error::Authentication);
        };
        require(
            request.device == PublicKey::of(&member)?
                && request.installation == PublicKey::of(installation)?,
        )?;
        let next = Checkpoint {
            account: account.id(),
            head: account.verify_change(&replacement)?,
            sequence: history.changes.len() as u64 + 1,
        };
        let records = history.changes.into_iter().chain([replacement]).map(Ok);
        Self::join(path, key, member, installation, next, history.root, records)
    }

    /// Import the exact chain authorized by the trusted native approver, one
    /// bounded record at a time. Neither a code nor the peer supplying records
    /// can choose the independently confirmed checkpoint. Only this device has
    /// its member seed. An installation must never receive the issuer's keys.
    pub fn join(
        path: &Path,
        key: VaultKey,
        device: DeviceIdentity,
        installation: &DeviceIdentity,
        expected: Checkpoint,
        root: PublicKey,
        changes: impl IntoIterator<Item = Result<Change>>,
    ) -> Result<Self> {
        require((1..=LIMIT).contains(&expected.sequence))?;
        let account = Account::new(root, expected.account)?;
        let local = (PublicKey::of(&device)?.id(), PublicKey::of(installation)?);
        Self::persist(path, key, account, device, expected, local, changes)
    }

    /// Send these public records only over an authorized encrypted channel.
    pub fn public_root(&self) -> PublicKey {
        self.account.root.clone()
    }
    /// Bound the export before allocating. For larger histories, stream changes.
    pub fn history(&self, max_changes: u64) -> Result<History> {
        require(self.sequence <= max_changes)?;
        Ok(History {
            root: self.public_root(),
            changes: (1..=self.sequence)
                .map(|i| self.change(i))
                .collect::<Result<_>>()?,
        })
    }
    pub fn change(&self, sequence: u64) -> Result<Change> {
        require((1..=self.sequence).contains(&sequence))?;
        let tx = storage(self.db.begin_read())?;
        let table = storage(tx.open_table(TABLE))?;
        let entry = storage(table.get_owned(sequence))?.ok_or(Error::Authentication)?;
        decode(&self.key, sequence, entry.value())
    }

    fn persist(
        path: &Path,
        key: VaultKey,
        account: Account,
        device: DeviceIdentity,
        expected: Checkpoint,
        local: (Id, PublicKey),
        changes: impl IntoIterator<Item = Result<Change>>,
    ) -> Result<Self> {
        let mut opts = OpenOptions::new();
        opts.create_new(true).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        // Keep the exclusively created file open across initialization.
        let backend = redb::backends::FileBackend::new(storage(opts.open(path))?);
        let db = storage(Database::builder().create_with_backend(backend))?;
        let mut ledger = Self {
            db,
            key,
            account,
            device,
            sequence: expected.sequence,
        };
        let tx = storage(ledger.db.begin_write())?;
        {
            let mut t = storage(tx.open_table(TABLE))?;
            let secret = ledger
                .key
                .seal(Record::MemberSecret, ledger.device.export_seed().as_ref())?;
            let mut changes = changes.into_iter();
            for index in 1..=expected.sequence {
                let item = changes.next().ok_or(Error::Authentication)??;
                ledger.account.apply(&item)?;
                let bytes = encode(&ledger.key, index, &item)?;
                require(storage(t.insert(index, bytes.as_slice()))?.is_none())?;
            }
            require(changes.next().is_none() && ledger.checkpoint() == expected)?;
            let member = ledger
                .account
                .devices
                .get(&local.0)
                .ok_or(Error::Authentication)?;
            require(!member.revoked && member.installation == local.1)?;
            for (index, record) in [
                (ROOT, encode(&ledger.key, ROOT, &ledger.account.root)?),
                (SECRET, secret),
                (TIP, encode(&ledger.key, TIP, &ledger.checkpoint())?),
            ] {
                require(storage(t.insert(index, record.as_slice()))?.is_none())?;
            }
        }
        storage(tx.commit())?;
        #[cfg(unix)]
        {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            storage(std::fs::File::open(parent).and_then(|dir| dir.sync_all()))?;
        }
        Ok(ledger)
    }

    /// Reconstruct only from the pinned prefix. Verify every hybrid signature
    /// even though the storage envelopes have already authenticated locally.
    pub fn open(
        path: &Path,
        key: VaultKey,
        expected: Checkpoint,
        installation: &DeviceIdentity,
    ) -> Result<Self> {
        require((1..=LIMIT).contains(&expected.sequence))?;
        let metadata = storage(path.symlink_metadata())?;
        require(metadata.is_file())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            require(metadata.nlink() == 1 && metadata.mode() & 0o077 == 0)?;
        }
        let db = storage(Database::open(path))?;
        let (account, device) = {
            let tx = storage(db.begin_read())?;
            let t = storage(tx.open_table(TABLE))?;
            let read = |index| -> Result<Vec<u8>> {
                let record = storage(t.get_owned(index))?.ok_or(Error::Authentication)?;
                require(record.value().len() <= 512 * 1024 + crate::account::vault::OVERHEAD)?;
                Ok(record.value().to_vec())
            };
            require(decode::<Checkpoint>(&key, TIP, &read(TIP)?)? == expected)?;
            let root = decode(&key, ROOT, &read(ROOT)?)?;
            let mut account = Account::new(root, expected.account)?;
            for i in 1..=expected.sequence {
                let change = decode(&key, i, &read(i)?)?;
                account.apply(&change)?;
            }
            require(account.head() == expected.head)?;
            let bytes = key.open(Record::MemberSecret, &read(SECRET)?)?;
            let seed =
                Zeroizing::new(Id::try_from(bytes.as_slice()).map_err(|_| Error::Authentication)?);
            let device = DeviceIdentity::from_seed(*seed)?;
            let id = PublicKey::of(&device)?.id();
            let member = account.devices.get(&id).ok_or(Error::Authentication)?;
            require(member.installation == PublicKey::of(installation)?)?;
            (account, device)
        };
        Ok(Self {
            db,
            key,
            account,
            device,
            sequence: expected.sequence,
        })
    }
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            account: self.account.id(),
            head: self.account.head(),
            sequence: self.sequence,
        }
    }
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn device_id(&self) -> Result<Id> {
        Ok(PublicKey::of(&self.device)?.id())
    }
    pub fn prove(
        &self,
        installation: &DeviceIdentity,
        channel: &PqcConnection,
    ) -> Result<SessionProof> {
        let member = self
            .account
            .devices
            .get(&self.device_id()?)
            .ok_or(Error::Authentication)?;
        require(!member.revoked && member.installation == PublicKey::of(installation)?)?;
        SessionProof::create(
            self.account.id(),
            self.account.head(),
            &self.device,
            installation,
            channel,
        )
    }
    /// Native owner consent only. A separate, bounded domain prevents this
    /// receipt from becoming an enrollment, recovery or operation signature.
    /// Both current personal-member and installation possession are required.
    pub fn sign_personal_screen_receipt(&self, installation: &DeviceIdentity, payload: &[u8]) -> Result<Vec<u8>> {
        require(!payload.is_empty() && payload.len() <= 16384
            && self.account.personal_installation(self.device_id()?, installation))?;
        let message = [SCREEN_RECEIPT, payload].concat();
        let install = installation.sign_hybrid(&message)?;
        let member = self.device.sign_hybrid(&message)?;
        let mut proof = self.device_id()?.to_vec();
        proof.extend((install.len() as u32).to_be_bytes());
        proof.extend(install); proof.extend(member); Ok(proof)
    }

    /// The caller obtains local user verification before approving this exact action.
    /// Browser enrollment requires [`Self::approve_browser`] instead.
    pub fn approve(&self, action: Action) -> Result<Change> {
        self.account.approve(&self.device, action)
    }
    /// The native reviewer must locally verify consent and compare the
    /// installation with its authenticated pairing channel before calling.
    /// A browser-provided role or unrelated installation cannot select another action.
    pub fn approve_browser(&self, request: Request, paired_installation: Id) -> Result<Change> {
        self.account
            .approve_browser(&self.device, request, paired_installation)
    }
    /// After local verification on an administrator installation.
    pub fn review_operation(
        &self,
        request: &operation::Review,
        now_ms: u64,
    ) -> Result<operation::Decision> {
        self.account.review_operation(&self.device, request, now_ms)
    }
    pub fn vote(&self, replacement: &Request) -> Result<Vote> {
        require(self.sequence < LIMIT)?;
        self.account.vote(&self.device, replacement)
    }
    pub fn replace_with_votes(&self, replacement: Request, votes: Vec<Vote>) -> Result<Change> {
        require(self.sequence < LIMIT)?;
        self.account
            .replace_with_votes(&self.device, replacement, votes)
    }
    /// Compute the only admissible next pin for durable intent recording.
    /// This does not change the ledger or authorize use of the proposed tip.
    pub fn successor(&self, change: &Change) -> Result<Checkpoint> {
        require(self.sequence < LIMIT)?;
        Ok(Checkpoint {
            account: self.account.id(),
            head: self.account.verify_change(change)?,
            sequence: self.sequence + 1,
        })
    }

    /// Commit before publication. Never merge concurrent heads or treat a
    /// successful write to a replica as authorization by the account owner.
    pub fn commit(&mut self, change: &Change) -> Result<Checkpoint> {
        let next = self.successor(change)?;
        self.append(next, |table| {
            let bytes = encode(&self.key, next.sequence, change)?;
            require(storage(table.insert(next.sequence, bytes.as_slice()))?.is_none())
        })?;
        self.account.advance(change, next.head);
        self.sequence = next.sequence;
        Ok(next)
    }

    /// Apply only the missing suffix up to an independently trusted target.
    /// The caller authenticates the channel and serializes advancement of the
    /// external pin. An incomplete, extra or conflicting record aborts the
    /// entire transaction, including any otherwise valid prefix.
    pub fn commit_extension(
        &mut self,
        target: Checkpoint,
        changes: impl IntoIterator<Item = Result<Change>>,
    ) -> Result<Checkpoint> {
        require(
            target.account == self.account.id()
                && (self.sequence + 1..=LIMIT).contains(&target.sequence),
        )?;
        // Only the bounded public membership state is copied. Neither secret
        // keys nor a second history are needed to validate the next records.
        let mut candidate = Account {
            root: self.public_root(),
            head: self.account.head,
            devices: self.account.devices.clone(),
            recovery: self.account.recovery.clone(),
        };
        self.append(target, |table| {
            let mut changes = changes.into_iter();
            for index in self.sequence + 1..=target.sequence {
                let change = changes.next().ok_or(Error::Authentication)??;
                candidate.apply(&change)?;
                let bytes = encode(&self.key, index, &change)?;
                require(storage(table.insert(index, bytes.as_slice()))?.is_none())?;
            }
            require(changes.next().is_none() && candidate.head() == target.head)
        })?;
        self.account = candidate;
        self.sequence = target.sequence;
        Ok(target)
    }

    fn append(
        &self,
        next: Checkpoint,
        write: impl FnOnce(&mut redb::Table<'_, u64, &'static [u8]>) -> Result<()>,
    ) -> Result<()> {
        let tx = storage(self.db.begin_write())?;
        {
            let mut t = storage(tx.open_table(TABLE))?;
            {
                let current = storage(t.get(TIP))?.ok_or(Error::Authentication)?;
                require(
                    decode::<Checkpoint>(&self.key, TIP, current.value())? == self.checkpoint(),
                )?;
            }
            write(&mut t)?;
            let tip = encode(&self.key, TIP, &next)?;
            storage(t.insert(TIP, tip.as_slice()))?;
        }
        storage(tx.commit())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_enrollment_requires_dedicated_native_approval() {
        let key = || DeviceIdentity::generate().unwrap();
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let path =
            std::env::temp_dir().join(format!("bluefin-{}.redb", uuid::Uuid::from_bytes(random)));
        let (mut owner, kit) =
            Ledger::create(&path, VaultKey::generate().unwrap(), &key()).unwrap();
        let start = owner.checkpoint();
        let root = Root::recover(start.account, &kit.archive, &kit.credential).unwrap();
        let installation = key();
        let paired = PublicKey::of(&installation).unwrap().id();
        let request = Request::prepare(start.head, &key(), &installation, Role::Browser).unwrap();
        let device = request.device_id();
        let action = Action::Enroll(Box::new(request.clone()));
        assert!(owner.approve(action.clone()).is_err());
        assert!(root.approve(owner.account(), action).is_err());
        assert!(owner.approve_browser(request.clone(), [0; 32]).is_err());
        let player = Request::prepare(start.head, &key(), &installation, Role::Player).unwrap();
        assert!(owner.approve_browser(player, paired).is_err());
        assert!(owner.checkpoint() == start);
        let change = owner.approve_browser(request.clone(), paired).unwrap();
        let tip = owner.commit(&change).unwrap();
        assert!(owner.approve_browser(request, paired).is_err());
        let verified = owner
            .history(2)
            .unwrap()
            .verify_extension(start, tip)
            .unwrap();
        assert!(verified.active_role(&device) == Some(Role::Browser));
        assert!(!verified.personal_installation(device, &installation));
        assert!(!verified.personal_endpoint(installation.listener_endpoint_id().unwrap()));
        drop(owner);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn remembered_browser_joins_exact_history_and_loses_live_authority_on_revocation() {
        use crate::{device_link_journal::Profile, native::PqcEndpoint};
        let key = || DeviceIdentity::generate().unwrap();
        let path = std::env::temp_dir().join(format!(
            "connect-{}-browser.redb",
            uuid::Uuid::from_bytes({
                let mut id = [0; 16];
                getrandom::fill(&mut id).unwrap();
                id
            })
        ));
        let (mut owner, _) = Ledger::create(&path, VaultKey::generate().unwrap(), &key()).unwrap();
        let start = owner.checkpoint();
        let installation = key();
        let mut journal = Profile::new(*installation.export_seed());
        let legacy = journal.encode().unwrap();
        assert!(!legacy.contains("browser_member"));
        journal = Profile::decode(&legacy).unwrap();
        let request = journal.request_browser_membership(start.head).unwrap();
        let device = request.device_id();
        let paired = PublicKey::of(&installation).unwrap().id();
        let mut restored = Profile::decode(&journal.encode().unwrap()).unwrap();
        let retry = restored.request_browser_membership(start.head).unwrap();
        assert_eq!(retry.device_id(), device);
        assert!(owner.approve_browser(request.clone(), [0; 32]).is_err());
        let mut other = request.clone();
        other.role = Role::Personal;
        assert!(owner.approve_browser(other, paired).is_err());
        let wire = serde_json::to_vec(&request).unwrap();
        let approved = owner
            .approve_browser(serde_json::from_slice(&wire).unwrap(), paired)
            .unwrap();
        let pin = owner.commit(&approved).unwrap();
        assert!(owner.approve_browser(retry, paired).is_err());
        assert!(owner.history(1).is_err());
        let export = || owner.history(2).unwrap();
        assert!(export().verify(start).is_err());
        assert!(
            export()
                .verify(Checkpoint {
                    head: start.head,
                    ..pin
                })
                .is_err()
        );
        assert!(
            export()
                .verify(Checkpoint {
                    account: [9; 32],
                    ..pin
                })
                .is_err()
        );
        let mut forged = export();
        forged.changes[1].proof[5] ^= 1;
        assert!(forged.verify(pin).is_err());
        let stale = export();
        let verified = export().verify(pin).unwrap();
        let server = PqcEndpoint::server(
            &key(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            "bluefin/connect/1",
        )
        .await
        .unwrap();
        let client = PqcEndpoint::client(&installation).await.unwrap();
        let address = server.server_address().unwrap();
        let (c, s) = tokio::join!(client.connect_server(&address), server.accept());
        let (mut c, mut s) = (c.unwrap(), s.unwrap());
        let proof = restored.browser_session(pin.account, pin.head, &c).unwrap();
        let (sent, received) = tokio::join!(c.send(&proof), s.receive::<SessionProof>());
        sent.unwrap();
        let proof = received.unwrap();
        assert!(verified.authenticate(&s, &proof).unwrap().role() == Role::Browser);
        let revoke = owner.approve(Action::Revoke(device)).unwrap();
        let next = owner.commit(&revoke).unwrap();
        assert!(stale.verify(next).is_err());
        let current = owner.history(3).unwrap().verify(next).unwrap();
        assert!(current.authenticate(&s, &proof).is_err());
        let fresh = restored
            .browser_session(next.account, next.head, &c)
            .unwrap();
        assert!(current.authenticate(&s, &fresh).is_err());
        drop((c, s, owner));
        tokio::join!(client.close(), server.close());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn rotated_trustees_survive_restart_and_retire_old_recovery_approvals() {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let directory =
            std::env::temp_dir().join(format!("bluefin-{}", uuid::Uuid::from_bytes(random)));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("current.redb");
        let backup = directory.join("backup.redb");
        let fresh = || DeviceIdentity::generate().unwrap();
        let install = fresh();
        let key = VaultKey::generate().unwrap();
        let copy = || VaultKey::from_bytes(Zeroizing::new(*key.for_storage())).unwrap();
        let (mut ledger, kit) = Ledger::create(&path, copy(), &install).unwrap();
        let root = Root::recover(ledger.account().id(), &kit.archive, &kit.credential).unwrap();
        let admin = ledger.device_id().unwrap();
        let trustees: Vec<_> = (0..8).map(|_| fresh()).collect();
        let mut ids = vec![admin];
        for trustee in &trustees {
            let request = Request::prepare(
                ledger.account().head(),
                trustee,
                &fresh(),
                Role::Administrator,
            )
            .unwrap();
            ids.push(request.device_id());
            let add = root
                .approve(ledger.account(), Action::Enroll(Box::new(request)))
                .unwrap();
            ledger.commit(&add).unwrap();
        }
        let policy = |administrators| Action::RecoveryPolicy {
            administrators,
            threshold: 2,
        };
        assert!(root.approve(ledger.account(), policy(ids.clone())).is_err());
        let first = root
            .approve(ledger.account(), policy(ids[..8].to_vec()))
            .unwrap();
        let initial = ledger.commit(&first).unwrap();
        let replacement = fresh();
        let new_install = fresh();
        let request =
            |head| Request::prepare(head, &replacement, &new_install, Role::Administrator).unwrap();
        let old = request(initial.head);
        let vote = ledger.account().vote(&trustees[0], &old).unwrap();
        let pending = ledger.replace_with_votes(old, vec![vote.clone()]).unwrap();
        drop(ledger);
        std::fs::copy(&path, &backup).unwrap();

        let mut ledger = Ledger::open(&path, copy(), initial, &install).unwrap();
        let rotate = root
            .approve(ledger.account(), policy(vec![admin, ids[8]]))
            .unwrap();
        let current = ledger.commit(&rotate).unwrap();
        drop(ledger);
        // The backup remains valid at its original pin only.
        assert!(Ledger::open(&backup, copy(), initial, &install).is_ok());
        assert!(Ledger::open(&backup, copy(), current, &install).is_err());
        assert!(Ledger::open(&path, copy(), initial, &install).is_err());
        let mut ledger = Ledger::open(&path, copy(), current, &install).unwrap();
        assert!(ledger.commit(&pending).is_err());
        let new = request(current.head);
        assert!(ledger.account().vote(&trustees[0], &new).is_err());
        assert!(ledger.replace_with_votes(new.clone(), vec![vote]).is_err());
        let valid = ledger.account().vote(&trustees[7], &new).unwrap();
        let next = ledger.replace_with_votes(new, vec![valid]).unwrap();
        let recovered = ledger.commit(&next).unwrap();
        assert_eq!(recovered.sequence, current.sequence + 1);
        assert!(
            ids.iter()
                .all(|id| ledger.account().active_role(id).is_none())
        );
        assert!(
            ledger
                .account()
                .active_role(&PublicKey::of(&replacement).unwrap().id())
                == Some(Role::Administrator)
        );
        drop(ledger);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(backup).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn replace_every_device_from_a_pinned_backup_without_restoring_authority() {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let source =
            std::env::temp_dir().join(format!("bluefin-{}.redb", uuid::Uuid::from_bytes(random)));
        let dest = source.with_extension("replacement.redb");
        let fresh = || DeviceIdentity::generate().unwrap();
        let local = || VaultKey::generate().unwrap();
        let old_install = fresh();
        let old_key = local();
        let copy =
            |key: &VaultKey| VaultKey::from_bytes(Zeroizing::new(*key.for_storage())).unwrap();
        let (mut original, kit) = Ledger::create(&source, copy(&old_key), &old_install).unwrap();
        let admin = original.device_id().unwrap();
        let initial = original.checkpoint();
        // Two personal devices, a TV and a NAS each need their own signed enrollment.
        let mut members = Vec::new();
        for role in [Role::Personal, Role::Personal, Role::Player, Role::Server] {
            let member = fresh();
            let installation = fresh();
            let head = original.checkpoint().head;
            let request = Request::prepare(head, &member, &installation, role).unwrap();
            let id = request.device_id();
            let approval = original.approve(Action::Enroll(Box::new(request))).unwrap();
            original.commit(&approval).unwrap();
            assert!(original.commit(&approval).is_err());
            members.push((id, role, member, installation));
        }
        let at = original.checkpoint();
        assert_eq!(at.sequence, 5);
        let bytes = serde_json::to_vec(&original.history(at.sequence).unwrap()).unwrap();
        let history = || serde_json::from_slice::<History>(&bytes).unwrap();
        let mut peers = Vec::new();
        for (index, (id, role, member, installation)) in members.into_iter().enumerate() {
            let path = source.with_extension(format!("peer-{index}.redb"));
            let key = local();
            let peer = Ledger::join(
                &path,
                copy(&key),
                member,
                &installation,
                at,
                original.public_root(),
                (1..=at.sequence).map(|i| original.change(i)),
            )
            .unwrap();
            drop(peer);
            let peer = Ledger::open(&path, key, at, &installation).unwrap();
            assert_eq!(peer.device_id().unwrap(), id);
            assert!(peer.account().active_role(&id) == Some(role));
            peers.push((id, peer, path));
        }
        drop(original);

        let install = fresh();
        assert!(Ledger::restore(&dest, local(), &install, initial, history(), &kit).is_err());
        let other = Root::create().unwrap().1;
        assert!(Ledger::restore(&dest, local(), &install, at, history(), &other).is_err());
        assert!(Ledger::restore(&dest, local(), &old_install, at, history(), &kit).is_err());
        assert!(!dest.exists());
        let new_key = local();
        let replacement =
            Ledger::restore(&dest, copy(&new_key), &install, at, history(), &kit).unwrap();
        let current = replacement.checkpoint();
        assert_eq!(current.account, at.account);
        assert_eq!(current.sequence, at.sequence + 1);
        assert!(Ledger::restore(&dest, local(), &fresh(), at, history(), &kit).is_err());
        drop(replacement);
        drop(kit);
        let reopened = Ledger::open(&dest, new_key, current, &install).unwrap();
        let active = reopened
            .history(current.sequence)
            .unwrap()
            .verify_extension(at, current)
            .unwrap();
        assert!(active.active_role(&admin).is_none());
        let recovery = reopened.change(current.sequence).unwrap();
        for (id, mut peer, path) in peers {
            assert!(active.active_role(&id).is_none());
            assert!(active.active_installation(&id).is_none());
            assert!(peer.successor(&recovery).unwrap() == current);
            assert!(peer.commit(&recovery).unwrap() == current);
            assert!(peer.account().active_role(&id).is_none());
            assert!(peer.account().active_role(&admin).is_none());
            drop(peer);
            std::fs::remove_file(path).unwrap();
        }
        assert!(active.active_role(&reopened.device_id().unwrap()) == Some(Role::Administrator));
        assert!(history().verify(current).is_err());
        assert!(Ledger::open(&source, copy(&old_key), current, &old_install).is_err());
        // A stale reference and the matching backup still agree with each other.
        // This is why the host must protect its latest checkpoint separately.
        assert!(Ledger::open(&source, old_key, at, &old_install).is_ok());
        drop(reopened);
        std::fs::remove_file(source).unwrap();
        std::fs::remove_file(dest).unwrap();
    }

    #[test]
    fn named_trustees_replace_every_member_without_the_offline_kit() {
        for threshold in [1, 2] {
            let fresh = || DeviceIdentity::generate().unwrap();
            let local = || VaultKey::generate().unwrap();
            let id = |key| PublicKey::of(key).unwrap().id();
            let mut random = [0; 16];
            getrandom::fill(&mut random).unwrap();
            let path = std::env::temp_dir()
                .join(format!("bluefin-{}.redb", uuid::Uuid::from_bytes(random)));
            let first_path = path.with_extension("first.redb");
            let second_path = path.with_extension("second.redb");
            let dest = path.with_extension("replacement.redb");
            let (mut owner, kit) = Ledger::create(&path, local(), &fresh()).unwrap();
            let original = owner.checkpoint();
            let root = Root::recover(original.account, &kit.archive, &kit.credential).unwrap();
            let [first, second, third, tv, nas, outsider] = std::array::from_fn(|_| fresh());
            let first_install = fresh();
            let second_install = fresh();
            let mut retired = vec![owner.device_id().unwrap()];
            for (device, install, role) in [
                (&first, &first_install, Role::Administrator),
                (&second, &second_install, Role::Administrator),
                (&third, &fresh(), Role::Administrator),
                (&tv, &fresh(), Role::Player),
                (&nas, &fresh(), Role::Server),
            ] {
                let request =
                    Request::prepare(owner.checkpoint().head, device, install, role).unwrap();
                let change = root
                    .approve(owner.account(), Action::Enroll(Box::new(request)))
                    .unwrap();
                owner.commit(&change).unwrap();
                retired.push(id(device));
            }
            let policy = |administrators| Action::RecoveryPolicy {
                administrators,
                threshold,
            };
            for excluded in [&tv, &nas, &outsider] {
                assert!(
                    root.approve(owner.account(), policy(vec![id(&first), id(excluded)]))
                        .is_err()
                );
            }
            let named = if threshold == 1 {
                vec![id(&first)]
            } else {
                vec![id(&first), id(&second), id(&third)]
            };
            let opt_in = root.approve(owner.account(), policy(named)).unwrap();
            let trusted = owner.commit(&opt_in).unwrap();
            let join = |path: &Path, member, install: &DeviceIdentity| {
                Ledger::join(
                    path,
                    local(),
                    member,
                    install,
                    trusted,
                    owner.public_root(),
                    (1..=trusted.sequence).map(|i| owner.change(i)),
                )
                .unwrap()
            };
            let trustee = join(&first_path, first, &first_install);
            let other = join(&second_path, second, &second_install);
            drop((owner, root, kit, third));
            std::fs::remove_file(path).unwrap();

            // Generate replacement keys only after losing the owner's ledger and kit.
            let member = fresh();
            let install = fresh();
            let request =
                Request::prepare(trusted.head, &member, &install, Role::Administrator).unwrap();
            let account = trustee.account();
            let votes = if threshold == 2 {
                assert!(trustee.replace_with_votes(request.clone(), vec![]).is_err());
                vec![other.vote(&request).unwrap()]
            } else {
                assert!(other.vote(&request).is_err());
                vec![]
            };
            for excluded in [&tv, &nas, &outsider] {
                assert!(account.vote(excluded, &request).is_err());
                assert!(
                    account
                        .replace_with_votes(excluded, request.clone(), votes.clone())
                        .is_err()
                );
            }
            let change = trustee.replace_with_votes(request, votes).unwrap();
            let next = trustee.successor(&change).unwrap();
            assert!(other.successor(&change).unwrap() == next);
            let key = local();
            let wrapping = || VaultKey::from_bytes(Zeroizing::new(*key.for_storage())).unwrap();
            let restore = |local_member, installation: &DeviceIdentity, approval| {
                Ledger::restore_with_trustees(
                    &dest,
                    wrapping(),
                    local_member,
                    installation,
                    trusted,
                    trustee.history(trusted.sequence).unwrap(),
                    approval,
                )
            };
            assert!(restore(fresh(), &install, change.clone()).is_err());
            assert!(restore(member.clone(), &fresh(), change.clone()).is_err());
            if threshold == 2 {
                let mut incomplete = change.clone();
                incomplete.votes.clear();
                assert!(restore(member.clone(), &install, incomplete).is_err());
            }
            assert!(!dest.exists());
            let replacement = restore(member, &install, change).unwrap();
            assert!(replacement.checkpoint() == next);
            drop((trustee, other, replacement));
            std::fs::remove_file(first_path).unwrap();
            std::fs::remove_file(second_path).unwrap();
            assert!(Ledger::open(&dest, wrapping(), trusted, &install).is_err());
            let reopened = Ledger::open(&dest, wrapping(), next, &install).unwrap();
            let active = reopened
                .history(next.sequence)
                .unwrap()
                .verify_extension(trusted, next)
                .unwrap();
            assert_eq!(active.id(), original.account);
            assert!(
                active.active_role(&reopened.device_id().unwrap()) == Some(Role::Administrator)
            );
            for device in retired {
                assert!(active.active_role(&device).is_none());
            }
            let enroll = Request::prepare(next.head, &fresh(), &fresh(), Role::Personal).unwrap();
            assert!(reopened.approve(Action::Enroll(Box::new(enroll))).is_ok());
            drop(reopened);
            std::fs::remove_file(dest).unwrap();
        }
    }

    #[test]
    fn signed_fork_and_restored_installation_cannot_displace_a_pinned_revocation() {
        use crate::account::authority::personal_join::reconcile;

        let mut id = [0; 16];
        getrandom::fill(&mut id).unwrap();
        let path =
            std::env::temp_dir().join(format!("bluefin-{}.redb", uuid::Uuid::from_bytes(id)));
        let backup = path.with_extension("backup.redb");
        let replica = path.with_extension("replica.redb");
        let key = VaultKey::generate().unwrap();
        let copy =
            |key: &VaultKey| VaultKey::from_bytes(Zeroizing::new(*key.for_storage())).unwrap();
        let fresh = || DeviceIdentity::generate().unwrap();
        let install = fresh();
        let (mut owner, _) = Ledger::create(&path, copy(&key), &install).unwrap();
        let member = fresh();
        let peer_install = fresh();
        let request = Request::prepare(
            owner.checkpoint().head,
            &member,
            &peer_install,
            Role::Player,
        )
        .unwrap();
        let player = request.device_id();
        let enroll = owner.approve(Action::Enroll(Box::new(request))).unwrap();
        let base = owner.commit(&enroll).unwrap();
        let peer_key = VaultKey::generate().unwrap();
        let mut peer = Ledger::join(
            &replica,
            copy(&peer_key),
            member,
            &peer_install,
            base,
            owner.public_root(),
            (1..=base.sequence).map(|i| owner.change(i)),
        )
        .unwrap();

        // Snapshot a closed ledger and the installation material before withdrawal.
        drop(owner);
        std::fs::copy(&path, &backup).unwrap();
        let saved_seed = install.export_seed();
        let saved_key = copy(&key);
        let mut owner = Ledger::open(&path, key, base, &install).unwrap();
        let other = Request::prepare(base.head, &fresh(), &fresh(), Role::Personal).unwrap();
        let other_id = other.device_id();
        let sibling = owner.approve(Action::Enroll(Box::new(other))).unwrap();
        let competing = owner.successor(&sibling).unwrap();
        let revoke = owner.approve(Action::Revoke(player)).unwrap();
        let pinned = owner.commit(&revoke).unwrap();
        let delta = owner.change(pinned.sequence).unwrap();
        drop(owner);

        // Only the independent head survives outside this restored installation.
        let restored = DeviceIdentity::from_seed(*saved_seed).unwrap();
        assert!(matches!(
            Ledger::open(&backup, copy(&saved_key), pinned, &restored),
            Err(Error::Authentication)
        ));
        // Both proposals are signed against the same head. Reconciliation must
        // reject the wrong proposal before changing the restored database.
        assert!(competing.sequence == pinned.sequence && competing.head != pinned.head);
        assert!(matches!(
            reconcile(&backup, copy(&saved_key), &restored, base, pinned, &sibling),
            Err(Error::Authentication)
        ));
        assert!(Ledger::open(&backup, copy(&saved_key), base, &restored).is_ok());
        let mut fork = reconcile(&backup, saved_key, &restored, base, competing, &sibling).unwrap();
        assert!(fork.checkpoint() == competing);
        assert!(
            fork.history(competing.sequence)
                .unwrap()
                .verify_extension(pinned, competing)
                .is_err()
        );
        let later = fork.approve(Action::Revoke(other_id)).unwrap();
        let longer = fork.commit(&later).unwrap();
        let history = fork.history(longer.sequence).unwrap();
        let valid = history.verify_extension(base, longer).unwrap();
        assert!(valid.active_role(&player) == Some(Role::Player));
        assert!(history.verify_extension(pinned, longer).is_err());

        // Apply one incremental revocation, then reject replay and both fork records.
        assert!(peer.successor(&sibling).unwrap() == competing);
        assert!(peer.successor(&delta).unwrap() == pinned);
        assert!(peer.commit(&delta).unwrap() == pinned);
        for rejected in [&delta, &sibling, &later] {
            assert!(matches!(peer.commit(rejected), Err(Error::Authentication)));
            assert!(peer.checkpoint() == pinned);
        }
        drop(peer);
        let reopened = Ledger::open(&replica, peer_key, pinned, &peer_install).unwrap();
        assert!(reopened.account().active_role(&player).is_none());
        assert!(reopened.account().active_role(&other_id).is_none());
        drop((reopened, fork));
        for file in [path, backup, replica] {
            std::fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn fresh_identity_reopens_only_at_the_verified_head_with_original_installation() {
        let key = VaultKey::generate().unwrap();
        let wrapping = || VaultKey::from_bytes(Zeroizing::new(*key.for_storage())).unwrap();
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let path =
            std::env::temp_dir().join(format!("bluefin-{}.redb", uuid::Uuid::from_bytes(random)));
        let installation = DeviceIdentity::generate().unwrap();
        let (mut journal, recovery) = Ledger::create(&path, wrapping(), &installation).unwrap();
        let original = journal.checkpoint();
        let player = DeviceIdentity::generate().unwrap();
        let player_id = PublicKey::of(&player).unwrap().id();
        let player_installation = DeviceIdentity::generate().unwrap();
        let request =
            Request::prepare(original.head, &player, &player_installation, Role::Player).unwrap();
        let approval = journal.approve(Action::Enroll(Box::new(request))).unwrap();
        let second = journal.commit(&approval).unwrap();
        assert!(journal.commit(&approval).is_err());
        let second_path = path.with_extension("player.redb");
        let mut peer = Ledger::join(
            &second_path,
            VaultKey::generate().unwrap(),
            player,
            &player_installation,
            second,
            journal.public_root(),
            (1..=second.sequence).map(|i| journal.change(i)),
        )
        .unwrap();
        assert!(peer.checkpoint() == second);
        assert!(
            peer.approve(Action::Revoke(journal.device_id().unwrap()))
                .is_err()
        );
        let secret = journal.device.export_seed();
        drop(journal);
        assert!(Ledger::create(&path, wrapping(), &installation).is_err());
        assert!(Ledger::open(&path, wrapping(), original, &installation).is_err());
        assert!(Ledger::open(&path, VaultKey::generate().unwrap(), second, &installation).is_err());
        assert!(
            Ledger::open(
                &path,
                wrapping(),
                second,
                &DeviceIdentity::generate().unwrap()
            )
            .is_err()
        );
        let mut reopened = Ledger::open(&path, wrapping(), second, &installation).unwrap();
        assert!(reopened.account().active_role(&player_id) == Some(Role::Player));
        let revoke = reopened.approve(Action::Revoke(player_id)).unwrap();
        let tip = reopened.commit(&revoke).unwrap();
        let update = reopened.change(tip.sequence).unwrap();
        assert!(peer.commit(&update).unwrap() == tip);
        assert!(peer.account().active_role(&player_id).is_none());
        assert!(peer.commit(&update).is_err());
        drop(peer);
        std::fs::remove_file(second_path).unwrap();
        drop(reopened);
        let final_state = Ledger::open(&path, wrapping(), tip, &installation).unwrap();
        assert!(final_state.account().active_role(&player_id).is_none());
        assert!(Root::recover(original.account, &recovery.archive, &recovery.credential).is_ok());
        drop(final_state);
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            !bytes
                .windows(32)
                .any(|w| w == secret.as_ref() || w == key.for_storage() || w == original.account)
        );
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
#[path = "ledger_sync_tests.rs"]
mod sync_tests;
