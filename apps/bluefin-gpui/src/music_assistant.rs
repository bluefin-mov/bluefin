//! The client that owns authentication owns the Music Assistant connection.
//! The portable page receives only a user-confirmed metadata selection.
use super::*;

#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;

#[cfg(target_family = "wasm")]
#[wasm_bindgen(module = "/music-assistant.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = openMusicAssistant)]
    async fn picker(mode: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = closeMusicAssistant)]
    fn dismiss();
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen(inline_js = r#"
    export function nativeMusicAssistant() {
        return !window.dispatchEvent(new Event("bluefin-music-assistant", {cancelable: true}))
    }
"#)]
extern "C" {
    #[wasm_bindgen(js_name = nativeMusicAssistant)]
    fn native_picker() -> bool;
}

#[cfg(target_family = "wasm")]
#[derive(Default)]
pub(super) struct Dialog {
    owner: Option<(Shelf, Option<bluefin_universal::protocol::Session>)>,
    generation: u64,
}

#[cfg(target_family = "wasm")]
impl Dialog {
    fn close(&mut self) {
        if self.owner.take().is_some() {
            self.generation = self.generation.wrapping_add(1);
            dismiss();
        }
    }
}
#[cfg(target_family = "wasm")]
impl Drop for Dialog {
    fn drop(&mut self) {
        self.close()
    }
}

impl Bluefin {
    pub(super) fn reset_music_assistant(&mut self) {
        #[cfg(target_family = "wasm")]
        self.music_assistant.close();
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            self.music_assistant = Default::default();
        }
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn check_music_owner(&mut self) {
        let Some((shelf, owner)) = self.music_assistant.owner.as_ref() else {
            return;
        };
        let current = self
            .library
            .session
            .as_ref()
            .or(self.on_device.session.as_ref());
        if *shelf != self.shelf
            || !match (owner.as_ref(), current) {
                (None, None) => true,
                (Some(a), Some(b)) => a.user == b.user && a.token == b.token && a.base == b.base,
                _ => false,
            }
        {
            self.music_assistant.close();
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    pub(super) fn open_music_assistant(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        self.open_assistant_picker(cx);
    }

    pub(super) fn open_assistant_picker(&mut self, cx: &mut Context<Self>) {
        self.searching = false;
        if attached::available() {
            cx.spawn(async move |this, cx| {
                if attached::request(serde_json::json!({"op":"musicAssistant"}))
                    .await
                    .is_err()
                {
                    let _ = this.update(cx, |app, cx| {
                        app.error = "Sign in to your library to connect Music Assistant.".into();
                        app.changed(cx);
                    });
                }
            })
            .detach();
            return;
        }
        #[cfg(target_family = "wasm")]
        {
            // Android accepts only an activated, empty request from its packaged origin.
            if native_picker() || self.music_assistant.owner.is_some() {
                return;
            }
            let owner = self
                .library
                .session
                .as_ref()
                .or(self.on_device.session.as_ref())
                .cloned();
            self.music_assistant.owner = Some((self.shelf, owner));
            let revision = self.music_assistant.generation;
            let mode =
                if self.shelf == Shelf::Music && self.music_page == music_library::Page::Transfer {
                    "import"
                } else {
                    "browse"
                };
            cx.spawn(async move |this, cx| {
                let reply = picker(mode).await;
                let _ = this.update(cx, |app, cx| {
                    app.check_music_owner();
                    if app.music_assistant.generation != revision
                        || app.music_assistant.owner.take().is_none()
                    {
                        return;
                    }
                    match reply {
                        Ok(value) if value.is_undefined() || value.is_null() => (),
                        Ok(value) => {
                            let Some(raw) = value.as_string() else {
                                return;
                            };
                            if app.music_import.busy() {
                                app.error = "Finish your current playlist import first.".into();
                            } else {
                                if app.shelf != Shelf::Music {
                                    app.browse(Shelf::Music);
                                }
                                if raw.trim_start().starts_with("{\"imports\":") {
                                    #[derive(serde::Deserialize)]
                                    #[serde(deny_unknown_fields)]
                                    struct Batch {
                                        imports: Vec<String>,
                                    }
                                    match serde_json::from_str::<Batch>(&raw) {
                                        Ok(batch) => app.import_music_batch(batch.imports, cx),
                                        Err(_) => app.error =
                                            "Music Assistant returned an invalid playlist batch."
                                                .into(),
                                    }
                                } else {
                                    app.import_music_playlist(raw, cx);
                                }
                            }
                        }
                        Err(_) => app.error = "Music Assistant couldn’t open. Try again.".into(),
                    }
                    app.changed(cx);
                });
            })
            .detach();
        }
    }
}
