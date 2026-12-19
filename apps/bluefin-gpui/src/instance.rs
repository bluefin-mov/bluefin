//! Signed-in libraries share the production transport, media identity and player.
//! A UI never carries a token in its tiles, image URLs or persistent preferences.
use super::{
    catalog::{Action, Shelf, Tile},
    image_for,
};
use bluefin_universal::{
    catalog::{self, Request},
    playback::Selection,
    protocol::{self, Item, Session},
    service::{Command, Service},
};
use gpui::RenderImage;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};
use url::Url;
use uuid::Uuid;

type Reply<T> = Result<T, String>;
pub const DEVICE: &str = "bluefin-on-device";
pub const LIBRARY: &str = "bluefin-library";

/// Only the desktop launcher can select cleartext, and only its literal
/// loopback origin. A typed address always goes through protocol::server.
pub fn local_origin(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    (url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port().is_some_and(|n| n > 0)
        && url.path() == "/"
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}
pub fn origin() -> Option<Url> {
    #[cfg(not(target_family = "wasm"))]
    {
        std::env::var("BLUEFIN_LOCAL_URL")
            .ok()
            .and_then(|raw| local_origin(&raw))
    }
    #[cfg(target_family = "wasm")]
    {
        let mut url = Url::parse(&web_sys::window()?.location().href().ok()?).ok()?;
        let path = url.path().trim_end_matches("index.html");
        let base = path
            .strip_suffix("/web/bluefin/gpui/")
            .or_else(|| path.strip_suffix("/web/bluefin/"))?;
        let base = format!("{base}/");
        url.set_path(&base);
        url.set_fragment(None);
        url.set_query(None);
        protocol::server(url.as_str())
            .ok()
            .or_else(|| local_origin(url.as_str()))
    }
}
pub struct Job<T> {
    rx: std::sync::mpsc::Receiver<Reply<T>>,
    wake: Option<futures_channel::oneshot::Receiver<()>>,
    cancel: futures_util::future::AbortHandle,
}
impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.cancel.abort()
    }
}
impl<T> Job<T> {
    // Wake the owning GPUI entity once when a job finishes. Network latency
    // never needs a repeating frame callback, even when a source is offline.
    pub fn notify_on_completion(&mut self, cx: &mut gpui::Context<super::Bluefin>) {
        self.on_completion(cx, super::Bluefin::changed);
    }
    pub fn on_completion(
        &mut self,
        cx: &mut gpui::Context<super::Bluefin>,
        ready: fn(&mut super::Bluefin, &mut gpui::Context<super::Bluefin>),
    ) {
        if let Some(done) = self.wake.take() {
            cx.spawn(async move |this, cx| {
                if done.await.is_ok() {
                    let _ = this.update(cx, ready);
                }
            })
            .detach();
        }
    }
    pub fn poll(&self) -> Option<Reply<T>> {
        match self.rx.try_recv() {
            Ok(v) => Some(v),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err(
                "The operation was interrupted. Please try again.".into()
            )),
        }
    }
}
#[cfg(not(target_family = "wasm"))]
pub(super) fn schedule(job: impl Future<Output = ()> + Send + 'static) {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(3)
                .enable_all()
                .build()
                .expect("Bluefin runtime")
        })
        .spawn(job);
}
#[cfg(target_family = "wasm")]
pub(super) fn schedule(job: impl Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(job)
}
#[cfg(not(target_family = "wasm"))]
pub trait Runnable: Send {}
#[cfg(not(target_family = "wasm"))]
impl<T: Send> Runnable for T {}
#[cfg(target_family = "wasm")]
pub trait Runnable {}
#[cfg(target_family = "wasm")]
impl<T> Runnable for T {}
pub fn run<T: Send + 'static>(
    future: impl Future<Output = Reply<T>> + Runnable + 'static,
) -> Job<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (done, wake) = futures_channel::oneshot::channel();
    let (task, cancel) = futures_util::future::abortable(future);
    schedule(async move {
        if let Ok(value) = task.await {
            let _ = tx.send(value);
            let _ = done.send(());
        }
    });
    Job {
        rx,
        cancel,
        wake: Some(wake),
    }
}

pub enum Player {
    Public(super::host::Player),
    // Sing requests share exactly the account that started playback.
    Library(Service, Session),
}
impl Player {
    pub fn toggle(&self) {
        match self {
            Self::Public(p) => p.toggle(),
            Self::Library(p, _) => p.send(Command::Pause(!p.snapshot().paused)),
        }
    }
    pub fn state(&self) -> (bool, bool, String) {
        match self {
            Self::Public(p) => p.state(),
            Self::Library(p, _) => {
                let s = p.snapshot();
                (s.paused, s.finished, s.message)
            }
        }
    }
    pub fn frame(&self) -> Option<image::RgbaImage> {
        match self {
            Self::Public(p) => p.frame(),
            #[cfg(not(target_family = "wasm"))]
            Self::Library(p, _) => {
                let f = p.frame()?;
                image::RgbaImage::from_raw(
                    f.size[0].try_into().ok()?,
                    f.size[1].try_into().ok()?,
                    f.rgba,
                )
            }
            #[cfg(target_family = "wasm")]
            Self::Library(..) => None,
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        if let Self::Library(s, _) = self {
            // Closing a movie must not log out the rest of the UI.
            let _ = s.park();
            #[cfg(target_family = "wasm")]
            if let Some(e) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("media"))
            {
                #[cfg(feature = "static-site")]
                super::host::stopped(&e);
                if let Some(document) = e.owner_document()
                    && document.fullscreen_element().as_ref() == Some(&e)
                {
                    document.exit_fullscreen();
                }
                let _ = e.set_attribute("hidden", "");
            }
        }
    }
}

#[derive(Default)]
struct Batch {
    rows: Vec<(String, Item)>,
    more: Option<(Request, usize)>,
    warning: String,
}
#[derive(Clone, PartialEq, Eq)]
struct View {
    shelf: Shelf,
    term: String,
    parent: Option<Uuid>,
}
async fn load_page(s: &Session, mut req: Request, start: usize) -> Reply<Batch> {
    if start == 0
        && req.query.iter().any(|(name, kinds)| {
            *name == "IncludeItemTypes" && kinds.split(',').any(|k| k == "Audio")
        })
        && let Some((_, fields)) = req.query.iter_mut().find(|(key, _)| *key == "Fields")
    {
        fields.push_str(",Genres");
    }
    let page = catalog::page(s, &req, start).await?;
    let mut data = Batch::default();
    if page.more() && page.next > start {
        data.more = Some((req, page.next))
    }
    data.rows = page.items.into_iter().map(|i| (String::new(), i)).collect();
    Ok(data)
}
async fn fetch(s: Session, view: View, parent: Option<Item>) -> Reply<Batch> {
    if let Some(parent) = parent {
        return load_page(&s, Request::children(s.user, &parent), 0).await;
    }
    let mut data = Batch::default();
    match view.shelf {
        Shelf::Home => {
            let home = catalog::home(&s).await?;
            data.warning = home.warning;
            for row in home.shelves {
                data.rows
                    .extend(row.items.into_iter().map(|i| (row.title.clone(), i)))
            }
        }
        Shelf::Search => {
            if view.term.is_empty() {
                return Ok(data);
            }
            if let Some((field, value)) = view
                .term
                .split_once(':')
                .filter(|(field, _)| matches!(*field, "year" | "genre" | "studio"))
            {
                if value.is_empty() || value.len() > 96 || value.contains([',', '|']) {
                    return Ok(data);
                }
                let mut req = Request::items(s.user, "Movie,Series,MusicAlbum,MusicVideo", None);
                match field {
                    "year" if value.len() == 4 && value.bytes().all(|b| b.is_ascii_digit()) => {
                        req.query.push(("Years", value.into()))
                    }
                    "genre" => req.query.push(("Genres", value.into())),
                    "studio" => {
                        let facets = catalog::facets(&s).await?;
                        let ids = facets
                            .studios
                            .into_iter()
                            .filter(|v| v.name.to_lowercase().contains(&value.to_lowercase()))
                            .take(20)
                            .map(|v| v.id.to_string())
                            .collect::<Vec<_>>();
                        if ids.is_empty() {
                            return Ok(data);
                        }
                        req.query.push(("StudioIds", ids.join(",")))
                    }
                    _ => return Ok(data),
                }
                req.query.push(("SortBy", "SortName".into()));
                return load_page(&s, req, 0).await;
            }
            let result = catalog::search(&s, &view.term, &Default::default()).await?;
            for row in result.shelves {
                if !row.warning.is_empty() {
                    data.warning = row.warning
                }
                data.rows.extend(
                    row.page
                        .items
                        .into_iter()
                        .map(|i| ("In your library".into(), i)),
                );
            }
            // Prefer the parent show when it matched the query itself.
            let parents: HashSet<_> = data
                .rows
                .iter()
                .filter(|(_, i)| i.kind == "Series")
                .map(|(_, i)| i.id)
                .collect();
            data.rows.retain(|(_, i)| {
                i.kind != "Episode" || i.series_id.is_none_or(|id| !parents.contains(&id))
            });
            data.rows.sort_by_key(|(_, i)| match i.kind.as_str() {
                "BoxSet" => 0,
                "Series" | "MusicArtist" => 1,
                "MusicAlbum" => 2,
                "Audio" | "Episode" => 4,
                _ => 3,
            });
        }
        Shelf::Sports => {
            data.rows = catalog::sports(&s)
                .await?
                .items
                .into_iter()
                .map(|i| ("Sports broadcasts".into(), i))
                .collect()
        }
        shelf => {
            let types = match shelf {
                Shelf::Movies => "Movie",
                Shelf::Series => "Series",
                Shelf::Collections => "BoxSet",
                Shelf::Music => "MusicArtist,MusicAlbum,MusicVideo,Audio",
                Shelf::Live | Shelf::Guide => "TvChannel",
                _ => return Ok(data),
            };
            let mut req = Request::items(s.user, types, None);
            if types == "TvChannel" {
                req.path = "LiveTv/Channels".into();
                req.query = vec![("UserId", s.user.to_string())];
            } else {
                req.query.push(("SortBy", "SortName".into()));
            }
            return load_page(&s, req, 0).await;
        }
    }
    Ok(data)
}

// Query only the current account. A matching name never authorizes playback.
pub(super) async fn lookup(
    session: Session,
    name: String,
    expected: bluefin_contract::public_catalog::CatalogId,
) -> Reply<Item> {
    let results = catalog::search(&session, &name, &Default::default()).await?;
    results
        .shelves
        .into_iter()
        .flat_map(|s| s.page.items)
        .find(|i| {
            !i.id.is_nil()
                && i.provider_ids.iter().any(|(provider, key)| {
                    crate::requests::catalog::library_id(&i.kind, provider, key) == Some(expected)
                })
        })
        .ok_or_else(|| "No library match".into())
}

fn tile(item: &Item, label: String, current: Shelf, parent: Option<Uuid>) -> Option<Tile> {
    let action = if item.folder() {
        Action::Browse
    } else if item.playable() {
        Action::Play
    } else {
        return None;
    };
    let shelf = match item.kind.as_str() {
        "MusicAlbum" | "MusicArtist" | "MusicVideo" | "Playlist" | "Audio" => Shelf::Music,
        "Series" | "Season" | "Episode" => Shelf::Series,
        "BoxSet" => Shelf::Collections,
        "TvChannel" | "LiveTvProgram" | "Program" if current == Shelf::Sports => Shelf::Sports,
        "TvChannel" | "LiveTvProgram" | "Program" => Shelf::Live,
        _ => Shelf::Movies,
    };
    let title = if item.kind == "Episode" {
        item.series_name
            .as_ref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&item.name)
    } else {
        &item.name
    };
    let subtitle = if item.kind == "Episode" && title != &item.name {
        item.name.clone()
    } else {
        match item.kind.as_str() {
            "MusicArtist" => "Artist",
            "MusicAlbum" => "Album",
            "TvChannel" => "Live TV",
            "BoxSet" => "Collection",
            other => other,
        }
        .to_owned()
    };
    Some(Tile {
        preview: None,
        id: item.id.to_string(),
        title: title.clone(),
        subtitle,
        description: item.overview.clone(),
        credit: String::new(),
        source: LIBRARY.into(),
        source_title: if label.is_empty() {
            "Your library".into()
        } else {
            label
        },
        source_url: String::new(),
        category: item.kind.clone(),
        parent: parent.map(|p| p.to_string()),
        action,
        shelf,
        plan: {
            let mut plan = Value::Null;
            if item.kind == "Audio" {
                plan["album"] = serde_json::json!(item.album);
                plan["genres"] = serde_json::json!(item.genres);
            }
            if let progress @ 1..=999 = (item.progress() * 1000.) as u16 {
                plan["progress"] = serde_json::json!(progress)
            }
            if let Some(id) = item.provider_ids.iter().find_map(|(provider, key)| {
                crate::requests::catalog::library_id(&item.kind, provider, key)
            }) {
                plan["identity"] = serde_json::json!(id)
            }
            plan
        },
        countries: vec![],
    })
}

#[derive(Default)]
pub struct Library {
    device: bool,
    pub session: Option<Session>,
    view: Option<View>,
    request: Option<Job<Batch>>,
    more: Option<(Request, usize)>,
    pub(super) objects: HashMap<Uuid, Item>,
    pub rows: Vec<Tile>,
    pub schedule: super::guide::Schedule,
    pub error: String,
    pub ancestors: Vec<Tile>,
    queue: VecDeque<Uuid>,
    waiting: Vec<(Uuid, Job<image::RgbaImage>)>,
    images: HashMap<Uuid, Arc<RenderImage>>,
    recency: VecDeque<Uuid>,
    feature: FeatureArt,
}

// One private, session-local backdrop at a time. No speculative media lease.
// Failures retain the requested ID to avoid retrying on every redraw.
#[derive(Default)]
struct FeatureArt {
    id: Option<Uuid>,
    pending: Option<Job<image::RgbaImage>>,
    image: Option<Arc<RenderImage>>,
    logo_job: Option<Job<image::RgbaImage>>,
    logo: Option<Arc<RenderImage>>,
}
impl Library {
    pub fn backdrop(&self, tile: &Tile) -> Option<Arc<RenderImage>> {
        if self.feature.id? != Uuid::parse_str(&tile.id).ok()? {
            return None;
        }
        self.feature.image.clone()
    }
    pub fn title_logo(&self, tile: &Tile) -> Option<Arc<RenderImage>> {
        (self.feature.id? == Uuid::parse_str(&tile.id).ok()?)
            .then(|| self.feature.logo.clone())
            .flatten()
    }
    pub fn prepare_feature(&mut self, id: Option<Uuid>, cx: &mut gpui::Context<super::Bluefin>) {
        let Some(session) = self.session.as_ref() else {
            self.feature = FeatureArt::default();
            return;
        };
        let Some(id) = id.filter(|id| self.objects.contains_key(id)) else {
            if self.feature.pending.is_some() || self.feature.logo_job.is_some() {
                self.feature = FeatureArt::default();
            }
            return;
        };
        if self.feature.id != Some(id) {
            let item = &self.objects[&id];
            let episode = item.kind == "Episode";
            let logo_id = if episode { item.series_id } else { Some(id) };
            let logo_job = logo_id.map(|title_id| {
                let session = session.clone();
                let mut job = run(async move {
                    super::cinema::decode_logo(protocol::title_logo(&session, title_id).await?)
                });
                job.notify_on_completion(cx);
                job
            });
            let session = session.clone();
            // Episodes own their stills. The series only supplies the title.
            let mut job = run(async move {
                let bytes = if episode {
                    protocol::artwork(&session, id, false).await?
                } else {
                    protocol::feature_backdrop(&session, id).await?
                };
                decode_artwork(bytes, (1920, 1080))
            });
            job.notify_on_completion(cx);
            self.feature = FeatureArt {
                id: Some(id),
                pending: Some(job),
                logo_job,
                ..Default::default()
            };
        }
        if let Some(result) = self.feature.logo_job.as_ref().and_then(Job::poll) {
            self.feature.logo_job = None;
            self.feature.logo = result.ok().map(image_for);
        }
        if let Some(result) = self.feature.pending.as_ref().and_then(Job::poll) {
            self.feature.pending = None;
            self.feature.image = result.ok().map(image_for);
        }
    }
    pub fn local_source(&mut self, device: bool) {
        self.device = device;
        for row in &mut self.rows {
            row.source = if device { DEVICE } else { LIBRARY }.into();
        }
        self.refresh();
    }
    pub fn notify_on_completion(&mut self, cx: &mut gpui::Context<super::Bluefin>) {
        if let Some(job) = self.request.as_mut() {
            job.notify_on_completion(cx);
        }
        for (_, job) in &mut self.waiting {
            job.notify_on_completion(cx);
        }
    }
    pub fn busy(&self) -> bool {
        self.request.is_some()
    }
    pub fn has_more(&self) -> bool {
        self.more.is_some() && !self.busy()
    }
    pub fn next(&mut self) {
        if self.busy() {
            return;
        }
        if let (Some(s), Some((req, start))) = (self.session.clone(), self.more.take()) {
            self.request = Some(run(async move { load_page(&s, req, start).await }));
        }
    }
    pub fn refresh(&mut self) {
        self.feature = FeatureArt::default();
        self.images.clear();
        self.recency.clear();
        self.view = None
    }
    pub fn image(&self, tile: &Tile) -> Option<Arc<RenderImage>> {
        self.images.get(&Uuid::parse_str(&tile.id).ok()?).cloned()
    }
    pub(super) fn retain_match(&mut self, item: Item, shelf: Shelf) -> Option<Tile> {
        let mut row = tile(&item, "In your library".into(), shelf, None)?;
        if self.device {
            row.source = DEVICE.into();
        }
        self.objects.insert(item.id, item);
        Some(row)
    }

    pub fn play(&self, tile: &Tile) -> Reply<Player> {
        let session = self
            .session
            .clone()
            .ok_or("Sign in to access this library.")?;
        let item = Uuid::parse_str(&tile.id)
            .ok()
            .and_then(|id| self.objects.get(&id))
            .filter(|i| i.playable())
            .ok_or("Refresh the library and try again.")?;
        let position = item
            .user_data
            .as_ref()
            .map_or(0., |d| d.playback_position_ticks as f64 / 10_000_000.);
        #[cfg(target_family = "wasm")]
        {
            // The shared transport needs an element only for library playback.
            // Keep the sign-in page and browsing session free of empty players.
            let e = super::host::library_decoder().ok_or("Video playback unavailable")?;
            #[cfg(feature = "static-site")]
            super::host::playing(&e, &tile.title, &tile.subtitle, false);
            if item.kind == "Audio" {
                let _ = e.set_attribute("hidden", "");
            } else {
                let _ = e.remove_attribute("hidden");
                let _ = e.set_attribute("playsinline", "");
            }
        }
        let service = Service::start(session.clone(), false, None);
        service.send(Command::Play(
            Box::new(item.clone()),
            Selection {
                position,
                ..Default::default()
            },
            None,
        ));
        Ok(Player::Library(service, session))
    }
    pub fn update(&mut self, shelf: Shelf, term: &str, parent: Option<&Tile>) -> bool {
        let Some(s) = self.session.as_ref() else {
            return false;
        };
        let view = View {
            shelf,
            term: if shelf == Shelf::Search {
                term.trim().to_owned()
            } else {
                String::new()
            },
            parent: parent
                .filter(|t| matches!(t.source.as_str(), LIBRARY | DEVICE))
                .and_then(|p| Uuid::parse_str(&p.id).ok()),
        };
        if self.view.as_ref() != Some(&view) {
            let parent_item = view.parent.and_then(|id| self.objects.get(&id)).cloned();
            let session = s.clone();
            self.view = Some(view.clone());
            self.rows.clear();
            self.schedule.clear_rows();
            self.more = None;
            self.error.clear();
            self.queue.clear();
            self.waiting.clear();
            self.objects.retain(|id, _| {
                Some(*id) == view.parent || self.ancestors.iter().any(|t| t.id == id.to_string())
            });
            let lookup = view.clone();
            self.request = if parent.is_some() && parent_item.is_none() {
                None
            } else {
                Some(run(async move {
                    if lookup.shelf == Shelf::Search && !lookup.term.is_empty() {
                        #[cfg(not(target_family = "wasm"))]
                        tokio::time::sleep(std::time::Duration::from_millis(240)).await;
                        #[cfg(target_family = "wasm")]
                        super::host::delay(240).await;
                    }
                    fetch(session, lookup, parent_item).await
                }))
            };
        }
        if let Some(result) = self.request.as_ref().and_then(Job::poll) {
            self.request = None;
            match result {
                Err(e) => self.error = e,
                Ok(batch) => {
                    self.more = batch.more;
                    self.error = batch.warning;
                    for (label, item) in batch.rows {
                        if item.id.is_nil() || self.objects.contains_key(&item.id) {
                            continue;
                        }
                        if let Some(mut t) = tile(&item, label, shelf, view.parent) {
                            if self.device {
                                t.source = DEVICE.into();
                            }
                            if self.images.contains_key(&item.id) {
                                self.recency.retain(|k| *k != item.id);
                                self.recency.push_back(item.id);
                            } else {
                                self.queue.push_back(item.id);
                            }
                            self.objects.insert(item.id, item);
                            self.rows.push(t);
                        }
                    }
                }
            }
        }
        self.waiting.retain(|(id, job)| {
            let Some(response) = job.poll() else {
                return true;
            };
            if let Ok(bytes) = response {
                // Keep only decoded thumbnails from this session. Never write
                // them to disk or share them with another user or source.
                if self.recency.len() >= 96
                    && let Some(old) = self.recency.pop_front()
                {
                    self.images.remove(&old);
                }
                self.recency.push_back(*id);
                self.images.insert(*id, image_for(bytes));
            }
            false
        });
        while self.waiting.len() < 3 {
            let Some(id) = self.queue.pop_front() else {
                break;
            };
            let session = s.clone();
            let kind = self.objects.get(&id).map(|i| i.kind.as_str()).unwrap_or("");
            let wide = matches!(kind, "Video" | "MusicVideo");
            let poster = matches!(kind, "Movie" | "Series");
            self.waiting.push((
                id,
                run(async move {
                    let bytes = match protocol::artwork(&session, id, wide).await {
                        Err(_) if wide || poster => protocol::artwork(&session, id, !wide).await?,
                        result => result?,
                    };
                    if poster {
                        decode_artwork(bytes, (384, 576))
                    } else {
                        thumbnail(bytes)
                    }
                }),
            ));
        }
        self.busy() || !self.waiting.is_empty()
    }
}

pub fn thumbnail(bytes: Vec<u8>) -> Reply<image::RgbaImage> {
    decode_artwork(bytes, (512, 320))
}

pub(super) fn decode_artwork(
    bytes: Vec<u8>,
    (width, height): (u32, u32),
) -> Reply<image::RgbaImage> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "Unsupported artwork")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    r.limits(limits);
    let picture = r.decode().map_err(|_| "Unsupported artwork")?;
    if picture.width() <= width && picture.height() <= height {
        return Ok(picture.into_rgba8());
    }
    Ok(picture.thumbnail(width, height).into_rgba8())
}
