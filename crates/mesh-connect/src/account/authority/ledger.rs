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
        let next = Checkpoint {
            account: trusted.account,
            head: account.verify_change(&replacement)?,
            sequence: trusted.sequence + 1,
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
        drop(storage(opts.open(path))?);
        let db = storage(Database::create(path))?;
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
        require(storage(path.symlink_metadata())?.is_file())?;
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
    pub fn approve(&self, action: Action) -> Result<Change> {
        self.account.approve(&self.device, action)
    }
    /// The native reviewer must locally verify consent and compare the
    /// installation with its authenticated pairing channel before calling.
    /// A browser-provided role or unrelated installation cannot select another action.
    pub fn approve_browser(&self, request: Request, paired_installation: Id) -> Result<Change> {
        require(
            request.role() == Role::Browser && request.installation_id() == paired_installation,
        )?;
        self.approve(Action::Enroll(Box::new(request)))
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
        self.account.vote(&self.device, replacement)
    }
    pub fn replace_with_votes(&self, replacement: Request, votes: Vec<Vote>) -> Result<Change> {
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
        let tx = storage(self.db.begin_write())?;
        {
            let mut t = storage(tx.open_table(TABLE))?;
            {
                let current = storage(t.get(TIP))?.ok_or(Error::Authentication)?;
                require(
                    decode::<Checkpoint>(&self.key, TIP, current.value())? == self.checkpoint(),
                )?;
            }
            let bytes = encode(&self.key, next.sequence, change)?;
            require(storage(t.insert(next.sequence, bytes.as_slice()))?.is_none())?;
            let tip = encode(&self.key, TIP, &next)?;
            storage(t.insert(TIP, tip.as_slice()))?;
        }
        storage(tx.commit())?;
        self.account.advance(change, next.head);
        self.sequence = next.sequence;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let player = fresh();
        let request = Request::prepare(initial.head, &player, &fresh(), Role::Player).unwrap();
        let approve = original.approve(Action::Enroll(Box::new(request))).unwrap();
        let at = original.commit(&approve).unwrap();
        let bytes = serde_json::to_vec(&original.history(2).unwrap()).unwrap();
        let history = || serde_json::from_slice::<History>(&bytes).unwrap();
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
        assert_eq!(current.sequence, 3);
        assert!(Ledger::restore(&dest, local(), &fresh(), at, history(), &kit).is_err());
        drop(replacement);
        drop(kit);
        let reopened = Ledger::open(&dest, new_key, current, &install).unwrap();
        let active = reopened.history(3).unwrap().verify(current).unwrap();
        assert!(active.active_role(&admin).is_none());
        assert!(
            active
                .active_role(&PublicKey::of(&player).unwrap().id())
                .is_none()
        );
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
