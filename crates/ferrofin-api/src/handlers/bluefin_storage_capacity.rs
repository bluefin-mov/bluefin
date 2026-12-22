//! Return only the usable headroom of the caller's grant. A capacity check
//! never creates a directory or returns filenames, device lists or host paths.
use super::*;

#[cfg(unix)]
fn free_bytes(root: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(root.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: path is a live C string and the output is writable. Only read
    // the struct after statvfs reports that it initialized the result.
    let fs = unsafe {
        if libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
            return None;
        }
        stat.assume_init()
    };
    #[allow(clippy::useless_conversion)]
    Some(u64::from(fs.f_bavail).saturating_mul(u64::from(fs.f_frsize)))
}

#[cfg(windows)]
fn free_bytes(root: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            path: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let path: Vec<_> = root.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut bytes = 0;
    // SAFETY: path is NUL terminated, bytes is writable and both unused
    // optional outputs are null. available respects the caller's disk quota.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut bytes,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(bytes)
}

#[cfg(not(any(unix, windows)))]
fn free_bytes(_: &Path) -> Option<u64> {
    None
}

fn headroom(quota: u64, used: u64, free: Option<u64>, copies: usize) -> u64 {
    if quota != UNLIMITED && copies >= MAX_FILES {
        return 0;
    }
    quota.saturating_sub(used).min(free.unwrap_or(0))
}

pub(super) async fn report(
    service: &Service,
    root: PathBuf,
    space: String,
    ceiling: u64,
    media_allowed: bool,
) -> Result<Value, ApiError> {
    let available = tokio::task::spawn_blocking(move || {
        let quota = limit(&root, ceiling)?;
        if quota == UNLIMITED {
            return Ok(free_bytes(&root).unwrap_or(0).min(MAX_SAFE_BYTES));
        }
        let (used, copies) = inventory(&root, &root.join(space)).map_err(storage)?;
        Ok::<_, ApiError>(headroom(quota, used, free_bytes(&root), copies.len()))
    })
    .await
    .map_err(storage)??;
    // A bounded, coarse signal distinguishes populated libraries from empty
    // hosts. Do not disclose any title, exact catalog count or device size.
    let populated = media_allowed
        && available > 0
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM BaseItems WHERE IsFolder=0 AND IsVirtualItem=0
          AND MediaType IN ('Audio','Video','Book') AND Path IS NOT NULL AND Path!=''
          LIMIT 1 OFFSET 99)",
        )
        .fetch_one(service.db.pool())
        .await
        .unwrap_or(false);
    Ok(json!({"length":0,"writable":true,"available":available,"populated":populated}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mesh_storage_respects_quota_available_disk_and_file_limit() {
        assert_eq!(headroom(100, 20, Some(400), 0), 80);
        assert_eq!(headroom(100, 20, Some(30), 0), 30);
        assert_eq!(headroom(100, 120, Some(30), 0), 0);
        assert_eq!(headroom(100, 20, Some(30), MAX_FILES), 0);
        assert_eq!(headroom(100, 20, None, 0), 0);
        #[cfg(any(unix, windows))]
        assert!(free_bytes(&std::env::temp_dir()).is_some());
    }
}
