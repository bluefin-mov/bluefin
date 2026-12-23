//! A native save may outlive the details panel, but never its account.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(crate) struct Downloads {
    id: String,
    source: String,
    owner: Option<bluefin_universal::protocol::Session>,
    cancel: Arc<AtomicBool>,
    pub(super) job: Option<instance::Job<(String, bool)>>,
    pub(super) note: String,
    pub(super) linked: bool,
    pub(super) confirm: bool,
}

impl Drop for Downloads {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Downloads {
    pub(super) fn matches(&self, tile: &Tile) -> bool {
        self.source == tile.source && self.id == tile.id
    }
}
impl Bluefin {
    pub(crate) fn download_tick(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.downloads;
        if let Some(owner) = &state.owner {
            let library = if state.source == instance::LIBRARY {
                &self.library
            } else {
                &self.on_device
            };
            if library.session.as_ref().is_none_or(|s| {
                s.token != owner.token || s.user != owner.user || s.base != owner.base
            }) {
                self.downloads = Downloads::default();
                return;
            }
        }
        let Some(job) = &mut state.job else { return };
        job.notify_on_completion(cx);
        if let Some(result) = job.poll() {
            state.job = None;
            match result {
                Ok((message, linked)) => {
                    state.note = message;
                    state.linked = linked;
                }
                Err(e) => state.note = e,
            }
            self.requests
                .download_note(&state.source, &state.id, &state.note);
        }
    }

    pub(crate) fn download_action(
        &mut self,
        tile: &Tile,
        kind: Kind,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if kind == Kind::CancelDownload && self.downloads.matches(tile) {
            self.downloads.cancel.store(true, Ordering::Release);
            self.downloads.note = "Cancelling…".into();
            self.changed(cx);
            return Ok(());
        }
        if self.downloads.job.is_some() {
            return Err("A download is already in progress.");
        }
        let denied = "This file is unavailable for download.";
        self.download_link(tile).ok_or(denied)?;
        if kind == Kind::RemoveLinked {
            if !self.downloads.matches(tile) || !self.downloads.linked {
                return Err(denied);
            }
            if !self.downloads.confirm {
                self.downloads.confirm = true;
                self.downloads.note = "Remove the encrypted copy from the linked library?".into();
                self.changed(cx);
                return Ok(());
            }
        }
        let mut state = Downloads::default();
        state.id = tile.id.clone();
        state.source = tile.source.clone();
        state.linked = self.downloads.matches(tile) && self.downloads.linked;
        state.note = match kind {
            Kind::RemoveLinked => "Removing linked copy…",
            Kind::SaveLocal => "Saving on this device…",
            _ => "Checking storage…",
        }
        .into();
        if tile.source == attached::SOURCE {
            let request =
                serde_json::json!({"op":"download","key":tile.id,"local":kind==Kind::SaveLocal});
            state.job = Some(instance::run(async move {
                let response = attached::request(request).await?;
                if response["started"] != true {
                    return Err("Check Downloads for details.".into());
                }
                Ok(("Check Downloads for progress.".into(), false))
            }));
        } else {
            #[cfg(target_family = "wasm")]
            return self.save_file(tile);
            #[cfg(target_os = "tvos")]
            return Err(denied);
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            {
                use bluefin_universal::mesh::downloads::{Choice, Saved, save};
                let (session, id) =
                    download_session(&self.library, &self.on_device, tile).ok_or(denied)?;
                state.owner = Some(session.clone());
                let session = session.clone();
                let cancel = state.cancel.clone();
                let title = tile.title.clone();
                let linked = state.linked;
                let choice = match kind {
                    Kind::SaveLocal => Choice::Local,
                    Kind::RemoveLinked => Choice::Remove,
                    _ => Choice::Auto,
                };
                state.job = Some(instance::run(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        save(session, id, title, choice, &cancel)
                    })
                    .await
                    .map_err(|_| "Download interrupted.")??;
                    Ok(match result {
                        Saved::Linked => {
                            ("Encrypted copy saved in your linked library.".into(), true)
                        }
                        Saved::Removed => ("Linked copy removed.".into(), false),
                        Saved::Local(name) => {
                            (format!("Saved to Downloads/Bluefin/{name}"), linked)
                        }
                    })
                }));
            }
        }
        self.requests
            .download_note(&state.source, &state.id, &state.note);
        self.downloads = state;
        self.changed(cx);
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux", feature = "render-tests"))]
#[test]
fn download_controls_require_a_grant_and_remote_focus_reaches_both_choices() {
    use serde_json::json;
    let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
    let window = app
        .open_window(size(px(1280.), px(720.)), |w, cx| {
            cx.new(|cx| {
                let mut ui = Bluefin::new(w, cx);
                let id = uuid::Uuid::new_v4();
                let mut row = json!({"kind":"Audio","title":"Track","key":id});
                let decode = |row: &serde_json::Value| attached::decode(row, &None).unwrap();
                assert!(ui.download_link(&decode(&row)).is_none());
                row["download"] = json!("audio");
                let tile = decode(&row);
                assert_eq!(
                    ui.detail_links(&tile)
                        .iter()
                        .map(|l| l.kind)
                        .collect::<Vec<_>>(),
                    [Kind::Download, Kind::SaveLocal]
                );
                ui.detail = Some(tile);
                ui.data_pending = false;
                ui
            })
        })
        .unwrap();
    app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    window
        .update(&mut app, |ui, _, cx| {
            assert!(ui.availability_key("right", cx));
            assert_eq!(ui.detail_choice, 1);
            assert!(ui.availability_key("right", cx));
            assert_eq!(ui.detail_choice, 2);
            assert!(ui.availability_key("left", cx));
            assert_eq!(ui.detail_choice, 1);
            let mut tile = ui.detail.take().unwrap();
            tile.source = instance::LIBRARY.into();
            let id = uuid::Uuid::parse_str(&tile.id).unwrap();
            ui.library.session = Some(bluefin_universal::protocol::Session {
                base: "https://library.example/".parse().unwrap(),
                token: "bluefin-mesh-v1:example".into(),
                user: uuid::Uuid::new_v4(),
            });
            let item = serde_json::from_value(
                json!({"Id":id,"Name":"Track","Type":"Audio","CanDownload":false}),
            )
            .unwrap();
            ui.library.objects.insert(id, item);
            assert!(ui.download_link(&tile).is_none());
            ui.library.objects.get_mut(&id).unwrap().can_download = true;
            assert_eq!(ui.detail_links(&tile)[1].kind, Kind::SaveLocal);
            ui.library.session = None;
            assert!(ui.download_link(&tile).is_none());
        })
        .unwrap();
}
