//! Swift callback contexts are borrowed only during the blocking run.
//! The asynchronous encoder retains its Rust call, never a Swift callback.
use super::*;
use std::{ffi::c_void, panic::catch_unwind, slice};

type Feedback = extern "C" fn(*mut c_void, i32, u64);
type Decode =
    extern "C" fn(*mut c_void, i64, *const u8, usize, *const u8, usize, *const u8, usize) -> bool;
type Bound = extern "C" fn(*mut c_void, *const u8, usize);

// Standalone hosts and viewers can use the same installation concurrently.
// Connect owns one endpoint per installation and rejects leases from a
// different executor. Only the executor is shared; each call still owns its
// authorization, queues, callbacks and cancellation. App builds continue to
// use the account executor, including its active Connect leases.
#[cfg(not(feature = "apple-core"))]
fn standalone_runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RUNTIME: std::sync::OnceLock<Option<tokio::runtime::Runtime>> =
        std::sync::OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("bluefin-remote-io")
                .enable_all()
                .build()
                .ok()
        })
        .as_ref()
}

#[unsafe(no_mangle)]
pub extern "C" fn bf_native_call() -> *mut Arc<Call> {
    Box::into_raw(Box::default())
}

/// Zero means the prior attempt cannot be resumed automatically.
#[unsafe(no_mangle)]
pub extern "C" fn bf_native_retry_ms(
    attempts: u8,
    picture: bool,
    same: bool,
    clean: bool,
    cancelled: bool,
) -> u32 {
    mesh_connect::native::rooms::native_avc::retry_delay_ms(
        attempts, picture, same, clean, cancelled,
    )
    .unwrap_or(0)
}

/// # Safety
/// The two 32-byte inputs and route must remain readable. The separate
/// 32-byte output must be writable and exclusive for the entire call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_saved_key(
    seed: *const [u8; 32],
    key: *const [u8; 32],
    route: *const u8,
    len: usize,
    hosting: bool,
    result: *mut [u8; 32],
) -> bool {
    if result.is_null() {
        return false;
    }
    unsafe {
        result.write([0; 32]);
    }
    if seed.is_null() || key.is_null() || route.is_null() || !(1..=8192).contains(&len) {
        return false;
    }
    catch_unwind(|| {
        let (seed, key, bytes) = unsafe { (&*seed, &*key, slice::from_raw_parts(route, len)) };
        let Ok(route) = serde_json::from_slice::<PeerRoute>(bytes) else {
            return false;
        };
        if route.validate().is_err() {
            return false;
        }
        let Ok(scoped) = DeviceIdentity::from_seed(*seed)
            .and_then(|device| Owner::new(device, Zeroizing::new(*key)))
            .and_then(|owner| owner.saved_share_key(route.peer, hosting))
        else {
            return false;
        };
        unsafe {
            result.write(*scoped);
        }
        true
    })
    .unwrap_or(false)
}

/// # Safety
/// The call must be live until this function returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_stop(call: *const Arc<Call>) {
    if let Some(c) = unsafe { call.as_ref() } {
        c.revoke()
    }
}

/// # Safety
/// Exclusive ownership must have returned from the network and capture queues.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_free(call: *mut Arc<Call>) {
    if !call.is_null() {
        drop(unsafe { Box::from_raw(call) })
    }
}

/// # Safety
/// Only the caller owns the session. It borrows the call and callback context
/// for this blocking operation. The two 32-byte inputs, route and approved
/// relay list must remain readable. All callback data is valid only during
/// that callback. Context and callbacks must support serial use on the
/// session worker. Swift must never unwind through this ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_run_services(
    call: *const Arc<Call>,
    seed: *const [u8; 32],
    key: *const [u8; 32],
    route: *const u8,
    len: usize,
    relays: *const u8,
    n: usize,
    fps: u32,
    ctx: *mut c_void,
    bound: Option<Bound>,
    ready: Option<Feedback>,
    decode: Option<Decode>,
    flags: u8,
    service: Option<extern "C" fn(*mut c_void, i64, *const u8, usize) -> bool>,
) -> bool {
    unsafe {
        bf_native_run_authorized(
            call, seed, key, route, len, relays, n, fps, ctx, bound, ready, decode, flags, service,
            false,
        )
    }
}

/// # Safety
/// The handle must remain live. The caller owns 230 writable bytes at output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_browser_request(
    call: *const Arc<Call>,
    output: *mut [u8; browser::REQUEST],
) -> bool {
    if output.is_null() {
        return false;
    }
    let Some(request) = unsafe { call.as_ref() }.and_then(|c| c.browser_request()) else {
        return false;
    };
    unsafe { output.write(request) };
    true
}

/// # Safety
/// The handle must remain live. Only native UI may submit the 230 bytes
/// it confirmed after fresh local authentication for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_browser_confirm(
    call: *const Arc<Call>,
    reviewed: *const [u8; browser::REQUEST],
) -> bool {
    let Some(call) = (unsafe { call.as_ref() }) else { return false };
    let Some(reviewed) = (unsafe { reviewed.as_ref() }) else {
        call.revoke();
        return false;
    };
    call.confirm_browser(reviewed)
}

/// # Safety
/// The handle must remain live. The answer must point to 160 readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_browser_answer(
    call: *const Arc<Call>,
    answer: *const [u8; browser::ANSWER],
) -> bool {
    let (Some(call), Some(answer)) = (unsafe { call.as_ref() }, unsafe { answer.as_ref() }) else {
        return false;
    };
    call.browser_answer(answer)
}

/// # Safety
/// In browser mode key is the pinned public key.
/// Only the caller owns the session. It borrows the call and callback context
/// for this blocking operation. The two 32-byte inputs, route and approved
/// relay list must remain readable. All callback data is valid only during
/// that callback. Context and callbacks must support serial use on the
/// session worker. Swift must never unwind through this ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_run_authorized(
    call: *const Arc<Call>,
    seed: *const [u8; 32],
    key: *const [u8; 32],
    route: *const u8,
    len: usize,
    relays: *const u8,
    n: usize,
    fps: u32,
    ctx: *mut c_void,
    bound: Option<Bound>,
    ready: Option<Feedback>,
    decode: Option<Decode>,
    flags: u8,
    service: Option<extern "C" fn(*mut c_void, i64, *const u8, usize) -> bool>,
    browser: bool,
) -> bool {
    if seed.is_null() || key.is_null() { return false; }
    let identity = unsafe { RunIdentity::Legacy { seed: Zeroizing::new(*seed), key: Zeroizing::new(*key), browser } };
    unsafe { run_identity(call, identity, route, len, relays, n, fps, ctx,
                          bound, ready, decode, flags, service) }
}

enum RunIdentity {
    Legacy { seed: Zeroizing<[u8; 32]>, key: Zeroizing<[u8; 32]>, browser: bool },
    #[cfg(feature = "apple-core")]
    Personal(Owner),
}

/// # Safety
/// The call, approval, route, relay list and callback context remain live until
/// return. Approval is claimed before other input validation; a failed attempt
/// consumes it too. Authority is moved into the worker, never borrowed there.
/// Approval must originate in protected native custody.
/// This entry point never enrolls an account or creates a screen/control grant.
#[cfg(feature = "apple-core")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_run_personal(
    call: *const Arc<Call>, approval: *const personal_review::NativeApproval,
    route: *const u8, len: usize, relays: *const u8, n: usize, fps: u32,
    ctx: *mut c_void, bound: Option<Bound>, ready: Option<Feedback>,
    decode: Option<Decode>, flags: u8,
    service: Option<extern "C" fn(*mut c_void, i64, *const u8, usize) -> bool>,
) -> bool {
    let Some(approval) = (unsafe { approval.as_ref() }) else { return false; };
    let Ok(owner) = approval.claim() else { return false; };
    unsafe { run_identity(call, RunIdentity::Personal(owner), route, len, relays,
                          n, fps, ctx, bound, ready, decode, flags, service) }
}

/// # Safety
/// Free exactly once, after the blocking call and its capture workers finish.
/// Dropping an unused approval cancels it; freeing null is allowed.
#[cfg(feature = "apple-core")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_free(approval: *mut personal_review::NativeApproval) {
    if !approval.is_null() { drop(unsafe { Box::from_raw(approval) }); }
}

#[allow(clippy::too_many_arguments)]
unsafe fn run_identity(
    call: *const Arc<Call>, identity: RunIdentity,
    route: *const u8, len: usize, relays: *const u8, n: usize, fps: u32,
    ctx: *mut c_void, bound: Option<Bound>, ready: Option<Feedback>,
    decode: Option<Decode>, flags: u8,
    service: Option<extern "C" fn(*mut c_void, i64, *const u8, usize) -> bool>,
) -> bool {
    // Authority is consumed and discarded on unwind. No ledger mutation or
    // partially approved handle is returned to the platform.
    catch_unwind(std::panic::AssertUnwindSafe(|| {
        if call.is_null()
            || route.is_null()
            || relays.is_null()
            || !(1..=8192).contains(&len)
            || !(1..=4096).contains(&n)
            || ready.is_none()
            || (fps == 0) != decode.is_some()
        {
            return false;
        }
        let (c, bytes, approved) = unsafe {
            (
                &*call,
                slice::from_raw_parts(route, len),
                slice::from_raw_parts(relays, n),
            )
        };
        // A dispatch worker on Apple may have just 512 KiB. Polling the
        // Connect handshake there can exhaust its stack before authentication.
        // Join before returning any borrowed context to the caller.
        struct Context(*mut c_void);
        // SAFETY: The blocking ABI grants this worker exclusive use of the
        // opaque context for callbacks. Nothing escapes the thread scope.
        unsafe impl Send for Context {}
        impl Context {
            fn into_inner(self) -> *mut c_void {
                self.0
            }
        }
        let context = Context(ctx);
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("bluefin-remote".into())
                .stack_size(4 * 1024 * 1024)
                .spawn_scoped(scope, move || {
                    let ctx = context.into_inner();
                    let Ok(peer) = serde_json::from_slice::<PeerRoute>(bytes) else {
                        return false;
                    };
                    if peer.validate().is_err() {
                        return false;
                    }
                    let Ok(urls) = serde_json::from_slice::<Vec<String>>(approved) else {
                        return false;
                    };
                    let Some(rights) = Permissions::new(flags) else { return false; };
                    #[cfg(feature = "apple-core")]
                    let role = if fps == 0 { ScreenRole::View } else { ScreenRole::Share };
                    let owner = match identity {
                        RunIdentity::Legacy { seed, key, browser } => DeviceIdentity::from_seed(*seed)
                            .and_then(|d| if browser { Owner::browser(d, *key) } else { Owner::new(d, key) }),
                        #[cfg(feature = "apple-core")]
                        RunIdentity::Personal(owner) => personal_review::NativeApproval::validate(owner, peer.peer, role, rights),
                    };
                    let Ok(owner) = owner else { return false; };
                    #[cfg(feature = "apple-core")]
                    let Ok(runtime) = mesh_connect::account::compat::runtime() else {
                        return false;
                    };
                    #[cfg(not(feature = "apple-core"))]
                    let Some(runtime) = standalone_runtime() else {
                        return false;
                    };
                    if ((fps == 0 && rights.audio()) || (fps != 0 && rights.input()))
                        && service.is_none()
                    {
                        return false;
                    }
                    let services = Services::new(rights, |pts, bytes: &[u8]| {
                        service.is_some_and(|f| f(ctx, pts, bytes.as_ptr(), bytes.len()))
                    });
                    let connected = |p: Path| {
                        if let Some(f) = ready {
                            f(ctx, p.relayed.map_or(-1, i32::from), p.handshake_us)
                        }
                    };
                    if let Some(render) = decode {
                        runtime
                            .block_on(c.view_with(
                                &owner,
                                peer,
                                urls,
                                connected,
                                |s, _| {
                                    let (a, b) = s.parameters.unwrap_or_default();
                                    render(
                                        ctx,
                                        s.pts_us,
                                        a.as_ptr(),
                                        a.len(),
                                        b.as_ptr(),
                                        b.len(),
                                        s.data.as_ptr(),
                                        s.data.len(),
                                    )
                                },
                                services,
                            ))
                            .is_ok()
                    } else {
                        runtime
                            .block_on(c.host_with(
                                &owner,
                                peer.peer,
                                urls,
                                fps,
                                |r| {
                                    if let Some(f) = bound
                                        && let Ok(data) = serde_json::to_vec(&r)
                                    {
                                        f(ctx, data.as_ptr(), data.len())
                                    }
                                },
                                connected,
                                services,
                            ))
                            .is_ok()
                    }
                })
                .is_ok_and(|worker| worker.join().unwrap_or(false))
        })
    }))
    .unwrap_or(false)
}

/// # Safety
/// Borrow a live call through this getter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_permissions(call: *const Arc<Call>) -> u8 {
    unsafe { call.as_ref() }.map_or(0, |c| c.permissions().bits())
}

/// # Safety
/// Borrow a live call and exactly n initialized bytes for this invocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_audio(
    call: *const Arc<Call>,
    pts: i64,
    data: *const u8,
    n: usize,
) -> bool {
    if data.is_null() || !(4..=1920).contains(&n) {
        return false;
    }
    unsafe { call.as_ref() }
        .is_some_and(|c| c.audio(pts, unsafe { slice::from_raw_parts(data, n) }))
}

/// # Safety
/// Borrow a live call and exactly n initialized bytes for this invocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_input(
    call: *const Arc<Call>,
    data: *const u8,
    n: usize,
) -> bool {
    if data.is_null() || !(1..=5).contains(&n) {
        return false;
    }
    unsafe { call.as_ref() }.is_some_and(|c| c.input(unsafe { slice::from_raw_parts(data, n) }))
}

// Only the ordered encoder callback mutates the reference state. The
// capture producer can observe it between submissions, including when
// an already submitted delta is still in flight behind an oversized IDR.
#[cfg(any(test, target_os = "macos", target_abi = "macabi"))]
#[derive(Default)]
struct References {
    need_idr: AtomicBool,
    discarded: std::sync::atomic::AtomicU64,
}
#[cfg(any(test, target_os = "macos", target_abi = "macabi"))]
impl References {
    fn send(&self, oversized: bool, idr: bool) -> bool {
        if oversized || (!idr && self.need_idr.load(Ordering::Acquire)) {
            self.need_idr.store(true, Ordering::Release);
            self.discarded.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        if idr {
            self.need_idr.store(false, Ordering::Release);
        }
        true
    }
}

#[cfg(any(target_os = "macos", target_abi = "macabi"))]
mod capture {
    use super::*;
    use std::ptr;

    pub struct StreamEncoder {
        call: Arc<Call>,
        session: Encoder,
        references: Arc<References>,
    }

    impl Drop for StreamEncoder {
        fn drop(&mut self) {
            // No late callback may enqueue a reference during teardown.
            self.call.revoke();
        }
    }

    /// # Safety
    /// The handle must be a live host call, with one serial capture producer.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bf_native_stream_encoder(
        call: *const Arc<Call>,
        w: u32,
        h: u32,
        hz: u32,
        rate: u32,
    ) -> *mut StreamEncoder {
        let Some(call) = (unsafe { call.as_ref() }) else {
            return ptr::null_mut();
        };
        if w > 4096 || h > 4096 || w * h > 4096 * 2304 || !call.claim_encoder() {
            return ptr::null_mut();
        }
        let output = call.clone();
        let references = Arc::new(References::default());
        let chain = references.clone();
        let session = Encoder::interactive(w, h, hz, rate).and_then(|encoder| {
            encoder.with_delivery(move |result| {
                if output.ended() {
                    return false;
                }
                if let Ok(unit) = &result
                    && !chain.send(unit.oversized(), unit.keyframe)
                {
                    if output.discard_encoding() {
                        return true;
                    }
                    output.revoke();
                    return false;
                }
                if result
                    .and_then(|unit| unit.into_native_packet())
                    .is_ok_and(|packet| output.complete_encoding(packet))
                {
                    true
                } else {
                    output.revoke();
                    false
                }
            })
        });
        session.map_or(ptr::null_mut(), |session| {
            Box::into_raw(Box::new(StreamEncoder {
                call: call.clone(),
                references,
                session,
            }))
        })
    }

    /// # Safety
    /// Encoder belongs to the serial capture queue. The buffer must be a
    /// complete CVPixelBuffer, immutable while retained by VideoToolbox.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bf_native_submit(
        encoder: *mut StreamEncoder,
        pixel: *mut c_void,
        pts: i64,
        force: bool,
    ) -> i32 {
        let Some(enc) = (unsafe { encoder.as_mut() }) else {
            return -1;
        };
        let c = &enc.call;
        if c.ended() {
            return -1;
        }
        if !c.reserve_encoding() {
            return 0;
        }
        let force = force || enc.references.need_idr.load(Ordering::Acquire);
        match unsafe { enc.session.try_submit(pixel, pts, force) } {
            Ok(false) if !c.ended() => {
                c.cancel_encoding();
                0
            }
            Ok(true) if !c.ended() => 1,
            _ => {
                c.revoke();
                -1
            }
        }
    }

    /// # Safety
    /// The serial producer must own the encoder during this read.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bf_native_discarded(encoder: *const StreamEncoder) -> u64 {
        unsafe { encoder.as_ref() }
            .map_or(0, |enc| enc.references.discarded.load(Ordering::Acquire))
    }

    /// # Safety
    /// Only the serial producer may flush the tail of a live stream.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bf_native_drain(encoder: *mut StreamEncoder) -> bool {
        let Some(enc) = (unsafe { encoder.as_mut() }) else {
            return false;
        };
        if enc.call.ended() || enc.session.drain().is_err() {
            enc.call.revoke();
            return false;
        }
        !enc.call.ended()
    }

    /// # Safety
    /// Called once, on the serial capture queue, after the final frame.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bf_native_encoder_free(encoder: *mut StreamEncoder) {
        if !encoder.is_null() {
            drop(unsafe { Box::from_raw(encoder) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> Call {
        let call = Call::default();
        call.state.lock().unwrap().fps = 120;
        call.connected.store(true, Ordering::Release);
        call
    }

    fn delta() -> Vec<u8> {
        let mut packet = vec![11, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        packet.extend([0, 0, 0, 2, 0x41, 1]);
        packet
    }

    #[test]
    fn hardware_completion_transfers_admission_credit_and_time() {
        let call = host();
        assert!(call.reserve_encoding());
        assert!(call.reserve_encoding());
        assert!(!call.reserve_encoding());
        assert!(!call.can_encode());
        let admitted = call.state.lock().unwrap().encoding[0];
        assert!(call.complete_encoding(delta()));
        assert!(!call.reserve_encoding());
        let q = call.state.lock().unwrap();
        assert_eq!(q.encoding.len(), 1);
        assert_eq!(q.submitted.front(), Some(&admitted));
        drop(q);
        assert!(call.ack(&RENDERED));
        assert!(call.reserve_encoding());
    }

    #[test]
    fn shrinking_window_preserves_already_reserved_references() {
        let call = host();
        {
            let mut q = call.state.lock().unwrap();
            q.min_us = Some(4_000);
            q.last_rtt_us = 7_000;
        }
        for _ in 0..3 {
            assert!(call.reserve_encoding());
        }
        call.state.lock().unwrap().last_rtt_us = 20_000;
        assert!(!call.reserve_encoding());
        for _ in 0..3 {
            assert!(call.complete_encoding(delta()));
        }
        assert!(!call.can_encode());
        assert!(call.ack(&RENDERED));
        assert!(call.ack(&RENDERED));
        assert!(call.can_encode());
    }

    #[test]
    fn rejected_raw_picture_releases_only_its_reservation() {
        let call = host();
        assert!(call.reserve_encoding());
        assert!(call.reserve_encoding());
        assert!(call.complete_encoding(delta()));
        call.cancel_encoding();
        assert_eq!(call.state.lock().unwrap().submitted.len(), 1);
        assert!(call.can_encode());
        assert!(!call.complete_encoding(delta()));
        assert!(call.reserve_encoding());
        call.revoke();
        assert!(!call.complete_encoding(delta()));
        assert!(!call.reserve_encoding());
        let q = call.state.lock().unwrap();
        assert!(q.encoding.is_empty() && q.data.is_empty() && q.submitted.is_empty());
    }

    #[test]
    fn hardware_encoder_is_exclusive_to_one_connected_host() {
        let call = Call::default();
        assert!(!call.claim_encoder());
        call.connected.store(true, Ordering::Release);
        assert!(!call.claim_encoder());
        call.state.lock().unwrap().fps = 120;
        assert!(call.claim_encoder());
        assert!(!call.claim_encoder());
        call.revoke();
        assert!(!call.claim_encoder());
    }

    #[cfg(not(feature = "apple-core"))]
    #[test]
    fn standalone_viewer_shares_the_listener_without_owning_its_lifetime() {
        use mesh_connect::native::PqcEndpoint;
        let device = DeviceIdentity::generate().unwrap();
        let runtime = standalone_runtime().unwrap();
        let inbox = runtime
            .block_on(ScreenInbox::listen(&device, Vec::new()))
            .unwrap();
        let before = inbox.peer_route().unwrap();
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    standalone_runtime().unwrap().block_on(async {
                        let viewer = PqcEndpoint::client(&device).await.unwrap();
                        assert_eq!(viewer.endpoint_id(), before.peer.endpoint_id);
                        assert_eq!(viewer.certificate_sha256(), before.peer.certificate_sha256);
                        assert_eq!(viewer.direct_addresses(), before.direct_addresses);
                        viewer.close().await;
                    });
                })
                .join()
                .unwrap();
        });
        let after = inbox.peer_route().unwrap();
        assert_eq!(after.peer, before.peer);
        assert_eq!(after.direct_addresses, before.direct_addresses);
        runtime.block_on(inbox.close());
        assert!(inbox.peer_route().is_err());
    }

    #[test]
    fn lost_reference_and_queued_delta_return_both_hardware_credits() {
        let call = host();
        let chain = References::default();
        assert!(call.reserve_encoding());
        assert!(call.reserve_encoding());
        let second = call.state.lock().unwrap().encoding[1];
        assert!(!chain.send(true, true));
        assert!(call.discard_encoding());
        assert_eq!(call.state.lock().unwrap().encoding.front(), Some(&second));
        assert!(!chain.send(false, false));
        assert!(call.discard_encoding());
        assert!(!call.discard_encoding());
        {
            let q = call.state.lock().unwrap();
            assert!(q.encoding.is_empty() && q.submitted.is_empty() && q.data.is_empty());
        }
        assert!(chain.need_idr.load(Ordering::Acquire));
        assert!(call.reserve_encoding());
        assert!(call.reserve_encoding());
        assert!(!call.reserve_encoding());
        assert!(chain.send(false, true));
        call.revoke();
        assert!(!call.discard_encoding());
    }

    #[test]
    fn lost_reference_requires_an_in_budget_idr() {
        let r = References::default();
        assert!(r.send(false, true));
        for key in [false, true] {
            assert!(!r.send(true, key));
            assert!(!r.send(false, false));
            assert!(!r.send(true, true));
            assert!(r.need_idr.load(Ordering::Acquire));
            assert!(r.send(false, true));
            assert!(!r.need_idr.load(Ordering::Acquire));
            assert!(r.send(false, false));
        }
        assert_eq!(r.discarded.load(Ordering::Acquire), 6);
    }

    #[test]
    fn pending_compression_and_unacknowledged_packets_share_the_window() {
        let mut q = Queue {
            fps: 120,
            ..Queue::default()
        };
        assert!(q.available(1));
        assert!(!q.available(2));
        q.submitted.push_back(Instant::now());
        assert!(q.available(0));
        assert!(!q.available(1));
        q.min_us = Some(50_000);
        assert!(q.available(2));
        q.submitted.push_back(Instant::now());
        assert!(!q.available(2));
    }

    #[test]
    fn high_rate_overlap_retires_when_the_peer_falls_behind() {
        let mut q = Queue {
            fps: 120,
            min_us: Some(4_000),
            last_rtt_us: 7_000,
            ..Queue::default()
        };
        q.submitted.push_back(Instant::now());
        assert!(q.available(1));
        assert!(!q.available(2));
        q.last_rtt_us = 20_000;
        assert!(!q.available(1));
        q.fps = 60;
        assert!(q.available(1));
        assert!(!q.available(2));
        q.last_rtt_us = 33_334;
        assert!(!q.available(1));
        q.fps = 30;
        q.last_rtt_us = 5_000;
        assert!(!q.available(1));
    }

    #[test]
    fn late_encoder_completion_cannot_repopulate_a_stopped_call() {
        let handle = bf_native_call();
        // Keep the same owned call reference as the hardware output handler.
        let call = unsafe { (*handle).clone() };
        call.state.lock().unwrap().fps = 120;
        call.connected.store(true, Ordering::Release);
        let mut packet = vec![11, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        packet.extend([0, 0, 0, 2, 0x41, 1]);
        assert!(call.submit(packet.clone()));
        unsafe {
            bf_native_stop(handle);
            bf_native_free(handle);
        }
        assert!(!call.submit(packet));
        let q = call.state.lock().unwrap();
        assert!(q.data.is_empty() && q.submitted.is_empty());
    }
}
