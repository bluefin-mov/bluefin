//! Explicit local app selection. No shell, command templates or downloaded plugins.
use std::path::{Path, PathBuf};

pub(super) fn format(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "nes"
            | "gb"
            | "gbc"
            | "rom"
            | "a26"
            | "a52"
            | "a78"
            | "lnx"
            | "ngp"
            | "ngc"
            | "ws"
            | "wsc"
            | "sg"
            | "32x"
            | "smd"
            | "sgx"
            | "fds"
            | "unf"
            | "unif"
            | "vb"
            | "d64"
            | "adf"
            | "mx1"
            | "mx2"
            | "gba"
            | "sfc"
            | "smc"
            | "n64"
            | "z64"
            | "v64"
            | "gen"
            | "md"
            | "sms"
            | "gg"
            | "nds"
            | "pce"
            | "iso"
            | "cue"
            | "bin"
            | "chd"
            | "cso"
            | "pbp"
            | "gdi"
            | "m3u"
            | "zip"
            | "7z"
            | "3ds"
            | "cia"
            | "wbfs"
            | "rvz"
            | "gcm"
            | "wad"
            | "dol"
    )
    .then_some(ext)
}
pub(super) fn media(path: &Path) -> Result<(), &'static str> {
    if !path.is_absolute() || format(path).is_none() || path.to_str().is_none() {
        return Err("Choose a supported local game file.");
    }
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        return Err("The game file is missing, empty or has changed to a link. Add it again.");
    }
    Ok(())
}
pub(super) fn program(path: &Path) -> Result<PathBuf, &'static str> {
    if !path.is_absolute()
        || path
            .to_str()
            .is_none_or(|v| v.chars().any(char::is_control))
    {
        return Err("Choose an installed emulator by its full path.");
    }
    let resolved = path
        .canonicalize()
        .map_err(|_| "The selected emulator is unavailable.")?;
    let meta = resolved
        .symlink_metadata()
        .map_err(|_| "The selected emulator is unavailable.")?;
    #[cfg(target_os = "macos")]
    if meta.is_dir() && resolved.extension().is_some_and(|v| v == "app") {
        return Ok(resolved);
    }
    if !meta.is_file() {
        return Err("Choose an emulator application.");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return Err("The selected file is not an executable application.");
        }
    }
    #[cfg(target_os = "windows")]
    if !resolved
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("exe"))
    {
        return Err("Choose the emulator's .exe application.");
    }
    Ok(resolved)
}
// Return an argument vector. A game filename cannot add options or shell syntax.
pub(super) fn arguments(app: &Path, game: &Path) -> (PathBuf, Vec<std::ffi::OsString>) {
    #[cfg(target_os = "macos")]
    if app.extension().is_some_and(|v| v == "app") {
        return (
            PathBuf::from("/usr/bin/open"),
            vec!["-a".into(), app.as_os_str().into(), game.as_os_str().into()],
        );
    }
    (app.to_path_buf(), vec![game.as_os_str().into()])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn options_and_shell_characters_remain_one_media_argument() {
        let app = Path::new("/opt/Emulator with spaces/emulator");
        let rom = Path::new("/games/--config $(touch bad); ' quoted.Z64");
        assert_eq!(format(rom).as_deref(), Some("z64"));
        let (command, args) = arguments(app, rom);
        assert_eq!(command, app);
        assert_eq!(args, [rom.as_os_str()]);
        assert!(format(Path::new("/games/run.sh")).is_none());
        assert!(format(Path::new("/games/emulator.exe")).is_none());
    }
    #[cfg(unix)]
    #[test]
    fn a_real_child_receives_one_literal_argument() {
        let program = Path::new("/bin/echo");
        let game = Path::new("/games/name with spaces; $(touch bad).nes");
        let (command, args) = arguments(program, game);
        let output = std::process::Command::new(command)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{}\n", game.display())
        );
        assert!(media(Path::new("/dev/null")).is_err());
    }
    #[test]
    fn missing_media_relative_paths_and_directories_are_rejected() {
        assert!(media(Path::new("relative.nes")).is_err());
        assert!(media(Path::new("/nonexistent/game.nes")).is_err());
        assert!(program(Path::new("relative-emulator")).is_err());
        assert!(program(Path::new("/nonexistent/emulator")).is_err());
    }
    #[test]
    fn executable_and_media_are_rechecked_after_selection() {
        let folder = std::env::temp_dir().join(format!("bluefin-emulator-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let game = folder.join("game.nes");
        std::fs::write(&game, [1, 2, 3]).unwrap();
        assert!(media(&game).is_ok());
        std::fs::remove_file(&game).unwrap();
        assert!(media(&game).is_err());
        std::fs::create_dir(&game).unwrap();
        assert!(media(&game).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
