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
        registration: &wasm_bindgen::JsValue,
    ) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
}

#[derive(Clone, Copy)]
pub(super) enum Source {
    File,
    #[cfg(target_family = "wasm")]
    Spotify,
    #[cfg(target_family = "wasm")]
    Apple,
}

#[cfg(target_family = "wasm")]
enum Selection {
    Assistant,
    Review(String),
    Automatic(Vec<String>),
}

#[cfg(target_family = "wasm")]
async fn web_playlist(
    source: Source,
    owner: Option<bluefin_universal::protocol::Session>,
) -> Result<Option<Selection>, String> {
    use std::{cell::RefCell, rc::Rc};
    use wasm_bindgen::closure::Closure;
    // Keep the tracks in Rust. JS receives only playlist names and counts and
    // returns the selected index and user-edited name.
    let choices = Rc::new(RefCell::new(Vec::new()));
    let pending = choices.clone();
    let staged = std::cell::Cell::new(0usize);
    let parse = Closure::<dyn Fn(Vec<u8>, String) -> String>::new(
        move |bytes: Vec<u8>, name: String| {
            let mut pending = pending.borrow_mut();
            if bytes.is_empty() && name == "__bluefin_reset__" {
                pending.clear();
                staged.set(0);
                return serde_json::json!({"offset":0,"lists":[]}).to_string();
            }
            // A new selection explicitly resets the batch before appending files.
            let offset = pending.len();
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
                    // Charge each page once, without reserializing all earlier pages.
                    let bytes = lists
                        .iter()
                        .try_fold(staged.get(), |total, list| {
                            total.checked_add(serde_json::to_vec(list).ok()?.len())
                        })
                        .unwrap_or(usize::MAX);
                    if offset + lists.len() > 200 || bytes > 8 * 1024 * 1024 {
                        return serde_json::json!({"error":"Import up to 200 playlists and 8 MiB at once."}).to_string();
                    }
                    staged.set(bytes);
                    pending.extend(lists);
                    serde_json::json!({"offset":offset,"lists": summaries}).to_string()
                }
                Err(error) => serde_json::json!({"error":error}).to_string(),
            }
        },
    );
    let picked = match source {
        Source::File => pick_music_playlist(parse.as_ref()).await,
        Source::Apple => {
            pick_music_service_playlist("apple", parse.as_ref(), &wasm_bindgen::JsValue::UNDEFINED)
                .await
        }
        Source::Spotify => {
            // The library session stays in the authenticated transport. Pass
            // only a public app identifier and registered return URL to JS.
            let registration = wasm_bindgen_futures::future_to_promise(async move {
                let Some(session) = owner else {
                    return Ok(wasm_bindgen::JsValue::NULL);
                };
                let Ok(config) = bluefin_universal::protocol::request(
                    &session.base,
                    &session.token,
                    "GET",
                    "Bluefin/MusicServices/Configuration",
                    &[],
                    None,
                )
                .await
                else {
                    return Ok(wasm_bindgen::JsValue::NULL);
                };
                let spotify = &config["spotify"];
                let (Some(id), Some(uri)) = (
                    spotify["clientId"].as_str(),
                    spotify["redirectUri"].as_str(),
                ) else {
                    return Ok(wasm_bindgen::JsValue::NULL);
                };
                if spotify["configured"] != true
                    || id.len() != 32
                    || !id.bytes().all(|b| b.is_ascii_hexdigit())
                    || uri.len() > 2048
                {
                    return Ok(wasm_bindgen::JsValue::NULL);
                }
                let public = serde_json::json!({"clientId":id,"redirectUri":uri});
                Ok(wasm_bindgen::JsValue::from_str(&public.to_string()))
            });
            pick_music_service_playlist("spotify", parse.as_ref(), registration.as_ref()).await
        }
    }
    .map_err(|_| "Could not open playlist importer.")?;
    let Some(selected) = picked.as_string() else {
        return Ok(None);
    };
    if selected == "music-assistant" {
        return Ok(Some(Selection::Assistant));
    }
    let automatic = selected.trim_start().starts_with('{');
    let selections: Vec<(usize, String)> = if automatic {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Batch {
            imports: Vec<(usize, String)>,
        }
        serde_json::from_str::<Batch>(&selected)
            .map_err(|_| "Invalid playlist selection.")?
            .imports
    } else {
        vec![serde_json::from_str(&selected).map_err(|_| "Invalid playlist selection.")?]
    };
    let choices = choices.borrow();
    let mut encoded = encode_selections(&choices, selections)?;
    if automatic {
        Ok(Some(Selection::Automatic(encoded)))
    } else {
        Ok(encoded.pop().map(Selection::Review))
    }
}

#[cfg(not(target_os = "tvos"))]
fn encode_selections(
    choices: &[bluefin_contract::music_services::ImportResult],
    selections: Vec<(usize, String)>,
) -> Result<Vec<String>, String> {
    if selections.is_empty() || selections.len() > 200 {
        return Err("Choose 1–200 playlists.".into());
    }
    let mut output = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut bytes = 0usize;
    for (index, name) in selections {
        if !seen.insert(index) {
            continue;
        }
        let mut list = choices
            .get(index)
            .ok_or("Invalid playlist selection.")?
            .clone();
        list.name = name.trim().to_owned();
        let raw = playlist::encode(&list)?;
        bytes = bytes.checked_add(raw.len()).ok_or("Import too large.")?;
        if bytes > 8 * 1024 * 1024 {
            return Err("Import up to 8 MiB at once.".into());
        }
        output.push(raw);
    }
    Ok(output)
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

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
fn export_files(paths: Vec<std::path::PathBuf>) -> Result<Vec<(String, String)>, String> {
    let mut choices = Vec::new();
    let mut remaining = bluefin_contract::music_services::MAX_EXPORT_BYTES;
    let mut input_remaining = remaining as u64;
    if paths.len() > 200 {
        return Err("Choose up to 200 files.".into());
    }
    for path in paths {
        let size = path
            .symlink_metadata()
            .map_err(|_| "Could not read playlist.")?
            .len();
        input_remaining = input_remaining
            .checked_sub(size)
            .ok_or("Choose up to 8 MiB of files.")?;
        for (name, list) in export_file(path)? {
            remaining = remaining
                .checked_sub(list.len())
                .ok_or("Choose up to 8 MiB of song metadata.")?;
            if choices.len() >= 200 {
                return Err("Choose up to 200 playlists.".into());
            }
            choices.push((name, list));
        }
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
            #[cfg(target_family = "wasm")]
            if matches!(_source, Source::Apple) {
                self.bind_apple_account();
            }
            #[cfg(not(target_family = "wasm"))]
            let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: Some("Import playlists and saved songs".into()),
            });
            cx.spawn(async move |this, cx| {
                #[cfg(target_family = "wasm")]
                let result = match web_playlist(_source, owner.clone()).await {
                    Ok(Some(text)) => Ok(text),
                    Ok(None) => return,
                    Err(error) => Err(error),
                };
                #[cfg(not(target_family = "wasm"))]
                let result = {
                    let Ok(Ok(Some(paths))) = dialog.await else {
                        return;
                    };
                    if paths.is_empty() {
                        return;
                    }
                    cx.background_executor()
                        .spawn(async move { export_files(paths) })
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
                        Ok(Selection::Assistant) => app.open_assistant_picker(cx),
                        #[cfg(target_family = "wasm")]
                        Ok(Selection::Review(list)) => app.import_music_playlist(list, cx),
                        #[cfg(target_family = "wasm")]
                        Ok(Selection::Automatic(lists)) => app.import_music_batch(lists, cx),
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

#[cfg(all(test, not(target_os = "tvos")))]
mod batch_tests {
    use super::*;
    #[test]
    fn batch_selection_retains_order_repeats_and_renames_without_mutating_source() {
        let list = playlist::read(br#"{"name":"Origin","tracks":[{"title":"Tone","artists":["Signal"]},{"title":"Tone","artists":["Signal"]}]}"#, "Mix").unwrap();
        let output =
            encode_selections(&list, vec![(0, " Imported ".into()), (0, "again".into())]).unwrap();
        assert_eq!(output.len(), 1);
        let result = bluefin_contract::music_services::import_playlist(
            &bluefin_contract::music_services::ImportRequest {
                format: bluefin_contract::music_services::ImportFormat::Json,
                text: output[0].clone(),
            },
        )
        .unwrap();
        assert_eq!(result.name, "Imported");
        assert_eq!(result.tracks.len(), 2);
        assert_eq!(list[0].name, "Origin");
        assert!(encode_selections(&list, vec![(1, "Missing".into())]).is_err());
        assert!(encode_selections(&list, vec![]).is_err());
        assert!(encode_selections(&list, vec![(0, " ".into())]).is_err());
    }
}
