use age::secrecy::ExposeSecret;
use mesh_connect::{
    account::{
        authority::{
            Action, Recovery, Request, Role, ledger::Ledger, personal_bootstrap::Bootstrap,
        },
        vault::VaultKey,
    },
    device_link::Peer,
    device_link_journal::Profile,
    native::DeviceIdentity,
};
use zeroize::Zeroizing;

#[test]
fn paired_profile_keeps_one_account_through_replacement() -> mesh_connect::Result<()> {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let pending = dir.join("pending-bootstrap.sealed");
    let db = dir.join("membership.redb");
    let key = VaultKey::generate()?;
    let wrapping = || VaultKey::from_bytes(Zeroizing::new(*key.for_storage()));

    let host = DeviceIdentity::generate()?;
    let viewer = DeviceIdentity::generate()?;
    let mut profile = Profile::new(*host.export_seed());
    let pin = Peer {
        endpoint_id: viewer.listener_endpoint_id()?,
        certificate_sha256: viewer.certificate_sha256(),
    };
    profile.remember(pin).unwrap();
    let saved = Zeroizing::new(serde_json::to_vec(&profile).unwrap());
    drop(profile);

    // The native owner exports recovery, then reopens setup from the saved installation.
    let mut backup = None;
    drop(Bootstrap::create(
        &pending,
        &key,
        host,
        |details, archive, credential| {
            backup = Some((
                details,
                Recovery {
                    archive: archive.to_vec(),
                    credential: credential.to_owned().into(),
                },
            ));
            Ok(())
        },
    )?);
    let (first, kit) = backup.unwrap();
    let profile: Profile = serde_json::from_slice(&saved).unwrap();
    profile.validate().unwrap();
    assert_eq!(profile.peers, [pin]);
    let host = DeviceIdentity::from_seed(profile.seed)?;
    let setup = Bootstrap::reopen(
        &pending,
        &key,
        host.clone(),
        first.current,
        &kit.archive,
        kit.credential.expose_secret(),
    )?;
    assert!(setup.details()? == first);
    let check = |tip| {
        assert!(tip == first.current);
        Ok(())
    };
    let initial = setup.commit(&db, wrapping()?, |tip, _| check(tip), check)?;
    let mut owner = Ledger::open(&db, wrapping()?, initial, &host)?;
    assert_eq!(owner.device_id()?, first.member);
    assert!(owner.account().active_role(&first.member) == Some(Role::Administrator));
    assert!(!owner.account().personal_endpoint(pin.endpoint_id));

    // Only the signed enrollment transfers membership to the pinned installation.
    let member = DeviceIdentity::generate()?;
    let request = Request::prepare(initial.head, &member, &viewer, Role::Personal)?;
    let change = owner.approve(Action::Enroll(Box::new(request)))?;
    let current = owner.commit(&change)?;
    assert!(owner.account().personal_endpoint(pin.endpoint_id));
    let mut peer = Ledger::join(
        &dir.join("viewer"),
        VaultKey::generate()?,
        member,
        &viewer,
        current,
        owner.public_root(),
        (1..=current.sequence).map(|n| owner.change(n)),
    )?;
    assert!(peer.account().active_role(&peer.device_id()?) == Some(Role::Personal));
    let payload = &current.head;
    let proof = owner.sign_personal_screen_receipt(&host, payload)?;
    let endpoint = host.listener_endpoint_id()?;
    peer.account()
        .verify_personal_receipt(endpoint, payload, &proof)?;

    // The initial pin must fail against the longer, post-enrollment history.
    let destination = dir.join("replacement");
    let new_host = DeviceIdentity::generate()?;
    let restore = |tip, history| {
        Ledger::restore(
            &destination,
            VaultKey::generate()?,
            &new_host,
            tip,
            history,
            &kit,
        )
    };
    assert!(restore(initial, owner.history(current.sequence)?).is_err());
    assert!(!destination.exists());
    let history = owner.history(current.sequence)?;
    drop((owner, setup, host, profile, saved, key));
    let replacement = restore(current, history)?;
    let next = replacement.checkpoint();
    assert_eq!(next.account, first.current.account);
    assert!(
        replacement.account().active_role(&replacement.device_id()?) == Some(Role::Administrator)
    );

    // The same pin no longer identifies an active member once the peer applies recovery.
    assert!(peer.commit(&replacement.change(next.sequence)?)? == next);
    assert!(
        peer.account()
            .verify_personal_receipt(endpoint, payload, &proof)
            .is_err()
    );
    assert!(peer.sign_personal_screen_receipt(&viewer, payload).is_err());
    assert!(!peer.account().personal_endpoint(pin.endpoint_id));
    Ok(())
}
