//! Native-only facade. It never accepts a library login as an account anchor.
//! All UI consent happens before the one-shot confirm calls. Anchor callbacks
//! are synchronous native protected-store CAS operations, never web callbacks.
use super::*;
use mesh_connect::{
    account::{
        authority::{
            ledger::{Checkpoint, Ledger},
            personal_join as join,
        },
        vault::VaultKey,
    },
    membership::consent,
    native::PqcEndpoint,
};
use personal_custody::{NativeCheckpoint, NativePeer};
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
};
use tokio::sync::watch;
const MAX: u32 = 120_000;
fn require(v: bool) -> Result<()> {
    if v {
        Ok(())
    } else {
        Err(Error::Authentication)
    }
}
struct Life(watch::Sender<bool>);
impl Life {
    fn new() -> Arc<Self> {
        Arc::new(Self(watch::channel(false).0))
    }
    fn active(&self) -> bool {
        !*self.0.borrow()
    }
    fn cancel(&self) {
        self.0.send_replace(true);
    }
    async fn wait<T>(
        &self,
        timeout: u32,
        effect: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        require(self.active() && (1..=MAX).contains(&timeout))?;
        let mut cancel = self.0.subscribe();
        tokio::select! {biased;_=cancel.wait_for(|value|*value)=>Err(Error::Closed),v=tokio::time::timeout(std::time::Duration::from_millis(u64::from(timeout)),effect)=>v.map_err(|_|Error::Timeout)?}
    }
}
fn closed<T>(f: impl FnOnce() -> Result<T>) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()?.ok()
}
unsafe fn data<'a>(p: *const u8, n: usize, max: usize) -> Result<&'a [u8]> {
    require(!p.is_null() && n > 0 && n <= max)?;
    Ok(unsafe { std::slice::from_raw_parts(p, n) })
}
unsafe fn seed(p: *const [u8; 32]) -> Result<Zeroizing<[u8; 32]>> {
    let value = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
    require(*value != [0; 32])?;
    Ok(Zeroizing::new(*value))
}
unsafe fn path(p: *const u8, n: usize) -> Result<PathBuf> {
    let bytes = unsafe { data(p, n, 4096) }?;
    let text = std::str::from_utf8(bytes).map_err(|_| Error::InvalidFields)?;
    require(!text.contains('\0'))?;
    let path = PathBuf::from(text);
    require(path.is_absolute())?;
    Ok(path)
}
fn key(v: Zeroizing<[u8; 32]>) -> Result<VaultKey> {
    VaultKey::from_bytes(v)
}
fn clean(endpoint: PqcEndpoint, mut channel: Option<mesh_connect::native::PqcConnection>) {
    if let Some(channel) = &mut channel {
        channel.abort()
    };
    if let Ok(runtime) = mesh_connect::account::compat::runtime() {
        runtime.spawn(async move {
            endpoint.close().await;
        });
    }
}
// A successful exchange may still have its final acknowledgement queued.
// Keep its owned channel alive through the existing bounded graceful shutdown.
// No borrowed callback or native context escapes into this cleanup task.
fn finish(endpoint: PqcEndpoint, mut channel: mesh_connect::native::PqcConnection) {
    if let Ok(runtime) = mesh_connect::account::compat::runtime() {
        runtime.spawn(async move {
            channel.close().await;
            endpoint.close().await;
        });
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeJoinDetails {
    pub current: NativeCheckpoint,
    pub paired: NativePeer,
    pub member: [u8; 32],
    pub installation: [u8; 32],
    pub decision: [u8; 32],
}
impl From<join::JoinDetails> for NativeJoinDetails {
    fn from(v: join::JoinDetails) -> Self {
        Self {
            current: v.current.into(),
            paired: v.paired.into(),
            member: v.member,
            installation: v.installation,
            decision: v.decision,
        }
    }
}
impl From<NativeJoinDetails> for join::JoinDetails {
    fn from(v: NativeJoinDetails) -> Self {
        Self {
            current: v.current.into(),
            paired: v.paired.into(),
            member: v.member,
            installation: v.installation,
            decision: v.decision,
        }
    }
}
pub struct Pending {
    viewer: join::Viewer,
    life: Arc<Life>,
}
struct OfferState {
    offer: join::Offer,
    channel: mesh_connect::native::PqcConnection,
    endpoint: PqcEndpoint,
}
pub struct Offer {
    state: Mutex<Option<OfferState>>,
    life: Arc<Life>,
}
pub struct Enrollment {
    state: Mutex<Option<join::Enrollment>>,
    life: Arc<Life>,
}
struct HostState {
    // Selected by native custody before listening. A peer cannot choose the
    // protocol, the account, or the target server.
    browser_server: Option<String>,
    ledger: Ledger,
    installation: DeviceIdentity,
    peer: Peer,
    endpoint: PqcEndpoint,
}
pub struct Listener {
    state: Mutex<Option<HostState>>,
    route: Vec<u8>,
    life: Arc<Life>,
}
enum HostDecision {
    Personal(join::HostReview),
    Browser(consent::Pending),
}
impl HostDecision {
    fn details(&self, host: &HostState) -> join::JoinDetails {
        match self {
            Self::Personal(review) => review.details(),
            Self::Browser(review) => join::JoinDetails {
                current: host.ledger.checkpoint(),
                paired: host.peer,
                member: review.device_id(),
                installation: review.installation_id(),
                decision: review.decision_id(),
            },
        }
    }
}
struct ReviewState {
    host: HostState,
    channel: mesh_connect::native::PqcConnection,
    review: HostDecision,
}
pub struct Review {
    state: Mutex<Option<ReviewState>>,
    life: Arc<Life>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.life.cancel()
    }
}
impl Drop for Offer {
    fn drop(&mut self) {
        if let Ok(state) = self.state.get_mut() {
            if let Some(state) = state.take() {
                self.life.cancel();
                clean(state.endpoint, Some(state.channel));
            }
        }
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        if let Ok(state) = self.state.get_mut() {
            if let Some(state) = state.take() {
                self.life.cancel();
                clean(state.endpoint, None);
            }
        }
    }
}
impl Drop for Review {
    fn drop(&mut self) {
        if let Ok(state) = self.state.get_mut() {
            if let Some(state) = state.take() {
                self.life.cancel();
                clean(state.host.endpoint, Some(state.channel));
            }
        }
    }
}
impl Drop for Enrollment {
    fn drop(&mut self) {
        if self.state.get_mut().is_ok_and(|s| s.is_some()) {
            self.life.cancel()
        }
    }
}
type Stage = extern "C" fn(
    *mut c_void,
    *const NativeCheckpoint,
    *const NativeCheckpoint,
    *const u8,
    usize,
) -> bool;
type Publish = extern "C" fn(*mut c_void, *const NativeCheckpoint) -> bool;
struct Hooks {
    context: *mut c_void,
    stage: Stage,
    publish: Publish,
}
// The native caller retains its protected-store context through the blocking
// confirm/commit operation. Callbacks are serial and must not unwind.
unsafe impl Send for Hooks {}
impl Hooks {
    fn stage(&self, prior: Checkpoint, next: Checkpoint, public: &[u8]) -> Result<()> {
        if (self.stage)(
            self.context,
            &prior.into(),
            &next.into(),
            public.as_ptr(),
            public.len(),
        ) {
            Ok(())
        } else {
            Err(Error::CredentialStore)
        }
    }
    fn publish(&self, next: Checkpoint) -> Result<()> {
        if (self.publish)(self.context, &next.into()) {
            Ok(())
        } else {
            Err(Error::CredentialStore)
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_prepare(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    p: *const u8,
    n: usize,
    trusted: *const NativeCheckpoint,
    administrator: *const NativePeer,
) -> *mut Pending {
    unsafe { pending(installation, wrapping, p, n, trusted, administrator, false) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_load(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    p: *const u8,
    n: usize,
    trusted: *const NativeCheckpoint,
    administrator: *const NativePeer,
) -> *mut Pending {
    unsafe { pending(installation, wrapping, p, n, trusted, administrator, true) }
}
unsafe fn pending(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    p: *const u8,
    n: usize,
    trusted: *const NativeCheckpoint,
    administrator: *const NativePeer,
    load: bool,
) -> *mut Pending {
    closed(|| {
        let path = unsafe { path(p, n) }?;
        let installation = DeviceIdentity::from_seed(*unsafe { seed(installation) }?)?;
        let key = key(unsafe { seed(wrapping) }?)?;
        let trusted = (*unsafe { trusted.as_ref() }.ok_or(Error::InvalidFields)?).into();
        let admin = (*unsafe { administrator.as_ref() }.ok_or(Error::InvalidFields)?).into();
        let viewer = if load {
            join::Viewer::reopen(&path, &key, installation, trusted, admin)?
        } else {
            join::Viewer::prepare(&path, &key, installation, trusted, admin)?
        };
        Ok(Pending {
            viewer,
            life: Life::new(),
        })
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_begin(
    p: *const Pending,
    route: *const u8,
    n: usize,
    relays: *const u8,
    m: usize,
    timeout_ms: u32,
) -> *mut Offer {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        require(p.life.active())?;
        let route = serde_json::from_slice(unsafe { data(route, n, 8192) }?)
            .map_err(|_| Error::InvalidFields)?;
        let relays: Vec<String> = serde_json::from_slice(unsafe { data(relays, m, 4096) }?)
            .map_err(|_| Error::InvalidFields)?;
        personal_custody::io(|runtime| {
            runtime.block_on(async {
                let endpoint = p
                    .viewer
                    .endpoint(mesh_connect::native::RelayPolicy::allowlist(relays)?)
                    .await?;
                let result = p
                    .life
                    .wait(timeout_ms, p.viewer.connect(&endpoint, &route))
                    .await;
                match result {
                    Ok((channel, offer)) => Ok(Offer {
                        state: Mutex::new(Some(OfferState {
                            offer,
                            channel,
                            endpoint,
                        })),
                        life: p.life.clone(),
                    }),
                    Err(error) => {
                        endpoint.close().await;
                        Err(error)
                    }
                }
            })
        })
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_offer_details(
    p: *const Offer,
    out: *mut NativeJoinDetails,
) -> bool {
    closed(|| {
        require(!out.is_null())?;
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        require(p.life.active())?;
        let state = p.state.lock().map_err(|_| Error::Closed)?;
        let state = state.as_ref().ok_or(Error::Closed)?;
        unsafe { out.write(state.offer.details().into()) };
        Ok(())
    })
    .is_some()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_submit(
    p: *const Offer,
    details: *const NativeJoinDetails,
    timeout_ms: u32,
) -> *mut Enrollment {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let mut state = p
            .state
            .lock()
            .map_err(|_| Error::Closed)?
            .take()
            .ok_or(Error::Closed)?;
        let details = unsafe { details.as_ref() }.copied();
        let result = match details {
            Some(details) => personal_custody::io(|runtime| {
                runtime.block_on(p.life.wait(
                    timeout_ms,
                    state.offer.confirm(details.into(), &mut state.channel),
                ))
            }),
            None => Err(Error::InvalidFields),
        };
        if result.is_ok() {
            finish(state.endpoint, state.channel)
        } else {
            clean(state.endpoint, Some(state.channel))
        };
        Ok(Enrollment {
            state: Mutex::new(Some(result?)),
            life: p.life.clone(),
        })
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_commit(
    p: *const Enrollment,
    wrapping: *const [u8; 32],
    path_ptr: *const u8,
    n: usize,
    context: *mut c_void,
    stage: Option<Stage>,
    publish: Option<Publish>,
    out: *mut NativeCheckpoint,
) -> bool {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let state = p
            .state
            .lock()
            .map_err(|_| Error::Closed)?
            .take()
            .ok_or(Error::Closed)?;
        require(p.life.active() && !out.is_null())?;
        let hooks = Hooks {
            context,
            stage: stage.ok_or(Error::InvalidFields)?,
            publish: publish.ok_or(Error::InvalidFields)?,
        };
        let path = unsafe { path(path_ptr, n) }?;
        let key = key(unsafe { seed(wrapping) }?)?;
        personal_custody::checked_path(&path, false)?;
        let next = state.commit(
            &path,
            key,
            |prior, next, public| hooks.stage(prior, next, public),
            |next| hooks.publish(next),
        )?;
        unsafe { out.write(next.into()) };
        Ok(())
    })
    .is_some()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_host_listen(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    path_ptr: *const u8,
    n: usize,
    trusted: *const NativeCheckpoint,
    joiner: *const NativePeer,
    relays: *const u8,
    m: usize,
) -> *mut Listener {
    unsafe {
        listen(
            installation,
            wrapping,
            path_ptr,
            n,
            trusted,
            joiner,
            relays,
            m,
            None,
        )
    }
}

unsafe fn server_id(server: *const u8, length: usize) -> Result<String> {
    let bytes = unsafe { data(server, length, 64) }?;
    require(
        bytes.len() == 64
            && bytes.iter().any(|b| *b != b'0')
            && bytes
                .iter()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b)),
    )?;
    String::from_utf8(bytes.to_vec()).map_err(|_| Error::InvalidFields)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_browser_join_host_listen(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    path_ptr: *const u8,
    n: usize,
    trusted: *const NativeCheckpoint,
    joiner: *const NativePeer,
    relays: *const u8,
    m: usize,
    server: *const u8,
    length: usize,
) -> *mut Listener {
    let Some(server) = closed(|| unsafe { server_id(server, length) }) else {
        return std::ptr::null_mut();
    };
    unsafe {
        listen(
            installation,
            wrapping,
            path_ptr,
            n,
            trusted,
            joiner,
            relays,
            m,
            Some(server),
        )
    }
}

unsafe fn listen(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    path_ptr: *const u8,
    n: usize,
    trusted: *const NativeCheckpoint,
    joiner: *const NativePeer,
    relays: *const u8,
    m: usize,
    browser_server: Option<String>,
) -> *mut Listener {
    closed(|| {
        let installation = DeviceIdentity::from_seed(*unsafe { seed(installation) }?)?;
        let key = key(unsafe { seed(wrapping) }?)?;
        let path = unsafe { path(path_ptr, n) }?;
        let trusted = (*unsafe { trusted.as_ref() }.ok_or(Error::InvalidFields)?).into();
        let peer = (*unsafe { joiner.as_ref() }.ok_or(Error::InvalidFields)?).into();
        personal_custody::checked_path(&path, true)?;
        let ledger = Ledger::open(&path, key, trusted, &installation)?;
        require(ledger.account().active_role(&ledger.device_id()?) == Some(Role::Administrator))?;
        let relays: Vec<String> = serde_json::from_slice(unsafe { data(relays, m, 4096) }?)
            .map_err(|_| Error::InvalidFields)?;
        let endpoint = personal_custody::io(|runtime| {
            runtime.block_on(PqcEndpoint::server(
                &installation,
                ([0, 0, 0, 0], 0).into(),
                relays,
                if browser_server.is_some() {
                    consent::SERVICE
                } else {
                    join::SERVICE
                },
            ))
        })?;
        let address = endpoint.server_address()?;
        let route = serde_json::to_vec(&PeerRoute {
            peer: Peer {
                endpoint_id: address.endpoint_id,
                certificate_sha256: address.server_certificate_sha256,
            },
            relay_urls: address.relay_urls,
            direct_addresses: address.direct_addresses,
        })
        .map_err(|_| Error::InvalidFields)?;
        Ok(Listener {
            state: Mutex::new(Some(HostState {
                browser_server,
                ledger,
                installation,
                peer,
                endpoint,
            })),
            route,
            life: Life::new(),
        })
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_host_route(
    p: *const Listener,
    out: *mut u8,
    capacity: usize,
) -> usize {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        require(p.life.active())?;
        if out.is_null() {
            require(capacity == 0)?;
            return Ok(p.route.len());
        }
        require(capacity >= p.route.len())?;
        unsafe { std::ptr::copy_nonoverlapping(p.route.as_ptr(), out, p.route.len()) };
        Ok(p.route.len())
    })
    .unwrap_or(0)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_host_receive(
    p: *const Listener,
    timeout_ms: u32,
) -> *mut Review {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let state = p
            .state
            .lock()
            .map_err(|_| Error::Closed)?
            .take()
            .ok_or(Error::Closed)?;
        personal_custody::io(|runtime| {
            runtime.block_on(async {
                let effect = async {
                    let mut channel = state.endpoint.accept().await?;
                    let result = match &state.browser_server {
                        Some(server) => consent::Pending::receive(
                            &state.ledger,
                            state.peer,
                            server.clone(),
                            &mut channel,
                        )
                        .await
                        .map(HostDecision::Browser),
                        None => join::HostReview::receive(
                            &state.ledger,
                            &state.installation,
                            state.peer,
                            &mut channel,
                        )
                        .await
                        .map(HostDecision::Personal),
                    };
                    match result {
                        Ok(review) => Ok(ReviewState {
                            host: state,
                            channel,
                            review,
                        }),
                        Err(error) => {
                            clean(state.endpoint, Some(channel));
                            Err(error)
                        }
                    }
                };
                let state = p.life.wait(timeout_ms, effect).await?;
                Ok(Review {
                    state: Mutex::new(Some(state)),
                    life: p.life.clone(),
                })
            })
        })
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_host_details(
    p: *const Review,
    out: *mut NativeJoinDetails,
) -> bool {
    unsafe { host_details(p, out, None) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_browser_join_host_details(
    p: *const Review,
    server: *const u8,
    length: usize,
    out: *mut NativeJoinDetails,
) -> bool {
    let Some(server) = closed(|| unsafe { server_id(server, length) }) else {
        return false;
    };
    unsafe { host_details(p, out, Some(&server)) }
}

unsafe fn host_details(
    p: *const Review,
    out: *mut NativeJoinDetails,
    server: Option<&str>,
) -> bool {
    closed(|| {
        require(!out.is_null())?;
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        require(p.life.active())?;
        let state = p.state.lock().map_err(|_| Error::Closed)?;
        let state = state.as_ref().ok_or(Error::Closed)?;
        require(state.host.browser_server.as_deref() == server && !state.channel.is_closed())?;
        unsafe { out.write(state.review.details(&state.host).into()) };
        Ok(())
    })
    .is_some()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_host_confirm(
    p: *const Review,
    details: *const NativeJoinDetails,
    context: *mut c_void,
    stage: Option<Stage>,
    publish: Option<Publish>,
    timeout_ms: u32,
    out: *mut NativeCheckpoint,
) -> bool {
    unsafe { host_confirm(p, details, context, stage, publish, timeout_ms, out, None) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_browser_join_host_confirm(
    p: *const Review,
    details: *const NativeJoinDetails,
    server: *const u8,
    length: usize,
    context: *mut c_void,
    stage: Option<Stage>,
    publish: Option<Publish>,
    timeout_ms: u32,
    out: *mut NativeCheckpoint,
) -> bool {
    // Even a malformed confirmation consumes the pending decision.
    unsafe {
        host_confirm(
            p,
            details,
            context,
            stage,
            publish,
            timeout_ms,
            out,
            Some((server, length)),
        )
    }
}

unsafe fn host_confirm(
    p: *const Review,
    details: *const NativeJoinDetails,
    context: *mut c_void,
    stage: Option<Stage>,
    publish: Option<Publish>,
    timeout_ms: u32,
    out: *mut NativeCheckpoint,
    server: Option<(*const u8, usize)>,
) -> bool {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let mut state = p
            .state
            .lock()
            .map_err(|_| Error::Closed)?
            .take()
            .ok_or(Error::Closed)?;
        let confirmed = unsafe { details.as_ref() }.copied();
        let hooks = match (stage, publish) {
            (Some(stage), Some(publish)) => Some(Arc::new(Mutex::new(Hooks {
                context,
                stage,
                publish,
            }))),
            _ => None,
        };
        let selected = server
            .map(|(ptr, len)| unsafe { server_id(ptr, len) })
            .transpose();
        let result = match (confirmed, hooks, selected) {
            (Some(details), Some(hooks), Ok(server))
                if !out.is_null()
                    && server == state.host.browser_server
                    && state.review.details(&state.host) == details.into() =>
            {
                let prior = state.host.ledger.checkpoint();
                personal_custody::io(|runtime| {
                    let stage = |old, next, change: &mesh_connect::account::authority::Change| {
                        hooks.lock().map_err(|_| Error::Closed)?.stage(
                            old,
                            next,
                            &serde_json::to_vec(change).map_err(|_| Error::InvalidFields)?,
                        )
                    };
                    let publish = |next| hooks.lock().map_err(|_| Error::Closed)?.publish(next);
                    runtime.block_on(p.life.wait(timeout_ms, async {
                        match state.review {
                            HostDecision::Personal(review) => {
                                review
                                    .approve(
                                        details.into(),
                                        &mut state.host.ledger,
                                        &mut state.channel,
                                        stage,
                                        publish,
                                    )
                                    .await
                            }
                            HostDecision::Browser(review) => {
                                review
                                    .approve(
                                        details.decision,
                                        &mut state.host.ledger,
                                        &mut state.channel,
                                        |next, change| stage(prior, next, change),
                                        |ledger, old| {
                                            require(old == prior)?;
                                            publish(ledger.checkpoint())
                                        },
                                    )
                                    .await?;
                                Ok(state.host.ledger.checkpoint())
                            }
                        }
                    }))
                })
            }
            _ => Err(Error::InvalidFields),
        };
        if result.is_ok() {
            finish(state.host.endpoint, state.channel)
        } else {
            clean(state.host.endpoint, Some(state.channel))
        };
        let current = result?;
        require(!out.is_null())?;
        unsafe { out.write(current.into()) };
        Ok(())
    })
    .is_some()
}
macro_rules! life_api {
    ($cancel:ident,$free:ident,$ty:ty) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $cancel(p: *const $ty) {
            if let Some(p) = unsafe { p.as_ref() } {
                p.life.cancel()
            }
        }
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $free(p: *mut $ty) {
            if !p.is_null() {
                drop(unsafe { Box::from_raw(p) })
            }
        }
    };
}
life_api!(
    bf_native_personal_join_cancel,
    bf_native_personal_join_free,
    Pending
);
life_api!(
    bf_native_personal_join_offer_cancel,
    bf_native_personal_join_offer_free,
    Offer
);
life_api!(
    bf_native_personal_join_enrollment_cancel,
    bf_native_personal_join_enrollment_free,
    Enrollment
);
life_api!(
    bf_native_personal_join_host_cancel,
    bf_native_personal_join_host_free,
    Listener
);
life_api!(
    bf_native_personal_join_host_review_cancel,
    bf_native_personal_join_host_review_free,
    Review
);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_reconcile_host(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    path_ptr: *const u8,
    n: usize,
    prior: *const NativeCheckpoint,
    target: *const NativeCheckpoint,
    pending: *const u8,
    m: usize,
    context: *mut c_void,
    publish: Option<Publish>,
    out: *mut NativeCheckpoint,
) -> bool {
    unsafe {
        reconcile_host(
            installation,
            wrapping,
            path_ptr,
            n,
            prior,
            target,
            pending,
            m,
            context,
            publish,
            out,
            false,
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_browser_join_reconcile_host(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    path_ptr: *const u8,
    n: usize,
    prior: *const NativeCheckpoint,
    target: *const NativeCheckpoint,
    pending: *const u8,
    m: usize,
    context: *mut c_void,
    publish: Option<Publish>,
    out: *mut NativeCheckpoint,
) -> bool {
    unsafe {
        reconcile_host(
            installation,
            wrapping,
            path_ptr,
            n,
            prior,
            target,
            pending,
            m,
            context,
            publish,
            out,
            true,
        )
    }
}

unsafe fn reconcile_host(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    path_ptr: *const u8,
    n: usize,
    prior: *const NativeCheckpoint,
    target: *const NativeCheckpoint,
    pending: *const u8,
    m: usize,
    context: *mut c_void,
    publish: Option<Publish>,
    out: *mut NativeCheckpoint,
    browser: bool,
) -> bool {
    closed(|| {
        require(!out.is_null())?;
        let prior = (*unsafe { prior.as_ref() }.ok_or(Error::InvalidFields)?).into();
        let target = (*unsafe { target.as_ref() }.ok_or(Error::InvalidFields)?).into();
        let path = unsafe { path(path_ptr, n) }?;
        let install = DeviceIdentity::from_seed(*unsafe { seed(installation) }?)?;
        let key = key(unsafe { seed(wrapping) }?)?;
        let change = serde_json::from_slice(unsafe { data(pending, m, 65536) }?)
            .map_err(|_| Error::InvalidFields)?;
        let publish = publish.ok_or(Error::InvalidFields)?;
        personal_custody::checked_path(&path, true)?;
        let reconcile = if browser {
            join::reconcile_browser
        } else {
            join::reconcile
        };
        let ledger = reconcile(&path, key, &install, prior, target, &change)?;
        require(publish(context, &ledger.checkpoint().into()))?;
        unsafe { out.write(ledger.checkpoint().into()) };
        Ok(())
    })
    .is_some()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_join_recover_viewer(
    p: *const Pending,
    wrapping: *const [u8; 32],
    path_ptr: *const u8,
    n: usize,
    target: *const NativeCheckpoint,
    public: *const u8,
    m: usize,
    context: *mut c_void,
    publish: Option<Publish>,
    out: *mut NativeCheckpoint,
) -> bool {
    closed(|| {
        require(!out.is_null())?;
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        require(p.life.active())?;
        let target = (*unsafe { target.as_ref() }.ok_or(Error::InvalidFields)?).into();
        let path = unsafe { path(path_ptr, n) }?;
        let key = key(unsafe { seed(wrapping) }?)?;
        let public = unsafe { data(public, m, 8 * 1024 * 1024) }?;
        let publish = publish.ok_or(Error::InvalidFields)?;
        let existing = match path.symlink_metadata() {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Err(Error::CredentialStore),
        };
        personal_custody::checked_path(&path, existing)?;
        let current = p
            .viewer
            .recover_enrollment(&path, key, target, public, |next| {
                require(publish(context, &next.into()))
            })?;
        unsafe { out.write(current.into()) };
        Ok(())
    })
    .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cancellation_is_observed_even_before_subscription() {
        let life = Life::new();
        life.cancel();
        let result = life
            .wait(50, async {
                panic!("cancelled effect was polled");
                #[allow(unreachable_code)]
                Ok::<(), Error>(())
            })
            .await;
        assert!(result.is_err());
    }
}
