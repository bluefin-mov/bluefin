//! In-memory media picked by the user. The browser retains the file handles.
use super::{Bluefin, Context, Shelf, Tile, catalog::Action, instance};
use wasm_bindgen::prelude::*;

pub const SOURCE: &str = "browser-files";
#[wasm_bindgen(module = "/site/files.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = readInvitation)]
    pub async fn read_invitation() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = chooseFiles)]
    fn choose_files() -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(catch, js_name = openFile)]
    pub fn open_file(id: &str) -> Result<String, JsValue>;
    #[wasm_bindgen(js_name = releaseFile)]
    pub fn release_file(url: &str);
}

#[derive(Default)]
pub struct Files {
    pub rows: Vec<Tile>,
    pending: Option<instance::Job<Vec<Tile>>>,
}

type Selected = (String, String, bool, bool, String);
impl From<Selected> for Tile {
    fn from((id, title, audio, book, resume): Selected) -> Self {
        let (shelf, category, kind) = if book {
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
            description: "Available until you lock or reload this tab.".into(),
            source: SOURCE.into(),
            source_title: "On this device".into(),
            source_url: String::new(),
            category: category.into(),
            parent: None,
            action: Action::Play,
            shelf,
            plan: serde_json::json!({"item":{"kind":kind},"resumeKey":resume}),
            countries: vec![],
        }
    }
}
impl Bluefin {
    pub fn add_files(&mut self) {
        if self.files.pending.is_some() {
            return;
        }
        // Open the picker during the original event for browsers requiring activation.
        let Ok(promise) = choose_files() else {
            self.error = "This browser could not open the file picker.".into();
            return;
        };
        self.files.pending = Some(instance::run(async move {
            let value = wasm_bindgen_futures::JsFuture::from(promise)
                .await
                .map_err(|_| "Choose an audio or video format supported by this browser.")?;
            let selected: Vec<Selected> =
                serde_json::from_str(&value.as_string().ok_or("No files selected.")?)
                    .map_err(|_| "The selected files could not be read.")?;
            Ok(selected.into_iter().map(Tile::from).collect())
        }));
        self.data_pending = true;
    }
    pub fn files_tick(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.files.pending.as_mut() else {
            return;
        };
        job.notify_on_completion(cx);
        let Some(result) = job.poll() else { return };
        self.files.pending = None;
        match result {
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
