use super::*;

#[test]
fn unsigned_age_is_never_a_signed_recovery_kit() {
    let (root, kit) = Root::create().unwrap();
    let account = root.public().unwrap().id();
    let key: age::pq::Identity = kit.credential.expose_secret().parse().unwrap();
    let unsigned = age::encrypt(&key.to_public(), root.0.export_seed().as_ref()).unwrap();
    assert!(Root::recover(account, &unsigned, &kit.credential).is_err());
}

#[test]
fn signed_backup_binds_both_proofs_and_the_exact_age_file() -> Result<()> {
    use crate::native::identity::HYBRID_BYTES;
    let (root, kit) = Root::create()?;
    let account = root.public()?.id();
    let start = b"bluefin/connect/account/recovery-archive/v1\0".len();
    let end = start + HYBRID_BYTES;
    let open = |bytes: &[u8]| Root::recover(account, bytes, &kit.credential);
    assert!(open(&kit.archive)?.public()? == root.public()?);
    assert!(kit.archive.len() <= 8192 && kit.credential.expose_secret().len() <= 4096);
    for i in [0, start, start + 64, end, kit.archive.len() - 1] {
        let mut bad = kit.archive.clone();
        bad[i] ^= 1;
        assert!(open(&bad).is_err());
        assert!(open(&kit.archive[..i]).is_err());
    }
    assert!(open(&[0; 8193]).is_err());
    assert!(open(&kit.archive[end..]).is_err());

    // A different valid encryption to the same recipient cannot inherit the proof.
    let key: age::pq::Identity = kit.credential.expose_secret().parse().unwrap();
    let clear = Zeroizing::new(age::decrypt(&key, &kit.archive[end..]).unwrap());
    let wrapped = age::encrypt(&key.to_public(), &clear).unwrap();
    let substituted = [&kit.archive[..end], &wrapped].concat();
    assert!(open(&substituted).is_err());
    Ok(())
}

#[test]
fn migration_requires_pinned_history_and_reissues_a_separate_credential() -> Result<()> {
    use crate::account::vault::VaultKey;
    use crate::native::identity::HYBRID_BYTES;
    use ledger::Ledger;
    let mut id = [0; 16];
    getrandom::fill(&mut id).unwrap();
    let path = std::env::temp_dir().join(format!("recovery-{}.redb", uuid::Uuid::from_bytes(id)));
    let dest = path.with_extension("replacement");
    let (owner, kit) = Ledger::create(&path, VaultKey::generate()?, &DeviceIdentity::generate()?)?;
    let pin = owner.checkpoint();
    let old = owner.device_id()?;
    let history = owner.history(1)?;
    let root = Root::recover(pin.account, &kit.archive, &kit.credential)?;
    let key = age::pq::Identity::generate();
    let mut legacy = Recovery {
        archive: age::encrypt(&key.to_public(), root.0.export_seed().as_ref()).unwrap(),
        credential: key.to_string(),
    };
    drop(root);
    let mut wrong = pin;
    wrong.head[0] ^= 1;
    assert!(legacy.upgrade_legacy(wrong, &history).is_err());
    legacy.archive[0] ^= 1;
    assert!(legacy.upgrade_legacy(pin, &history).is_err());
    legacy.archive[0] ^= 1;
    let (other, _) = Root::create()?;
    let unrelated = Recovery {
        archive: age::encrypt(&key.to_public(), other.0.export_seed().as_ref()).unwrap(),
        credential: key.to_string(),
    };
    assert!(unrelated.upgrade_legacy(pin, &history).is_err());
    let offset = b"bluefin/connect/account/recovery-archive/v1\0".len() + HYBRID_BYTES;
    let stripped = Recovery {
        archive: kit.archive[offset..].to_vec(),
        credential: kit.credential,
    };
    assert!(stripped.upgrade_legacy(pin, &history).is_err());
    let install = DeviceIdentity::generate()?;
    assert!(
        Ledger::restore(
            &dest,
            VaultKey::generate()?,
            &install,
            pin,
            owner.history(1)?,
            &legacy
        )
        .is_err()
    );
    assert!(!dest.exists());
    let signed = legacy.upgrade_legacy(pin, &history)?;
    assert!(Root::recover(pin.account, &signed.archive, &legacy.credential).is_err());
    drop((owner, legacy));
    let wrapping = VaultKey::generate()?;
    let copy = VaultKey::from_bytes(Zeroizing::new(*wrapping.for_storage()))?;
    let replacement = Ledger::restore(&dest, wrapping, &install, pin, history, &signed)?;
    let current = replacement.checkpoint();
    drop(replacement);
    let reopened = Ledger::open(&dest, copy, current, &install)?;
    assert_eq!(current.account, pin.account);
    assert!(reopened.account().active_role(&old).is_none());
    assert!(reopened.account().active_role(&reopened.device_id()?) == Some(Role::Administrator));
    drop(reopened);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(dest).unwrap();
    Ok(())
}
