//! Local cartridge journal. This file is never included in library discovery or device invitations.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: usize = 8 * 1024 * 1024;
fn file() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base =
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"));
    // tvOS only permits disk storage in the app's purgeable caches directory.
    #[cfg(target_os = "tvos")]
    let base = std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Caches"));
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "tvos")))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")));
    base.filter(|p| p.is_absolute())
        .map(|p| p.join("Bluefin/cartridges-v1.json"))
}
fn read(p: &Path) -> io::Result<Option<String>> {
    match fs::symlink_metadata(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.len() <= LIMIT as u64 => (),
        _ => return Err(io::ErrorKind::InvalidData.into()),
    }
    let mut s = String::new();
    File::open(p)?
        .take((LIMIT + 1) as u64)
        .read_to_string(&mut s)?;
    if s.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(s))
}
fn commit(p: &Path, expected: Option<&str>, value: &str) -> io::Result<()> {
    if value.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let dir = p.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(p.with_extension("lock"))?;
    lock.try_lock().map_err(|_| io::ErrorKind::WouldBlock)?;
    if read(p)?.as_deref() != expected {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let tmp = dir.join(format!(".battery-{}.tmp", uuid::Uuid::new_v4()));
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    let result = (|| {
        f.write_all(value.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, p)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    #[cfg(unix)]
    if result.is_ok() {
        let _ = File::open(dir).and_then(|d| d.sync_all());
    }
    result
}
pub(crate) fn game_battery_read(_key: &str) -> Option<String> {
    read(&file()?).ok().flatten()
}
pub(crate) fn game_battery_write(_key: &str, expected: Option<&str>, value: &str) -> bool {
    file().is_some_and(|p| commit(&p, expected, value).is_ok())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atomic_commit_rejects_stale_or_oversized_writers() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let path = dir.join("journal");
        commit(&path, None, "original").unwrap();
        assert!(commit(&path, None, "late").is_err());
        let lock = File::open(path.with_extension("lock")).unwrap();
        lock.lock().unwrap();
        assert!(commit(&path, Some("original"), "stale").is_err());
        drop(lock);
        commit(&path, Some("original"), "next").unwrap();
        assert!(commit(&path, Some("original"), "older").is_err());
        assert!(commit(&path, Some("next"), &"a".repeat(LIMIT + 1)).is_err());
        assert_eq!(read(&path).unwrap().as_deref(), Some("next"));
        fs::remove_dir_all(dir).unwrap();
    }
}
