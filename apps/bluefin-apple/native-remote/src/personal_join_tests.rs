use super::*;
use mesh_connect::{
    account::{
        authority::{
            ledger::{Checkpoint, Ledger},
            personal_join::{Enrollment, HostReview, Viewer, reconcile},
        },
        vault::VaultKey,
    },
    native::PqcEndpoint,
};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
struct Work(PathBuf);
impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn directory(path: &Path) {
    std::fs::create_dir(path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
}
fn peer(key: &DeviceIdentity) -> Peer {
    Peer {
        endpoint_id: key.listener_endpoint_id().unwrap(),
        certificate_sha256: key.certificate_sha256(),
    }
}
fn wrap(seed: &[u8; 32]) -> VaultKey {
    VaultKey::from_bytes(Zeroizing::new(*seed)).unwrap()
}
struct Fixture {
    directory: Work,
    host: DeviceIdentity,
    viewer: DeviceIdentity,
    host_key: Zeroizing<[u8; 32]>,
    viewer_key: Zeroizing<[u8; 32]>,
    ledger: Ledger,
    prior: Checkpoint,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "bf-personal-join-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        directory(&root);
        let root = root.canonicalize().unwrap();
        directory(&root.join("native"));
        let host = DeviceIdentity::generate().unwrap();
        let viewer = DeviceIdentity::generate().unwrap();
        let hk = VaultKey::generate().unwrap();
        let host_key = Zeroizing::new(*hk.for_storage());
        let vk = VaultKey::generate().unwrap();
        let viewer_key = Zeroizing::new(*vk.for_storage());
        let (ledger, _) = Ledger::create(&root.join("owner"), hk, &host).unwrap();
        let prior = ledger.checkpoint();
        Self {
            directory: Work(root),
            host,
            viewer,
            host_key,
            viewer_key,
            ledger,
            prior,
        }
    }
    fn pending(&self) -> Viewer {
        Viewer::prepare(
            &self.directory.0.join("native/pending-personal.sealed"),
            &wrap(&self.viewer_key),
            self.viewer.clone(),
            self.prior,
            peer(&self.host),
        )
        .unwrap()
    }
}
#[derive(Clone, Copy)]
enum Mode {
    Success,
    WrongConfirmation,
    StageFailure,
    StageAmbiguous,
    PublishFailure,
}
async fn exchange(
    pending: &Viewer,
    ledger: &mut Ledger,
    host: &DeviceIdentity,
    viewer: &DeviceIdentity,
    mode: Mode,
    intent: &Mutex<
        Option<(
            Checkpoint,
            Checkpoint,
            mesh_connect::account::authority::Change,
        )>,
    >,
) -> Result<Enrollment> {
    let server = PqcEndpoint::server(
        host,
        ([0, 0, 0, 0], 0).into(),
        vec![],
        mesh_connect::account::authority::personal_join::SERVICE,
    )
    .await?;
    let address = server.server_address()?;
    let port = address.direct_addresses[0].port();
    let route = PeerRoute {
        peer: peer(host),
        relay_urls: vec![],
        direct_addresses: vec![([127, 0, 0, 1], port).into()],
    };
    let endpoint = PqcEndpoint::client(viewer).await?;
    let owner = async {
        let mut channel = server.accept().await?;
        let review = HostReview::receive(ledger, host, peer(viewer), &mut channel).await?;
        let mut details = review.details();
        if matches!(mode, Mode::WrongConfirmation) {
            details.member[0] ^= 1;
        }
        let result = review
            .approve(
                details,
                ledger,
                &mut channel,
                |prior, next, change| {
                    if matches!(mode, Mode::StageFailure) {
                        return Err(Error::CredentialStore);
                    }
                    *intent.lock().unwrap() = Some((prior, next, change.clone()));
                    if matches!(mode, Mode::StageAmbiguous) {
                        Err(Error::CredentialStore)
                    } else {
                        Ok(())
                    }
                },
                |_| {
                    if matches!(mode, Mode::PublishFailure) {
                        Err(Error::CredentialStore)
                    } else {
                        *intent.lock().unwrap() = None;
                        Ok(())
                    }
                },
            )
            .await;
        if result.is_err() {
            channel.abort()
        } else {
            channel.close().await;
        }
        result
    };
    let joining = async {
        let (mut channel, offer) = pending.connect(&endpoint, &route).await?;
        let details = offer.details();
        let result = offer.confirm(details, &mut channel).await;
        if result.is_err() {
            channel.abort()
        } else {
            channel.close().await;
        }
        result
    };
    let (_, result) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
        tokio::join!(owner, joining)
    })
    .await
    .map_err(|_| Error::Timeout)?;
    endpoint.close().await;
    server.close().await;
    result
}
#[tokio::test]
async fn owner_approved_native_join_reopens_without_granting_remote_or_library_access() {
    let mut f = Fixture::new();
    let pending = f.pending();
    let intent = Mutex::new(None);
    let enrollment = exchange(
        &pending,
        &mut f.ledger,
        &f.host,
        &f.viewer,
        Mode::Success,
        &intent,
    )
    .await
    .unwrap();
    let current = enrollment.checkpoint();
    assert!(current.sequence == f.prior.sequence + 1 && intent.lock().unwrap().is_none());
    let staged = Mutex::new(None);
    let published = Mutex::new(None);
    let path = f.directory.0.join("native/membership.redb");
    enrollment
        .commit(
            &path,
            wrap(&f.viewer_key),
            |prior, next, public| {
                assert!(prior == f.prior && next == current && !public.is_empty());
                *staged.lock().unwrap() = Some(next);
                Ok(())
            },
            |next| {
                assert!(staged.lock().unwrap().as_ref() == Some(&next));
                *published.lock().unwrap() = Some(next);
                Ok(())
            },
        )
        .unwrap();
    assert!(published.lock().unwrap().as_ref() == Some(&current));
    assert!(
        !f.directory
            .0
            .join("native/pending-personal.sealed")
            .exists()
    );
    let viewer = Ledger::open(&path, wrap(&f.viewer_key), current, &f.viewer).unwrap();
    assert!(
        viewer.account().active_role(&viewer.device_id().unwrap())
            == Some(mesh_connect::membership::Role::Personal)
    );
    // Account enrollment returns no Policy, library session, media or input grant.
    let (_send, policy) = tokio::sync::watch::channel(Policy {
        current,
        grants: vec![],
    });
    let owner = Owner::personal(f.viewer.clone(), Arc::new(viewer), policy).unwrap();
    assert!(owner.proof(b"library or Remote authority").is_none());
}
#[tokio::test]
async fn cancellation_and_stage_failure_preserve_pending_member_without_approval() {
    let mut f = Fixture::new();
    let pending = f.pending();
    let intent = Mutex::new(None);
    assert!(
        exchange(
            &pending,
            &mut f.ledger,
            &f.host,
            &f.viewer,
            Mode::WrongConfirmation,
            &intent
        )
        .await
        .is_err()
    );
    assert!(f.ledger.checkpoint() == f.prior && intent.lock().unwrap().is_none());
    assert!(
        exchange(
            &pending,
            &mut f.ledger,
            &f.host,
            &f.viewer,
            Mode::StageFailure,
            &intent
        )
        .await
        .is_err()
    );
    assert!(f.ledger.checkpoint() == f.prior && intent.lock().unwrap().is_none());
    let path = f.directory.0.join("native/pending-personal.sealed");
    assert!(path.exists());
    assert!(
        Viewer::prepare(
            &path,
            &wrap(&f.viewer_key),
            f.viewer.clone(),
            f.prior,
            peer(&f.host)
        )
        .is_err()
    );
    let mut bad = f.prior;
    bad.head[0] ^= 1;
    assert!(
        Viewer::reopen(
            &path,
            &wrap(&f.viewer_key),
            f.viewer.clone(),
            bad,
            peer(&f.host)
        )
        .is_err()
    );
    let retry = Viewer::reopen(
        &path,
        &wrap(&f.viewer_key),
        f.viewer.clone(),
        f.prior,
        peer(&f.host),
    )
    .unwrap();
    assert!(
        exchange(
            &retry,
            &mut f.ledger,
            &f.host,
            &f.viewer,
            Mode::Success,
            &intent
        )
        .await
        .is_ok()
    );
}
#[tokio::test]
async fn committed_lost_reply_reconciles_exact_tip_and_redelivers_same_member() {
    for mode in [Mode::StageAmbiguous, Mode::PublishFailure] {
        let mut f = Fixture::new();
        let pending = f.pending();
        let intent = Mutex::new(None);
        assert!(
            exchange(&pending, &mut f.ledger, &f.host, &f.viewer, mode, &intent)
                .await
                .is_err()
        );
        let (prior, target, change) = intent.lock().unwrap().take().unwrap();
        assert!(prior == f.prior);
        assert!(
            f.ledger.checkpoint()
                == if matches!(mode, Mode::StageAmbiguous) {
                    prior
                } else {
                    target
                }
        );
        let path = f.directory.0.join("owner");
        let old = f.ledger;
        drop(old);
        f.ledger = reconcile(&path, wrap(&f.host_key), &f.host, prior, target, &change).unwrap();
        let retry = Viewer::reopen(
            &f.directory.0.join("native/pending-personal.sealed"),
            &wrap(&f.viewer_key),
            f.viewer.clone(),
            f.prior,
            peer(&f.host),
        )
        .unwrap();
        let delivered = exchange(
            &retry,
            &mut f.ledger,
            &f.host,
            &f.viewer,
            Mode::Success,
            &intent,
        )
        .await
        .unwrap();
        assert!(
            delivered.checkpoint() == target
                && f.ledger.checkpoint() == target
                && intent.lock().unwrap().is_none()
        );
    }
}

use crate::personal_custody::NativeCheckpoint;
use crate::personal_join_bridge as ffi;
use std::{ffi::c_void, io::Write};
struct NativeAnchor {
    current: Checkpoint,
    pending: Option<(Checkpoint, Vec<u8>)>,
    path: PathBuf,
    key: VaultKey,
    stages: usize,
    publishes: usize,
    stop_after_stage: bool,
    deny_publish: bool,
}
fn anchor_write(
    state: &NativeAnchor,
    current: Checkpoint,
    pending: Option<(Checkpoint, &[u8])>,
) -> bool {
    let plain = match serde_json::to_vec(
        &serde_json::json!({"current":current,"pending":pending.map(|(tip,bytes)|serde_json::json!({"target":tip,"public":bytes}))}),
    ) {
        Ok(v) => Zeroizing::new(v),
        Err(_) => return false,
    };
    let bytes = match state.key.seal(
        mesh_connect::account::vault::Record::MembershipAnchor,
        &plain,
    ) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let temporary = state.path.with_extension("pending");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let Ok(mut file) = options.open(&temporary) else {
        return false;
    };
    if file
        .write_all(&bytes)
        .and_then(|_| file.sync_all())
        .is_err()
    {
        return false;
    }
    drop(file);
    if std::fs::rename(&temporary, &state.path).is_err() {
        return false;
    }
    #[cfg(unix)]
    if std::fs::File::open(state.path.parent().unwrap())
        .and_then(|p| p.sync_all())
        .is_err()
    {
        return false;
    }
    let Ok(read) = std::fs::read(&state.path) else {
        return false;
    };
    state
        .key
        .open(
            mesh_connect::account::vault::Record::MembershipAnchor,
            &read,
        )
        .is_ok_and(|v| v.as_slice() == plain.as_slice())
}
extern "C" fn c_stage(
    ctx: *mut c_void,
    prior: *const NativeCheckpoint,
    next: *const NativeCheckpoint,
    public: *const u8,
    n: usize,
) -> bool {
    let Some(ctx) = (unsafe { (ctx as *const Mutex<NativeAnchor>).as_ref() }) else {
        return false;
    };
    let (Some(prior), Some(next)) = (unsafe { prior.as_ref() }, unsafe { next.as_ref() }) else {
        return false;
    };
    if public.is_null() || n == 0 || n > 8 * 1024 * 1024 {
        return false;
    }
    let Ok(mut state) = ctx.lock() else {
        return false;
    };
    let prior: Checkpoint = (*prior).into();
    let next: Checkpoint = (*next).into();
    if state.current != prior
        || state.pending.is_some()
        || next.account != prior.account
        || next.sequence < prior.sequence
    {
        return false;
    }
    let public = unsafe { std::slice::from_raw_parts(public, n) };
    if !anchor_write(&state, prior, Some((next, public))) {
        return false;
    }
    state.pending = Some((next, public.to_vec()));
    state.stages += 1;
    !state.stop_after_stage
}
extern "C" fn c_publish(ctx: *mut c_void, next: *const NativeCheckpoint) -> bool {
    let Some(ctx) = (unsafe { (ctx as *const Mutex<NativeAnchor>).as_ref() }) else {
        return false;
    };
    let Some(next) = (unsafe { next.as_ref() }) else {
        return false;
    };
    let next: Checkpoint = (*next).into();
    let Ok(mut state) = ctx.lock() else {
        return false;
    };
    if state.deny_publish
        || state.pending.as_ref().map(|v| v.0) != Some(next)
        || !anchor_write(&state, next, None)
    {
        return false;
    }
    state.current = next;
    state.pending = None;
    state.publishes += 1;
    true
}
#[test]
fn native_c_facade_joins_existing_account_with_durable_independent_anchor_callbacks() {
    c_join_flow(0);
}
#[test]
fn native_viewer_recovery_handles_both_crash_positions_without_overwriting_foreign_entries() {
    c_join_flow(1);
    c_join_flow(2);
}
fn c_join_flow(crash: u8) {
    let f = Fixture::new();
    let old = f.ledger;
    drop(old);
    let admin_dir = f.directory.0.join("admin");
    directory(&admin_dir);
    let admin_path = admin_dir.join("membership.redb");
    std::fs::rename(f.directory.0.join("owner"), &admin_path).unwrap();
    let anchor = (f.prior).into();
    let selected = peer(&f.viewer).into();
    let administrator = peer(&f.host).into();
    let admin_text = admin_path.to_str().unwrap().as_bytes();
    let pending_path = f.directory.0.join("native/pending-personal.sealed");
    let pending_text = pending_path.to_str().unwrap().as_bytes();
    let listener = unsafe {
        ffi::bf_native_personal_join_host_listen(
            &*f.host.export_seed(),
            &*f.host_key,
            admin_text.as_ptr(),
            admin_text.len(),
            &anchor,
            &selected,
            b"[]".as_ptr(),
            2,
        )
    };
    assert!(!listener.is_null());
    let listener = unsafe { Box::from_raw(listener) };
    let pending = unsafe {
        ffi::bf_native_personal_join_prepare(
            &*f.viewer.export_seed(),
            &*f.viewer_key,
            pending_text.as_ptr(),
            pending_text.len(),
            &anchor,
            &administrator,
        )
    };
    assert!(!pending.is_null());
    let pending = unsafe { Box::from_raw(pending) };
    let n = unsafe { ffi::bf_native_personal_join_host_route(&*listener, std::ptr::null_mut(), 0) };
    assert!(n > 0);
    let mut route = vec![0; n];
    assert_eq!(
        unsafe { ffi::bf_native_personal_join_host_route(&*listener, route.as_mut_ptr(), n) },
        n
    );
    let mut route: PeerRoute = serde_json::from_slice(&route).unwrap();
    let port = route.direct_addresses[0].port();
    route.direct_addresses = vec![([127, 0, 0, 1], port).into()];
    let route = serde_json::to_vec(&route).unwrap();
    let host_store = Mutex::new(NativeAnchor {
        current: f.prior,
        pending: None,
        path: f.directory.0.join("independent-host.anchor"),
        key: wrap(&f.host_key),
        stages: 0,
        publishes: 0,
        stop_after_stage: false,
        deny_publish: false,
    });
    let phone_store = Mutex::new(NativeAnchor {
        current: f.prior,
        pending: None,
        path: f.directory.0.join("independent-phone.anchor"),
        key: wrap(&f.viewer_key),
        stages: 0,
        publishes: 0,
        stop_after_stage: crash == 1,
        deny_publish: crash == 2,
    });
    let current = std::thread::scope(|scope| {
        let host_ref = &*listener;
        let receive = scope.spawn(move || {
            let p = unsafe { ffi::bf_native_personal_join_host_receive(host_ref, 5000) };
            assert!(!p.is_null());
            unsafe { Box::from_raw(p) }
        });
        let offer = unsafe {
            ffi::bf_native_personal_join_begin(
                &*pending,
                route.as_ptr(),
                route.len(),
                b"[]".as_ptr(),
                2,
                5000,
            )
        };
        assert!(!offer.is_null());
        let offer = unsafe { Box::from_raw(offer) };
        let mut viewer_details = std::mem::MaybeUninit::uninit();
        assert!(unsafe {
            ffi::bf_native_personal_join_offer_details(&*offer, viewer_details.as_mut_ptr())
        });
        let viewer_details = unsafe { viewer_details.assume_init() };
        assert_eq!(std::mem::size_of::<ffi::NativeJoinDetails>(), 232);
        let submit = scope.spawn(move || {
            let p = unsafe { ffi::bf_native_personal_join_submit(&*offer, &viewer_details, 5000) };
            assert!(!p.is_null());
            unsafe { Box::from_raw(p) }
        });
        let review = receive.join().unwrap();
        let mut host_details = std::mem::MaybeUninit::uninit();
        assert!(unsafe {
            ffi::bf_native_personal_join_host_details(&*review, host_details.as_mut_ptr())
        });
        let host_details = unsafe { host_details.assume_init() };
        let mut current = std::mem::MaybeUninit::uninit();
        assert!(unsafe {
            ffi::bf_native_personal_join_host_confirm(
                &*review,
                &host_details,
                &host_store as *const Mutex<NativeAnchor> as *mut c_void,
                Some(c_stage),
                Some(c_publish),
                5000,
                current.as_mut_ptr(),
            )
        });
        let current = unsafe { current.assume_init() };
        let enrollment = submit.join().unwrap();
        let target = f.directory.0.join("native/membership.redb");
        let target = target.to_str().unwrap().as_bytes();
        let mut phone = std::mem::MaybeUninit::uninit();
        let committed = unsafe {
            ffi::bf_native_personal_join_commit(
                &*enrollment,
                &*f.viewer_key,
                target.as_ptr(),
                target.len(),
                &phone_store as *const Mutex<NativeAnchor> as *mut c_void,
                Some(c_stage),
                Some(c_publish),
                phone.as_mut_ptr(),
            )
        };
        if crash == 0 {
            assert!(committed)
        } else {
            assert!(!committed);
            let target_path = f.directory.0.join("native/membership.redb");
            assert!(target_path.exists() == (crash == 2));
            let (expected, public) = {
                let mut saved = phone_store.lock().unwrap();
                saved.stop_after_stage = false;
                saved.deny_publish = false;
                saved.pending.clone().unwrap()
            };
            // Reload the protected pending member, as a new process does after a kill.
            let resumed = unsafe {
                ffi::bf_native_personal_join_load(
                    &*f.viewer.export_seed(),
                    &*f.viewer_key,
                    pending_text.as_ptr(),
                    pending_text.len(),
                    &anchor,
                    &administrator,
                )
            };
            assert!(!resumed.is_null());
            let resumed = unsafe { Box::from_raw(resumed) };
            if crash == 1 {
                let mut options = std::fs::OpenOptions::new();
                options.create_new(true).write(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let mut foreign = options.open(&target_path).unwrap();
                foreign.write_all(b"foreign data").unwrap();
                drop(foreign);
                assert!(!unsafe {
                    ffi::bf_native_personal_join_recover_viewer(
                        &*resumed,
                        &*f.viewer_key,
                        target.as_ptr(),
                        target.len(),
                        &expected.into(),
                        public.as_ptr(),
                        public.len(),
                        &phone_store as *const Mutex<NativeAnchor> as *mut c_void,
                        Some(c_publish),
                        phone.as_mut_ptr(),
                    )
                });
                assert_eq!(std::fs::read(&target_path).unwrap(), b"foreign data");
                std::fs::remove_file(&target_path).unwrap();
                #[cfg(unix)]
                {
                    std::os::unix::fs::symlink(&admin_path, &target_path).unwrap();
                    assert!(!unsafe {
                        ffi::bf_native_personal_join_recover_viewer(
                            &*resumed,
                            &*f.viewer_key,
                            target.as_ptr(),
                            target.len(),
                            &expected.into(),
                            public.as_ptr(),
                            public.len(),
                            &phone_store as *const Mutex<NativeAnchor> as *mut c_void,
                            Some(c_publish),
                            phone.as_mut_ptr(),
                        )
                    });
                    assert!(
                        target_path
                            .symlink_metadata()
                            .unwrap()
                            .file_type()
                            .is_symlink()
                    );
                    std::fs::remove_file(&target_path).unwrap();
                }
            }
            assert!(unsafe {
                ffi::bf_native_personal_join_recover_viewer(
                    &*resumed,
                    &*f.viewer_key,
                    target.as_ptr(),
                    target.len(),
                    &expected.into(),
                    public.as_ptr(),
                    public.len(),
                    &phone_store as *const Mutex<NativeAnchor> as *mut c_void,
                    Some(c_publish),
                    phone.as_mut_ptr(),
                )
            });
        }
        let phone: Checkpoint = unsafe { phone.assume_init() }.into();
        assert!(phone == Checkpoint::from(current));
        current
    });
    let current: Checkpoint = current.into();
    assert!(current.sequence == f.prior.sequence + 1);
    assert!(!pending_path.exists());
    for store in [&host_store, &phone_store] {
        let store = store.lock().unwrap();
        assert!(
            store.current == current
                && store.pending.is_none()
                && store.stages == 1
                && store.publishes == 1
        );
        let bytes = std::fs::read(&store.path).unwrap();
        assert!(bytes.starts_with(b"BFCV"));
    }
    let reopened = Ledger::open(
        &f.directory.0.join("native/membership.redb"),
        wrap(&f.viewer_key),
        current,
        &f.viewer,
    )
    .unwrap();
    assert!(
        reopened
            .account()
            .active_role(&reopened.device_id().unwrap())
            == Some(mesh_connect::membership::Role::Personal)
    );
}

#[tokio::test]
async fn viewer_stage_uses_independent_prior_even_when_offer_has_advanced() {
    let mut f = Fixture::new();
    let pending = f.pending();
    let other_installation = DeviceIdentity::generate().unwrap();
    let other_member = DeviceIdentity::generate().unwrap();
    let request = mesh_connect::account::authority::Request::prepare(
        f.ledger.checkpoint().head,
        &other_member,
        &other_installation,
        mesh_connect::membership::Role::Personal,
    )
    .unwrap();
    let change = f
        .ledger
        .approve(mesh_connect::account::authority::Action::Enroll(Box::new(
            request,
        )))
        .unwrap();
    let offer_tip = f.ledger.commit(&change).unwrap();
    assert!(offer_tip.sequence == f.prior.sequence + 1);
    let intent = Mutex::new(None);
    let enrollment = exchange(
        &pending,
        &mut f.ledger,
        &f.host,
        &f.viewer,
        Mode::Success,
        &intent,
    )
    .await
    .unwrap();
    let target = enrollment.checkpoint();
    assert!(target.sequence == offer_tip.sequence + 1);
    enrollment
        .commit(
            &f.directory.0.join("native/membership.redb"),
            wrap(&f.viewer_key),
            |prior, next, _| {
                assert!(prior == f.prior && prior != offer_tip && next == target);
                Ok(())
            },
            |next| {
                assert!(next == target);
                Ok(())
            },
        )
        .unwrap();
}
