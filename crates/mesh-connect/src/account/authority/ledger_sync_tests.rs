use super::*;

#[test]
fn encrypted_suffix_commits_only_the_complete_pinned_branch() -> Result<()> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).unwrap();
    let path = std::env::temp_dir().join(format!("sync-{}.redb", uuid::Uuid::from_bytes(random)));
    let replica = path.with_extension("peer");
    let install = DeviceIdentity::generate()?;
    let wrapping = VaultKey::generate()?;
    let copy = || VaultKey::from_bytes(Zeroizing::new(*wrapping.for_storage()));
    let (mut owner, _) = Ledger::create(&path, copy()?, &install)?;
    let initial = owner.checkpoint();
    drop(owner);
    std::fs::copy(&path, &replica).unwrap();
    owner = Ledger::open(&path, copy()?, initial, &install)?;
    let mut peer = Ledger::open(&replica, copy()?, initial, &install)?;
    let request = Request::prepare(
        initial.head,
        &DeviceIdentity::generate()?,
        &DeviceIdentity::generate()?,
        Role::Player,
    )?;
    let id = request.device_id();
    let enroll = owner.approve(Action::Enroll(Box::new(request)))?;
    let joined = owner.commit(&enroll)?;
    let revoke = owner.approve(Action::Revoke(id))?;
    let competing = Request::prepare(
        joined.head,
        &DeviceIdentity::generate()?,
        &DeviceIdentity::generate()?,
        Role::Personal,
    )?;
    let fork = owner.approve(Action::Enroll(Box::new(competing)))?;
    let current = owner.commit(&revoke)?;
    let mut broken = revoke.clone();
    broken.proof[64] ^= 1;
    for suffix in [
        vec![Ok(enroll.clone())],
        vec![Ok(enroll.clone()), Err(Error::CredentialStore)],
        vec![Ok(enroll.clone()), Ok(fork)],
        vec![Ok(enroll.clone()), Ok(broken)],
        vec![Ok(enroll.clone()), Ok(revoke.clone()), Ok(enroll.clone())],
    ] {
        assert!(peer.commit_extension(current, suffix).is_err());
        assert!(peer.checkpoint() == initial);
        assert!(peer.account().active_role(&id).is_none());
    }
    let mut invalid = current;
    invalid.sequence = LIMIT + 1;
    assert!(peer.commit_extension(invalid, []).is_err());
    invalid = current;
    invalid.account[0] ^= 1;
    assert!(
        peer.commit_extension(invalid, [Ok(enroll.clone()), Ok(revoke.clone())])
            .is_err()
    );
    drop(peer);
    let mut peer = Ledger::open(&replica, copy()?, initial, &install)?;
    let receive = (2..=current.sequence).map(|i| owner.change(i));
    assert!(peer.commit_extension(current, receive)? == current);
    assert!(
        peer.commit_extension(current, [Ok(revoke.clone())])
            .is_err()
    );
    assert!(peer.commit_extension(joined, [Ok(enroll)]).is_err());
    assert!(peer.account().active_role(&id).is_none());
    assert!(peer.commit(&revoke).is_err());
    // Physical page compaction must preserve every signed change and tombstone.
    // It is not permission to discard logical history or reset its limit.
    peer.db.compact(redb::CompactionMode::Maximum).unwrap();
    drop(peer);
    assert!(Ledger::open(&replica, copy()?, initial, &install).is_err());
    let peer = Ledger::open(&replica, copy()?, current, &install)?;
    let verified = peer
        .history(current.sequence)?
        .verify_extension(joined, current)?;
    assert!(verified.active_role(&id).is_none());
    drop((peer, owner));
    let data = std::fs::read(&replica).unwrap();
    assert!(!data.windows(32).any(|w| w == id || w == current.head));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(replica).unwrap();
    Ok(())
}

#[cfg(unix)]
#[test]
fn refuse_a_shared_or_aliased_ledger_on_reopen() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut random = [0; 16];
    getrandom::fill(&mut random).unwrap();
    let path = std::env::temp_dir().join(format!("pin-{}.redb", uuid::Uuid::from_bytes(random)));
    let alias = path.with_extension("alias");
    let install = DeviceIdentity::generate()?;
    let wrapping = VaultKey::generate()?;
    let copy = || VaultKey::from_bytes(Zeroizing::new(*wrapping.for_storage()));
    let (owner, _) = Ledger::create(&path, copy()?, &install)?;
    let pin = owner.checkpoint();
    drop(owner);
    let open = || Ledger::open(&path, copy()?, pin, &install);
    std::fs::hard_link(&path, &alias).unwrap();
    assert!(open().is_err());
    std::fs::remove_file(alias).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    assert!(open().is_err());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    drop(open()?);
    std::fs::remove_file(path).unwrap();
    Ok(())
}

#[test]
fn trustees_refuse_reused_keys_and_exhausted_recovery_capacity() -> Result<()> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).unwrap();
    let path =
        std::env::temp_dir().join(format!("capacity-{}.redb", uuid::Uuid::from_bytes(random)));
    let install = DeviceIdentity::generate()?;
    let (mut ledger, kit) = Ledger::create(&path, VaultKey::generate()?, &install)?;
    let admin = ledger.device_id()?;
    let root = Root::recover(ledger.account.id(), &kit.archive, &kit.credential)?;
    let policy = root.approve(
        ledger.account(),
        Action::RecoveryPolicy {
            administrators: vec![admin],
            threshold: 1,
        },
    )?;
    let pin = ledger.commit(&policy)?;
    let fresh = DeviceIdentity::generate()?;
    let request = |member, installation| {
        Request::prepare(pin.head, member, installation, Role::Administrator)
    };
    let new_installation = DeviceIdentity::generate()?;
    let replacement = request(&fresh, &new_installation)?;
    ledger.vote(&replacement)?;
    assert!(ledger.vote(&request(&fresh, &install)?).is_err());
    assert!(ledger.vote(&request(&ledger.device, &fresh)?).is_err());
    assert!(ledger.vote(&request(&root.0, &fresh)?).is_err());

    // Exercise the guards at the actual constants with synthetic in-memory
    // occupancy. No claim of replaying a full, independently signed history.
    ledger.sequence = LIMIT - 1;
    let approved = ledger.replace_with_votes(replacement.clone(), vec![])?;
    assert_eq!(ledger.successor(&approved)?.sequence, LIMIT);
    ledger.sequence = LIMIT;
    assert!(ledger.vote(&replacement).is_err());
    assert!(
        ledger
            .replace_with_votes(replacement.clone(), vec![])
            .is_err()
    );
    assert!(ledger.successor(&approved).is_err());
    ledger.sequence = pin.sequence;
    let mut tombstone = ledger.account.devices[&admin].clone();
    tombstone.revoked = true;
    for n in 1..MAX_ENTRIES {
        let mut id = [0; 32];
        id[..8].copy_from_slice(&(n as u64).to_be_bytes());
        ledger.account.devices.insert(id, tombstone.clone());
    }
    assert_eq!(ledger.account.devices.len(), MAX_ENTRIES);
    assert!(ledger.vote(&replacement).is_err());
    assert!(ledger.replace_with_votes(replacement, vec![]).is_err());
    assert!(ledger.checkpoint() == pin);
    drop(ledger);
    std::fs::remove_file(path).unwrap();
    Ok(())
}
