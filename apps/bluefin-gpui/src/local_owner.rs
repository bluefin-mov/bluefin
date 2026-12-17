//! Desktop-only entry point for the private profile held by the launcher.
use super::{
    instance,
    settings::{Change, probe, sign_in},
};
use bluefin_universal::protocol::{self, Session};
use std::{
    env,
    fs::{File, TryLockError},
    io::Read as _,
    path::{Path, PathBuf},
};
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

const UNAVAILABLE: &str =
    "This device’s local profile is unavailable. Use bluefin Connect or sign in manually.";

fn profile() -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os("BLUEFIN_LOCAL_PROFILE")?);
    (path.is_absolute() && path.ends_with("Bluefin/Ferrofin")).then_some(path)
}

fn held(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
        && File::options()
            .read(true)
            .write(true)
            .open(path)
            .is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
}

fn owner_file(path: &Path, port: u16) -> Option<File> {
    let directory = path.symlink_metadata().ok()?;
    let parent = path.parent()?.symlink_metadata().ok()?;
    if !directory.is_dir() || !parent.is_dir() {
        return None;
    }
    let key = path.join("local-owner.key");
    let metadata = key.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() != 96 {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if directory.mode() & 0o077 != 0
            || parent.mode() & 0o022 != 0
            || parent.uid() != directory.uid()
            || metadata.mode() & 0o077 != 0
            || metadata.uid() != directory.uid()
            || metadata.nlink() != 1
        {
            return None;
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        const REPARSE_POINT: u32 = 0x400;
        if (parent.file_attributes() | directory.file_attributes() | metadata.file_attributes())
            & REPARSE_POINT
            != 0
        {
            return None;
        }
    }
    // Check both the process lock and the current origin. Even a stale file
    // from a killed launcher cannot satisfy the second lock check.
    let prefix = format!(".local-ui-{port}-");
    if !held(&path.join("runtime.lock"))
        || !path.read_dir().ok()?.flatten().any(|entry| {
            entry.file_name().to_string_lossy().starts_with(&prefix) && held(&entry.path())
        })
    {
        return None;
    }
    let file = File::open(key).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let opened = file.metadata().ok()?;
        if (opened.dev(), opened.ino()) != (metadata.dev(), metadata.ino()) {
            return None;
        }
    }
    Some(file)
}

pub(super) fn available() -> bool {
    profile()
        .and_then(|path| owner_file(&path, instance::origin()?.port()?))
        .is_some()
}

fn credentials(file: File) -> Result<(String, Zeroizing<String>), String> {
    // Exactly three independent v4 UUIDs, in simple hex. Only the first is public.
    let mut data = Zeroizing::new(String::with_capacity(97));
    file.take(97)
        .read_to_string(&mut data)
        .map_err(|_| UNAVAILABLE)?;
    if data.len() != 96
        || !data
            .as_bytes()
            .chunks_exact(32)
            .all(|part| Uuid::try_parse_ascii(part).is_ok_and(|id| id.get_version_num() == 4))
    {
        return Err(UNAVAILABLE.into());
    }
    let name = format!("Bluefin-{}", &data[..32]);
    Ok((name, Zeroizing::new(data[32..].to_owned())))
}

pub(super) async fn open(base: Url) -> Result<(Session, String, bool), String> {
    if instance::origin().as_ref() != Some(&base) {
        return Err(UNAVAILABLE.into());
    }
    let file = profile()
        .and_then(|path| owner_file(&path, base.port()?))
        .ok_or(UNAVAILABLE)?;
    let (name, password) = credentials(file)?;
    let Change::Probe(_, setup) = probe(&base).await? else {
        return Err(UNAVAILABLE.into());
    };
    if setup {
        // The wizard flag alone does not establish ownership. Even an unfinished
        // legacy wizard can already have a first user of its own.
        let first = protocol::request(&base, "", "GET", "Startup/User", &[], None).await?;
        if first["Name"].as_str() != Some(&name) {
            return Err(UNAVAILABLE.into());
        }
    }
    let result = if setup {
        // The server refuses to overwrite a password. A cancelled first attempt
        // may already have saved it, in which case only ordinary login remains.
        match sign_in(base.clone(), name.clone(), password.clone(), true).await {
            Ok(change) => change,
            Err(_) => sign_in(base, name, password, false).await?,
        }
    } else {
        sign_in(base, name, password, false).await?
    };
    match result {
        Change::SignedIn(session, _, admin) => Ok((session, "bluefin".into(), admin)),
        _ => Err(UNAVAILABLE.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn an_unlocked_or_unrelated_port_cannot_open_the_key() {
        use std::fs;
        use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, symlink};
        let root = env::temp_dir().join(Uuid::new_v4().to_string());
        let dir = root.join("Ferrofin");
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let lock = File::create_new(dir.join("runtime.lock")).unwrap();
        let lease = File::create_new(dir.join(".local-ui-1234-test")).unwrap();
        let key = dir.join("local-owner.key");
        File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&key)
            .unwrap()
            .set_len(96)
            .unwrap();
        lock.try_lock().unwrap();
        assert!(owner_file(&dir, 1234).is_none());
        lease.try_lock().unwrap();
        assert!(owner_file(&dir, 1235).is_none());
        assert!(credentials(owner_file(&dir, 1234).unwrap()).is_err());
        fs::rename(&key, dir.join("other")).unwrap();
        symlink(dir.join("other"), &key).unwrap();
        assert!(owner_file(&dir, 1234).is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "launched by bluefin-runtime/smoke.py in a disposable home"]
    fn launcher_owner() {
        let stage = env::var("QA_OWNER_STAGE").unwrap();
        assert!(available());
        super::super::announce_device();
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let base = instance::origin().unwrap();
            assert!(
                open(Url::parse("http://127.0.0.1:1").unwrap())
                    .await
                    .is_err()
            );
            // The test process forwards the device announcement through a relay.
            for _ in 0..40 {
                if probe(&base).await.is_ok() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            let state = probe(&base).await.unwrap();
            assert!(matches!(state, Change::Probe(_, setup) if setup == (stage != "reopen")));
            if stage == "interrupt" {
                let file = owner_file(&profile().unwrap(), base.port().unwrap()).unwrap();
                let (name, secret) = credentials(file).unwrap();
                let user = protocol::request(&base, "", "GET", "Startup/User", &[], None)
                    .await
                    .unwrap();
                assert!(user["Name"].as_str() == Some(&name));
                let body = serde_json::json!({"Name": name, "Password": secret.as_str()});
                protocol::request(&base, "", "POST", "Startup/User", &[], Some(body))
                    .await
                    .unwrap();
                // Simulate exiting between storing the password and completing setup.
                return;
            }
            let (session, _, admin) = open(base.clone()).await.unwrap();
            assert!(admin);
            assert!(matches!(
                probe(&base).await.unwrap(),
                Change::Probe(_, false)
            ));
            let users = protocol::request(&base, &session.token, "GET", "Users", &[], None)
                .await
                .unwrap();
            assert_eq!(users.as_array().unwrap().len(), 1);
            let id = env::home_dir().unwrap().join("owner-id");
            if id.exists() {
                assert_eq!(
                    std::fs::read_to_string(id).unwrap(),
                    session.user.to_string()
                );
            } else {
                std::fs::write(id, session.user.to_string()).unwrap();
            }
            protocol::request(&base, &session.token, "POST", "Sessions/Logout", &[], None)
                .await
                .unwrap();
        });
    }
}
