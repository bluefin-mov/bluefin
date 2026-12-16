//! Persistent state is per OS user. No fallback to production Ferrofin's
//! directories, configuration environment, or a shared temporary directory.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, ensure};
use ferrofin_server::config::{Cli, Config};
use ferrofin_server::local::LocalHost;
use uuid::Uuid;

const KEY: &str = "local-owner.key";
const STAGING: &str = ".local-owner-stage-";

fn no_follow() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options
            .mode(0o600)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options
}

fn direct(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if metadata.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return false;
        }
    }
    !metadata.is_symlink()
}

fn regular(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if metadata.uid() != rustix::process::geteuid().as_raw() || metadata.nlink() != 1 {
            return false;
        }
    }
    direct(metadata) && metadata.is_file()
}

#[cfg(windows)]
fn protect(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, SetFileSecurityW,
        },
    };
    // Disable inherited grants before writing a byte. Only the owner and SYSTEM
    // receive access, even if LocalAppData has unusually permissive ACLs.
    let acl = windows_sys::core::w!("D:P(A;;FA;;;OW)(A;;FA;;;SY)");
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut descriptor = std::ptr::null_mut();
    // SAFETY: both UTF-16 strings are terminated and live through the calls.
    // The descriptor is allocated by Windows and released exactly once.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl,
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let ok = SetFileSecurityW(
            path.as_ptr(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            descriptor,
        );
        let error = (ok == 0).then(std::io::Error::last_os_error);
        LocalFree(descriptor);
        if let Some(error) = error {
            return Err(error.into());
        }
    }
    Ok(())
}

/// Before Ferrofin opens or adopts a database, reserve a unique first-user name
/// and two independent random UUIDs for its password. No password is given to
/// server bootstrap, so the user can still choose the legacy wizard.
fn local_owner(data: &Path) -> Result<Option<String>> {
    let key = data.join(KEY);
    match key.symlink_metadata() {
        Ok(meta) => ensure!(regular(&meta), "invalid Bluefin owner file"),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            // Fail closed for any existing state, including adopted databases,
            // a configured administrator, or a profile whose key was lost.
            for entry in fs::read_dir(data)? {
                let name = entry?.file_name();
                if name != "runtime.lock" && !name.to_string_lossy().starts_with(STAGING) {
                    return Ok(None);
                }
            }
            let mut staged = tempfile::Builder::new().prefix(STAGING).tempfile_in(data)?;
            #[cfg(windows)]
            protect(staged.path())?;
            for _ in 0..3 {
                write!(staged, "{}", Uuid::new_v4().simple())?;
            }
            staged.as_file().sync_all()?;
            staged.persist_noclobber(&key)?;
            #[cfg(unix)]
            File::open(data)?.sync_all()?;
        }
        Err(e) => return Err(e.into()),
    }
    let mut file = no_follow().read(true).open(key)?;
    let metadata = file.metadata()?;
    ensure!(
        regular(&metadata) && metadata.len() == 96,
        "invalid Bluefin owner file"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        ensure!(
            metadata.mode() & 0o077 == 0,
            "Bluefin requires a private owner file"
        );
    }
    // The launcher only needs the public ID. The GUI reads the secret for login.
    let mut id = [0; 32];
    file.read_exact(&mut id)?;
    let id = Uuid::try_parse_ascii(&id).context("invalid Bluefin owner ID")?;
    ensure!(id.get_version_num() == 4, "invalid Bluefin owner ID");
    Ok(Some(format!("Bluefin-{}", id.simple())))
}

pub fn data_dir() -> Result<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = env::home_dir().map(|p| p.join("Library/Application Support"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|p| p.join(".local/share")));
    let base = base
        .filter(|p| p.is_absolute())
        .context("no user data directory")?;
    Ok(base.join("Bluefin").join("Ferrofin"))
}

pub struct Profile {
    data: PathBuf,
    _lock: File,
    owner: Option<String>,
}

impl Profile {
    pub fn open(data: PathBuf) -> Result<Self> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        let parent = data.parent().context("missing profile parent")?;
        builder.recursive(true).create(parent)?;
        let parent = parent.symlink_metadata()?;
        ensure!(
            direct(&parent) && parent.is_dir(),
            "invalid Bluefin directory"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            ensure!(
                parent.uid() == rustix::process::geteuid().as_raw() && parent.mode() & 0o022 == 0,
                "Bluefin requires a user-owned directory that other users cannot modify"
            );
        }
        builder.create(&data)?;
        let metadata = data.symlink_metadata()?;
        ensure!(
            direct(&metadata) && metadata.is_dir(),
            "expected a private Bluefin data directory"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            ensure!(
                metadata.uid() == rustix::process::geteuid().as_raw()
                    && metadata.mode() & 0o077 == 0,
                "Bluefin requires a user-owned, mode 0700 directory at {}",
                data.display()
            );
        }
        let lock_path = data.join("runtime.lock");
        if let Ok(metadata) = lock_path.symlink_metadata() {
            ensure!(regular(&metadata), "invalid Bluefin lock file");
        }
        let lock = no_follow()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)?;
        ensure!(regular(&lock.metadata()?), "invalid Bluefin lock file");
        lock.try_lock()
            .context("Bluefin's local data is already in use or cannot be locked")?;
        let owner = local_owner(&data)?;
        Ok(Self {
            data,
            _lock: lock,
            owner,
        })
    }

    pub fn owner_directory(&self) -> Option<&Path> {
        self.owner.as_ref().map(|_| self.data.as_path())
    }

    /// Bind the locked profile to this process's reserved port. A stale or
    /// substituted loopback URL must never receive the local password.
    pub fn owner_lease(&self, host: &LocalHost) -> Result<Option<tempfile::NamedTempFile>> {
        let Some(dir) = self.owner_directory() else {
            return Ok(None);
        };
        let lease = tempfile::Builder::new()
            .prefix(&format!(".local-ui-{}-", host.address().port()))
            .tempfile_in(dir)?;
        lease.as_file().try_lock()?;
        Ok(Some(lease))
    }

    pub fn config(&self, host: &Arc<LocalHost>) -> Result<Config> {
        let address = host.address();
        let cli = Cli {
            data_dir: Some(self.data.clone()),
            bind_addr: Some(address.ip().to_string()),
            port: Some(address.port()),
            published_url: Some(format!("http://{address}")),
            ..Cli::default()
        };
        let mut config =
            Config::load_with_vars(cli, &|name| (name == "FERROFIN_BASE_URL").then(String::new))?;
        config.config_dir = self.data.join("config");
        config.cache_dir = self.data.join("cache");
        config.web_dir = self.data.join("web");
        config.discovery_bind_addr = None;
        config.local_host = Some(host.clone());
        if let Some(name) = &self.owner {
            config.admin_user.clone_from(name);
        }

        // Prefer packaged tools when available. Otherwise retain Ferrofin's
        // regular encoder settings and PATH discovery.
        let ffmpeg = super::sibling("ffmpeg")?;
        if config.ffmpeg_path.is_none() && ffmpeg.is_file() {
            config.ffmpeg_path = Some(ffmpeg);
        }

        Ok(config)
    }
}
