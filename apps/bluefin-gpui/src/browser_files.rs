//! User-selected media, with an optional encrypted copy in this browser.
use super::{Bluefin, Context, Shelf, Tile, catalog::Action, instance};
use wasm_bindgen::prelude::*;

pub const SOURCE: &str = "browser-files";
pub const CARD: &str = "library-card";

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_name = bluefinVideoSettings)]
    pub fn video_settings(video: Option<web_sys::HtmlVideoElement>, library: &str) -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(catch, js_name = bluefinOpenLibraries)]
    fn open_libraries(focus: &str) -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(js_name = bluefinLibraryRows)]
    fn library_rows() -> String;
    #[wasm_bindgen(js_name = bluefinLibraryEnded)]
    fn library_ended(handle: &str) -> js_sys::Promise;
    #[wasm_bindgen(js_name = bluefinLibraryRelease)]
    pub(super) fn release_library(handle: &str);
    #[wasm_bindgen(catch, js_name = bluefinLibraryText)]
    pub(super) fn take_text(handle: &str) -> Result<String, JsValue>;
    #[wasm_bindgen(catch, js_name = bluefinLibraryMedia)]
    pub(super) fn library_media(handle: &str) -> Result<String, JsValue>;
    #[wasm_bindgen(catch, js_name = bluefinLibraryAttach)]
    pub(super) fn attach_library(handle: &str, media: &web_sys::HtmlVideoElement) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = bluefinLibrarySummary)]
    pub fn library_summary() -> String;
}

#[wasm_bindgen(module = "/site/files.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = readInvitation)]
    pub async fn read_invitation() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = readTextFile)]
    pub async fn read_text_file(id: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = filesRevision)]
    fn files_revision() -> u32;
    #[wasm_bindgen(js_name = fileRows)]
    fn file_rows() -> String;
    #[wasm_bindgen(catch, js_name = restoreFiles)]
    fn restore_files() -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(js_name = requestSettings)]
    pub fn request_settings();
    #[wasm_bindgen(js_name = setStorageHost)]
    fn set_storage_host(handler: JsValue, scope: &str, discover: JsValue);
    #[wasm_bindgen(catch, js_name = storageSettings)]
    fn storage_settings() -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(catch, js_name = chooseFiles)]
    fn choose_files(x: f32, y: f32) -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(catch, js_name = openFile)]
    pub fn open_file(id: &str) -> Result<String, JsValue>;
    #[wasm_bindgen(js_name = releaseFile)]
    pub fn release_file(url: &str);
}

#[derive(Default)]
pub struct Files {
    pub rows: Vec<Tile>,
    pub loans: Vec<Tile>,
    cards: Option<instance::Job<Option<Launch>>>,
    deadline_tick: bool,
    pending: Option<instance::Job<Vec<Tile>>>,
    revision: u32,
    restored: bool,
    navigating: bool,
}

// The handle identifies one open session. Only the stable opaque ID is used
// for progress. The page is a public attribution link, never a media URL.
type Launch = (String, String, String, String, String, String, usize);

type Selected = (String, String, bool, bool, String, bool);
impl From<Selected> for Tile {
    fn from((id, title, audio, book, resume, text): Selected) -> Self {
        let (shelf, category, kind) = if text {
            (Shelf::Books, "Books", "book")
        } else if book {
            (Shelf::Audiobooks, "Audiobooks", "audiobook")
        } else if audio {
            (Shelf::Music, "Audio", "audio")
        } else {
            (Shelf::Movies, "Videos", "movie")
        };
        Self {
            preview: None,
            id,
            title,
            credit: String::new(),
            subtitle: "On this device".into(),
            description: "Manage local copies in Settings › Sources › Storage.".into(),
            source: SOURCE.into(),
            source_title: "On this device".into(),
            source_url: String::new(),
            category: category.into(),
            parent: None,
            action: if text { Action::Read } else { Action::Play },
            shelf,
            plan: serde_json::json!({"item":{"kind":kind},"resumeKey":resume}),
            countries: vec![],
        }
    }
}
// Only display metadata crosses into the catalog. Provider links, identifiers
// and credentials never become playback plans or history entries.
type Loan = (String, String, String, String, String, String);
fn loan_tile((id, title, category, library, service, status): Loan) -> Tile {
    let shelf = match category.as_str() {
        "Movies" => Shelf::Movies,
        "TV Shows" => Shelf::Series,
        "Music" => Shelf::Music,
        "Audiobooks" => Shelf::Audiobooks,
        "Books" | "Comics" | "Magazines" | "Newspapers" => Shelf::Books,
        _ => Shelf::Collections,
    };
    Tile {
        id,
        title,
        shelf,
        category,
        source: CARD.into(),
        source_title: library,
        credit: service,
        subtitle: status,
        description: "Open Library cards to manage this item at your library.".into(),
        action: Action::Open,
        source_url: String::new(),
        parent: None,
        preview: None,
        countries: vec![],
        plan: serde_json::Value::Null,
    }
}

impl Bluefin {
    pub fn library_cards(&mut self, focus: &str) {
        if self.files.cards.is_some() {
            return;
        }
        let Ok(promise) = open_libraries(focus) else {
            self.error = "Library cards could not be opened.".into();
            return;
        };
        self.files.cards = Some(instance::run(async move {
            wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .map_err(|_| "Library cards could not be read.")?
                .as_string()
                .map(|data| serde_json::from_str::<Launch>(&data)
                    .map_err(|_| "Could not open this library edition.".to_string()))
                .transpose()
        }));
        self.data_pending = true;
    }

    fn launch_library(&mut self, launch: Launch, cx: &mut Context<Self>) {
        let (handle, id, title, format, credit, page, pages) = launch;
        let (shelf, category, kind) = match format.as_str() {
            "text" | "scans" => (Shelf::Books, "Books", "book"),
            "audiobook" => (Shelf::Audiobooks, "Audiobooks", "audiobook"),
            "audio" => (Shelf::Music, "Audio", "audio"),
            "movie" => (Shelf::Movies, "Videos", "movie"),
            _ => { release_library(&handle); return; }
        };
        let reading = shelf == Shelf::Books;
        let tile = Tile {
            id, title, credit: credit.clone(), subtitle: credit.clone(),
            description: String::new(), preview: None, parent: None, countries: vec![],
            source_title: credit, source: CARD.into(), source_url: page,
            category: category.into(), shelf,
            action: if reading { Action::Read } else { Action::Play },
            plan: serde_json::json!({"item":{"kind":kind},"libraryHandle":handle}),
        };
        self.close_detail();
        self.searching = false;
        self.error.clear();
        let result = if reading {
            self.open_library_edition(tile, pages)
        } else {
            super::host::Player::new(&tile).map(|player| {
                self.player = Some(instance::Player::Public(player));
                self.playing = Some(tile);
            })
        };
        if let Err(error) = result {
            release_library(&handle);
            self.error = error;
            return;
        }
        // The JS owner also stops the decoder synchronously on expiry.
        // A late completion can only dismiss the session that created it.
        let ended = wasm_bindgen_futures::JsFuture::from(library_ended(&handle));
        cx.spawn(async move |this, cx| {
            if ended.await.ok().and_then(|v|v.as_bool()) != Some(true) { return }
            let _ = this.update(cx, |ui, cx| {
                if ui.reader.as_ref().is_some_and(|r| r.library_handle() == Some(handle.as_str())) {
                    ui.reader = None;
                } else if ui.playing.as_ref().is_some_and(|t| t.plan["libraryHandle"] == handle) {
                    ui.dismiss_video = true;
                } else if !ui.end_docked_library(&handle) {
                    return;
                }
                ui.error = "Library access ended. Check your loan before continuing.".into();
                ui.changed(cx);
            });
        }).detach();
    }

    pub fn add_files(&mut self) {
        self.add_files_at(gpui::point(gpui::px(32.), gpui::px(32.)));
    }
    pub fn add_files_at(&mut self, point: gpui::Point<gpui::Pixels>) {
        if self.files.pending.is_some() {
            return;
        }
        // Open the picker during the original event for browsers requiring activation.
        let Ok(promise) = choose_files(point.x.into(), point.y.into()) else {
            self.error = "This browser could not open the file picker.".into();
            return;
        };
        self.load_files(promise, true);
    }
    pub(super) fn bind_storage_host(session: Option<&bluefin_universal::protocol::Session>) {
        use bluefin_universal::mesh;
        if let Some(s) = session.filter(|s| mesh::is_mesh(&s.token)) {
            set_storage_host(
                mesh::library_return::storage_handler(s.token.clone()),
                &mesh::library_return::storage_scope(&s.token),
                mesh::library_return::storage_discovery(),
            );
        } else {
            set_storage_host(JsValue::NULL, "", JsValue::NULL);
        }
    }
    pub fn browser_storage(&mut self) {
        if self.files.pending.is_some() {
            self.error = "Finish the current import first.".into();
            return;
        }
        match storage_settings() {
            Ok(promise) => self.load_files(promise, false),
            Err(_) => self.error = "Browser storage unavailable.".into(),
        }
    }
    fn load_files(&mut self, promise: js_sys::Promise, navigate: bool) {
        self.files.navigating = navigate;
        self.files.pending = Some(instance::run(async move {
            let value = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .map_err(|_| "Choose supported audio, video or a UTF-8 text file up to 12 MiB.")?;
            let selected: Vec<Selected> =
                serde_json::from_str(&value.as_string().ok_or("No files selected.")?)
                    .map_err(|_| "The selected files could not be read.")?;
            Ok(selected.into_iter().map(Tile::from).collect())
        }));
        self.data_pending = true;
    }
    pub fn files_tick(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.files.cards.as_mut() {
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                self.files.cards = None;
                match result {
                    Ok(Some(launch)) => self.launch_library(launch, cx),
                    Ok(None) => {}
                    Err(message) => self.error = message,
                }
                self.changed(cx);
            }
        }
        let updates = library_rows();
        if !updates.is_empty()
            && let Ok(rows) = serde_json::from_str::<Vec<Loan>>(&updates)
        {
            self.files.loans = rows.into_iter().map(loan_tile).collect();
            self.changed(cx);
        }
        // Refresh visible deadline labels even when the user leaves the shelf
        // idle. This runs locally and never triggers a provider request.
        if !self.files.loans.is_empty() && !self.files.deadline_tick {
            self.files.deadline_tick = true;
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_secs(60));
            cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |ui, cx| {
                    ui.files.deadline_tick = false;
                    if !ui.files.loans.is_empty() {
                        ui.changed(cx);
                    }
                });
            })
            .detach();
        }
        if self.files.pending.is_none() && self.files.revision != files_revision() {
            self.files.revision = files_revision();
            if let Ok(rows) = serde_json::from_str::<Vec<Selected>>(&file_rows()) {
                self.files.rows = rows.into_iter().map(Tile::from).collect();
                self.changed(cx);
            }
        }
        if !self.files.restored && self.files.pending.is_none() {
            self.files.restored = true;
            if let Ok(promise) = restore_files() {
                self.load_files(promise, false);
            }
        }
        let Some(job) = self.files.pending.as_mut() else {
            return;
        };
        job.notify_on_completion(cx);
        let Some(result) = job.poll() else { return };
        self.files.pending = None;
        match result {
            Ok(rows) if !self.files.navigating => {
                self.files.rows = rows;
                self.changed(cx);
            }
            Ok(rows) if !rows.is_empty() => {
                for row in rows.into_iter().rev() {
                    self.files.rows.retain(|t| t.id != row.id);
                    self.files.rows.insert(0, row);
                }
                self.browse(Shelf::Home);
                self.in_menu = false;
                self.changed(cx);
            }
            Err(message) => self.error = message,
            _ => (),
        }
    }
}

impl Bluefin {
    pub(super) fn video_tracks(&mut self, cx: &mut Context<Self>) {
        use bluefin_universal::{playback::Selection, service::Command};
        let Some(video) = self.video_element() else { return };
        let mut session = None;
        let mut descriptor = String::new();
        if let Some(instance::Player::Library(service, _)) = &self.player
            && let Some(plan) = service.snapshot().plan
            && !plan.live && !matches!(plan.method.as_str(), "LocalPlayback" | "ReadOnly")
        {
            // Only the titles and indices belong in the menu. Never pass the plan URL.
            let audio = plan.selection.audio.or_else(|| plan.tracks.iter()
                .find(|t| t.kind == "Audio" && t.is_default == Some(true)).map(|t| t.index));
            descriptor = serde_json::json!({"tracks":plan.tracks, "audio":audio,
                "subtitle":plan.selection.subtitle.unwrap_or(-1)}).to_string();
            session = Some((plan.item.id, plan.play_session));
        }
        let Ok(dialog) = video_settings(Some(video.clone()), &descriptor) else { return };
        cx.spawn(async move |owner, cx| {
            let Some(raw) = wasm_bindgen_futures::JsFuture::from(dialog).await.ok().and_then(|v| v.as_string()) else {return};
            let Ok((audio, subtitle)) = serde_json::from_str::<(Option<i32>,i32)>(&raw) else { return };
            let _ = owner.update(cx, |ui, cx| {
                if ui.video_element().as_ref() != Some(&video) {return}
                let Some(instance::Player::Library(service,_)) = &ui.player else {return};
                let current = service.snapshot();
                let Some(plan) = current.plan else {return};
                let valid = |kind:&str, index:i32| plan.tracks.iter().any(|t|t.kind==kind && t.index==index);
                if current.busy || current.finished || plan.live
                    || session != Some((plan.item.id, plan.play_session.clone()))
                    || audio.is_some_and(|i|!valid("Audio", i))
                    || (subtitle != -1 && !valid("Subtitle", subtitle)) {return}
                let selection = Selection { audio, subtitle:Some(subtitle),
                    position:current.position, start_paused:current.paused };
                service.send(Command::Play(Box::new(plan.item), selection, None));
                cx.notify();
            });
        }).detach();
    }
}
