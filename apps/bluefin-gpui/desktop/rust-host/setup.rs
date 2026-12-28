//! Explicit per-user registration for the portable Bluefin Remote package.
//! Never launch the helper or the browser. Only the browser starts a session.
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const ID: &str = "jdchbbamjeagdfobblpbcnpfapoicmbg";
const NAME: &str = "mov.bluefin.remote";
const HOST_HASH: Option<&str> = option_env!("BLUEFIN_HOST_SHA256");
const USAGE: &str = "Bluefin Remote setup

  bluefin-remote register chrome
  bluefin-remote status chrome
  bluefin-remote remove chrome

For Chromium, replace chrome with chromium. Registration is for this user only.
Load the extension yourself. No screen or input permission is granted here.";
const CONFLICT: &str = "A different registration exists. Remove it from its original folder first.";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy)]
enum Browser {
    Chrome,
    Chromium,
}

fn directory(name: &str) -> Result<PathBuf> {
    let path = PathBuf::from(env::var_os(name).unwrap_or_default());
    if !path.is_absolute() {
        return Err(format!("Expected an absolute {name} directory.").into());
    }
    Ok(path)
}

impl Browser {
    fn manifest(self) -> Result<PathBuf> {
        #[cfg(target_os = "linux")]
        let parent = {
            let base = match env::var_os("XDG_CONFIG_HOME") {
                Some(value) if !value.is_empty() => directory("XDG_CONFIG_HOME")?,
                _ => directory("HOME")?.join(".config"),
            };
            base.join(match self {
                Self::Chrome => "google-chrome",
                Self::Chromium => "chromium",
            })
        };
        #[cfg(target_os = "macos")]
        let parent = directory("HOME")?
            .join("Library/Application Support")
            .join(match self {
                Self::Chrome => "Google/Chrome",
                Self::Chromium => "Chromium",
            });
        #[cfg(windows)]
        let parent = directory("LOCALAPPDATA")?.join("Bluefin").join(match self {
            Self::Chrome => "chrome",
            Self::Chromium => "chromium",
        });
        Ok(parent
            .join("NativeMessagingHosts")
            .join(format!("{NAME}.json")))
    }

    #[cfg(windows)]
    fn registry(self, path: &Path, action: &str) -> Result<bool> {
        use windows_registry::{CURRENT_USER, Type};
        let product = match self {
            Self::Chrome => r"Google\Chrome",
            Self::Chromium => "Chromium",
        };
        let key = format!(r"Software\{product}\NativeMessagingHosts\{NAME}");
        let value = path
            .to_str()
            .ok_or("Expected a Unicode registration path.")?;
        let mut options = CURRENT_USER.options();
        options.read();
        if action != "status" {
            options.write();
        }
        if action == "register" {
            options.create();
        }
        // ERROR_FILE_NOT_FOUND is the only absence case. Never replace another
        // handler or delete a subtree that may contain unrelated values.
        let missing = |code: i32| code as u32 == 0x80070002;
        let handle = match options.open(key) {
            Ok(handle) => handle,
            Err(e) if missing(e.code().0) && action != "register" => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        match handle.get_type("") {
            Ok(Type::String) if handle.get_string("")? == value => {
                if action == "remove" {
                    handle.remove_value("")?;
                }
            }
            Ok(_) => return Err(CONFLICT.into()),
            Err(e) if missing(e.code().0) => {
                if action != "register" {
                    return Ok(false);
                }
                handle.set_string("", value)?;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(true)
    }
}

fn registration(host: &Path) -> Result<Vec<u8>> {
    let path = host
        .to_str()
        .ok_or("Extract to a directory with a Unicode path.")?;
    Ok(serde_json::to_vec_pretty(&serde_json::json!({
        "name": NAME,
        "description": "Bluefin Remote",
        "path": path,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{ID}/")],
    }))?)
}

fn verify(root: &Path, host: &Path) -> Result<()> {
    let extension = root.join("extension");
    let manifest = extension.join("manifest.json");
    let worker = extension.join("host.js");
    for path in [root, &extension, &manifest, &worker, host] {
        let meta = path.symlink_metadata()?;
        if (path == root || path == extension) && !meta.is_dir()
            || path != root && path != extension && !meta.is_file()
        {
            return Err("Expected regular package files and directories without links.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: getuid takes no arguments and has no preconditions.
            if meta.uid() != unsafe { libc::getuid() } || meta.mode() & 0o022 != 0 {
                return Err("Extract to a private folder owned and writable only by you.".into());
            }
            if path == host && meta.mode() & 0o100 == 0 {
                return Err("The input host needs its executable bit. See README.txt.".into());
            }
        }
    }
    let digest = format!("{:x}", Sha256::digest(fs::read(host)?));
    if Some(digest.as_str()) != HOST_HASH
        || fs::read(manifest)? != include_bytes!("../host/extension/manifest.json")
        || fs::read(worker)? != include_bytes!("../host/extension/host.js")
    {
        return Err("Package mismatch. Extract the complete trusted ZIP again.".into());
    }
    Ok(())
}

fn registered(path: &Path, expected: &[u8]) -> Result<bool> {
    for parent in path.ancestors().skip(1) {
        if parent.is_symlink() {
            return Err("Refusing a linked browser configuration directory.".into());
        }
    }
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
        Ok(meta)
            if meta.is_file()
                && meta.len() == expected.len() as u64
                && fs::read(path)? == expected =>
        {
            Ok(true)
        }
        Ok(_) => Err(CONFLICT.into()),
    }
}

fn create(path: &Path, data: &[u8]) -> Result<()> {
    let mut dirs = fs::DirBuilder::new();
    let mut file = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        dirs.mode(0o700);
        file.mode(0o600);
    }
    dirs.recursive(true).create(path.parent().unwrap())?;
    let mut out = file.write(true).create_new(true).open(path)?;
    if let Err(err) = out.write_all(data) {
        drop(out);
        fs::remove_file(path)?;
        return Err(err.into());
    }
    Ok(())
}

fn setup(action: &str, browser: Browser) -> Result<()> {
    #[cfg(unix)]
    // SAFETY: UID queries take no arguments and have no preconditions.
    if unsafe { libc::getuid() == 0 || libc::getuid() != libc::geteuid() } {
        return Err("Run as your ordinary desktop user.".into());
    }
    let exe = env::current_exe()?;
    let root = exe.parent().ok_or("Could not locate the package.")?;
    let host = root.join(format!("bluefin-remote-host{}", env::consts::EXE_SUFFIX));
    let path = browser.manifest()?;
    let data = registration(&host)?;
    let exists = registered(&path, &data)?;
    match action {
        "register" => {
            verify(root, &host)?;
            if !exists {
                create(&path, &data)?;
            }
            #[cfg(windows)]
            if let Err(error) = browser.registry(&path, action) {
                if !exists {
                    fs::remove_file(&path)?;
                }
                return Err(error);
            }
            println!("Registered for this user. In chrome://extensions choose Load unpacked.");
            println!(
                "Select {} and check ID {ID}.",
                root.join("extension").display()
            );
            println!("Keep this folder in place and reload https://bluefin.mov/.");
        }
        "status" => {
            verify(root, &host)?;
            #[cfg(windows)]
            let exists = browser.registry(&path, action)? && exists;
            if !exists {
                return Err("This folder is not registered for that browser.".into());
            }
            println!(
                "Package and registration match. Check the loaded extension ID in chrome://extensions."
            );
            println!("{ID}");
            if let Some(hash) = HOST_HASH {
                println!("Host SHA-256 {hash}");
            }
        }
        "remove" => {
            // Allow removal even if a package file was damaged or deleted.
            if exists {
                #[cfg(windows)]
                browser.registry(&path, action)?;
                fs::remove_file(&path)?;
            }
            println!("Unregistered. Remove Bluefin Remote in the browser too.");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => println!("{USAGE}"),
        [flag] if flag == "--help" || flag == "-h" => println!("{USAGE}"),
        [action, browser] => {
            let browser = match browser.to_str() {
                Some("chrome") => Browser::Chrome,
                Some("chromium") => Browser::Chromium,
                _ => return Err(USAGE.into()),
            };
            setup(action.to_str().ok_or(USAGE)?, browser)?;
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Bluefin Remote: {err}");
            ExitCode::FAILURE
        }
    }
}
