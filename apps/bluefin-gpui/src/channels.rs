//! Anonymous public directory. Browse results carry no playable URLs.
//! Only a fresh, exact identity lookup can start a stream.
use super::{catalog::Programme, *};
use bluefin_catalog::{external_sources::public_url, public_live_directory as directory};
use serde_json::{Value, json};
use std::collections::HashMap;

const SOURCE: &str = directory::PROVIDER_ID;
pub fn is_public(id: &str) -> bool {
    bluefin_catalog::public_live::channel(id).is_some() || directory::valid_id(id)
}
fn request(p: &Availability, operation: &str) -> Value {
    json!({"operation":operation,"providerId":SOURCE,"country":p.region,"enabled":p.directory,"freeTVEnabled":p.live})
}
// The directory can contain arbitrary broadcaster URLs. Only static raster
// objects on these reviewed CDNs are eligible for the anonymous image cache.
// Matching the original bytes also rejects URL normalization, ports and queries.
fn logo_url(url: &str) -> Option<&str> {
    if url.len() > 512 || !url.is_ascii() {
        return None;
    }
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    let (key, extension) = path.rsplit_once('.')?;
    if !matches!(extension, "png" | "jpg" | "jpeg")
        || !key.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part.bytes().all(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'(' | b')')
                })
        })
    {
        return None;
    }
    match host {
        "i.imgur.com"
            if (5..=8).contains(&key.len()) && key.bytes().all(|c| c.is_ascii_alphanumeric()) =>
        {
            Some(url)
        }
        "upload.wikimedia.org" if key.starts_with("wikipedia/commons/") => Some(url),
        "provider-static.plex.tv"
            if key.starts_with("epg/cms/production/")
                || key
                    .get(1..)
                    .is_some_and(|path| path.starts_with("/epg/channels/logos/gracenote/")) =>
        {
            Some(url)
        }
        "images.pluto.tv"
            if key
                .strip_prefix("channels/")
                .and_then(|s| s.split_once('/'))
                .is_some_and(|(id, file)| {
                    id.len() == 24
                        && id.bytes().all(|c| c.is_ascii_hexdigit())
                        && !file.contains('/')
                        && file.starts_with("colorLogoPNG")
                }) =>
        {
            Some(url)
        }
        _ => None,
    }
}

// The two built-in EC stations have fixed identities, independent of an
// optional country filter. These are IPTV.org's EbS.be and EbSPlus.be logos.
pub(super) fn station_logo(tile: &Tile) -> Option<&str> {
    match (tile.source.as_str(), tile.id.as_str()) {
        (SOURCE, _) => tile.preview.as_deref(),
        ("public-live", "public-live-ebs") => Some("https://i.imgur.com/DIIRPNN.png"),
        ("public-live", "public-live-ebsplus") => Some("https://i.imgur.com/7V012zQ.png"),
        _ => None,
    }
}

fn row(v: &Value, region: &str) -> Result<Tile, String> {
    let err = "Invalid public channel.";
    let field = |key: &str, max: usize| {
        v[key]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= max && !s.chars().any(char::is_control))
            .ok_or(err)
    };
    let id = field("id", 64)?;
    let country = field("country", 2)?;
    if !directory::valid_id(id)
        || v["licenseUrl"] != directory::RIGHTS_URL
        || bluefin_catalog::CountryCode::parse(country).is_err()
        || (!region.is_empty() && region != "unselected" && region != country)
    {
        return Err(err.into());
    }
    Ok(Tile {
        preview: v["artworkUrl"]
            .as_str()
            .and_then(logo_url)
            .map(str::to_owned),
        id: id.into(),
        title: field("name", 512)?.into(),
        credit: field("credit", 2048)?.into(),
        subtitle: country.into(),
        description: v["description"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(1024)
            .collect(),
        source: SOURCE.into(),
        source_title: "IPTV.org".into(),
        source_url: directory::SOURCE_URL.into(),
        category: "Television".into(),
        parent: None,
        action: Action::Play,
        shelf: Shelf::Live,
        plan: Value::Null,
        countries: vec![],
    })
}
fn verified(p: &Availability, t: &Tile, v: &Value) -> Result<(), String> {
    let err = "The channel has changed. Refresh Live TV.";
    if !p.live
        || !p.directory
        || t.source != SOURCE
        || !p.permits(t)
        || row(v, &p.region)?.id != t.id
    {
        return Err(err.into());
    }
    let url = public_url(v["streamUrl"].as_str().ok_or(err)?).map_err(|_| err)?;
    if !url.path().to_ascii_lowercase().ends_with(".m3u8")
        || url.query_pairs().any(|(key, _)| {
            matches!(
                key.to_ascii_lowercase().as_str(),
                "token"
                    | "access_token"
                    | "auth"
                    | "authorization"
                    | "api_key"
                    | "apikey"
                    | "key"
                    | "passwd"
                    | "secret"
                    | "signature"
                    | "sig"
                    | "hdnea"
                    | "hdnts"
                    | "password"
            )
        })
    {
        return Err(err.into());
    }
    Ok(())
}
#[derive(Default)]
pub struct Directory {
    pub rows: Vec<Tile>,
    pub programs: HashMap<String, Vec<Programme>>,
    pub message: String,
    pub total: usize,
    pub scope: Option<(String, String)>,
    pub page: Option<host::Pending>,
    pub schedule: Option<host::Pending>,
    pub next: Option<String>,
    plan: Option<(Tile, host::Pending)>,
    batch: Vec<String>,
    delay: Option<instance::Job<()>>,
}
impl Directory {
    pub fn more(&self) -> bool {
        self.next.is_some() && self.page.is_none() && self.schedule.is_none()
    }
    pub fn load(&mut self, p: &Availability) {
        if !p.live || !p.directory || self.page.is_some() || self.schedule.is_some() {
            return;
        }
        let Some((region, q)) = self.scope.as_ref() else {
            return;
        };
        if region != &p.region {
            return;
        }
        let mut input = request(p, "publicLiveDirectoryBrowse");
        input["query"] = json!(q);
        if let Some(cursor) = self.next.take() {
            input["cursor"] = json!(cursor)
        }
        match host::directory(input) {
            Ok(job) => self.page = Some(job),
            Err(e) => self.message = e,
        }
    }
    fn receive(&mut self, p: &Availability, v: Value) -> Result<(), String> {
        let err = "Invalid channel directory.";
        if v["schema"] != 1 || v["providerId"] != SOURCE {
            return Err(err.into());
        }
        let rows = v["items"]
            .as_array()
            .filter(|a| a.len() <= directory::PAGE_SIZE)
            .ok_or(err)?;
        let total = v["total"].as_u64().filter(|v| *v <= 50000).ok_or(err)?;
        let mut batch = Vec::new();
        for item in rows {
            let t = row(item, &p.region)?;
            if !p.permits(&t)
                || self.rows.iter().any(|v| v.id == t.id)
                || batch.iter().any(|v: &Tile| v.id == t.id)
            {
                continue;
            }
            batch.push(t);
        }
        self.total = total as usize;
        self.next = v["nextCursor"]
            .as_str()
            .filter(|s| s.starts_with("iptv:") && s.len() <= 96 && !rows.is_empty())
            .map(str::to_string);
        self.batch = batch.iter().map(|t| t.id.clone()).collect();
        self.rows.extend(batch);
        if !self.batch.is_empty() {
            self.schedule = Some(host::directory(
                json!({"operation":"publicLiveGuide","channelIds":self.batch}),
            )?);
        }
        Ok(())
    }
    fn sync(&mut self, p: &Availability, query: &str, cx: &mut Context<Bluefin>) {
        if !p.live || !p.directory {
            *self = Self::default();
            return;
        }
        let scope = (p.region.clone(), query.trim().to_owned());
        if self.scope.as_ref() != Some(&scope) {
            *self = Self {
                scope: Some(scope),
                ..Default::default()
            };
            if query.is_empty() {
                self.load(p)
            } else {
                self.delay = Some(instance::run(async {
                    #[cfg(not(target_family = "wasm"))]
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    #[cfg(target_family = "wasm")]
                    host::delay(250).await;
                    Ok(())
                }));
            }
        }
        if let Some(job) = self.delay.as_mut() {
            job.notify_on_completion(cx);
            if job.poll().is_some() {
                self.delay = None;
                self.load(p);
            }
        }
        if let Some(job) = self.page.as_mut() {
            job.notify_on_completion(cx);
            if let Some(res) = job.poll() {
                self.page = None;
                if res.and_then(|v| self.receive(p, v)).is_err() {
                    self.message = "Couldn’t load the public directory. Refresh to retry.".into()
                }
            }
        }
        if let Some(job) = self.schedule.as_mut() {
            job.notify_on_completion(cx);
            if let Some(res) = job.poll() {
                self.schedule = None;
                match res.and_then(|v| catalog::directory_guide(&v, &self.batch)) {
                    Ok((programs, unavailable)) => {
                        if programs.is_empty() && unavailable {
                            self.message =
                                "Public listings are unavailable. Channels can still play.".into();
                        }
                        for p in programs {
                            self.programs
                                .entry(p.channel_id.clone())
                                .or_default()
                                .push(p);
                        }
                    }
                    Err(_) => {
                        self.message =
                            "Public listings are unavailable. Channels can still play.".into()
                    }
                }
            }
        }
    }
    pub fn tune(&mut self, p: &Availability, t: Tile) -> Result<(), String> {
        if !p.live
            || !p.directory
            || !self
                .rows
                .iter()
                .any(|v| v.id == t.id && v.source == t.source)
        {
            return Err("Choose a channel in Live TV.".into());
        }
        let mut input = request(p, "publicLiveDirectoryPlan");
        input["channelId"] = json!(t.id);
        let job = host::directory(input)?;
        self.plan = Some((t, job));
        Ok(())
    }
    pub fn cancel_tuning(&mut self) {
        self.plan = None
    }
    pub fn listing_pending(&self, id: &str) -> bool {
        self.schedule.is_some() && self.batch.iter().any(|channel| channel == id)
    }
    pub fn loading(&self) -> bool {
        self.delay.is_some() || self.page.is_some() || self.plan.is_some()
    }
}
impl Bluefin {
    pub(super) fn allows_channel_preview(&self, url: &str) -> bool {
        self.preferences.live
            && self.preferences.directory
            && (matches!(self.shelf, Shelf::Live | Shelf::Guide) || self.search_live())
            && logo_url(url).is_some()
            && self
                .live_channels()
                .any(|tile| station_logo(tile) == Some(url) && self.preferences.permits(tile))
    }

    pub(super) fn public_channels_tick(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.shelf, Shelf::Guide | Shelf::Live) && !self.search_live() {
            self.guide.directory = Directory::default();
            return;
        }
        let dir = &mut self.guide.directory;
        dir.sync(&self.preferences, &self.query, cx);
        let Some((tile, job)) = &mut dir.plan else {
            return;
        };
        job.notify_on_completion(cx);
        let Some(res) = job.poll() else { return };
        let mut channel = tile.clone();
        dir.plan = None;
        let result = res.and_then(|v| {
            let p = host::preferences()?;
            verified(&p, &channel, &v)?;
            channel.plan = v;
            host::Player::new(&channel)
        });
        match result {
            Ok(player) => {
                channel.plan = Value::Null;
                self.player = Some(instance::Player::Public(player));
                self.playing = Some(channel);
            }
            Err(e) => self.error = e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directory_art_is_optional_and_restricted_to_static_objects() {
        let mut value = json!({"id":"public-live-iptv-111111111111111111111111","country":"US","name":"News","credit":"Broadcaster","licenseUrl":directory::RIGHTS_URL});
        for url in [
            "https://i.imgur.com/JZt2qh5.png",
            "https://upload.wikimedia.org/wikipedia/commons/thumb/b/b9/Fox_Weather_logo.svg/960px-Fox_Weather_logo.svg.png",
            "https://provider-static.plex.tv/7/epg/channels/logos/gracenote/713ea11a46bcb609bc91c386c29076e6.png",
            "https://images.pluto.tv/channels/66e06576abec540008cc17a9/colorLogoPNG.png",
        ] {
            value["artworkUrl"] = json!(url);
            let tile = row(&value, "US").unwrap();
            assert_eq!(station_logo(&tile), Some(url));
            assert!(tile.plan.is_null());
        }
        for url in [
            "http://i.imgur.com/JZt2qh5.png",
            "https://i.imgur.com@evil.org/JZt2qh5.png",
            "https://i.imgur.com.evil.org/JZt2qh5.png",
            "https://i.imgur.com/JZt2qh5.png?token=abc",
            "https://i.imgur.com/abc/a.png",
            "https://i.imgur.com/JZt2qh5.svg",
            "https://upload.wikimedia.org/wikipedia/commons/../logo.png",
            "https://provider-static.plex.tv/epg/cms/production/%2f.png",
            "https://127.0.0.1/logo.png",
            "https://example.org/logo.jpg",
        ] {
            value["artworkUrl"] = json!(url);
            assert!(row(&value, "US").unwrap().preview.is_none());
        }
    }

    #[cfg(feature = "render-tests")]
    #[test]
    fn queued_logo_requires_the_current_channel_and_live_screen() {
        let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app
            .open_window(size(px(390.), px(844.)), |w, cx| {
                cx.new(|cx| Bluefin::new(w, cx))
            })
            .unwrap();
        window
            .update(&mut app, |ui, _, _| {
                let url = "https://i.imgur.com/JZt2qh5.png";
                let channel = row(
                    &json!({
                        "id":"public-live-iptv-111111111111111111111111","country":"US",
                        "name":"News","credit":"Broadcaster","licenseUrl":directory::RIGHTS_URL,
                        "artworkUrl":url
                    }),
                    "US",
                )
                .unwrap();
                ui.preferences = Availability {
                    live: true,
                    directory: true,
                    ..Default::default()
                };
                ui.shelf = Shelf::Guide;
                assert!(!ui.allows_channel_preview(url));
                ui.guide.directory.rows.push(channel.clone());
                assert!(ui.allows_channel_preview(url));
                assert!(!ui.allows_channel_preview("https://i.imgur.com/DExbVa9.png"));
                for shelf in [Shelf::Home, Shelf::Movies, Shelf::Search, Shelf::Books] {
                    ui.shelf = shelf;
                    assert!(!ui.allows_channel_preview(url));
                }
                ui.shelf = Shelf::Live;
                assert!(ui.allows_channel_preview(url));
                ui.preferences.directory = false;
                assert!(!ui.allows_channel_preview(url));
                ui.preferences.directory = true;
                ui.preferences.hidden.push(channel.id);
                assert!(!ui.allows_channel_preview(url));
            })
            .unwrap();
    }

    #[test]
    fn exact_identity_and_current_policy_are_required_at_playback() {
        let mut p = Availability {
            live: true,
            directory: true,
            region: "CA".into(),
            ..Default::default()
        };
        let mut response = json!({"id":"public-live-iptv-111111111111111111111111","country":"CA","name":"Local broadcaster","credit":"Broadcast rights reserved","streamUrl":"https://example.org/news.m3u8","licenseUrl":directory::RIGHTS_URL});
        let t = row(&response, "CA").unwrap();
        assert!(t.plan.is_null());
        assert!(verified(&p, &t, &response).is_ok());
        p.directory = false;
        assert!(verified(&p, &t, &response).is_err());
        p.directory = true;
        assert!(row(&response, "US").is_err());
        for invalid in [
            "https://127.0.0.1/news.m3u8",
            "https://example.org/news.m3u8?token=foo",
            "http://example.org/live.m3u8",
        ] {
            response["streamUrl"] = json!(invalid);
            assert!(verified(&p, &t, &response).is_err());
        }
        response["streamUrl"] = json!("https://example.org/news.m3u8");
        response["id"] = json!("public-live-iptv-222222222222222222222222");
        assert!(verified(&p, &t, &response).is_err());
    }
}
