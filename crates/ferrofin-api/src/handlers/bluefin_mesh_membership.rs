//! Independently provisioned NAS policy. The operator keeps the current
//! digest outside database backups. Mesh peers never supply pins or grants.
//! Live updates can withdraw individual grants. They cannot add authority,
//! extend a lease, or move to a different signed branch.
use super::*;
use bluefin_mesh_connect::{
    account::authority::{
        Account, Role, SessionProof,
        ledger::{Checkpoint, History},
    },
    membership::BrowserFrame,
    native::PqcConnection,
};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex as Lock,
    time::{Duration, Instant},
};

const MAX_RECORD_BYTES: u64 = 32 * 1024 * 1024;
const MAX_VALIDITY_MS: i64 = 24 * 60 * 60 * 1000;
const HEARTBEAT: Duration = Duration::from_millis(200);
const MAX_SILENCE: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    server: String,
    authority: [u8; 32],
    generation: u64,
    valid_from_ms: i64,
    valid_until_ms: i64,
    accounts: Vec<Registration>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    checkpoint: Checkpoint,
    history: History,
    bindings: Vec<Binding>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Binding {
    session: String,
    device: [u8; 32],
    library: Uuid,
    viewer: Uuid,
    folder: Uuid,
}

pub(super) struct Receiver {
    live: Arc<Lock<Option<(Instant, Arc<Snapshot>)>>>,
}

// Bounded by the current pinned policy. Only an exact match for a previously
// verified public history can skip the replay. No grants are cached here.
struct VerifiedAccount {
    tip: Checkpoint,
    history_digest: [u8; 32],
    account: Arc<Account>,
}

struct Snapshot {
    server: String,
    authority: [u8; 32],
    generation: u64,
    tips: HashMap<[u8; 32], VerifiedAccount>,
    members: HashMap<Vec<u8>, (Arc<Account>, Vec<Binding>)>,
    start: i64,
    end: i64,
    deadline: Instant,
}

fn read_private(path: &Path, limit: u64) -> Result<Vec<u8>, ApiError> {
    let meta = std::fs::symlink_metadata(path).map_err(storage)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(failed());
        }
    }
    if !meta.is_file() || meta.len() > limit {
        return Err(failed());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(storage)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(storage)?;
    if bytes.len() as u64 != meta.len() {
        return Err(failed());
    }
    Ok(bytes)
}

// The existing installation lease serializes writers. A replacement becomes
// authoritative only after the digest is durable outside the policy backup.
// A crash between the two stores requires an operator to reconcile the pins.
fn remember(witness: &Path, prior: Option<&[u8]>, next: &[u8]) -> Result<(), ApiError> {
    use std::io::Write as _;
    let parent = witness.parent().ok_or_else(failed)?;
    let open = |path: &Path| {
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path).map_err(storage)
    };
    if next.len() != 32 {
        return Err(failed());
    }
    if let Some(previous) = prior {
        let temporary = parent.join(format!(".membership-{}.pending", Uuid::new_v4()));
        let mut file = open(&temporary)?;
        let result = (|| {
            file.write_all(next).map_err(storage)?;
            file.sync_all().map_err(storage)?;
            drop(file);
            if read_private(witness, 32)? != previous {
                return Err(failed());
            }
            std::fs::rename(&temporary, witness).map_err(storage)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result?;
    } else {
        let mut file = open(witness)?;
        file.write_all(next).map_err(storage)?;
        file.sync_all().map_err(storage)?;
    }
    #[cfg(unix)]
    std::fs::File::open(parent)
        .and_then(|d| d.sync_all())
        .map_err(storage)?;
    Ok(())
}

impl Receiver {
    pub(super) async fn from_directory(
        custody: ReceiverCustody,
        server: String,
        authority: [u8; 32],
        generation: u64,
    ) -> Result<Self, ApiError> {
        let ReceiverCustody {
            directory: dir,
            witness,
            first_activation,
        } = custody;
        if !dir.is_absolute() || !witness.is_absolute() {
            return Err(failed());
        }
        let pin = dir.join("current.sha256");
        let expected = read_private(&pin, 32)?;
        if !first_activation && read_private(&witness, 32)? != expected {
            return Err(failed());
        }
        let policy = tokio::task::spawn_blocking(move || {
            let raw = read_private(&dir.join("members.json"), MAX_RECORD_BYTES)?;
            if digest(&raw).as_slice() != expected {
                return Err(failed());
            }
            let policy: Policy = serde_json::from_slice(&raw).map_err(|_| failed())?;
            Ok((
                Self::verify(policy, &server, authority, generation, now())?,
                expected,
            ))
        })
        .await
        .map_err(storage)??;
        let (verified, expected) = policy;
        // Verification can take time. Never publish a superseded checkpoint.
        if read_private(&pin, 32)? != expected {
            return Err(failed());
        }
        if first_activation {
            remember(&witness, None, &expected)?;
        }
        if read_private(&witness, 32)? != expected || read_private(&pin, 32)? != expected {
            return Err(failed());
        }
        verified.current()?;
        verified.watch(pin, witness, expected)?;
        Ok(verified)
    }

    fn verify(
        policy: Policy,
        server: &str,
        authority: [u8; 32],
        generation: u64,
        at: i64,
    ) -> Result<Self, ApiError> {
        let snapshot = Snapshot::verify(policy, server, authority, generation, at, None)?;
        Ok(Self {
            live: Arc::new(Lock::new(Some((Instant::now(), Arc::new(snapshot))))),
        })
    }

    fn watch(&self, pin: PathBuf, witness: PathBuf, mut expected: Vec<u8>) -> Result<(), ApiError> {
        let weak = Arc::downgrade(&self.live);
        // One monitor per receiver. Give the custody check its own worker so
        // long-running requests and blocking-pool jobs cannot queue it behind
        // unrelated application work. It holds no strong reference on sleep.
        std::thread::Builder::new()
            .name("connect-custody".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(HEARTBEAT);
                    let Some(live) = weak.upgrade() else { break };
                    let Ok(old) = Self::snapshot(&live) else {
                        break;
                    };
                    let started = Instant::now();
                    // Keep asymmetric work off the async runtime and the media
                    // path. Never renew a heartbeat until verification completes.
                    let update = (|| {
                        if read_private(&witness, 32)? != expected {
                            return Err(failed());
                        }
                        let digest = read_private(&pin, 32)?;
                        let snapshot = if digest == expected {
                            old
                        } else {
                            let next = old.successor(&pin, &digest)?;
                            if read_private(&pin, 32)? != digest {
                                return Err(failed());
                            }
                            remember(&witness, Some(&expected), &digest)?;
                            if read_private(&pin, 32)? != digest {
                                return Err(failed());
                            }
                            Arc::new(next)
                        };
                        Ok((digest, snapshot))
                    })();
                    let Ok(mut guard) = live.lock() else { break };
                    let Ok((digest, snapshot)) = update else {
                        *guard = None;
                        break;
                    };
                    if !guard
                        .as_ref()
                        .is_some_and(|(last, _)| last.elapsed() < MAX_SILENCE)
                        || !snapshot.valid()
                    {
                        *guard = None;
                        break;
                    }
                    expected = digest;
                    *guard = Some((started, snapshot));
                }
            })
            .map_err(storage)?;
        Ok(())
    }

    fn snapshot(live: &Lock<Option<(Instant, Arc<Snapshot>)>>) -> Result<Arc<Snapshot>, ApiError> {
        let mut guard = live.lock().map_err(|_| failed())?;
        if let Some((last, snapshot)) = guard.as_ref()
            && last.elapsed() < MAX_SILENCE
            && snapshot.valid()
        {
            return Ok(Arc::clone(snapshot));
        }
        *guard = None;
        Err(failed())
    }

    fn current(&self) -> Result<Arc<Snapshot>, ApiError> {
        Self::snapshot(&self.live)
    }
    async fn authenticate(&self, channel: &mut PqcConnection) -> Result<(), ApiError> {
        let initial = self.current()?;
        let peer = channel.peer_device().ok_or_else(failed)?;
        let (account, grants) = initial.members.get(peer.public_key()).ok_or_else(failed)?;
        let browser =
            account.active_role(&grants.first().ok_or_else(failed)?.device) == Some(Role::Browser);
        let binding = channel.binding();
        if browser {
            channel
                .send(&BrowserFrame::MembershipV1 {
                    account: account.id(),
                    head: account.head(),
                    binding,
                })
                .await
                .map_err(|_| failed())?;
        }
        let proof: SessionProof = channel.receive().await.map_err(|_| failed())?;
        let session = account
            .authenticate(channel, &proof)
            .map_err(|_| failed())?;
        if !Arc::ptr_eq(&initial, &self.current()?) {
            return Err(failed());
        }
        if browser {
            if session.role() != Role::Browser {
                return Err(failed());
            }
            channel
                .send(&BrowserFrame::VerifiedV1 { binding })
                .await
                .map_err(|_| failed())?;
        }
        if !Arc::ptr_eq(&initial, &self.current()?) {
            return Err(failed());
        }
        Ok(())
    }
    fn authorize(
        &self,
        peer: &[u8],
        session: &str,
        library: Uuid,
        viewer: Option<viewer::Viewer>,
    ) -> Result<(), ApiError> {
        let current = self.current()?;
        let v = viewer.ok_or_else(failed)?;
        use bluefin_mesh_connect::resource_grant::LibraryBinding;
        let observed = LibraryBinding {
            library: library.as_u128(),
            viewer: v.user.as_u128(),
            folder: v.folder.as_u128(),
        };
        if v.friend_access
            || v.library != library
            || !current.members.get(peer).is_some_and(|(_, bindings)| {
                bindings.iter().any(|b| {
                    let pinned = LibraryBinding {
                        library: b.library.as_u128(),
                        viewer: b.viewer.as_u128(),
                        folder: b.folder.as_u128(),
                    };
                    b.session == session && pinned.accepts(observed, v.requests, v.storage)
                })
            })
        {
            return Err(failed());
        }
        Ok(())
    }
}

impl Snapshot {
    fn valid(&self) -> bool {
        (self.start..self.end).contains(&now()) && Instant::now() < self.deadline
    }

    fn successor(&self, pin: &Path, expected: &[u8]) -> Result<Self, ApiError> {
        let raw = read_private(&pin.with_file_name("members.json"), MAX_RECORD_BYTES)?;
        if digest(&raw).as_slice() != expected {
            return Err(failed());
        }
        Self::verify(
            serde_json::from_slice(&raw).map_err(|_| failed())?,
            &self.server,
            self.authority,
            self.generation,
            now(),
            Some(self),
        )
    }

    fn verify(
        policy: Policy,
        server: &str,
        authority: [u8; 32],
        generation: u64,
        at: i64,
        previous: Option<&Self>,
    ) -> Result<Self, ApiError> {
        let start = policy.valid_from_ms;
        let end = policy.valid_until_ms;
        if policy.server != server
            || policy.authority != authority
            || policy.generation != generation
            || start <= 0
            || at < start
            || at >= end
            || end - start > MAX_VALIDITY_MS
            || policy.accounts.is_empty()
        {
            return Err(failed());
        }
        let deadline = Instant::now() + Duration::from_millis((end - at) as u64);
        let mut members = HashMap::new();
        let mut tips = HashMap::new();
        let mut sessions = std::collections::HashSet::new();
        for r in policy.accounts {
            if tips.contains_key(&r.checkpoint.account) || r.bindings.is_empty() {
                return Err(failed());
            }
            let cached = match previous {
                Some(snapshot) => Some(
                    snapshot
                        .tips
                        .get(&r.checkpoint.account)
                        .ok_or_else(failed)?,
                ),
                None => None,
            };
            let prior = cached.map_or(r.checkpoint, |old| old.tip);
            if let Some(old) = previous
                && !bluefin_mesh_connect::resource_grant::narrows_lease(
                    (old.start, old.end),
                    (start, end),
                    prior.sequence,
                    r.checkpoint.sequence,
                )
            {
                return Err(failed());
            }
            let history_digest = digest(&serde_json::to_vec(&r.history).map_err(|_| failed())?);
            let account = match cached {
                Some(old) if old.tip == r.checkpoint => {
                    if old.history_digest != history_digest {
                        return Err(failed());
                    }
                    Arc::clone(&old.account)
                }
                _ => Arc::new(
                    r.history
                        .verify_extension(prior, r.checkpoint)
                        .map_err(|_| failed())?,
                ),
            };
            tips.insert(
                r.checkpoint.account,
                VerifiedAccount {
                    tip: r.checkpoint,
                    history_digest,
                    account: Arc::clone(&account),
                },
            );
            for b in r.bindings {
                if !id_valid(&b.session)
                    || !sessions.insert(b.session.clone())
                    || b.library.is_nil()
                    || b.viewer.is_nil()
                    || b.folder.is_nil()
                    || b.library == b.viewer
                    || !matches!(
                        account.active_role(&b.device),
                        Some(Role::Personal | Role::Player | Role::Browser | Role::Administrator)
                    )
                {
                    return Err(failed());
                }
                let public = account.active_installation(&b.device).ok_or_else(failed)?;
                if let Some(old) = previous {
                    let (owner, grants) = old.members.get(public).ok_or_else(failed)?;
                    if owner.id() != account.id() || !grants.contains(&b) {
                        return Err(failed());
                    }
                }
                let (issuer, bindings) = members
                    .entry(public.to_vec())
                    .or_insert_with(|| (Arc::clone(&account), Vec::new()));
                if !Arc::ptr_eq(issuer, &account) || bindings.len() >= 256 {
                    return Err(failed());
                }
                bindings.push(b);
            }
        }
        Ok(Self {
            server: policy.server,
            authority,
            generation,
            tips,
            members,
            start,
            end,
            deadline: previous.map_or(deadline, |old| deadline.min(old.deadline)),
        })
    }
}

// A response can finish while the database is checking a withdrawal.
// Keep the original cursor pending if select! cancels that check. Only
// acknowledge the observed version, including when another change races us.
async fn check_revocation(
    changes: &mut tokio::sync::watch::Receiver<()>,
    active: impl std::future::Future<Output = bool>,
) -> bool {
    let mut observed = changes.clone();
    if observed.changed().await.is_err() || !active.await {
        return false;
    }
    *changes = observed;
    true
}

impl Service {
    /// A provisioned listener cannot also act as an enrollment authority.
    pub fn receiver_only(&self) -> bool {
        self.receiver.is_some()
    }

    /// Used by the isolated readiness probe. Missing custody is never ready.
    pub fn receiver_ready(&self) -> bool {
        self.receiver.as_ref().is_some_and(|r| r.current().is_ok())
    }

    /// Subscribe before authorizing the first request. A withdrawal that
    /// commits while the response drains must also wake the next idle read.
    pub(crate) fn observe_revocations(&self) -> tokio::sync::watch::Receiver<()> {
        self.revocations.subscribe()
    }

    /// Receivers retire on a signed snapshot change. An ordinary issuer
    /// rechecks its own durable grant only on a committed revocation. One
    /// lookup covers any number of coalesced changes, including descendants.
    pub(crate) async fn wait_for_retirement(
        &self,
        peer: &[u8],
        grant: Option<(&str, &mut tokio::sync::watch::Receiver<()>)>,
    ) {
        let Some(receiver) = &self.receiver else {
            let Some((session, changes)) = grant else {
                return std::future::pending().await;
            };
            while check_revocation(changes, async {
                let instant = now();
                let active = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM BluefinVerifiedSessions
                     WHERE Id=? AND DevicePublicKey=? AND LiveEpoch=? AND AuthorityId=?
                     AND ValidFrom<=? AND ValidUntil>?)",
                )
                .bind(session)
                .bind(peer)
                .bind(self.epoch.as_slice())
                .bind(self.authority.as_slice())
                .bind(instant)
                .bind(instant)
                .fetch_one(self.db.pool())
                .await;
                matches!(active, Ok(true))
            })
            .await
            {}
            return;
        };
        let session = grant.map(|(session, _)| session);
        while let Ok(snapshot) = receiver.current() {
            let Some((_, grants)) = snapshot.members.get(peer) else {
                break;
            };
            if session.is_some_and(|id| !grants.iter().any(|grant| grant.session == id)) {
                break;
            }
            drop(snapshot);
            tokio::time::sleep(HEARTBEAT).await;
        }
    }

    /// The first encrypted record in provisioned mode is mandatory. A failed
    /// proof terminates the connection. No negotiation or legacy retry.
    pub(crate) async fn authenticate_channel(
        &self,
        channel: &mut PqcConnection,
    ) -> Result<(), ApiError> {
        let Some(receiver) = &self.receiver else {
            return Ok(());
        };
        tokio::time::timeout(Duration::from_secs(15), receiver.authenticate(channel))
            .await
            .map_err(|_| failed())?
    }

    pub(crate) fn check_channel(&self, kind: Option<&str>) -> Result<(), ApiError> {
        if let Some(receiver) = &self.receiver {
            receiver.current()?;
            // A library admission is not a profile, file, or enrollment capability.
            if !matches!(
                kind,
                Some("control" | "media" | "lan_path_v1" | "revoke_session")
            ) {
                return Err(failed());
            }
        }
        Ok(())
    }
    pub(super) fn check_membership(
        &self,
        peer: &[u8],
        session: &str,
        library: Uuid,
        viewer: Option<viewer::Viewer>,
    ) -> Result<(), ApiError> {
        if let Some(receiver) = &self.receiver {
            receiver.authorize(peer, session, library, viewer)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bluefin_mesh_connect::{
        account::{
            authority::{Action, PublicKey, ledger::Ledger},
            vault::VaultKey,
        },
        device_link_journal::Profile,
        native::DeviceIdentity,
    };

    #[tokio::test]
    async fn a_cancelled_or_superseded_recheck_never_acknowledges_a_withdrawal() {
        let (tx, mut changes) = tokio::sync::watch::channel(());
        tx.send_replace(());
        tokio::select! {
            biased;
            _ = check_revocation(&mut changes, std::future::pending()) => panic!("unexpected completion"),
            () = std::future::ready(()) => {}
        }
        assert!(changes.has_changed().unwrap());
        let valid = check_revocation(&mut changes, async {
            tx.send_replace(());
            true
        })
        .await;
        assert!(valid);
        assert!(changes.has_changed().unwrap());
        assert!(check_revocation(&mut changes, std::future::ready(true)).await);
        assert!(!changes.has_changed().unwrap());
        tx.send_replace(());
        assert!(!check_revocation(&mut changes, std::future::ready(false)).await);
        let mut changes = tx.subscribe();
        drop(tx);
        assert!(!check_revocation(&mut changes, std::future::ready(true)).await);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn mesh_signed_browser_admission_pins_session_scope_and_retires_on_change() {
        let dir = tempfile::tempdir().unwrap();
        let key = || DeviceIdentity::generate().unwrap();
        let (mut ledger, _) = Ledger::create(
            &dir.path().join("owner"),
            VaultKey::generate().unwrap(),
            &key(),
        )
        .unwrap();
        let install = key();
        let mut browser = Profile::new(*key().export_seed());
        let target = "ab".repeat(32);
        let request = browser
            .request_library_membership(
                target.clone(),
                ledger.checkpoint().account,
                ledger.checkpoint().head,
                &install,
            )
            .unwrap();
        let device = request.device_id();
        let approved = ledger
            .approve_browser(request, PublicKey::of(&install).unwrap().id())
            .unwrap();
        ledger.commit(&approved).unwrap();
        let browser: Profile =
            serde_json::from_slice(&serde_json::to_vec(&browser).unwrap()).unwrap();
        browser.validate().unwrap();
        let peer = install.public_key();
        let session = hex(&[39; 32]);
        let viewer = viewer::Viewer {
            library: Uuid::new_v4(),
            user: Uuid::new_v4(),
            folder: Uuid::new_v4(),
            requests: false,
            friend_access: false,
            storage: false,
        };
        let at = now();
        let policy = |ledger: &Ledger| Policy {
            server: "test".into(),
            authority: [25; 32],
            generation: 9,
            valid_from_ms: at,
            valid_until_ms: at + 120000,
            accounts: vec![Registration {
                checkpoint: ledger.checkpoint(),
                history: ledger.history(3).unwrap(),
                bindings: vec![Binding {
                    session: session.clone(),
                    device,
                    library: viewer.library,
                    viewer: viewer.user,
                    folder: viewer.folder,
                }],
            }],
        };
        let verify = |p| Receiver::verify(p, "test", [25; 32], 9, at);
        assert!(Receiver::verify(policy(&ledger), "test", [25; 32], 10, at).is_err());
        assert!(Receiver::verify(policy(&ledger), "test", [25; 32], 9, at + 120000).is_err());
        let mut stale = policy(&ledger);
        let server = PqcEndpoint::server(&key(), "127.0.0.1:0".parse().unwrap(), vec![], SERVICE)
            .await
            .unwrap();
        let client = PqcEndpoint::client(&install).await.unwrap();
        let address = server.server_address().unwrap();
        let (c, s) = tokio::join!(client.connect_server(&address), server.accept());
        let (mut c, mut s) = (c.unwrap(), s.unwrap());
        let receiver = verify(policy(&ledger)).unwrap();
        let pin = dir.path().join("current.sha256");
        let create = std::fs::File::create(&pin).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            create
                .set_permissions(std::fs::Permissions::from_mode(0o600))
                .unwrap();
        }
        drop(create);
        std::fs::write(&pin, [37; 32]).unwrap();
        let witness = dir.path().join("installation-head");
        remember(&witness, None, &[37; 32]).unwrap();
        receiver.watch(pin.clone(), witness, vec![37; 32]).unwrap();
        tokio::try_join!(
            async {
                browser
                    .admit_browser_library(&target, &install, &mut c)
                    .await
                    .map_err(|_| "browser proof")
            },
            async {
                receiver
                    .authenticate(&mut s)
                    .await
                    .map_err(|_| "receiver proof")
            }
        )
        .unwrap();
        let permit = |id: &str, v| receiver.authorize(&peer, id, viewer.library, v);
        permit(&session, Some(viewer)).unwrap();
        assert!(permit(&session, None).is_err());
        assert!(permit(&hex(&[40; 32]), Some(viewer)).is_err());
        assert!(
            permit(
                &session,
                Some(viewer::Viewer {
                    friend_access: true,
                    ..viewer
                })
            )
            .is_err()
        );
        assert!(
            permit(
                &session,
                Some(viewer::Viewer {
                    storage: true,
                    ..viewer
                })
            )
            .is_err()
        );
        assert!(
            permit(
                &session,
                Some(viewer::Viewer {
                    requests: true,
                    ..viewer
                })
            )
            .is_err()
        );
        assert!(
            permit(
                &session,
                Some(viewer::Viewer {
                    folder: Uuid::new_v4(),
                    ..viewer
                })
            )
            .is_err()
        );
        assert!(
            permit(
                &session,
                Some(viewer::Viewer {
                    user: Uuid::new_v4(),
                    ..viewer
                })
            )
            .is_err()
        );
        assert!(
            receiver
                .authorize(&key().public_key(), &session, viewer.library, Some(viewer))
                .is_err()
        );
        std::fs::write(&pin, [38; 32]).unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            while permit(&session, Some(viewer)).is_ok() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        std::fs::write(&pin, [37; 32]).unwrap();
        assert!(permit(&session, Some(viewer)).is_err());
        let revoke = ledger.approve(Action::Revoke(device)).unwrap();
        stale.accounts[0].checkpoint = ledger.commit(&revoke).unwrap();
        assert!(verify(stale).is_err());
        assert!(verify(policy(&ledger)).is_err());
        drop((c, s));
        tokio::join!(client.close(), server.close());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn mesh_signed_withdrawal_preserves_unrelated_grants_and_rejects_rollback() {
        let root = tempfile::tempdir().unwrap();
        let key = || DeviceIdentity::generate().unwrap();
        let at = now();
        let mut accounts = Vec::new();
        let mut checks = Vec::new();
        let mut owners = Vec::new();
        for (guest, count) in [2, 1, 3].into_iter().enumerate() {
            let installation = key();
            let (mut ledger, _) = Ledger::create(
                &root.path().join(format!("owner-{guest}")),
                VaultKey::generate().unwrap(),
                &key(),
            )
            .unwrap();
            let mut profile = Profile::new(*key().export_seed());
            let request = profile
                .request_library_membership(
                    "ab".repeat(32),
                    ledger.checkpoint().account,
                    ledger.checkpoint().head,
                    &installation,
                )
                .unwrap();
            let device = request.device_id();
            let approval = ledger
                .approve_browser(request, PublicKey::of(&installation).unwrap().id())
                .unwrap();
            let tip = ledger.commit(&approval).unwrap();
            let mut bindings = vec![];
            for _ in 0..count {
                let viewer = viewer::Viewer {
                    library: Uuid::new_v4(),
                    user: Uuid::new_v4(),
                    folder: Uuid::new_v4(),
                    requests: false,
                    friend_access: false,
                    storage: false,
                };
                let id = hex(&[checks.len() as u8 + 1; 32]);
                bindings.push(
                    json!({"session":id,"device":device,"library":viewer.library,
                    "viewer":viewer.user,"folder":viewer.folder}),
                );
                checks.push((installation.public_key(), id, viewer));
            }
            accounts.push(json!({"checkpoint":tip, "history":ledger.history(3).unwrap(), "bindings":bindings}));
            owners.push((ledger, device));
        }
        let original = json!({"server":"nas", "authority":vec![71;32], "generation":7,
            "valid_from_ms":at,"valid_until_ms":at+600000,"accounts":accounts});
        let publish = |value: &Value| {
            use std::io::Write as _;
            let raw = serde_json::to_vec(value).unwrap();
            for (name, bytes) in [
                ("members.json", raw.as_slice()),
                ("current.sha256", digest(&raw).as_slice()),
            ] {
                let path = root.path().join("pending");
                let mut options = std::fs::OpenOptions::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let mut file = options.create_new(true).write(true).open(&path).unwrap();
                file.write_all(bytes).unwrap();
                file.sync_all().unwrap();
                std::fs::rename(path, root.path().join(name)).unwrap();
            }
        };
        publish(&original);
        let witness = tempfile::tempdir().unwrap();
        let custody = |first_activation| ReceiverCustody {
            directory: root.path().to_path_buf(),
            witness: witness.path().join("last-approved"),
            first_activation,
        };
        let receiver = Receiver::from_directory(custody(true), "nas".into(), [71; 32], 7)
            .await
            .unwrap();
        let allowed = |peer: usize, grant: usize| {
            let (_, session, viewer) = &checks[grant];
            receiver
                .authorize(&checks[peer].0, session, viewer.library, Some(*viewer))
                .is_ok()
        };
        for i in 0..6 {
            for j in 0..6 {
                assert_eq!(allowed(i, j), checks[i].0 == checks[j].0);
            }
        }
        let next = |value: Value| {
            Snapshot::verify(
                serde_json::from_value(value).unwrap(),
                "nas",
                [71; 32],
                7,
                now(),
                Some(&*receiver.current().unwrap()),
            )
        };
        let mut altered = original.clone();
        let byte = &mut altered["accounts"][0]["history"]["changes"][0]["proof"][0];
        *byte = json!(byte.as_u64().unwrap() ^ 1);
        assert!(next(altered).is_err());
        let initial = receiver.current().unwrap();
        let mut expanded = original.clone();
        expanded["valid_until_ms"] = json!(at + 600001);
        assert!(next(expanded).is_err());
        let mut swapped = original.clone();
        swapped["accounts"][0]["bindings"][0]["folder"] = json!(Uuid::new_v4());
        assert!(next(swapped).is_err());
        let mut narrowed = original.clone();
        narrowed["accounts"][0]["bindings"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        publish(&narrowed);
        tokio::time::timeout(Duration::from_secs(3), async {
            while allowed(0, 0) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        for i in 1..6 {
            assert!(allowed(i, i));
        }
        let live = receiver.current().unwrap();
        for (id, old) in &initial.tips {
            assert!(Arc::ptr_eq(&old.account, &live.tips[id].account));
        }
        assert!(next(original.clone()).is_err());

        // A real signed extension can keep the remaining binding. It cannot
        // swap it for the withdrawn one, even though the grant count is equal.
        let ledger = &mut owners[0].0;
        let request = bluefin_mesh_connect::membership::Request::prepare(
            ledger.checkpoint().head,
            &key(),
            &key(),
            Role::Player,
        )
        .unwrap();
        let change = ledger.approve(Action::Enroll(Box::new(request))).unwrap();
        let mut successor = narrowed.clone();
        successor["accounts"][0]["checkpoint"] = json!(ledger.commit(&change).unwrap());
        successor["accounts"][0]["history"] = json!(ledger.history(3).unwrap());
        assert!(next(successor.clone()).is_ok());
        successor["accounts"][0]["bindings"][0] = original["accounts"][0]["bindings"][0].clone();
        assert!(next(successor).is_err());

        // A signed successor changes the account tip. A concurrent branch,
        // a stale tip and a revived binding must each be refused.
        let (ledger, device) = &mut owners[1];
        let old = ledger.checkpoint();
        let action = ledger.approve(Action::Revoke(*device)).unwrap();
        let tip = ledger.commit(&action).unwrap();
        let history = ledger.history(4).unwrap();
        assert!(history.verify_extension(old, tip).is_ok());
        let mut fork = old;
        fork.head[0] ^= 1;
        assert!(history.verify_extension(fork, tip).is_err());
        assert!(history.verify_extension(tip, old).is_err());
        let mut invalid = narrowed.clone();
        invalid["accounts"][1]["checkpoint"] = json!(tip);
        invalid["accounts"][1]["history"] = json!(history);
        assert!(next(invalid).is_err());
        narrowed["accounts"].as_array_mut().unwrap().remove(1);
        publish(&narrowed);
        tokio::time::timeout(Duration::from_secs(3), async {
            while allowed(2, 2) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        for i in [1, 3, 4, 5] {
            assert!(allowed(i, i));
        }
        publish(&original);
        tokio::time::timeout(Duration::from_secs(3), async {
            while receiver.current().is_ok() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        // A restored pair of valid old files cannot revive a withdrawn
        // grant after restart as long as installation custody survives.
        assert!(
            Receiver::from_directory(custody(false), "nas".into(), [71; 32], 7)
                .await
                .is_err()
        );
        assert!(
            Receiver::from_directory(custody(true), "nas".into(), [71; 32], 7)
                .await
                .is_err()
        );
        publish(&narrowed);
        assert!(receiver.current().is_err());
        let resumed = Receiver::from_directory(custody(false), "nas".into(), [71; 32], 7)
            .await
            .unwrap();
        let resumed = resumed.current().unwrap();
        assert_eq!(resumed.members.len(), 2);
        assert!(!resumed.members.contains_key(&checks[2].0));
    }
}
