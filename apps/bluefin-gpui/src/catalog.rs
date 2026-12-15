//! Use opaque identities until the user actually chooses Play. The catalog
//! validates the selected title again, independent of the visible row order.
use bluefin_catalog::{
    free_libraries::{self as free, Request},
    public_live,
};
use serde_json::{Value, json};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    Home,
    Movies,
    Music,
    Live,
    Search,
}
pub const TABS: [(Shelf, &str); 5] = [
    (Shelf::Home, "Home"),
    (Shelf::Movies, "Movies"),
    (Shelf::Music, "Music"),
    (Shelf::Live, "Live TV"),
    (Shelf::Search, "Search"),
];
#[derive(Clone)]
pub struct Tile {
    pub id: String,
    pub title: String,
    pub credit: String,
    pub subtitle: String,
    pub shelf: Shelf,
    pub plan: Value,
}
#[derive(Default)]
pub struct Availability {
    pub movies: bool,
    pub music: bool,
    pub live: bool,
    pub hidden: Vec<String>,
}
impl Availability {
    pub fn permits(&self, t: &Tile) -> bool {
        let allowed = match t.shelf {
            Shelf::Movies => self.movies,
            Shelf::Music => self.music,
            Shelf::Live => self.live,
            _ => false,
        };
        let provider = t.plan["sourceId"].as_str().unwrap_or_default();
        allowed
            && !self.hidden.contains(&t.id)
            && !self.hidden.contains(&format!("{provider}|{}", t.id))
    }
}
pub fn load(settings: &Availability) -> Vec<Tile> {
    let mut items = vec![];
    for (source, shelf, enabled) in [
        ("blender", Shelf::Movies, settings.movies),
        ("incompetech", Shelf::Music, settings.music),
    ] {
        if !enabled {
            continue;
        }
        for record in free::reviewed_records(source).unwrap_or_default() {
            let item = &record.item;
            if !item.allowed_countries.is_empty() || record.stream_url.is_none() {
                continue;
            }
            let request = json!({"operation":"freeLibraryPlan","sourceId":source,"itemId":item.id,
                "country":"unselected","enabled":true,"freeLibrariesEnabled":true,"action":"play"});
            let Ok(req) = Request::parse(&request) else {
                continue;
            };
            let Ok(plan) = free::playback_plan(&req, &record) else {
                continue;
            };
            let tile = Tile {
                id: item.id.clone(),
                title: item.title.clone(),
                credit: item.attribution.clone(),
                subtitle: item.creator.clone(),
                shelf,
                plan: json!(plan),
            };
            if settings.permits(&tile) {
                items.push(tile);
            }
        }
    }
    if settings.live {
        for s in public_live::CHANNELS {
            let tile = Tile {
                id: s.id.into(),
                title: s.name.into(),
                credit: s.credit.into(),
                subtitle: s.description.into(),
                shelf: Shelf::Live,
                plan: Value::Null,
            };
            if settings.permits(&tile) {
                items.push(tile);
            }
        }
    }
    items
}

pub fn matches(tile: &Tile, shelf: Shelf, term: &str) -> bool {
    match shelf {
        Shelf::Home => true,
        Shelf::Search => term.split_whitespace().all(|part| {
            let needle = part.to_lowercase();
            tile.title.to_lowercase().contains(&needle)
                || tile.subtitle.to_lowercase().contains(&needle)
        }),
        _ => shelf == tile.shelf,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_reveal_removed_or_disabled_content() {
        assert!(load(&Availability::default()).is_empty());
        let settings = Availability {
            movies: true,
            hidden: vec!["blender|sample-bunny".into()],
            ..Default::default()
        };
        let a = load(&settings);
        assert!(a.iter().any(|t| t.id == "sintel"));
        assert!(
            a.iter()
                .all(|t| t.id != "sample-bunny" && t.shelf == Shelf::Movies)
        );
    }
    #[test]
    fn search_preserves_identity_and_checked_source() {
        let a = load(&Availability {
            movies: true,
            live: true,
            music: true,
            ..Default::default()
        });
        let hits: Vec<_> = a
            .iter()
            .filter(|t| matches(t, Shelf::Search, "bUnNy blender"))
            .collect();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].plan["itemId"], "sample-bunny");
        for tile in a.iter().filter(|tile| tile.shelf != Shelf::Live) {
            assert!(
                tile.plan["streamUrl"]
                    .as_str()
                    .is_some_and(|url| url.starts_with("https://"))
            );
        }
        assert_eq!(
            a.iter().filter(|t| t.shelf == Shelf::Live).count(),
            public_live::CHANNELS.len()
        );
        assert!(a.iter().any(|t| t.shelf == Shelf::Music));
        #[cfg(not(target_family = "wasm"))]
        for t in a.iter().filter(|t| t.shelf != Shelf::Live) {
            let source = bluefin_universal::public_playback::Source::library(&t.plan).unwrap();
            assert_eq!(source.title(), t.title);
        }
    }
}
