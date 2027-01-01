//! Operational fixture through the same C runner used by NativeRemoteVideo.
//! No external server, relay, OS capture/input or production identity is used.
use super::*;
use mesh_connect::{
    account::{
        authority::{
            Action, PublicKey, Request,
            ledger::{Checkpoint, History},
        },
        vault::VaultKey,
    },
    resource_grant::{Grant, Liveness, Scope, Subject},
};
use personal_review::{NativeApproval, PersonalReview};
use std::{ffi::c_void, path::PathBuf, sync::atomic::AtomicUsize};

struct Fixture {
    directory: PathBuf,
    current: Checkpoint,
    host: DeviceIdentity,
    viewer: DeviceIdentity,
    host_wrap: Zeroizing<[u8; 32]>,
    viewer_wrap: Zeroizing<[u8; 32]>,
}
impl Fixture {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "bf-native-abi-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        let host = DeviceIdentity::generate().unwrap();
        let viewer = DeviceIdentity::generate().unwrap();
        let h = VaultKey::generate().unwrap();
        let host_wrap = Zeroizing::new(*h.for_storage());
        let v = VaultKey::generate().unwrap();
        let viewer_wrap = Zeroizing::new(*v.for_storage());
        let (mut ledger, _) = Ledger::create(&directory.join("host"), h, &host).unwrap();
        let member = DeviceIdentity::generate().unwrap();
        let request =
            Request::prepare(ledger.checkpoint().head, &member, &viewer, Role::Personal).unwrap();
        let change = ledger.approve(Action::Enroll(Box::new(request))).unwrap();
        let current = ledger.commit(&change).unwrap();
        let other = Ledger::join(
            &directory.join("viewer"),
            v,
            member,
            &viewer,
            current,
            ledger.public_root(),
            (1..=current.sequence).map(|i| ledger.change(i)),
        )
        .unwrap();
        drop(other);
        drop(ledger);
        Self {
            directory,
            current,
            host,
            viewer,
            host_wrap,
            viewer_wrap,
        }
    }
    fn peer(&self, host: bool) -> Peer {
        let key = if host { &self.host } else { &self.viewer };
        Peer {
            endpoint_id: key.listener_endpoint_id().unwrap(),
            certificate_sha256: key.certificate_sha256(),
        }
    }
    fn policy(&self) -> Policy {
        let owner = Subject {
            account: self.current.account,
            endpoint: self.peer(true).endpoint_id,
        };
        let subject = Subject {
            account: self.current.account,
            endpoint: self.peer(false).endpoint_id,
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        Policy {
            current: self.current,
            grants: [Scope::RemoteView, Scope::RemoteInput, Scope::RemoteAudio]
                .into_iter()
                .enumerate()
                .map(|(i, scope)| {
                    (
                        Grant {
                            id: [10 + i as u8; 32],
                            issuer: owner,
                            subject,
                            resource: owner.endpoint,
                            generation: 1,
                            scope,
                            not_before_ms: now - 1,
                            expires_ms: now + 60_000,
                        },
                        Liveness::Active { generation: 1 },
                    )
                })
                .collect(),
        }
    }
    fn approval(
        &self,
        hosting: bool,
        policy: tokio::sync::watch::Receiver<Policy>,
    ) -> Box<NativeApproval> {
        let (name, key, device) = if hosting {
            ("host", &self.host_wrap, &self.host)
        } else {
            ("viewer", &self.viewer_wrap, &self.viewer)
        };
        // Current checkpoint is independently retained by the fixture, not read from the candidate file.
        let review = if hosting {
            // Reuse the same already-reopened ledger supplied by the existing
            // desktop custody adapter, with no new key or account conversion.
            let ledger = Arc::new(
                Ledger::open(
                    &self.directory.join(name),
                    VaultKey::from_bytes(key.clone()).unwrap(),
                    self.current,
                    device,
                )
                .unwrap(),
            );
            PersonalReview::from_existing(
                device.clone(),
                ledger,
                self.current,
                policy,
                self.peer(false),
                ScreenRole::Share,
                Permissions::new(3).unwrap(),
            )
            .unwrap()
        } else {
            PersonalReview::reopen(
                device.clone(),
                &self.directory.join(name),
                VaultKey::from_bytes(key.clone()).unwrap(),
                self.current,
                policy,
                self.peer(true),
                ScreenRole::View,
                Permissions::new(3).unwrap(),
            )
            .unwrap()
        };
        let details = review.details();
        NativeApproval::confirm(review, details).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn malformed_native_attempt_consumes_consent_and_claim_owns_authority() {
    let fixture = Fixture::new();
    let (_publisher, policy) = tokio::sync::watch::channel(fixture.policy());
    let approval = fixture.approval(false, policy.clone());
    let result = unsafe {
        bridge::bf_native_run_personal(
            std::ptr::null(),
            &*approval,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            0,
            std::ptr::null_mut(),
            None,
            None,
            None,
            255,
            None,
        )
    };
    assert!(!result);
    assert!(approval.claim().is_err());
    drop(approval);
    let approval = fixture.approval(false, policy);
    let owner = approval.claim().unwrap();
    assert!(approval.claim().is_err());
    drop(approval); // The claimed authority, not the opaque handle, owns the reopened ledger.
    assert!(owner.pin().unwrap() == fixture.peer(false));
    drop(owner);
}

#[test]
fn simultaneous_claims_cannot_duplicate_a_native_review() {
    let fixture = Fixture::new();
    let (_publisher, policy) = tokio::sync::watch::channel(fixture.policy());
    let approval: Arc<NativeApproval> = Arc::from(fixture.approval(false, policy));
    let barrier = Arc::new(std::sync::Barrier::new(3));
    let wins = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            let approval = approval.clone();
            let barrier = barrier.clone();
            let wins = &wins;
            scope.spawn(move || {
                barrier.wait();
                if approval.claim().is_ok() {
                    wins.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
        barrier.wait();
    });
    assert_eq!(wins.load(Ordering::SeqCst), 1);
    assert!(approval.claim().is_err());
}

#[test]
fn existing_custody_review_refuses_rollback_and_revoked_members() {
    let fixture = Fixture::new();
    let mut host = Ledger::open(
        &fixture.directory.join("host"),
        VaultKey::from_bytes(fixture.host_wrap.clone()).unwrap(),
        fixture.current,
        &fixture.host,
    )
    .unwrap();
    let mut viewer = Ledger::open(
        &fixture.directory.join("viewer"),
        VaultKey::from_bytes(fixture.viewer_wrap.clone()).unwrap(),
        fixture.current,
        &fixture.viewer,
    )
    .unwrap();
    let mut wrong = fixture.current;
    wrong.head[0] ^= 1;
    let (_publisher, policy) = tokio::sync::watch::channel(fixture.policy());
    // A valid open ledger alone cannot override the independent account head.
    let view = Arc::new(viewer);
    assert!(
        PersonalReview::from_existing(
            fixture.viewer.clone(),
            view.clone(),
            wrong,
            policy,
            fixture.peer(true),
            ScreenRole::View,
            Permissions::default()
        )
        .is_err()
    );
    viewer = Arc::try_unwrap(view).ok().unwrap();
    let withdrawal = host
        .approve(Action::Revoke(viewer.device_id().unwrap()))
        .unwrap();
    let current = host.commit(&withdrawal).unwrap();
    assert!(viewer.commit(&withdrawal).unwrap() == current);
    let mut live = fixture.policy();
    live.current = current;
    let (_publisher, policy) = tokio::sync::watch::channel(live);
    let viewer = Arc::new(viewer);
    assert!(
        PersonalReview::from_existing(
            fixture.viewer.clone(),
            viewer.clone(),
            current,
            policy,
            fixture.peer(true),
            ScreenRole::View,
            Permissions::default()
        )
        .is_err()
    );
    drop(viewer);
    drop(host);
    assert!(
        Ledger::open(
            &fixture.directory.join("viewer"),
            VaultKey::from_bytes(fixture.viewer_wrap.clone()).unwrap(),
            fixture.current,
            &fixture.viewer
        )
        .is_err()
    );
    // Refusal neither regenerates a credential nor rolls back the durable revocation.
    let revoked = Ledger::open(
        &fixture.directory.join("viewer"),
        VaultKey::from_bytes(fixture.viewer_wrap.clone()).unwrap(),
        current,
        &fixture.viewer,
    )
    .unwrap();
    assert!(
        revoked
            .account()
            .active_role(&revoked.device_id().unwrap())
            .is_none()
    );
}

struct Surface {
    call: Arc<Call>,
    bound: Option<std::sync::mpsc::Sender<Vec<u8>>>,
    ready: AtomicBool,
    frames: AtomicUsize,
    sound: AtomicUsize,
    input: AtomicUsize,
    invalid: AtomicBool,
    hosting: bool,
}
extern "C" fn route(ctx: *mut c_void, bytes: *const u8, count: usize) {
    let surface = unsafe { &*(ctx as *const Surface) };
    if let Some(tx) = &surface.bound {
        let _ = tx.send(unsafe { std::slice::from_raw_parts(bytes, count) }.to_vec());
    }
}
extern "C" fn ready(ctx: *mut c_void, _: i32, _: u64) {
    let surface = unsafe { &*(ctx as *const Surface) };
    surface.ready.store(true, Ordering::Release);
    if surface.call.permissions().bits() != 3 {
        surface.invalid.store(true, Ordering::Release);
        return;
    }
    if surface.hosting {
        if !surface.call.submit(super::tests::keyframe()) || !surface.call.audio(0, &[0; 1920]) {
            surface.invalid.store(true, Ordering::Release);
        }
    }
}
extern "C" fn render(
    ctx: *mut c_void,
    _: i64,
    _: *const u8,
    sps: usize,
    _: *const u8,
    pps: usize,
    _: *const u8,
    packet: usize,
) -> bool {
    let surface = unsafe { &*(ctx as *const Surface) };
    if sps == 0 || pps == 0 || packet == 0 {
        surface.invalid.store(true, Ordering::Release);
        return false;
    }
    surface.frames.fetch_add(1, Ordering::AcqRel);
    true
}
extern "C" fn service(ctx: *mut c_void, pts: i64, _: *const u8, count: usize) -> bool {
    let surface = unsafe { &*(ctx as *const Surface) };
    if surface.hosting {
        if pts != 0 {
            surface.invalid.store(true, Ordering::Release);
        }
        surface.input.fetch_add(1, Ordering::AcqRel);
    } else {
        if count != 1920 {
            surface.invalid.store(true, Ordering::Release);
        }
        surface.sound.fetch_add(1, Ordering::AcqRel);
    }
    true
}

#[test]
fn c_abi_personal_stream_delivers_native_picture_audio_input_and_retires() {
    let fixture = Fixture::new();
    let (publisher, policy) = tokio::sync::watch::channel(fixture.policy());
    let host_approval = fixture.approval(true, policy.clone());
    let viewer_approval = fixture.approval(false, policy);
    let (tx, rx) = std::sync::mpsc::channel();
    let host = Surface {
        call: Arc::default(),
        bound: Some(tx),
        ready: AtomicBool::new(false),
        frames: AtomicUsize::new(0),
        sound: AtomicUsize::new(0),
        input: AtomicUsize::new(0),
        invalid: AtomicBool::new(false),
        hosting: true,
    };
    let viewer = Surface {
        call: Arc::default(),
        bound: None,
        ready: AtomicBool::new(false),
        frames: AtomicUsize::new(0),
        sound: AtomicUsize::new(0),
        input: AtomicUsize::new(0),
        invalid: AtomicBool::new(false),
        hosting: false,
    };
    // Only the host's selected peer identity is used for its listener. Relay list is explicitly empty.
    let selected = serde_json::to_vec(&PeerRoute {
        peer: fixture.peer(false),
        relay_urls: vec![],
        direct_addresses: vec!["127.0.0.1:9".parse().unwrap()],
    })
    .unwrap();
    std::thread::scope(|scope| {
        let hosting = scope.spawn(|| unsafe {
            bridge::bf_native_run_personal(
                &host.call,
                &*host_approval,
                selected.as_ptr(),
                selected.len(),
                b"[]".as_ptr(),
                2,
                60,
                &host as *const Surface as *mut c_void,
                Some(route),
                Some(ready),
                None,
                3,
                Some(service),
            )
        });
        let published = match rx.recv_timeout(std::time::Duration::from_secs(8)) {
            Ok(route) => route,
            Err(error) => {
                host.call.revoke();
                let _ = hosting.join();
                panic!("native host did not publish: {error}");
            }
        };
        // Keep this qualification on loopback even on a multihomed NAS.
        let mut loopback: PeerRoute = serde_json::from_slice(&published).unwrap();
        assert!(loopback.relay_urls.is_empty());
        let port = loopback.direct_addresses.first().unwrap().port();
        loopback.direct_addresses = vec![([127, 0, 0, 1], port).into()];
        let published = serde_json::to_vec(&loopback).unwrap();
        let viewer_ref = &viewer;
        let approval_ref = &*viewer_approval;
        let viewing = scope.spawn(move || unsafe {
            bridge::bf_native_run_personal(
                &viewer_ref.call,
                approval_ref,
                published.as_ptr(),
                published.len(),
                b"[]".as_ptr(),
                2,
                0,
                viewer_ref as *const Surface as *mut c_void,
                None,
                Some(ready),
                Some(render),
                3,
                Some(service),
            )
        });
        let start = Instant::now();
        let mut input = false;
        while start.elapsed() < std::time::Duration::from_secs(8) {
            if viewer.frames.load(Ordering::Acquire) > 0 && !input {
                input = viewer.call.input(&[4, 0, 12, 23, 34]);
            }
            if input
                && host.input.load(Ordering::Acquire) > 0
                && viewer.sound.load(Ordering::Acquire) > 0
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let mut retired = fixture.policy();
        retired
            .grants
            .iter_mut()
            .for_each(|(_, state)| *state = Liveness::Revoked);
        publisher.send(retired).unwrap();
        // Restoration cannot resurrect either active lease or the consumed foreground approval.
        publisher.send(fixture.policy()).unwrap();
        let withdrawal = Instant::now();
        while withdrawal.elapsed() < std::time::Duration::from_secs(2)
            && !(host.call.ended() && viewer.call.ended())
        {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let naturally_retired = host.call.ended() && viewer.call.ended();
        host.call.revoke();
        viewer.call.revoke();
        let _ = hosting.join().unwrap();
        let _ = viewing.join().unwrap();
        assert!(
            naturally_retired,
            "withdrawal must retire both C ABI calls without a manual stop"
        );
        assert!(host.ready.load(Ordering::Acquire) && viewer.ready.load(Ordering::Acquire));
        assert!(input && host.input.load(Ordering::Acquire) > 0);
        assert_eq!(viewer.frames.load(Ordering::Acquire), 1);
        assert_eq!(viewer.sound.load(Ordering::Acquire), 1);
        assert!(!host.invalid.load(Ordering::Acquire) && !viewer.invalid.load(Ordering::Acquire));
    });
    assert!(host.call.ended() && viewer.call.ended());
    assert_eq!(
        host.call.permissions().bits() | viewer.call.permissions().bits(),
        0
    );
    assert!(!host.call.submit(super::tests::keyframe()) && !viewer.call.input(&[4, 0, 12, 23, 34]));
    assert!(host_approval.claim().is_err() && viewer_approval.claim().is_err());
}

// Existing authorized enrollment/custody and preflight through the public C ABI.
use crate::personal_custody as custody;
struct PrivateDir(PathBuf);
impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn private_directory(path: &std::path::Path) {
    std::fs::create_dir(path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
}
struct AppleAccountFixture {
    host: Box<custody::Custody>,
    viewer: Box<custody::Custody>,
    host_pin: Peer,
    viewer_pin: Peer,
    tip: custody::NativeCheckpoint,
    host_seed: Zeroizing<[u8; 32]>,
    viewer_seed: Zeroizing<[u8; 32]>,
    member_seed: Zeroizing<[u8; 32]>,
    wrapping: Zeroizing<[u8; 32]>,
    public: Vec<u8>,
    directory: PrivateDir,
}
impl AppleAccountFixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "bf-apple-custody-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        private_directory(&root);
        let root = root.canonicalize().unwrap();
        let h = root.join("host");
        let v = root.join("viewer");
        private_directory(&h);
        private_directory(&v);
        let host = DeviceIdentity::generate().unwrap();
        let viewer = DeviceIdentity::generate().unwrap();
        let member = DeviceIdentity::generate().unwrap();
        let wrapping = VaultKey::generate().unwrap();
        let wrapping = Zeroizing::new(*wrapping.for_storage());
        let (mut authority, _) = Ledger::create(
            &h.join("membership.redb"),
            VaultKey::from_bytes(wrapping.clone()).unwrap(),
            &host,
        )
        .unwrap();
        let request = Request::prepare(
            authority.checkpoint().head,
            &member,
            &viewer,
            Role::Personal,
        )
        .unwrap();
        let change = authority
            .approve(Action::Enroll(Box::new(request)))
            .unwrap();
        let current = authority.commit(&change).unwrap();
        let records: Vec<_> = (1..=current.sequence)
            .map(|i| authority.change(i).unwrap())
            .collect();
        let public = serde_json::to_vec(
            &serde_json::json!({"root":authority.public_root(),"changes":records}),
        )
        .unwrap();
        drop(authority);
        let tip: custody::NativeCheckpoint = current.into();
        let viewer_seed = Zeroizing::new(*viewer.export_seed());
        let member_seed = Zeroizing::new(*member.export_seed());
        let path = v.join("membership.redb");
        let path = path.to_str().unwrap().as_bytes();
        assert!(unsafe {
            custody::bf_native_personal_enroll(
                &*viewer_seed,
                &*member_seed,
                &*wrapping,
                path.as_ptr(),
                path.len(),
                &tip,
                public.as_ptr(),
                public.len(),
            )
        });
        assert!(!unsafe {
            custody::bf_native_personal_enroll(
                &*viewer_seed,
                &*member_seed,
                &*wrapping,
                path.as_ptr(),
                path.len(),
                &tip,
                public.as_ptr(),
                public.len(),
            )
        });
        let hp = h.join("membership.redb");
        let hp = hp.to_str().unwrap().as_bytes();
        let host_ptr = unsafe {
            custody::bf_native_personal_open(
                &*host.export_seed(),
                &*wrapping,
                hp.as_ptr(),
                hp.len(),
                &tip,
            )
        };
        let viewer_ptr = unsafe {
            custody::bf_native_personal_open(
                &*viewer_seed,
                &*wrapping,
                path.as_ptr(),
                path.len(),
                &tip,
            )
        };
        assert!(!host_ptr.is_null() && !viewer_ptr.is_null());
        Self {
            host: unsafe { Box::from_raw(host_ptr) },
            viewer: unsafe { Box::from_raw(viewer_ptr) },
            host_pin: Peer {
                endpoint_id: host.listener_endpoint_id().unwrap(),
                certificate_sha256: host.certificate_sha256(),
            },
            viewer_pin: Peer {
                endpoint_id: viewer.listener_endpoint_id().unwrap(),
                certificate_sha256: viewer.certificate_sha256(),
            },
            tip,
            host_seed: host.export_seed(),
            viewer_seed,
            member_seed,
            wrapping,
            public,
            directory: PrivateDir(root),
        }
    }
    fn share(&self) -> Box<custody::NativePolicy> {
        let p = unsafe {
            custody::bf_native_personal_share_policy(
                &*self.host,
                &self.viewer_pin.into(),
                3,
                3_600_000,
            )
        };
        assert!(!p.is_null());
        unsafe { Box::from_raw(p) }
    }
}
fn confirmed(
    custody: &custody::Custody,
    policy: &custody::NativePolicy,
    peer: Peer,
    role: u8,
) -> Box<NativeApproval> {
    let review =
        unsafe { custody::bf_native_personal_prepare(custody, policy, &peer.into(), role, 3) };
    assert!(!review.is_null());
    let mut details = std::mem::MaybeUninit::uninit();
    assert!(unsafe { custody::bf_native_personal_review_details(review, details.as_mut_ptr()) });
    let details = unsafe { details.assume_init() };
    let approval = unsafe { custody::bf_native_personal_review_confirm(review, &details) };
    assert!(!approval.is_null());
    assert!(unsafe { custody::bf_native_personal_review_confirm(review, &details) }.is_null());
    unsafe {
        custody::bf_native_personal_review_free(review);
        Box::from_raw(approval)
    }
}
#[test]
fn apple_custody_refuses_unknown_imports_rollback_and_wrong_installation() {
    let fixture = AppleAccountFixture::new();
    let root = fixture.directory.0.join("bad");
    private_directory(&root);
    let path = root.join("membership.redb");
    let path = path.to_str().unwrap().as_bytes();
    let wrong = Zeroizing::new([17; 32]);
    assert!(!unsafe {
        custody::bf_native_personal_enroll(
            &*fixture.viewer_seed,
            &*wrong,
            &*fixture.wrapping,
            path.as_ptr(),
            path.len(),
            &fixture.tip,
            fixture.public.as_ptr(),
            fixture.public.len(),
        )
    });
    assert!(!root.join("membership.redb").exists());
    let mut tip = fixture.tip;
    tip.head[0] ^= 1;
    assert!(!unsafe {
        custody::bf_native_personal_enroll(
            &*fixture.viewer_seed,
            &*fixture.member_seed,
            &*fixture.wrapping,
            path.as_ptr(),
            path.len(),
            &tip,
            fixture.public.as_ptr(),
            fixture.public.len(),
        )
    });
    assert!(!root.join("membership.redb").exists());
    let original = fixture.directory.0.join("viewer/membership.redb");
    let path = original.to_str().unwrap().as_bytes();
    assert!(
        unsafe {
            custody::bf_native_personal_open(
                &*wrong,
                &*fixture.wrapping,
                path.as_ptr(),
                path.len(),
                &fixture.tip,
            )
        }
        .is_null()
    );
    assert!(
        unsafe {
            custody::bf_native_personal_open(
                &*fixture.viewer_seed,
                &*wrong,
                path.as_ptr(),
                path.len(),
                &fixture.tip,
            )
        }
        .is_null()
    );
    assert!(
        unsafe {
            custody::bf_native_personal_open(
                &*fixture.viewer_seed,
                &*fixture.wrapping,
                path.as_ptr(),
                path.len(),
                &tip,
            )
        }
        .is_null()
    );
}
#[test]
fn signed_policy_is_pinned_bounded_and_revoke_isolated() {
    let fixture = AppleAccountFixture::new();
    let one = fixture.share();
    let other = fixture.share();
    let receipt = one.receipt().unwrap().to_vec();
    let view = fixture
        .viewer
        .view_policy(fixture.host_pin, &receipt)
        .unwrap();
    let review = fixture
        .viewer
        .prepare(
            &view,
            fixture.host_pin,
            ScreenRole::View,
            Permissions::new(3).unwrap(),
        )
        .unwrap();
    let mut meta = std::mem::MaybeUninit::uninit();
    assert!(unsafe { custody::bf_native_personal_policy_details(&view, meta.as_mut_ptr()) });
    let meta = unsafe { meta.assume_init() };
    assert_eq!(meta.role, 0);
    assert_eq!(meta.rights, 3);
    assert_eq!(meta.reserved, [0; 6]);
    let pending_host = fixture
        .host
        .prepare(
            &one,
            fixture.viewer_pin,
            ScreenRole::Share,
            Permissions::new(3).unwrap(),
        )
        .unwrap();
    let host_details = pending_host.details().unwrap();
    let mut wrong = fixture.host_pin;
    wrong.certificate_sha256[0] ^= 1;
    assert!(fixture.viewer.view_policy(wrong, &receipt).is_err());
    let mut corrupt = receipt.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    assert!(
        fixture
            .viewer
            .view_policy(fixture.host_pin, &corrupt)
            .is_err()
    );
    assert!(
        fixture
            .host
            .share_policy(fixture.viewer_pin, Permissions::default(), 14_400_001)
            .is_err()
    );
    assert!(
        fixture
            .host
            .share_policy(fixture.viewer_pin, Permissions::default(), 0)
            .is_err()
    );
    let before = Instant::now();
    one.revoke();
    assert!(before.elapsed() < std::time::Duration::from_millis(500));
    assert!(one.receipt().is_err() && other.receipt().is_ok());
    assert!(pending_host.confirm(host_details).is_err());
    assert!(
        fixture
            .host
            .prepare(
                &one,
                fixture.viewer_pin,
                ScreenRole::Share,
                Permissions::new(3).unwrap()
            )
            .is_err()
    );
    // An old public receipt is not itself a live host grant. Import cannot
    // recreate or mutate the withdrawn host policy or authorize hosting.
    assert!(
        fixture
            .viewer
            .view_policy(fixture.host_pin, &receipt)
            .is_ok()
    );
    assert!(
        fixture
            .host
            .prepare(
                &one,
                fixture.viewer_pin,
                ScreenRole::Share,
                Permissions::default()
            )
            .is_err()
    );
    unsafe { custody::bf_native_personal_retire(&*fixture.viewer) };
    assert!(view.receipt().is_err());
    let details = review.details();
    assert!(details.is_err());
    assert!(other.receipt().is_ok());
    unsafe { custody::bf_native_personal_retire(&*fixture.host) };
    assert!(other.receipt().is_err());
}
#[test]
fn authenticated_preflight_then_native_video_audio_input_and_revoke() {
    preflight_scenario(vec![]);
}
#[test]
fn persisted_connect_route_works_with_an_offline_configured_relay() {
    preflight_scenario(vec!["https://127.0.0.1:9/".into()]);
}
extern "C" fn direct_ready(ctx: *mut c_void, path: i32, time: u64) {
    if path != 0 {
        unsafe { &*(ctx as *const Surface) }
            .invalid
            .store(true, Ordering::Release);
    }
    ready(ctx, path, time)
}
fn preflight_scenario(relays: Vec<String>) {
    let fixture = AppleAccountFixture::new();
    let host_policy = fixture.share();
    let runtime = mesh_connect::account::compat::runtime().unwrap();
    let install = DeviceIdentity::from_seed(*fixture.host_seed).unwrap();
    // Keep the ordinary Connect service running, as the shipping app does.
    // Its pre-existing paired route must work for both later ALPN services.
    let connect = runtime
        .block_on(mesh_connect::native::PqcEndpoint::server(
            &install,
            ([0, 0, 0, 0], 0).into(),
            relays.clone(),
            mesh_connect::device_link::SERVICE,
        ))
        .unwrap();
    let address = connect.server_address().unwrap();
    let port = address.direct_addresses[0].port();
    let paired = PeerRoute {
        peer: fixture.host_pin,
        relay_urls: address.relay_urls,
        direct_addresses: vec![([127, 0, 0, 1], port).into()],
    };
    let paired = serde_json::to_vec(&paired).unwrap();
    let approved = serde_json::to_vec(&relays).unwrap();
    let host_approval = confirmed(&fixture.host, &host_policy, fixture.viewer_pin, 1);
    let (tx, rx) = std::sync::mpsc::channel();
    let host = Surface {
        call: Arc::default(),
        bound: Some(tx),
        ready: AtomicBool::new(false),
        frames: AtomicUsize::new(0),
        sound: AtomicUsize::new(0),
        input: AtomicUsize::new(0),
        invalid: AtomicBool::new(false),
        hosting: true,
    };
    let viewer = Surface {
        call: Arc::default(),
        bound: None,
        ready: AtomicBool::new(false),
        frames: AtomicUsize::new(0),
        sound: AtomicUsize::new(0),
        input: AtomicUsize::new(0),
        invalid: AtomicBool::new(false),
        hosting: false,
    };
    let selected = serde_json::to_vec(&PeerRoute {
        peer: fixture.viewer_pin,
        relay_urls: vec![],
        direct_addresses: vec!["127.0.0.1:9".parse().unwrap()],
    })
    .unwrap();
    std::thread::scope(|scope| {
        let hosting = scope.spawn(|| unsafe {
            bridge::bf_native_run_personal(
                &host.call,
                &*host_approval,
                selected.as_ptr(),
                selected.len(),
                approved.as_ptr(),
                approved.len(),
                60,
                &host as *const Surface as *mut c_void,
                Some(route_callback),
                Some(direct_ready),
                None,
                3,
                Some(service),
            )
        });
        let published = match rx.recv_timeout(std::time::Duration::from_secs(8)) {
            Ok(r) => r,
            Err(error) => {
                host.call.revoke();
                let _ = hosting.join();
                panic!("native host: {error}")
            }
        };
        let published: PeerRoute = serde_json::from_slice(&published).unwrap();
        assert_eq!(published.peer, fixture.host_pin);
        assert!(published.direct_addresses.iter().any(|p| p.port() == port));
        // Advertise policy delivery only after the video bound callback above.
        let server = unsafe {
            custody::bf_native_personal_policy_listen(
                &*fixture.host,
                &*host_policy,
                approved.as_ptr(),
                approved.len(),
            )
        };
        if server.is_null() {
            host.call.revoke();
            let _ = hosting.join();
            panic!("preflight listener must reuse Connect endpoint");
        }
        let server = unsafe { Box::from_raw(server) };
        let size = unsafe {
            custody::bf_native_personal_policy_server_route(&*server, std::ptr::null_mut(), 0)
        };
        assert!(size > 0);
        let mut route = vec![0; size];
        assert_eq!(
            unsafe {
                custody::bf_native_personal_policy_server_route(
                    &*server,
                    route.as_mut_ptr(),
                    route.len(),
                )
            },
            size
        );
        let route: PeerRoute = serde_json::from_slice(&route).unwrap();
        assert_eq!(route.peer, fixture.host_pin);
        assert!(route.direct_addresses.iter().any(|p| p.port() == port));
        let preflight_start = Instant::now();
        // Use the original paired Connect route, not either newly published route.
        let viewer_policy = unsafe {
            custody::bf_native_personal_fetch_policy(
                &*fixture.viewer,
                &fixture.host_pin.into(),
                paired.as_ptr(),
                paired.len(),
                approved.as_ptr(),
                approved.len(),
                5000,
            )
        };
        eprintln!(
            "authenticated_policy_fetch_ms={:.3} configured_relays={}",
            preflight_start.elapsed().as_secs_f64() * 1000.0,
            relays.len()
        );
        if viewer_policy.is_null() {
            host.call.revoke();
            let _ = hosting.join();
            panic!("authenticated fetch via persisted Connect route");
        }
        let viewer_policy = unsafe { Box::from_raw(viewer_policy) };
        let viewer_approval = confirmed(&fixture.viewer, &viewer_policy, fixture.host_pin, 0);
        let viewer_ref = &viewer;
        let approved_view = viewer_approval;
        let video_route = &paired;
        let relay_policy = &approved;
        let viewing = scope.spawn(move || unsafe {
            bridge::bf_native_run_personal(
                &viewer_ref.call,
                &*approved_view,
                video_route.as_ptr(),
                video_route.len(),
                relay_policy.as_ptr(),
                relay_policy.len(),
                0,
                viewer_ref as *const Surface as *mut c_void,
                None,
                Some(direct_ready),
                Some(render),
                3,
                Some(service),
            )
        });
        let start = Instant::now();
        let mut input = false;
        while start.elapsed() < std::time::Duration::from_secs(8) {
            if viewer.frames.load(Ordering::Acquire) > 0 && !input {
                input = viewer.call.input(&[4, 0, 12, 23, 34])
            }
            if input
                && host.input.load(Ordering::Acquire) > 0
                && viewer.sound.load(Ordering::Acquire) > 0
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        unsafe { custody::bf_native_personal_policy_server_stop(&*server) };
        let at = Instant::now();
        while at.elapsed() < std::time::Duration::from_secs(2)
            && !(host.call.ended() && viewer.call.ended())
        {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let retired = host.call.ended() && viewer.call.ended();
        host.call.revoke();
        viewer.call.revoke();
        let _ = hosting.join().unwrap();
        let _ = viewing.join().unwrap();
        assert!(
            retired && host.ready.load(Ordering::Acquire) && viewer.ready.load(Ordering::Acquire)
        );
        assert!(input && host.input.load(Ordering::Acquire) > 0);
        assert_eq!(viewer.frames.load(Ordering::Acquire), 1);
        assert_eq!(viewer.sound.load(Ordering::Acquire), 1);
        assert!(!host.invalid.load(Ordering::Acquire) && !viewer.invalid.load(Ordering::Acquire));
        assert!(
            unsafe {
                custody::bf_native_personal_fetch_policy(
                    &*fixture.viewer,
                    &fixture.host_pin.into(),
                    paired.as_ptr(),
                    paired.len(),
                    approved.as_ptr(),
                    approved.len(),
                    250,
                )
            }
            .is_null()
        );
    });
    assert!(host_policy.receipt().is_err());
    assert!(!connect.is_closed());
    assert_eq!(
        host.call.permissions().bits() | viewer.call.permissions().bits(),
        0
    );
    runtime.block_on(connect.close());
}
// Avoid a local variable shadowing the existing callback name in the preflight test.
extern "C" fn route_callback(ctx: *mut c_void, data: *const u8, n: usize) {
    route(ctx, data, n)
}

#[test]
fn personal_c_abi_layout_and_consumed_bad_confirmation_are_explicit() {
    assert_eq!(std::mem::size_of::<custody::NativeCheckpoint>(), 72);
    assert_eq!(std::mem::size_of::<custody::NativePeer>(), 64);
    assert_eq!(std::mem::size_of::<custody::NativeDetails>(), 144);
    let fixture = AppleAccountFixture::new();
    let policy = fixture.share();
    let review = unsafe {
        custody::bf_native_personal_prepare(
            &*fixture.host,
            &*policy,
            &fixture.viewer_pin.into(),
            1,
            3,
        )
    };
    assert!(!review.is_null());
    assert!(
        unsafe { custody::bf_native_personal_review_confirm(review, std::ptr::null()) }.is_null()
    );
    let mut out = std::mem::MaybeUninit::uninit();
    assert!(!unsafe { custody::bf_native_personal_review_details(review, out.as_mut_ptr()) });
    unsafe { custody::bf_native_personal_review_free(review) };
}

#[test]
fn legitimate_browser_membership_never_becomes_native_personal_custody() {
    assert_restricted_member_denied(Role::Browser);
}

#[test]
fn player_and_server_members_cannot_obtain_personal_remote_input() {
    for role in [Role::Player, Role::Server] {
        assert_restricted_member_denied(role);
    }
}

fn assert_restricted_member_denied(role: Role) {
    let root = std::env::temp_dir().join(format!(
        "bf-restricted-remote-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    private_directory(&root);
    let root = PrivateDir(root.canonicalize().unwrap());
    let target = root.0.join("candidate");
    private_directory(&target);
    let path = target.join("membership.redb");
    let host = DeviceIdentity::generate().unwrap();
    let install = DeviceIdentity::generate().unwrap();
    let member = DeviceIdentity::generate().unwrap();
    let wrapping = VaultKey::generate().unwrap();
    let wrapping = Zeroizing::new(*wrapping.for_storage());
    let (mut authority, _) = Ledger::create(
        &root.0.join("membership.redb"),
        VaultKey::from_bytes(wrapping.clone()).unwrap(),
        &host,
    )
    .unwrap();
    let prior = authority.checkpoint();
    let request = Request::prepare(prior.head, &member, &install, role).unwrap();
    let device = request.device_id();
    let paired = PublicKey::of(&install).unwrap().id();
    let change = if role == Role::Browser {
        assert!(authority.approve_browser(request.clone(), device).is_err());
        authority.approve_browser(request, paired).unwrap()
    } else {
        assert!(authority.approve_browser(request.clone(), paired).is_err());
        authority
            .approve(Action::Enroll(Box::new(request)))
            .unwrap()
    };
    let tip = authority.successor(&change).unwrap();
    assert!(authority.checkpoint() == prior);
    assert!(authority.commit(&change).unwrap() == tip);

    // Replay the public delivery against both pins before testing Apple custody.
    let public = serde_json::to_vec(&authority.history(tip.sequence).unwrap()).unwrap();
    let received: History = serde_json::from_slice(&public).unwrap();
    let mut conflict = prior;
    conflict.head[0] ^= 1;
    assert!(received.verify_extension(conflict, tip).is_err());
    let account = received.verify_extension(prior, tip).unwrap();
    assert!(account.active_role(&device) == Some(role));
    assert!(account.active_installation(&device) == Some(install.public_key().as_slice()));

    // Even a current signed enrollment cannot make this installation a
    // personal viewer. Check the host's decision before any policy is issued.
    drop(authority);
    let issuer = custody::Custody::reopen(
        &root.0.join("membership.redb"),
        VaultKey::from_bytes(wrapping.clone()).unwrap(),
        host,
        tip,
    )
    .unwrap();
    let viewer = Peer {
        endpoint_id: install.listener_endpoint_id().unwrap(),
        certificate_sha256: install.certificate_sha256(),
    };
    for rights in [Permissions::default(), Permissions::new(1).unwrap()] {
        assert!(issuer.share_policy(viewer, rights, 60_000).is_err());
    }
    assert!(
        custody::Custody::enroll(
            &path,
            VaultKey::from_bytes(wrapping).unwrap(),
            &install,
            member,
            tip,
            &public
        )
        .is_err()
    );
    assert!(!path.exists());
}
