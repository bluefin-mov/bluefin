//! Official Apple Music is an ephemeral source in the existing music library.
//! Provider IDs never enter NAS requests, downloads, imports or playback plans.
use crate::*;
use serde_json::{Value, json};
pub(super) const SOURCE: &str = "apple-music-official";

pub(super) fn tile(row: &Value, parent: Option<&str>) -> Option<Tile> {
    let id = row["id"].as_str()?;
    let kind = row["kind"].as_str()?;
    let (resource, provider_id) = id.strip_prefix("appleMusic:")?.split_once(':')?;
    if !matches!(
        resource,
        "songs"
            | "library-songs"
            | "albums"
            | "library-albums"
            | "artists"
            | "library-artists"
            | "playlists"
            | "library-playlists"
    ) || provider_id.is_empty()
        || id.len() > 256
        || id.chars().any(char::is_control)
        || row["provider"] != "appleMusic"
    {
        return None;
    }
    if resource.strip_prefix("library-").unwrap_or(resource) != kind {
        return None;
    }
    let category = match kind {
        "songs" => "Audio",
        "albums" => "MusicAlbum",
        "artists" => "MusicArtist",
        "playlists" => "Playlist",
        _ => return None,
    };
    let title: String = row["title"].as_str()?.chars().take(300).collect();
    if title.trim().is_empty() {
        return None;
    }
    let artists = row["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(8)
        .collect::<Vec<_>>()
        .join(", ");
    // Artwork is intentionally not given to the shared image/cache pipeline.
    // MusicKit owns its protected artwork and playback resources.
    let mut plan = json!({"appleMusic":true,"playable":row["playable"] == true});
    if category == "Audio" {
        if let (Some(isrc), Some(explicit)) = (row["isrc"].as_str(), row["explicit"].as_bool()) {
            if isrc.len() == 12
                && isrc
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            {
                plan["recording"] = json!({"Type":"Audio","Id":id,"Name":title,"Artists":row["artists"],"Album":row["album"],"IsExplicit":explicit,"ProviderIds":{"ISRC":isrc}});
                if let Some(duration) = row["durationMs"]
                    .as_u64()
                    .and_then(|n| n.checked_mul(10000))
                {
                    plan["recording"]["RunTimeTicks"] = duration.into();
                }
            }
        }
    }
    Some(Tile {
        preview: None,
        id: id.into(),
        title,
        credit: artists.clone(),
        subtitle: artists,
        description: "Apple Music".into(),
        source: SOURCE.into(),
        source_title: "Apple Music".into(),
        source_url: String::new(),
        category: category.into(),
        parent: parent.map(str::to_owned),
        action: if category == "Audio" {
            Action::Play
        } else {
            Action::Browse
        },
        shelf: Shelf::Music,
        plan,
        countries: vec![],
    })
}

#[derive(Default)]
pub(super) struct Source {
    pub rows: Vec<Tile>,
    pub authorized: bool,
    pub prepared: bool,
    pub playing: bool,
    pub has_playback: bool,
    pub now_playing: Option<Tile>,
    pub notice: String,
    pub has_more: bool,
    pub catalog: bool,
    #[cfg(target_family = "wasm")]
    scope: Option<String>,
    #[cfg(target_family = "wasm")]
    bound: bool,
    #[cfg(target_family = "wasm")]
    cursor: String,
    #[cfg(target_family = "wasm")]
    pending: Option<instance::Job<Value>>,
    #[cfg(target_family = "wasm")]
    listener: Option<wasm_bindgen::closure::Closure<dyn FnMut(web_sys::Event)>>,
}

impl Source {
    fn receive_snapshot(&mut self, snapshot: &Value) {
        self.authorized = snapshot["authorized"] == true;
        self.prepared = snapshot["prepared"] == true;
        self.playing = snapshot["playing"] == true;
        self.has_playback = snapshot["hasPlayback"] == true;
        self.now_playing = tile(&snapshot["nowPlaying"], None);
        if !self.authorized {
            self.rows.clear();
            self.has_more = false;
        }
        if let Some(message) = snapshot["error"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| snapshot["setup"].as_str().filter(|s| !s.is_empty()))
        {
            self.notice = message.chars().take(400).collect();
        }
    }
}

#[cfg(target_family = "wasm")]
mod web {
    use super::*;
    use wasm_bindgen::{JsCast, JsValue};
    pub(super) fn call(name: &str, args: &[JsValue]) -> Result<JsValue, String> {
        let helper = js_sys::Reflect::get(&js_sys::global(), &"bluefinAppleMusicSource".into())
            .map_err(|_| "Apple Music is unavailable.")?;
        let method = js_sys::Reflect::get(&helper, &name.into())
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok())
            .ok_or("Apple Music is unavailable in this client.")?;
        let list = js_sys::Array::new();
        for arg in args {
            list.push(arg);
        }
        method
            .apply(&helper, &list)
            .map_err(|_| "Apple Music could not complete this action. Please try again.".into())
    }
    pub(super) fn value(value: JsValue) -> Value {
        js_sys::JSON::stringify(&value)
            .ok()
            .and_then(|v| v.as_string())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null)
    }
    pub(super) fn argument(value: Value) -> JsValue {
        js_sys::JSON::parse(&value.to_string()).unwrap_or(JsValue::NULL)
    }
}

impl Bluefin {
    #[cfg(target_family = "wasm")]
    pub(super) fn bind_apple_account(&mut self) -> bool {
        let scope = self
            .library
            .session
            .as_ref()
            .or(self.on_device.session.as_ref())
            .and_then(bluefin_universal::protocol::Session::music_scope);
        if !self.apple_music.bound || scope != self.apple_music.scope {
            self.apple_music.pending = None;
            self.apple_music.rows.clear();
            self.apple_music.cursor.clear();
            self.apple_music.authorized = false;
            self.apple_music.has_more = false;
            self.apple_music.has_playback = false;
            self.apple_music.now_playing = None;
            self.apple_music.scope = scope;
            self.apple_music.bound = true;
            let _ = web::call("bind", &[uuid::Uuid::new_v4().to_string().into()]);
            return true;
        }
        false
    }

    #[cfg(target_family = "wasm")]
    fn apple_request(
        &mut self,
        name: &str,
        args: &[wasm_bindgen::JsValue],
        cx: &mut Context<Self>,
    ) {
        // A click can arrive before the next paint after an account change.
        if self.bind_apple_account() && !matches!(name, "prepare" | "authorize") {
            self.changed(cx);
            return;
        }
        // Invoke synchronously in the click stack, before awaiting the popup.
        match web::call(name, args) {
            Ok(value) => {
                let mut job = instance::run(async move {
                    wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&value))
                        .await
                        .map(web::value)
                        .map_err(|_| {
                            "Apple Music could not complete this action. Please try again.".into()
                        })
                });
                job.notify_on_completion(cx);
                self.apple_music.pending = Some(job);
                self.apple_music.notice.clear();
            }
            Err(message) => self.apple_music.notice = message,
        }
        self.changed(cx);
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn sync_apple_music(&mut self, cx: &mut Context<Self>) {
        if self.apple_music.listener.is_none() {
            let entity = cx.entity().downgrade();
            let app = cx.to_async();
            let callback =
                wasm_bindgen::closure::Closure::wrap(Box::new(move |_: web_sys::Event| {
                    let entity = entity.clone();
                    let mut app = app.clone();
                    wasm_bindgen_futures::spawn_local(async move {
                        let _ = entity.update(&mut app, |this, cx| this.changed(cx));
                    });
                })
                    as Box<dyn FnMut(web_sys::Event)>);
            use wasm_bindgen::JsCast;
            if let Some(window) = web_sys::window() {
                let _ = window.add_event_listener_with_callback(
                    "bluefin-apple-music-changed",
                    callback.as_ref().unchecked_ref(),
                );
            }
            self.apple_music.listener = Some(callback);
        }
        self.bind_apple_account();
        if let Some(result) = self
            .apple_music
            .pending
            .as_ref()
            .and_then(instance::Job::poll)
        {
            self.apple_music.pending = None;
            match result {
                Ok(page) => {
                    if let Some(rows) = page["rows"].as_array() {
                        let parent = self
                            .parent
                            .as_ref()
                            .filter(|p| p.source == SOURCE)
                            .map(|p| p.id.as_str());
                        self.apple_music.rows =
                            rows.iter().filter_map(|row| tile(row, parent)).collect();
                    }
                    if let Some(has_more) = page["hasMore"].as_bool() {
                        self.apple_music.has_more = has_more;
                    }
                }
                Err(message) => self.apple_music.notice = message,
            }
        }
        let snapshot = web::call("snapshot", &[])
            .map(web::value)
            .unwrap_or(Value::Null);
        self.apple_music.receive_snapshot(&snapshot);
        if !self.apple_music.authorized {
            self.apple_music.rows.clear();
            self.apple_music.cursor.clear();
            return;
        }
        if self.shelf != Shelf::Music || self.apple_music.pending.is_some() {
            return;
        }
        if self.parent.as_ref().is_some_and(|p| p.source != SOURCE) {
            return;
        }
        let parent = self.parent.as_ref().map(|p| p.id.clone());
        let cursor = format!(
            "{}|{:?}|{}|{}",
            self.apple_music.catalog,
            self.music_lane,
            self.query.trim(),
            parent.as_deref().unwrap_or_default()
        );
        if cursor == self.apple_music.cursor {
            return;
        }
        self.apple_music.cursor = cursor;
        self.apple_music.rows.clear();
        if let Some(id) = parent {
            self.apple_request("detail", &[id.into()], cx);
        } else {
            let kind = match self.music_lane {
                music_library::Lane::Artists => "artists",
                music_library::Lane::Albums => "albums",
                music_library::Lane::Playlists => "playlists",
                _ => "songs",
            };
            self.apple_request(
                "list",
                &[web::argument(
                    json!({"kind":kind,"query":self.query.trim(),"source":if self.apple_music.catalog { "catalog" } else { "library" }}),
                )],
                cx,
            );
        }
    }

    pub(super) fn apple_music_controls(&self, ink: u32, cx: &Context<Self>) -> gpui::Div {
        let panel = div().flex().flex_col().gap_2();
        #[cfg(target_family = "wasm")]
        let panel = panel.child(
            self.button(
                "apple-music-connect",
                if self.apple_music.authorized {
                    "Disconnect Apple Music"
                } else {
                    "Connect Apple Music"
                },
                ink,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if this.apple_music.authorized {
                    let _ = web::call("disconnect", &[]);
                    this.apple_music.rows.clear();
                    this.apple_music.cursor.clear();
                    this.apple_music.authorized = false;
                    this.apple_music.pending = None;
                    this.changed(cx);
                } else {
                    this.apple_request(
                        if this.apple_music.prepared {
                            "authorize"
                        } else {
                            "prepare"
                        },
                        &[],
                        cx,
                    );
                }
            })),
        );
        #[cfg(target_family = "wasm")]
        let panel = if self.apple_music.authorized || self.apple_music.has_playback {
            panel
                .child(
                    div()
                        .text_sm()
                        .child("Apple Music is part of your library."),
                )
                .child(
                    self.button(
                        "apple-music-pause",
                        if self.apple_music.playing {
                            "Pause Apple Music"
                        } else {
                            "Resume Apple Music"
                        },
                        ink,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.apple_request(
                            "control",
                            &[if this.apple_music.playing {
                                "pause"
                            } else {
                                "play"
                            }
                            .into()],
                            cx,
                        )
                    })),
                )
        } else {
            panel
        };
        #[cfg(target_family = "wasm")]
        let panel = if self.apple_music.has_more {
            panel.child(self.button("apple-music-more", "More Apple Music", ink)
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.apple_music.pending.is_some() { return; }
                    if let Some(id) = this.parent.as_ref().filter(|p| p.source == SOURCE).map(|p| p.id.clone()) {
                        this.apple_request("detail", &[id.into(), true.into()], cx);
                    } else {
                        let kind = match this.music_lane { music_library::Lane::Artists => "artists", music_library::Lane::Albums => "albums", music_library::Lane::Playlists => "playlists", _ => "songs" };
                        this.apple_request("list", &[web::argument(json!({"kind":kind,"query":this.query.trim(),"source":if this.apple_music.catalog { "catalog" } else { "library" },"more":true}))], cx);
                    }
                })))
        } else {
            panel
        };
        let panel = panel.when(
            !self.apple_music.authorized && self.apple_music.notice.is_empty(),
            |d| {
                d.child(div().text_sm().child(if self.apple_music.prepared {
                    "Ready. Choose Connect Apple Music to sign in with Apple."
                } else {
                    "Connect your Apple Music subscription to use it in this library."
                }))
            },
        );
        panel.when(!self.apple_music.notice.is_empty(), |d| {
            d.child(div().text_sm().child(self.apple_music.notice.clone()))
        })
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn apple_music_mini(&self, cx: &Context<Self>) -> gpui::Div {
        let title = self
            .apple_music
            .now_playing
            .as_ref()
            .map(|t| t.title.clone())
            .unwrap_or_else(|| "Apple Music".into());
        let subtitle = self
            .apple_music
            .now_playing
            .as_ref()
            .map(|t| t.subtitle.clone())
            .unwrap_or_default();
        let button = |id, text| self.button(id, text, material::PLAYER_INK).px_3();
        crate::mini::player_bar(self.preferences.glass)
            .gap_2()
            .child(
                div()
                    .id("apple-mini-restore")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .px_3()
                    .cursor_pointer()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    )
                    .child(div().text_xs().truncate().child(subtitle))
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.browse(Shelf::Music);
                        ui.changed(cx);
                    })),
            )
            .child(
                button(
                    "apple-mini-toggle",
                    if self.apple_music.playing {
                        "Ⅱ"
                    } else {
                        "▶"
                    },
                )
                .on_click(cx.listener(|ui, _, _, cx| {
                    cx.stop_propagation();
                    ui.apple_request(
                        "control",
                        &[if ui.apple_music.playing {
                            "pause"
                        } else {
                            "play"
                        }
                        .into()],
                        cx,
                    );
                })),
            )
            .child(
                button("apple-mini-stop", "×").on_click(cx.listener(|ui, _, _, cx| {
                    cx.stop_propagation();
                    ui.apple_request("control", &["stop".into()], cx);
                })),
            )
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn find_apple_music(&mut self, cx: &mut Context<Self>) {
        let query = if self.shelf == Shelf::Music {
            self.query.clone()
        } else {
            String::new()
        };
        self.browse(Shelf::Music);
        self.music_page = music_library::Page::Collection;
        self.music_lane = music_library::Lane::Songs;
        self.searching = true;
        self.query = query;
        self.apple_music.catalog = true;
        self.apple_music.cursor.clear();
        self.changed(cx);
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn stop_apple_music(&mut self) {
        let _ = web::call("control", &["stop".into()]);
        self.apple_music.has_playback = false;
        self.apple_music.playing = false;
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn activate_apple_music(&mut self, tile: Tile, cx: &mut Context<Self>) {
        self.bind_apple_account();
        if !self.apple_music.authorized
            || !self.apple_music.rows.iter().any(|row| row.id == tile.id)
        {
            return;
        }
        if tile.action == Action::Browse {
            self.browse_children(tile);
            self.changed(cx);
        } else if tile.plan["playable"] == true {
            self.player = None;
            self.music = Default::default();
            self.playing = None;
            self.apple_request("play", &[tile.id.into()], cx);
        } else {
            self.apple_music.notice = "This item isn’t currently playable with Apple Music. Check your subscription or choose another source.".into();
            self.changed(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revoked_authorization_clears_rows_but_retains_safe_pause_controls() {
        let row = json!({"id":"appleMusic:library-songs:1","provider":"appleMusic","kind":"songs","title":"Song","artists":[],"playable":true});
        let mut source = Source::default();
        source.rows.push(tile(&row, None).unwrap());
        source.has_more = true;
        source.receive_snapshot(&json!({"authorized":false,"prepared":false,"hasPlayback":true,"playing":true,"setup":"Connect Apple Music to continue."}));
        assert!(source.rows.is_empty());
        assert!(!source.has_more);
        assert!(!source.authorized);
        assert!(source.has_playback && source.playing);
        assert_eq!(source.notice, "Connect Apple Music to continue.");
    }

    #[test]
    fn exact_recording_evidence_merges_into_the_existing_library() {
        let apple = tile(&json!({"id":"appleMusic:library-songs:123","provider":"appleMusic","kind":"songs","title":"Signal","artists":["Test"],"album":"Test album","isrc":"USABC2400001","explicit":false,"durationMs":120000,"playable":true}), None).unwrap();
        assert!(music_library::Lane::Songs.accepts(&apple));
        let mut nas = apple.clone();
        nas.id = uuid::Uuid::from_u128(1).to_string();
        nas.source = instance::LIBRARY.into();
        nas.plan["recording"]["Id"] = nas.id.clone().into();
        let mut merged = vec![&nas, &apple];
        music_library::unify(&mut merged);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].source, SOURCE);
        nas.plan["recording"]["IsExplicit"] = true.into();
        let mut editions = vec![&nas, &apple];
        music_library::unify(&mut editions);
        assert_eq!(editions.len(), 2);
    }

    #[test]
    fn official_rows_are_ephemeral_and_have_no_nas_or_media_authority() {
        let row = json!({"id":"appleMusic:library-songs:123", "provider":"appleMusic", "kind":"songs", "title":"Song", "artists":["Artist"], "playable":true, "artwork":"https://example.invalid/private", "token":"secret"});
        let item = tile(&row, None).unwrap();
        assert_eq!(item.source, SOURCE);
        assert_eq!(item.category, "Audio");
        assert!(item.source_url.is_empty() && item.preview.is_none());
        assert_eq!(item.plan, json!({"appleMusic":true,"playable":true}));
        let mut invalid = row;
        invalid["id"] = "appleMusic:unknown:123".into();
        assert!(tile(&invalid, None).is_none());
    }
}

#[cfg(target_family = "wasm")]
impl Drop for Source {
    fn drop(&mut self) {
        use wasm_bindgen::JsCast;
        if let (Some(window), Some(listener)) = (web_sys::window(), self.listener.as_ref()) {
            let _ = window.remove_event_listener_with_callback(
                "bluefin-apple-music-changed",
                listener.as_ref().unchecked_ref(),
            );
        }
        let _ = web::call("destroy", &[]);
    }
}
