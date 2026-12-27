//! Personal exports stay on the device. Only library queries and the confirmed
//! list of item identifiers go through the user's authenticated session.
use super::*;

#[cfg(not(target_os = "tvos"))]
mod playlist;

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/music-panel.js")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(catch, js_name=pickMusicPlaylist)]
    async fn pick_music_playlist(
        parse: &wasm_bindgen::JsValue,
    ) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(catch, js_name=pickMusicServicePlaylist)]
    async fn pick_music_service_playlist(
        provider: &str,
        parse: &wasm_bindgen::JsValue,
    ) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
}

#[derive(Clone, Copy)]
pub(super) enum Source {
    File,
    #[cfg(target_family = "wasm")]
    Spotify,
}

#[cfg(target_family = "wasm")]
async fn web_playlist(source: Source) -> Result<Option<String>, String> {
    use std::{cell::RefCell, rc::Rc};
    use wasm_bindgen::closure::Closure;
    // Keep the tracks in Rust. JS receives only playlist names and counts and
    // returns the selected index and user-edited name.
    let choices = Rc::new(RefCell::new(Vec::new()));
    let pending = choices.clone();
    let parse =
        Closure::<dyn Fn(Vec<u8>, String) -> String>::new(move |bytes: Vec<u8>, name: String| {
            let mut pending = pending.borrow_mut();
            pending.clear();
            match playlist::read(&bytes, &name) {
                Ok(lists) => {
                    let summaries: Vec<_> = lists
                        .iter()
                        .map(|list| {
                            serde_json::json!({
                                "name":list.name, "count":list.tracks.len(), "skipped":list.skipped
                            })
                        })
                        .collect();
                    *pending = lists;
                    serde_json::json!({"lists": summaries}).to_string()
                }
                Err(error) => serde_json::json!({"error":error}).to_string(),
            }
        });
    let picked = match source {
        Source::File => pick_music_playlist(parse.as_ref()).await,
        Source::Spotify => pick_music_service_playlist("spotify", parse.as_ref()).await,
    }
    .map_err(|_| "Could not open playlist importer.")?;
    let Some(selected) = picked.as_string() else {
        return Ok(None);
    };
    let (index, name): (usize, String) =
        serde_json::from_str(&selected).map_err(|_| "Invalid playlist selection.")?;
    let mut choices = choices.borrow_mut();
    let list = choices
        .get_mut(index)
        .ok_or("Invalid playlist selection.")?;
    list.name = name.trim().to_owned();
    Ok(Some(playlist::encode(list)?))
}

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
fn export_file(file: std::path::PathBuf) -> Result<Vec<(String, String)>, String> {
    use bluefin_contract::music_services::MAX_EXPORT_BYTES;
    use std::io::Read;
    if !file
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= MAX_EXPORT_BYTES as u64)
    {
        return Err("Choose a playlist file up to 8 MiB.".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&file)
        .and_then(|f| f.take(MAX_EXPORT_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| "Could not read playlist.")?;
    let fallback = file
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("Imported playlist");
    let lists = playlist::read(&bytes, fallback)?;
    let mut choices = Vec::new();
    for list in lists {
        let label = format!(
            "{} · {} songs · {} skipped",
            list.name,
            list.tracks.len(),
            list.skipped
        );
        choices.push((label, playlist::encode(&list)?));
    }
    Ok(choices)
}

impl Bluefin {
    pub(super) fn open_music_services(&mut self, _source: Source, cx: &mut Context<Self>) {
        if attached::available() {
            cx.spawn(async move |this, cx| {
                if attached::request(serde_json::json!({"op":"musicServices"}))
                    .await
                    .is_err()
                {
                    let _ = this.update(cx, |app, cx| {
                        app.music_import.notice =
                            "Open a connected library to use Music services.".into();
                        app.changed(cx);
                    });
                }
            })
            .detach();
            return;
        }
        #[cfg(not(target_os = "tvos"))]
        {
            let owner = self
                .library
                .session
                .as_ref()
                .or(self.on_device.session.as_ref())
                .cloned();
            #[cfg(not(target_family = "wasm"))]
            let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("Import a playlist export".into()),
            });
            cx.spawn(async move |this, cx| {
                #[cfg(target_family = "wasm")]
                let result = match web_playlist(_source).await {
                    Ok(Some(text)) => Ok(text),
                    Ok(None) => return,
                    Err(error) => Err(error),
                };
                #[cfg(not(target_family = "wasm"))]
                let result = {
                    let Ok(Ok(Some(paths))) = dialog.await else {
                        return;
                    };
                    let Some(file) = paths.into_iter().next() else {
                        return;
                    };
                    cx.background_executor()
                        .spawn(async move { export_file(file) })
                        .await
                };
                let _ = this.update(cx, |app, cx| {
                    let current = app
                        .library
                        .session
                        .as_ref()
                        .or(app.on_device.session.as_ref());
                    if app.shelf != Shelf::Music
                        || owner.as_ref().map(|s| (&s.base, s.user, &s.token))
                            != current.map(|s| (&s.base, s.user, &s.token))
                    {
                        return;
                    }
                    match result {
                        #[cfg(target_family = "wasm")]
                        Ok(text) => app.import_music_playlist(text, cx),
                        #[cfg(not(target_family = "wasm"))]
                        Ok(mut lists) => {
                            if lists.len() == 1 {
                                app.import_music_playlist(lists.remove(0).1, cx);
                            } else {
                                app.music_import.choose(lists, owner);
                                app.changed(cx);
                            }
                        }
                        Err(error) => {
                            app.music_import.notice = error;
                            app.changed(cx);
                        }
                    }
                });
            })
            .detach();
        }
    }
}
