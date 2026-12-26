use super::*;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
pub(super) mod moonlight;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
use moonlight::Moonlight;

pub enum Personal {
    Chip(Vec<u8>),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Steam(u32),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Moonlight(Moonlight),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Nes(Vec<u8>, std::path::PathBuf),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Emulator(std::path::PathBuf),
}
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
fn steam_id(input: &str) -> Option<u32> {
    let value = input.trim();
    if !value.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    value.parse::<u32>().ok().filter(|&n| n > 0)
}

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
fn read(path: std::path::PathBuf) -> Option<(String, Personal)> {
    use std::io::Read;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || !path.is_absolute() {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let mut name = path.file_stem()?.to_str()?.to_owned();
    let game = match ext.as_str() {
        "ch8" | "url" | "acf" | "bluefin-game" => {
            let limit = if ext == "ch8" { chip::LIMIT } else { 65536 };
            if meta.len() > limit as u64 {
                return None;
            }
            let mut data = Vec::new();
            std::fs::File::open(&path)
                .ok()?
                .take(limit as u64 + 1)
                .read_to_end(&mut data)
                .ok()?;
            if data.len() > limit {
                return None;
            }
            match ext.as_str() {
                "ch8" if data.len() >= 2 => Personal::Chip(data),
                "bluefin-game" => {
                    let (title, profile) = Moonlight::parse(&data)?;
                    name = title;
                    Personal::Moonlight(profile)
                }
                "url" => {
                    let url = std::str::from_utf8(&data)
                        .ok()?
                        .lines()
                        .find_map(|l| l.trim().strip_prefix("URL=steam://rungameid/"))?;
                    Personal::Steam(steam_id(url)?)
                }
                "acf" => {
                    let id = steam_id(name.strip_prefix("appmanifest_")?)?;
                    let text = std::str::from_utf8(&data).ok()?;
                    let field = |key: &str| {
                        text.lines().find_map(|line| {
                            line.trim()
                                .strip_prefix(key)?
                                .trim()
                                .strip_prefix('"')?
                                .strip_suffix('"')
                        })
                    };
                    if steam_id(field("\"appid\"")?)? != id {
                        return None;
                    }
                    name = field("\"name\"")?.to_owned();
                    Personal::Steam(id)
                }
                _ => return None,
            }
        }
        "nes" => {
            // Unsupported mappers remain available through the system emulator.
            const MAX_NES: u64 = 2 * 1024 * 1024 + 16;
            if meta.len() <= MAX_NES {
                let mut bytes = Vec::new();
                std::fs::File::open(&path)
                    .ok()?
                    .take(MAX_NES + 1)
                    .read_to_end(&mut bytes)
                    .ok()?;
                if bytes.len() <= MAX_NES as usize && super::nes::supported(&bytes) {
                    Personal::Nes(bytes, path)
                } else {
                    Personal::Emulator(path)
                }
            } else {
                Personal::Emulator(path)
            }
        }
        "gb" | "gbc" | "gba" | "sfc" | "smc" | "n64" | "z64" | "gen" | "sms" | "gg" | "nds"
        | "pce" => Personal::Emulator(path),
        _ => return None,
    };
    Some((name, game))
}

impl Games {
    #[cfg(not(target_os = "tvos"))]
    pub(super) fn add(&mut self, name: String, game: Personal) {
        let title: String = name
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(72)
            .collect();
        if title.trim().is_empty() || self.personal.len() >= 64 {
            return;
        }
        let hint = match &game {
            Personal::Chip(_) if CONNECT => "CHIP-8  ·  Hex keypad  ·  Optional phone control",
            Personal::Chip(_) => "CHIP-8  ·  Hex keypad",
            #[cfg(not(target_family = "wasm"))]
            Personal::Nes(_, _) => {
                "NES  ·  Keyboard or controller  ·  Play here or open your emulator"
            }
            #[cfg(not(target_family = "wasm"))]
            Personal::Steam(_) => "Opens Steam  ·  See Steam for controller support",
            #[cfg(not(target_family = "wasm"))]
            Personal::Emulator(_) => "Opens your default emulator  ·  Set controls there",
            #[cfg(not(target_family = "wasm"))]
            Personal::Moonlight(profile) => {
                let hint = profile.description();
                self.rows.push(tile(
                    &format!("local-{}", self.personal.len()),
                    &title,
                    &hint,
                ));
                self.personal.push(game);
                return;
            }
        };
        self.rows.push(tile(
            &format!("local-{}", self.personal.len()),
            &title,
            hint,
        ));
        self.personal.push(game);
    }
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/game-controls.js")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(catch,js_name=pickChips)]
    async fn pick_chips() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
}

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
pub(super) fn read_folder(folder: std::path::PathBuf) -> Vec<(String, Personal)> {
    let Ok(meta) = folder.symlink_metadata() else {
        return vec![];
    };
    if !folder.is_absolute() || !meta.is_dir() {
        return vec![];
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return vec![];
    };
    let mut files: Vec<_> = entries
        .take(4096)
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|e| e.path())
        .collect();
    files.sort();
    files.into_iter().filter_map(read).take(64).collect()
}

impl Bluefin {
    /// Scan only the user-selected folder. No recursive traversal or executable imports.
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    pub(super) fn add_game_folder(&mut self, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add game folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = dialog.await else { return; };
            let Some(folder) = paths.into_iter().next() else { return; };
            let candidate = folder.clone();
            let added = cx.background_executor().spawn(async move { read_folder(folder) }).await;
            let _ = this.update(cx, |app, cx| {
                let g = &mut app.games;
                g.library.candidate = Some(candidate);
                let before = g.personal.len();
                for (name, game) in added { g.add(name, game); }
                let count = g.personal.len() - before;
                g.notice = if count == 0 { "No supported games found. Choose the folder containing game files or Steam manifests.".into() }
                    else { format!("Added {count} for this session") };
                if count > 0 && app.shelf == Shelf::Games && !g.active() {
                    app.selected = BUILTINS + before;
                    app.scroll.scroll_to_item(app.selected + 1);
                }
                cx.notify();
            });
        }).detach();
    }
    #[cfg(not(target_os = "tvos"))]
    pub(super) fn add_games(&mut self, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add games".into()),
        });
        cx.spawn(async move |this, cx| {
            #[cfg(not(target_family = "wasm"))]
            let added = {
                let Ok(Ok(Some(paths))) = dialog.await else {
                    return;
                };
                cx.background_executor()
                    .spawn(async move {
                        paths
                            .into_iter()
                            .take(64)
                            .filter_map(read)
                            .collect::<Vec<_>>()
                    })
                    .await
            };
            #[cfg(target_family = "wasm")]
            let added = {
                let Ok(value) = pick_chips().await else {
                    return;
                };
                js_sys::Array::from(&value)
                    .iter()
                    .filter_map(|pair| {
                        let pair = js_sys::Array::from(&pair);
                        let name = pair.get(0).as_string()?;
                        let data = js_sys::Uint8Array::new(&pair.get(1));
                        (2..=chip::LIMIT as u32)
                            .contains(&data.length())
                            .then(|| (name, Personal::Chip(data.to_vec())))
                    })
                    .collect::<Vec<_>>()
            };
            let _ = this.update(cx, |app, cx| {
                let g = &mut app.games;
                let before = g.personal.len();
                for (name, game) in added {
                    g.add(name, game)
                }
                let count = g.personal.len() - before;
                g.notice = if count == 0 {
                    "Choose a supported file. Limit 64 per session.".into()
                } else {
                    format!("Added {count} for this session")
                };
                if count > 0 && app.shelf == Shelf::Games && !g.active() {
                    app.selected = BUILTINS + before;
                    app.scroll.scroll_to_item(app.selected + 1);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
#[cfg(all(test, not(any(target_family = "wasm", target_os = "tvos"))))]
#[test]
fn steam_urls_only_allow_ids() {
    assert_eq!(steam_id("1234"), Some(1234));
    for v in [
        "0",
        "-3",
        "abc",
        "123//-arg",
        "0x10",
        "12%2F",
        "42?x=1",
        "99999999999999",
    ] {
        assert!(steam_id(v).is_none())
    }
}

#[cfg(all(test, not(any(target_family = "wasm", target_os = "tvos"))))]
#[test]
fn import_accepts_supported_local_data_without_launching_anything() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&root).unwrap();
    let fixture = |name: &str, contents: &[u8]| {
        let path = root.join(name);
        std::fs::write(&path, contents).unwrap();
        read(path)
    };
    assert!(matches!(fixture("sample.ch8",&[0x12,0]),Some((_,Personal::Chip(v))) if v==[0x12,0]));
    assert!(fixture("sample.ch8", &[0; chip::LIMIT + 1]).is_none());
    assert!(
        matches!(fixture("appmanifest_42.acf",b"\"AppState\"\n{\n\"appid\"  \"42\"\n\"name\" \"Local\"\n}"),Some((title,Personal::Steam(42))) if title=="Local")
    );
    assert!(
        fixture(
            "appmanifest_24.acf",
            b"\"appid\" \"42\"\n\"name\" \"Mismatch\""
        )
        .is_none()
    );
    assert!(matches!(
        fixture(
            "Shortcut.url",
            b"[InternetShortcut]\r\nURL=steam://rungameid/42\r\n"
        ),
        Some((_, Personal::Steam(42)))
    ));
    assert!(fixture("invalid.url", b"URL=steam://rungameid/42//flags").is_none());
    assert!(matches!(
        fixture("PC.bluefin-game", br#"{"version":1,"runtime":"moonlight","title":"My PC","host":"pc.local","app":"Desktop"}"#),
        Some((title, Personal::Moonlight(profile))) if title == "My PC" && profile.description().contains("pc.local")
    ));
    assert!(fixture("injected.bluefin-game", br#"{"version":1,"runtime":"moonlight","title":"My PC","host":"--help","app":"Desktop"}"#).is_none());
    assert!(fixture("program.desktop", b"").is_none());
    assert!(matches!(
        fixture("example.gba", b"fixture"),
        Some((_, Personal::Emulator(_)))
    ));
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, not(any(target_family = "wasm", target_os = "tvos"))))]
#[test]
fn folder_scan_is_bounded_nonrecursive_and_never_launches() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&root).unwrap();
    for i in 0..70 {
        std::fs::write(root.join(format!("{i:02}.ch8")), [0x12, 0]).unwrap();
    }
    std::fs::create_dir(root.join("nested")).unwrap();
    std::fs::write(root.join("nested/hidden.ch8"), [0x12, 0]).unwrap();
    let games = read_folder(root.clone());
    assert_eq!(games.len(), 64);
    assert!(games.iter().all(|(n, _)| n != "hidden"));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("00.ch8"), root.join("link.ch8")).unwrap();
        assert!(read(root.join("link.ch8")).is_none());
        std::os::unix::fs::symlink(root.join("nested"), root.join("linked-folder")).unwrap();
        assert!(read_folder(root.join("linked-folder")).is_empty());
    }
    std::fs::remove_dir_all(root).unwrap();
}
