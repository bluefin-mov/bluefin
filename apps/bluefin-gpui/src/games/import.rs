use super::*;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
pub(super) mod moonlight;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
use moonlight::Moonlight;

pub enum Personal {
    Level(String),
    MemoryNes(Vec<u8>),
    MemoryHandheld(Vec<u8>),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Handheld(std::path::PathBuf),
    Chip(Vec<u8>),
    #[cfg(target_family = "wasm")]
    WebSteam(u32),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Steam(u32),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Moonlight(Moonlight),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Nes(std::path::PathBuf),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Emulator(std::path::PathBuf),
}
impl Personal {
    pub(super) fn console(&self) -> bool {
        match self {
            Self::MemoryNes(_) | Self::MemoryHandheld(_) => true,
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Self::Nes(_) | Self::Handheld(_) => true,
            _ => false,
        }
    }
    pub(super) fn load_console(&self) -> Option<Box<nes::Console>> {
        match self {
            Self::MemoryNes(data) => nes::Console::new(data),
            Self::MemoryHandheld(data) => nes::Console::handheld(data.clone()),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Self::Nes(path) => nes::Console::new(&load_nes(path)?),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Self::Handheld(path) => {
                use std::io::Read;
                const MAX: u64 = 8 * 1024 * 1024;
                let meta = path.symlink_metadata().ok()?;
                if !meta.is_file() || meta.len() > MAX {
                    return None;
                }
                let mut data = Vec::new();
                std::fs::File::open(path)
                    .ok()?
                    .take(MAX + 1)
                    .read_to_end(&mut data)
                    .ok()?;
                nes::Console::handheld(data)
            }
            _ => None,
        }
    }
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
fn read_unhashed(path: std::path::PathBuf) -> Option<(String, Personal)> {
    use std::io::Read;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || !path.is_absolute() {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let mut name = path.file_stem()?.to_str()?.to_owned();
    let game = match ext.as_str() {
        "ch8" | "url" | "acf" | "bluefin-game" | "bluefin-level" => {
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
                "bluefin-level" => Personal::Level(maker::Maker::parse(&data)?.encode()),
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
            let mut header = [0; 16];
            let ok = std::fs::File::open(&path)
                .ok()?
                .read_exact(&mut header)
                .is_ok();
            if ok && header[..4] == *b"NES\x1a" && meta.len() <= MAX_NES {
                Personal::Nes(path)
            } else {
                Personal::Emulator(path)
            }
        }
        "gb" | "gbc" => Personal::Handheld(path),
        "rom" | "a26" | "a52" | "a78" | "lnx" | "ngp" | "ngc" | "ws" | "wsc" | "sg" | "32x"
        | "smd" | "sgx" | "fds" | "unf" | "unif" | "vb" | "d64" | "adf" | "mx1" | "mx2" | "gba"
        | "sfc" | "smc" | "n64" | "z64" | "v64" | "gen" | "md" | "sms" | "gg" | "nds" | "pce"
        | "iso" | "cue" | "bin" | "chd" | "cso" | "pbp" | "gdi" | "m3u" | "zip" | "7z" | "3ds"
        | "cia" | "wbfs" | "rvz" | "gcm" | "wad" | "dol" => Personal::Emulator(path),
        _ => return None,
    };
    Some((name, game))
}

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
fn identify(game: &Personal) {
    match game {
        Personal::Nes(p) | Personal::Handheld(p) | Personal::Emulator(p) => identity::remember(p),
        _ => {}
    }
}
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
fn read(path: std::path::PathBuf) -> Option<(String, Personal)> {
    let game = read_unhashed(path)?;
    identify(&game.1);
    Some(game)
}
// The import worker retains bounded immutable identity bytes. UI equality never
// opens a file or waits for a disk read. Execution validates the selected path again.
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
mod identity {
    use std::{
        collections::HashMap,
        io::Read,
        path::{Path, PathBuf},
        sync::{Arc, Mutex, OnceLock},
    };
    #[derive(Default)]
    struct Cache {
        bytes: usize,
        files: HashMap<PathBuf, Arc<[u8]>>,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    pub fn remember(path: &Path) {
        let Ok(meta) = path.symlink_metadata() else {
            return;
        };
        if !meta.is_file() || meta.len() > 8388608 {
            return;
        }
        {
            let Ok(cache) = CACHE.get_or_init(Default::default).lock() else {
                return;
            };
            if cache.bytes.saturating_add(meta.len() as usize) > 67108864 {
                return;
            }
        }
        let Ok(file) = std::fs::File::open(path) else {
            return;
        };
        let mut bytes = Vec::new();
        if file.take(8388609).read_to_end(&mut bytes).is_err() || bytes.len() != meta.len() as usize
        {
            return;
        }
        if !path
            .symlink_metadata()
            .is_ok_and(|m| m.len() == meta.len() && m.modified().ok() == meta.modified().ok())
        {
            return;
        }
        let Ok(mut cache) = CACHE.get_or_init(Default::default).lock() else {
            return;
        };
        let previous = cache.files.get(path).map_or(0, |b| b.len());
        let total = cache.bytes - previous + bytes.len();
        if cache.files.len() < 10000 && total <= 67108864 {
            cache.bytes = total;
            cache.files.insert(path.to_path_buf(), bytes.into());
        }
    }
    pub fn same(a: &Path, b: &Path) -> bool {
        if a == b {
            return true;
        }
        let Some((a, b)) = CACHE
            .get_or_init(Default::default)
            .lock()
            .ok()
            .and_then(|c| Some((c.files.get(a)?.clone(), c.files.get(b)?.clone())))
        else {
            return false;
        };
        a == b
    }
    pub fn bytes_match(path: &Path, bytes: &[u8]) -> bool {
        let cached = CACHE
            .get_or_init(Default::default)
            .lock()
            .ok()
            .and_then(|c| c.files.get(path).cloned());
        cached.is_some_and(|b| b.as_ref() == bytes)
    }
}
impl Games {
    pub(super) fn import_bytes(&mut self, name: String, kind: &str, bytes: Vec<u8>) -> bool {
        let game = match kind {
            "chip" | "ch8" if (2..=chip::LIMIT).contains(&bytes.len()) => Personal::Chip(bytes),
            "nes" if bytes.len() <= 2097168 && nes::supported(&bytes) => Personal::MemoryNes(bytes),
            "handheld" | "gb" | "gbc"
                if bytes.len() <= 8388608 && nes::handheld_supported(&bytes) =>
            {
                Personal::MemoryHandheld(bytes)
            }
            "level" | "bluefin-level" if bytes.len() <= 4096 => {
                let Some(level) = maker::Maker::parse(&bytes) else {
                    return false;
                };
                Personal::Level(level.encode())
            }
            _ => return false,
        };
        let before = self.personal.len();
        self.add(name, game);
        self.personal.len() > before
    }
    pub(super) fn add(&mut self, name: String, game: Personal) {
        let title: String = name
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(72)
            .collect();
        if title.trim().is_empty() || self.personal.len() >= PERSONAL_LIMIT {
            return;
        }
        let duplicate = self
            .personal
            .iter()
            .any(|existing| match (existing, &game) {
                #[cfg(target_family = "wasm")]
                (Personal::WebSteam(a), Personal::WebSteam(b)) => a == b,
                (Personal::Level(a), Personal::Level(b)) => a == b,
                (Personal::MemoryNes(a), Personal::MemoryNes(b)) => a == b,
                (Personal::Chip(a), Personal::Chip(b)) => a == b,
                (Personal::MemoryHandheld(a), Personal::MemoryHandheld(b)) => a == b,
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                (Personal::Steam(a), Personal::Steam(b)) => a == b,
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                (Personal::Nes(a), Personal::Nes(b))
                | (Personal::Handheld(a), Personal::Handheld(b)) => identity::same(a, b),
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                (Personal::Emulator(a), Personal::Emulator(b)) => {
                    a.extension().map(|e| e.to_ascii_lowercase())
                        == b.extension().map(|e| e.to_ascii_lowercase())
                        && identity::same(a, b)
                }
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                (Personal::MemoryNes(bytes), Personal::Nes(path))
                | (Personal::Nes(path), Personal::MemoryNes(bytes))
                | (Personal::MemoryHandheld(bytes), Personal::Handheld(path))
                | (Personal::Handheld(path), Personal::MemoryHandheld(bytes)) => {
                    identity::bytes_match(path, bytes)
                }
                _ => false,
            });
        if duplicate {
            return;
        }
        let hint = match &game {
            Personal::Level(_) => {
                "Collect every gem and reach the exit. Edit to make your own version."
            }
            Personal::MemoryNes(bytes) | Personal::MemoryHandheld(bytes) => {
                if self
                    .personal
                    .iter()
                    .filter_map(|p| {
                        if let Personal::MemoryNes(b) | Personal::MemoryHandheld(b) = p {
                            Some(b.len())
                        } else {
                            None
                        }
                    })
                    .sum::<usize>()
                    + bytes.len()
                    > 64 * 1024 * 1024
                {
                    return;
                }
                "Console game · Runs here for this session"
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Handheld(_) => {
                "Play here with a controller or keyboard. Open in your emulator for persistent saves."
            }
            #[cfg(target_family = "wasm")]
            Personal::WebSteam(_) => "Opens the Steam client installed on this computer",

            Personal::Chip(_) if CONNECT => "CHIP-8  ·  Hex keypad  ·  Optional phone control",
            Personal::Chip(_) => "CHIP-8  ·  Hex keypad",
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Nes(_) => {
                "NES  ·  Keyboard or controller  ·  Play here or open your emulator"
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Steam(_) => "Opens Steam  ·  See Steam for controller support",
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Emulator(_) => "Opens your default emulator  ·  Set controls there",
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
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
fn browser_game(pair: wasm_bindgen::JsValue) -> Option<(String, Personal)> {
    let pair = js_sys::Array::from(&pair);
    let name = pair.get(0).as_string()?;
    let data = pair.get(1);
    if let Some(id) = data.as_f64() {
        return (shelf::browser_desktop() && id >= 1. && id <= u32::MAX as f64 && id.fract() == 0.)
            .then(|| (name, Personal::WebSteam(id as u32)));
    }
    let bytes = js_sys::Uint8Array::new(&data);
    match pair.get(2).as_string().as_deref() {
        Some("level") if bytes.length() <= 4096 => {
            return Some((
                name,
                Personal::Level(maker::Maker::parse(&bytes.to_vec())?.encode()),
            ));
        }
        Some("nes") if bytes.length() <= 2097168 => {
            let data = bytes.to_vec();
            return nes::supported(&data).then_some((name, Personal::MemoryNes(data)));
        }
        Some("handheld") if (32768..=8388608).contains(&bytes.length()) => {
            let data = bytes.to_vec();
            return nes::handheld_supported(&data)
                .then_some((name, Personal::MemoryHandheld(data)));
        }
        Some(_) => return None,
        None => {}
    }
    (2..=chip::LIMIT as u32)
        .contains(&bytes.length())
        .then(|| (name, Personal::Chip(bytes.to_vec())))
}
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/game-controls.js")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(catch,js_name=pickChips)]
    async fn pick_chips() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(catch,js_name=pickChipFolder)]
    async fn pick_chip_folder() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(catch,js_name=pickGameSource)]
    async fn pick_game_source() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name=cancelGameImports)]
    pub(super) fn cancel_game_imports();
    #[wasm_bindgen::prelude::wasm_bindgen(catch,js_name=reloadGameSource)]
    async fn reload_source(address: &str) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
}

/// Bounds keep mounted libraries responsive and avoid loading ROMs during catalog scans.
pub(super) const PERSONAL_LIMIT: usize = 5000;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
const MAX_NES: u64 = 2 * 1024 * 1024 + 16;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
pub(super) fn load_nes(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_NES {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_NES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_NES as usize && super::nes::supported(&bytes)).then_some(bytes)
}
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
#[derive(Default)]
pub(super) struct Scan {
    pub(super) games: Vec<(String, Personal)>,
    pub(super) truncated: bool,
    pub(super) skipped: usize,
    pub(super) inspected: usize,
}
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
impl Scan {
    pub(super) fn message(&self, added: usize) -> String {
        let mut message = if added == 0 {
            "No new supported games found. Choose your ROM, mounted library or Steam folder.".into()
        } else {
            format!("Added {added} games from this folder and its subfolders")
        };
        if self.truncated {
            message
                .push_str(". Scan limit reached. Add a smaller subfolder for the remaining games.")
        }
        if self.skipped > 0 {
            message.push_str(&format!(
                ". Skipped {} unreadable or unsupported entries",
                self.skipped
            ))
        }
        message
    }
}
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
pub(super) fn scan_folder(folder: std::path::PathBuf) -> Scan {
    const ENTRY_LIMIT: usize = 200_000;
    const DEPTH_LIMIT: usize = 12;
    let mut scan = Scan::default();
    let mut fingerprint_bytes = 0u64;
    if !folder.is_absolute() || !folder.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        scan.skipped = 1;
        return scan;
    }
    let mut stack = vec![(folder, 0)];
    while let Some((folder, depth)) = stack.pop() {
        let steamapps = folder.file_name().is_some_and(|n| n == "steamapps");
        let Ok(iter) = std::fs::read_dir(folder) else {
            scan.skipped += 1;
            continue;
        };
        let mut entries = Vec::new();
        for entry in iter {
            if scan.inspected >= ENTRY_LIMIT {
                scan.truncated = true;
                break;
            }
            scan.inspected += 1;
            match entry {
                Ok(e) => entries.push(e),
                Err(_) => scan.skipped += 1,
            }
        }
        entries.sort_by_key(|e| e.file_name());
        let mut dirs = Vec::new();
        for entry in entries {
            let Ok(kind) = entry.file_type() else {
                scan.skipped += 1;
                continue;
            };
            if kind.is_dir() {
                // Steam manifests are outside common/, compatibility prefixes and caches.
                let name = entry.file_name();
                if steamapps
                    && matches!(
                        name.to_str(),
                        Some("common" | "downloading" | "temp" | "workshop")
                    )
                {
                    continue;
                }
                if matches!(
                    name.to_str(),
                    Some("compatdata" | "shadercache" | "node_modules" | ".git")
                ) {
                    continue;
                }
                if depth < DEPTH_LIMIT {
                    dirs.push((entry.path(), depth + 1))
                } else {
                    scan.truncated = true
                }
            } else if kind.is_file() {
                if let Some(game) = read_unhashed(entry.path()) {
                    let bytes = entry.metadata().ok().map(|m| m.len()).unwrap_or(0);
                    if bytes <= 8388608 && fingerprint_bytes.saturating_add(bytes) <= 67108864 {
                        identify(&game.1);
                        fingerprint_bytes += bytes;
                    }
                    scan.games.push(game);
                    if scan.games.len() >= PERSONAL_LIMIT {
                        scan.truncated = true;
                        return scan;
                    }
                } else {
                    scan.skipped += 1;
                }
            } else {
                scan.skipped += 1;
            }
        }
        if scan.inspected >= ENTRY_LIMIT {
            break;
        }
        stack.extend(dirs.into_iter().rev());
    }
    scan
}
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
pub(super) fn read_folder(folder: std::path::PathBuf) -> Vec<(String, Personal)> {
    scan_folder(folder).games
}

impl Bluefin {
    #[cfg(target_family = "wasm")]
    pub(super) fn add_game_source(&mut self, cx: &mut Context<Self>) {
        let Some(ticket) = self.games.access.begin(true) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result=pick_game_source().await;
            let _=this.update(cx,|app,cx| {
                if !app.games.access.complete(ticket,true) {return;}
                let g=&mut app.games;
                match result {
                    Ok(value)=>{
                        let candidate=js_sys::Reflect::get(&value,&"sourceAddress".into()).ok().and_then(|v|v.as_string()).as_deref().and_then(bookmarks::address);
                        if candidate.is_none(){g.notice="Source import cancelled.".into();cx.notify();return;}
                        g.bookmarks.candidate=candidate;
                        let before=g.personal.len();
                        for pair in js_sys::Array::from(&value).iter().take(128) {
                            if let Some((name,game))=browser_game(pair) {g.add(name,game);}
                        }
                        g.notice=format!("Added {} games from this source. Existing copies kept once.",g.personal.len()-before);
                        if g.personal.len()>before && app.shelf==Shelf::Games && !g.active() {app.show_import(before);}
                    }
                    Err(_)=>g.notice="Source was cancelled or could not be read. Check its HTTPS address, sharing permissions and game manifest.".into()
                }
                cx.notify();
            });
        }).detach();
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn reload_game_source(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(address) = self.games.bookmarks.links.get(index).cloned() else {
            return;
        };
        let Some(ticket) = self.games.access.begin(true) else {
            return;
        };
        cx.spawn(async move |this,cx| {
            let result=reload_source(&address).await;
            let _=this.update(cx,|app,cx| {
                if !app.games.access.complete(ticket,true){return;}
                match result {
                    Ok(value)=>{
                        if js_sys::Reflect::get(&value,&"sourceAddress".into()).ok().and_then(|v|v.as_string()).is_none(){app.games.notice="Source refresh cancelled.".into();cx.notify();return;}
                        let before=app.games.personal.len();
                        for pair in js_sys::Array::from(&value).iter().take(128){if let Some((name,game))=browser_game(pair){app.games.add(name,game)}}
                        app.games.bookmarks.candidate=Some(address);
                        app.games.notice=format!("Refreshed source. {} new games. Existing copies kept once.",app.games.personal.len()-before);
                    }
                    Err(_)=>app.games.notice="Source was cancelled or unavailable. Check its address and sharing permissions.".into()
                }
                cx.notify();
            });
        }).detach();
    }
    /// Scan the selected folder and bounded subfolders, without launching files.
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    pub(super) fn add_game_folder(&mut self, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add game folder".into()),
        });
        let Some(ticket) = self.games.access.begin(true) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = dialog.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let candidate = folder.clone();
            let mut added = cx
                .background_executor()
                .spawn(async move { scan_folder(folder) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if !app.games.access.complete(ticket, true) {
                    return;
                }
                let g = &mut app.games;
                g.library.candidate = Some(candidate);
                g.library.refresh_candidate();
                let before = g.personal.len();
                for (name, game) in added.games.drain(..) {
                    g.add(name, game);
                }
                let count = g.personal.len() - before;
                g.notice = added.message(count);
                if g.personal.len() >= PERSONAL_LIMIT {
                    g.notice.push_str(
                        ". Library limit reached. Restart Bluefin to choose another collection.",
                    );
                }
                if count > 0 && app.shelf == Shelf::Games && !g.active() {
                    app.show_import(before);
                }
                cx.notify();
            });
        })
        .detach();
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn add_web_folder(&mut self, cx: &mut Context<Self>) {
        let Some(ticket) = self.games.access.begin(true) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(value) = pick_chip_folder().await else {
                return;
            };
            let source = js_sys::Array::from(&value);
            let capped = source.length() >= PERSONAL_LIMIT as u32;
            let games: Vec<_> = source
                .iter()
                .take(PERSONAL_LIMIT)
                .filter_map(browser_game)
                .collect();
            let _ = this.update(cx, |app, cx| {
                if !app.games.access.complete(ticket, true) {
                    return;
                }
                let g = &mut app.games;
                let before = g.personal.len();
                for (name, game) in games {
                    g.add(name, game)
                }
                let count = g.personal.len() - before;
                g.notice = if count > 0 {
                    format!("Added {count} games from this folder for this session")
                } else {
                    "No new supported games found in this folder".into()
                };
                if capped || g.personal.len() >= PERSONAL_LIMIT {
                    g.notice
                        .push_str(". Limit 5,000 games. Choose a smaller folder for more.");
                }
                if count > 0 && app.shelf == Shelf::Games && !g.active() {
                    app.show_import(before);
                }
                cx.notify();
            });
        })
        .detach();
    }
    #[cfg(not(target_os = "tvos"))]
    pub(super) fn add_games(&mut self, cx: &mut Context<Self>) {
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add games".into()),
        });
        let Some(ticket) = self.games.access.begin(true) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            let added = {
                let Ok(Ok(Some(paths))) = dialog.await else {
                    return;
                };
                cx.background_executor()
                    .spawn(async move {
                        paths
                            .into_iter()
                            .take(PERSONAL_LIMIT)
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
                    .take(PERSONAL_LIMIT)
                    .filter_map(browser_game)
                    .collect::<Vec<_>>()
            };
            let _ = this.update(cx, |app, cx| {
                if !app.games.access.complete(ticket,true) {return;}
                let g = &mut app.games;
                let before = g.personal.len();
                for (name, game) in added {
                    g.add(name, game)
                }
                let count = g.personal.len() - before;
                g.notice = if count == 0 {
                    if cfg!(target_family="wasm") {"No new games. Choose a .bluefin-level, .ch8, .nes, .gb or .gbc file. Cartridge limit 64 MiB per session."}else{"No new games. Choose a level, supported ROM or game shortcut."}.into()
                } else {
                    format!("Added {count} for this session")
                };
                if count > 0 && app.shelf == Shelf::Games && !g.active() {
                    app.show_import(before);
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
    for ext in ["gb", "GBC"] {
        assert!(matches!(
            fixture(&format!("sample.{ext}"), &[0; 32768]),
            Some((_, Personal::Handheld(_)))
        ));
    }
    for ext in [
        "rom", "sfc", "lnx", "a26", "wsc", "d64", "iso", "rvz", "gba",
    ] {
        assert!(matches!(
            fixture(&format!("game.{ext}"), b"local"),
            Some((_, Personal::Emulator(_)))
        ));
    }
    assert!(fixture("unknown.exe", b"unknown").is_none());
    assert!(fixture("bad.bluefin-level", br#"{"command":"run"}"#).is_none());
    assert!(matches!(
        fixture(
            "maze.bluefin-level",
            maker::Maker::new().encode().as_bytes()
        ),
        Some((_, Personal::Level(_)))
    ));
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
fn folder_scan_is_nested_deterministic_and_never_launches() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&root).unwrap();
    for i in 0..70 {
        std::fs::write(root.join(format!("{i:02}.ch8")), [0x12, 0]).unwrap();
    }
    std::fs::create_dir(root.join("nested")).unwrap();
    std::fs::write(root.join("nested/hidden.ch8"), [0x12, 0]).unwrap();
    let games = read_folder(root.clone());
    assert_eq!(games.len(), 71);
    assert!(games.iter().any(|(n, _)| n == "hidden"));
    assert!(games.windows(2).take(69).all(|p| p[0].0 < p[1].0));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("00.ch8"), root.join("link.ch8")).unwrap();
        assert!(read(root.join("link.ch8")).is_none());
        std::os::unix::fs::symlink(root.join("nested"), root.join("linked-folder")).unwrap();
        assert!(read_folder(root.join("linked-folder")).is_empty());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, not(any(target_family = "wasm", target_os = "tvos"))))]
#[test]
fn nested_steam_library_skips_installed_content_and_loads_manifests() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let steam = root.join("SteamLibrary/steamapps");
    std::fs::create_dir_all(steam.join("common/Game/bin")).unwrap();
    std::fs::create_dir_all(root.join("romm/roms/nes")).unwrap();
    std::fs::write(
        steam.join("appmanifest_42.acf"),
        b"\"appid\" \"42\"\n\"name\" \"Owned game\"",
    )
    .unwrap();
    std::fs::write(steam.join("common/Game/bin/resources.bin"), b"not a ROM").unwrap();
    std::fs::write(root.join("romm/roms/nes/Example.ch8"), [0x12, 0]).unwrap();
    let result = scan_folder(root.clone());
    assert_eq!(result.games.len(), 2);
    assert!(
        result
            .games
            .iter()
            .any(|(n, g)| n == "Owned game" && matches!(g, Personal::Steam(42)))
    );
    assert!(!result.truncated);
    std::fs::remove_dir_all(root).unwrap();
}
#[cfg(all(test, not(any(target_family = "wasm", target_os = "tvos"))))]
#[test]
fn nes_catalog_retains_path_and_defers_loading_until_selected() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("Local.nes");
    let mut header = [0u8; 16];
    header[..4].copy_from_slice(b"NES\x1a");
    header[4] = 1;
    std::fs::write(&path, header).unwrap();
    // The catalog reads the header. Playing still requires a complete supported cartridge.
    assert!(matches!(read(path.clone()),Some((_,Personal::Nes(p))) if p==path));
    std::fs::write(&path, b"invalid").unwrap();
    assert!(load_nes(&path).is_none());
    assert!(matches!(
        read(path.clone()),
        Some((_, Personal::Emulator(_)))
    ));
    std::fs::remove_dir_all(root).unwrap();
}
#[cfg(all(test, not(any(target_family = "wasm", target_os = "tvos"))))]
#[test]
fn library_reports_limits_and_deduplicates_repeated_imports() {
    let mut g = Games::default();
    g.add("Local".into(), Personal::Chip(vec![0x12, 0]));
    g.add("Renamed".into(), Personal::Chip(vec![0x12, 0]));
    g.add("First".into(), Personal::Steam(42));
    g.add("Same game".into(), Personal::Steam(42));
    assert_eq!(g.personal.len(), 2);
    let report = Scan {
        truncated: true,
        skipped: 2,
        ..Scan::default()
    };
    assert!(report.message(5).contains("Scan limit reached"));
    assert!(report.message(5).contains("Skipped 2"));
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).unwrap();
    let mut nested = root.clone();
    for _ in 0..14 {
        nested = nested.join("nested");
        std::fs::create_dir(&nested).unwrap();
    }
    std::fs::write(nested.join("Deep.ch8"), [0x12, 0]).unwrap();
    let report = scan_folder(root.clone());
    assert!(report.truncated);
    assert!(report.games.is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(all(test, not(any(target_family = "wasm", target_os = "tvos"))))]
#[test]
fn copied_cartridges_merge_but_different_bytes_and_systems_stay_distinct() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&root).unwrap();
    let a = root.join("First.gba");
    let b = root.join("Copied.gba");
    let c = root.join("Different.gba");
    std::fs::write(&a, [1, 2, 3]).unwrap();
    std::fs::copy(&a, &b).unwrap();
    std::fs::write(&c, [1, 2, 4]).unwrap();
    let mut games = Games::default();
    for p in [a.clone(), b, c] {
        let (title, game) = read(p).unwrap();
        games.add(title, game)
    }
    assert_eq!(games.personal.len(), 2);
    std::fs::remove_dir_all(root).unwrap();
}
