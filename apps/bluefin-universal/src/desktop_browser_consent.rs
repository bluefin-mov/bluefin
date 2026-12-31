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

pub(super) struct Review {
    pub peer: Peer,
    #[cfg(test)]
    address: oneshot::Receiver<mesh_connect::ServerAddress>,
    decision: oneshot::Sender<[u8; 32]>,
    pub pending: watch::Receiver<Option<[u8; 32]>>,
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
        let (display, pending) = watch::channel(None);
        let task = tokio::spawn(async move {
            let admin = identity.clone();
            let root = directory.clone();
            let (mut ledger, anchor) =
                tokio::task::spawn_blocking(move || -> Result<_> { reopen(&root, &admin) })
                    .await
                    .map_err(|_| REQUIRED)??;
            let endpoint =
                PqcEndpoint::server(&identity, "0.0.0.0:0".parse().unwrap(), relays, SERVICE)
                    .await
                    .map_err(failure)?;
            #[cfg(test)]
            let _ = ready.send(endpoint.server_address().map_err(failure)?);
            let exchange = async {
                let receive = async {
                    let mut channel = endpoint.accept().await.map_err(failure)?;
                    let pending =
                        Pending::receive(&ledger, peer, anchor.server.clone(), &mut channel)
                            .await
                            .map_err(failure)?;
                    Ok::<_, String>((channel, pending))
                };
                let (mut channel, pending) = tokio::select! {
                    biased;
                    _ = &mut reply => return Err(CLOSED.to_owned()),
                    result = receive => result?,
                };
                display
                    .send(Some(pending.decision_id()))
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
                    .map_err(failure)?;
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
            if *self.pending.borrow() != Some(id) {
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
    use mesh_connect::{
        account::authority::{Account, Action, Request, Role, Root},
        device_link_journal::Profile,
        membership::consent::BrowserJoin,
    };

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn native_review_requires_provisioning_and_seals_a_reopenable_checkpoint() {
        struct Work(PathBuf);
        impl Drop for Work {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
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
            review.pending.changed().await.unwrap();
            let decision = *review.pending.borrow();
            assert!(decision.is_some());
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
}
