//! Signed-in libraries share the production transport, media identity and player.
//! A UI never carries a token in its tiles, image URLs or persistent preferences.
use super::{
    catalog::{Action, Shelf, Tile},
    image_for,
    music_library::Lane,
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
            Self::Library(p, _) => p.send(Command::Pause(!p.paused())),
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

#[derive(Default, Clone)]
struct Batch {
    from_snapshot: bool,
    recording: Option<bool>,
    rows: Vec<(String, Item)>,
    more: Option<(Request, usize)>,
    saved: VecDeque<Uuid>,
    warning: String,
}
#[derive(Clone, PartialEq, Eq)]
struct View {
    shelf: Shelf,
    sports_at: Option<chrono::DateTime<chrono::Utc>>,
    term: String,
    parent: Option<Uuid>,
}
// Only the first catalog page of each tab. No speculative searches,
// media leases, guide programmes or recording/management requests.
const TAB_ORDER: [Shelf; 5] = [
    // The guide needs both this directory and a second, time-bounded
    // programme request before its first row is useful.
    Shelf::Live,
    Shelf::Music,
    Shelf::Movies,
    Shelf::Series,
    Shelf::Collections,
];

impl View {
    fn root(shelf: Shelf) -> Self {
        Self { shelf, sports_at: None, term: String::new(), parent: None }
    }
    fn music_query(&self) -> &str {
        self.term.split_once('|').map_or("", |(_, q)| q)
    }

    fn saved_songs(&self, session: &Session) -> VecDeque<Uuid> {
        // The UI thread owns the unlocked store. Pass only this account's
        // opaque IDs across to the asynchronous page worker.
        if self.shelf == Shelf::Music
            && self.parent.is_none()
            && let Some((tag, _)) = self.term.split_once('|')
            && let Some(lane) = [Lane::Favorites, Lane::Recent]
                .into_iter()
                .find(|lane| tag.strip_prefix("music:") == Some(lane.name()))
        {
            return super::music_favorites::candidates(session, lane).into();
        }
        VecDeque::new()
    }

    fn tab(&self) -> bool {
        self.parent.is_none()
            && self.term.is_empty()
            && (self.shelf == Shelf::Home || TAB_ORDER.contains(&self.shelf))
    }
}

// Bound metadata to the signed-in Library. Navigating into a series must
// not evict the landing pages. Empty successful pages are useful too.
#[derive(Default)]
struct RecentViews(VecDeque<(View, f64, Batch)>);
impl RecentViews {
    fn put(&mut self, view: &View, data: &Batch, now: f64) {
        self.0.retain(|(key, _, _)| key != view);
        if !(view.tab()
            || (view.parent.is_some() && view.shelf.has_library() && view.shelf != Shelf::Music))
            || !data.warning.is_empty()
            || data.rows.len() > 256
            || data.recording.is_some()
        {
            return;
        }
        if !view.tab() && self.0.iter().filter(|(key, _, _)| !key.tab()).count() >= 6
            && let Some(i) = self.0.iter().position(|(key, _, _)| !key.tab())
        {
            self.0.remove(i);
        }
        self.0.push_back((view.clone(), now, data.clone()));
    }
    fn find(&mut self, view: &View, now: f64) -> Option<usize> {
        // Keep the last good root page in this signed-in session while it
        // revalidates. Never show stale guide windows, searches or details.
        self.0.retain(|(_, at, _)| (0.0..600_000.).contains(&(now - *at)));
        let ttl = match view.shelf {
            Shelf::Home => 45_000.,
            Shelf::Live => 60_000.,
            _ => 120_000.,
        };
        self.0.iter().position(|(key, at, _)| key == view && now - *at < ttl)
    }
    fn preview(&self, view: &View, now: f64) -> Option<Batch> {
        if !view.tab() || view.shelf == Shelf::Live {
            return None;
        }
        let (_, _, page) = self.0.iter().find(|(key, at, batch)| {
            key == view && (0.0..600_000.).contains(&(now - *at)) && !batch.rows.is_empty()
        })?;
        Some(page.clone())
    }
    fn get(&mut self, view: &View, now: f64) -> Option<Batch> {
        let i = self.find(view, now)?;
        let entry = self.0.remove(i)?;
        let hit = entry.2.clone();
        self.0.push_back(entry);
        Some(hit)
    }
}

// At most one job per tab. A user opening a tab takes ownership of its
// existing read, including the completion wakeup. Dropping the account or
// refreshing explicitly cancels all this work together.
#[derive(Default)]
struct TabReads {
    pending: Vec<(View, Job<Batch>)>,
    covers: VecDeque<Item>,
    next: Option<usize>,
}

impl TabReads {
    // Only the first couple of covers per tab, once per warm-up. The issued
    // items remain in the page cache, outside the current activation map.
    fn warm_covers(&mut self, view: &View, data: &Batch) {
        if view.parent.is_some() || !view.term.is_empty() ||
            !matches!(view.shelf, Shelf::Music | Shelf::Series | Shelf::Movies) {
            return;
        }
        for (_, item) in data.rows.iter().take(2) {
            if self.covers.len() < 6 && !item.id.is_nil()
                && !self.covers.iter().any(|other| other.id == item.id) {
                self.covers.push_back(item.clone());
            }
        }
    }

    fn take(&mut self, view: &View) -> Option<Job<Batch>> {
        let i = self.pending.iter().position(|(key, _)| key == view)?;
        Some(self.pending.swap_remove(i).1)
    }

    fn next_view(&mut self, recent: &mut RecentViews, live: bool, now: f64) -> Option<View> {
        let index = self.next.as_mut()?;
        while let Some(&shelf) = TAB_ORDER.get(*index) {
            *index += 1;
            let key = View::root(shelf);
            if (live || shelf != Shelf::Live) && recent.find(&key, now).is_none() {
                return Some(key);
            }
        }
        None
    }
}

#[test]
fn recent_shelves_are_scoped_bounded_and_expire() {
    let mut cache = RecentViews::default();
    let mut view = View {
        shelf: Shelf::Home,
        sports_at: None,
        term: String::new(),
        parent: None,
    };
    let batch = Batch {
        rows: vec![("row".into(), Item::default())],
        ..Default::default()
    };
    cache.put(&view, &batch, 0.);
    assert!(cache.get(&view, 44_999.).is_some());
    assert!(cache.get(&view, 45_000.).is_none());
    assert!(cache.preview(&view, 45_000.).is_some());
    assert!(cache.get(&view, 600_000.).is_none());
    assert!(cache.0.is_empty());
    for shelf in [Shelf::Sports, Shelf::Search, Shelf::Guide] {
        view.shelf = shelf;
        cache.put(&view, &batch, 0.);
        assert!(cache.get(&view, 1.).is_none());
    }
    view.shelf = Shelf::Movies;
    for id in 1..=8 {
        view.parent = Some(Uuid::from_u128(id));
        cache.put(&view, &batch, 10.);
    }
    assert_eq!(cache.0.len(), 6);
    assert!(cache.get(&view, 20.).is_some());
    view.parent = None;
    assert!(cache.get(&view, 20.).is_none());
}

#[test]
fn only_first_row_of_warmed_tabs_can_queue_covers() {
    let mut tabs = TabReads::default();
    let mut page = Batch::default();
    for n in 1..=20 {
        page.rows.push((String::new(),Item{id:Uuid::from_u128(n),..Default::default()}));
    }
    tabs.warm_covers(&View::root(Shelf::Live), &page);
    assert!(tabs.covers.is_empty());
    for _ in 0..2 { tabs.warm_covers(&View::root(Shelf::Music), &page); }
    assert_eq!(tabs.covers.len(), 2);
    for _ in 0..10 {
        page.rows.rotate_left(2);
        tabs.warm_covers(&View::root(Shelf::Movies), &page);
    }
    assert_eq!(tabs.covers.len(),6);
}

#[test]
fn tabs_warm_in_order_and_survive_folder_navigation() {
    let mut tabs = TabReads::default();
    let mut recent = RecentViews::default();
    assert!(tabs.next_view(&mut recent, true, 0.).is_none());
    tabs.next = Some(0);
    for shelf in TAB_ORDER {
        let key = tabs.next_view(&mut recent, true, 0.).unwrap();
        assert_eq!(key.shelf, shelf);
        recent.put(&key, &Batch::default(), 0.);
    }
    for id in 1..=9 {
        let mut folder = View::root(Shelf::Series);
        folder.parent = Some(Uuid::from_u128(id));
        recent.put(&folder, &Batch::default(), 1.);
    }
    assert_eq!(recent.0.len(), TAB_ORDER.len() + 6);
    tabs.next = Some(0);
    assert!(tabs.next_view(&mut recent, true, 2.).is_none());
    assert!(recent.get(&View::root(Shelf::Live), 60_000.).is_none());
    tabs.next = Some(0);
    assert!(tabs.next_view(&mut recent, false, 60_000.).is_none());
    assert!(recent.get(&View::root(Shelf::Series), 60_000.).is_some());
}

#[test]
fn tab_changes_reuse_cached_pages_and_in_flight_reads() {
    let mut library = Library {
        session: Some(Session {
            base: Url::parse("https://library.example/").unwrap(),
            token: String::new(),
            user: Uuid::nil(),
        }),
        opened: true,
        ..Default::default()
    };
    let now = super::motion::now();
    for shelf in [Shelf::Home].into_iter().chain(TAB_ORDER) {
        library.recent.put(&View::root(shelf), &Batch::default(), now);
    }
    for shelf in [
        Shelf::Movies, Shelf::Series, Shelf::Live, Shelf::Guide, Shelf::Music, Shelf::Books,
        Shelf::Audiobooks, Shelf::Collections, Shelf::YouTube, Shelf::Podcasts, Shelf::Radio,
        Shelf::Search, Shelf::Sources, Shelf::Settings, Shelf::Home,
    ] {
        assert!(!library.update(shelf, "", None, None));
        assert!(!library.busy());
    }
    let view = View::root(Shelf::Movies);
    library.recent.put(&view, &Batch {
        rows: vec![("Movies".into(), Item {
            id: Uuid::from_u128(1),
            name: "Saved movie".into(),
            kind: "Movie".into(),
            ..Default::default()
        })],
        ..Default::default()
    }, now - 121_000.);
    assert!(library.recent.preview(&view, now + 600_000.).is_none());
    assert!(library.recent.preview(&View::root(Shelf::Live), now).is_none());
    let job = run(std::future::pending());
    let handle = job.cancel.clone();
    library.tabs.pending.push((view, job));
    for _ in 0..2 {
        assert!(library.update(Shelf::Movies, "", None, None));
        assert_eq!(library.rows.len(), 1);
        assert!(library.tabs.pending.is_empty());
        assert!(!library.update(Shelf::Home, "", None, None));
        assert_eq!(library.tabs.pending.len(), 1);
        assert!(!handle.is_aborted());
    }
    library.refresh();
    assert!(handle.is_aborted());
    assert!(library.recent.0.is_empty());
}

// Resolve at most one page of explicit IDs. The server may omit revoked
// recordings or ignore Ids entirely. Only the requested audio can be issued.
async fn recordings(s: &Session, ids: &[Uuid], search: &str) -> Reply<Vec<(String, Item)>> {
    if ids.is_empty() || ids.len() > catalog::PAGE_SIZE || ids.iter().any(Uuid::is_nil) {
        return Err("Invalid recording selection.".into());
    }
    let mut lookup = Request::items(s.user, "Audio", None);
    // Look up a repeated playlist entry once, then restore every occurrence
    // in the caller's order from the newly authorized objects.
    let mut requested = HashSet::new();
    lookup.query.push((
        "Ids",
        ids.iter()
            .filter(|id| requested.insert(**id))
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
            .join(","),
    ));
    if !search.is_empty() {
        lookup
            .query
            .push(("SearchTerm", search.chars().take(256).collect()));
    }
    let page = audio_page(s, &lookup, 0).await?;
    let mut found = HashMap::new();
    for item in page.items {
        if item.kind == "Audio"
            && requested.contains(&item.id)
            && found.insert(item.id, item).is_some()
        {
            return Err("The library returned conflicting recordings.".into());
        }
    }
    Ok(ids
        .iter()
        .filter_map(|id| found.get(id).cloned())
        .map(|i| (String::new(), i))
        .collect())
}

// Explicit playback restrictions take precedence over the generic Audio
// kind. Advance by the response size even if a full page is unavailable.
async fn audio_page(s: &Session, req: &Request, start: usize) -> Reply<catalog::Page> {
    let mut query = req.page_query(start);
    if let Some((_, fields)) = query.iter_mut().find(|(key, _)| *key == "Fields") {
        if !fields.split(',').any(|field| field == "Genres") { fields.push_str(",Genres"); }
    }
    query.push(("EnableUserData", "true".into()));
    let raw = protocol::request(&s.base, &s.token, "GET", &req.path, &query, None).await?;
    let rows = raw
        .get("Items")
        .unwrap_or(&raw)
        .as_array()
        .ok_or("Invalid music page.")?;
    if rows.len() > catalog::PAGE_SIZE {
        return Err("Music page exceeds the requested limit.".into());
    }
    let mut allowed = rows
        .iter()
        .map(|row| {
            row["IsMissing"] != true
                && row["IsPlaceHolder"] != true
                && row["CanPlay"] != false
                && (row["PlayAccess"].is_null() || row["PlayAccess"] == "Full")
        })
        .collect::<Vec<_>>()
        .into_iter();
    let mut page = catalog::Page::decode(raw, start)?;
    page.items.retain(|_| allowed.next() == Some(true));
    Ok(page)
}

// The provider's own filtered page and the viewer's saved IDs advance
// independently. Never enumerate a library to find a private favorite.
async fn music_page(
    s: &Session,
    provider: Option<(Request, usize)>,
    mut saved: VecDeque<Uuid>,
    search: &str,
) -> Reply<Batch> {
    let page = async {
        match provider {
            Some((req, start)) => load_page(s, req, start).await,
            None => Ok(Batch::default()),
        }
    };
    if saved.is_empty() {
        return page.await;
    }
    let ids = saved
        .drain(..saved.len().min(catalog::PAGE_SIZE))
        .collect::<Vec<_>>();
    let (upstream, local) = futures_util::join!(page, recordings(s, &ids, search));
    let mut data = match (upstream, local) {
        (Ok(mut data), Ok(rows)) => {
            data.rows.extend(rows);
            data
        }
        (Ok(mut data), Err(e)) => {
            data.warning = e;
            data
        }
        (Err(warning), Ok(rows)) => Batch {
            rows,
            warning,
            ..Default::default()
        },
        (Err(e), Err(_)) => return Err(e),
    };
    data.saved = saved;
    Ok(data)
}

async fn load_page(s: &Session, req: Request, start: usize) -> Reply<Batch> {
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    if let Some(id) = req.path.strip_prefix("private-playlist/") {
        let raw = bluefin_universal::mesh::personal_music_lists(
            &s.token,
            Some(serde_json::json!({"id":id,"read":true}).to_string()),
        )
        .await?;
        if raw.len() > 128 * 1024 {
            return Err("Playlist exceeds the import limit.".into());
        }
        let ids: Vec<Uuid> =
            serde_json::from_str(&raw).map_err(|_| "This playlist is no longer saved.")?;
        if ids.len() > 3000 || start >= ids.len() {
            return Err("This playlist has changed.".into());
        }
        let end = (start + catalog::PAGE_SIZE).min(ids.len());
        return Ok(Batch {
            rows: recordings(s, &ids[start..end], "").await?,
            more: (end < ids.len()).then_some((req, end)),
            ..Default::default()
        });
    }
    let audio = req
        .query
        .iter()
        .any(|(key, kinds)| *key == "IncludeItemTypes" && kinds.split(',').any(|k| k == "Audio"));
    let page = if audio {
        audio_page(s, &req, start).await?
    } else {
        catalog::page(s, &req, start).await?
    };
    let mut data = Batch::default();
    if page.more() && page.next > start {
        data.more = Some((req, page.next))
    }
    data.rows = page.items.into_iter().map(|i| (String::new(), i)).collect();
    Ok(data)
}
#[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
fn snapshot(raw: &str) -> Reply<Batch> {
    let mut value: Value = serde_json::from_str(raw).map_err(|_| "Invalid saved Home")?;
    let rows: Vec<(String, Item)> =
        serde_json::from_value(value["rows"].take()).map_err(|_| "Invalid saved titles")?;
    if rows.is_empty() || rows.len() > 128 {
        return Err("Invalid saved Home".into());
    }
    Ok(Batch {
        rows,
        from_snapshot: value["fresh"] == true,
        ..Default::default()
    })
}

#[cfg(all(target_family = "wasm", feature = "static-site"))]
async fn mesh_home(
    session: Session,
    cold: bool,
    mut preview: VecDeque<futures_channel::oneshot::Sender<Batch>>,
) -> Reply<Batch> {
    if cold
        && let Some(raw) = bluefin_universal::mesh::home_preview(&session.token, None).await
        && let Ok(saved) = snapshot(&raw)
    {
        if saved.from_snapshot {
            return Ok(saved);
        }
        if let Some(tx) = preview.pop_front() {
            // A stale snapshot supplies real cards but does not count
            // as a completed section of the new network request.
            let _ = tx.send(Batch { from_snapshot: true, ..saved });
        }
    }
    let sections = std::cell::RefCell::new(preview);
    for delay in [0, 1200, 3600] {
        if delay > 0 {
            super::host::delay(delay).await;
        }
        let home = catalog::home_with_progress(&session, |title, items| {
            if let Some(tx) = sections.borrow_mut().pop_front() {
                let rows = items
                    .iter()
                    .cloned()
                    .map(|i| (title.to_owned(), i))
                    .collect();
                let _ = tx.send(Batch {
                    rows,
                    ..Default::default()
                });
            }
        })
        .await?;
        if !home.shelves.is_empty() || home.warning.is_empty() || delay == 3600 {
            let rows = home
                .shelves
                .into_iter()
                .flat_map(|s| s.items.into_iter().map(move |i| (s.title.clone(), i)))
                .collect();
            return Ok(Batch {
                rows,
                warning: home.warning,
                ..Default::default()
            });
        }
    }
    unreachable!()
}

#[test]
fn saved_home_is_bounded_and_only_complete_fresh_snapshots_skip_refresh() {
    let item = Item {
        id: Uuid::from_u128(1),
        name: "Fixture".into(),
        kind: "Movie".into(),
        ..Default::default()
    };
    let row = ("Watching", item);
    let data = |fresh: bool, count: usize| {
        serde_json::json!({"rows":vec![&row;count],"fresh":fresh}).to_string()
    };
    assert!(snapshot(&data(true, 0)).is_err());
    assert!(snapshot(&data(true, 129)).is_err());
    assert!(snapshot(&data(true, 1)).unwrap().from_snapshot);
    assert!(!snapshot(&data(false, 1)).unwrap().from_snapshot);
    assert_eq!(snapshot(&data(true, 2)).unwrap().rows.len(), 2);
}

async fn fetch(s: Session, view: View, parent: Option<Item>, saved: VecDeque<Uuid>) -> Reply<Batch> {
    if let Some(parent) = parent {
        let mut request = Request::children(s.user, &parent);
        if parent.kind == "Playlist" {
            request.path = format!("Playlists/{}/Items",parent.id);
            #[cfg(all(target_family="wasm",feature="static-site"))]
            if parent.provider_ids.contains_key("BluefinLocalList") {
                request.path = format!("private-playlist/{}",parent.id);
            }
            request.query.retain(|(key,_)| !matches!(*key,"ParentId"|"SortBy"|"SortOrder"));
        }
        return load_page(&s, request, 0).await;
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
        Shelf::Music => {
            let request=super::music_library::request(s.user,&view.term);
            let result = music_page(&s, Some((request, 0)), saved, view.music_query()).await;
            let result = match result {
                Ok(batch) if view.term.is_empty() && batch.rows.is_empty() && batch.warning.is_empty() => {
                    music_page(&s, Some((super::music_library::latest_songs(s.user), 0)), VecDeque::new(), "").await
                }
                other => other,
            };
            #[cfg(all(target_family="wasm",feature="static-site"))]
            if let Some(filter)=view.term.strip_prefix("music:Playlists|")
                && bluefin_universal::mesh::is_mesh(&s.token)
            {
                let lists=bluefin_universal::mesh::personal_music_lists(&s.token,None).await;
                let Ok(raw)=lists else {return result;};
                let rows:Vec<Value>=serde_json::from_str(&raw).unwrap_or_default();
                let mut personal:Vec<_>=rows.into_iter().filter_map(|v|{
                    let name=v["name"].as_str()?.to_owned();
                    if !name.to_lowercase().contains(&filter.to_lowercase()){return None;}
                    let id=Uuid::parse_str(v["id"].as_str()?).ok()?;
                    let mut item=Item{id,name,kind:"Playlist".into(),overview:format!("{} songs · Saved in this browser",v["count"].as_u64()?),..Item::default()};
                    item.provider_ids.insert("BluefinLocalList".into(),id.to_string());
                    Some(("In this browser".into(),item))
                }).collect();
                if !personal.is_empty() {
                    let mut page=result.unwrap_or_else(|warning|Batch{warning,..Default::default()});
                    personal.append(&mut page.rows);
                    page.rows=personal;
                    return Ok(page);
                }
            }
            return result;
        },
        Shelf::Sports => {
            data.rows = catalog::sports_at(&s, view.sports_at)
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
    if matches!(view.shelf, Shelf::Sports | Shelf::Search)
        && data.rows.iter().any(|(_, i)| i.is_sports == Some(true))
    {
        data.recording = protocol::request(
            &s.base,
            &s.token,
            "GET",
            &format!("Users/{}", s.user),
            &[],
            None,
        )
        .await
        .ok()
        .and_then(|v| {
            let id = Uuid::parse_str(v["Id"].as_str()?).ok()?;
            if id != s.user {
                return None;
            }
            v["Policy"]["EnableLiveTvManagement"].as_bool()
        });
    }
    Ok(data)
}

// Query only the current account. A matching name never authorizes playback.
pub(super) async fn lookup(
    session: Session,
    name: String,
    expected: bluefin_contract::public_catalog::CatalogId,
) -> Reply<Item> {
    // Translations and alternate titles may have no matching text result.
    // Only a returned, typed provider identity can authorize a local action.
    use bluefin_contract::public_catalog::CatalogId;
    let lookup = match expected {
        CatalogId::TmdbMovie(n) => Some(("Movie", format!("Tmdb.{n}"))),
        CatalogId::TmdbSeries(n) => Some(("Series", format!("Tmdb.{n}"))),
        CatalogId::MusicBrainzArtist(n) => Some(("MusicArtist", format!("MusicBrainzArtist.{n}"))),
        CatalogId::MusicBrainzReleaseGroup(n) => {
            Some(("MusicAlbum", format!("MusicBrainzReleaseGroup.{n}")))
        }
        CatalogId::MusicBrainzRelease(n) => Some(("MusicAlbum", format!("MusicBrainzAlbum.{n}"))),
        CatalogId::MusicBrainzRecording(n) => Some(("Audio", format!("MusicBrainzTrack.{n}"))),
        _ => None,
    };
    let matches = |i: &Item| {
        !i.id.is_nil()
            && i.provider_ids.iter().any(|(provider, key)| {
                crate::requests::catalog::library_id(&i.kind, provider, key) == Some(expected)
            })
    };
    if let Some((kind, provider)) = lookup {
        let mut req = Request::items(session.user, kind, None);
        req.query.extend([
            ("AnyProviderIdEquals", provider),
            ("CollapseBoxSetItems", "false".into()),
        ]);
        if let Ok(page) = catalog::page(&session, &req, 0).await
            && let Some(item) = page.items.into_iter().find(matches)
        {
            return Ok(item);
        }
    }
    let results = catalog::search(&session, &name, &Default::default()).await?;
    results
        .shelves
        .into_iter()
        .flat_map(|s| s.page.items)
        .find(matches)
        .ok_or_else(|| "No library match".into())
}

pub(super) fn tile(item: &Item, label: String, current: Shelf, parent: Option<Uuid>) -> Option<Tile> {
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
        "Program" | "LiveTvProgram"
            if current == Shelf::Sports
                || (current == Shelf::Search && item.is_sports == Some(true)) =>
        {
            Shelf::Sports
        }
        "TvChannel" if current == Shelf::Sports => Shelf::Sports,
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
    } else if item.kind == "MusicAlbum" {
        let artists = item.artists.iter().flatten().map(|value| value.trim())
            .filter(|value| !value.is_empty()).collect::<Vec<_>>().join(", ");
        if !artists.is_empty() { artists }
        else { item.album_artist.as_deref().filter(|value| !value.trim().is_empty()).unwrap_or("Album").to_owned() }
    } else if item.kind == "Audio" {
        let details = item.artists.iter().flatten().chain(item.album.iter())
            .map(|s| s.trim()).filter(|s| !s.is_empty())
            .collect::<Vec<_>>().join(" · ");
        if details.is_empty() { "Song".to_owned() } else { details }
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
        title: if shelf == Shelf::Sports
            && let Some(ep) = item
                .episode_title
                .as_deref()
                .map(str::trim)
                .filter(|ep| !ep.is_empty() && !title.contains(ep))
        {
            format!("{title} · {ep}")
        } else {
            title.clone()
        },
        subtitle: if shelf == Shelf::Sports {
            item.channel_name.clone().unwrap_or(subtitle)
        } else {
            subtitle
        },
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
            if let Some(until) = item.verified_until {
                plan["verifiedUntil"] = until.into();
            }
            if let Some(state) = &item.signal_state {
                plan["signalState"] = serde_json::json!(state);
            }
            if matches!(item.kind.as_str(), "Audio" | "MusicAlbum" | "MusicArtist" | "Playlist") {
                plan["genres"] = serde_json::json!(item.genres);
            }
            if item.kind == "Audio" {
                plan["album"] = serde_json::json!(item.album);
                // Only recording evidence crosses into the merged music view.
                plan["recording"] = serde_json::json!({
                    "Id": item.id, "Name": item.name, "Type": item.kind,
                    "Album": item.album, "Artists": item.artists,
                    "ProviderIds": item.provider_ids, "RunTimeTicks": item.run_time_ticks,
                    "IsExplicit": item.is_explicit, "VersionName": item.version_name,
                });
                if let Some(data) = &item.user_data {
                    plan["favorite"] = data.is_favorite.into();
                    if let Some(at) = data
                        .last_played_date
                        .as_deref()
                        .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
                    {
                        plan["playedAt"] = at.timestamp_millis().into();
                    } else if data.played || data.playback_position_ticks > 0 {
                        plan["playedAt"] = 0.into();
                    }
                }
            } else if item.kind == "MusicAlbum"
                && let Some(artists) = &item.artists
            {
                plan["artist"] = artists.join(", ").into();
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

#[cfg(test)]
#[test]
fn only_tune_the_channel_during_the_selected_airing() {
    let now = chrono::Utc::now();
    let channel = Uuid::from_u128(51);
    let mut programme = Item {
        id: Uuid::from_u128(50),
        kind: "Program".into(),
        channel_id: Some(channel),
        start_date: Some(now.to_rfc3339()),
        end_date: Some((now + chrono::Duration::minutes(30)).to_rfc3339()),
        ..Default::default()
    };
    let target = playback_target(&programme, now).unwrap();
    assert_eq!((target.id, target.kind.as_str()), (channel, "TvChannel"));
    let before = now - chrono::Duration::seconds(1);
    assert!(playback_target(&programme, before).is_err());
    assert_eq!(future_channel(&programme, before).unwrap().id, channel);
    assert!(future_channel(&programme, now).is_err());
    assert!(playback_target(&programme, now + chrono::Duration::minutes(30)).is_err());
    programme.channel_id = Some(programme.id);
    assert!(playback_target(&programme, now).is_err());
}

// Tuning the current station is a separate gesture from playing the event.
fn future_channel(item: &Item, now: chrono::DateTime<chrono::Utc>) -> Reply<Item> {
    if matches!(item.kind.as_str(), "Program" | "LiveTvProgram")
        && let Some(start) = item
            .start_date
            .as_deref()
            .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok())
        && start > now
    {
        return playback_target(item, start.to_utc());
    }
    Err("The listing changed. Refresh this game.".into())
}

fn playback_target(item: &Item, now: chrono::DateTime<chrono::Utc>) -> Reply<Item> {
    if !matches!(item.kind.as_str(), "Program" | "LiveTvProgram") {
        return Ok(item.clone());
    }
    let date = |s: &Option<String>| {
        s.as_deref()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    };
    if let (Some(start), Some(end), Some(id)) = (
        date(&item.start_date),
        date(&item.end_date),
        item.channel_id,
    ) && start <= now
        && end > now
        && !id.is_nil()
        && id != item.id
    {
        return Ok(Item {
            id,
            kind: "TvChannel".into(),
            name: item
                .channel_name
                .clone()
                .unwrap_or_else(|| item.name.clone()),
            ..Default::default()
        });
    }
    Err("Check the guide for the current broadcast.".into())
}

#[derive(Default)]
struct LoadProgress {
    sections: u8,
    total: u8,
    sample: Option<(f64, u64)>,
    rate: Option<f64>,
}

impl LoadProgress {
    fn sample(&mut self, now: f64, count: u64) {
        if let Some((at, bytes)) = self.sample {
            if now - at < 750. {
                return;
            }
            self.rate = Some(count.saturating_sub(bytes) as f64 * 1000. / (now - at));
        }
        self.sample = Some((now, count));
    }
}

#[test]
fn library_speed_excludes_prior_bytes_and_stops_on_stall() {
    let mut p = LoadProgress::default();
    p.sample(500., 60_000);
    p.sample(600., 61_000);
    assert_eq!(p.rate, None);
    p.sample(1500., 85_000);
    assert_eq!(p.rate, Some(25_000.));
    p.sample(2500., 85_000);
    assert_eq!(p.rate, Some(0.));
}

#[derive(Default)]
pub struct Library {
    device: bool,
    pub session: Option<Session>,
    read_owner: Option<Session>,
    view: Option<View>,
    request: Option<Job<Batch>>,
    recent: RecentViews,
    tabs: TabReads,
    previews: VecDeque<Job<Batch>>,
    preview_shown: bool,
    progress: LoadProgress,
    opened: bool,
    first_page: bool,
    more: Option<(Request, usize)>,
    saved: VecDeque<Uuid>,
    pub(super) objects: HashMap<Uuid, Item>,
    pub rows: Vec<Tile>,
    pub schedule: super::guide::Schedule,
    pub(super) recording: Option<bool>,
    pub error: String,
    pub ancestors: Vec<Tile>,
    requested_art: std::cell::RefCell<Vec<(Uuid, Uuid)>>,
    waiting: Vec<(Uuid, Job<image::RgbaImage>)>,
    images: HashMap<Uuid, Arc<RenderImage>>,
    failed_art: HashSet<Uuid>,
    recency: VecDeque<Uuid>,
    feature: FeatureArt,
    last_features: VecDeque<FeatureArt>,
}

// Keep only the current and two recently used, session-local backdrops.
// Failures retain the requested ID to avoid retrying on every redraw.
#[derive(Default)]
struct FeatureArt {
    id: Option<Uuid>,
    pending: Option<Job<image::RgbaImage>>,
    image: Option<Arc<RenderImage>>,
    logo_job: Option<Job<image::RgbaImage>>,
    logo: Option<Arc<RenderImage>>,
}
const COVER_SLOTS: usize = 3;

impl Library {
    fn same_owner(&self) -> bool {
        self.session
            .as_ref()
            .zip(self.read_owner.as_ref())
            .is_some_and(|(s, owner)| {
                s.user == owner.user && s.base == owner.base && s.token == owner.token
            })
    }

    pub(super) fn grants_song(&self, tile: &Tile) -> bool {
        self.same_owner()
            && tile.source == if self.device { DEVICE } else { LIBRARY }
            && tile.category == "Audio"
            && tile.action == Action::Play
            && self
                .session
                .as_ref()
                .and_then(Session::music_scope)
                .is_some_and(|scope| tile.plan["musicScope"] == scope)
            && Uuid::parse_str(&tile.id)
                .ok()
                .and_then(|id| self.objects.get(&id))
                .is_some_and(|i| i.kind == "Audio")
    }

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
            let saved = self.last_features.iter().position(|f| f.id == Some(id))
                .and_then(|i| self.last_features.remove(i));
            if self.feature.image.is_some() || self.feature.logo.is_some() {
                self.feature.pending = None;
                self.feature.logo_job = None;
                if self.last_features.len() == 2 {
                    self.last_features.pop_front();
                }
                self.last_features.push_back(std::mem::take(&mut self.feature));
            }
            if let Some(saved) = saved {
                self.feature = saved;
                return;
            }
            let item = &self.objects[&id];
            let episode = item.kind == "Episode";
            let logo_id = if episode { item.series_id } else { Some(id) };
            let logo_job = logo_id.map(|title_id| {
                let session = session.clone();
                let mut job = run(async move {
                    display_art(
                        &session,
                        title_id,
                        "logo",
                        None,
                        protocol::title_logo(&session, title_id),
                    )
                    .await
                });
                job.on_completion(cx, Self::art_ready);
                job
            });
            let session = session.clone();
            // Episodes own their stills. The series only supplies the title.
            let mut job = run(async move {
                let fetch = async {
                    if episode {
                        protocol::artwork(&session, id, false).await
                    } else {
                        protocol::feature_backdrop(&session, id).await
                    }
                };
                let variant = if episode { "still" } else { "feature" };
                display_art(&session, id, variant, Some((1920, 1080)), fetch).await
            });
            job.on_completion(cx, Self::art_ready);
            self.feature = FeatureArt {
                id: Some(id),
                pending: Some(job),
                logo_job,
                ..Default::default()
            };
        }
        self.finish_feature();
    }

    fn finish_feature(&mut self) {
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
        for job in &mut self.previews {
            job.notify_on_completion(cx);
        }
        if let Some(job) = self.request.as_mut() {
            job.notify_on_completion(cx);
        }
        for (_, job) in &mut self.waiting {
            job.on_completion(cx, Self::art_ready);
        }
    }
    pub(super) fn load_progress(&self) -> (u8, u8, f64) {
        (self.progress.sections, self.progress.total, self.progress.rate.unwrap_or(-1.))
    }

    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    pub(super) fn sample_speed(&mut self) {
        if self.busy()
            && let Some(bytes) = self.session.as_ref().and_then(|s| {
                bluefin_universal::mesh::received_bytes(&s.token)
            })
        {
            self.progress.sample(super::motion::now(), bytes);
        }
    }

    pub fn busy(&self) -> bool {
        self.request.is_some()
    }
    pub fn has_more(&self) -> bool {
        (self.more.is_some() || !self.saved.is_empty()) && !self.busy()
    }
    pub fn next(&mut self) {
        if self.busy() {
            return;
        }
        if self.has_more()
            && self.same_owner()
            && let Some(s) = self.session.clone()
        {
            self.first_page = false;
            self.progress = LoadProgress::default();
            let more = self.more.take();
            let saved = std::mem::take(&mut self.saved);
            let query = self
                .view
                .as_ref()
                .map(|v| v.music_query().to_owned())
                .unwrap_or_default();
            self.request = Some(run(
                async move { music_page(&s, more, saved, &query).await },
            ));
        }
    }
    pub(super) fn invalidate_channels(&mut self) {
        self.recent
            .0
            .retain(|(view, _, _)| view.shelf != Shelf::Live);
    }
    pub fn refresh(&mut self) {
        self.tabs = TabReads::default();
        self.last_features.clear();
        self.request = None;
        self.waiting.clear();
        self.schedule.clear_rows();
        self.recent.0.clear();
        self.previews.clear();
        self.preview_shown = false;
        self.feature = FeatureArt::default();
        self.images.clear();
        self.failed_art.clear();
        self.requested_art.get_mut().clear();
        self.recency.clear();
        self.saved.clear();
        self.more = None;
        self.view = None
    }
    #[cfg(all(test,feature="render-tests"))]
    pub(super) fn seed_cover(&mut self, id: Uuid, cover: Arc<RenderImage>) {
        self.images.insert(id, cover);
    }
    #[cfg(all(test, feature = "render-tests"))]
    pub(super) fn deliver_test_cover(
        view: &mut super::Bluefin,
        id: Uuid,
        cx: &mut gpui::Context<super::Bluefin>,
    ) {
        let owner = Session {
            base: Url::parse("https://library.example/").unwrap(),
            user: Uuid::from_u128(112),
            token: "test-session-only".into(),
        };
        // Each sample models a fresh thumbnail arrival. Evict the previous
        // sample before queuing the new read, outside the measured draw.
        view.library.images.remove(&id);
        view.library.recency.retain(|key| *key != id);
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Ok(image::RgbaImage::from_pixel(180, 270, image::Rgba([32, 64, 128, 255])))).unwrap();
        let (cancel, _) = futures_util::future::AbortHandle::new_pair();
        view.library.waiting.push((id, Job {rx, cancel, wake: None}));
        view.library.read_owner = Some(owner.clone());
        view.library.session = Some(owner.clone());
        view.library.session.as_mut().unwrap().user = Uuid::from_u128(113);
        Self::art_ready(view, cx);
        assert!(!view.library.images.contains_key(&id));
        view.library.session = Some(owner);
        Self::art_ready(view, cx);
        assert!(view.library.images.contains_key(&id));
        view.library.session = None;
        view.library.read_owner = None;
    }

    pub fn image(&self, tile: &Tile) -> Option<Arc<RenderImage>> {
        let id = Uuid::parse_str(&tile.id).ok()?;
        let item = self.objects.get(&id);
        let art = item.map(protocol::card_artwork_id).unwrap_or(id);
        if let Some(hit) = self.images.get(&art) {
            return Some(hit.clone());
        }
        // Only the next free slots can start on this paint. Retain no backlog
        // of offscreen IDs. Whole albums share one slot even before decoding.
        if item.is_some() && self.waiting.len() < COVER_SLOTS && !self.failed_art.contains(&art) {
            let mut visible = self.requested_art.borrow_mut();
            if self.waiting.len() + visible.len() < COVER_SLOTS
                && !self.waiting.iter().any(|(key, _)| *key == art)
                && !visible.iter().any(|(_, key)| *key == art)
            {
                visible.push((id, art));
            }
        }
        None
    }
    pub(super) fn retain_match(&mut self, item: Item, shelf: Shelf) -> Option<Tile> {
        let mut row = tile(&item, "In your library".into(), shelf, None)?;
        if item.kind == "Audio" {
            if self.read_owner.is_some() && !self.same_owner() {
                return None;
            }
            let session = self.session.as_ref()?;
            row.plan["musicScope"] = session.music_scope()?.into();
            self.read_owner.get_or_insert_with(|| session.clone());
        }
        if self.device {
            row.source = DEVICE.into();
        }
        self.objects.insert(item.id, item);
        Some(row)
    }

    pub fn play(&self, tile: &Tile) -> Reply<Player> {
        self.start_playback(tile, false)
    }
    pub fn start_playback(&self, tile: &Tile, tune_channel: bool) -> Reply<Player> {
        let session = self
            .session
            .clone()
            .ok_or("Sign in to access this library.")?;
        let item = Uuid::parse_str(&tile.id)
            .ok()
            .and_then(|id| self.objects.get(&id))
            .filter(|i| i.playable())
            .ok_or("Refresh the library and try again.")?;
        if (tile.category == "Audio" || item.kind == "Audio") && !self.grants_song(tile) {
            return Err("Refresh this song in your current library.".into());
        }
        if matches!(item.kind.as_str(), "Program" | "LiveTvProgram" | "TvChannel" | "LiveTvChannel")
            && let Some(reason) = super::sports::watch::signal_notice(
                item.signal_state.as_deref(),
                [Some(item.name.as_str()), item.channel_name.as_deref(), item.episode_title.as_deref()]
                    .into_iter().flatten(),
            )
        {
            return Err(reason.into());
        }
        let now = chrono::Utc::now();
        let item = if tune_channel {
            future_channel(item, now)?
        } else {
            playback_target(item, now)?
        };
        let position = item
            .user_data
            .as_ref()
            .map_or(0., |d| d.playback_position_ticks as f64 / 10_000_000.);
        #[cfg(target_family = "wasm")]
        {
            // The shared transport needs an element only for library playback.
            // Keep the sign-in page and browsing session free of empty players.
            let e = super::host::library_decoder().ok_or("Video playback unavailable")?;
            let direct = super::host::prepare_player(&e, tile);
            #[cfg(feature = "static-site")]
            super::host::playing(&e, &tile.title, &tile.subtitle, false);
            if item.kind == "Audio" && !direct {
                let _ = e.set_attribute("hidden", "");
            } else {
                let _ = e.remove_attribute("hidden");
                let _ = e.set_attribute("playsinline", "");
                if direct && tile.screen_media() {
                    // Fullscreen the page so the decoder and Bluefin controls
                    // stay in one surface, including on touch devices.
                    super::host::television::launch(&e);
                }
            }
        }
        let service = Service::start(session.clone(), false, None);
        service.send(Command::Play(
            Box::new(item),
            Selection {
                position,
                ..Default::default()
            },
            None,
        ));
        Ok(Player::Library(service, session))
    }
    pub fn update(
        &mut self,
        shelf: Shelf,
        term: &str,
        parent: Option<&Tile>,
        sports_at: Option<chrono::DateTime<chrono::Utc>>,
    ) -> bool {
        if self.read_owner.is_some() && !self.same_owner() {
            // Drop pending jobs, issued objects and cached pages together.
            *self = Self {
                device: self.device,
                session: self.session.take(),
                ..Default::default()
            };
        }
        let Some(s) = self.session.as_ref() else {
            return false;
        };
        self.read_owner.get_or_insert_with(|| s.clone());
        let view = View {
            // Both tabs request the same channel directory. Programme
            // windows and DVR actions stay separate from this metadata.
            shelf: if shelf == Shelf::Guide { Shelf::Live } else { shelf },
            sports_at,
            term: if matches!(shelf, Shelf::Search | Shelf::Music) {
                term.trim().to_owned()
            } else {
                String::new()
            },
            parent: parent
                .filter(|t| matches!(t.source.as_str(), LIBRARY | DEVICE))
                .and_then(|p| Uuid::parse_str(&p.id).ok()),
        };
        let mut local = None;
        let now = super::motion::now();
        // Poll retained reads even when a different tab is visible. A failed
        // background read never overwrites the visible page or its status.
        let mut completed = Vec::new();
        self.tabs.pending.retain(|(key, job)| {
            let Some(result) = job.poll() else { return true };
            if let Ok(batch) = result {
                completed.push((key.clone(), batch));
            }
            false
        });
        for (key, batch) in completed {
            self.recent.put(&key, &batch, now);
            self.tabs.warm_covers(&key, &batch);
        }
        if self.view.as_ref() != Some(&view) {
            if self.first_page && let Some(old) = self.view.as_ref().filter(|v| v.tab())
                && let Some(job) = self.request.take()
            {
                self.tabs.pending.push((old.clone(), job));
            }
            let cold = !self.opened;
            self.opened = true;
            self.previews.clear();
            self.preview_shown = false;
            self.first_page = true;
            self.progress = LoadProgress::default();
            let parent_item = view.parent.and_then(|id| self.objects.get(&id)).cloned();
            let session = s.clone();
            self.view = Some(view.clone());
            self.rows.clear();
            self.recording = None;
            self.more = None;
            self.saved.clear();
            self.error.clear();
            self.requested_art.get_mut().clear();
            // A transient cover miss must not follow the viewer across pages.
            self.failed_art.clear();
            self.waiting.clear();
            self.objects.retain(|id, _| {
                Some(*id) == view.parent || self.ancestors.iter().any(|t| t.id == id.to_string())
            });
            let lookup = view.clone();
            if !cold && (parent.is_none() || parent_item.is_some()) {
                local = self.recent.get(&view, super::motion::now());
            }
            if view.shelf == Shelf::Live && local.is_none() {
                self.schedule.clear_rows();
            }
            self.request = if local.is_some()
                || (parent.is_some() && parent_item.is_none())
                || (view.parent.is_none()
                    && !view.tab()
                    && !matches!(shelf, Shelf::Search | Shelf::Sports | Shelf::Music))
                || (view.parent.is_none() && shelf == Shelf::Search && view.term.is_empty())
            {
                None
            } else if let Some(job) = self.tabs.take(&view) {
                Some(job)
            } else {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                let first = if shelf == Shelf::Home
                    && parent.is_none()
                    && bluefin_universal::mesh::is_mesh(&session.token)
                {
                    // Saved rows and each of the three independent Home
                    // sections can arrive before the final ordered batch.
                    // Three independent reads followed by recommendations.
                    self.progress.total = 4;
                    let mut updates = VecDeque::new();
                    for _ in 0..4 {
                        let (tx, rx) = futures_channel::oneshot::channel();
                        self.previews.push_back(run(async move {
                            rx.await.map_err(|_| "No preview".to_owned())
                        }));
                        updates.push_back(tx);
                    }
                    Some(updates)
                } else {
                    None
                };
                let saved = lookup.saved_songs(&session);
                Some(run(async move {
                    #[cfg(all(target_family = "wasm", feature = "static-site"))]
                    if let Some(first) = first {
                        return mesh_home(session, cold, first).await;
                    }
                    if (lookup.shelf == Shelf::Search && !lookup.term.is_empty()) || (lookup.shelf == Shelf::Music && lookup.term.split_once('|').is_some_and(|(_,q)| !q.is_empty())) {
                        #[cfg(not(target_family = "wasm"))]
                        tokio::time::sleep(std::time::Duration::from_millis(240)).await;
                        #[cfg(target_family = "wasm")]
                        super::host::delay(240).await;
                    }
                    fetch(session, lookup, parent_item, saved).await
                }))
            };
            if !cold && self.request.is_some() && let Some(saved) = self.recent.preview(&view, now) {
                self.preview_shown = true;
                local = Some(saved);
            }
        }
        let network = self.request.as_ref().and_then(Job::poll);
        let fresh = network.is_some();
        if fresh {
            self.request = None;
            self.previews.clear();
        } else {
            // Completion notifications may coalesce. Consume all the rows
            // that are ready, preserving already displayed item identities.
            while let Some(result) = self.previews.front().and_then(Job::poll) {
                self.previews.pop_front();
                if let Ok(preview) = result {
                    if !preview.from_snapshot {
                        self.progress.sections = (self.progress.sections + 1).min(3);
                    }
                    if preview.rows.is_empty() {
                        continue;
                    }
                    self.preview_shown = true;
                    local
                        .get_or_insert_with(Batch::default)
                        .rows
                        .extend(preview.rows);
                }
            }
        }
        if let Some(mut result) = network.or_else(|| local.map(Ok)) {
            if fresh && self.preview_shown {
                self.preview_shown = false;
                // Empty transient refreshes must not wipe the user's already
                // verified Home. Explicit permission errors still clear it.
                if let Ok(batch) = &mut result
                    && !batch.warning.is_empty()
                {
                    // Preserve authorized items from missing sections only.
                    // An explicit account refusal goes through Err below.
                    let labels = batch
                        .rows
                        .iter()
                        .map(|(s, _)| s.clone())
                        .collect::<HashSet<_>>();
                    for tile in &self.rows {
                        if !labels.contains(&tile.source_title)
                            && let Ok(id) = Uuid::parse_str(&tile.id)
                            && let Some(item) = self.objects.get(&id)
                        {
                            batch.rows.push((tile.source_title.clone(), item.clone()));
                        }
                    }
                }
                self.rows.clear();
                self.objects.clear();
                self.waiting.retain(|(id, _)| {
                    result
                        .as_ref()
                        .is_ok_and(|batch| batch.rows.iter().any(|(_, item)| protocol::card_artwork_id(item) == *id))
                });
            }
            match result {
                Err(e) => {
                    self.recent.0.clear();
                    self.tabs = TabReads::default();
                    self.error = e;
                }
                Ok(batch) => {
                    if !self.busy() && view.tab() && shelf == Shelf::Home && batch.warning.is_empty() {
                        self.tabs.next.get_or_insert(0);
                    }
                    if fresh && self.first_page {
                        self.recent.put(&view, &batch, super::motion::now());
                        #[cfg(all(target_family = "wasm", feature = "static-site"))]
                        if shelf == Shelf::Home
                            && view.parent.is_none()
                            && !batch.from_snapshot
                            && !batch.rows.is_empty()
                            && bluefin_universal::mesh::is_mesh(&s.token)
                            && let Ok(rows) = serde_json::to_string(&serde_json::json!({
                                "rows": &batch.rows[..batch.rows.len().min(128)],
                                "complete": batch.warning.is_empty() && batch.rows.len() <= 128,
                            }))
                        {
                            let handle = s.token.clone();
                            schedule(async move {
                                bluefin_universal::mesh::home_preview(&handle, Some(rows)).await;
                            });
                        }
                    }
                    self.recording = batch.recording.or(self.recording);
                    self.more = batch.more;
                    self.saved = batch.saved;
                    self.error = batch.warning;
                    let scope = batch
                        .rows
                        .iter()
                        .any(|(_, i)| i.kind == "Audio")
                        .then(|| s.music_scope())
                        .flatten();
                    let playlist = view
                        .parent
                        .and_then(|id| self.objects.get(&id))
                        .is_some_and(|i| i.kind == "Playlist");
                    for (label, mut item) in batch.rows {
                        if view.shelf == Shelf::Live {
                            self.schedule.seed_channel(&mut item);
                        }
                        if item.id.is_nil() || (playlist && item.kind != "Audio") {
                            continue;
                        }
                        if let Some(existing) = self.objects.get(&item.id) {
                            // Repeated entries share one authorized playback
                            // object. Only ordered playlists repeat their rows.
                            if playlist
                                && existing.kind == "Audio"
                                && let Some(mut t) = tile(existing, label, shelf, view.parent)
                                && let Some(scope) = &scope
                            {
                                t.plan["musicScope"] = scope.clone().into();
                                if self.device {
                                    t.source = DEVICE.into();
                                }
                                self.rows.push(t);
                            }
                            continue;
                        }
                        if let Some(mut t) = tile(&item, label, shelf, view.parent) {
                            if item.kind == "Audio" {
                                let Some(scope) = &scope else { continue };
                                t.plan["musicScope"] = scope.clone().into();
                            }
                            if self.device {
                                t.source = DEVICE.into();
                            }
                            let art = protocol::card_artwork_id(&item);
                            if self.images.contains_key(&art) {
                                self.recency.retain(|k| *k != art);
                                self.recency.push_back(art);
                            }
                            self.objects.insert(item.id, item);
                            self.rows.push(t);
                        }
                    }
                }
            }
        }
        self.finish_covers();
        self.busy() || !self.waiting.is_empty()
    }

    // Pixel arrivals cannot change the geometry of a card. Re-running
    // synchronize() here invalidates the virtual list and lays out the
    // entire library for each cover. Only consume current-session jobs,
    // including siblings already complete in this event-loop turn.
    fn art_ready(view: &mut super::Bluefin, cx: &mut gpui::Context<super::Bluefin>) {
        let mut repaint = false;
        for library in [&mut view.library, &mut view.on_device] {
            if !library.same_owner() {
                continue;
            }
            let pending = library.feature.pending.is_some();
            let logo = library.feature.logo_job.is_some();
            let covers = library.waiting.len();
            library.finish_feature();
            library.finish_covers();
            repaint |= pending != library.feature.pending.is_some()
                || logo != library.feature.logo_job.is_some()
                || covers != library.waiting.len();
        }
        if repaint {
            cx.notify();
        }
    }

    fn finish_covers(&mut self) {
        self.waiting.retain(|(id, job)| {
            let Some(response) = job.poll() else {
                return true;
            };
            if let Ok(bytes) = response {
                // Decoded pixels stay in this session. Only the encrypted
                // compressed original may be reused by a remembered account.
                if self.recency.len() >= 96
                    && let Some(old) = self.recency.pop_front()
                {
                    self.images.remove(&old);
                }
                self.recency.push_back(*id);
                self.images.insert(*id, image_for(bytes));
                self.failed_art.remove(id);
            } else {
                if self.failed_art.len() >= 96
                    && let Some(old) = self.failed_art.iter().next().copied()
                { self.failed_art.remove(&old); }
                self.failed_art.insert(*id);
            }
            false
        });
    }

    /// Called after the visible render has reserved artwork slots. Never
    /// compete with the first Home rows, foreground navigation or playback.
    pub(super) fn prepare_tabs(&mut self, live: bool, cx: &mut gpui::Context<super::Bluefin>) {
        if self.tabs.next.is_none() || self.busy() || !self.error.is_empty()
            || self.feature.pending.is_some() || self.feature.logo_job.is_some()
            || !self.view.as_ref().is_some_and(View::tab)
        {
            return;
        }
        let Some(session) = self.session.as_ref() else { return };
        // At most one speculative catalog read. Keep the first image slot
        // for the active page and never place warm art ahead of visible work.
        if self.tabs.pending.is_empty() && self.waiting.len() < COVER_SLOTS
            && let Some(view) = self.tabs.next_view(&mut self.recent, live, super::motion::now()) {
            let mut job = run(fetch(session.clone(), view.clone(), None, VecDeque::new()));
            job.notify_on_completion(cx);
            self.tabs.pending.push((view, job));
        }
        if self.waiting.is_empty() {
            while let Some(item) = self.tabs.covers.pop_front() {
                let art = protocol::card_artwork_id(&item);
                if self.images.contains_key(&art) || self.failed_art.contains(&art) { continue; }
                self.waiting.push((art, Self::cover_job(session.clone(), item, art)));
                self.notify_on_completion(cx);
                break;
            }
        }
    }

    /// Only start requests for art used by the current render. Rows outside
    /// the virtualized viewport stay eligible until scrolled into view.
    pub(super) fn load_visible_art(&mut self, cx: &mut gpui::Context<super::Bluefin>) {
        let Some(s) = self.session.as_ref() else {
            return;
        };
        for (id, requested) in self.requested_art.get_mut().drain(..) {
            if self.waiting.len() >= COVER_SLOTS {
                break;
            }
            let Some(item) = self.objects.get(&id).cloned() else { continue };
            let art = protocol::card_artwork_id(&item);
            if art != requested || self.images.contains_key(&art) || self.failed_art.contains(&art) || self.waiting.iter().any(|(other, _)| *other == art) {
                continue;
            }
            self.waiting.push((art, Self::cover_job(s.clone(), item, art)));
        }
        self.notify_on_completion(cx);
    }

    fn cover_job(session: Session, item: Item, art: Uuid) -> Job<image::RgbaImage> {
            let kind = item.kind.as_str();
            let wide = matches!(kind, "Video" | "MusicVideo");
            let poster = matches!(kind, "Movie" | "Series");
            run(async move {
                    let music = matches!(item.kind.as_str(), "Audio" | "MusicAlbum" | "MusicArtist" | "Playlist");
                    let size = if poster { (384, 576) } else if music { (384, 384) } else { THUMBNAIL };
                    let fetch = |wide| {
                        let session = &session;
                        let item = &item;
                        async move {
                            let variant = match (wide, poster) {
                                (true, _) => "wide",
                                (_, true) => "poster",
                                _ => "card",
                            };
                            display_art(
                                session,
                                art,
                                variant,
                                Some(size),
                                protocol::item_card_artwork(session, item, wide, poster),
                            )
                            .await
                        }
                    };
                    match fetch(wide).await {
                        Err(_) if wide || poster => fetch(!wide).await,
                        result => result,
                    }
                })
    }
}

const ART_EDGE: u32 = 4096;
const ART_MEMORY: u64 = 32 * 1024 * 1024;
pub(super) const THUMBNAIL: (u32, u32) = (512, 320);

// Browser decoders can resize a JPEG asynchronously. Only hand them a
// bounded raster whose orientation and aspect we can preserve. PNG logos,
// small covers and other formats keep their existing pixel/alpha path.
#[cfg(any(target_family = "wasm", test))]
fn jpeg_target(bytes: &[u8], (width, height): (u32, u32)) -> Option<(u32, u32)> {
    use image::{ImageDecoder, codecs::jpeg::JpegDecoder, metadata::Orientation};
    if !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return None;
    }
    let mut decoder = JpegDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || w.max(h) > ART_EDGE
        || u64::from(w) * u64::from(h) * 4 > ART_MEMORY
        || (w <= width && h <= height)
        || decoder.orientation().ok()? != Orientation::NoTransforms
    {
        return None;
    }
    let scale = (width as f64 / w as f64).min(height as f64 / h as f64);
    let fit = |n: u32| (n as f64 * scale).round().max(1.) as u32;
    Some((fit(w), fit(h)))
}

#[cfg(target_family = "wasm")]
async fn browser_jpeg(bytes: &[u8], size: (u32, u32)) -> Option<image::RgbaImage> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = r#"
        // Some decoders accept size hints but return the entire source. Use
        // that first frame, then avoid a full decode and canvas readback on every cover.
        let subsamples = true
        export function hasJpegDecoder() {
            return subsamples && typeof ImageDecoder === 'function' && typeof OffscreenCanvas === 'function'
        }
        export async function resizedJpeg(bytes, width, height) {
            const decoder = new ImageDecoder({
                type:'image/jpeg', data:bytes, desiredWidth:width, desiredHeight:height
            })
            let timer
            try {
                const deadline = new Promise((_, reject) => {
                    timer = setTimeout(() => {
                        subsamples = false
                        reject(Error('Artwork timeout'))
                    }, 2500)
                })
                const {image} = await Promise.race([decoder.decode(), deadline])
                try {
                    if (image.displayWidth >= width * 2 || image.displayHeight >= height * 2) {
                        subsamples = false
                    }
                    const ctx = new OffscreenCanvas(width, height).getContext('2d', {alpha:false, willReadFrequently:true})
                    ctx.imageSmoothingQuality = 'high'
                    ctx.drawImage(image, 0, 0, width, height)
                    return new Uint8Array(ctx.getImageData(0, 0, width, height).data.buffer)
                } finally { image.close() }
            } finally {
                clearTimeout(timer)
                decoder.close()
            }
        }
    "#)]
    extern "C" {
        #[wasm_bindgen(js_name=hasJpegDecoder)]
        fn has_jpeg_decoder() -> bool;
        #[wasm_bindgen(catch,js_name=resizedJpeg)]
        async fn resized_jpeg(
            bytes: &[u8],
            width: u32,
            height: u32,
        ) -> Result<js_sys::Uint8Array, JsValue>;
    }
    if !has_jpeg_decoder() {
        return None;
    }
    let (w, h) = jpeg_target(bytes, size)?;
    let rgba = resized_jpeg(bytes, w, h).await.ok()?;
    image::RgbaImage::from_raw(w, h, rgba.to_vec())
}

// A decoder can return a frame even when a JPEG was interrupted. Detect
// repeated horizontal chroma bands, not simply the presence of green (sports
// and nature artwork often have legitimately green backgrounds).
fn damaged_scanlines(frame: &image::RgbaImage) -> bool {
    let (w, h) = frame.dimensions();
    if w < 32 || h < 64 {
        return false;
    }
    let mut last = None;
    let mut bands = 0;
    let mut green_rows = 0;
    for y in 0..h {
        let mut min = u8::MAX;
        let mut max = 0;
        for x in 1..=12 {
            let [r, g, b, _] = frame.get_pixel(x * w / 13, y).0;
            if g < 105 || g.saturating_sub(r.max(b)) < 62 {
                min = 0;
                break;
            }
            min = min.min(g);
            max = max.max(g);
        }
        if min == 0 || max - min > 12 {
            last = None;
            continue;
        }
        green_rows += 1;
        if last.is_some_and(|v: u8| v.abs_diff(min) > 35) {
            bands += 1;
        }
        last = Some(min);
    }
    bands >= 8 && green_rows * 2 > h
}

// The network future stays unpolled on a hit, so cached artwork does not
// consume a media request slot or queue behind another thumbnail.
async fn display_art(
    _session: &Session,
    _id: Uuid,
    _variant: &'static str,
    size: Option<(u32, u32)>,
    fetch: impl Future<Output = Reply<Vec<u8>>>,
) -> Reply<image::RgbaImage> {
    let decode = |bytes| async move {
        match size {
            Some(bounds) => load_artwork(bytes, bounds).await,
            None => super::cinema::decode_logo(bytes),
        }
    };
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    let handle = bluefin_universal::mesh::is_mesh(&_session.token).then_some(&_session.token);
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    if let Some(token) = handle
        && let Some(bytes) = bluefin_universal::mesh::saved_art(token, _id, _variant, None).await
        && let Ok(image) = decode(bytes).await
    {
        return Ok(image);
    }
    let bytes = fetch.await?;
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    if let Some(token) = handle.filter(|_| {
        let kib = if matches!(_variant, "feature" | "logo" | "still") { 768 } else { 160 };
        bytes.len() <= kib * 1024
    }) {
        let image = decode(bytes.clone()).await?;
        let token = token.clone();
        schedule(async move {
            bluefin_universal::mesh::saved_art(&token, _id, _variant, Some(bytes)).await;
        });
        return Ok(image);
    }
    decode(bytes).await
}

pub(super) async fn load_artwork(bytes: Vec<u8>, size: (u32, u32)) -> Reply<image::RgbaImage> {
    let jpeg = bytes.starts_with(&[0xff, 0xd8, 0xff]);
    if jpeg && !bytes.windows(2).rev().any(|marker| marker == [0xff, 0xd9]) {
        return Err("Incomplete artwork".into());
    }
    #[cfg(target_family = "wasm")]
    if let Some(image) = browser_jpeg(&bytes, size).await
        && !damaged_scanlines(&image)
    {
        return Ok(image);
    }
    let image = decode_artwork(bytes, size)?;
    if jpeg && damaged_scanlines(&image) {
        return Err("Damaged artwork".into());
    }
    Ok(image)
}

#[test]
fn reject_repeated_corrupt_scanlines_without_hiding_green_art() {
    let green = image::Rgba([55, 230, 60, 255]);
    let mut image = image::RgbaImage::from_pixel(256, 384, green);
    assert!(!damaged_scanlines(&image));
    for (_, y, p) in image.enumerate_pixels_mut() {
        if y % 16 < 8 {
            *p = image::Rgba([40, 133, 60, 255]);
        }
    }
    assert!(damaged_scanlines(&image));
    assert!(!damaged_scanlines(
        &decode_artwork(include_bytes!("../assets/sintel.jpg").to_vec(), THUMBNAIL).unwrap()
    ));
}

pub(super) fn decode_artwork(
    bytes: Vec<u8>,
    (width, height): (u32, u32),
) -> Reply<image::RgbaImage> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "Unsupported artwork")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(ART_EDGE);
    limits.max_image_height = Some(ART_EDGE);
    limits.max_alloc = Some(ART_MEMORY);
    r.limits(limits);
    let picture = r.decode().map_err(|_| "Unsupported artwork")?;
    if picture.width() <= width && picture.height() <= height {
        return Ok(picture.into_rgba8());
    }
    Ok(picture.thumbnail(width, height).into_rgba8())
}

#[test]
fn jpeg_resize_only_targets_bounded_downscales_and_preserves_shape() {
    let wide = include_bytes!("../assets/sintel.jpg");
    assert_eq!(jpeg_target(wide, THUMBNAIL), Some((512, 218)));
    assert_eq!(jpeg_target(wide, (1920, 1080)), None);
    assert_eq!(
        jpeg_target(include_bytes!("../assets/bunny.webp"), THUMBNAIL),
        None
    );
    assert_eq!(jpeg_target(&[0xff, 0xd8, 0xff, 0xc0], THUMBNAIL), None);
    let mut oversized = wide.to_vec();
    let sof = oversized
        .windows(2)
        .position(|w| w == [0xff, 0xc0])
        .unwrap();
    oversized[sof + 5..sof + 9].copy_from_slice(&[0x10, 0, 0x10, 0]);
    assert_eq!(jpeg_target(&oversized, THUMBNAIL), None);
}

#[cfg(all(test, not(target_family = "wasm")))]
mod music_tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        time::Duration,
    };

    fn song(id: u128) -> Item {
        Item {
            id: Uuid::from_u128(id),
            name: "Same title".into(),
            kind: "Audio".into(),
            artists: Some(vec!["Performer".into()]),
            album: Some("Recording".into()),
            is_explicit: Some(false),
            version_name: Some("Live".into()),
            ..Default::default()
        }
    }

    fn account() -> Session {
        Session {
            base: Url::parse("https://library.example/").unwrap(),
            user: Uuid::from_u128(112),
            token: "test-session-only".into(),
        }
    }

    #[test]
    fn album_tiles_keep_album_artist_and_genres_without_invented_credits() {
        let item=Item{id:Uuid::from_u128(81),name:"Album".into(),kind:"MusicAlbum".into(),
            album_artist:Some("Album performer".into()),genres:Some(vec!["Jazz".into()]),..Default::default()};
        let row=tile(&item,String::new(),Shelf::Music,None).unwrap();
        assert_eq!(row.subtitle,"Album performer");
        assert_eq!(row.plan["genres"],json!(["Jazz"]));
    }

    #[test]
    fn flat_music_libraries_fall_back_once_from_empty_albums_to_bounded_songs() {
        let server=TcpListener::bind("127.0.0.1:0").unwrap();
        let mut s=account(); s.base=Url::parse(&format!("http://{}/",server.local_addr().unwrap())).unwrap();
        let task=std::thread::spawn(move || {
            for (index,stream) in server.incoming().take(2).enumerate() {
                let mut stream=stream.unwrap(); stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader=BufReader::new(&stream); let mut line=String::new(); reader.read_line(&mut line).unwrap();
                let query=line.split_whitespace().nth(1).unwrap().split_once('?').unwrap().1;
                let fields=url::form_urlencoded::parse(query.as_bytes()).collect::<HashMap<_,_>>();
                assert_eq!(fields["IncludeItemTypes"],if index==0 {"MusicAlbum"}else{"Audio"});
                assert_eq!(fields["Limit"],catalog::PAGE_SIZE.to_string());
                loop { let mut header=String::new(); reader.read_line(&mut header).unwrap(); if header=="\r\n"{break;} }
                let body=if index==0 {json!({"Items":[],"TotalRecordCount":0})}
                    else {json!({"Items":[song(1)],"TotalRecordCount":1})}.to_string();
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",body.len(),body).unwrap();
            }
        });
        let result=tokio::runtime::Runtime::new().unwrap().block_on(fetch(s,View::root(Shelf::Music),None,VecDeque::new())).unwrap();
        task.join().unwrap(); assert_eq!(result.rows.len(),1); assert_eq!(result.rows[0].1.kind,"Audio");
    }

    #[test]
    fn retained_music_only_requests_visible_covers_and_songs_share_the_album_pixels() {
        let mut library=Library{session:Some(account()),..Default::default()};
        let album=Uuid::from_u128(91);
        let mut item=song(1); item.album_id=Some(album);
        let row=library.retain_match(item.clone(),Shelf::Music).unwrap();
        assert!(library.requested_art.borrow().is_empty());
        library.retain_match(item,Shelf::Music).unwrap();
        let mut sibling = song(2);
        sibling.album_id = Some(album);
        let second = library.retain_match(sibling, Shelf::Music).unwrap();
        assert!(library.image(&row).is_none());
        assert!(library.image(&second).is_none());
        assert!(library.image(&row).is_none());
        assert_eq!(*library.requested_art.borrow(),[(Uuid::from_u128(1), album)]);
        let cover=image_for(image::RgbaImage::from_pixel(8,8,image::Rgba([15,60,90,255])));
        library.images.insert(album,cover.clone());
        assert!(Arc::ptr_eq(&library.image(&row).unwrap(),&cover));
        let album_row=library.retain_match(Item{id:album,kind:"MusicAlbum".into(),..Default::default()},Shelf::Music).unwrap();
        assert!(Arc::ptr_eq(&library.image(&album_row).unwrap(),&cover));
        library.images.clear(); library.requested_art.borrow_mut().clear();
        assert!(library.image(&row).is_none());
        assert_eq!(*library.requested_art.borrow(),[(Uuid::from_u128(1), album)],"evicted covers become eligible again");
        library.failed_art.insert(album); library.requested_art.borrow_mut().clear();
        assert!(library.image(&row).is_none());
        assert!(library.requested_art.borrow().is_empty(),"failed art cannot loop on every paint");
        library.refresh();
        assert!(library.failed_art.is_empty() && library.requested_art.borrow().is_empty());
    }

    #[test]
    fn only_free_slots_take_visible_work_and_new_paints_have_priority() {
        let mut library = Library {session: Some(account()), ..Default::default()};
        let rows: Vec<_> = (1..=100).map(|i| {
            let mut track = song(i);
            track.album_id = Some(Uuid::from_u128(200 + i));
            library.retain_match(track, Shelf::Music).unwrap()
        }).collect();
        assert!(library.requested_art.borrow().is_empty());
        for t in &rows { library.image(t); }
        assert_eq!(library.requested_art.borrow().len(), COVER_SLOTS);
        library.requested_art.get_mut().clear();
        library.waiting.push((Uuid::from_u128(300), run(std::future::pending())));
        for t in rows.iter().rev() { library.image(t); }
        let visible = library.requested_art.borrow();
        assert_eq!(visible.len(), COVER_SLOTS - 1);
        assert_eq!(visible[0].0, Uuid::from_u128(99));
    }

    #[test]
    fn music_grants_are_scoped_to_current_source_account_and_session() {
        let mut library = Library::default();
        library.session = Some(account());
        let row = library.retain_match(song(1), Shelf::Music).unwrap();
        assert!(library.grants_song(&row));
        assert_eq!(row.plan["recording"]["VersionName"], "Live");
        assert_eq!(row.plan["recording"]["IsExplicit"], false);
        assert_eq!(row.plan["recording"]["Artists"], json!(["Performer"]));
        let mut forged = row.clone();
        forged.source = DEVICE.into();
        assert!(!library.grants_song(&forged));
        let pending = run(std::future::pending());
        let cancel = pending.cancel.clone();
        library.request = Some(pending);
        library.session.as_mut().unwrap().token = "replacement".into();
        assert!(!library.grants_song(&row));
        assert!(library.play(&row).is_err());
        library.update(Shelf::Books, "", None, None);
        assert!(cancel.is_aborted() && library.objects.is_empty());
        let current = library.retain_match(song(1), Shelf::Music).unwrap();
        assert_eq!(row.plan["musicScope"], current.plan["musicScope"]);
        library.session.as_mut().unwrap().user = Uuid::from_u128(221);
        library.update(Shelf::Books, "", None, None);
        let other = library.retain_match(song(1), Shelf::Music).unwrap();
        assert!(library.grants_song(&other));
        assert!(!library.grants_song(&row));
        assert!(library.play(&row).is_err());
        library.session = None;
        library.update(Shelf::Books, "", None, None);
        assert!(library.objects.is_empty() && !library.grants_song(&other));
    }

    #[test]
    fn music_pages_are_fresh_and_repeat_playlist_occurrences_share_only_the_grant() {
        let mut library = Library::default();
        let s = account();
        library.session = Some(s.clone());
        library.read_owner = Some(s);
        let parent = library
            .retain_match(
                Item {
                    id: Uuid::from_u128(3),
                    kind: "Playlist".into(),
                    ..Default::default()
                },
                Shelf::Music,
            )
            .unwrap();
        let mut view = View::root(Shelf::Music);
        view.parent = Some(Uuid::from_u128(3));
        library.view = Some(view.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        let (_, wake) = futures_channel::oneshot::channel();
        let (cancel, _) = futures_util::future::AbortHandle::new_pair();
        library.request = Some(Job {
            rx,
            wake: Some(wake),
            cancel,
        });
        tx.send(Ok(Batch {
            rows: [1, 2, 1]
                .into_iter()
                .map(|id| (String::new(), song(id)))
                .collect(),
            ..Default::default()
        }))
        .unwrap();
        library.update(Shelf::Music, "", Some(&parent), None);
        assert_eq!(
            library
                .rows
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            [
                song(1).id.to_string(),
                song(2).id.to_string(),
                song(1).id.to_string()
            ]
        );
        assert!(library.rows.iter().all(|r| library.grants_song(r)));
        assert_eq!(library.objects.len(), 3);
        for lane in [Lane::Recent, Lane::Favorites, Lane::Playlists, Lane::Songs] {
            view.parent = None;
            view.term = lane.term("track");
            library.recent.put(&view, &Batch::default(), 0.);
            assert!(!view.tab() && library.recent.get(&view, 1.).is_none());
        }
    }

    // Real transport on a disposable loopback socket. Never send a saved
    // ID to the provider's filter request, or request the whole library.
    #[test]
    fn music_pages_resolve_only_a_bounded_set_of_fresh_playable_recordings() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut s = account();
        s.base = Url::parse(&format!("http://{}/", server.local_addr().unwrap())).unwrap();
        let listener = std::thread::spawn(move || {
            let mut lookups = 0;
            for stream in server.incoming().take(2) {
                let mut stream = stream.unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.starts_with("GET /Items?"));
                let query = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap()
                    .split_once('?')
                    .unwrap()
                    .1;
                let fields =
                    url::form_urlencoded::parse(query.as_bytes()).collect::<HashMap<_, _>>();
                assert_eq!(fields["UserId"], account().user.to_string());
                assert_eq!(fields["SearchTerm"], "title");
                assert_eq!(fields["IncludeItemTypes"], "Audio");
                assert_eq!(fields["Limit"], catalog::PAGE_SIZE.to_string());
                let data = if let Some(ids) = fields.get("Ids") {
                    lookups += 1;
                    assert_eq!(ids.split(',').count(), catalog::PAGE_SIZE - 1);
                    assert!(!fields.contains_key("Filters"));
                    json!({"Items":[song(3), song(1), song(900),
                        {"Id":song(2).id, "Type":"Audio","PlayAccess":"None"},
                        {"Id":song(4).id, "Type":"Audio","CanPlay":false},
                        {"Id":song(5).id, "Type":"Audio","IsMissing":true},
                        {"Id":song(6).id, "Type":"Audio","IsPlaceHolder":true},
                        {"Id":song(7).id, "Type":"Movie"}]})
                } else {
                    assert_eq!(fields["Filters"], "IsFavorite");
                    json!({"Items":[{"Id":song(800).id,"Name":"Server title","Type":"Audio",
                        "UserData":{"IsFavorite":true}}], "TotalRecordCount":2})
                }
                .to_string();
                let mut header = String::new();
                while reader.read_line(&mut header).unwrap() != 0 {
                    if header == "\r\n" {
                        break;
                    }
                    header.clear();
                }
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    data.len(),
                    data
                )
                .unwrap();
            }
            assert_eq!(lookups, 1);
        });
        let mut view = View::root(Shelf::Music);
        view.term = Lane::Favorites.term("title");
        let saved = (1..=59).chain([1, 61]).map(Uuid::from_u128).collect();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let batch = rt.block_on(fetch(s, view, None, saved)).unwrap();
        assert!(batch.warning.is_empty(), "{}", batch.warning);
        assert_eq!(
            batch.rows.iter().map(|(_, i)| i.id).collect::<Vec<_>>(),
            [song(800).id, song(1).id, song(3).id, song(1).id]
        );
        assert_eq!(batch.saved, [song(61).id]);
        assert_eq!(batch.more.unwrap().1, 1);
        listener.join().unwrap();
    }
}
