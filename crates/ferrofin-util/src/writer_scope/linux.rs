//! Linux host adapter. See linux/openat2.h and linux/landlock.h (ABI 3).
//! Keep all syscall bindings here. No fallback to a weaker filesystem mask.

use core::mem::size_of;
use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
use std::env;
use std::fs::{self, File, OpenOptions, ReadDir};
use std::io;
use std::os::fd::{AsRawFd as _, FromRawFd as _};
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::Command;

use super::invalid;

pub(super) fn confine(root: &Path) -> io::Result<File> {
    if root.canonicalize()?.as_os_str() != root.as_os_str() {
        return Err(invalid());
    }
    let held = open_path(root, libc::O_DIRECTORY)?;
    let cache = root.join("cache");
    let temp = cache.join("temp");
    let scratch = [
        ("TMPDIR", &temp),
        ("SQLITE_TMPDIR", &temp),
        ("XDG_CACHE_HOME", &cache),
    ];
    if scratch
        .iter()
        .any(|(key, path)| env::var_os(key).as_deref() != Some(path.as_os_str()))
    {
        // PID, executable and cwd stay the same. The next entry performs all
        // checks again. Pre-setting these three values avoids the extra exec.
        return Err(Command::new("/proc/self/exe")
            .args(env::args_os().skip(1))
            .envs(scratch)
            .exec());
    }

    inspect_tree(&held, true)?;
    restrict(&held)?;
    Ok(held)
}

fn open_path(path: &Path, extra: i32) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW | extra)
        .open(path)
}

// No write rule is added here. The launcher retains the immutable bind
// throughout each lifetime. Check the actual mount on the opened descriptor.
pub(super) fn verify_web_assets(path: &Path) -> io::Result<()> {
    use rustix::fs::{StatVfsMountFlags, fstatvfs};
    if !path.is_absolute()
        || path.parent().is_none()
        || path.canonicalize()?.as_os_str() != path.as_os_str()
    {
        return Err(invalid());
    }
    let dir = open_path(path, libc::O_DIRECTORY)?;
    if !fstatvfs(&dir)?.f_flag.contains(StatVfsMountFlags::RDONLY) {
        return Err(invalid());
    }
    let index = File::from(openat2(
        &dir,
        "index.html",
        OFlags::PATH | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH,
    )?);
    let metadata = index.metadata()?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(invalid());
    }
    inspect_tree(&dir, false)?;
    let held = dir.metadata()?;
    let named = path.symlink_metadata()?;
    if (held.dev(), held.ino()) != (named.dev(), named.ino()) {
        return Err(invalid());
    }
    Ok(())
}

// Landlock operates on hierarchies. A pre-existing hard link could alias
// another tree, and a nested bind mount can even share the same device.
// Walk only the exclusive service tree before first use. One descriptor pair
// per active directory, no listing collected, no symlink or mount traversal.
fn inspect_tree(root: &File, allow_sockets: bool) -> io::Result<()> {
    fn entries(dir: File) -> io::Result<(File, ReadDir)> {
        let listing = fs::read_dir(format!("/proc/self/fd/{}", dir.as_raw_fd()))?;
        Ok((dir, listing))
    }

    let mut pending = vec![entries(root.try_clone()?)?];
    while let Some((dir, listing)) = pending.last_mut() {
        let Some(entry) = listing.next() else {
            pending.pop();
            continue;
        };
        let child = File::from(openat2(
            &*dir,
            entry?.file_name(),
            OFlags::PATH | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH,
        )?);
        let info = child.metadata()?;
        if info.is_dir() {
            pending.push(entries(child)?);
        } else if info.nlink() != 1
            || !(info.is_file() || (allow_sockets && info.file_type().is_socket()))
        {
            return Err(invalid());
        }
    }
    Ok(())
}

const WRITE_FILE: u64 = 1 << 1;
const REMOVE_DIR: u64 = 1 << 4;
const REMOVE_FILE: u64 = 1 << 5;
const MAKE_CHAR: u64 = 1 << 6;
const MAKE_DIR: u64 = 1 << 7;
const MAKE_REG: u64 = 1 << 8;
const MAKE_SOCK: u64 = 1 << 9;
const MAKE_FIFO: u64 = 1 << 10;
const MAKE_BLOCK: u64 = 1 << 11;
const MAKE_SYM: u64 = 1 << 12;
const REFER: u64 = 1 << 13;
const TRUNCATE: u64 = 1 << 14;
const OUTPUT: u64 =
    WRITE_FILE | REMOVE_DIR | REMOVE_FILE | MAKE_DIR | MAKE_REG | MAKE_SOCK | REFER | TRUNCATE;
const HANDLED: u64 = OUTPUT | MAKE_CHAR | MAKE_FIFO | MAKE_BLOCK | MAKE_SYM;

fn allow(rules: &File, path: &File, rights: u64) -> io::Result<()> {
    const PATH_BENEATH: libc::c_uint = 1;
    let mut attr = [0_u8; 12];
    attr[..8].copy_from_slice(&rights.to_ne_bytes());
    attr[8..].copy_from_slice(&path.as_raw_fd().to_ne_bytes());
    // SAFETY: landlock_path_beneath_attr is packed (u64, i32). The kernel
    // copies these 12 initialized bytes while both descriptors are borrowed.
    let result = unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            rules.as_raw_fd(),
            PATH_BENEATH,
            attr.as_ptr(),
            0_u32,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn restrict(root: &File) -> io::Result<()> {
    let handled = HANDLED;
    // SAFETY: the first (and only supplied) ruleset field is a native u64.
    // Unknown rights, including TRUNCATE on ABI < 3, fail closed.
    let result = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &raw const handled,
            size_of::<u64>(),
            0_u32,
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = i32::try_from(result).map_err(|_| invalid())?;
    // SAFETY: successful ruleset creation transfers one new fd to this caller.
    let rules = unsafe { File::from_raw_fd(fd) };
    allow(&rules, root, OUTPUT)?;
    // Child Stdio::null must still work. Grant only the actual null sink.
    let null = open_path(Path::new("/dev/null"), 0)?;
    let meta = null.metadata()?;
    if !meta.file_type().is_char_device() || meta.rdev() != 0x103 {
        return Err(invalid());
    }
    allow(&rules, &null, WRITE_FILE | TRUNCATE)?;
    rustix::thread::set_no_new_privs(true)?;
    // SAFETY: the live ruleset fd is borrowed for the duration of the call.
    if unsafe { libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0_u32) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
