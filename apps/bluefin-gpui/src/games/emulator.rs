//! Device-local emulator choices. Only the native picker can add an application.
use super::*;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
mod policy;
type Choices = BTreeMap<String, PathBuf>;
static CHOICES: OnceLock<Mutex<Choices>> = OnceLock::new();
fn settings() -> Option<PathBuf> {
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
        .map(|p| p.join("Bluefin/game-emulators.json"))
}
fn decode(data: &[u8]) -> Option<Choices> {
    if data.len() > 16384 {
        return None;
    }
    let v: Value = serde_json::from_slice(data).ok()?;
    if v["version"] != 1 || v.as_object()?.len() != 2 {
        return None;
    }
    let rows = v["formats"].as_object()?;
    if rows.len() > 64 {
        return None;
    }
    let mut out = Choices::new();
    for (ext, p) in rows {
        if policy::format(&PathBuf::from(format!("game.{ext}"))).as_deref() != Some(ext.as_str()) {
            return None;
        }
        let path = PathBuf::from(p.as_str()?);
        if !path.is_absolute() || path.to_str()?.len() > 4096 {
            return None;
        }
        out.insert(ext.clone(), path);
    }
    Some(out)
}
fn choices() -> &'static Mutex<Choices> {
    CHOICES.get_or_init(|| {
        Mutex::new(
            (|| {
                use std::io::Read;
                let file = settings()?;
                if !file.symlink_metadata().ok()?.is_file() {
                    return None;
                }
                let mut bytes = Vec::new();
                std::fs::File::open(file)
                    .ok()?
                    .take(16385)
                    .read_to_end(&mut bytes)
                    .ok()?;
                decode(&bytes)
            })()
            .unwrap_or_default(),
        )
    })
}
fn save(file: &Path, data: &Choices) -> Result<(), &'static str> {
    use std::io::Write;
    let bytes = serde_json::to_vec(&json!({"version":1,"formats":data}))
        .map_err(|_| "Could not save emulator choice.")?;
    if bytes.len() > 16384 {
        return Err("Too many emulator choices.");
    }
    let parent = file.parent().ok_or("Settings directory is unavailable.")?;
    let tmp = parent.join(format!("emulators-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(parent)?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut fileout = options.open(&tmp)?;
        fileout.write_all(&bytes)?;
        fileout.sync_all()?;
        std::fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result.map_err(|_| "Could not save this device's emulator choice.")
}
fn set(path: &Path, app: Option<PathBuf>) -> Result<(), &'static str> {
    let ext = policy::format(path).ok_or("Unsupported game format.")?;
    let mut guard = choices()
        .lock()
        .map_err(|_| "Emulator settings are unavailable.")?;
    let mut next = guard.clone();
    if let Some(app) = app {
        next.insert(ext, app);
    } else {
        next.remove(&ext);
    }
    let file = settings().ok_or("Settings directory is unavailable.")?;
    save(&file, &next)?;
    *guard = next;
    Ok(())
}
fn selected(path: &Path) -> Option<PathBuf> {
    choices().lock().ok()?.get(&policy::format(path)?).cloned()
}
pub(super) fn label(path: &Path) -> String {
    match selected(path) {
        Some(p) => format!(
            "{}\nE or Choose emulator changes this device's app for .{} files.",
            p.display(),
            policy::format(path).unwrap_or_default()
        ),
        None => {
            "Uses this device's default app. Press E or Choose emulator to select an installed app."
                .into()
        }
    }
}
pub(super) fn launch(path: &Path, cx: &mut Context<Bluefin>) -> Result<(), &'static str> {
    policy::media(path)?;
    let Some(app) = selected(path) else {
        cx.open_with_system(path);
        return Ok(());
    };
    let checked = policy::program(&app)?;
    if checked != app {
        return Err("The selected emulator moved. Choose it again.");
    }
    let (program, args) = policy::arguments(&checked, path);
    use std::process::{Command, Stdio};
    let mut child = Command::new(program)
        .args(args)
        .current_dir(checked.parent().ok_or("Emulator folder unavailable.")?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(
            |_| "Could not start the emulator. Check its installation or choose another app.",
        )?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
impl Bluefin {
    pub(super) fn external_game_path(&self) -> Option<PathBuf> {
        if !matches!(self.games.play, Some(Play::External)) {
            return None;
        }
        match self
            .games
            .personal
            .get(self.games.index.checked_sub(BUILTINS)?)?
        {
            Personal::Nes(p)
            | Personal::Handheld(p)
            | Personal::Cart(_, p)
            | Personal::Emulator(p) => Some(p.clone()),
            _ => None,
        }
    }
    pub(super) fn choose_game_emulator(&mut self, cx: &mut Context<Self>) {
        let Some(game) = self.external_game_path() else {
            return;
        };
        if !self.games.access.idle() {
            return;
        }
        let Some(ticket) = self.games.access.begin(true) else {
            return;
        };
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: cfg!(target_os = "macos"),
            multiple: false,
            prompt: Some("Choose installed emulator".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = dialog.await;
            let _ = this.update(cx, |app, cx| {
                let current = app.external_game_path().as_ref() == Some(&game);
                if !app.games.access.complete(ticket, current) {
                    return;
                }
                app.games.notice = match picked {
                    Ok(Ok(Some(paths))) if paths.len() == 1 => match policy::media(&game)
                        .and_then(|_| policy::program(&paths[0]))
                        .and_then(|p| set(&game, Some(p)))
                    {
                        Ok(()) => "Emulator selected on this device. Select Open to play.".into(),
                        Err(e) => e.into(),
                    },
                    _ => "Emulator selection cancelled.".into(),
                };
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn reset_game_emulator(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.external_game_path() {
            self.games.access.activate();
            self.games.notice = match set(&path, None) {
                Ok(()) => "Using this device's default app.".into(),
                Err(e) => e.into(),
            };
            cx.notify();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_choices_round_trip_and_atomic_replacement() {
        let folder = std::env::temp_dir().join(format!(
            "bluefin-emulator-settings-{}",
            uuid::Uuid::new_v4()
        ));
        let file = folder.join("apps.json");
        let one = BTreeMap::from([("nes".into(), PathBuf::from("/opt/first emulator"))]);
        save(&file, &one).unwrap();
        assert_eq!(decode(&std::fs::read(&file).unwrap()), Some(one));
        let two = BTreeMap::from([("gbc".into(), PathBuf::from("/opt/second emulator"))]);
        save(&file, &two).unwrap();
        assert_eq!(decode(&std::fs::read(&file).unwrap()), Some(two));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn choices_cannot_import_arguments_or_relative_apps() {
        assert!(decode(br#"{"version":1,"formats":{"z64":"/opt/my emulator"}}"#).is_some());
        for bytes in [
            br#"{"version":1,"formats":{"exe":"/opt/emulator"}}"#.as_slice(),
            br#"{"version":1,"formats":{"nes":"emulator"}}"#,
            br#"{"version":1,"formats":{"nes":["/opt/emulator","--args"]}}"#,
        ] {
            assert!(decode(bytes).is_none());
        }
    }
}
