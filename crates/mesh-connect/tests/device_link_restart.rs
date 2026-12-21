#![cfg(feature = "native")]
use mesh_connect::{
    device_link::IssuerSnapshot,
    device_link_journal::Profile,
    native::{
        DeviceIdentity, RelayPolicy,
        device_link::{ClaimAction, ClaimState, DeviceLinkHost, claim},
    },
};
use std::time::Duration;

async fn changed(host: &DeviceLinkHost, revision: u64) -> IssuerSnapshot {
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let snapshot = host.snapshot().unwrap();
            if snapshot.revision > revision {
                return snapshot;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a live claim should prepare its durable transition")
}
fn protected_round_trip(snapshot: &IssuerSnapshot) -> IssuerSnapshot {
    // Platform tests exercise encryption/CAS. This boundary proves that only
    // serialized committed state, rather than the old process, is necessary.
    serde_json::from_slice(&serde_json::to_vec(snapshot).unwrap()).unwrap()
}
fn commit(host: &DeviceLinkHost) -> IssuerSnapshot {
    let saved = protected_round_trip(&host.snapshot().unwrap());
    host.persisted(&saved).unwrap();
    saved
}

// An exact replay may learn a new authenticated route when the receiver opens
// another endpoint. The production issuer has an independent persistence pump;
// mirror that pump without releasing any receipt before its checkpoint commits.
async fn replay_and_commit(
    host: &DeviceLinkHost,
    invitation: &mesh_connect::ConnectInvite,
    receiver: &DeviceIdentity,
    request: [u8; 16],
    action: ClaimAction,
) -> ClaimState {
    let operation = claim(
        invitation,
        receiver,
        RelayPolicy::direct_only(),
        request,
        action,
    );
    tokio::pin!(operation);
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            tokio::select! {
                result=&mut operation => return result.unwrap().0,
                _=tokio::time::sleep(Duration::from_millis(10)) => {commit(host);}
            }
        }
    })
    .await
    .expect("an exact replay must finish after its changed route is saved")
}

#[tokio::test]
async fn exact_issuer_restarts_after_durable_cas_before_prepare_and_final_ack_receipts() {
    tokio::time::timeout(Duration::from_secs(55), async {
        let issuer = DeviceIdentity::generate().unwrap();
        let receiver = DeviceIdentity::generate().unwrap();
        let outsider = DeviceIdentity::generate().unwrap();
        let bind = "127.0.0.1:0".parse().unwrap();
        let host = DeviceLinkHost::issue_durable_with_lifetime(&issuer, bind, vec![], 120)
            .await
            .unwrap();
        let initial = commit(&host);
        let original = host.invitation().clone();
        let request = [71; 16];
        let invite = original.clone();
        let device = receiver.clone();
        let prepare = tokio::spawn(async move {
            claim(
                &invite,
                &device,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Prepare,
            )
            .await
        });
        let prepared = changed(&host, initial.revision).await;
        assert!(
            !prepare.is_finished(),
            "a reservation receipt must not precede its journal commit"
        );
        assert!(matches!(
            host.persisted(&initial),
            Err(mesh_connect::Error::InvalidMessage)
        ));
        assert!(
            !prepare.is_finished(),
            "a stale journal cannot release a newer reservation"
        );
        let saved = protected_round_trip(&prepared);
        prepare.abort();
        let _ = prepare.await;
        host.retire().await;
        // Simulate issuer process death after CAS but before persisted() or a
        // network receipt. Neither request ID nor invitation secret is replaced.
        let host = DeviceLinkHost::restore(&issuer, bind, vec![], saved)
            .await
            .unwrap();
        assert_eq!(host.invitation(), &original);
        assert_eq!(
            claim(
                &original,
                &receiver,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Prepare
            )
            .await
            .unwrap()
            .0,
            ClaimState::Prepared
        );
        assert!(
            claim(
                &original,
                &outsider,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Prepare
            )
            .await
            .is_err()
        );
        assert!(
            claim(
                &original,
                &receiver,
                RelayPolicy::direct_only(),
                [72; 16],
                ClaimAction::Prepare
            )
            .await
            .is_err()
        );

        let revision = host.snapshot().unwrap().revision;
        let invite = original.clone();
        let device = receiver.clone();
        let confirming = tokio::spawn(async move {
            claim(
                &invite,
                &device,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Confirm,
            )
            .await
        });
        changed(&host, revision).await;
        assert!(!confirming.is_finished());
        commit(&host);
        assert_eq!(confirming.await.unwrap().unwrap().0, ClaimState::Pending);
        let peer = host.seal(None).unwrap().peer.unwrap();
        commit(&host);
        // The issuer commits the peer before declaring it saved to the state
        // machine, exactly as the production protected-profile adapters do.
        let mut profile = Profile::new(*issuer.export_seed());
        profile.issue = Some([73; 16]);
        profile.remember(peer).unwrap();
        profile.issuer_state = Some(host.snapshot().unwrap());
        profile.validate().unwrap();
        host.seal(Some(peer)).unwrap();
        commit(&host);
        assert_eq!(
            replay_and_commit(&host, &original, &receiver, request, ClaimAction::Confirm).await,
            ClaimState::Confirmed
        );

        let revision = host.snapshot().unwrap().revision;
        let invite = original.clone();
        let device = receiver.clone();
        let acknowledging = tokio::spawn(async move {
            claim(
                &invite,
                &device,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Acknowledge,
            )
            .await
        });
        let delivered = changed(&host, revision).await;
        assert!(!acknowledging.is_finished());
        assert!(
            !host.status().unwrap().replaceable,
            "uncommitted final delivery cannot be forgotten"
        );
        let saved = protected_round_trip(&delivered);
        acknowledging.abort();
        let _ = acknowledging.await;
        host.retire().await;
        let host = DeviceLinkHost::restore(&issuer, bind, vec![], saved)
            .await
            .unwrap();
        assert_eq!(host.invitation(), &original);
        assert_eq!(host.status().unwrap().peer, Some(peer));
        assert!(host.status().unwrap().replaceable);
        assert_eq!(
            replay_and_commit(
                &host,
                &original,
                &receiver,
                request,
                ClaimAction::Acknowledge
            )
            .await,
            ClaimState::Confirmed
        );
        host.retire().await;
    })
    .await
    .expect("issuer restart and exact replay must remain bounded");
}

#[tokio::test]
async fn a_saved_issuer_snapshot_cannot_rehost_under_another_pairing_identity() {
    let identity = DeviceIdentity::generate().unwrap();
    let different = DeviceIdentity::generate().unwrap();
    let host = DeviceLinkHost::issue_durable_with_lifetime(
        &identity,
        "127.0.0.1:0".parse().unwrap(),
        vec![],
        60,
    )
    .await
    .unwrap();
    let snapshot = commit(&host);
    host.retire().await;
    assert!(
        DeviceLinkHost::restore(&different, "127.0.0.1:0".parse().unwrap(), vec![], snapshot)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn confirmed_issuer_restarts_and_delivers_after_the_displayed_code_expired() {
    tokio::time::timeout(Duration::from_secs(30), async {
        let issuer = DeviceIdentity::from_seed([81; 32]).unwrap();
        let receiver = DeviceIdentity::from_seed([82; 32]).unwrap();
        let bind = "127.0.0.1:0".parse().unwrap();
        let host = DeviceLinkHost::issue_durable_with_lifetime(&issuer, bind, vec![], 60)
            .await
            .unwrap();
        commit(&host);
        let original = host.invitation().clone();
        let request = [83; 16];
        assert_eq!(
            replay_and_commit(&host, &original, &receiver, request, ClaimAction::Prepare).await,
            ClaimState::Prepared
        );
        assert_eq!(
            replay_and_commit(&host, &original, &receiver, request, ClaimAction::Confirm).await,
            ClaimState::Pending
        );
        let peer = host.seal(None).unwrap().peer.unwrap();
        commit(&host);
        host.seal(Some(peer)).unwrap();
        let mut saved = commit(&host);
        host.retire().await;
        // Advance the persisted display deadline instead of sleeping for a day.
        saved.invitation.expires_at_unix_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
            - 1_000;
        let expired = saved.invitation.clone();
        let host = DeviceLinkHost::restore(&issuer, bind, vec![], protected_round_trip(&saved))
            .await
            .unwrap();
        assert!(
            !host.status().unwrap().replaceable,
            "a short display deadline cannot discard a saved final receipt"
        );
        assert_eq!(
            replay_and_commit(&host, &expired, &receiver, request, ClaimAction::Confirm).await,
            ClaimState::Confirmed
        );
        assert!(
            claim(
                &expired,
                &receiver,
                RelayPolicy::direct_only(),
                [84; 16],
                ClaimAction::Confirm
            )
            .await
            .is_err()
        );
        assert_eq!(
            replay_and_commit(
                &host,
                &expired,
                &receiver,
                request,
                ClaimAction::Acknowledge
            )
            .await,
            ClaimState::Confirmed
        );
        host.retire().await;
    })
    .await
    .expect("retained receipt delivery must finish without another pairing");
}

#[tokio::test]
async fn committed_final_ack_remains_live_until_its_receipt_is_delivered() {
    let issuer = DeviceIdentity::generate().unwrap();
    let receiver = DeviceIdentity::generate().unwrap();
    let host = DeviceLinkHost::issue_durable_with_lifetime(
        &issuer,
        "127.0.0.1:0".parse().unwrap(),
        vec![],
        120,
    )
    .await
    .unwrap();
    commit(&host);
    let invitation = host.invitation().clone();
    let request = [89; 16];
    assert_eq!(
        replay_and_commit(&host, &invitation, &receiver, request, ClaimAction::Prepare).await,
        ClaimState::Prepared
    );
    assert_eq!(
        replay_and_commit(&host, &invitation, &receiver, request, ClaimAction::Confirm).await,
        ClaimState::Pending
    );
    let peer = host.seal(None).unwrap().peer.unwrap();
    commit(&host);
    host.seal(Some(peer)).unwrap();
    let snapshot = commit(&host);
    let acknowledging = tokio::spawn(async move {
        claim(
            &invitation,
            &receiver,
            RelayPolicy::direct_only(),
            request,
            ClaimAction::Acknowledge,
        )
        .await
    });
    changed(&host, snapshot.revision).await;
    commit(&host);
    assert!(
        !host.status().unwrap().replaceable,
        "persisting Delivered must not retire the handler still sending that receipt"
    );
    assert_eq!(
        acknowledging.await.unwrap().unwrap().0,
        ClaimState::Confirmed
    );
    tokio::time::timeout(Duration::from_secs(3), async {
        while !host.status().unwrap().replaceable {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a read receipt permits normal issuer retirement");
    host.retire().await;
}

#[tokio::test]
async fn a_saved_device_can_finish_while_the_next_invitation_is_open() {
    let issuer = DeviceIdentity::generate().unwrap();
    let first = DeviceIdentity::generate().unwrap();
    let second = DeviceIdentity::generate().unwrap();
    let bind = "127.0.0.1:0".parse().unwrap();
    let host = DeviceLinkHost::issue_durable_with_lifetime(&issuer, bind, vec![], 120)
        .await
        .unwrap();
    let original = commit(&host).invitation;
    assert!(host.next_invitation(120).is_err());
    let request = [72; 16];
    replay_and_commit(&host, &original, &first, request, ClaimAction::Prepare).await;
    replay_and_commit(&host, &original, &first, request, ClaimAction::Confirm).await;
    let peer = host.seal(None).unwrap().peer.unwrap();
    commit(&host);
    assert!(host.next_invitation(120).is_err());
    host.seal(Some(peer)).unwrap();
    commit(&host);
    let next = protected_round_trip(&host.next_invitation(120).unwrap());
    assert!(host.can_resume_next(&next).unwrap());
    assert_ne!(next.invitation.invitation_id, original.invitation_id);
    host.retire().await;
    let host = DeviceLinkHost::restore(&issuer, bind, vec![], next.clone())
        .await
        .unwrap();
    assert!(host.serving_receipts());
    for (device, id, action) in [
        (&first, request, ClaimAction::Prepare),
        (&second, request, ClaimAction::Confirm),
        (&first, [73; 16], ClaimAction::Acknowledge),
    ] {
        assert!(
            claim(&original, device, RelayPolicy::direct_only(), id, action)
                .await
                .is_err()
        );
    }
    for action in [ClaimAction::Confirm, ClaimAction::Acknowledge] {
        assert_eq!(
            replay_and_commit(&host, &original, &first, request, action).await,
            ClaimState::Confirmed
        );
    }
    assert_eq!(commit(&host).revision, 1);
    assert_eq!(
        replay_and_commit(
            &host,
            &next.invitation,
            &second,
            [73; 16],
            ClaimAction::Prepare
        )
        .await,
        ClaimState::Prepared
    );
    host.retire().await;
}
