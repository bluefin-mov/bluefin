//! Common native custody for account, pairing and library journals.
//! Caller holds the process lease. A pending key ID survives interrupted
//! conversion. A committed ID disables all legacy plaintext decoders.
use crate::{
    desktop_account_vault::{options, private_directory, protect, regular, unprotect},
    protocol::Result,
};
use mesh_connect::account::vault::{OVERHEAD, Record, VaultKey};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;
use zeroize::Zeroizing;

const ERROR: &str =
    "Cannot unlock the Bluefin credential vault. Restore its key and saved records together.";

pub(crate) fn key_directory(_root: &Path) -> Result<PathBuf> {
    #[cfg(test)]
    let dir = _root.join("test-keys");
    #[cfg(all(not(test), target_os = "windows"))]
    let dir =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(ERROR)?).join("Bluefin/ConnectKeys");
    #[cfg(all(not(test), target_os = "linux", feature = "vega-device-links"))]
    let dir = PathBuf::from("/data/bluefin-connect-keys");
    #[cfg(all(
        not(test),
        not(target_os = "windows"),
        not(all(target_os = "linux", feature = "vega-device-links"))
    ))]
    let dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .ok_or(ERROR)?
        .join("Bluefin/ConnectKeys");
    if !dir.is_absolute() {
        return Err(ERROR.into());
    }
    private_directory(&dir)?;
    Ok(dir)
}

pub(crate) fn read(path: &Path, limit: usize) -> Result<Zeroizing<Vec<u8>>> {
    let meta = fs::symlink_metadata(path).map_err(|_| ERROR)?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(ERROR.into());
    }
    let file = File::open(path).map_err(|_| ERROR)?;
    regular(path, &file)?;
    let mut data = Zeroizing::new(Vec::new());
    file.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| ERROR)?;
    if data.len() != meta.len() as usize {
        return Err(ERROR.into());
    }
    Ok(data)
}

fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|_| ERROR)?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

pub(crate) fn write(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let dir = path.parent().ok_or(ERROR)?;
    let temp = dir.join(format!("staging-{}.tmp", Uuid::new_v4()));
    let mut file = options()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|_| ERROR)?;
    let result = (|| {
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| ERROR)?;
        drop(file);
        if replace {
            fs::rename(&temp, path).map_err(|_| ERROR)?;
        } else {
            if fs::symlink_metadata(path).is_ok() {
                return Err(ERROR.into());
            }
            crate::desktop_account_vault::commit_file(&temp, path)?;
        }
        sync_dir(dir)
    })();
    let _ = fs::remove_file(temp);
    result
}

fn load_key(dir: &Path, marker: &Path) -> Result<VaultKey> {
    let id = Uuid::from_slice(&read(marker, 16)?).map_err(|_| ERROR)?;
    let wrapped = read(&dir.join(id.simple().to_string()), 4096)?;
    let key = Zeroizing::new(unprotect(&wrapped)?);
    let mut bytes = Zeroizing::new([0; 32]);
    if key.len() != bytes.len() {
        return Err(ERROR.into());
    }
    bytes.copy_from_slice(&key);
    VaultKey::from_bytes(bytes).map_err(|_| ERROR.into())
}

// Only a definite absence permits first use. A dangling link, directory or
// unreadable marker is evidence of existing custody, never a new vault.
pub(crate) fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(ERROR.into()),
    }
}

pub(crate) fn current(root: &Path) -> Result<VaultKey> {
    if present(&root.join("vault.pending"))? {
        return Err(ERROR.into());
    }
    load_key(&key_directory(root)?, &root.join("vault.id"))
}

/// Only called during exclusive open. Each replacement is independently
/// authenticated on readback, so a crash can resume with mixed old/new files.
pub(crate) fn unlock(
    root: &Path,
    records: impl IntoIterator<Item = (PathBuf, Record, usize)>,
) -> Result<VaultKey> {
    let marker = root.join("vault.id");
    if present(&marker)? {
        return current(root);
    }
    let pending = root.join("vault.pending");
    let dir = key_directory(root)?;
    let records: Vec<_> = records.into_iter().collect();
    if !present(&pending)? {
        // Lost metadata is not first use. Refuse to create a replacement key.
        for (path, _, limit) in &records {
            if read(path, limit + OVERHEAD)?.starts_with(b"BFCV") {
                return Err(ERROR.into());
            }
        }
        let key = VaultKey::generate().map_err(|_| ERROR)?;
        let id = Uuid::new_v4();
        let wrapped = Zeroizing::new(protect(key.for_storage())?);
        write(&dir.join(id.simple().to_string()), &wrapped, false)?;
        write(&pending, id.as_bytes(), false)?;
    }
    let key = load_key(&dir, &pending)?;
    for (path, kind, limit) in records {
        let bytes = read(&path, limit + OVERHEAD)?;
        if bytes.starts_with(b"BFCV") {
            key.open(kind, &bytes).map_err(|_| ERROR)?;
            continue;
        }
        // The prior device journal was UTF-8 on every host. The account
        // adapter used DPAPI on Windows and OS file permissions elsewhere.
        let plain = if matches!(kind, Record::Devices(_)) {
            bytes
        } else {
            Zeroizing::new(unprotect(&bytes)?)
        };
        if plain.len() > limit {
            return Err(ERROR.into());
        }
        let mut json: serde_json::Value = serde_json::from_slice(&plain).map_err(|_| ERROR)?;
        let valid = json["version"] == 1
            && match kind {
                Record::Devices(rev) => json["revision"] == rev && json["profile"].is_object(),
                Record::Account(rev) | Record::Libraries(rev) => {
                    json["revision"] == rev && json.get("journal").is_some()
                }
                Record::Installation => json["deviceSeed"].is_string(),
                Record::ServerIdentity | Record::Membership(_) | Record::MemberSecret
                | Record::MembershipAnchor | Record::MembershipDelivery(_) => false,
            };
        crate::desktop_account_vault::erase(&mut json);
        if !valid {
            return Err(ERROR.into());
        }
        let sealed = key.seal(kind, &plain).map_err(|_| ERROR)?;
        write(&path, &sealed, true)?;
        if key
            .open(kind, &read(&path, limit + OVERHEAD)?)
            .map_err(|_| ERROR)?
            != plain
        {
            return Err(ERROR.into());
        }
    }
    crate::desktop_account_vault::commit_file(&pending, &marker)?;
    sync_dir(root)?;
    Ok(key)
}

pub(crate) fn journal(root: &Path, revision: u64) -> Record {
    if root.ends_with("library-links") {
        Record::Libraries(revision)
    } else {
        Record::Account(revision)
    }
}
