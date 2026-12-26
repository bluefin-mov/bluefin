//! Device-local consent to rescan one folder. Never part of profile sync or saves.
use super::*;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Library {
    pub(super) candidate: Option<PathBuf>,
    pub(super) remembered: bool,
    started: bool,
    generation: u64,
}
fn file() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base =
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")));
    base.filter(|p| p.is_absolute())
        .map(|p| p.join("Bluefin/game-folder.json"))
}
fn load(file: &Path) -> Option<PathBuf> {
    use std::io::Read;
    let meta = file.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 16384 {
        return None;
    }
    let mut bytes = vec![];
    std::fs::File::open(file)
        .ok()?
        .take(16385)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 16384 {
        return None;
    }
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    if value["version"] != 1 {
        return None;
    }
    let folder = PathBuf::from(value["folder"].as_str()?);
    folder.is_absolute().then_some(folder)
}
fn save(file: &Path, folder: &Path) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Write};
    if !folder.is_absolute() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let text = folder.to_str().ok_or(ErrorKind::InvalidInput)?;
    let bytes = serde_json::to_vec(&json!({"version":1,"folder":text})).map_err(Error::other)?;
    if bytes.len() > 16384 {
        return Err(ErrorKind::InvalidInput.into());
    }
    std::fs::create_dir_all(file.parent().ok_or(ErrorKind::InvalidInput)?)?;
    let tmp = file.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut output = options.open(&tmp)?;
        output.write_all(&bytes)?;
        output.sync_all()?;
        std::fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result.map_err(|_: Error| Error::other("Could not remember this folder"))
}
impl Bluefin {
    pub(super) fn restore_game_folder(&mut self, cx: &mut Context<Self>) {
        if self.games.library.started || cfg!(test) {
            return;
        }
        self.games.library.started = true;
        let generation = self.games.library.generation;
        cx.spawn(async move |this, cx| {
            let (folder, mut games) = cx.background_executor().spawn(async {
                let folder = file().and_then(|p| load(&p));
                let games = folder.clone().map(import::scan_folder).unwrap_or_default();
                (folder, games)
            }).await;
            let _ = this.update(cx, |app, cx| {
                let g = &mut app.games;
                if g.library.generation != generation { return; }
                g.library.remembered = folder.is_some();
                if g.library.candidate.is_none() { g.library.candidate = folder; }
                // Do not shift action rows while someone is using the shelf.
                if g.active() || !g.personal.is_empty() {
                    if g.library.remembered { g.notice = "Remembered folder is available next launch. Current games kept.".into(); }
                } else {
                    for (name, game) in games.games.drain(..) { g.add(name, game); }
                    if g.library.remembered {g.notice=games.message(g.personal.len());}
                    if g.library.remembered && g.personal.is_empty() {
                        g.notice = "Remembered folder is unavailable or has no supported games. You can forget it below.".into();
                    }
                    if app.shelf == Shelf::Games && app.selected >= BUILTINS {
                        app.selected = 0;
                        app.scroll.scroll_to_item(0);
                    }
                }
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn remember_game_folder(&mut self, cx: &mut Context<Self>) {
        let g = &mut self.games;
        let Some(path) = file() else {
            g.notice = "This device's settings directory is unavailable.".into();
            cx.notify();
            return;
        };
        g.library.generation += 1;
        if g.library.remembered {
            let result = std::fs::remove_file(path);
            if result.is_ok()
                || result
                    .as_ref()
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                g.library.remembered = false;
                g.notice = "Folder forgotten. Current games stay until you close Bluefin.".into();
            } else {
                g.notice = "Could not forget this folder. Try again.".into();
            }
        } else if let Some(folder) = &g.library.candidate {
            if save(&path, folder).is_ok() {
                g.library.remembered = true;
                g.notice =
                    "Folder remembered on this device. Games reload when you next open Games."
                        .into();
            } else {
                g.notice = "Could not remember this folder.".into();
            }
        } else {
            g.notice = "Choose Add a folder first, then select Remember this folder.".into();
        }
        cx.notify();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consent_is_local_bounded_and_can_be_forgotten() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let path = root.join("game-folder.json");
        assert!(load(&path).is_none());
        assert!(save(&path, Path::new("relative")).is_err());
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        let folder = root.join("steamapps");
        std::fs::write(
            folder.join("appmanifest_42.acf"),
            b"\"appid\" \"42\"\n\"name\" \"Example\"",
        )
        .unwrap();
        save(&path, &folder).unwrap();
        assert_eq!(load(&path), Some(folder.clone()));
        assert_eq!(import::read_folder(load(&path).unwrap()).len(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        std::fs::remove_file(&path).unwrap();
        assert!(load(&path).is_none());
        std::fs::write(&path, br#"{"version":1,"folder":"relative"}"#).unwrap();
        assert!(load(&path).is_none());
        std::fs::write(&path, vec![b' '; 16385]).unwrap();
        assert!(load(&path).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
