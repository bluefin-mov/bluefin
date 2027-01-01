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

mod browser {
    use super::*;
    use mesh_connect::{
        account::authority::{Account, Action, PublicKey, Recovery, Request, SessionProof},
        device_link_journal::Profile,
        membership::{
            BrowserFrame,
            consent::{BrowserJoin, SERVICE},
        },
    };

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Decision {
        Cancel,
        Personal,
        Changed,
        DifferentServer,
        Approve,
    }

    fn reopened(profile: &Profile) -> Profile {
        let saved = serde_json::to_vec(profile).unwrap();
        let restored: Profile = serde_json::from_slice(&saved).unwrap();
        restored.validate().unwrap();
        restored
    }

    struct Approval {
        directory: Work,
        path: PathBuf,
        admin: DeviceIdentity,
        key: Zeroizing<[u8; 32]>,
        initial: Checkpoint,
        kit: Recovery,
        paired: DeviceIdentity,
        installation: DeviceIdentity,
        profile: Profile,
        store: Mutex<NativeAnchor>,
        server: String,
    }

    // Redelivery must still check the independent current checkpoint.
    extern "C" fn publish(ctx: *mut c_void, next: *const NativeCheckpoint) -> bool {
        let Some(s) = (unsafe { ctx.cast::<Mutex<NativeAnchor>>().as_ref() }) else {
            return false;
        };
        let Some(next) = (unsafe { next.as_ref() }) else {
            return false;
        };
        {
            let Ok(anchor) = s.lock() else { return false };
            if anchor.pending.is_none() {
                return !anchor.deny_publish && anchor.current == (*next).into();
            }
        }
        c_publish(ctx, next)
    }

    impl Approval {
        fn new() -> Self {
            let f = Fixture::new();
            let path = f.directory.0.join("native/membership.redb");
            // Preserve the offline kit for the final physical-replacement model.
            let (ledger, kit) = Ledger::create(&path, wrap(&f.host_key), &f.host).unwrap();
            let initial = ledger.checkpoint();
            let store = Mutex::new(NativeAnchor {
                current: initial,
                pending: None,
                path: f.directory.0.join("independent.anchor"),
                key: VaultKey::generate().unwrap(),
                stages: 0,
                publishes: 0,
                stop_after_stage: false,
                deny_publish: false,
            });
            Self {
                directory: f.directory,
                path,
                admin: f.host,
                key: f.host_key,
                initial,
                kit,
                installation: DeviceIdentity::generate().unwrap(),
                profile: Profile::new(*f.viewer.export_seed()),
                paired: f.viewer,
                store,
                server: "dc".repeat(32),
            }
        }

        fn tip(&self) -> Checkpoint {
            self.store.lock().unwrap().current
        }
        fn ledger(&self) -> Ledger {
            Ledger::open(&self.path, wrap(&self.key), self.tip(), &self.admin).unwrap()
        }

        fn review(&mut self, decision: Decision, expected: bool) -> [u8; 32] {
            let name = self.path.as_os_str().as_encoded_bytes();
            let pin = self.tip().into();
            let server = self.server.as_bytes();
            let peer_pin = peer(&self.paired).into();
            let listener = unsafe {
                ffi::bf_native_browser_join_host_listen(
                    &*self.admin.export_seed(),
                    &*self.key,
                    name.as_ptr(),
                    name.len(),
                    &pin,
                    &peer_pin,
                    b"[]".as_ptr(),
                    2,
                    server.as_ptr(),
                    server.len(),
                )
            };
            assert!(!listener.is_null());
            let listener = unsafe { Box::from_raw(listener) };
            let mut buf = [0; 8192];
            let n = unsafe {
                ffi::bf_native_personal_join_host_route(&*listener, buf.as_mut_ptr(), buf.len())
            };
            let mut route: PeerRoute = serde_json::from_slice(&buf[..n]).unwrap();
            assert!(route.peer == peer(&self.admin));
            route.direct_addresses =
                vec![([127, 0, 0, 1], route.direct_addresses[0].port()).into()];
            let address = route.address(SERVICE).unwrap();
            let installation = &self.installation;
            let paired = &self.paired;
            let profile = &mut self.profile;
            let ctx = std::ptr::from_ref(&self.store).cast_mut().cast();
            std::thread::scope(|scope| {
                let join = scope.spawn(|| {
                    personal_custody::io(|runtime| {
                        runtime.block_on(async {
                            let endpoint = PqcEndpoint::client(paired).await?;
                            let mut channel = endpoint.connect_server(&address).await?;
                            let join =
                                BrowserJoin::prepare(profile, installation, &mut channel).await?;
                            *profile = reopened(profile);
                            let result = join.finish(profile, &mut channel).await;
                            channel.close().await;
                            endpoint.close().await;
                            result
                        })
                    })
                });
                let handle =
                    unsafe { ffi::bf_native_personal_join_host_receive(&*listener, 10_000) };
                assert!(!handle.is_null());
                let handle = unsafe { Box::from_raw(handle) };
                let mut details = std::mem::MaybeUninit::uninit();
                let wrong = "ca".repeat(32);
                unsafe {
                    assert!(!ffi::bf_native_personal_join_host_details(
                        &*handle,
                        details.as_mut_ptr()
                    ));
                    assert!(!ffi::bf_native_browser_join_host_details(
                        &*handle,
                        wrong.as_ptr(),
                        wrong.len(),
                        details.as_mut_ptr()
                    ));
                    assert!(ffi::bf_native_browser_join_host_details(
                        &*handle,
                        server.as_ptr(),
                        server.len(),
                        details.as_mut_ptr()
                    ));
                }
                let mut details = unsafe { details.assume_init() };
                assert!(Checkpoint::from(details.current) == Checkpoint::from(pin));
                assert!(Peer::from(details.paired) == peer(paired));
                assert!(details.installation == PublicKey::of(installation).unwrap().id());
                assert!(details.member != details.installation && details.decision != [0; 32]);
                let original = details;
                let mut output = std::mem::MaybeUninit::uninit();
                if decision == Decision::Cancel {
                    unsafe { ffi::bf_native_personal_join_host_review_cancel(&*handle) };
                }
                if decision == Decision::Changed {
                    details.installation[0] ^= 1;
                }
                let selected = if decision == Decision::DifferentServer {
                    wrong.as_bytes()
                } else {
                    server
                };
                let ok = unsafe {
                    if decision == Decision::Personal {
                        ffi::bf_native_personal_join_host_confirm(
                            &*handle,
                            &details,
                            ctx,
                            Some(c_stage),
                            Some(publish),
                            5000,
                            output.as_mut_ptr(),
                        )
                    } else {
                        ffi::bf_native_browser_join_host_confirm(
                            &*handle,
                            &details,
                            selected.as_ptr(),
                            selected.len(),
                            ctx,
                            Some(c_stage),
                            Some(publish),
                            5000,
                            output.as_mut_ptr(),
                        )
                    }
                };
                assert_eq!(ok, expected);
                assert!(!unsafe {
                    ffi::bf_native_browser_join_host_confirm(
                        &*handle,
                        &original,
                        server.as_ptr(),
                        server.len(),
                        ctx,
                        Some(c_stage),
                        Some(publish),
                        5000,
                        output.as_mut_ptr(),
                    )
                });
                assert_eq!(join.join().unwrap().is_ok(), expected);
                original.member
            })
        }

        fn reconcile(&self) {
            let prior = self.tip();
            let (next, evidence) = self.store.lock().unwrap().pending.clone().unwrap();
            let name = self.path.as_os_str().as_encoded_bytes();
            let ctx = std::ptr::from_ref(&self.store).cast_mut().cast();
            let mut output = std::mem::MaybeUninit::uninit();
            unsafe {
                assert!(!ffi::bf_native_personal_join_reconcile_host(
                    &*self.admin.export_seed(),
                    &*self.key,
                    name.as_ptr(),
                    name.len(),
                    &prior.into(),
                    &next.into(),
                    evidence.as_ptr(),
                    evidence.len(),
                    ctx,
                    Some(publish),
                    output.as_mut_ptr()
                ));
                let mut wrong = next;
                wrong.head[0] ^= 1;
                assert!(!ffi::bf_native_browser_join_reconcile_host(
                    &*self.admin.export_seed(),
                    &*self.key,
                    name.as_ptr(),
                    name.len(),
                    &prior.into(),
                    &wrong.into(),
                    evidence.as_ptr(),
                    evidence.len(),
                    ctx,
                    Some(publish),
                    output.as_mut_ptr()
                ));
                assert!(ffi::bf_native_browser_join_reconcile_host(
                    &*self.admin.export_seed(),
                    &*self.key,
                    name.as_ptr(),
                    name.len(),
                    &prior.into(),
                    &next.into(),
                    evidence.as_ptr(),
                    evidence.len(),
                    ctx,
                    Some(publish),
                    output.as_mut_ptr()
                ));
                assert!(Checkpoint::from(output.assume_init()) == next);
            }
            assert!(self.tip() == next);
        }

        // Exercise the same challenge and verifier used by the provisioned
        // library receiver. Never install a policy or grant in a real account.
        fn admit(&self, account: &Account, profile: &Profile, allow: bool) {
            personal_custody::io(|runtime| {
                runtime.block_on(async {
                    let nas = DeviceIdentity::generate()?;
                    let server = PqcEndpoint::server(
                        &nas,
                        ([127, 0, 0, 1], 0).into(),
                        vec![],
                        "bluefin/connect/1",
                    )
                    .await?;
                    let client = PqcEndpoint::client(&self.installation).await?;
                    let address = server.server_address()?;
                    let mut stale = None;
                    for _ in 0..2 {
                        let (c, s) =
                            tokio::try_join!(client.connect_server(&address), server.accept())?;
                        let (mut c, mut s) = (c, s);
                        let browser =
                            profile.admit_browser_library(&self.server, &self.installation, &mut c);
                        let verifier = async {
                            let binding = s.binding();
                            s.send(&BrowserFrame::MembershipV1 {
                                account: account.id(),
                                head: account.head(),
                                binding,
                            })
                            .await?;
                            let proof: SessionProof = s.receive().await?;
                            if let Some(old) = stale.replace(proof) {
                                assert!(account.authenticate(&s, &old).is_err());
                            }
                            let proof = stale.as_ref().unwrap();
                            let mut without = serde_json::to_value(proof).unwrap();
                            assert!(
                                without
                                    .as_object_mut()
                                    .unwrap()
                                    .remove("browser_enrollment")
                                    .is_some()
                            );
                            let stripped: SessionProof = serde_json::from_value(without).unwrap();
                            assert!(account.authenticate(&s, &stripped).is_err());
                            if allow {
                                assert!(account.authenticate(&s, proof)?.role() == Role::Browser);
                                s.send(&BrowserFrame::VerifiedV1 { binding }).await?;
                            } else {
                                assert!(account.authenticate(&s, proof).is_err());
                                s.abort();
                            }
                            Ok::<_, Error>(())
                        };
                        let (admission, check) = tokio::join!(browser, verifier);
                        check?;
                        assert_eq!(admission.is_ok(), allow);
                    }
                    tokio::join!(server.close(), client.close());
                    Ok(())
                })
            })
            .unwrap();
        }
    }

    #[test]
    fn native_browser_consent_is_role_target_installation_and_cancellation_bound() {
        let mut owner = Approval::new();
        for decision in [
            Decision::Personal,
            Decision::Changed,
            Decision::DifferentServer,
            Decision::Cancel,
        ] {
            owner.review(decision, false);
            assert!(owner.ledger().checkpoint() == owner.initial);
            assert!(owner.profile.browser_pin(&owner.server).is_none());
            assert_eq!(owner.store.lock().unwrap().stages, 0);
        }
    }

    #[test]
    fn browser_reconciles_only_its_staged_transition_before_and_after_commit() {
        for before_commit in [true, false] {
            let mut owner = Approval::new();
            {
                let mut store = owner.store.lock().unwrap();
                store.stop_after_stage = before_commit;
                store.deny_publish = !before_commit;
            }
            let member = owner.review(Decision::Approve, false);
            assert!(owner.profile.browser_pin(&owner.server).is_none());
            assert!(owner.tip() == owner.initial);
            owner.store.lock().unwrap().deny_publish = false;
            owner.reconcile();
            let target = owner.tip();
            assert!(owner.review(Decision::Approve, true) == member);
            assert!(owner.tip() == target);
            assert_eq!(owner.store.lock().unwrap().stages, 1);
            assert!(
                owner.profile.browser_pin(&owner.server)
                    == Some((target.account, Some(target.head)))
            );
        }
    }

    #[test]
    fn browser_receipt_survives_restart_and_later_changes_but_not_replacement() {
        let mut owner = Approval::new();
        let member = owner.review(Decision::Approve, true);
        let approved = owner.tip();
        let mut ledger = owner.ledger();
        assert!(ledger.account().active_role(&member) == Some(Role::Browser));
        assert!(
            !ledger
                .account()
                .personal_endpoint(peer(&owner.installation).endpoint_id)
        );
        let new_member = DeviceIdentity::generate().unwrap();
        let new_installation = DeviceIdentity::generate().unwrap();
        let request = Request::prepare(
            approved.head,
            &new_member,
            &new_installation,
            Role::Personal,
        )
        .unwrap();
        let change = ledger.approve(Action::Enroll(Box::new(request))).unwrap();
        let current = ledger.commit(&change).unwrap();
        let verified = ledger
            .history(3)
            .unwrap()
            .verify_extension(approved, current)
            .unwrap();
        drop(ledger);
        owner.store.lock().unwrap().current = current;
        owner.store.lock().unwrap().deny_publish = true;
        owner.review(Decision::Approve, false);
        owner.store.lock().unwrap().deny_publish = false;
        assert!(owner.review(Decision::Approve, true) == member);
        assert!(owner.tip() == current);
        let profile = reopened(&owner.profile);
        assert!(
            profile.browser_pin(&owner.server) == Some((approved.account, Some(approved.head)))
        );
        owner.admit(&verified, &profile, true);
        let mut other = serde_json::to_value(&profile).unwrap();
        other["browser_enrollments"][&owner.server] = serde_json::json!(current.head);
        let wrong: Profile = serde_json::from_value(other).unwrap();
        owner.admit(&verified, &wrong, false);
        let history = owner.ledger().history(3).unwrap();
        let restored = Ledger::restore(
            &owner.directory.0.join("replacement"),
            VaultKey::generate().unwrap(),
            &DeviceIdentity::generate().unwrap(),
            current,
            history,
            &owner.kit,
        )
        .unwrap();
        assert!(restored.checkpoint().account == owner.initial.account);
        assert!(restored.account().active_role(&member).is_none());
        owner.admit(restored.account(), &profile, false);
    }
}
