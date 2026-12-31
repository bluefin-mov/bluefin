//! Enrollment on a separate, already paired Connect channel. Nothing here
//! grants access to a library. Only public material crosses the channel.
use super::*;
use crate::device_link::Peer;
use crate::device_link_journal::Profile;

pub const SERVICE: &str = "bluefin/browser-consent/1";
const DOMAIN: &[u8] = b"bluefin/connect/browser-consent/v1\0";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Offer {
    account: Id,
    head: Id,
    server: String,
    binding: Id,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    request: Request,
    pairing_proof: Vec<u8>,
    installation_proof: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    binding: Id,
    device: Id,
    account: Id,
    head: Id,
}

fn statement(offer: &Offer, request: &Request) -> Id {
    digest(
        DOMAIN,
        &[
            &offer.account,
            &offer.head,
            offer.server.as_bytes(),
            &offer.binding,
            &request.device_id(),
            &request.installation_id(),
        ],
    )
}

fn valid_server(server: &str) -> bool {
    server.len() == 64
        && server
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        && !server.bytes().all(|c| c == b'0')
}

/// The caller dials only the selected saved peer's certificate and route.
pub struct BrowserJoin {
    offer: Offer,
    answer: Answer,
}
impl BrowserJoin {
    /// Persist the modified profile before sending the signed request. A
    /// cancellation leaves a recoverable member key, never a permission.
    pub async fn prepare(
        profile: &mut Profile,
        installation: &DeviceIdentity,
        channel: &mut PqcConnection,
    ) -> Result<Self> {
        let offer: Offer = channel.receive().await?;
        require(
            offer.binding == channel.binding()
                && offer.head != [0; 32]
                && offer.account != [0; 32]
                && valid_server(&offer.server)
                && profile
                    .browser_account(&offer.server)
                    .is_none_or(|account| account == offer.account),
        )?;
        let request = profile.browser_request(offer.head, installation)?;
        let pairing = DeviceIdentity::from_seed(profile.seed)?;
        let key = PublicKey::of(&pairing)?;
        require(key.distinct(&request.device) && key.distinct(&request.installation))?;
        let message = statement(&offer, &request);
        Ok(Self {
            offer,
            answer: Answer {
                request,
                pairing_proof: pairing.sign_hybrid(&message)?,
                installation_proof: installation.sign_hybrid(&message)?,
            },
        })
    }

    pub async fn finish(self, profile: &mut Profile, channel: &mut PqcConnection) -> Result<()> {
        let device = self.answer.request.device_id();
        require(
            channel.binding() == self.offer.binding
                && PublicKey::of(&DeviceIdentity::from_seed(
                    profile.browser_member.ok_or(Error::Authentication)?,
                )?)?
                .id()
                    == device,
        )?;
        channel.send(&self.answer).await?;
        let receipt: Receipt = channel.receive().await?;
        require(
            receipt.binding == channel.binding()
                && receipt.device == device
                && receipt.account == self.offer.account
                && receipt.head != [0; 32],
        )?;
        let server = self.offer.server;
        require(match profile.browser_account(&server) {
            Some(account) => account == receipt.account,
            None => profile.browser_targets.len() < crate::device_link_journal::MAX_PEERS,
        })?;
        profile.browser_targets.insert(server, receipt.account);
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
use crate::account::authority::ledger::{Checkpoint, Ledger};

/// A pending decision is non-serializable and bound to the live connection.
/// The owner must obtain an independent foreground decision before commit.
#[cfg(not(target_arch = "wasm32"))]
pub struct Pending {
    offer: Offer,
    request: Request,
    started: std::time::Instant,
}

#[cfg(not(target_arch = "wasm32"))]
impl Pending {
    pub async fn receive(
        ledger: &Ledger,
        peer: Peer,
        server: String,
        channel: &mut PqcConnection,
    ) -> Result<Self> {
        let started = std::time::Instant::now();
        let paired = channel.peer_device().ok_or(Error::Authentication)?;
        require(
            paired.certificate_sha256() == peer.certificate_sha256
                && valid_server(&server)
                && ledger.account().active_role(&ledger.device_id()?) == Some(Role::Administrator),
        )?;
        let paired = PublicKey {
            ed: peer.endpoint_id,
            pq: paired.public_key().to_vec(),
        };
        let tip = ledger.checkpoint();
        let offer = Offer {
            server,
            account: tip.account,
            head: tip.head,
            binding: channel.binding(),
        };
        channel.send(&offer).await?;
        let Answer {
            request,
            pairing_proof,
            installation_proof,
        } = channel.receive().await?;
        require(
            request.role() == Role::Browser
                && request.device.distinct(&request.installation)
                && paired.distinct(&request.device)
                && paired.distinct(&request.installation),
        )?;
        let message = statement(&offer, &request);
        paired.verify(&message, &pairing_proof)?;
        request.installation.verify(&message, &installation_proof)?;
        request
            .installation
            .verify(&request.message(tip.head), &request.installation_proof)?;
        request
            .device
            .verify(&request.message(tip.head), &request.device_proof)?;
        Ok(Self {
            offer,
            request,
            started,
        })
    }

    pub fn decision_id(&self) -> Id {
        statement(&self.offer, &self.request)
    }

    /// The caller publishes the updated independently protected checkpoint
    /// before acknowledging the browser. A lost receipt can be redelivered
    /// to precisely the same keys without a second enrollment.
    pub async fn approve(
        self,
        decision: Id,
        ledger: &mut Ledger,
        channel: &mut PqcConnection,
        stage: impl FnOnce(Checkpoint, &crate::account::authority::Change) -> Result<()>,
        publish: impl FnOnce(&Ledger, Checkpoint) -> Result<()>,
    ) -> Result<()> {
        let prior = ledger.checkpoint();
        require(
            !channel.is_closed()
                && self.offer.binding == channel.binding()
                && self.decision_id() == decision
                && self.offer.head == prior.head
                && self.offer.account == prior.account
                && self.started.elapsed().as_secs() < 120,
        )?;
        let device = self.request.device_id();
        let installation = self.request.installation_id();
        if ledger.account().active_role(&device) == Some(Role::Browser) {
            require(ledger.account().active_installation_id(&device) == Some(installation))?;
        } else {
            let change = ledger.approve_browser(self.request, installation)?;
            stage(ledger.successor(&change)?, &change)?;
            ledger.commit(&change)?;
        }
        publish(ledger, prior)?;
        channel
            .send(&Receipt {
                account: prior.account,
                head: ledger.checkpoint().head,
                device,
                binding: channel.binding(),
            })
            .await
    }
}

#[cfg(all(test, not(target_arch = "wasm32"), feature = "update-host"))]
mod tests {
    use super::*;
    use crate::{
        account::{authority::Action, vault::VaultKey},
        native::PqcEndpoint,
    };

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn consent_uses_paired_identity_current_channel_and_one_native_decision() {
        let key = || DeviceIdentity::generate().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let admin = key();
        let (mut ledger, _) = Ledger::create(
            &dir.path().join("ledger"),
            VaultKey::generate().unwrap(),
            &admin,
        )
        .unwrap();
        let initial = ledger.checkpoint();
        let paired = key();
        let peer = Peer {
            endpoint_id: paired.listener_endpoint_id().unwrap(),
            certificate_sha256: paired.certificate_sha256(),
        };
        let mut profile = Profile::new(*paired.export_seed());
        let installation = key();
        let server = PqcEndpoint::server(&admin, "127.0.0.1:0".parse().unwrap(), vec![], SERVICE)
            .await
            .unwrap();
        let client = PqcEndpoint::client(&paired).await.unwrap();
        let address = server.server_address().unwrap();
        let target = "ac".repeat(32);
        let mut previous = [0; 32];
        let mut member = [0; 32];
        for round in 0..5 {
            let (c, s) = tokio::join!(client.connect_server(&address), server.accept());
            let (mut c, mut s) = (c.unwrap(), s.unwrap());
            let unrelated = Peer {
                certificate_sha256: key().certificate_sha256(),
                ..peer
            };
            assert!(
                Pending::receive(&ledger, unrelated, target.clone(), &mut s)
                    .await
                    .is_err()
            );
            let browser = async {
                let pending = BrowserJoin::prepare(&mut profile, &installation, &mut c).await?;
                profile = Profile::decode(&profile.encode().unwrap()).unwrap();
                pending.finish(&mut profile, &mut c).await
            };
            let native = async {
                let pending = Pending::receive(&ledger, peer, target.clone(), &mut s)
                    .await
                    .unwrap();
                let id = pending.decision_id();
                assert_ne!(id, previous);
                let decision = if round == 0 { previous } else { id };
                previous = id;
                member = pending.request.device_id();
                let approved = pending
                    .approve(
                        decision,
                        &mut ledger,
                        &mut s,
                        |_, _| Ok(()),
                        |log, old| {
                            log.history(3)?.verify_extension(old, log.checkpoint())?;
                            if round == 1 {
                                return Err(Error::CredentialStore);
                            }
                            Ok(())
                        },
                    )
                    .await;
                if approved.is_err() {
                    s.abort();
                }
                approved
            };
            let (response, approval) =
                tokio::time::timeout(std::time::Duration::from_secs(10), async {
                    tokio::join!(browser, native)
                })
                .await
                .unwrap();
            assert_eq!(response.is_ok(), matches!(round, 2 | 3));
            assert_eq!(approval.is_ok(), response.is_ok());
            if round == 0 {
                assert!(ledger.checkpoint() == initial);
            }
            if round < 2 {
                assert!(profile.browser_account(&target).is_none());
            }
            if matches!(round, 2 | 3) {
                assert!(ledger.account().active_role(&member) == Some(Role::Browser));
                assert_eq!(profile.browser_account(&target), Some(initial.account));
                assert_eq!(ledger.checkpoint().sequence, 2);
            }
            if round == 3 {
                let change = ledger.approve(Action::Revoke(member)).unwrap();
                ledger.commit(&change).unwrap();
            }
            if round == 4 {
                assert!(ledger.account().active_role(&member).is_none());
            }
        }
        tokio::join!(server.close(), client.close());
    }
}
