use super::*;
use mesh_connect::account::{
    authority::{
        Role,
        ledger::{Checkpoint, Ledger},
        personal_bootstrap::Bootstrap,
        personal_join::{HostReview, Viewer},
    },
    vault::VaultKey,
};
use std::path::PathBuf;

struct Work(PathBuf);
impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn work() -> Work {
    let p = std::env::temp_dir().join(format!(
        "bf-bootstrap-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&p).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    Work(p.canonicalize().unwrap())
}
fn key() -> VaultKey {
    VaultKey::from_bytes(Zeroizing::new([37; 32])).unwrap()
}
fn peer(d: &DeviceIdentity) -> Peer {
    Peer {
        endpoint_id: d.listener_endpoint_id().unwrap(),
        certificate_sha256: d.certificate_sha256(),
    }
}

#[test]
fn bootstrap_refused_recovery_protection_can_be_cancelled_without_replacement() {
    let w = work();
    let p = w.0.join("pending-bootstrap.sealed");
    let installation = DeviceIdentity::generate().unwrap();
    assert!(
        Bootstrap::create(&p, &key(), installation.clone(), |_, _, _| Err(
            Error::CredentialStore
        ))
        .is_err()
    );
    assert!(p.exists());
    assert!(!w.0.join("membership.redb").exists());
    let exact = std::fs::read(&p).unwrap();
    assert!(
        Bootstrap::create(&p, &key(), installation.clone(), |_, _, _| panic!(
            "must not protect replacement"
        ))
        .is_err()
    );
    assert_eq!(std::fs::read(&p).unwrap(), exact);
    assert!(
        Bootstrap::discard_pending(&p, &key(), installation.clone(), |_| Err(
            Error::CredentialStore
        ))
        .is_err()
    );
    assert_eq!(std::fs::read(&p).unwrap(), exact);
    Bootstrap::discard_pending(&p, &key(), installation, |_| Ok(())).unwrap();
    assert!(!p.exists());
}

#[test]
fn bootstrap_crash_reconciliation_requires_independent_recovery_and_exact_member() {
    let w = work();
    let p = w.0.join("pending-bootstrap.sealed");
    let db = w.0.join("membership.redb");
    let installation = DeviceIdentity::generate().unwrap();
    let mut backup = None;
    let pending = Bootstrap::create(&p, &key(), installation.clone(), |d, a, c| {
        backup = Some((d.current, a.to_vec(), Zeroizing::new(c.to_owned())));
        Ok(())
    })
    .unwrap();
    let details = pending.details().unwrap();
    let (target, archive, credential) = backup.unwrap();
    assert!(
        pending
            .commit(
                &db,
                VaultKey::generate().unwrap(),
                |_, _| panic!("wrong wrapping key"),
                |_| panic!("wrong wrapping key")
            )
            .is_err()
    );
    assert!(!db.exists());
    assert!(
        Bootstrap::reopen(
            &p,
            &key(),
            installation.clone(),
            target,
            b"other archive",
            &credential
        )
        .is_err()
    );
    assert!(
        Bootstrap::reopen(
            &p,
            &key(),
            installation.clone(),
            target,
            &archive,
            "bad key"
        )
        .is_err()
    );
    let mut wrong = target;
    wrong.head[0] ^= 1;
    assert!(
        Bootstrap::reopen(
            &p,
            &key(),
            installation.clone(),
            wrong,
            &archive,
            &credential
        )
        .is_err()
    );
    assert!(
        Bootstrap::reopen(
            &p,
            &key(),
            DeviceIdentity::generate().unwrap(),
            target,
            &archive,
            &credential
        )
        .is_err()
    );
    assert!(
        pending
            .commit(
                &db,
                key(),
                |_, _| Err(Error::CredentialStore),
                |_| panic!("stage failure")
            )
            .is_err()
    );
    assert!(!db.exists());
    drop(pending);
    let pending = Bootstrap::reopen(
        &p,
        &key(),
        installation.clone(),
        target,
        &archive,
        &credential,
    )
    .unwrap();
    assert!(pending.details().unwrap() == details);
    let mut staged = vec![];
    assert!(
        pending
            .commit(
                &db,
                key(),
                |t, public| {
                    assert!(t == target);
                    staged = public.to_vec();
                    Ok(())
                },
                |_| Err(Error::CredentialStore)
            )
            .is_err()
    );
    assert!(db.exists() && p.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&db).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    drop(pending);
    let pending = Bootstrap::reopen(
        &p,
        &key(),
        installation.clone(),
        target,
        &archive,
        &credential,
    )
    .unwrap();
    assert!(
        Bootstrap::discard_pending(&p, &key(), installation.clone(), |_| panic!(
            "committed account"
        ))
        .is_err()
    );
    assert!(
        pending
            .commit(
                &db,
                key(),
                |t, public| {
                    assert!(t == target);
                    assert_eq!(public, staged);
                    Ok(())
                },
                |_| Ok(())
            )
            .unwrap()
            == target
    );
    assert!(!p.exists());
    assert!(pending.cleanup_complete());
    let ledger = Ledger::open(&db, key(), target, &installation).unwrap();
    assert_eq!(ledger.device_id().unwrap(), details.member);
    assert!(ledger.account().active_role(&details.member) == Some(Role::Administrator));
}

#[test]
fn bootstrap_published_account_succeeds_when_pending_cleanup_is_refused() {
    let w = work();
    let p = w.0.join("pending-bootstrap.sealed");
    let db = w.0.join("membership.redb");
    let installation = DeviceIdentity::generate().unwrap();
    let pending = Bootstrap::create(&p, &key(), installation.clone(), |_, _, _| Ok(())).unwrap();
    let trusted = pending.details().unwrap().current;
    let result = pending
        .commit(
            &db,
            key(),
            |_, _| Ok(()),
            |_| {
                // Simulate unrelated replacement during native publication. It must
                // neither be removed nor turn the published account into failure.
                std::fs::remove_file(&p).unwrap();
                std::fs::write(&p, b"foreign replacement").unwrap();
                Ok(())
            },
        )
        .unwrap();
    assert!(result == trusted);
    assert!(!pending.cleanup_complete());
    assert_eq!(std::fs::read(&p).unwrap(), b"foreign replacement");
    let ledger = Ledger::open(&db, key(), trusted, &installation).unwrap();
    assert_eq!(
        ledger.device_id().unwrap(),
        pending.details().unwrap().member
    );
}

#[test]
fn bootstrap_preserves_foreign_database_and_symlink_pending() {
    let w = work();
    let p = w.0.join("pending-bootstrap.sealed");
    let db = w.0.join("membership.redb");
    let installation = DeviceIdentity::generate().unwrap();
    std::fs::write(&db, b"foreign").unwrap();
    assert!(
        Bootstrap::create(&p, &key(), installation.clone(), |_, _, _| panic!(
            "foreign db"
        ))
        .is_err()
    );
    assert_eq!(std::fs::read(&db).unwrap(), b"foreign");
    std::fs::remove_file(&db).unwrap();
    #[cfg(unix)]
    {
        let foreign = w.0.join("foreign");
        std::fs::write(&foreign, b"untouched").unwrap();
        std::os::unix::fs::symlink(&foreign, &p).unwrap();
        assert!(
            Bootstrap::create(&p, &key(), installation.clone(), |_, _, _| panic!(
                "symlink"
            ))
            .is_err()
        );
        assert!(
            Bootstrap::discard_pending(&p, &key(), installation, |_| panic!("symlink")).is_err()
        );
        assert_eq!(std::fs::read(&foreign).unwrap(), b"untouched");
        assert!(p.symlink_metadata().unwrap().file_type().is_symlink());
    }
}

#[tokio::test]
async fn bootstrap_first_administrator_enrolls_personal_over_real_loopback() {
    use mesh_connect::{account::authority::personal_join::SERVICE, native::PqcEndpoint};
    let w = work();
    let hp = w.0.join("pending-bootstrap.sealed");
    let db = w.0.join("membership.redb");
    let host = DeviceIdentity::generate().unwrap();
    let viewer = DeviceIdentity::generate().unwrap();
    let pending = Bootstrap::create(&hp, &key(), host.clone(), |_, _, _| Ok(())).unwrap();
    let trusted = pending
        .commit(&db, key(), |_, _| Ok(()), |_| Ok(()))
        .unwrap();
    let mut ledger = Ledger::open(&db, key(), trusted, &host).unwrap();
    let join_dir = w.0.join("viewer");
    std::fs::create_dir(&join_dir).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&join_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let joining = Viewer::prepare(
        &join_dir.join("pending-personal.sealed"),
        &key(),
        viewer.clone(),
        trusted,
        peer(&host),
    )
    .unwrap();
    let server = PqcEndpoint::server(&host, ([0, 0, 0, 0], 0).into(), vec![], SERVICE)
        .await
        .unwrap();
    let port = server.server_address().unwrap().direct_addresses[0].port();
    let route = PeerRoute {
        peer: peer(&host),
        relay_urls: vec![],
        direct_addresses: vec![([127, 0, 0, 1], port).into()],
    };
    let endpoint = PqcEndpoint::client(&viewer).await.unwrap();
    let host_task = async {
        let mut c = server.accept().await?;
        let review = HostReview::receive(&ledger, &host, peer(&viewer), &mut c).await?;
        let details = review.details();
        let result = review
            .approve(details, &mut ledger, &mut c, |_, _, _| Ok(()), |_| Ok(()))
            .await;
        c.close().await;
        result
    };
    let viewer_task = async {
        let (mut c, offer) = joining.connect(&endpoint, &route).await?;
        let details = offer.details();
        let result = offer.confirm(details, &mut c).await;
        c.close().await;
        result
    };
    let (h, v) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
        tokio::join!(host_task, viewer_task)
    })
    .await
    .unwrap();
    h.unwrap();
    let enrollment = v.unwrap();
    // Existing join retains its native stage/publish boundary and fixed Personal role.
    let current = enrollment
        .commit(
            &join_dir.join("membership.redb"),
            key(),
            |_, _, _| Ok(()),
            |_| Ok(()),
        )
        .unwrap();
    let joined = Ledger::open(&join_dir.join("membership.redb"), key(), current, &viewer).unwrap();
    assert!(joined.account().active_role(&joined.device_id().unwrap()) == Some(Role::Personal));
    tokio::join!(endpoint.close(), server.close());
}

#[test]
fn c_bootstrap_export_then_load_commit_uses_exact_protected_checkpoint() {
    use super::personal_bootstrap_bridge::*;
    use std::ffi::c_void;
    struct Store {
        target: Option<personal_custody::NativeCheckpoint>,
        archive: Vec<u8>,
        credential: Zeroizing<Vec<u8>>,
        staged: Vec<u8>,
        published: bool,
    }
    extern "C" fn protect(
        ctx: *mut c_void,
        d: *const NativeBootstrapDetails,
        a: *const u8,
        n: usize,
        c: *const u8,
        m: usize,
    ) -> bool {
        let s = unsafe { &mut *ctx.cast::<Store>() };
        let d = unsafe { &*d };
        s.target = Some(d.current);
        s.archive = unsafe { std::slice::from_raw_parts(a, n) }.to_vec();
        s.credential = Zeroizing::new(unsafe { std::slice::from_raw_parts(c, m) }.to_vec());
        false
    }
    extern "C" fn stage(
        ctx: *mut c_void,
        t: *const personal_custody::NativeCheckpoint,
        p: *const u8,
        n: usize,
    ) -> bool {
        let s = unsafe { &mut *ctx.cast::<Store>() };
        let t = Checkpoint::from(unsafe { *t });
        assert!(s.target.map(Checkpoint::from) == Some(t));
        s.staged = unsafe { std::slice::from_raw_parts(p, n) }.to_vec();
        true
    }
    extern "C" fn publish(ctx: *mut c_void, t: *const personal_custody::NativeCheckpoint) -> bool {
        let s = unsafe { &mut *ctx.cast::<Store>() };
        assert!(!s.staged.is_empty());
        assert!(s.target.map(Checkpoint::from) == Some(Checkpoint::from(unsafe { *t })));
        s.published = true;
        true
    }
    let w = work();
    let pending = w.0.join("pending-bootstrap.sealed");
    let db = w.0.join("membership.redb");
    let p = pending.to_str().unwrap().as_bytes();
    let d = db.to_str().unwrap().as_bytes();
    let installation = [49; 32];
    let wrapping = [37; 32];
    let mut store = Store {
        target: None,
        archive: vec![],
        credential: Zeroizing::new(vec![]),
        staged: vec![],
        published: false,
    };
    let ctx = (&mut store as *mut Store).cast();
    unsafe {
        assert!(
            bf_native_personal_bootstrap_create(
                &installation,
                &wrapping,
                p.as_ptr(),
                p.len(),
                ctx,
                Some(protect)
            )
            .is_null()
        );
        assert!(pending.exists());
        assert!(!db.exists());
        let handle = bf_native_personal_bootstrap_load(
            &installation,
            &wrapping,
            p.as_ptr(),
            p.len(),
            store.target.as_ref().unwrap(),
            store.archive.as_ptr(),
            store.archive.len(),
            store.credential.as_ptr(),
            store.credential.len(),
        );
        assert!(!handle.is_null());
        let mut out = store.target.unwrap();
        assert!(bf_native_personal_bootstrap_commit(
            handle,
            &wrapping,
            d.as_ptr(),
            d.len(),
            ctx,
            Some(stage),
            Some(publish),
            &mut out
        ));
        assert!(store.published);
        assert!(!pending.exists());
        assert!(bf_native_personal_bootstrap_cleanup_complete(handle));
        bf_native_personal_bootstrap_free(handle);
        let identity = DeviceIdentity::from_seed(installation).unwrap();
        let ledger = Ledger::open(&db, key(), out.into(), &identity).unwrap();
        assert!(
            ledger.account().active_role(&ledger.device_id().unwrap()) == Some(Role::Administrator)
        );
    }
}

#[test]
fn bootstrap_enroll_review_and_recover_without_platform_passkeys() -> Result<()> {
    use mesh_connect::account::authority::{Action, Recovery, Request, ledger::History};
    use personal_custody::Custody;
    use personal_review::NativeApproval;

    // The fixture supplies independent local custody and explicit user choices.
    // Exercise the same native Remote review before and after replacing all devices.
    fn enroll_and_review(
        mut ledger: Ledger,
        path: &std::path::Path,
        wrapping: VaultKey,
        host: DeviceIdentity,
        retired_viewer: Option<Peer>,
    ) -> Result<(Checkpoint, History, Peer)> {
        let dir = work();
        let viewer_db = dir.0.join("membership.redb");
        let member = DeviceIdentity::generate()?;
        let viewer = DeviceIdentity::generate()?;
        let viewer_key = VaultKey::generate()?;
        let request = Request::prepare(ledger.checkpoint().head, &member, &viewer, Role::Personal)?;
        let change = ledger.approve(Action::Enroll(Box::new(request)))?;
        let current = ledger.commit(&change)?;
        let history = ledger.history(current.sequence)?;
        Custody::enroll(
            &viewer_db,
            VaultKey::from_bytes(Zeroizing::new(*viewer_key.for_storage()))?,
            &viewer,
            member,
            current,
            &serde_json::to_vec(&history).unwrap(),
        )?;
        drop(ledger);

        let (host_pin, viewer_pin) = (peer(&host), peer(&viewer));
        let sender = Custody::reopen(path, wrapping, host, current)?;
        let receiver = Custody::reopen(&viewer_db, viewer_key, viewer, current)?;
        let rights = Permissions::default();
        assert_eq!(rights.bits(), 0);
        if let Some(retired) = retired_viewer {
            assert!(sender.share_policy(retired, rights, 60_000).is_err());
        }
        let share = sender.share_policy(viewer_pin, rights, 60_000)?;
        let view = receiver.view_policy(host_pin, share.receipt()?)?;
        for (local, policy, remote, role) in [
            (&sender, &share, viewer_pin, ScreenRole::Share),
            (&receiver, &view, host_pin, ScreenRole::View),
        ] {
            let input = Permissions::new(1).unwrap();
            assert!(local.prepare(policy, remote, role, input).is_err());
            let review = local.prepare(policy, remote, role, rights)?;
            let details = review.details()?;
            assert!(details.current == current && details.peer == remote);
            let approval = review.confirm(details)?;
            NativeApproval::validate(approval.claim()?, remote, role, rights)?;
            assert!(approval.claim().is_err());
        }
        Ok((current, history, viewer_pin))
    }

    let original = work();
    let db = original.0.join("membership.redb");
    let host = DeviceIdentity::generate()?;
    // As in OwnerSlot, defer publication until the exported kit reopens setup.
    let path = original.0.join("pending-bootstrap.sealed");
    let mut protected = None;
    let start = Bootstrap::create(
        &path,
        &key(),
        host.clone(),
        |details, archive, credential| {
            protected = Some((
                details,
                archive.to_vec(),
                Zeroizing::new(credential.to_owned()),
            ));
            Err(Error::CredentialStore)
        },
    );
    assert!(matches!(start, Err(Error::CredentialStore)));
    assert!(!db.try_exists().unwrap());
    let (first, archive, mut credential) = protected.unwrap();
    let pending = Bootstrap::reopen(
        &path,
        &key(),
        host.clone(),
        first.current,
        &archive,
        &credential,
    )?;
    let kit = Recovery {
        archive,
        credential: std::mem::take(&mut *credential).into(),
    };
    let staged = std::cell::Cell::new(None);
    let initial = pending.commit(
        &db,
        key(),
        |target, bytes| {
            assert!(target == first.current);
            serde_json::from_slice::<History>(bytes)
                .unwrap()
                .verify(target)?;
            staged.set(Some(target));
            Ok(())
        },
        |target| {
            assert!(staged.get() == Some(target));
            Ok(())
        },
    )?;
    drop(pending);
    let owner = Ledger::open(&db, key(), initial, &host)?;
    let (trusted, history, old_viewer) = enroll_and_review(owner, &db, key(), host, None)?;
    drop(original);

    let replacement = work();
    let db = replacement.0.join("membership.redb");
    let fresh = DeviceIdentity::generate()?;
    let wrapping = VaultKey::generate()?;
    let recovered = Ledger::restore(
        &db,
        VaultKey::from_bytes(Zeroizing::new(*wrapping.for_storage()))?,
        &fresh,
        trusted,
        history,
        &kit,
    )?;
    assert!(recovered.checkpoint().account == initial.account);
    assert!(recovered.account().active_role(&first.member).is_none());
    let (latest, _, _) = enroll_and_review(recovered, &db, wrapping, fresh, Some(old_viewer))?;
    assert_eq!(latest.sequence, trusted.sequence + 2);
    Ok(())
}
