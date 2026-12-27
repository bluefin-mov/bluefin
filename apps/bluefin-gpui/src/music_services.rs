//! Personal exports stay on the device. Only library queries and the confirmed
//! list of item identifiers go through the user's authenticated session.
use super::*;

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/music-panel.js")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(catch, js_name=pickMusicPlaylist)]
    async fn pick_music_playlist() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
}

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
fn export_file(file: std::path::PathBuf) -> Result<Vec<(String, String)>, String> {
    use bluefin_contract::music_services::*;
    use std::io::Read;
    if !file
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= MAX_IMPORT_BYTES as u64)
    {
        return Err("Choose a CSV or JSON playlist up to 1 MB.".into());
    }
    let mut text = String::new();
    std::fs::File::open(&file)
        .and_then(|f| {
            f.take(MAX_IMPORT_BYTES as u64 + 1)
                .read_to_string(&mut text)
        })
        .map_err(|_| "Could not read playlist.")?;
    let text = text.trim_start_matches('\u{feff}').to_owned();
    if text.trim_start().starts_with('{') {
        if let Some(choices) = spotify_lists(&text)? {
            return Ok(choices);
        }
    }
    let format = if text.trim_start().starts_with('{') {
        ImportFormat::Json
    } else {
        ImportFormat::Csv
    };
    let mut list = import_playlist(&ImportRequest { format, text })?;
    if format == ImportFormat::Csv {
        list.name = file
            .file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or("Imported playlist")
            .to_owned();
    }
    let data = serde_json::to_string(&list).map_err(|_| "Could not read playlist.")?;
    Ok(vec![(list.name, data)])
}

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
fn spotify_lists(text: &str) -> Result<Option<Vec<(String, String)>>, String> {
    use serde_json::{Value, json};
    let data: Value = serde_json::from_str(text).map_err(|_| "Invalid playlist JSON.")?;
    let Some(lists) = data.get("playlists").and_then(Value::as_array) else {
        return Ok(None);
    };
    let mut choices = Vec::new();
    for list in lists {
        let Some(rows) = list["items"].as_array() else {
            continue;
        };
        let tracks: Vec<_> = rows
            .iter()
            .filter_map(|item| {
                let song = &item["track"];
                let title = song["trackName"].as_str()?.trim();
                let artist = song["artistName"].as_str()?.trim();
                (!title.is_empty() && !artist.is_empty())
                    .then(|| json!({"title":title, "artists":[artist]}))
            })
            .collect();
        if tracks.is_empty() {
            continue;
        }
        let title = list["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Imported playlist");
        let choice = format!("{} · {} songs", title, tracks.len());
        choices.push((choice, json!({"name":title,"tracks":tracks}).to_string()));
    }
    if choices.is_empty() {
        return Err("No Spotify playlists with song titles and artists were found.".into());
    }
    Ok(Some(choices))
}

#[cfg(all(test, not(any(target_family = "wasm", target_os = "tvos"))))]
#[test]
fn desktop_keeps_spotify_lists_separate_and_drops_provider_identifiers() {
    let lists = spotify_lists(r#"{"playlists":[{"name":"A","items":[{"track":{"trackName":"One","artistName":"B","trackUri":"omit"}}]},{"name":"B","items":[{"track":{"trackName":"Two","artistName":"A"}}]}]}"#).unwrap().unwrap();
    assert_eq!(lists.len(), 2);
    assert!(!lists[0].1.contains("omit"));
    assert!(lists[1].1.contains("Two"));
}

impl Bluefin {
    pub(super) fn open_music_services(&mut self, cx: &mut Context<Self>) {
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
                prompt: Some("Import CSV or JSON playlist".into()),
            });
            cx.spawn(async move |this, cx| {
                #[cfg(target_family = "wasm")]
                let result = match pick_music_playlist().await {
                    Ok(value) => match value.as_string() {
                        Some(text) => Ok(text),
                        None => return,
                    },
                    Err(_) => Err(String::from("Could not open playlist importer.")),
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
