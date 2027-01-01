//! Private, exclusively leased persistent endpoint identity. Never formatted or logged.
use anyhow::{Result, ensure};
use bluefin_mesh_connect::vault::{OVERHEAD, Record, VaultKey};
use rustix::fs::{Mode, OFlags, openat, renameat};
use std::ffi::{OsStr, OsString};
use std::{
    ffi::CString,
    fs::File,
    io::{Read, Write},
    os::fd::{AsRawFd, FromRawFd},
    os::unix::fs::MetadataExt,
    path::{Component, Path},
};
use zeroize::Zeroizing;

fn parent(path: &Path) -> Result<(File, &OsStr)> {
    ensure!(path.is_absolute(), "identity path must be absolute");
    let mut dir = File::open("/")?;
    let components = path.components().collect::<Vec<_>>();
    let Some(Component::Normal(name)) = components.last() else {
        anyhow::bail!("identity filename required")
    };
    for component in &components[1..components.len() - 1] {
        let Component::Normal(part) = component else {
            anyhow::bail!("identity path must be normalized")
        };
        let part = CString::new(part.as_encoded_bytes())?;
        // SAFETY: live directory descriptor and NUL-terminated component; owned fd on success.
        let fd = unsafe {
            libc::openat(
                dir.as_raw_fd(),
                part.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        ensure!(fd >= 0, "identity directory unavailable");
        // SAFETY: openat returned a unique owned fd.
        dir = unsafe { File::from_raw_fd(fd) };
    }
    let meta = dir.metadata()?;
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    ensure!(
        meta.uid() == uid && meta.mode() & 0o777 == 0o700,
        "identity directory must be owned and mode 0700"
    );
    Ok((dir, name))
}

fn suffix(name: &OsStr, ending: &str) -> OsString {
    let mut result = name.to_owned();
    result.push(ending);
    result
}

fn private_file(dir: &File, name: &OsStr, create: bool) -> Result<Option<File>> {
    let mut flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    if create {
        flags |= OFlags::CREATE | OFlags::EXCL;
    }
    let file = match openat(dir, name, flags, Mode::RUSR | Mode::WUSR) {
        Ok(fd) => File::from(fd),
        Err(rustix::io::Errno::NOENT) if !create => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let meta = file.metadata()?;
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    ensure!(
        meta.is_file() && meta.uid() == uid && meta.mode() & 0o777 == 0o600 && meta.nlink() == 1,
        "identity must be an owned private regular file"
    );
    file.try_lock()
        .map_err(|_| anyhow::anyhow!("identity already leased"))?;
    Ok(Some(file))
}

fn create_file(dir: &File, name: &OsStr) -> Result<File> {
    private_file(dir, name, true)?.ok_or_else(|| anyhow::anyhow!("identity create failed"))
}

fn read_key(file: &mut File) -> Result<(VaultKey, [u8; 32])> {
    ensure!(
        file.metadata()?.len() == 64,
        "invalid identity wrapping record"
    );
    let mut key = Zeroizing::new([0; 32]);
    let mut pin = [0; 32];
    file.read_exact(key.as_mut())?;
    file.read_exact(&mut pin)?;
    Ok((VaultKey::from_bytes(key)?, pin))
}

/// Keep the existing and replacement leases simultaneously across the rename.
/// A pending wrapping record pins the old endpoint throughout an interrupted
/// conversion. A committed record forbids accepting any plaintext seed again.
pub(crate) fn open(path: &Path) -> Result<(iroh::SecretKey, File)> {
    let keys = std::env::var_os("BLUEFIN_CONNECT_KEY_DIR");
    open_at(path, keys.as_deref().map(Path::new))
}

fn open_at(path: &Path, key_directory: Option<&Path>) -> Result<(iroh::SecretKey, File)> {
    let (dir, name) = parent(path)?;
    let key_name = suffix(name, ".bf-key");
    let pending = suffix(name, ".bf-pending");

    let key_dir = match key_directory {
        Some(base) => {
            let separate = parent(&base.join(&key_name))?.0;
            let data = dir.metadata()?;
            let keys = separate.metadata()?;
            ensure!(
                (data.dev(), data.ino()) != (keys.dev(), keys.ino()),
                "configured identity key directory must be separate"
            );
            // Do not proceed with ambiguous copies or create a new identity
            // over evidence of a migration at the previous custody location.
            for sibling in [&key_name, &pending] {
                ensure!(
                    private_file(&dir, sibling, false)?.is_none(),
                    "resolve existing sibling identity custody first"
                );
            }
            separate
        }
        None => dir.try_clone()?,
    };
    let existing = private_file(&dir, name, false)?;
    let mut committed = private_file(&key_dir, &key_name, false)?;
    let mut preparing = private_file(&key_dir, &pending, false)?;
    ensure!(
        committed.is_none() || preparing.is_none(),
        "ambiguous identity custody"
    );
    let created = existing.is_none();
    let mut file = match existing {
        Some(file) => file,
        None => {
            ensure!(
                committed.is_none() && preparing.is_none(),
                "identity is missing"
            );
            create_file(&dir, name)?
        }
    };
    let size = usize::try_from(file.metadata()?.len())?;
    let key_present = committed.is_some() || preparing.is_some();
    if size == 32 + OVERHEAD {
        let record = committed
            .as_mut()
            .or(preparing.as_mut())
            .ok_or_else(|| anyhow::anyhow!("identity wrapping key unavailable"))?;
        let (key, pin) = read_key(record)?;
        let mut envelope = [0; 32 + OVERHEAD];
        file.read_exact(&mut envelope)?;
        let plain = key.open(Record::ServerIdentity, &envelope)?;
        let seed = iroh::SecretKey::from_bytes(plain.as_slice().try_into()?);
        ensure!(
            seed.public().as_bytes() == &pin,
            "unexpected endpoint identity"
        );
        if preparing.is_some() {
            // A prior attempt may have stopped after rename but before the
            // identity directory was synchronized. Retry that barrier first.
            dir.sync_all()?;
            renameat(&key_dir, &pending, &key_dir, &key_name)?;
            key_dir.sync_all()?;
        }
        return Ok((seed, file));
    }
    ensure!(committed.is_none(), "refusing unsealed identity");
    let identity = if size == 32 {
        let mut bytes = Zeroizing::new([0; 32]);
        file.read_exact(bytes.as_mut())?;
        iroh::SecretKey::from_bytes(&bytes)
    } else {
        ensure!(
            size == 0 && !key_present && created,
            "invalid identity length"
        );
        iroh::SecretKey::generate()
    };
    let key = if let Some(record) = preparing.as_mut() {
        let (key, pin) = read_key(record)?;
        ensure!(
            identity.public().as_bytes() == &pin,
            "unexpected migration identity"
        );
        key
    } else {
        let key = VaultKey::generate()?;
        let mut record = create_file(&key_dir, &pending)?;
        record.write_all(key.for_storage())?;
        record.write_all(identity.public().as_bytes())?;
        record.sync_all()?;
        key_dir.sync_all()?;
        key
    };
    let bytes = Zeroizing::new(identity.to_bytes());
    let sealed = key.seal(Record::ServerIdentity, bytes.as_ref())?;
    // Never truncate an existing path, even on retry after a crash.
    let staging_id = iroh::SecretKey::generate().public();
    let staged = suffix(name, &format!(".bf-next-{staging_id}"));
    let mut next = create_file(&dir, &staged)?;
    next.write_all(&sealed)?;
    next.sync_all()?;
    renameat(&dir, &staged, &dir, name)?;
    dir.sync_all()?;
    renameat(&key_dir, &pending, &key_dir, &key_name)?;
    key_dir.sync_all()?;
    Ok((identity, next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    #[test]
    fn configured_key_custody_requires_a_distinct_directory_and_no_sibling_records() {
        let data = tempfile::tempdir().unwrap();
        let keys = tempfile::tempdir().unwrap();
        for dir in [data.path(), keys.path()] {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let path = data.path().join("endpoint");
        assert!(open_at(&path, Some(data.path())).is_err());
        assert!(!path.exists());
        let open = || open_at(&path, Some(keys.path()));
        let public = open().unwrap().0.public();
        let envelope = std::fs::read(&path).unwrap();
        let active = keys.path().join("endpoint.bf-key");
        for name in ["endpoint.bf-key", "endpoint.bf-pending"] {
            let stale = data.path().join(name);
            std::fs::copy(&active, &stale).unwrap();
            assert!(open().is_err());
            assert_eq!(std::fs::read(&path).unwrap(), envelope);
            std::fs::remove_file(stale).unwrap();
        }
        assert_eq!(open().unwrap().0.public(), public);
        std::fs::remove_file(&path).unwrap();
        assert!(open().is_err());
        assert!(!path.exists());
        assert!(active.exists());
    }

    #[test]
    fn migration_pins_the_legacy_identity_across_interruption_and_rejects_downgrade() {
        let d = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        for path in [d.path(), external.path()] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let key = iroh::SecretKey::generate();
        let path = d.path().join("legacy");
        let wrapping = external.path().join("legacy.bf-key");
        let pending = external.path().join("legacy.bf-pending");
        std::fs::write(&path, key.to_bytes()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let load = || open_at(&path, Some(external.path()));
        let (first, lease) = load().unwrap();
        assert_eq!(first.public(), key.public());
        assert!(load().is_err());
        drop(lease);
        let mut bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"BFCV\x01"));
        assert!(!bytes.windows(32).any(|w| w == key.to_bytes()));
        assert!(!d.path().join("legacy.bf-key").exists());
        std::fs::rename(&wrapping, &pending).unwrap();
        assert_eq!(load().unwrap().0.public(), key.public());
        assert!(wrapping.exists() && !pending.exists());
        *bytes.last_mut().unwrap() ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        assert!(load().is_err());
        std::fs::write(&path, key.to_bytes()).unwrap();
        assert!(load().is_err());
        std::fs::rename(&wrapping, &pending).unwrap();
        std::fs::write(&path, iroh::SecretKey::generate().to_bytes()).unwrap();
        assert!(load().is_err());
        std::fs::write(&path, key.to_bytes()).unwrap();
        assert_eq!(load().unwrap().0.public(), key.public());
        std::fs::remove_file(wrapping).unwrap();
        assert!(load().is_err());
    }

    #[test]
    fn identity_is_stable_private_and_exclusive() {
        let d = tempfile::tempdir().unwrap();
        std::fs::set_permissions(d.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let p = d.path().join("key");
        let (a, lease) = open(&p).unwrap();
        assert!(open(&p).is_err());
        drop(lease);
        let (b, lease) = open(&p).unwrap();
        assert_eq!(a.public(), b.public());
        drop(lease);
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(open(&p).is_err());
        std::fs::remove_file(&p).unwrap();
        symlink("absent", &p).unwrap();
        assert!(open(&p).is_err());
        std::fs::remove_file(&p).unwrap();
        std::fs::write(&p, b"short").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(open(&p).is_err());
        let alias = d.path().join("alias");
        symlink(d.path(), &alias).unwrap();
        assert!(open(&alias.join("key")).is_err());
        std::fs::remove_file(&p).unwrap();
        assert!(open(&p).is_err());
        std::fs::remove_file(d.path().join("key.bf-key")).unwrap();
        let (_, lease) = open(&p).unwrap();
        drop(lease);
        let hardlink = d.path().join("second-name");
        std::fs::hard_link(&p, &hardlink).unwrap();
        assert!(open(&p).is_err());
        std::fs::remove_file(hardlink).unwrap();
        std::fs::set_permissions(d.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(open(&p).is_err());
    }
}
