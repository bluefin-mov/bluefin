use super::*;
use mesh_connect::{
    account::{
        authority::{Action, Request},
        vault::VaultKey,
    },
    resource_grant::{Grant, Liveness, Scope, Subject},
};
use tokio::time::{Duration, timeout};

#[tokio::test]
async fn first_party_owner_streams_exact_host_and_retires_with_live_policy() {
    let dir = std::env::temp_dir().join(format!(
        "bf-personal-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let host_key = DeviceIdentity::generate().unwrap();
    let view_key = DeviceIdentity::generate().unwrap();
    let (mut host_ledger, _) =
        Ledger::create(&dir.join("host"), VaultKey::generate().unwrap(), &host_key).unwrap();
    let member = DeviceIdentity::generate().unwrap();
    let request = Request::prepare(
        host_ledger.checkpoint().head,
        &member,
        &view_key,
        Role::Personal,
    )
    .unwrap();
    let change = host_ledger
        .approve(Action::Enroll(Box::new(request)))
        .unwrap();
    let current = host_ledger.commit(&change).unwrap();
    let view_ledger = Ledger::join(
        &dir.join("view"),
        VaultKey::generate().unwrap(),
        member,
        &view_key,
        current,
        host_ledger.public_root(),
        (1..=2).map(|i| host_ledger.change(i)),
    )
    .unwrap();
    let host_ledger = Arc::new(host_ledger);
    let view_ledger = Arc::new(view_ledger);
    let hp = host_key.listener_endpoint_id().unwrap();
    let vp = view_key.listener_endpoint_id().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let grant = Grant {
        id: [3; 32],
        issuer: Subject {
            account: current.account,
            endpoint: hp,
        },
        subject: Subject {
            account: current.account,
            endpoint: vp,
        },
        resource: hp,
        generation: 1,
        scope: Scope::RemoteView,
        not_before_ms: now - 1,
        expires_ms: now + 60000,
    };
    let policy = || Policy {
        current,
        grants: vec![(grant, Liveness::Active { generation: 1 })],
    };
    let (publisher, receiver) = tokio::sync::watch::channel(policy());
    assert!(
        Owner::personal(
            DeviceIdentity::generate().unwrap(),
            host_ledger.clone(),
            receiver.clone()
        )
        .is_err()
    );
    let mut stale = policy();
    stale.current.head[0] ^= 1;
    let (_, bad) = tokio::sync::watch::channel(stale);
    assert!(Owner::personal(host_key.clone(), host_ledger.clone(), bad).is_err());
    let (changed, unread) = tokio::sync::watch::channel(policy());
    changed.send(policy()).unwrap();
    assert!(Owner::personal(host_key.clone(), host_ledger.clone(), unread).is_err());
    let h = Owner::personal(host_key, host_ledger, receiver.clone()).unwrap();
    let v = Owner::personal(view_key, view_ledger, receiver).unwrap();
    assert!(h.saved_share_key(v.pin().unwrap(), true).is_err());
    assert!(h.proof(b"anything").is_none());
    let host = Call::default();
    let viewer = Call::default();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let frames = std::sync::atomic::AtomicUsize::new(0);
    let hosting = host.host_with(
        &h,
        v.pin().unwrap(),
        vec![],
        60,
        |route| {
            let _ = tx.send(route);
        },
        |_| {
            assert_eq!(host.permissions(), Permissions::default());
            assert!(host.submit(super::tests::keyframe()));
        },
        Services::new(Permissions::new(3).unwrap(), |_, _| {
            panic!("audio was not granted")
        }),
    );
    let viewing = async {
        viewer
            .view_with(
                &v,
                rx.await.unwrap(),
                vec![],
                |_| {},
                |_, _| {
                    assert_eq!(frames.fetch_add(1, Ordering::AcqRel), 0);
                    let mut retired = policy();
                    retired.grants[0].1 = Liveness::Revoked;
                    publisher.send(retired).unwrap();
                    // Restoring the old policy cannot revive this call.
                    publisher.send(policy()).unwrap();
                    true
                },
                Services::new(Permissions::new(3).unwrap(), |_, _| {
                    panic!("audio was not granted")
                }),
            )
            .await
    };
    timeout(Duration::from_secs(15), async {
        let _ = tokio::join!(hosting, viewing);
    })
    .await
    .expect("grant withdrawal must retire the native stream");
    assert_eq!(frames.load(Ordering::Acquire), 1);
    assert!(host.ended() && viewer.ended());
    assert!(!host.submit(super::tests::keyframe()));
    let Authority::Personal { ledger: hl, .. } = &h.authority else {
        unreachable!()
    };
    let Authority::Personal { ledger: vl, .. } = &v.authority else {
        unreachable!()
    };
    for case in 0..4 {
        let mut denied = policy();
        match case {
            0 => denied.grants[0].0.resource = [7; 32],
            1 => denied.grants[0].0.subject.endpoint = [7; 32],
            2 => denied.grants[0].1 = Liveness::Revoked,
            _ => denied.grants[0].0.scope = Scope::RemoteInput,
        }
        let (_deny_tx, deny_rx) = tokio::sync::watch::channel(denied);
        let a = Owner::personal(h.device.clone(), hl.clone(), deny_rx.clone()).unwrap();
        let b = Owner::personal(v.device.clone(), vl.clone(), deny_rx).unwrap();
        let host = Call::default();
        let viewer = Call::default();
        let (send, recv) = tokio::sync::oneshot::channel();
        let hosting = host.host(
            &a,
            b.pin().unwrap(),
            vec![],
            60,
            |r| {
                let _ = send.send(r);
            },
            |_| panic!("unapproved host connected"),
        );
        let viewing = async {
            viewer
                .view(
                    &b,
                    recv.await.unwrap(),
                    vec![],
                    |_| panic!("unapproved viewer connected"),
                    |_, _| panic!("unapproved frame"),
                )
                .await
        };
        let (a, b) = timeout(Duration::from_secs(15), async {
            tokio::join!(hosting, viewing)
        })
        .await
        .unwrap();
        assert!(
            a.is_err() && b.is_err(),
            "wrong host, subject, revoked grant or input-only scope must refuse"
        );
    }
    drop((h, v));
    std::fs::remove_dir_all(dir).unwrap();
}
