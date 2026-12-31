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
fn load(file: &Path) -> Option<Vec<PathBuf>> {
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
    let paths = match value["version"].as_u64()? {
        1 => vec![PathBuf::from(value["folder"].as_str()?)],
        2 => value["folders"]
            .as_array()?
            .iter()
            .map(|p| p.as_str().map(PathBuf::from))
            .collect::<Option<Vec<_>>>()?,
        _ => return None,
    };
    if paths.len() > 32 || paths.iter().any(|p| !p.is_absolute()) {
        return None;
    }
    let mut unique = Vec::new();
    for path in paths {
        if !unique.contains(&path) {
            unique.push(path)
        }
    }
    Some(unique)
}

fn save(file: &Path, folders: &[PathBuf]) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Write};
    if folders.len() > 32
        || folders
            .iter()
            .any(|p| !p.is_absolute() || p.to_str().is_none())
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    let bytes =
        serde_json::to_vec(&json!({"version":2,"folders":folders})).map_err(Error::other)?;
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
impl Library {
    pub(super) fn refresh_candidate(&mut self) {
        self.remembered = self.candidate.as_ref().is_some_and(|folder| {
            file()
                .and_then(|p| load(&p))
                .is_some_and(|folders| folders.contains(folder))
        });
    }
}
impl Bluefin {
    pub(super) fn restore_game_folder(&mut self, cx: &mut Context<Self>) {
        if self.games.library.started
            || cfg!(test)
            || self.games.active()
            || !self.games.access.idle()
        {
            return;
        }
        let Some(ticket) = self.games.access.begin(true) else {
            return;
        };
        self.games.library.started = true;
        let generation = self.games.library.generation;
        cx.spawn(async move |this, cx| {
            let (folders, games) = cx.background_executor().spawn(async {
                let folders = file().and_then(|p| load(&p)).unwrap_or_default();
                let mut games=import::Scan::default();
                for folder in &folders {
                    let mut source=import::scan_folder(folder.clone());
                    let remaining=import::PERSONAL_LIMIT.saturating_sub(games.games.len());
                    games.truncated|=source.truncated || source.games.len()>remaining;
                    games.games.extend(source.games.drain(..).take(remaining));
                    games.skipped+=source.skipped;games.inspected+=source.inspected;
                    if games.games.len()>=import::PERSONAL_LIMIT {break;}
                }
                (folders, games)
            }).await;
            let _ = this.update(cx, |app, cx| {
                if !app.games.access.complete(ticket,true) {app.games.library.started=false;return;}
                let g = &mut app.games;
                if g.library.generation != generation { return; }
                g.library.remembered = !folders.is_empty();
                if g.library.candidate.is_none() { g.library.candidate = folders.first().cloned(); }
                g.library.refresh_candidate();
                // Do not shift action rows while someone is using the shelf.
                if g.active() {
                    g.library.started=false;
                } else {
                    // A newly selected folder may differ from the saved list.
                    // Restore the scanned titles regardless of that selection.
                    if !folders.is_empty() {
                        games.apply(g);
                    }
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
        g.library.generation = g.library.generation.saturating_add(1);
        let mut folders = load(&path).unwrap_or_default();
        if let Some(folder) = &g.library.candidate {
            let removing = folders.contains(folder);
            if removing {
                folders.retain(|p| p != folder)
            } else {
                if folders.len() >= 32 {
                    g.notice =
                        "Up to 32 source folders can be remembered. Forget a source first.".into();
                    cx.notify();
                    return;
                }
                folders.push(folder.clone());
            }
            if save(&path, &folders).is_ok() {
                g.library.remembered = !removing;
                g.notice = if removing {
                    "Source forgotten. Imported games stay for this session.".into()
                } else {
                    format!(
                        "Source remembered. {} folders reload into one library next launch.",
                        folders.len()
                    )
                };
            } else {
                g.notice = "Could not save these game sources.".into()
            }
        } else {
            g.notice = "Choose Add a folder, then Remember this source.".into();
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
        assert!(save(&path, &[PathBuf::from("relative")]).is_err());
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        let folder = root.join("steamapps");
        std::fs::write(
            folder.join("appmanifest_42.acf"),
            b"\"appid\" \"42\"\n\"name\" \"Example\"",
        )
        .unwrap();
        save(&path, &[folder.clone()]).unwrap();
        assert_eq!(load(&path), Some(vec![folder.clone()]));
        assert_eq!(import::read_folder(load(&path).unwrap().remove(0)).len(), 1);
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

#[cfg(test)]
#[test]
fn multiple_sources_migrate_deduplicate_and_enforce_the_limit() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).unwrap();
    let p = root.join("sources.json");
    let a = root.join("one");
    let b = root.join("two");
    save(&p, &[a.clone(), b.clone(), a.clone()]).unwrap();
    assert_eq!(load(&p), Some(vec![a.clone(), b.clone()]));
    std::fs::write(
        &p,
        serde_json::to_vec(&json!({"version":1,"folder":a})).unwrap(),
    )
    .unwrap();
    assert_eq!(load(&p), Some(vec![a.clone()]));
    assert!(save(&p, &vec![a.clone(); 33]).is_err());
    save(&p, &[b.clone()]).unwrap();
    assert_eq!(load(&p), Some(vec![b]));
    std::fs::remove_dir_all(root).unwrap();
}
