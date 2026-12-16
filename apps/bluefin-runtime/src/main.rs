//! Bluefin desktop entry point. The server lives *in* this process. Only
//! the packaged GPUI executable is a child. Credentials stay off the command
//! line, environment and device handshake.

mod profile;

use std::env;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use ferrofin_server::local::LocalHost;
use tokio::io::{self, AsyncBufReadExt as _, AsyncReadExt as _, BufReader};
use tokio::process::{Child, Command};

#[cfg(not(target_env = "msvc"))]
#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[cfg(not(windows))]
fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

#[cfg(windows)]
fn bind(port: u16) -> std::io::Result<TcpListener> {
    use socket2::{Domain, Socket, Type};
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        SO_EXCLUSIVEADDRUSE, SOL_SOCKET, WSAGetLastError, setsockopt,
    };

    // On Windows an SO_REUSEADDR socket could otherwise steal this port.
    let socket = Socket::new(Domain::IPV4, Type::STREAM, None)?;
    let enabled = 1_i32;
    // SAFETY: socket and the four-byte flag both live across the call.
    unsafe {
        if setsockopt(
            socket.as_raw_socket() as _,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            (&raw const enabled).cast(),
            4,
        ) != 0
        {
            return Err(std::io::Error::from_raw_os_error(WSAGetLastError()));
        }
    }
    socket.bind(&std::net::SocketAddrV4::new(Ipv4Addr::LOCALHOST, port).into())?;
    socket.listen(1024)?;
    Ok(socket.into())
}

fn sibling(name: &str) -> Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name(format!("{name}{}", env::consts::EXE_SUFFIX)))
}

fn ui_command(path: &Path, host: &LocalHost, profile: &profile::Profile) -> Command {
    let mut command = Command::new(path);
    // Don't leak server bootstrap credentials or remote transport config to
    // the UI. Keep the user's desktop, display and media environment intact.
    for (name, _) in env::vars_os() {
        let key = name.to_string_lossy().to_ascii_uppercase();
        if key.starts_with("FERROFIN_")
            || (key.starts_with("BLUEFIN_") && key != "BLUEFIN_MPV_LIBRARY")
        {
            command.env_remove(name);
        }
    }
    if let Some(directory) = profile.owner_directory() {
        command.env("BLUEFIN_LOCAL_PROFILE", directory);
    }
    command
        .args(env::args_os().skip(1))
        .env("BLUEFIN_LOCAL_URL", format!("http://{}", host.address()))
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    command
}

async fn wait_for_ui(child: &mut Child, host: &LocalHost) -> Result<ExitStatus> {
    // The child's first stdout line travels over an anonymous pipe. Never
    // log the line, including when the handoff is malformed.
    let mut stdout = BufReader::new(child.stdout.take().context("missing UI pipe")?);
    let mut line = String::new();
    tokio::time::timeout(
        Duration::from_secs(20),
        (&mut stdout).take(64).read_line(&mut line),
    )
    .await
    .context("timed out waiting for Bluefin GPUI")??;
    let device = line
        .strip_suffix('\n')
        .and_then(|s| s.trim_end_matches('\r').strip_prefix("BLUEFIN-DEVICE "))
        .and_then(|s| uuid::Uuid::try_parse(s).ok())
        .context("incompatible Bluefin GPUI handshake")?;
    host.admit_ui(device)?;
    let drain = tokio::spawn(async move {
        let _ = io::copy(&mut stdout, &mut io::sink()).await;
    });
    let status = child.wait().await;
    drain.abort();
    status.context("could not wait for Bluefin GPUI")
}

#[tokio::main]
async fn main() -> Result<()> {
    let ui = sibling("bluefin-gpui")?;
    ensure!(ui.is_file(), "missing packaged UI at {}", ui.display());
    let profile = profile::Profile::open(profile::data_dir()?)?;
    let host = Arc::new(LocalHost::new(
        bind(0).context("cannot reserve Bluefin's loopback port")?,
    )?);
    let _owner_lease = profile.owner_lease(&host)?;
    let load = || profile.config(&host);
    let mut server = Box::pin(ferrofin_server::run_reloading(load()?, load));
    tokio::select! {
        biased;
        result = &mut server => return result,
        () = host.ready() => {}
    }

    let exit = match ui_command(&ui, &host, &profile).spawn() {
        Ok(mut child) => tokio::select! {
            biased;
            result = &mut server => {
                // Includes API shutdown and OS termination signals. Keep the
                // port reserved until the UI can no longer use this origin.
                child.kill().await.context("could not stop Bluefin GPUI")?;
                return result;
            }
            status = wait_for_ui(&mut child, &host) => {
                if status.is_err() {
                    let _ = child.kill().await;
                }
                status
            },
        },
        Err(error) => Err(error).context("could not start Bluefin GPUI"),
    };
    host.shutdown();
    server.await?;
    let status = exit?;
    ensure!(status.success(), "Bluefin GPUI exited with {status}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collision_fails_instead_of_attaching_to_a_server() {
        let held = bind(0).unwrap();
        let port = held.local_addr().unwrap().port();
        assert!(bind(port).is_err());
    }

    #[test]
    fn one_device_per_process_and_no_identifier_in_diagnostics() {
        let host = LocalHost::new(bind(0).unwrap()).unwrap();
        let device = uuid::Uuid::new_v4();
        assert!(host.admit_ui(uuid::Uuid::nil()).is_err());
        host.admit_ui(device).unwrap();
        assert!(!format!("{host:?}").contains(&device.to_string()));
        assert!(host.admit_ui(uuid::Uuid::new_v4()).is_err());
    }

    #[test]
    fn the_profile_lock_is_released_with_its_owner() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("profile");
        let owner = profile::Profile::open(path.clone()).unwrap();
        assert!(profile::Profile::open(path.clone()).is_err());
        drop(owner);
        profile::Profile::open(path).unwrap();
    }

    #[test]
    fn fresh_profile_keeps_its_identity_even_if_setup_was_interrupted() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Bluefin/Ferrofin");
        let host = Arc::new(LocalHost::new(bind(0).unwrap()).unwrap());
        let owner = profile::Profile::open(path.clone()).unwrap();
        let config = owner.config(&host).unwrap();
        let key = path.join("local-owner.key");
        let original = std::fs::read(&key).unwrap();
        assert_eq!(original.len(), 96);
        assert!(config.admin_user.starts_with("Bluefin-") && config.admin_password.is_empty());
        assert!(config.admin_user.as_bytes()[8..] == original[..32]);
        assert!(original[32..64] != original[64..]);
        assert_eq!(owner.owner_directory(), Some(path.as_path()));
        drop(owner);
        std::fs::write(path.join("ferrofin.db"), []).unwrap();
        let owner = profile::Profile::open(path.clone()).unwrap();
        assert!(std::fs::read(&key).unwrap() == original);
        assert_eq!(config.admin_user, owner.config(&host).unwrap().admin_user);
        drop(owner);
        std::fs::remove_file(&key).unwrap();
        let legacy = profile::Profile::open(path).unwrap();
        assert!(legacy.owner_directory().is_none() && !key.exists());
    }

    #[test]
    fn existing_profiles_never_get_an_owner_key() {
        for state in [
            "config.toml",
            "ferrofin.db",
            "jellyfin.db",
            "data",
            "config",
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let path = tmp.path().join("profile");
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                builder.mode(0o700);
            }
            builder.create(&path).unwrap();
            std::fs::write(path.join(state), []).unwrap();
            let owner = profile::Profile::open(path.clone()).unwrap();
            assert!(owner.owner_directory().is_none());
            assert!(!path.join("local-owner.key").exists());
        }
    }

    #[cfg(unix)]
    #[test]
    fn owner_file_must_be_private_intact_and_unlinked_elsewhere() {
        use std::fs;
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("profile");
        let key = path.join("local-owner.key");
        let original = tmp.path().join("saved");
        drop(profile::Profile::open(path.clone()).unwrap());
        assert_eq!(key.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        fs::hard_link(&key, &original).unwrap();
        assert!(profile::Profile::open(path.clone()).is_err());
        fs::remove_file(&key).unwrap();
        symlink(&original, &key).unwrap();
        assert!(profile::Profile::open(path.clone()).is_err());
        fs::remove_file(&key).unwrap();
        fs::rename(&original, &key).unwrap();
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(profile::Profile::open(path.clone()).is_err());
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&key, b"damaged").unwrap();
        assert!(profile::Profile::open(path.clone()).is_err());
        assert!(fs::read(&key).unwrap() == b"damaged");
        fs::remove_file(&key).unwrap();
        fs::remove_file(path.join("runtime.lock")).unwrap();
        symlink(&original, path.join("runtime.lock")).unwrap();
        assert!(profile::Profile::open(path).is_err() && !original.exists());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_public_or_symlinked_profile() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("profile");
        std::fs::create_dir(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(profile::Profile::open(path.clone()).is_err());
        let link = tmp.path().join("link");
        symlink(path, &link).unwrap();
        assert!(profile::Profile::open(link).is_err());
    }

    #[tokio::test]
    async fn mismatched_configuration_fails_before_serving() {
        let tmp = tempfile::tempdir().unwrap();
        let owner = profile::Profile::open(tmp.path().join("profile")).unwrap();
        let host = Arc::new(LocalHost::new(bind(0).unwrap()).unwrap());
        let mut config = owner.config(&host).unwrap();
        config.port = 0;
        let error = tokio::time::timeout(Duration::from_secs(10), ferrofin_server::run(config))
            .await
            .unwrap()
            .unwrap_err();
        assert!(error.to_string().contains("reserved origin"), "{error}");
    }
}
