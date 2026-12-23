//! Worker-thread adapter for the same private store used by Apple and Android.
//! Local exports are explicit files. Never write a bearer or locator into them.
use super::{Result, Session, admitted, lookup, media_proxy};
use crate::{desktop_account_vault, desktop_library_links, protocol};
use mesh_connect::account::downloads::{self, Receipt};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use uuid::Uuid;

#[derive(Copy, Clone, Eq, PartialEq)]
pub enum Choice {
    Auto,
    Local,
    Remove,
}
pub enum Saved {
    Linked,
    Local(String),
    Removed,
}

#[cfg(unix)]
fn space(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut data = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // The path is NUL terminated and statvfs initializes the struct on success.
    if unsafe { libc::statvfs(path.as_ptr(), data.as_mut_ptr()) } != 0 {
        return None;
    }
    let data = unsafe { data.assume_init() };
    Some((data.f_bavail as u64).saturating_mul(data.f_frsize as u64))
}
#[cfg(windows)]
fn space(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0;
    // A terminated path and a live output pointer. Other counters are optional.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}
#[cfg(not(any(unix, windows)))]
fn space(_: &Path) -> Option<u64> {
    None
}

fn exports() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    let folder = PathBuf::from(home).join("Downloads/Bluefin");
    if !folder.is_absolute() {
        return None;
    }
    fs::create_dir_all(&folder).ok()?;
    fs::symlink_metadata(&folder)
        .ok()?
        .is_dir()
        .then_some(folder)
}

const LOCAL: &str = "Could not save to Downloads/Bluefin. Check free space and folder access.";
const FAILED: &str = "The download was interrupted. Try again.";
const DENIED: &str = "This library did not allow the download.";

fn private_file(path: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|_| LOCAL.into())
}

fn export(
    folder: &Path,
    title: &str,
    mime: &str,
    write: impl FnOnce(&mut fs::File) -> Result<()>,
) -> Result<Saved> {
    let label: String = title
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .take(70)
        .collect();
    let label = if label.trim().is_empty() {
        "Media"
    } else {
        label.trim()
    };
    let suffix = match mime {
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/flac" => "flac",
        "audio/ogg" => "ogg",
        "audio/wav" => "wav",
        "video/mp4" => "mp4",
        "video/x-matroska" => "mkv",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "text/plain" => "txt",
        "application/pdf" => "pdf",
        "application/epub+zip" => "epub",
        _ => "media",
    };
    let rand = Uuid::new_v4().simple().to_string();
    let name = format!("{label} - {}.{suffix}", &rand[..8]);
    let temp = folder.join(format!(".{rand}.part"));
    let mut file = private_file(&temp)?;
    let result = write(&mut file).and_then(|_| file.sync_all().map_err(|_| LOCAL.to_owned()));
    drop(file);
    let result =
        result.and_then(|_| fs::hard_link(&temp, folder.join(&name)).map_err(|_| LOCAL.to_owned()));
    let _ = fs::remove_file(temp);
    result.map(|_| Saved::Local(name))
}

fn persist(path: &Path, receipt: &Receipt, mime: &str) -> Result<()> {
    let data = serde_json::to_vec(&(receipt, mime)).map_err(|_| FAILED)?;
    let mut file = private_file(path)?;
    if file.write_all(&data).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(LOCAL.into());
    }
    Ok(())
}

/// Invoked only for library items the current projection marks downloadable.
/// The media endpoint independently verifies the authenticated download grant.
pub fn save(
    session: Session,
    id: Uuid,
    title: String,
    choice: Choice,
    cancel: &AtomicBool,
) -> Result<Saved> {
    save_to(session, id, title, choice, cancel, exports)
}

fn save_to(
    session: Session,
    id: Uuid,
    title: String,
    choice: Choice,
    cancel: &AtomicBool,
    exports: impl Fn() -> Option<PathBuf>,
) -> Result<Saved> {
    let owner = super::is_mesh(&session.token)
        .then(|| lookup(&session.token))
        .transpose()?;
    let check = || {
        if cancel.load(Ordering::Acquire)
            || owner.as_ref().is_some_and(|o| {
                !admitted(o) || o.session.user != session.user || o.session.base != session.base
            })
        {
            Err("Download cancelled.".to_owned())
        } else {
            Ok(())
        }
    };
    check()?;
    let mut hosts = Vec::new();
    let mut receipt = None;
    let mut scope = String::new();
    if let Some(owner) = &owner {
        scope = format!("{}/{}/{id}", owner.wire.download_scope(), session.user);
        let path = desktop_account_vault::download_receipts()?.join(format!(
            "{}.json",
            mesh_connect::account::compat::hex(&Sha256::digest(scope.as_bytes()))
        ));
        if choice != Choice::Local || path.try_exists().map_err(|_| LOCAL)? {
            hosts.push(owner.wire.clone());
            for candidate in desktop_library_links::storage_hosts() {
                if !hosts
                    .iter()
                    .any(|h| h.download_scope() == candidate.download_scope())
                {
                    hosts.push(candidate);
                }
            }
            check()?;
        }
        if path.try_exists().map_err(|_| LOCAL)? {
            let data = fs::read(&path).map_err(|_| FAILED)?;
            let (linked, mime): (Receipt, String) =
                serde_json::from_slice(&data).map_err(|_| FAILED)?;
            return match choice {
                Choice::Auto => {
                    linked.verify(&hosts, &scope)?;
                    Ok(Saved::Linked)
                }
                Choice::Local => export(&exports().ok_or(LOCAL)?, &title, &mime, |file| {
                    linked.restore(&hosts, &scope, |bytes| {
                        check()?;
                        file.write_all(bytes).map_err(|_| LOCAL.to_owned())
                    })
                }),
                Choice::Remove => {
                    linked.remove(&hosts, &scope)?;
                    fs::remove_file(path).map_err(|_| LOCAL)?;
                    Ok(Saved::Removed)
                }
            };
        }
        receipt = Some(path);
    }
    if choice == Choice::Remove {
        return Err("No linked copy for this account.".into());
    }
    let folder = exports();
    let url = protocol::api_url(&session.base, &format!("Items/{id}/Download"), &[])?;
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(3600))
        .build()
        .map_err(|_| FAILED)?;
    let _proxy;
    let request = if owner.is_some() {
        let (proxy, url) = media_proxy(&session, &url)?;
        _proxy = proxy;
        client.get(url)
    } else {
        client
            .get(url)
            .header("Authorization", protocol::authorization(&session.token)?)
    };
    let mut response = request.send().map_err(|_| FAILED)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(DENIED.into());
    }
    let size = response
        .content_length()
        .filter(|n| *n > 0)
        .ok_or("The library did not provide a valid file size.")?;
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if mime.contains("mpegurl") || mime == "text/html" || mime == "application/json" {
        return Err(DENIED.into());
    }
    check()?;
    let mut copy = |writer: &mut dyn Write| {
        let mut remaining = size;
        let mut buffer = vec![0; 64 * 1024];
        while remaining != 0 {
            check()?;
            let n = response.read(&mut buffer).map_err(|_| FAILED)?;
            if n == 0 || n as u64 > remaining {
                return Err(FAILED.to_owned());
            }
            writer.write_all(&buffer[..n]).map_err(|_| FAILED)?;
            remaining -= n as u64;
        }
        check()
    };
    if choice == Choice::Auto
        && let Some(path) = receipt
        && let Some(mut remote) =
            downloads::automatic(&hosts, &scope, folder.as_deref().and_then(space), size)
    {
        copy(&mut remote)?;
        remote.finish(|r| {
            check()?;
            persist(&path, r, &mime)
        })?;
        Ok(Saved::Linked)
    } else {
        export(&folder.ok_or(LOCAL)?, &title, &mime, |file| copy(file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn desktop_download_uses_authenticated_source_and_never_commits_a_partial_file() {
        let folder = std::env::temp_dir().join(format!("bluefin-test-{}", Uuid::new_v4()));
        fs::create_dir(&folder).unwrap();
        let id = Uuid::new_v4();
        for complete in [false, true] {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let session = Session {
                base: format!("http://{}/", server.local_addr().unwrap())
                    .parse()
                    .unwrap(),
                token: "test-only".into(),
                user: Uuid::new_v4(),
            };
            let source = std::thread::spawn(move || {
                let (mut client, _) = server.accept().unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") && request.len() < 8192 {
                    let mut b = [0];
                    client.read_exact(&mut b).unwrap();
                    request.push(b[0]);
                }
                let request = String::from_utf8(request).unwrap();
                assert!(request.starts_with(&format!("GET /Items/{id}/Download HTTP/1.1")));
                assert!(
                    request
                        .lines()
                        .skip(1)
                        .any(|s| s.to_lowercase().starts_with("authorization:")
                            && s.contains("test-only"))
                );
                client.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nContent-Type: audio/flac\r\nConnection: close\r\n\r\nfLaC").unwrap();
                if complete {
                    client.write_all(b"test").unwrap();
                }
            });
            let result = save_to(
                session,
                id,
                "../demo".into(),
                Choice::Auto,
                &AtomicBool::new(false),
                || Some(folder.clone()),
            );
            source.join().unwrap();
            if complete {
                let Saved::Local(name) = result.unwrap() else {
                    panic!()
                };
                assert!(name.starts_with("demo - ") && name.ends_with(".flac"));
                assert_eq!(fs::read(folder.join(name)).unwrap(), b"fLaCtest");
            } else {
                assert!(result.is_err());
                assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
            }
        }
        fs::remove_dir_all(&folder).unwrap();
    }
}
