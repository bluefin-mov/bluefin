//! Device-local checkpoints. Store neither titles nor media URLs. One entry
//! per edition/episode, including the parent key for the continue shelf.
use super::{Shelf, Tile};
use std::cell::RefCell;
type Record = (String, String, u64, u64);
const MAX: usize = 128;
#[cfg(target_family = "wasm")]
const KEY: &str = "bluefin.gpui.progress.v1";
thread_local! {static SAVED:RefCell<Vec<Record>>=RefCell::new(load());}
// Only actual playback can replace a saved position. Pointer, volume and
// layout events can fire before the seek to the saved position completes.
#[cfg(any(target_family = "wasm", test))]
pub(super) fn records_position(event: &str, previous: u64, second: u64) -> bool {
    match event {
        "timeupdate" => second.abs_diff(previous) >= 5,
        "seeked" | "pause" | "ended" | "pagehide" => true,
        _ => false,
    }
}

#[test]
fn startup_events_cannot_erase_the_saved_playhead_before_metadata_arrives() {
    for event in [
        "play",
        "waiting",
        "resize",
        "volumechange",
        "loadedmetadata",
        "pointermove",
        "emptied",
    ] {
        assert!(!records_position(event, 42, 0));
    }
    assert!(records_position("seeked", 42, 43));
    assert!(records_position("pagehide", 42, 42));
    assert!(!records_position("timeupdate", 42, 43));
    assert!(records_position("timeupdate", 42, 47));
}

fn load() -> Vec<Record> {
    #[cfg(target_family = "wasm")]
    if let Some(mut items) = super::host::store()
        .ok()
        .and_then(|s| s.get_item(KEY).ok().flatten())
        .and_then(|s| serde_json::from_str::<Vec<Record>>(&s).ok())
    {
        items.retain(|(key, parent, pos, end)| {
            key.len() <= 512 && parent.len() <= 512 && *end > 0 && pos <= end
        });
        items.truncate(MAX);
        return items;
    }
    Vec::new()
}

#[derive(Clone)]
pub(super) struct Key(String, String);
impl Key {
    fn id(tile: &Tile) -> &str {
        if tile.source == "browser-files" {
            tile.plan["resumeKey"].as_str().unwrap_or(&tile.id)
        } else {
            &tile.id
        }
    }
    pub(super) fn new(tile: &Tile) -> Self {
        let prefix = format!("{}|", tile.source);
        let key = prefix.clone() + Self::id(tile);
        Self(
            key,
            tile.parent
                .as_deref()
                .map(|id| prefix + id)
                .unwrap_or_default(),
        )
    }
    pub(super) fn position(&self) -> u64 {
        SAVED.with_borrow(|items| {
            items
                .iter()
                .find(|r| r.0 == self.0 && r.2 < r.3)
                .map_or(0, |r| r.2)
        })
    }
    pub(super) fn save(&self, position: u64, total: u64) {
        if total == 0 || position > total {
            return;
        }
        SAVED.with_borrow_mut(|items| {
            if items
                .first()
                .is_some_and(|r| r.0 == self.0 && r.2 == position && r.3 == total)
            {
                return;
            }
            items.retain(|r| r.0 != self.0);
            if position > 0 && (position < total || !self.1.is_empty()) {
                items.insert(0, (self.0.clone(), self.1.clone(), position, total));
                items.truncate(MAX);
            }
            #[cfg(target_family = "wasm")]
            if let (Ok(store), Ok(text)) = (super::host::store(), serde_json::to_string(items)) {
                let _ = store.set_item(KEY, &text);
            }
        })
    }
}

// Rank is the order of the last actual checkpoint, independent of wall-clock
// changes. A finished child can still lead to a following episode.
pub(super) fn checkpoint(tile: &Tile) -> Option<(usize, bool)> {
    if matches!(tile.shelf, Shelf::Live | Shelf::Guide | Shelf::Radio) {
        return None;
    }
    SAVED.with_borrow(|items| {
        if items.is_empty() {
            return None;
        }
        let id = Key::id(tile);
        let matches = |key: &str| key.split_once('|') == Some((tile.source.as_str(), id));
        items
            .iter()
            .enumerate()
            .find(|(_, r)| matches(&r.0) || matches(&r.1))
            .map(|(rank, r)| (rank, r.2 == r.3))
    })
}

pub(super) fn fraction(tile: &Tile) -> Option<f32> {
    if matches!(tile.shelf, Shelf::Live | Shelf::Guide | Shelf::Radio) {
        return None;
    }
    SAVED.with_borrow(|items| {
        if items.is_empty() {
            return None;
        }
        let key = Key::new(tile);
        let r = items.iter().find(|r| r.0 == key.0 || r.1 == key.0)?;
        (r.2 < r.3).then_some(r.2 as f32 / r.3 as f32)
    })
}

// Preserve the original episode order. Select the saved child on entry,
// or the following installment after completion. Podcast feeds run newest first.
pub(super) fn continuation(rows: &[&Tile]) -> Option<usize> {
    let first = rows.first()?;
    let parent = format!("{}|{}", first.source, first.parent.as_ref()?);
    SAVED.with_borrow(|items| {
        let current = items.iter().find(|r| r.1 == parent)?;
        let i = rows.iter().position(|t| Key::new(t).0 == current.0)?;
        if current.2 < current.3 {
            Some(i)
        } else if first.shelf == Shelf::Podcasts {
            i.checked_sub(1)
        } else {
            (i + 1 < rows.len()).then_some(i + 1)
        }
    })
}

#[test]
fn completed_episodes_advance_without_losing_a_partial_episode() {
    let p = super::Availability {
        enabled: true,
        ..Default::default()
    };
    let mut all = vec![];
    super::series::extend(&mut all, &p);
    let list = all
        .iter()
        .filter(|t| t.parent.as_ref() == Some(&all[0].id))
        .collect::<Vec<_>>();
    let key = Key::new(list[1]);
    key.save(42, 90);
    assert_eq!(continuation(&list), Some(1));
    assert_eq!(key.position(), 42);
    assert!(fraction(&all[0]).is_some());
    key.save(90, 90);
    assert_eq!(key.position(), 0);
    assert_eq!(continuation(&list), Some(2));
    key.save(0, 90);
    assert!(fraction(&all[0]).is_none());
}

#[cfg(target_family = "wasm")]
const STARS: &str = "bluefin.gpui.favoriteSongs";
thread_local! {static FAVORITES:RefCell<Vec<String>>=RefCell::new(favorites());}
fn favorites() -> Vec<String> {
    #[cfg(target_family = "wasm")]
    if let Some(ids) = super::host::store()
        .ok()
        .and_then(|s| s.get_item(STARS).ok().flatten())
        .and_then(|v| serde_json::from_str(&v).ok())
    {
        return ids;
    }
    Vec::new()
}
pub(super) fn is_favorite(tile: &Tile) -> bool {
    FAVORITES.with_borrow(|ids| ids.contains(&Key::new(tile).0))
}
pub(super) fn toggle_favorite(tile: &Tile) -> Result<bool, ()> {
    let id = Key::new(tile).0;
    FAVORITES.with_borrow_mut(|ids| {
        let mut next = ids.clone();
        let selected = !ids.contains(&id);
        if selected {
            next.push(id);
        } else {
            next.retain(|k| k != &id);
        }
        #[cfg(target_family = "wasm")]
        super::host::store()
            .map_err(|_| ())?
            .set_item(STARS, &serde_json::to_string(&next).map_err(|_| ())?)
            .map_err(|_| ())?;
        *ids = next;
        Ok(selected)
    })
}

pub(super) fn recent<'a>(rows: &[&'a Tile]) -> Vec<&'a Tile> {
    SAVED.with_borrow(|items| {
        if items.is_empty() {
            return Vec::new();
        }
        let mut entries = Vec::new();
        for t in rows.iter().copied().filter(|t| t.parent.is_none()) {
            let key = Key::new(t);
            if let Some(rank) = items.iter().position(|r| r.0 == key.0 || r.1 == key.0) {
                entries.push((rank, t));
            }
        }
        entries.sort_by_key(|(rank, _)| *rank);
        entries.into_iter().map(|(_, tile)| tile).take(12).collect()
    })
}

#[test]
fn local_handles_are_transient_and_duplicate_names_do_not_own_resume_state() {
    let mut rows = Vec::new();
    super::series::extend(
        &mut rows,
        &super::Availability {
            enabled: true,
            ..Default::default()
        },
    );
    let mut item = rows[1].clone();
    item.source = "browser-files".into();
    item.parent = None;
    item.plan = serde_json::json!({"resumeKey":"sample-one"});
    let first = Key::new(&item);
    first.save(5, 60);
    item.id = "different-handle".into();
    assert_eq!(Key::new(&item).position(), 5);
    item.plan["resumeKey"] = "sample-two".into();
    assert_eq!(Key::new(&item).position(), 0);
    first.save(60, 60);
    assert_eq!(first.position(), 0);
}
