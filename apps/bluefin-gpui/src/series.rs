//! Reviewed classic TV episodes, separate from films. Each record contains
//! the Internet Archive identifier and exact file, never a search result.
//! Artwork comes from each first episode's Archive thumbnails. Sherlock
//! Holmes uses the 180-second still rather than a cropped title card.
use super::{
    catalog::{Action, Availability, Shelf, Tile},
    editions::ARCHIVE,
};
use serde_json::{Value, json};
type Show<'a> = (&'a str, &'a str, &'a str, Vec<(&'a str, &'a str, &'a str)>);
#[cfg(not(all(target_family = "wasm", feature = "static-site")))]
macro_rules! covers {
    ($($i:literal),*) => { &[$(include_bytes!(concat!("../assets/series/", $i, ".jpg")).as_slice()),*] };
}
#[cfg(all(target_family = "wasm", feature = "static-site"))]
const COVERS: &[&[u8]] = &[];
#[cfg(not(all(target_family = "wasm", feature = "static-site")))]
const COVERS: &[&[u8]] = covers!(0, 1, 2, 3, 4, 5, 6, 7, 8, 9);
pub(super) fn cover(url: &str) -> Option<&'static [u8]> {
    let index = url.strip_prefix("bluefin-series:")?.parse::<usize>().ok()?;
    COVERS.get(index).copied()
}

// A reviewed show has its episode list locally. Connected folders still need
// the owning provider to resolve seasons and authorize individual episodes.
pub(super) fn direct(tile: &Tile) -> bool {
    tile.shelf == Shelf::Series
        && matches!(tile.source.as_str(), ARCHIVE | "open-shows")
        && tile.action == Action::Browse
        && tile.parent.is_none()
}

pub(super) fn playback<'a>(show: &Tile, catalog: &'a [Tile]) -> Option<&'a Tile> {
    if !direct(show) {
        return None;
    }
    let episodes: Vec<_> = catalog
        .iter()
        .filter(|ep| {
            ep.source == show.source
                && ep.shelf == show.shelf
                && ep.action == Action::Play
                && ep.parent.as_deref() == Some(&show.id)
        })
        .collect();
    let index = super::progress::continuation(&episodes).unwrap_or(0);
    episodes.get(index).copied()
}

pub(super) fn extend(items: &mut Vec<Tile>, prefs: &Availability) {
    if !prefs.source_enabled(ARCHIVE) {
        return;
    }
    let shows: Vec<Show> = serde_json::from_str(include_str!("../assets/series/catalog.json"))
        .expect("reviewed series");
    for (i, (title, genre, summary, episodes)) in shows.into_iter().enumerate() {
        let Some((_, first, _)) = episodes.first() else {
            continue;
        };
        let parent = Tile {
            source: ARCHIVE.into(),
            source_title: "Internet Archive".into(),
            source_url: format!("https://archive.org/details/{first}"),
            id: format!("series-{first}"),
            title: title.into(),
            subtitle: format!("{genre} · {} episodes", episodes.len()),
            credit: "Internet Archive · Classic TV".into(),
            description: summary.into(),
            category: genre.into(),
            preview: Some(format!("bluefin-series:{i}")),
            shelf: Shelf::Series,
            parent: None,
            action: Action::Browse,
            plan: Value::Null,
            countries: vec![],
        };
        if !prefs.permits(&parent) {
            continue;
        }
        let mut children = Vec::new();
        for (name, id, file) in episodes {
            let mut ep = parent.clone();
            ep.parent = Some(parent.id.clone());
            ep.id = format!("episode-{id}");
            ep.source_url = format!("https://archive.org/details/{id}");
            ep.title = name.into();
            ep.subtitle = title.into();
            ep.category = "Episode".into();
            ep.action = Action::Play;
            ep.plan = json!({"schema":1,"sourceId":ARCHIVE,"itemId":ep.id,"streamUrl":format!("https://archive.org/download/{id}/{file}"),"mimeType":"video/mp4","item":{"kind":"movie","sourceId":ARCHIVE,"permittedActions":["play"],"sourceUrl":ep.source_url,"attribution":ep.credit,"license":{"label":"Public domain mark","url":"https://creativecommons.org/publicdomain/mark/1.0/"},"id":ep.id,"title":name}});
            if prefs.permits(&ep) {
                children.push(ep);
            }
        }
        if !children.is_empty() {
            items.push(parent);
            items.extend(children);
        }
    }
}

#[test]
fn television_is_browsable_and_keeps_episodes_out_of_films() {
    let mut p = Availability {
        enabled: true,
        ..Default::default()
    };
    let mut rows = vec![];
    extend(&mut rows, &p);
    let shows = rows
        .iter()
        .filter(|t| t.parent.is_none())
        .collect::<Vec<_>>();
    assert_eq!(shows.len(), COVERS.len());
    let mut seen = std::collections::HashSet::new();
    for t in &rows {
        assert!(seen.insert(&t.id));
        assert_eq!(t.shelf, Shelf::Series);
        assert!(cover(t.preview.as_deref().unwrap()).is_some());
        if t.parent.is_none() {
            assert_eq!(t.action, Action::Browse);
            assert!(
                rows.iter()
                    .filter(|c| c.parent.as_ref() == Some(&t.id))
                    .count()
                    > 1
            );
        } else {
            assert_eq!(t.action, Action::Play);
            let url = t.plan["streamUrl"].as_str().unwrap();
            assert!(
                url.starts_with("https://archive.org/download/")
                    && url.ends_with(".mp4")
                    && !url.contains("..")
            );
        }
    }
    p.sources.insert(ARCHIVE.into(), false);
    let mut hidden = vec![];
    extend(&mut hidden, &p);
    assert!(hidden.is_empty());
}
