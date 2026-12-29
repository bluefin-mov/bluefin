//! Synchronous C boundary. The Apple caller retains the opaque handles and
//! callback context until the last operation returns. No callback is retained.
use super::*;
use std::{ffi::c_void, panic::catch_unwind, slice};

type Feedback = extern "C" fn(*mut c_void, i32, u64);
type Decode =
    extern "C" fn(*mut c_void, i64, *const u8, usize, *const u8, usize, *const u8, usize) -> bool;
type Bound = extern "C" fn(*mut c_void, *const u8, usize);

#[unsafe(no_mangle)]
pub extern "C" fn bf_native_call() -> *mut Call {
    Box::into_raw(Box::default())
}

/// # Safety
/// The call must be live until this function returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_stop(call: *const Call) {
    if let Some(c) = unsafe { call.as_ref() } {
        c.revoke()
    }
}

/// # Safety
/// Exclusive ownership must have returned from the network and capture queues.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_free(call: *mut Call) {
    if !call.is_null() {
        drop(unsafe { Box::from_raw(call) })
    }
}

/// # Safety
/// Only the caller owns the session. It borrows the call and callback context
/// for this blocking operation. The two 32-byte inputs, route and approved
/// relay list must remain readable. All callback data is valid only during
/// that callback. Swift must never unwind through this ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_run(
    call: *const Call,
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
) -> bool {
    catch_unwind(|| {
        if call.is_null()
            || seed.is_null()
            || key.is_null()
            || route.is_null()
            || relays.is_null()
            || !(1..=8192).contains(&len)
            || !(1..=4096).contains(&n)
            || ready.is_none()
            || (fps == 0) != decode.is_some()
        {
            return false;
        }
        let (c, seed, key, bytes, approved) = unsafe {
            (
                &*call,
                &*seed,
                &*key,
                slice::from_raw_parts(route, len),
                slice::from_raw_parts(relays, n),
            )
        };
        let Ok(peer) = serde_json::from_slice::<PeerRoute>(bytes) else {
            return false;
        };
        if peer.validate().is_err() {
            return false;
        }
        let Ok(urls) = serde_json::from_slice::<Vec<String>>(approved) else {
            return false;
        };
        let Ok(owner) =
            DeviceIdentity::from_seed(*seed).and_then(|d| Owner::new(d, Zeroizing::new(*key)))
        else {
            return false;
        };
        #[cfg(feature = "apple-core")]
        let Ok(runtime) = mesh_connect::account::compat::runtime() else {
            return false;
        };
        #[cfg(not(feature = "apple-core"))]
        let Ok(runtime) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        else {
            return false;
        };
        let connected = |p: Path| {
            if let Some(f) = ready {
                f(ctx, p.relayed.map_or(-1, i32::from), p.handshake_us)
            }
        };
        if let Some(render) = decode {
            runtime
                .block_on(c.view(&owner, peer, urls, connected, |s, _| {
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
                }))
                .is_ok()
        } else {
            runtime
                .block_on(c.host(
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
                ))
                .is_ok()
        }
    })
    .unwrap_or(false)
}

#[cfg(any(target_os = "macos", target_abi = "macabi"))]
mod capture {
    use super::*;
    use std::ptr;
    #[unsafe(no_mangle)]
    pub extern "C" fn bf_native_encoder(w: u32, h: u32, hz: u32, rate: u32) -> *mut Encoder {
        if w > 4096 || h > 4096 || w * h > 4096 * 2304 {
            return ptr::null_mut();
        }
        Encoder::interactive(w, h, hz, rate)
            .map_or(ptr::null_mut(), |encoder| Box::into_raw(Box::new(encoder)))
    }
    /// # Safety
    /// Encoder and call belong to the capture queue. The buffer must be a
    /// complete, immutable CVPixelBuffer retained until this returns.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bf_native_frame(
        call: *const Call,
        encoder: *mut Encoder,
        pixel: *mut c_void,
        pts: i64,
        force: bool,
    ) -> i32 {
        let (Some(c), Some(enc)) = (unsafe { call.as_ref() }, unsafe { encoder.as_mut() }) else {
            return -1;
        };
        if c.ended() {
            return -1;
        }
        if !c.can_encode() {
            return 0;
        }
        match unsafe { enc.encode(pixel, pts, force) }.and_then(|u| u.into_native_packet()) {
            Ok(bytes) => {
                if c.submit(bytes) {
                    1
                } else {
                    c.revoke();
                    -1
                }
            }
            _ => {
                c.revoke();
                -1
            }
        }
    }
    /// # Safety
    /// Called once, on the serial capture queue, after the final frame.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bf_native_encoder_free(encoder: *mut Encoder) {
        if !encoder.is_null() {
            drop(unsafe { Box::from_raw(encoder) })
        }
    }
}
