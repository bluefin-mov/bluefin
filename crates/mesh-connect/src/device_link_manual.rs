//! A relay sees a temporary routing ID. Only a holder of the typed code can
//! derive the TLS pin and produce the proof for this specific TLS session.
//! Fetching the capsule never reserves it or changes the /2 claim protocol.
use super::{
    Arc, Authority, ConnectInvite, DeviceIdentity, Duration, Enrollment, Error, Instant,
    InviteIntent, JoinHandle, JoinSet, Ordering, PqcConnection, PqcEndpoint, RelayPolicy, Result,
    SERVICE, ServerAddress, now_ms, sleep_until, spawn, timeout,
};
use crate::capsule::base32_encode;
use hkdf::Hkdf;
use sha2::Sha256;
use std::{future::Future, sync::Weak, task::Poll};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const MANUAL_SERVICE: &str = "bluefin/device-link/manual/1";
const SYMBOLS: usize = 26;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);

fn derive<const N: usize>(
    secret: &[u8],
    purpose: &[u8],
    context: &[u8],
) -> Result<Zeroizing<[u8; N]>> {
    let mut output = Zeroizing::new([0; N]);
    Hkdf::<Sha256>::new(Some(MANUAL_SERVICE.as_bytes()), secret)
        .expand_multi_info(&[purpose, context], output.as_mut())
        .map_err(|_| Error::Crypto)?;
    Ok(output)
}

fn grouped(mut symbols: String) -> String {
    for position in [20, 15, 10, 5] {
        symbols.insert(position, '-');
    }
    symbols
}

/// Derive a bearer code for the exact, unexpired device-link capsule. Keep
/// this as private as the QR. A direct-only invitation has no manual route.
pub fn manual_code(invite: &ConnectInvite) -> Result<String> {
    invite.require_service(SERVICE)?;
    invite.validate_at(now_ms()?)?;
    if invite.intent != InviteIntent::Login
        || invite.account_hint.is_some()
        || invite.authority_id != invite.endpoint_id
    {
        return Err(Error::InvalidFields);
    }
    if invite.relay_urls.is_empty() {
        return Err(Error::RelayNotAllowed);
    }
    // The canonical capsule includes the fresh 256-bit invitation secret.
    // Commit to every field, including both pins and the advertised routes.
    let capsule = Zeroizing::new(invite.to_bytes()?);
    let material = derive::<17>(&capsule, b"code", &[])?;
    let mut symbols = base32_encode(material.as_ref());
    symbols.truncate(SYMBOLS); // 26 complete Crockford digits = 130 bits.
    Ok(grouped(symbols))
}

/// Accept ASCII case, whitespace, hyphens and common Crockford transcription
/// aliases. Normalization alone neither verifies nor spends an invitation.
pub fn normalize_manual_code(input: &str) -> Result<String> {
    if input.len() > 64 || !input.is_ascii() {
        return Err(Error::InvalidCode);
    }
    let mut symbols = String::with_capacity(SYMBOLS + 4);
    for byte in input.bytes() {
        let symbol = match byte.to_ascii_uppercase() {
            b'-' => continue,
            b if b.is_ascii_whitespace() => continue,
            b'O' => b'0',
            b'I' | b'L' => b'1',
            b if b.is_ascii_alphanumeric() && b != b'U' => b,
            _ => return Err(Error::InvalidCode),
        };
        symbols.push(char::from(symbol));
    }
    if symbols.len() != SYMBOLS {
        return Err(Error::InvalidCode);
    }
    Ok(grouped(symbols))
}

fn listener_identity(code: &str) -> Result<DeviceIdentity> {
    DeviceIdentity::from_seed(*derive(code.as_bytes(), b"listener", &[])?)
}

fn proof(code: &str, connection: &PqcConnection) -> Result<Zeroizing<[u8; 32]>> {
    derive(code.as_bytes(), b"request\0", &connection.binding())
}

// Native device listeners also own IP transports. Never reuse or reconfigure
// their installation lease for this exchange. The client uses a fresh outer
// key while authenticating with the supplied device's inner PQ identity.
#[cfg(not(target_arch = "wasm32"))]
async fn relay_endpoint(
    identity: &DeviceIdentity,
    policy: RelayPolicy,
    listen: bool,
) -> Result<PqcEndpoint> {
    use super::super::{installation, tls};
    let (key, service, server_config) = if listen {
        (
            identity.iroh_secret()?,
            Some(MANUAL_SERVICE),
            Some(tls::server(identity, MANUAL_SERVICE)?),
        )
    } else {
        tls::provider()?;
        (iroh::SecretKey::generate(), None, None)
    };
    let lease = installation::acquire(key, &policy, None, true, service).await?;
    Ok(PqcEndpoint {
        endpoint: lease.endpoint(),
        lease,
        identity: identity.clone(),
        relay_policy: policy,
        service: service.map(str::to_owned),
        server_config,
    })
}

#[cfg(target_arch = "wasm32")]
async fn relay_endpoint(
    identity: &DeviceIdentity,
    policy: RelayPolicy,
    listen: bool,
) -> Result<PqcEndpoint> {
    if listen {
        PqcEndpoint::device_endpoint(identity, policy, Some(MANUAL_SERVICE)).await
    } else {
        PqcEndpoint::client_with_policy(identity, policy).await
    }
}

/// Fetch the original one-use invitation over the application's approved
/// relays. The caller still saves and claims it through the normal /2 flow.
pub async fn resolve_manual_code(
    code: &str,
    device: &DeviceIdentity,
    policy: RelayPolicy,
) -> Result<ConnectInvite> {
    let code = Zeroizing::new(normalize_manual_code(code)?);
    if policy.allowed.is_empty() {
        return Err(Error::RelayNotAllowed);
    }
    let listener = listener_identity(&code)?;
    let address = ServerAddress {
        endpoint_id: listener.listener_endpoint_id()?,
        server_certificate_sha256: listener.certificate_sha256(),
        service: MANUAL_SERVICE.to_owned(),
        relay_urls: policy.allowed.iter().cloned().collect(),
        direct_addresses: Vec::new(),
    };
    address.validate()?;
    timeout(Duration::from_secs(25), async {
        let endpoint = relay_endpoint(device, policy, false).await?;
        let result = fetch(&endpoint, &address, &code).await;
        let _ = timeout(Duration::from_secs(1), endpoint.close()).await;
        result
    })
    .await
    .map_err(|_| Error::Timeout)?
}

async fn fetch(
    endpoint: &PqcEndpoint,
    address: &ServerAddress,
    code: &str,
) -> Result<ConnectInvite> {
    let mut connection = endpoint.connect_server(address).await?;
    connection
        .send_frame(proof(code, &connection)?.as_ref())
        .await?;
    let capsule = Zeroizing::new(connection.receive_frame().await?);
    let invitation = ConnectInvite::from_bytes(&capsule)?;
    let actual = Zeroizing::new(manual_code(&invitation)?);
    if !bool::from(actual.as_bytes().ct_eq(code.as_bytes())) {
        return Err(Error::Authentication);
    }
    if !invitation
        .relay_urls
        .iter()
        .any(|url| endpoint.relay_policy.allowed.contains(url))
    {
        return Err(Error::RelayNotAllowed);
    }
    Ok(invitation)
}

impl Authority {
    pub(super) fn start_manual(self: &Arc<Self>, invitation: &ConnectInvite) {
        if !self.durable
            || Instant::now() >= self.deadline
            || !self
                .enrollment
                .lock()
                .is_ok_and(|state| *state == Enrollment::Open)
        {
            return;
        }
        // A restored snapshot cannot add relays to current application policy.
        let mut policy = self.route_policy.clone();
        policy
            .allowed
            .retain(|url| invitation.relay_urls.contains(url));
        if policy.allowed.is_empty() {
            return;
        }
        let Ok(mut worker) = self.manual_worker.lock() else {
            return;
        };
        let owner = Arc::downgrade(self);
        let deadline = self.deadline;
        let invitation = invitation.clone();
        *worker = Some(spawn(async move {
            // Neither key generation nor relay availability gates the QR.
            let remaining = deadline.saturating_duration_since(Instant::now());
            let _ = timeout(remaining, run(owner, invitation, policy)).await;
        }));
    }

    pub(super) fn stop_manual(&self) -> Option<JoinHandle<()>> {
        let worker = self.manual_worker.lock().ok()?.take()?;
        worker.abort();
        Some(worker)
    }
}

struct Rendezvous {
    owner: Weak<Authority>,
    expires_at: u64,
    code: Zeroizing<String>,
    capsule: Zeroizing<Vec<u8>>,
}

impl Rendezvous {
    async fn answer(&self, connection: &mut PqcConnection) -> Result<()> {
        let provided = Zeroizing::new(connection.receive_frame().await?);
        let expected = proof(&self.code, connection)?;
        if !bool::from(expected.as_slice().ct_eq(&provided)) {
            return Err(Error::Authentication);
        }
        // Recheck after the remote-controlled wait, including cancellation
        // and the initial durable snapshot, immediately before disclosure.
        let owner = self.owner.upgrade().ok_or(Error::Closed)?;
        {
            let state = owner.enrollment.lock().map_err(|_| Error::Closed)?;
            if *state != Enrollment::Open
                || owner.persisted_revision.load(Ordering::Acquire) == 0
                || owner
                    .manual_worker
                    .lock()
                    .map_err(|_| Error::Closed)?
                    .is_none()
            {
                return Err(Error::Closed);
            }
            if Instant::now() >= owner.deadline || now_ms()? >= self.expires_at {
                return Err(Error::Expired);
            }
        }
        connection.send_frame(&self.capsule).await
    }
}

async fn run(owner: Weak<Authority>, invitation: ConnectInvite, policy: RelayPolicy) -> Result<()> {
    let code = Zeroizing::new(manual_code(&invitation)?);
    let identity = listener_identity(&code)?;
    // A rapid restore can overlap the prior lease's asynchronous teardown.
    let endpoint = timeout(Duration::from_secs(5), async {
        loop {
            match relay_endpoint(&identity, policy.clone(), true).await {
                Err(Error::ServiceInUse | Error::Closed) => {
                    sleep_until(Instant::now() + Duration::from_millis(100)).await;
                }
                result => break result,
            }
        }
    })
    .await
    .map_err(|_| Error::Timeout)??;
    let rendezvous = Arc::new(Rendezvous {
        owner,
        expires_at: invitation.expires_at_unix_ms,
        code,
        capsule: Zeroizing::new(invitation.to_bytes()?),
    });
    let mut tasks = JoinSet::new();
    loop {
        let mut incoming = std::pin::pin!(endpoint.incoming());
        let incoming = std::future::poll_fn(|cx| {
            while let Poll::Ready(Some(_)) = tasks.poll_join_next(cx) {}
            incoming.as_mut().poll(cx)
        })
        .await?;
        if tasks.len() >= super::MAX_CONNECTIONS {
            incoming.refuse();
            continue;
        }
        let rendezvous = Arc::clone(&rendezvous);
        tasks.spawn(async move {
            let _ = timeout(REQUEST_TIMEOUT, async {
                if let Ok(mut connection) = incoming.authenticate().await
                    && rendezvous.answer(&mut connection).await.is_ok()
                {
                    // Allow the peer to read the response before closing QUIC.
                    let _ = timeout(Duration::from_secs(2), connection.close()).await;
                }
            })
            .await;
        });
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::super::{ClaimAction, ClaimState, DeviceLinkHost, IssuerSnapshot, claim};
    use super::*;
    use std::net::SocketAddr;

    fn bind() -> SocketAddr {
        ([127, 0, 0, 1], 0).into()
    }

    fn relays() -> Vec<String> {
        vec!["https://relay.invalid/".into()]
    }

    fn running(host: &DeviceLinkHost) -> bool {
        host.authority
            .manual_worker
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|task| !task.is_finished())
    }

    #[test]
    fn code_binds_the_saved_capsule_and_accepts_only_bounded_crockford_input() {
        // Independent HKDF-SHA256 vector for the canonical MC1 bytes. An
        // update must keep existing displayed codes resolvable on restore.
        let invite = ConnectInvite {
            authority_id: [1; 32],
            authority_generation: 1,
            authority_epoch: [2; 32],
            endpoint_id: [1; 32],
            server_certificate_sha256: [3; 32],
            invitation_id: [4; 32],
            secret: [5; 32],
            expires_at_unix_ms: 4_102_444_800_000,
            service: SERVICE.into(),
            intent: InviteIntent::Login,
            account_hint: None,
            relay_urls: relays(),
            direct_addresses: Vec::new(),
        };
        let original = manual_code(&invite).unwrap();
        assert_eq!(original, "Q8NAF-RZTWN-2XMQK-BTTTG-HVJVYW");
        let typed = original.to_ascii_lowercase().replace('-', " ");
        assert_eq!(normalize_manual_code(&typed).unwrap(), original);
        assert_eq!(
            normalize_manual_code(" oil01 23456 789ab cdefg hjkmnp ").unwrap(),
            "01101-23456-789AB-CDEFG-HJKMNP"
        );
        for invalid in [
            "12345678",
            "oil0123456789abcdefghjkmnu",
            "oil01-23456-789ab-cdefg-hjkmn!",
            &" ".repeat(65),
            &invite.to_code().unwrap(),
        ] {
            assert!(normalize_manual_code(invalid).is_err());
        }
        let mut changed = ConnectInvite::parse(&invite.to_code().unwrap()).unwrap();
        assert_eq!(manual_code(&changed).unwrap(), original);
        changed.secret[0] ^= 1;
        assert_ne!(manual_code(&changed).unwrap(), original);
        changed.secret = invite.secret;
        changed.server_certificate_sha256[0] ^= 1;
        assert_ne!(manual_code(&changed).unwrap(), original);
        changed.service = MANUAL_SERVICE.into();
        assert!(matches!(manual_code(&changed), Err(Error::ServiceMismatch)));
        changed.service = SERVICE.into();
        changed.expires_at_unix_ms = 1;
        assert!(matches!(manual_code(&changed), Err(Error::Expired)));
    }

    #[tokio::test]
    async fn only_durable_open_invitations_with_current_relay_approval_listen() {
        let issuer = DeviceIdentity::generate().unwrap();
        let host = DeviceLinkHost::issue(&issuer, bind(), relays())
            .await
            .unwrap();
        assert!(!running(&host));
        host.retire().await;
        let host = DeviceLinkHost::issue_durable_with_lifetime(&issuer, bind(), vec![], 60)
            .await
            .unwrap();
        assert!(!running(&host));
        assert!(matches!(
            manual_code(host.invitation()),
            Err(Error::RelayNotAllowed)
        ));
        host.retire().await;
        let mut saved = DeviceLinkHost::local_invitation(&issuer, relays(), 60).unwrap();
        let code = manual_code(&saved.invitation).unwrap();
        assert!(matches!(
            resolve_manual_code(&code, &issuer, RelayPolicy::direct_only()).await,
            Err(Error::RelayNotAllowed)
        ));
        let host = DeviceLinkHost::restore(
            &issuer,
            bind(),
            vec!["https://different.invalid/".into()],
            saved.clone(),
        )
        .await
        .unwrap();
        assert!(!running(&host));
        host.retire().await;
        let host = DeviceLinkHost::restore(&issuer, bind(), relays(), saved.clone())
            .await
            .unwrap();
        assert!(running(&host));
        let handle = host
            .authority
            .manual_worker
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .abort_handle();
        drop(host);
        timeout(Duration::from_secs(2), async {
            while !handle.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        saved.invitation.expires_at_unix_ms = now_ms().unwrap() + 250;
        let host = DeviceLinkHost::restore(&issuer, bind(), relays(), saved)
            .await
            .unwrap();
        timeout(Duration::from_secs(2), async {
            while running(&host) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let expired = host.snapshot().unwrap();
        host.retire().await;
        let host = DeviceLinkHost::restore(&issuer, bind(), relays(), expired)
            .await
            .unwrap();
        assert!(!running(&host));
        host.retire().await;
    }

    async fn prepare(
        host: &DeviceLinkHost,
        invitation: &ConnectInvite,
        receiver: &DeviceIdentity,
        policy: RelayPolicy,
    ) -> IssuerSnapshot {
        let (result, saved) = tokio::join!(
            claim(invitation, receiver, policy, [1; 16], ClaimAction::Prepare),
            async {
                timeout(Duration::from_secs(24), async {
                    while host.snapshot().unwrap().revision == 1 {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                })
                .await
                .unwrap();
                assert!(!running(host));
                let snapshot = host.snapshot().unwrap();
                host.persisted(&snapshot).unwrap();
                snapshot
            }
        );
        assert_eq!(result.unwrap().0, ClaimState::Prepared);
        saved
    }

    #[tokio::test]
    async fn prepare_retires_lookup_even_before_the_receipt_and_across_restore() {
        let issuer = DeviceIdentity::generate().unwrap();
        let receiver = DeviceIdentity::generate().unwrap();
        let host = DeviceLinkHost::issue_durable_with_lifetime(&issuer, bind(), relays(), 60)
            .await
            .unwrap();
        host.persisted(&host.snapshot().unwrap()).unwrap();
        assert!(running(&host));
        let saved = prepare(
            &host,
            host.invitation(),
            &receiver,
            RelayPolicy::direct_only(),
        )
        .await;
        host.retire().await;
        let host = DeviceLinkHost::restore(&issuer, bind(), relays(), saved)
            .await
            .unwrap();
        assert!(!running(&host));
        host.retire().await;
    }

    #[tokio::test]
    async fn disclosure_requires_durability_and_a_fresh_proof_inside_pinned_tls() {
        let issuer = DeviceIdentity::generate().unwrap();
        let receiver = DeviceIdentity::generate().unwrap();
        let host = DeviceLinkHost::issue_durable_with_lifetime(&issuer, bind(), relays(), 60)
            .await
            .unwrap();
        let invitation = host.invitation();
        let code = manual_code(invitation).unwrap();
        // Exercise the real PQ framing offline. Use a different outer key so
        // the test socket cannot conflict with the automatic relay listener.
        let identity = listener_identity(&code).unwrap();
        let server = PqcEndpoint::bind_server_with_key(
            &identity,
            bind(),
            vec![],
            MANUAL_SERVICE,
            iroh::SecretKey::generate(),
        )
        .await
        .unwrap();
        let address = server.server_address().unwrap();
        let client =
            PqcEndpoint::client_with_policy(&receiver, RelayPolicy::allowlist(relays()).unwrap())
                .await
                .unwrap();
        let mut rendezvous = Rendezvous {
            owner: Arc::downgrade(&host.authority),
            expires_at: invitation.expires_at_unix_ms,
            code: Zeroizing::new(code.clone()),
            capsule: Zeroizing::new(invitation.to_bytes().unwrap()),
        };
        let connect = || async {
            let (client, server) = tokio::join!(client.connect_server(&address), server.accept());
            (client.unwrap(), server.unwrap())
        };
        let (mut requester, mut provider) = connect().await;
        let stale = proof(&code, &requester).unwrap();
        requester.send_frame(stale.as_ref()).await.unwrap();
        assert!(matches!(
            rendezvous.answer(&mut provider).await,
            Err(Error::Closed)
        ));
        provider.abort();
        assert!(requester.receive_frame().await.is_err());

        host.persisted(&host.snapshot().unwrap()).unwrap();
        let (mut requester, mut provider) = connect().await;
        requester.send_frame(stale.as_ref()).await.unwrap();
        assert!(matches!(
            rendezvous.answer(&mut provider).await,
            Err(Error::Authentication)
        ));
        provider.abort();
        assert!(requester.receive_frame().await.is_err());

        for substitute in [false, true] {
            if substitute {
                let mut changed = invitation.clone();
                changed.secret[0] ^= 1;
                rendezvous.capsule = Zeroizing::new(changed.to_bytes().unwrap());
            }
            let (result, ()) = tokio::join!(fetch(&client, &address, &code), async {
                let mut provider = server.accept().await.unwrap();
                rendezvous.answer(&mut provider).await.unwrap();
                provider.close().await;
            });
            if substitute {
                assert!(matches!(result, Err(Error::Authentication)));
            } else {
                assert_eq!(&result.unwrap(), invitation);
            }
        }

        let (mut requester, mut provider) = connect().await;
        requester
            .send_frame(proof(&code, &requester).unwrap().as_ref())
            .await
            .unwrap();
        host.seal(None).unwrap();
        assert!(!running(&host));
        assert!(matches!(
            rendezvous.answer(&mut provider).await,
            Err(Error::Closed)
        ));
        provider.abort();
        assert!(requester.receive_frame().await.is_err());
        client.close().await;
        server.close().await;
        host.retire().await;
    }

    #[tokio::test]
    #[ignore = "requires the approved public Bluefin relays"]
    async fn live_manual_code_resolves_the_saved_relay_only_invitation() {
        let approved = [
            "https://use1-1.relay.n0.iroh.link./",
            "https://usw1-1.relay.n0.iroh.link./",
        ];
        let relays: Vec<String> = serde_json::from_str(
            &std::env::var("BLUEFIN_MESH_PROBE_APPROVED_RELAYS")
                .expect("explicit approved relay policy"),
        )
        .unwrap();
        assert!(!relays.is_empty() && relays.iter().all(|url| approved.contains(&url.as_str())));
        let issuer = DeviceIdentity::generate().unwrap();
        let receiver = DeviceIdentity::generate().unwrap();
        let policy = RelayPolicy::allowlist(relays.clone()).unwrap();
        let saved = DeviceLinkHost::local_invitation(&issuer, relays.clone(), 120).unwrap();
        let code = manual_code(&saved.invitation).unwrap();
        assert!(saved.invitation.direct_addresses.is_empty());
        let host = DeviceLinkHost::restore(&issuer, bind(), relays, saved)
            .await
            .unwrap();
        // Keep the normal receiver installation live throughout lookup.
        let client = PqcEndpoint::client_with_policy(&receiver, policy.clone())
            .await
            .unwrap();
        let resolved = resolve_manual_code(&code.to_ascii_lowercase(), &receiver, policy.clone())
            .await
            .unwrap();
        assert_eq!(&resolved, host.invitation());
        assert_eq!(host.snapshot().unwrap().revision, 1);
        prepare(&host, &resolved, &receiver, policy).await;
        client.close().await;
        host.retire().await;
    }
}

#[path = "device_link_match.rs"]
pub mod web_match;
