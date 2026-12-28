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
    /// The caller obtains local user verification before approving this exact action.
    pub fn approve(&self, action: Action) -> Result<Change> {
        self.account.approve(&self.device, action)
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
    /// Commit before publication. Never merge concurrent heads or treat a
    /// successful write to a replica as authorization by the account owner.
    pub fn commit(&mut self, change: &Change) -> Result<Checkpoint> {
        require(self.sequence < LIMIT)?;
        let head = self.account.verify_change(change)?;
        let next = Checkpoint {
            account: self.account.id(),
            head,
            sequence: self.sequence + 1,
        };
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
        self.account.advance(change, head);
        self.sequence = next.sequence;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
