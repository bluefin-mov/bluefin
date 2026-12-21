//! Opt-in playback of selected, individually credited enclosures.
//! A listing is a snapshot, not permission to publish the next RSS item.
use super::*;
use crate::starter::{CC, entries, field, play, space_credit};
const HPR: u64 = 990000000001;
const ESO: u64 = 295471183;
pub(super) const SHOWS: &[Show] = &[
    Show {
        id: HPR,
        title: "Hacker Public Radio",
        topic: "Technology",
        publisher: "Hacker Public Radio",
        summary: "People building things, in their own voices. Selected community episodes under CC BY-SA 4.0.",
        feed: "https://hackerpublicradio.org/hpr_mp3_rss.php",
        directory: "",
        art: "",
        format: Format::Mp3,
    },
    Show {
        id: ESO,
        title: "ESOcast",
        topic: "Science & nature",
        publisher: "European Southern Observatory",
        summary: "Short films about the night sky and the tools astronomers use. Selected episodes under CC BY 4.0.",
        feed: "https://feeds.feedburner.com/ESOcast",
        directory: "",
        art: "",
        format: Format::Mp4,
    },
];
pub(super) fn records(id: u64) -> impl Iterator<Item = &'static Value> {
    let rows = match id {
        HPR => entries("hpr"),
        ESO => entries("space"),
        _ => &[],
    };
    rows.iter()
        .filter(move |r| id == HPR || field(r, "id").starts_with("eso"))
}
pub(super) fn episodes(show: &Listing) -> Result<Vec<Episode>, String> {
    let mut result = Vec::new();
    for r in records(show.id) {
        let mut tile = show.tile.clone();
        tile.parent = Some(tile.id);
        tile.id = format!("episode-{}-{}", show.id, field(r, "id"));
        tile.title = field(r, "title").to_owned();
        tile.source_title = show.tile.title.clone();
        let (mime, license) = if show.id == HPR {
            tile.credit = format!("{} · Hacker Public Radio · CC BY-SA 4.0", field(r, "by"));
            tile.source_url = field(r, "page").into();
            tile.subtitle = field(r, "by").into();
            (
                "audio/mpeg",
                "https://creativecommons.org/licenses/by-sa/4.0/",
            )
        } else {
            tile.source_url = field(r, "source").into();
            tile.credit = space_credit(r);
            tile.subtitle = "Video · ESO".into();
            ("video/mp4", CC)
        };
        tile.description = tile.credit.clone();
        play(&mut tile, field(r, "media"), mime, license, &r["links"]);
        let published = r["date"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
        result.push(Episode { tile, published });
    }
    if show.id == ESO {
        result.reverse()
    }
    if result.is_empty() {
        return Err(UNAVAILABLE.into());
    }
    Ok(result)
}
#[test]
fn only_reviewed_enclosures_play() {
    for show in SHOWS {
        let items = episodes(&show.selected()).unwrap();
        assert!(items.len() >= 15);
        for item in items {
            let url = field(&item.tile.plan, "streamUrl");
            assert!(show.allows_media(url));
            assert!(!show.allows_media(&format!("{url}x")));
            assert!(item.tile.credit.contains("CC BY"));
        }
    }
}
