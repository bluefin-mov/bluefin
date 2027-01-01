//! Foreground-only administrator review. The local device journal supplies
//! the paired certificate. A separately provisioned head supplies authority.
use super::*;
use crate::desktop_credential_store as store;
use mesh_connect::{
    account::{
        authority::{
            Change,
            ledger::{Checkpoint, Ledger},
        },
        vault::Record,
    },
    membership::consent::{Pending, SERVICE},
    native::PqcEndpoint,
};
use std::path::{Path, PathBuf};
use tokio::sync::oneshot;

const CLOSED: &str = "Browser approval closed. Keep the device link and request approval again.";
const REQUIRED: &str = "Use the trusted administrator device with the current Connect identity.";

#[derive(serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    server: String,
    tip: Checkpoint,
    #[serde(default)]
    pending: Option<(Checkpoint, Change)>,
}

fn path(root: &Path) -> Result<PathBuf> {
    let id =
        uuid::Uuid::from_slice(&store::read(&root.join("vault.id"), 16)?).map_err(|_| REQUIRED)?;
    Ok(store::key_directory(root)?.join(format!("{}.membership", id.simple())))
}

fn load(root: &Path) -> Result<Anchor> {
    let data = store::read(
        &path(root)?,
        512 * 1024 + mesh_connect::account::vault::OVERHEAD,
    )?;
    let plain = store::current(root)?
        .open(Record::MembershipAnchor, &data)
        .map_err(|_| REQUIRED)?;
    serde_json::from_slice(&plain).map_err(|_| REQUIRED.into())
}

fn save(root: &Path, anchor: &Anchor, replace: bool) -> Result<()> {
    let data = serde_json::to_vec(anchor).map_err(|_| REQUIRED)?;
    let bytes = store::current(root)?
        .seal(Record::MembershipAnchor, &data)
        .map_err(|_| REQUIRED)?;
    store::write(&path(root)?, &bytes, replace)
}

// The independently held pin moves through a single authorized transition.
// A crash can leave either redb tip on disk. Never accept a third history or
// use a tip read from the redb file itself to repair a missing anchor.
fn publish(directory: &Path, server: String, ledger: &Ledger) -> Result<Anchor> {
    let tip = ledger.checkpoint();
    let change = ledger.change(tip.sequence).map_err(failure)?;
    let bytes = serde_json::to_vec(&(tip, change)).map_err(|_| REQUIRED)?;
    let sealed = store::current(directory)?
        .seal(Record::MembershipDelivery(tip.sequence), &bytes)
        .map_err(failure)?;
    store::write(
        &directory.join(format!("delivery-{}.sealed", tip.sequence)),
        &sealed,
        true,
    )?;
    let settled = Anchor {
        server,
        tip,
        pending: None,
    };
    save(directory, &settled, true)?;
    Ok(settled)
}

fn reopen(root: &Path, admin: &DeviceIdentity) -> Result<(Ledger, Anchor)> {
    let mut anchor = load(root)?;
    let open = |tip| {
        Ledger::open(
            &root.join("membership.redb"),
            store::current(root)?,
            tip,
            admin,
        )
        .map_err(|_| REQUIRED.to_owned())
    };
    let Some((target, change)) = anchor.pending.take() else {
        return Ok((open(anchor.tip)?, anchor));
    };
    let ledger = match open(target) {
        Ok(ledger) => ledger,
        Err(_) => {
            let mut ledger = open(anchor.tip)?;
            if ledger.successor(&change).map_err(failure)? != target {
                return Err(REQUIRED.into());
            }
            ledger.commit(&change).map_err(failure)?;
            ledger
        }
    };
    let settled = publish(root, anchor.server, &ledger)?;
    Ok((ledger, settled))
}

/// Public context from the independently pinned ledger. Only a verified
/// request on this live channel can supply a decision.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BrowserReview {
    Starting,
    Waiting,
    Requested {
        account: [u8; 32],
        head: [u8; 32],
        sequence: u64,
        device: [u8; 32],
        installation: [u8; 32],
        decision: [u8; 32],
    },
}

impl BrowserReview {
    /// Verified public request context for native foreground consent. Display
    /// complete identifiers so equal prefixes cannot conceal different keys.
    pub fn context(self) -> Option<String> {
        let Self::Requested { account, head, sequence, device, installation, .. } = self else {
            return None;
        };
        let fingerprint = |id: &[u8; 32]| {
            use std::fmt::Write;
            let mut text = String::with_capacity(71);
            for (index, byte) in id.iter().enumerate() {
                if index > 0 && index % 4 == 0 {
                    text.push(' ');
                }
                write!(text, "{byte:02x}").unwrap();
            }
            text
        };
        Some(format!(
            "Connect account {} · Revision {sequence}\nHistory head {}\nBrowser member {}\nBrowser installation {}",
            fingerprint(&account), fingerprint(&head), fingerprint(&device), fingerprint(&installation),
        ))
    }

    pub fn decision(self) -> Option<[u8; 32]> {
        match self {
            Self::Requested { decision, .. } => Some(decision),
            _ => None,
        }
    }
}

pub(super) struct Review {
    pub peer: Peer,
    #[cfg(test)]
    address: oneshot::Receiver<mesh_connect::ServerAddress>,
    decision: oneshot::Sender<[u8; 32]>,
    pub pending: watch::Receiver<BrowserReview>,
    pub task: tokio::task::JoinHandle<Result<()>>,
}

impl Review {
    pub(super) fn start(vault: &Vault, peer: Peer) -> Result<Self> {
        if vault.profile.mesh_paused || !vault.profile.peers.contains(&peer) {
            return Err(CLOSED.into());
        }
        let directory = vault.directory.clone();
        let identity = DeviceIdentity::from_seed(vault.profile.seed).map_err(failure)?;
        let relays = policy()?;
        #[cfg(test)]
        let (ready, address) = oneshot::channel();
        let (decision, mut reply) = oneshot::channel();
        let (display, pending) = watch::channel(BrowserReview::Starting);
        let task = tokio::spawn(async move {
            let admin = identity.clone();
            let root = directory.clone();
            let (mut ledger, anchor) =
                tokio::task::spawn_blocking(move || reopen(&root, &admin).map_err(|_| REQUIRED))
                    .await
                    .map_err(|_| REQUIRED)??;
            let endpoint =
                PqcEndpoint::server(&identity, "0.0.0.0:0".parse().unwrap(), relays, SERVICE)
                    .await
                    .map_err(failure)?;
            display.send_replace(BrowserReview::Waiting);
            #[cfg(test)]
            let _ = ready.send(endpoint.server_address().map_err(failure)?);
            let exchange = async {
                let receive = async {
                    let mut channel = endpoint.accept().await.map_err(|_| CLOSED)?;
                    let pending =
                        Pending::receive(&ledger, peer, anchor.server.clone(), &mut channel)
                            .await
                            .map_err(|_| CLOSED)?;
                    Ok::<_, String>((channel, pending))
                };
                let (mut channel, pending) = tokio::select! {
                    biased;
                    _ = &mut reply => return Err(CLOSED.to_owned()),
                    result = receive => result?,
                };
                display
                    .send(BrowserReview::Requested {
                        account: anchor.tip.account,
                        head: anchor.tip.head,
                        sequence: anchor.tip.sequence,
                        device: pending.device_id(),
                        installation: pending.installation_id(),
                        decision: pending.decision_id(),
                    })
                    .map_err(|_| CLOSED)?;
                let answer = reply.await.map_err(|_| CLOSED)?;
                if answer != pending.decision_id() {
                    return Err(CLOSED.to_owned());
                }
                let current = load(&directory)?;
                if current.pending.is_some()
                    || current.tip != anchor.tip
                    || current.server != anchor.server
                {
                    return Err(REQUIRED.to_owned());
                }
                pending
                    .approve(
                        answer,
                        &mut ledger,
                        &mut channel,
                        |target, change| {
                            save(
                                &directory,
                                &Anchor {
                                    server: anchor.server.clone(),
                                    tip: anchor.tip,
                                    pending: Some((target, change.clone())),
                                },
                                true,
                            )
                            .map_err(|_| Error::CredentialStore)
                        },
                        |ledger, prior| {
                            if ledger.checkpoint() != prior {
                                publish(&directory, anchor.server.clone(), ledger)
                                    .map_err(|_| Error::CredentialStore)?;
                            }
                            Ok(())
                        },
                    )
                    .await
                    .map_err(|_| CLOSED)?;
                channel.close().await;
                Ok(())
            };
            let result = tokio::time::timeout(Duration::from_secs(120), exchange).await;
            endpoint.close().await;
            result.map_err(|_| CLOSED)?
        });
        Ok(Self {
            #[cfg(test)]
            address,
            peer,
            decision,
            pending,
            task,
        })
    }

    pub(super) async fn finish(self, answer: Option<[u8; 32]>) -> Result<()> {
        if let Some(id) = answer {
            if self.pending.borrow().decision() != Some(id) {
                drop(self.decision);
                let _ = self.task.await;
                return Err(CLOSED.into());
            }
            let sent = self.decision.send(id);
            let result = self.task.await.map_err(|_| CLOSED)?;
            sent.map_err(|_| CLOSED)?;
            result
        } else {
            drop(self.decision);
            let _ = self.task.await;
            Ok(())
        }
    }
}

/// Called by the native setup host after verifying the administrator and
/// obtaining both the NAS and account pins through independent custody.
/// A legacy login, pairing or an invitation cannot invoke this operation.
pub fn provision(
    server: &mesh_connect::ServerAddress,
    trusted: Checkpoint,
    member: DeviceIdentity,
    root: mesh_connect::membership::PublicKey,
    changes: impl IntoIterator<Item = mesh_connect::Result<mesh_connect::account::authority::Change>>,
) -> Result<()> {
    let vault = Vault::open()?;
    install(&vault, server, trusted, member, root, changes)
}

fn install(
    vault: &Vault,
    server: &mesh_connect::ServerAddress,
    trusted: Checkpoint,
    member: DeviceIdentity,
    root: mesh_connect::membership::PublicKey,
    changes: impl IntoIterator<Item = mesh_connect::Result<mesh_connect::account::authority::Change>>,
) -> Result<()> {
    use mesh_connect::membership::{PublicKey, Role};
    server.validate().map_err(failure)?;
    if server.service != "bluefin/connect/1"
        || path(&vault.directory)?.try_exists().map_err(|_| REQUIRED)?
    {
        return Err(REQUIRED.into());
    }
    let installation = DeviceIdentity::from_seed(vault.profile.seed).map_err(failure)?;
    let device = PublicKey::of(&member).map_err(failure)?.id();
    let records: Vec<_> = changes
        .into_iter()
        .take(16385)
        .collect::<mesh_connect::Result<_>>()
        .map_err(failure)?;
    if records.len() as u64 != trusted.sequence {
        return Err(REQUIRED.into());
    }
    let mut account = mesh_connect::account::authority::Account::new(root.clone(), trusted.account)
        .map_err(failure)?;
    for change in &records {
        account.apply(change).map_err(failure)?;
    }
    if account.head() != trusted.head
        || account.active_role(&device) != Some(Role::Administrator)
        || account.active_installation(&device) != Some(installation.public_key().as_slice())
    {
        return Err(REQUIRED.into());
    }
    let ledger = Ledger::join(
        &vault.directory.join("membership.redb"),
        store::current(&vault.directory)?,
        member,
        &installation,
        trusted,
        root,
        records.into_iter().map(Ok),
    )
    .map_err(failure)?;
    save(
        &vault.directory,
        &Anchor {
            server: server.identity(),
            tip: ledger.checkpoint(),
            pending: None,
        },
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connect::{Action as DeviceAction, Devices, View};
    use mesh_connect::{
        account::authority::{Account, Action, Request, Role, Root},
        device_link_journal::Profile,
        membership::consent::BrowserJoin,
    };

    #[test]
    fn browser_review_context_retains_the_complete_verified_request() {
        let review = BrowserReview::Requested {
            account: [1; 32],
            head: [2; 32],
            sequence: 7,
            device: [3; 32],
            installation: [4; 32],
            decision: [5; 32],
        };
        let grouped = |byte: u8| vec![format!("{byte:02x}").repeat(4); 8].join(" ");
        assert_eq!(
            review.context().unwrap(),
            format!(
                "Connect account {} · Revision 7\nHistory head {}\nBrowser member {}\nBrowser installation {}",
                grouped(1), grouped(2), grouped(3), grouped(4),
            )
        );
        assert_eq!(review.decision(), Some([5; 32]));
        let mut changed = review;
        if let BrowserReview::Requested { device, .. } = &mut changed {
            device[31] = 0xfe;
        }
        assert!(changed.context().unwrap().contains("030303fe"));
        assert_ne!(changed.context(), review.context());
        assert_eq!(changed.decision(), review.decision());
        assert!(BrowserReview::Starting.context().is_none());
        assert!(BrowserReview::Waiting.context().is_none());
    }

    struct Work(PathBuf);
    impl Drop for Work {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Fixture {
        vault: Vault,
        work: Work,
        pair: DeviceIdentity,
        paired: Peer,
        admin: DeviceIdentity,
        server: mesh_connect::ServerAddress,
        tip: Checkpoint,
    }

    async fn provisioned() -> Fixture {
        let work =
            Work(std::env::temp_dir().join(format!("browser-review-{}", uuid::Uuid::new_v4())));
        let key = || DeviceIdentity::generate().unwrap();
        let mut vault = Vault::open_at(work.0.clone()).unwrap();
        let pair = key();
        let paired = Peer {
            endpoint_id: pair.listener_endpoint_id().unwrap(),
            certificate_sha256: pair.certificate_sha256(),
        };
        assert!(Review::start(&vault, paired).is_err());
        let mut next = vault.profile.clone();
        next.remember(paired).unwrap();
        vault.commit(next).unwrap();
        assert!(load(&work.0).is_err());
        let mut unprovisioned = Review::start(&vault, paired).unwrap();
        assert_eq!(unprovisioned.task.await.unwrap().unwrap_err(), REQUIRED);
        assert!(unprovisioned.pending.changed().await.is_err());
        assert!(!work.0.join("membership.redb").exists());
        let admin = DeviceIdentity::from_seed(vault.profile.seed).unwrap();
        let (root, _) = Root::create().unwrap();
        let public = root.public().unwrap();
        let mut account = Account::new(public.clone(), public.id()).unwrap();
        let member = key();
        let request =
            Request::prepare(account.head(), &member, &admin, Role::Administrator).unwrap();
        let change = root
            .approve(&account, Action::Enroll(Box::new(request)))
            .unwrap();
        account.apply(&change).unwrap();
        let tip = Checkpoint {
            account: account.id(),
            head: account.head(),
            sequence: 1,
        };
        let nas = key();
        let server = mesh_connect::ServerAddress {
            service: "bluefin/connect/1".into(),
            endpoint_id: nas.listener_endpoint_id().unwrap(),
            server_certificate_sha256: nas.certificate_sha256(),
            relay_urls: vec![],
            direct_addresses: vec!["127.0.0.1:443".parse().unwrap()],
        };
        install(&vault, &server, tip, member, public, [Ok(change)]).unwrap();
        Fixture {
            vault,
            work,
            pair,
            paired,
            admin,
            server,
            tip,
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn native_review_requires_provisioning_and_seals_a_reopenable_checkpoint() {
        let Fixture {
            vault,
            work,
            pair,
            paired,
            admin,
            server,
            tip,
        } = provisioned().await;
        let key = || DeviceIdentity::generate().unwrap();
        let mut review = Review::start(&vault, paired).unwrap();
        let mut address = (&mut review.address).await.unwrap();
        let port = address.direct_addresses[0].port();
        address.direct_addresses = vec![std::net::SocketAddr::from(([127, 0, 0, 1], port))];
        let client = PqcEndpoint::client(&pair).await.unwrap();
        let mut channel = client.connect_server(&address).await.unwrap();
        let mut profile = Profile::new(*pair.export_seed());
        let flow = async {
            let pending = BrowserJoin::prepare(&mut profile, &key(), &mut channel)
                .await
                .unwrap();
            pending.finish(&mut profile, &mut channel).await.unwrap();
        };
        let consent = async {
            let decision = review
                .pending
                .wait_for(|s| s.decision().is_some())
                .await
                .unwrap()
                .decision();
            assert!(load(&work.0).unwrap().tip == tip);
            review.finish(decision).await.unwrap();
        };
        tokio::join!(flow, consent);
        assert_eq!(
            profile.browser_account(&server.identity()),
            Some(tip.account)
        );
        client.close().await;
        drop(vault);
        let restored = Vault::open_at(work.0.clone()).unwrap();
        let after = load(&restored.directory).unwrap();
        let ledger = Ledger::open(
            &work.0.join("membership.redb"),
            store::current(&work.0).unwrap(),
            after.tip,
            &admin,
        )
        .unwrap();
        ledger
            .history(2)
            .unwrap()
            .verify_extension(tip, after.tip)
            .unwrap();
        assert_eq!(after.tip.sequence, 2);
        let second = ledger.change(2).unwrap();
        drop(ledger);
        // Interruption after redb commit but before publication.
        save(
            &work.0,
            &Anchor {
                server: server.identity(),
                tip,
                pending: Some((after.tip, second)),
            },
            true,
        )
        .unwrap();
        let (ledger, resumed) = reopen(&work.0, &admin).unwrap();
        assert!(resumed.pending.is_none() && resumed.tip == after.tip);
        // Interruption after approval but before redb commit.
        let next = Request::prepare(resumed.tip.head, &key(), &key(), Role::Browser).unwrap();
        let install_id = next.installation_id();
        let event = ledger.approve_browser(next, install_id).unwrap();
        let target = ledger.successor(&event).unwrap();
        drop(ledger);
        save(
            &work.0,
            &Anchor {
                server: server.identity(),
                tip: resumed.tip,
                pending: Some((target, event)),
            },
            true,
        )
        .unwrap();
        let (ledger, settled) = reopen(&work.0, &admin).unwrap();
        assert!(settled.pending.is_none() && settled.tip == target);
        assert_eq!(ledger.checkpoint().sequence, 3);
        drop(ledger);
        assert!(reopen(&work.0, &admin).unwrap().1.tip == target);
        let blob = store::read(&work.0.join("delivery-2.sealed"), 131072).unwrap();
        assert!(
            store::current(&work.0)
                .unwrap()
                .open(Record::MembershipDelivery(2), &blob)
                .is_ok()
        );
    }

    async fn wait_for(devices: &mut Devices, ready: impl Fn(&View) -> bool) -> View {
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                let view = devices.update(DeviceAction::Status).unwrap();
                if !view.busy && ready(&view) {
                    return view;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("desktop owner did not publish the expected review state")
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn desktop_browser_review_cancels_and_retries_on_the_paired_route() {
        let Fixture {
            vault,
            work,
            pair,
            paired,
            admin,
            server,
            tip,
        } = provisioned().await;
        drop(vault);
        let controller = Controller::start_with_directory(Some(work.0.clone())).unwrap();
        let shared = controller.shared.clone();
        let mut devices = Devices::with_owner(controller);
        let view = wait_for(&mut devices, |v| v.linked_peers.contains(&paired)).await;
        assert!(view.browser_review.is_none() && view.browser_receipt.is_none());
        let other = Peer {
            certificate_sha256: [9; 32],
            ..paired
        };
        assert!(devices.update(DeviceAction::ReviewBrowser(other)).is_err());

        // Leaving the screen can race the queued start, before any snapshot.
        devices.update(DeviceAction::ReviewBrowser(paired)).unwrap();
        devices.dismiss_browser_review();
        wait_for(&mut devices, |v| v.browser_review.is_none()).await;
        assert!(load(&work.0).unwrap().tip == tip);

        let client = PqcEndpoint::client(&pair).await.unwrap();
        let mut profile = Profile::new(*pair.export_seed());
        let desktop = Peer {
            endpoint_id: admin.listener_endpoint_id().unwrap(),
            certificate_sha256: admin.certificate_sha256(),
        };
        profile.remember(desktop).unwrap();
        // Pin the shared installation's loopback route before opening consent.
        wait_for(&mut devices, |_| {
            shared.snapshot.lock().unwrap().protocols.status.is_some()
        })
        .await;
        let port = shared
            .snapshot
            .lock()
            .unwrap()
            .protocols
            .status
            .as_ref()
            .unwrap()
            .gossip_address
            .direct_addresses[0]
            .port();
        profile
            .remember_route(desktop, vec![], vec![([127, 0, 0, 1], port).into()])
            .unwrap();
        let installation = DeviceIdentity::generate().unwrap();
        let mut previous = [0; 32];
        let mut revoked = None;
        #[derive(Clone, Copy, PartialEq)]
        enum Step {
            Cancel,
            Approve,
            ChangedCheckpoint,
            Retry,
            AfterRevocation,
        }
        use Step::*;
        for (revision, step) in [
            (1, Cancel),
            (1, Approve),
            (2, ChangedCheckpoint),
            (2, Retry),
            (3, AfterRevocation),
        ] {
            if step == AfterRevocation {
                // Keep the paired route, browser journal and installation,
                // but withdraw the member at the independently pinned owner.
                // A retry with a fresh channel and decision cannot revive it.
                let (mut ledger, anchor) = reopen(&work.0, &admin).unwrap();
                let request = profile
                    .request_library_membership(
                        server.identity(),
                        tip.account,
                        anchor.tip.head,
                        &installation,
                    )
                    .unwrap();
                let member = request.device_id();
                let approved = ledger.history(2).unwrap().verify_extension(tip, anchor.tip).unwrap();
                assert!(approved.active_role(&member) == Some(Role::Browser));
                revoked = Some((member, anchor.tip));
                let revoke = ledger.approve(Action::Revoke(member)).unwrap();
                ledger.commit(&revoke).unwrap();
                publish(&work.0, anchor.server, &ledger).unwrap();
                assert!(ledger.account().active_role(&member).is_none());
            }
            let receipt = matches!(step, Approve | Retry);
            devices.update(DeviceAction::ReviewBrowser(paired)).unwrap();
            wait_for(&mut devices, |v| {
                v.browser_review == Some((paired, BrowserReview::Waiting))
            })
            .await;
            let address = profile.peer_routes[0].address(SERVICE).unwrap();
            let mut channel = client.connect_server(&address).await.unwrap();
            let pending = BrowserJoin::prepare(&mut profile, &installation, &mut channel)
                .await
                .unwrap();
            let journal = zeroize::Zeroizing::new(serde_json::to_vec(&profile).unwrap());
            profile = serde_json::from_slice(&journal).unwrap();
            profile.validate().unwrap();
            // Independently recover the public identifiers from a copy of
            // the browser journal. Never mark the live profile as approved.
            let mut expected_profile: Profile = serde_json::from_slice(&journal).unwrap();
            let expected = expected_profile
                .request_library_membership(
                    server.identity(),
                    tip.account,
                    load(&work.0).unwrap().tip.head,
                    &installation,
                )
                .unwrap();
            let browser = pending.finish(&mut profile, &mut channel);
            let desktop = async {
                let view = wait_for(&mut devices, |v| {
                    v.browser_review
                        .is_some_and(|(_, s)| s.decision().is_some())
                })
                .await;
                let Some((
                    peer,
                    BrowserReview::Requested {
                        decision,
                        account,
                        sequence,
                        head,
                        device,
                        installation,
                    },
                )) = view.browser_review
                else {
                    panic!("missing authenticated request");
                };
                assert!(peer == paired && account == tip.account);
                assert_eq!(sequence, revision);
                let prior = load(&work.0).unwrap();
                assert_eq!(prior.tip.sequence, sequence);
                assert_eq!(head, prior.tip.head);
                assert_eq!(device, expected.device_id());
                assert_eq!(installation, expected.installation_id());
                assert!(view.browser_receipt.is_none());
                assert!(
                    devices
                        .update(DeviceAction::ApproveBrowser(other, decision))
                        .is_err()
                );
                assert!(
                    devices
                        .update(DeviceAction::ApproveBrowser(paired, previous))
                        .is_err()
                );
                previous = decision;
                if step == Cancel {
                    devices.dismiss_browser_review();
                    assert!(
                        devices
                            .update(DeviceAction::ApproveBrowser(peer, decision))
                            .is_err()
                    );
                } else {
                    if step == ChangedCheckpoint {
                        // A previously valid independent pin cannot authorize
                        // even a redelivery after the selected head changed.
                        save(
                            &work.0,
                            &Anchor {
                                server: prior.server.clone(),
                                tip,
                                pending: None,
                            },
                            true,
                        )
                        .unwrap();
                    }
                    devices
                        .update(DeviceAction::ApproveBrowser(peer, decision))
                        .unwrap();
                }
                let view = wait_for(&mut devices, |v| v.browser_review.is_none()).await;
                assert!(view.browser_receipt == receipt.then_some((peer, decision)));
                if step == ChangedCheckpoint {
                    assert_eq!(view.message, REQUIRED);
                    assert!(load(&work.0).unwrap().tip == tip);
                    save(&work.0, &prior, true).unwrap();
                }
            };
            let (result, ()) = tokio::time::timeout(Duration::from_secs(20), async {
                tokio::join!(browser, desktop)
            })
            .await
            .unwrap();
            assert_eq!(result.is_ok(), receipt);
            assert_eq!(
                profile.browser_account(&server.identity()),
                (step != Cancel).then_some(tip.account)
            );
            assert_eq!(
                load(&work.0).unwrap().tip.sequence,
                revision + u64::from(step == Approve)
            );
        }
        client.close().await;
        drop(devices);
        tokio::time::timeout(Duration::from_secs(10), async {
            while Arc::strong_count(&shared) > 1 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        let (ledger, settled) = reopen(&work.0, &admin).unwrap();
        let (member, approved) = revoked.unwrap();
        let current = ledger
            .history(3)
            .unwrap()
            .verify_extension(approved, settled.tip)
            .unwrap();
        assert!(current.active_role(&member).is_none());
    }
}
