#![cfg(feature = "native")]
//! Regression: a single reciprocal pairing carries a separate enrollment key
//! and a pinned direct NAS route, without copying an existing account session.
use mesh_connect::{ServerAddress, device_link::Peer,
    library_link::{LibraryRoute, Registration, normalize_short_code},
    native::{DeviceIdentity, RelayPolicy,
        device_link::{ClaimAction, ClaimState, DeviceLinkHost, claim},
        library_link::{LibraryLinkHost, exchange}}};
use sha2::{Digest, Sha256};
use std::time::Duration;

fn peer(identity: &DeviceIdentity) -> Peer {
    Peer {endpoint_id:identity.listener_endpoint_id().unwrap(),certificate_sha256:identity.certificate_sha256()}
}
fn hex(value: &[u8]) -> String {value.iter().map(|b| format!("{b:02x}")).collect()}
fn route() -> LibraryRoute {
    LibraryRoute::new(ServerAddress {endpoint_id:[61;32],server_certificate_sha256:[62;32],
        service:"bluefin/connect/1".to_owned(),relay_urls:vec![],direct_addresses:vec!["127.0.0.1:41001".parse().unwrap()]},
        "library-account".to_owned(),"Library".to_owned()).unwrap()
}

#[tokio::test]
async fn one_reciprocal_pair_hands_off_pinned_library_and_distinct_enrollment_key() {
    tokio::time::timeout(Duration::from_secs(45),async {
        let authorizer = DeviceIdentity::generate().unwrap();
        let receiver_pair = DeviceIdentity::generate().unwrap();
        let receiver_account = DeviceIdentity::generate().unwrap();
        assert_ne!(receiver_pair.public_key(),receiver_account.public_key());
        let pairing = DeviceLinkHost::issue(&authorizer,"127.0.0.1:0".parse().unwrap(),vec![]).await.unwrap();
        let invitation = pairing.invitation().clone();
        let request = [63;16];
        assert_eq!(claim(&invitation,&receiver_pair,RelayPolicy::direct_only(),request,ClaimAction::Prepare).await.unwrap().0,ClaimState::Prepared);
        assert_eq!(claim(&invitation,&receiver_pair,RelayPolicy::direct_only(),request,ClaimAction::Confirm).await.unwrap().0,ClaimState::Pending);
        let saved_receiver = pairing.seal(None).unwrap().peer.unwrap();
        assert_eq!(saved_receiver,peer(&receiver_pair));
        pairing.seal(Some(saved_receiver)).unwrap();
        let (state,saved_authorizer) = claim(&invitation,&receiver_pair,RelayPolicy::direct_only(),request,ClaimAction::Confirm).await.unwrap();
        assert_eq!(state,ClaimState::Confirmed);
        assert_eq!(saved_authorizer,peer(&authorizer));
        claim(&invitation,&receiver_pair,RelayPolicy::direct_only(),request,ClaimAction::Acknowledge).await.unwrap();
        let library = route();
        let host = LibraryLinkHost::start(&authorizer,"127.0.0.1:0".parse().unwrap(),vec![],vec![saved_receiver],vec![library.clone()]).await.unwrap();
        assert_eq!(host.address().endpoint_id,invitation.endpoint_id);
        // Closing the original QR is independent of the authenticated handoff.
        pairing.retire().await;
        let first = exchange(&receiver_pair,&receiver_account,RelayPolicy::direct_only(),saved_authorizer,
            host.address().clone(),vec![]).await.unwrap();
        assert_eq!(first.routes.len(),1);
        assert_eq!(first.routes[0].route_id,library.route_id);
        assert_eq!(first.routes[0].server_address,library.server_address);
        // This journal record is the exact NAS registration saved before notify.
        let registration = Registration {route_id:library.route_id.clone(),request_id:hex(&[64;32]),registration_id:hex(&[65;32])};
        let persisted = serde_json::to_vec(&registration).unwrap();
        let restored: Registration = serde_json::from_slice(&persisted).unwrap();
        for _ in 0..2 {
            let reply = exchange(&receiver_pair,&receiver_account,RelayPolicy::direct_only(),saved_authorizer,
                host.address().clone(),vec![restored.clone()]).await.unwrap();
            assert_eq!(reply.acknowledged,vec![registration.registration_id.clone()]);
        }
        let notices = host.notices().unwrap();
        assert_eq!(notices.len(),1,"exact retransmission must not duplicate approval work");
        assert_eq!(notices[0].peer,saved_receiver);
        assert_eq!(notices[0].recipient_fingerprint,hex(&Sha256::digest(receiver_account.public_key())));
        assert_ne!(notices[0].recipient_fingerprint,hex(&Sha256::digest(receiver_pair.public_key())));
        assert_eq!(notices[0].route.server_address,library.server_address);
        // Persisted notice is sufficient for NAS approval after its UI closes.
        let saved = serde_json::to_vec(&notices).unwrap();
        host.acknowledge(&[registration.registration_id.clone()]).unwrap();
        assert!(host.notices().unwrap().is_empty());
        exchange(&receiver_pair,&receiver_account,RelayPolicy::direct_only(),saved_authorizer,
            host.address().clone(),vec![registration]).await.unwrap();
        assert!(host.notices().unwrap().is_empty(),"acknowledged delivery must not rerun approval");
        host.retire().await;
        assert!(!saved.is_empty());
    }).await.expect("pairing and library handoff must remain bounded");
}

#[tokio::test]
async fn a_forwarded_route_does_not_authorize_an_unpaired_peer_or_different_certificate() {
    tokio::time::timeout(Duration::from_secs(20),async {
        let owner = DeviceIdentity::generate().unwrap();
        let admitted = DeviceIdentity::generate().unwrap();
        let outsider = DeviceIdentity::generate().unwrap();
        let account = DeviceIdentity::generate().unwrap();
        let host = LibraryLinkHost::start(&owner,"127.0.0.1:0".parse().unwrap(),vec![],vec![peer(&admitted)],vec![route()]).await.unwrap();
        assert!(exchange(&outsider,&account,RelayPolicy::direct_only(),peer(&owner),host.address().clone(),vec![]).await.is_err());
        let mut wrong_pin = peer(&owner);
        wrong_pin.certificate_sha256 = [66;32];
        assert!(exchange(&admitted,&account,RelayPolicy::direct_only(),wrong_pin,host.address().clone(),vec![]).await.is_err());
        assert!(host.notices().unwrap().is_empty());
        host.configure(vec![],vec![route()]).unwrap();
        assert!(exchange(&admitted,&account,RelayPolicy::direct_only(),peer(&owner),host.address().clone(),vec![]).await.is_err());
        host.retire().await;
    }).await.expect("unpaired transport is refused before a long handshake");
}

#[test]
fn route_and_short_code_validation_preserve_account_and_pin_binding() {
    let library = route();
    let mut changed = library.clone();
    changed.user_id = "another-account".to_owned();
    assert!(changed.validate().is_err());
    let mut changed = library.clone();
    changed.server_address.server_certificate_sha256 = [67;32];
    assert!(changed.validate().is_err());
    let mut moved = library;
    moved.server_address.direct_addresses = vec!["127.0.0.1:41002".parse().unwrap()];
    assert!(moved.validate().is_ok(),"route hints may change without replacing original pins");
    assert_eq!(normalize_short_code("abcd-efgh").unwrap(),"ABCDEFGH");
    assert_eq!(normalize_short_code(" 0o1l-2345 ").unwrap(),"00112345");
    for invalid in ["", "ABCDEFG", "ABCDEFGHI", "ABCD-EFGU", "ＡBCD-EFGH"] {
        assert!(normalize_short_code(invalid).is_err());
    }
}
