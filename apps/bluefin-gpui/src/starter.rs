//! A finite public website selection. No feed, search result or saved URL can
//! add titles, replace a stream or acquire download/recording permissions.
use crate::catalog::{Action, Availability, Shelf, Tile};
use serde_json::{Value, json};
use std::sync::LazyLock;

static MEDIA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/open-media.json")).expect("reviewed titles")
});
pub(super) fn entries(key: &str) -> &'static [Value] {
    MEDIA[key].as_array().expect("known collection")
}
pub(super) fn field<'a>(record: &'a Value, key: &str) -> &'a str {
    record[key].as_str().expect("reviewed field")
}

pub(super) fn book(id: &str) -> Option<&'static str> {
    let key = id.strip_prefix("text-")?;
    entries("books")
        .iter()
        .find(|row| row["id"] == key)?
        .get("text")?
        .as_str()
}

pub(super) fn program(id: &str) -> Option<&'static str> {
    match id {
        "indie-tv" => Some("https://tv.theindiebeat.fm/hls/stream.m3u8"),
        "indie-live" => Some("https://live.theindiebeat.fm/hls/stream.m3u8"),
        "retro-tv" => Some("https://live.retrostrange.com/hls/stream.m3u8"),
        _ => None,
    }
}

fn tile(
    shelf: Shelf,
    source: &str,
    id: &str,
    title: &str,
    publisher: &str,
    url: &str,
    category: &str,
) -> Tile {
    Tile {
        shelf,
        id: id.into(),
        source: source.into(),
        source_title: publisher.into(),
        source_url: url.into(),
        title: title.into(),
        subtitle: publisher.into(),
        category: category.into(),
        preview: None,
        description: String::new(),
        credit: publisher.into(),
        action: Action::Open,
        plan: Value::Null,
        parent: None,
        countries: vec![],
    }
}
pub(super) fn play(t: &mut Tile, url: &str, mime: &str, license: &str, links: &Value) {
    t.action = Action::Play;
    t.plan = json!({"schema":1,"sourceId":t.source,"itemId":t.id,"streamUrl":url,"mimeType":mime,"creditLinks":links,
        "item":{"sourceId":t.source,"id":t.id,"title":t.title,"kind":if mime.starts_with("audio"){"audio"}else{"movie"},
            "sourceUrl":t.source_url,"permittedActions":["play"],"attribution":t.credit,"license":{"url":license}}});
}
pub(super) const CC: &str = "https://creativecommons.org/licenses/by/4.0/";
pub(super) fn space_credit(r: &Value) -> String {
    let source = if field(r, "id").starts_with("hub") {
        "ESA/Hubble"
    } else {
        "ESO"
    };
    format!("{source} · CC BY 4.0\n{}", field(r, "credit"))
}

pub(super) fn extend(items: &mut Vec<Tile>, p: &Availability) {
    if !p.enabled {
        return;
    }
    let mut add = |t: Tile| {
        if p.permits(&t) {
            items.push(t)
        }
    };
    if p.source_enabled("stories") {
        for r in entries("books") {
            let id = field(r, "id");
            let url = format!("https://www.storybookscanada.ca/stories/en/{id}/");
            let mut t = tile(
                Shelf::Books,
                "stories",
                &format!("text-{id}"),
                field(r, "title"),
                "Storybooks Canada",
                &url,
                "Children’s stories",
            );
            t.action = Action::Read;
            t.subtitle = field(r, "by").into();
            t.credit = format!("{}\n{}", field(r, "credit"), field(r, "license"));
            t.description = format!("{} · Text edition without illustrations", field(r, "by"));
            add(t.clone());
            t.shelf = Shelf::Audiobooks;
            t.id = format!("audio-{id}");
            t.subtitle = format!("Read by {}", field(r, "voice"));
            t.description = format!("{} · {}", field(r, "by"), t.subtitle);
            play(
                &mut t,
                field(r, "media"),
                "audio/mpeg",
                field(r, "license"),
                &Value::Null,
            );
            add(t);
        }
    }
    if p.source_enabled("open-shows") {
        for (prefix, title, publisher, url) in [
            (
                "hub",
                "Hubblecast",
                "ESA/Hubble",
                "https://esahubble.org/videos/",
            ),
            (
                "eso",
                "ESO News",
                "European Southern Observatory",
                "https://www.eso.org/public/videos/",
            ),
        ] {
            let mut parent = tile(
                Shelf::Series,
                "open-shows",
                prefix,
                title,
                publisher,
                url,
                "Science",
            );
            if !p.permits(&parent) {
                continue;
            }
            let mut children = Vec::new();
            for r in entries("space")
                .iter()
                .rev()
                .filter(|r| field(r, "id").starts_with(prefix))
            {
                let mut child = tile(
                    Shelf::Series,
                    "open-shows",
                    field(r, "id"),
                    field(r, "title"),
                    publisher,
                    field(r, "source"),
                    "Episode",
                );
                if !p.permits(&child) {
                    continue;
                }
                child.parent = Some(parent.id.clone());
                child.credit = space_credit(r);
                child.subtitle = title.into();
                child.description = child.credit.clone();
                play(&mut child, field(r, "media"), "video/mp4", CC, &r["links"]);
                children.push(child);
            }
            if !children.is_empty() {
                parent.action = Action::Browse;
                parent.subtitle = format!("Science · {} episodes", children.len());
                parent.description = format!(
                    "Space discoveries from {publisher}. Unedited video reports with original credits."
                );
                add(parent);
                for t in children {
                    add(t)
                }
            }
        }
    }
    if p.source_enabled("open-films") {
        let mut t = tile(
            Shelf::Movies,
            "open-films",
            "tears-of-steel",
            "Tears of Steel",
            "Blender Foundation",
            "https://mango.blender.org/about/",
            "Films",
        );
        t.description =
            "In a future Amsterdam, a team tries to rewrite a memory and stop a robot invasion."
                .into();
        t.credit = "Tears of Steel · Blender Foundation and the Mango team · CC BY 3.0".into();
        play(
            &mut t,
            "https://download.blender.org/demo/movies/ToS/tears_of_steel_720p.mov",
            "video/quicktime",
            "https://creativecommons.org/licenses/by/3.0/",
            &Value::Null,
        );
        add(t);
    }
    if !p.live || !p.source_enabled("broadcasters") {
        return;
    }
    for (id, name, page, label) in [
        (
            "indie-tv",
            "The Indie Beat TV",
            "https://tv.theindiebeat.fm/",
            "Independent music videos and animation",
        ),
        (
            "indie-live",
            "The Indie Beat Live",
            "https://live.theindiebeat.fm/",
            "Live sessions and concerts when on air",
        ),
        (
            "retro-tv",
            "RetroStrange TV",
            "https://live.retrostrange.com/",
            "Classic films and shorts",
        ),
        (
            "nasa-live",
            "NASA Live",
            "https://www.nasa.gov/live/",
            "Open NASA’s live player",
        ),
        (
            "ebs",
            "Europe by Satellite",
            "https://audiovisual.ec.europa.eu/en/ebs/live/1",
            "Open the European Commission player",
        ),
        (
            "ebs-plus",
            "Europe by Satellite +",
            "https://audiovisual.ec.europa.eu/en/ebs/live/2",
            "Open the European Commission player",
        ),
        (
            "dw",
            "DW News",
            "https://www.dw.com/en/live-tv/s-100825",
            "Open DW’s live player",
        ),
        (
            "fr24",
            "France 24",
            "https://www.france24.com/en/live",
            "Open France 24’s live player",
        ),
    ] {
        if id == "retro-tv" && p.country != "US" {
            continue;
        }
        let mut t = tile(
            Shelf::Live,
            "broadcasters",
            id,
            name,
            name,
            page,
            "Television",
        );
        t.description = label.into();
        if let Some(stream) = program(id) {
            t.subtitle = label.into();
            play(
                &mut t,
                stream,
                "application/vnd.apple.mpegurl",
                page,
                &Value::Null,
            );
        } else {
            t.title.push_str(" ↗");
            t.subtitle = label.into();
        }
        add(t);
    }
    for r in entries("radio") {
        let name = field(r, "title");
        let page = "https://theindiebeat.fm/";
        let stream = field(r, "media");
        let station = stream.split('/').nth(4).unwrap();
        let mut t = tile(
            Shelf::Radio,
            "broadcasters",
            &format!("station-{station}"),
            name.trim_start_matches("The Indie Beat Radio - "),
            "The Indie Beat",
            page,
            "Independent radio",
        );
        t.description = "Listen live from the station.".into();
        play(&mut t, stream, "audio/mpeg", page, &Value::Null);
        add(t);
    }
    for (id, name, url) in [
        ("paradise", "Radio Paradise", "https://radioparadise.com/"),
        ("somafm", "SomaFM", "https://somafm.com/"),
        (
            "bbc-world",
            "BBC World Service",
            "https://www.bbc.co.uk/sounds/play/live:bbc_world_service",
        ),
    ] {
        add(tile(
            Shelf::Radio,
            "broadcasters",
            id,
            &format!("{name} ↗"),
            "Listen on the station website",
            url,
            "Station websites",
        ));
    }
}

#[test]
fn reviewed_catalog_is_scoped_and_playback_only() {
    let mut p = crate::catalog::browser_preferences(None, None, None).unwrap();
    let mut tiles = vec![];
    extend(&mut tiles, &p);
    let mut ids = std::collections::HashSet::new();
    for t in &tiles {
        assert!(ids.insert((t.source.clone(), t.id.clone())));
        if t.action == Action::Play {
            assert!(field(&t.plan, "streamUrl").starts_with("https://"));
            assert_eq!(t.plan["item"]["permittedActions"], json!(["play"]));
            assert!(p.download(t).is_none());
        }
    }
    let count = |s| {
        tiles
            .iter()
            .filter(|t| t.shelf == s && t.action == Action::Play)
            .count()
    };
    assert_eq!(count(Shelf::Live), 2);
    assert_eq!(count(Shelf::Series), 43);
    assert_eq!(count(Shelf::Radio), 10);
    assert_eq!(count(Shelf::Audiobooks), 29);
    assert_eq!(tiles.iter().filter(|t| book(&t.id).is_some()).count(), 29);
    p.country = "US".into();
    tiles.clear();
    extend(&mut tiles, &p);
    assert!(tiles.iter().any(|t| t.id == "retro-tv"));
    p.live = false;
    p.sources.insert("stories".into(), false);
    tiles.clear();
    extend(&mut tiles, &p);
    assert!(
        tiles
            .iter()
            .all(|t| !matches!(t.source.as_str(), "stories" | "broadcasters"))
    );
    p.enabled = false;
    tiles.clear();
    extend(&mut tiles, &p);
    assert!(tiles.is_empty());
}
