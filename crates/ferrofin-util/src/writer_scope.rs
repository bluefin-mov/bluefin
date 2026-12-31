//! Hosted service writer. The supervisor owns the authenticated publication,
//! current grant, exclusive lock, mounts, inherited descriptors and teardown.
//! Environment fields describe its selection and cannot authenticate it.

use std::env;
use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use uuid::Uuid;

#[cfg(target_os = "linux")]
mod linux;

#[derive(PartialEq, Eq)]
struct Selection {
    root: PathBuf,
    epoch: u64,
    dataset: Uuid,
}

struct Installed {
    selection: Selection,
    directory: File,
}

static INSTALLED: OnceLock<Installed> = OnceLock::new();

fn invalid() -> io::Error {
    io::Error::other("invalid or changed service writer")
}

impl Selection {
    fn read() -> io::Result<Self> {
        let get = |key| env::var(key).map_err(|_| invalid());
        Self::parse(
            &get("OMNIDIA_WRITER_ROOT")?,
            &get("OMNIDIA_WRITER_EPOCH")?,
            &get("OMNIDIA_WRITER_DATASET")?,
        )
    }

    fn parse(path: &str, generation: &str, id: &str) -> io::Result<Self> {
        let epoch = generation.parse::<u64>().map_err(|_| invalid())?;
        let dataset = Uuid::parse_str(id).map_err(|_| invalid())?;
        let root = PathBuf::from(path);
        // Config::database_url interpolates this path into a SQLx URL.
        // Reject spellings that can change meaning during URL parsing.
        if epoch == 0
            || generation != epoch.to_string()
            || dataset.is_nil()
            || !root.is_absolute()
            || root.parent().is_none()
            || path.contains(['%', '?', '#', '\0'])
            || root.components().any(|c| c == Component::ParentDir)
        {
            return Err(invalid());
        }
        Ok(Self {
            root,
            epoch,
            dataset,
        })
    }
}

/// Whether a launcher supplied any part of a hosted writer selection.
/// Incomplete selections must still reach `install` and fail closed.
#[must_use]
pub fn requested() -> bool {
    [
        "OMNIDIA_WRITER_ROOT",
        "OMNIDIA_WRITER_EPOCH",
        "OMNIDIA_WRITER_DATASET",
    ]
    .iter()
    .any(|key| env::var_os(key).is_some())
}

/// Install the supervisor's write boundary before creating server threads.
/// On Linux this can first re-exec the same image to root inherited scratch
/// variables without mutating a possibly multithreaded process environment.
///
/// # Errors
/// Refuses incomplete selections, unavailable confinement and unsafe trees.
/// After an error the process must exit, even if restriction partially succeeded.
pub fn install() -> io::Result<()> {
    let selection = Selection::read()?;
    let directory = confine(&selection.root)?;
    INSTALLED
        .set(Installed {
            selection,
            directory,
        })
        .map_err(|_| invalid())?;
    verify()
}

#[cfg(target_os = "linux")]
use linux::confine;

#[cfg(not(target_os = "linux"))]
fn confine(_: &Path) -> io::Result<File> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "no service writer confinement on this target",
    ))
}

/// The process profile, absent in standalone library consumers. The server
/// binary installs requested hosted selections before resolving bootstrap paths.
#[must_use]
pub fn root() -> Option<&'static Path> {
    INSTALLED.get().map(|s| s.selection.root.as_path())
}

/// Check continuity on each lifetime. Only the launcher can check liveness
/// and current authority, including revocation while the service is running.
///
/// # Errors
/// Returns an error if the original directory or launch identity changed.
pub fn verify() -> io::Result<()> {
    if let Some(scope) = INSTALLED.get() {
        let current = Selection::read()?;
        if current != scope.selection
            || current.root.as_os_str() != scope.selection.root.as_os_str()
            || current.root.canonicalize()?.as_os_str() != current.root.as_os_str()
        {
            return Err(invalid());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            let held = scope.directory.metadata()?;
            let named = current.root.symlink_metadata()?;
            if (held.dev(), held.ino()) != (named.dev(), named.ino()) {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

/// Reject non-descendant output overrides before persisting or using them.
/// The kernel separately checks actual write targets, including later opens.
///
/// # Errors
/// Returns an error on relative or traversing paths in the service.
pub fn check_output(path: &Path) -> io::Result<()> {
    if let Some(base) = root() {
        check_beneath(base, path)?;
    }
    Ok(())
}

/// An external web bundle is an input selected by the service launcher.
/// A setting in mutable TOML alone cannot publish another directory.
///
/// # Errors
/// Reject external paths without the exact launch setting or a read-only tree.
pub fn check_web_assets(path: &Path) -> io::Result<()> {
    let Some(base) = root() else {
        return Ok(());
    };
    if path.starts_with(base) {
        return check_beneath(base, path);
    }
    if env::var_os("FERROFIN_WEB_DIR").as_deref() != Some(path.as_os_str()) {
        return Err(invalid());
    }
    #[cfg(target_os = "linux")]
    return linux::verify_web_assets(path);
    #[cfg(not(target_os = "linux"))]
    Err(invalid())
}

fn check_beneath(base: &Path, path: &Path) -> io::Result<()> {
    let rest = path.strip_prefix(base).map_err(|_| invalid())?;
    if rest.as_os_str().is_empty()
        || !rest.components().all(|c| matches!(c, Component::Normal(_)))
        || path.as_os_str().as_encoded_bytes().contains(&0)
    {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn rejects_ambiguous_or_incomplete_selections() {
        const ID: &str = "12345678-0000-4000-8000-000000000001";
        for path in ["", "/", "app", "/app/../b", "/a%2fb", "/a?mode=ro", "/a#b"] {
            assert!(Selection::parse(path, "1", ID).is_err());
        }
        for epoch in ["", "0", "01", "-1", "+1", "2 ", "18446744073709551616"] {
            assert!(Selection::parse("/app", epoch, ID).is_err());
        }
        for id in ["", "bad", "00000000-0000-0000-0000-000000000000"] {
            assert!(Selection::parse("/app", "1", id).is_err());
        }
        assert!(Selection::parse("/app", "18446744073709551615", ID).is_ok());
        let base = Path::new("/app");
        for path in ["/app", "log", "/other", "/app2", "/app/dir/../../b"] {
            assert!(check_beneath(base, Path::new(path)).is_err());
        }
        assert!(check_beneath(base, Path::new("/app/cache/temp")).is_ok());
    }
}
