use super::catalog::{Availability, RoomMode, Shelf, Tile};
#[cfg(target_os = "tvos")]
use super::television::{load_preferences, save_preferences};
#[cfg(not(target_os = "tvos"))]
use bluefin_universal::{public_playback::Service, service::Command};
use bluefin_universal::{public_playback::Source, public_preferences::Preferences};
#[cfg(not(target_os = "tvos"))]
fn load_preferences() -> Result<Preferences, String> {
    Preferences::load()
}
#[cfg(not(target_os = "tvos"))]
fn save_preferences(prefs: &Preferences) -> Result<(), String> {
    prefs.save()
}

pub fn preferences() -> Result<Availability, String> {
    let p = load_preferences()?;
    Ok(Availability {
        enabled: p.enabled,
        live: p.free_tv,
        directory: p.tv_directory,
        region: p.tv_country,
        country: p.country,
        sources: p.sources,
        hidden: p.removed.into_iter().collect(),
        order: p.tab_order,
        favorites: p.public_channel_favorites,
        podcast_follows: p.gpui_podcast_follows,
        glass: p.gpui_glass.unwrap_or(true),
        rooms: RoomMode::parse(p.gpui_rooms.as_deref()),
        skip_holidays: p.gpui_skip_holidays.unwrap_or(false),
        // Apple TV always uses the sidebar, including profiles that previously
        // selected the top bar. Leave the stored desktop preference intact.
        top_bar: !cfg!(target_os = "tvos")
            && p.gpui_top_bar
                .unwrap_or_else(|| std::env::args().any(|a| a == "--television")),
    })
}
pub fn save_sources(
    enabled: bool,
    live: bool,
    country: &str,
    sources: &std::collections::BTreeMap<String, bool>,
) -> Result<(), String> {
    let mut p = load_preferences()?;
    p.enabled = enabled;
    p.free_tv = live;
    p.country = country.into();
    p.sources = sources.clone();
    save_preferences(&p)
}
pub fn shelf_layout() -> Vec<String> {
    load_preferences()
        .map(|p| p.gpui_shelves)
        .unwrap_or_default()
}
pub fn save_shelves(order: &[String]) -> Result<(), String> {
    let mut p = load_preferences()?;
    p.gpui_shelves = order.to_vec();
    save_preferences(&p)
}
pub fn save_order(order: &[String]) -> Result<(), String> {
    let mut p = load_preferences()?;
    p.tab_order = order.to_vec();
    save_preferences(&p)
}
pub type Pending = super::instance::Job<serde_json::Value>;
pub fn read_book(item: &Tile) -> Result<Pending, String> {
    let input = preferences()?.book_request(item)?;
    if input["operation"] == "freeLibraryBrowse" {
        return edition(input);
    }
    Ok(super::instance::run(async move {
        if input["operation"] == "freeLibraryResource" {
            bluefin_catalog::public_resources_http::PublicResourceClient::new()
                .read(&input)
                .await
        } else {
            bluefin_catalog::free_books_http::FreeBookClient::new()
                .read(&input)
                .await
        }
        .map_err(str::to_owned)
    }))
}

#[cfg(not(target_os = "tvos"))]
pub struct Player(pub(super) Service);
#[cfg(target_os = "tvos")]
pub struct Player;
impl Player {
    pub fn new(item: &Tile) -> Result<Self, String> {
        let source = if item.source == "iptv-org" {
            Source::directory(&item.plan)
        } else if item.shelf == Shelf::Live {
            Source::live(&item.id)
        } else {
            Source::library(&item.plan)
        };
        #[cfg(target_os = "tvos")]
        {
            let source = source.map_err(|e| e.to_string())?;
            super::television::play(
                source.public_stream().ok_or("No public stream available")?,
                item.shelf == Shelf::Movies,
                &item.title,
            )?;
            Ok(Self)
        }
        #[cfg(not(target_os = "tvos"))]
        source
            .and_then(|src| Service::start(src, None))
            .map(Self)
            .map_err(|e| e.to_string())
    }
}
#[cfg(target_os = "tvos")]
impl Player {
    // AVKit owns input and rendering until it dismisses the presentation.
    pub fn toggle(&self) {}
    pub fn state(&self) -> (bool, bool, String) {
        (true, false, String::new())
    }
    pub fn frame(&self) -> Option<image::RgbaImage> {
        None
    }
}
#[cfg(not(target_os = "tvos"))]
impl Player {
    pub fn toggle(&self) {
        self.0.send(Command::Pause(!self.0.snapshot().paused))
    }
    pub fn state(&self) -> (bool, bool, String) {
        let s = self.0.snapshot();
        (s.paused, s.finished, s.message)
    }
    pub fn frame(&self) -> Option<image::RgbaImage> {
        let frame = self.0.frame()?;
        image::RgbaImage::from_raw(
            frame.size[0].try_into().ok()?,
            frame.size[1].try_into().ok()?,
            frame.rgba,
        )
    }
}
pub fn guide() -> Result<Pending, String> {
    if !preferences()?.live {
        return Err("Enable free live TV & radio in Sources to load schedules.".into());
    }
    Ok(super::instance::run(async move {
        let input = serde_json::json!({"operation":"publicLiveGuide","channelIds":["public-live-ebs","public-live-ebsplus"]});
        bluefin_catalog::public_live_guide_http::dispatch(&input)
            .await
            .map_err(str::to_owned)
    }))
}

pub fn edition(input: serde_json::Value) -> Result<Pending, String> {
    use bluefin_catalog::{archive_cover, free_libraries_http::FreeLibraryClient};
    Ok(super::instance::run(async move {
        if input["operation"] == "freeLibraryCover" {
            archive_cover::fetch(&input).await.map_err(str::to_owned)
        } else {
            let client = FreeLibraryClient::new().map_err(|_| "The publisher is unavailable.")?;
            client.dispatch(&input).await.map_err(str::to_owned)
        }
    }))
}

pub fn save_podcast_follows(shows: &std::collections::BTreeSet<String>) -> Result<(), String> {
    let mut prefs = load_preferences()?;
    prefs.gpui_podcast_follows = shows.clone();
    save_preferences(&prefs)
}

pub fn save_skip_holidays(enabled: bool) -> Result<(), String> {
    let mut prefs = load_preferences()?;
    prefs.gpui_skip_holidays = Some(enabled);
    save_preferences(&prefs)
}

pub fn save_rooms(mode: RoomMode) -> Result<(), String> {
    let mut p = load_preferences()?;
    p.gpui_rooms = Some(mode.key().into());
    save_preferences(&p)
}

pub fn save_glass(enabled: bool) -> Result<(), String> {
    let mut prefs = load_preferences()?;
    prefs.gpui_glass = Some(enabled);
    save_preferences(&prefs)
}

pub fn save_top_bar(top: bool) -> Result<(), String> {
    let mut prefs = load_preferences()?;
    prefs.gpui_top_bar = Some(top);
    save_preferences(&prefs)
}

pub fn save_favorites(favorites: &std::collections::BTreeSet<String>) -> Result<(), String> {
    let mut prefs = load_preferences()?;
    prefs.public_channel_favorites = favorites.clone();
    save_preferences(&prefs)
}

pub fn directory(input: serde_json::Value) -> Result<Pending, String> {
    Ok(super::instance::run(async move {
        if input["operation"] == "publicLiveGuide" {
            bluefin_catalog::public_live_guide_http::dispatch(&input)
                .await
                .map_err(str::to_owned)
        } else {
            bluefin_catalog::public_live_directory_http::dispatch(&input)
                .await
                .map_err(str::to_owned)
        }
    }))
}

pub fn sports(input: serde_json::Value) -> Result<Pending, String> {
    Ok(super::instance::run(async move {
        bluefin_catalog::sports_http::read(&input).await
    }))
}

pub fn sports_order() -> Result<Option<Vec<String>>, String> {
    Ok(load_preferences()?.gpui_sports_order)
}

pub fn save_sports_order(order: &[String]) -> Result<(), String> {
    let mut prefs = load_preferences()?;
    prefs.gpui_sports_order = Some(order.to_vec());
    save_preferences(&prefs)
}

// Validate public HLS on the same pinned addresses for the entire chain.
// No ambient proxy, credentials, redirects, keys or second DNS resolution.
pub(super) async fn playable_stream(source: String) -> Result<bool, String> {
    use super::live_probe::{self, Target};
    use bluefin_catalog::{external_sources::public_url, external_sources_http::resolve_public};
    use std::time::Duration;
    let check = async {
        let mut url = public_url(&source).ok()?;
        let addresses = resolve_public(&url).await.ok()?;
        let client = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .resolve_to_addrs(url.host_str()?, &addresses)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok()?;
        let mut media = false;
        for _ in 0..4 {
            let mut request = client.get(url.clone());
            let limit = if media {
                request = request.header(reqwest::header::RANGE, "bytes=0-2047");
                2048
            } else {
                256 * 1024
            };
            let mut response = request.send().await.ok()?;
            if !response.status().is_success() {
                return None;
            }
            let mut bytes = Vec::new();
            while let Some(part) = response.chunk().await.ok()? {
                if media {
                    bytes.extend_from_slice(&part[..part.len().min(limit - bytes.len())]);
                    if bytes.len() == limit {
                        break;
                    }
                } else if part.len() > limit - bytes.len() {
                    return None;
                } else {
                    bytes.extend_from_slice(&part);
                }
            }
            if media {
                return Some(live_probe::media_prefix(&bytes));
            }
            match live_probe::next(&url, &bytes)? {
                Target::Playlist(next) => url = next,
                Target::Media(next) => {
                    url = next;
                    media = true;
                }
            }
        }
        None
    };
    Ok(matches!(
        tokio::time::timeout(Duration::from_secs(5), check).await,
        Ok(Some(true))
    ))
}

pub(super) fn game_save() -> Option<serde_json::Value> {
    load_preferences().ok()?.gpui_puzzles
}
pub(super) fn save_game(value: serde_json::Value) -> bool {
    let Ok(mut prefs) = load_preferences() else { return false };
    prefs.gpui_puzzles = Some(value);
    save_preferences(&prefs).is_ok()
}

#[path = "battery.rs"]
mod battery;
pub(super) use battery::{game_battery_read, game_battery_write};
