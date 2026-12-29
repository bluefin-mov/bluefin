//! Independently provisioned NAS policy. The operator keeps the current
//! digest outside database backups. Mesh peers never supply pins or grants.
//! A change to the digest retires this whole snapshot until reactivation.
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    session: String,
    device: [u8; 32],
    library: Uuid,
    viewer: Uuid,
    folder: Uuid,
}

pub(super) struct Receiver {
    members: HashMap<Vec<u8>, (Arc<Account>, Vec<Binding>)>,
    start: i64,
    end: i64,
    deadline: Instant,
    last_confirmed: Arc<Lock<Option<Instant>>>,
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

impl Receiver {
    pub(super) async fn configured(
        server: String,
        authority: [u8; 32],
        generation: u64,
    ) -> Result<Option<Self>, ApiError> {
        let Some(dir) = std::env::var_os("BLUEFIN_CONNECT_RECEIVER_DIR") else {
            return Ok(None);
        };
        Self::from_directory(PathBuf::from(dir), server, authority, generation).await
    }

    pub(super) async fn from_directory(
        dir: PathBuf,
        server: String,
        authority: [u8; 32],
        generation: u64,
    ) -> Result<Option<Self>, ApiError> {
        if !dir.is_absolute() {
            return Err(failed());
        }
        let pin = dir.join("current.sha256");
        let expected = read_private(&pin, 32)?;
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
        verified.current()?;
        verified.watch(pin, expected);
        Ok(Some(verified))
    }

    fn verify(
        policy: Policy,
        server: &str,
        authority: [u8; 32],
        generation: u64,
        at: i64,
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
        let mut seen = std::collections::HashSet::new();
        for r in policy.accounts {
            if !seen.insert(r.checkpoint.account) || r.bindings.is_empty() {
                return Err(failed());
            }
            let account = Arc::new(r.history.verify(r.checkpoint).map_err(|_| failed())?);
            for b in r.bindings {
                if !id_valid(&b.session)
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
            members,
            start,
            end,
            deadline,
            last_confirmed: Arc::new(Lock::new(Some(Instant::now()))),
        })
    }

    fn watch(&self, pin: PathBuf, expected: Vec<u8>) {
        let weak = Arc::downgrade(&self.last_confirmed);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(HEARTBEAT).await;
                let Some(live) = weak.upgrade() else { break };
                let path = pin.clone();
                let started = Instant::now();
                let ok = matches!(tokio::task::spawn_blocking(move||read_private(&path,32)).await,Ok(Ok(actual)) if actual==expected);
                let Ok(mut last) = live.lock() else { break };
                if !ok || !last.is_some_and(|t| t.elapsed() < MAX_SILENCE) {
                    *last = None;
                    break;
                }
                *last = Some(started);
            }
        });
    }

    fn current(&self) -> Result<(), ApiError> {
        if !(self.start..self.end).contains(&now())
            || Instant::now() >= self.deadline
            || !self
                .last_confirmed
                .lock()
                .map_err(|_| failed())?
                .is_some_and(|t| t.elapsed() < MAX_SILENCE)
        {
            return Err(failed());
        }
        Ok(())
    }
    async fn authenticate(&self, channel: &mut PqcConnection) -> Result<(), ApiError> {
        self.current()?;
        let peer = channel.peer_device().ok_or_else(failed)?;
        let (account, grants) = self.members.get(peer.public_key()).ok_or_else(failed)?;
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
        self.current()?;
        if browser {
            if session.role() != Role::Browser {
                return Err(failed());
            }
            channel
                .send(&BrowserFrame::VerifiedV1 { binding })
                .await
                .map_err(|_| failed())?;
        }
        self.current()
    }
    fn authorize(
        &self,
        peer: &[u8],
        session: &str,
        library: Uuid,
        viewer: Option<viewer::Viewer>,
    ) -> Result<(), ApiError> {
        self.current()?;
        let v = viewer.ok_or_else(failed)?;
        use bluefin_mesh_connect::resource_grant::LibraryBinding;
        let observed = LibraryBinding {
            library: library.as_u128(),
            viewer: v.user.as_u128(),
            folder: v.folder.as_u128(),
        };
        if v.friend_access
            || v.library != library
            || !self.members.get(peer).is_some_and(|(_, bindings)| {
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

impl Service {
    /// A provisioned listener cannot also act as an enrollment authority.
    pub fn receiver_only(&self) -> bool {
        self.receiver.is_some()
    }

    /// Used by the isolated readiness probe. Missing custody is never ready.
    pub fn receiver_ready(&self) -> bool {
        self.receiver.as_ref().is_some_and(|r| r.current().is_ok())
    }

    /// End even idle or backpressured sessions when the snapshot retires.
    pub(crate) async fn wait_for_retirement(&self) {
        let Some(receiver) = &self.receiver else {
            return std::future::pending().await;
        };
        while receiver.current().is_ok() {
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
        receiver.watch(pin.clone(), vec![37; 32]);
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
}
