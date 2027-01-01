//! Native setup and recovery after explicit local verification and consent.
//! Never expose these entry points to browser JavaScript.
use super::*;
use mesh_connect::account::{
    authority::personal_bootstrap::{Bootstrap, Details},
    vault::VaultKey,
};
use personal_custody::NativeCheckpoint;
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeBootstrapDetails {
    pub current: NativeCheckpoint,
    pub member: [u8; 32],
    pub installation: [u8; 32],
}
impl From<Details> for NativeBootstrapDetails {
    fn from(v: Details) -> Self {
        Self {
            current: v.current.into(),
            member: v.member,
            installation: v.installation,
        }
    }
}
pub struct NativeBootstrap(Mutex<Bootstrap>);
type Protect = extern "C" fn(
    *mut c_void,
    *const NativeBootstrapDetails,
    *const u8,
    usize,
    *const u8,
    usize,
) -> bool;
type Stage = extern "C" fn(*mut c_void, *const NativeCheckpoint, *const u8, usize) -> bool;
type Publish = extern "C" fn(*mut c_void, *const NativeCheckpoint) -> bool;
type Discard = extern "C" fn(*mut c_void, *const NativeBootstrapDetails) -> bool;
fn closed<T>(f: impl FnOnce() -> Result<T>) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()?.ok()
}
fn accepted(v: bool) -> Result<()> {
    if v {
        Ok(())
    } else {
        Err(Error::CredentialStore)
    }
}
unsafe fn bytes<'a>(p: *const u8, n: usize, max: usize) -> Result<&'a [u8]> {
    if p.is_null() || n == 0 || n > max {
        return Err(Error::InvalidFields);
    }
    Ok(unsafe { std::slice::from_raw_parts(p, n) })
}
unsafe fn secret(p: *const [u8; 32]) -> Result<Zeroizing<[u8; 32]>> {
    let v = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
    if *v == [0; 32] {
        return Err(Error::InvalidFields);
    }
    Ok(Zeroizing::new(*v))
}
unsafe fn path(p: *const u8, n: usize) -> Result<PathBuf> {
    let v = std::str::from_utf8(unsafe { bytes(p, n, 4096) }?).map_err(|_| Error::InvalidFields)?;
    if v.contains('\0') {
        return Err(Error::InvalidFields);
    }
    Ok(PathBuf::from(v))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_bootstrap_create(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    p: *const u8,
    n: usize,
    context: *mut c_void,
    protect: Option<Protect>,
) -> *mut NativeBootstrap {
    closed(|| {
        let protect = protect.ok_or(Error::InvalidFields)?;
        let path = unsafe { path(p, n) }?;
        let installation = DeviceIdentity::from_seed(*unsafe { secret(installation) }?)?;
        let key = VaultKey::from_bytes(unsafe { secret(wrapping) }?)?;
        Bootstrap::create(&path, &key, installation, |details, archive, credential| {
            accepted(protect(
                context,
                &details.into(),
                archive.as_ptr(),
                archive.len(),
                credential.as_ptr(),
                credential.len(),
            ))
        })
        .map(|v| NativeBootstrap(Mutex::new(v)))
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_bootstrap_load(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    p: *const u8,
    n: usize,
    trusted: *const NativeCheckpoint,
    archive: *const u8,
    archive_len: usize,
    credential: *const u8,
    credential_len: usize,
) -> *mut NativeBootstrap {
    closed(|| {
        let path = unsafe { path(p, n) }?;
        let installation = DeviceIdentity::from_seed(*unsafe { secret(installation) }?)?;
        let key = VaultKey::from_bytes(unsafe { secret(wrapping) }?)?;
        let trusted = *unsafe { trusted.as_ref() }.ok_or(Error::InvalidFields)?;
        let archive = unsafe { bytes(archive, archive_len, 8192) }?;
        let credential = std::str::from_utf8(unsafe { bytes(credential, credential_len, 4096) }?)
            .map_err(|_| Error::InvalidFields)?;
        Bootstrap::reopen(
            &path,
            &key,
            installation,
            trusted.into(),
            archive,
            credential,
        )
        .map(|v| NativeBootstrap(Mutex::new(v)))
    })
    .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_bootstrap_cancel_pending(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    p: *const u8,
    n: usize,
    context: *mut c_void,
    discard: Option<Discard>,
) -> bool {
    closed(|| {
        let discard = discard.ok_or(Error::InvalidFields)?;
        let path = unsafe { path(p, n) }?;
        let installation = DeviceIdentity::from_seed(*unsafe { secret(installation) }?)?;
        let key = VaultKey::from_bytes(unsafe { secret(wrapping) }?)?;
        Bootstrap::discard_pending(&path, &key, installation, |details| {
            accepted(discard(context, &details.into()))
        })
    })
    .is_some()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_bootstrap_details(
    p: *const NativeBootstrap,
    out: *mut NativeBootstrapDetails,
) -> bool {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let out = unsafe { out.as_mut() }.ok_or(Error::InvalidFields)?;
        *out =
            p.0.lock()
                .map_err(|_| Error::Authentication)?
                .details()?
                .into();
        Ok(())
    })
    .is_some()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_bootstrap_commit(
    p: *const NativeBootstrap,
    wrapping: *const [u8; 32],
    membership: *const u8,
    n: usize,
    context: *mut c_void,
    stage: Option<Stage>,
    publish: Option<Publish>,
    out: *mut NativeCheckpoint,
) -> bool {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        let out = unsafe { out.as_mut() }.ok_or(Error::InvalidFields)?;
        let stage = stage.ok_or(Error::InvalidFields)?;
        let publish = publish.ok_or(Error::InvalidFields)?;
        let key = VaultKey::from_bytes(unsafe { secret(wrapping) }?)?;
        let path = unsafe { path(membership, n) }?;
        let checkpoint = p.0.lock().map_err(|_| Error::Authentication)?.commit(
            &path,
            key,
            |target, public| {
                accepted(stage(
                    context,
                    &target.into(),
                    public.as_ptr(),
                    public.len(),
                ))
            },
            |target| accepted(publish(context, &target.into())),
        )?;
        *out = checkpoint.into();
        Ok(())
    })
    .is_some()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_bootstrap_free(p: *mut NativeBootstrap) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_bootstrap_cleanup_complete(
    p: *const NativeBootstrap,
) -> bool {
    closed(|| {
        let p = unsafe { p.as_ref() }.ok_or(Error::InvalidFields)?;
        Ok(p.0
            .lock()
            .map_err(|_| Error::Authentication)?
            .cleanup_complete())
    })
    .unwrap_or(false)
}

type RecoveryStage = extern "C" fn(
    *mut c_void,
    *const NativeCheckpoint,
    *const NativeCheckpoint,
    *const u8,
    usize,
) -> bool;

/// # Safety
/// Inputs are borrowed for this call only. The native owner must verify the
/// user and provide a current independent checkpoint, exclusive output and
/// synchronous non-unwinding callbacks implementing the protected CAS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bf_native_personal_restore_offline(
    installation: *const [u8; 32],
    wrapping: *const [u8; 32],
    membership: *const u8,
    n: usize,
    prior: *const NativeCheckpoint,
    history: *const u8,
    history_len: usize,
    archive: *const u8,
    archive_len: usize,
    credential: *const u8,
    credential_len: usize,
    pending: *const u8,
    pending_len: usize,
    context: *mut c_void,
    stage: Option<RecoveryStage>,
    publish: Option<Stage>,
    out: *mut NativeCheckpoint,
) -> bool {
    use mesh_connect::account::authority::{Recovery, ledger::OfflineRestore};
    closed(|| {
        let out = unsafe { out.as_mut() }.ok_or(Error::InvalidFields)?;
        let stage = stage.ok_or(Error::InvalidFields)?;
        let publish = publish.ok_or(Error::InvalidFields)?;
        let path = unsafe { path(membership, n) }?;
        let seed = unsafe { secret(installation) }?;
        let wrapping = unsafe { secret(wrapping) }?;
        let installation = DeviceIdentity::from_seed(*seed)?;
        let key = VaultKey::from_bytes(wrapping)?;
        let prior = *unsafe { prior.as_ref() }.ok_or(Error::InvalidFields)?;
        let history =
            serde_json::from_slice(unsafe { bytes(history, history_len, 8 * 1024 * 1024) }?)
                .map_err(|_| Error::InvalidFields)?;
        let archive = unsafe { bytes(archive, archive_len, 8192) }?.to_vec();
        let credential = std::str::from_utf8(unsafe { bytes(credential, credential_len, 4096) }?)
            .map_err(|_| Error::InvalidFields)?;
        let kit = Recovery {
            archive,
            credential: credential.to_owned().into(),
        };
        let pending = if pending.is_null() && pending_len == 0 {
            None
        } else {
            Some(unsafe { bytes(pending, pending_len, 128 * 1024) }?)
        };
        let restore = OfflineRestore {
            prior: prior.into(),
            history,
            kit: &kit,
            pending,
        };
        let target = restore.commit(
            &path,
            key,
            &installation,
            |from, to, sealed| {
                accepted(stage(
                    context,
                    &from.into(),
                    &to.into(),
                    sealed.as_ptr(),
                    sealed.len(),
                ))
            },
            |target, public| {
                accepted(publish(
                    context,
                    &target.into(),
                    public.as_ptr(),
                    public.len(),
                ))
            },
        )?;
        *out = target.into();
        Ok(())
    })
    .is_some()
}
