//! Private recording references. A saved ID only selects candidates. Library
//! playback still needs a newly issued Item, local playback a live file grant.
use super::{Bluefin, Tile, attached, instance, music_library::Lane, music_policy, shuffle};
use bluefin_universal::protocol::Session;
use std::{cell::RefCell, collections::BTreeMap};
use uuid::Uuid;

const MAX_STARS: usize = 3000;
const MAX_RECENT: usize = 128;
const MAX_BYTES: usize = 512 * 1024;
const FILES: &str = "browser-files";
type Stars = BTreeMap<String, BTreeMap<String, bool>>;
type Plays = BTreeMap<String, BTreeMap<String, i64>>;
#[derive(Default)]
struct Collection {
    stars: Stars,
    plays: Plays,
}

fn digest(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|c| c.is_ascii_hexdigit())
}

fn valid(scope: &str, id: &str) -> bool {
    let uuid = || Uuid::parse_str(id).is_ok_and(|v| !v.is_nil() && v.to_string() == id);
    match scope {
        FILES => digest(id) || uuid(),
        "ccmixter" | "incompetech" => {
            (1..=160).contains(&id.len())
                && id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        }
        _ => digest(scope) && uuid(),
    }
}

fn recording(tile: &Tile) -> Option<(&str, &str)> {
    let pair = match tile.source.as_str() {
        instance::LIBRARY | instance::DEVICE => {
            (tile.plan["musicScope"].as_str()?, tile.id.as_str())
        }
        FILES => (FILES, tile.plan["resumeKey"].as_str()?),
        "ccmixter" | "incompetech" => (tile.source.as_str(), tile.id.as_str()),
        _ => return None,
    };
    Some(pair)
}

impl Collection {
    fn decode(data: &str) -> Result<Self, ()> {
        if data.len() > MAX_BYTES {
            return Err(());
        }
        let (stars, plays): (Stars, Plays) = serde_json::from_str(data).map_err(|_| ())?;
        if stars.values().map(BTreeMap::len).sum::<usize>() > MAX_STARS
            || plays.values().map(BTreeMap::len).sum::<usize>() > MAX_RECENT
            || stars
                .iter()
                .any(|(s, ids)| ids.is_empty() || ids.keys().any(|id| !valid(s, id)))
            || plays.iter().any(|(s, ids)| {
                ids.is_empty() || ids.iter().any(|(id, time)| !valid(s, id) || *time <= 0)
            })
        {
            return Err(());
        }
        Ok(Self { stars, plays })
    }

    #[cfg(any(target_family = "wasm", test))]
    fn legacy(data: &str) -> Self {
        let mut saved = Self::default();
        // Older library keys ("bluefin-library|id") have no account or server.
        // Never assign them to whichever viewer happens to be signed in now.
        if data.len() <= MAX_BYTES
            && let Ok(ids) = serde_json::from_str::<Vec<String>>(data)
        {
            for key in ids.into_iter().take(MAX_STARS) {
                if let Some((s @ (FILES | "ccmixter" | "incompetech"), id)) = key.split_once('|')
                    && valid(s, id)
                {
                    saved
                        .stars
                        .entry(s.into())
                        .or_default()
                        .insert(id.into(), true);
                }
            }
        }
        saved
    }

    fn favorite(&self, tile: &Tile) -> Option<bool> {
        let (scope, id) = recording(tile)?;
        self.stars.get(scope)?.get(id).copied()
    }

    fn played(&self, tile: &Tile) -> Option<i64> {
        let (s, id) = recording(tile)?;
        self.plays.get(s)?.get(id).copied()
    }

    fn change(
        &mut self,
        tile: &Tile,
        time: Option<i64>,
        save: impl FnOnce(&str) -> Result<(), ()>,
    ) -> Result<(), ()> {
        let (scope, id) = recording(tile).filter(|(s, id)| valid(s, id)).ok_or(())?;
        if let Some(at) = time {
            let mut plays = self.plays.clone();
            plays.entry(scope.into()).or_default().insert(id.into(), at);
            if plays.values().map(BTreeMap::len).sum::<usize>() > MAX_RECENT {
                let (s, id, _) = plays
                    .iter()
                    .flat_map(|(s, ids)| ids.iter().map(move |(id, at)| (s, id, at)))
                    .min_by_key(|(_, _, at)| *at)
                    .unwrap();
                let s = s.clone();
                let id = id.clone();
                let ids = plays.get_mut(&s).unwrap();
                ids.remove(&id);
                if ids.is_empty() {
                    plays.remove(&s);
                }
            }
            save(&serde_json::to_string(&(&self.stars, &plays)).map_err(|_| ())?)?;
            self.plays = plays;
        } else {
            let mut stars = self.stars.clone();
            let ids = stars.entry(scope.into()).or_default();
            let provider = tile.plan["favorite"].as_bool();
            if let Some(selected) = music_policy::next_favorite(self.favorite(tile), provider) {
                ids.insert(id.into(), selected);
            } else {
                ids.remove(id);
            }
            if ids.is_empty() {
                stars.remove(scope);
            }
            if stars.values().map(BTreeMap::len).sum::<usize>() > MAX_STARS {
                return Err(());
            }
            save(&serde_json::to_string(&(&stars, &self.plays)).map_err(|_| ())?)?;
            self.stars = stars;
        }
        Ok(())
    }

    fn candidates(&self, scope: &str, lane: Lane) -> Vec<Uuid> {
        match lane {
            Lane::Favorites => self
                .stars
                .get(scope)
                .into_iter()
                .flatten()
                .filter(|(_, active)| **active)
                .filter_map(|(id, _)| id.parse().ok())
                .collect(),
            Lane::Recent => {
                let mut played: Vec<_> = self.plays.get(scope).into_iter().flatten().collect();
                played.sort_by_key(|(_, at)| std::cmp::Reverse(**at));
                played
                    .into_iter()
                    .filter_map(|(id, _)| id.parse().ok())
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(target_family = "wasm")]
mod storage {
    use super::Collection;
    const KEY: &str = "bluefin.gpui.music.v2";
    pub fn load() -> Result<Collection, ()> {
        let store = crate::host::store().map_err(|_| ())?;
        if let Some(data) = store.get_item(KEY).map_err(|_| ())? {
            return Collection::decode(&data);
        }
        let old = store
            .get_item("bluefin.gpui.favoriteSongs")
            .map_err(|_| ())?;
        Ok(Collection::legacy(old.as_deref().unwrap_or("")))
    }
    pub fn save(data: &str) -> Result<(), ()> {
        crate::host::store()
            .map_err(|_| ())?
            .set_item(KEY, data)
            .map_err(|_| ())
    }
}

#[cfg(not(target_family = "wasm"))]
mod storage {
    use super::{Collection, MAX_BYTES};
    use std::{
        fs,
        io::{Read, Write},
        path::Path,
    };

    #[cfg(not(test))]
    fn file() -> Result<std::path::PathBuf, ()> {
        use std::{env::var_os, path::PathBuf};
        #[cfg(target_os = "windows")]
        let dir = var_os("LOCALAPPDATA").map(PathBuf::from);
        #[cfg(target_os = "macos")]
        let dir = var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let dir = var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
        Ok(dir
            .filter(|p| p.is_absolute())
            .ok_or(())?
            .join("Bluefin/music-v2.json"))
    }

    pub(super) fn read(path: &Path) -> Result<Collection, ()> {
        let file = match fs::File::open(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Collection::default()),
            Ok(file) => file,
            Err(_) => return Err(()),
        };
        let mut text = String::new();
        file.take(MAX_BYTES as u64 + 1)
            .read_to_string(&mut text)
            .map_err(|_| ())?;
        Collection::decode(&text)
    }

    pub(super) fn write(path: &Path, data: &str) -> std::io::Result<()> {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".music-{}.tmp", uuid::Uuid::new_v4()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        let result = (|| {
            file.write_all(data.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }

    pub fn load() -> Result<Collection, ()> {
        #[cfg(not(test))]
        {
            read(&file()?)
        }
        #[cfg(test)]
        {
            Ok(Collection::default())
        }
    }
    pub fn save(data: &str) -> Result<(), ()> {
        #[cfg(not(test))]
        {
            write(&file()?, data).map_err(|_| ())
        }
        #[cfg(test)]
        {
            Collection::decode(data).map(|_| ())
        }
    }
}

thread_local! {
    static SAVED: RefCell<Result<Collection, ()>> = RefCell::new(storage::load());
}

pub(super) fn candidates(session: &Session, lane: Lane) -> Vec<Uuid> {
    let Some(scope) = session.music_scope() else {
        return vec![];
    };
    SAVED.with_borrow(|state| {
        state
            .as_ref()
            .map(|s| s.candidates(&scope, lane))
            .unwrap_or_default()
    })
}

pub(super) fn favorite(tile: &Tile) -> bool {
    let local = SAVED.with_borrow(|state| state.as_ref().ok()?.favorite(tile));
    music_policy::favorite_visible(shuffle::song(tile), local, tile.plan["favorite"].as_bool())
}

fn played(tile: &Tile) -> Option<i64> {
    let local = SAVED.with_borrow(|state| state.as_ref().ok()?.played(tile));
    local.max(tile.plan["playedAt"].as_i64())
}

fn save(tile: &Tile, time: Option<i64>) -> Result<(), ()> {
    SAVED.with_borrow_mut(|state| {
        state.as_mut().map_err(|_| ())?.change(tile, time, |data| {
            if data.len() > MAX_BYTES {
                return Err(());
            }
            storage::save(data)
        })
    })
}

impl Bluefin {
    pub(super) fn filter_music_lane(&self, rows: &mut Vec<&Tile>) {
        let lane = self.music_lane;
        // Library can receive tracks when a provider has no album index.
        let include_tracks = lane == Lane::Albums
            && self.query.is_empty()
            && matches!(self.music_page, super::music_library::Page::Library | super::music_library::Page::Discover);
        rows.retain(|t| lane.accepts(t) || (include_tracks && Lane::Songs.accepts(t)));
        if !matches!(lane, Lane::Favorites | Lane::Recent) {
            return;
        }
        let library = self.library.session.as_ref().and_then(Session::music_scope);
        let device = self
            .on_device
            .session
            .as_ref()
            .and_then(Session::music_scope);
        rows.retain(|t| {
            let scope = t.plan["musicScope"].as_str();
            let granted = match t.source.as_str() {
                instance::LIBRARY => library.is_some() && library.as_deref() == scope,
                instance::DEVICE => device.is_some() && device.as_deref() == scope,
                attached::SOURCE => self.attached.connected,
                FILES => true,
                _ => self.preferences.permits(t),
            };
            granted
                && if lane == Lane::Favorites {
                    favorite(t)
                } else {
                    played(t).is_some()
                }
        });
        if lane == Lane::Recent {
            rows.sort_by_cached_key(|t| std::cmp::Reverse(played(t)));
        }
    }

    fn granted_song(&self, tile: &Tile, player: Option<&instance::Player>) -> bool {
        if !shuffle::song(tile) {
            return false;
        }
        let owner = match tile.source.as_str() {
            instance::LIBRARY => &self.library,
            instance::DEVICE => &self.on_device,
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            FILES => {
                return self
                    .files
                    .rows
                    .iter()
                    .any(|r| r.id == tile.id && r.plan == tile.plan);
            }
            _ => {
                return self.preferences.permits(tile)
                    && self.items.iter().any(|r| {
                        r.source == tile.source && r.id == tile.id && r.plan == tile.plan
                    });
            }
        };
        let Some(session) = &owner.session else {
            return false;
        };
        if let Some(player) = player {
            // A docked selection may have outlived its browse page. Its
            // decoder must still own the exact account and negotiated item.
            let instance::Player::Library(service, active) = player else {
                return false;
            };
            let status = service.snapshot();
            !status.revoked
                && session.base == active.base
                && session.user == active.user
                && session.token == active.token
                && session
                    .music_scope()
                    .is_some_and(|s| tile.plan["musicScope"] == s)
                && status
                    .plan
                    .as_ref()
                    .is_some_and(|p| p.item.kind == "Audio" && tile.id.parse() == Ok(p.item.id))
        } else {
            owner.grants_song(tile)
        }
    }

    pub(super) fn toggle_song_favorite(&mut self, tile: &Tile) -> Result<bool, ()> {
        if tile.source == attached::SOURCE {
            return self.attached.toggle_song_favorite(tile);
        }
        if !self.granted_song(tile, None) {
            return Err(());
        }
        save(tile, None)?;
        Ok(favorite(tile))
    }

    pub(super) fn toggle_music_favorite(&self) -> Result<bool, ()> {
        let tile = self.playing.as_ref().ok_or(())?;
        if !self.granted_song(tile, Some(self.player.as_ref().ok_or(())?)) {
            return Err(());
        }
        save(tile, None)?;
        Ok(favorite(tile))
    }

    pub(super) fn remember_music_play(&self, player: &instance::Player, tile: &Tile) {
        if self.granted_song(tile, Some(player)) {
            let _ = save(tile, Some(chrono::Utc::now().timestamp_millis()));
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use crate::Shelf;
    use bluefin_universal::protocol::Item;
    use std::fs;

    fn song() -> Tile {
        let mut library = instance::Library::default();
        library.session = Some(Session {
            user: Uuid::from_u128(1),
            token: "fixture-token".into(),
            base: "https://fixture.invalid/".parse().unwrap(),
        });
        library
            .retain_match(
                Item {
                    name: "Fixture title".into(),
                    kind: "Audio".into(),
                    id: Uuid::from_u128(2),
                    ..Default::default()
                },
                Shelf::Music,
            )
            .unwrap()
    }

    #[test]
    fn music_file_reloads_private_ids_and_negative_provider_overrides() {
        let dir = std::env::temp_dir().join(format!("music-test-{}", Uuid::new_v4()));
        let path = dir.join("saved.json");
        let persist = |data: &str| storage::write(&path, data).map_err(|_| ());
        let mut tile = song();
        let scope = tile.plan["musicScope"].as_str().unwrap().to_owned();
        let mut saved = storage::read(&path).unwrap();
        saved.change(&tile, None, persist).unwrap();
        saved.change(&tile, Some(12), persist).unwrap();
        let data = fs::read_to_string(&path).unwrap();
        assert!(!data.to_lowercase().contains("fixture"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let mut loaded = storage::read(&path).unwrap();
        for lane in [Lane::Favorites, Lane::Recent] {
            assert_eq!(loaded.candidates(&scope, lane), [Uuid::from_u128(2)]);
            assert!(loaded.candidates(&"a".repeat(64), lane).is_empty());
        }
        tile.plan["favorite"] = true.into();
        assert!(loaded.change(&tile, None, |_| Err(())).is_err());
        assert_eq!(loaded.favorite(&tile), Some(true));
        loaded.change(&tile, None, persist).unwrap();
        let hidden = storage::read(&path).unwrap();
        assert_eq!(hidden.favorite(&tile), Some(false));
        assert_eq!(hidden.played(&tile), Some(12));
        assert!(hidden.candidates(&scope, Lane::Favorites).is_empty());
        fs::write(&path, vec![b' '; MAX_BYTES + 1]).unwrap();
        assert!(storage::read(&path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn music_legacy_binds_only_local_file_grants_and_bounded_history_evicts_oldest() {
        let mut tile = song();
        let digest = "b".repeat(64);
        let legacy = serde_json::json!([
            format!("bluefin-library|{}", tile.id),
            format!("browser-files|{digest}"),
            "browser-files|wrong"
        ]);
        let mut saved = Collection::legacy(&legacy.to_string());
        assert_eq!(saved.favorite(&tile), None);
        assert_eq!(saved.stars.len(), 1);
        tile.source = FILES.into();
        tile.plan["resumeKey"] = digest.into();
        assert_eq!(saved.favorite(&tile), Some(true));
        tile.id = Uuid::new_v4().to_string();
        assert_eq!(saved.favorite(&tile), Some(true));
        for i in 1..=MAX_RECENT + 1 {
            tile.plan["resumeKey"] = Uuid::from_u128(i as u128).to_string().into();
            saved.change(&tile, Some(i as i64), |_| Ok(())).unwrap();
        }
        let recent = saved.candidates(FILES, Lane::Recent);
        assert_eq!(recent.len(), MAX_RECENT);
        assert_eq!(recent.last(), Some(&Uuid::from_u128(2)));
        assert_eq!(
            recent.first(),
            Some(&Uuid::from_u128(MAX_RECENT as u128 + 1))
        );
    }
}
