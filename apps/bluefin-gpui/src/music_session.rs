//! The queue owns one browser Media Session while expanded or docked.
//! Never pass an account, item ID, playback plan or source URL to the OS.
use super::*;
use bluefin_universal::playback::Plan;
use image::ImageEncoder;
use std::sync::Weak;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/music-session.js")]
extern "C" {
    type Controls;
    #[wasm_bindgen(js_name = openMusic)]
    fn open_music(
        media: &web_sys::HtmlVideoElement,
        library: bool,
        offset: f64,
        multiple: bool,
        command: &Closure<dyn FnMut(String, f64)>,
    ) -> Option<Controls>;
    #[wasm_bindgen(method)]
    fn publish(this: &Controls, title: &str, artist: &str, album: &str, png: &[u8]);
    #[wasm_bindgen(method)]
    fn close(this: &Controls);
}

struct Binding {
    controls: Controls,
    _command: Closure<dyn FnMut(String, f64)>,
    plan: Option<Weak<Plan>>,
    published: (bool, Option<usize>),
}

impl Binding {
    fn matches(&self, state: &Output) -> bool {
        match (&self.plan, &state.status.plan) {
            (Some(old), Some(plan)) => old.as_ptr() == Arc::as_ptr(plan),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        self.controls.close();
    }
}

#[derive(Default)]
pub(super) struct Session {
    binding: Option<Binding>,
    pending: Option<gpui::Task<()>>,
}

impl Session {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

// GPUI's already-decoded BGRA pixels have no network authority or embedded
// tags. Bound the work and only encode when the selected cover changes.
fn artwork(cover: &RenderImage) -> Option<Vec<u8>> {
    let size = cover.size(0);
    let (w, h) = (size.width.0, size.height.0);
    if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) {
        return None;
    }
    let mut rgba = image::RgbaImage::from_raw(w as u32, h as u32, cover.as_bytes(0)?.to_vec())?;
    if w.max(h) > 512 {
        let side = w.max(h);
        let scale = |n: i32| (n * 512 / side).max(1) as u32;
        rgba = image::imageops::thumbnail(&rgba, scale(w), scale(h));
    }
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            &rgba,
            rgba.width(),
            rgba.height(),
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(png)
}

fn publish(controls: &Controls, tile: &Tile, credits: &Credits, state: &Output) {
    let png = credits
        .cover
        .as_deref()
        .and_then(artwork)
        .unwrap_or_default();
    if let Some(plan) = state.status.plan.as_deref() {
        // The initial display subtitle can include the album or a category.
        // Use structured artist fields until verified detail credits replace it.
        let artist = if credits.artist.is_empty() || credits.artist == tile.subtitle {
            plan.item
                .artists
                .iter()
                .flatten()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            credits.artist.clone()
        };
        controls.publish(&plan.item.name, &artist, &credits.album, &png);
        return;
    }
    #[cfg(feature = "static-site")]
    if tile.source == browser_files::SOURCE {
        // Only file tags, never the picker name or filesystem location.
        controls.publish(&credits.title, &credits.artist, &credits.album, &png);
        return;
    }
    let item = &tile.plan["item"];
    controls.publish(
        &tile.title,
        item["creator"].as_str().unwrap_or_default(),
        item["album"].as_str().unwrap_or_default(),
        &png,
    );
}

impl Bluefin {
    fn session_selection(&self, state: &Output) -> Option<(&instance::Player, &Tile)> {
        if state.status.busy || state.status.revoked || self.attached.starting() {
            return None;
        }
        let (player, tile) = match &self.music.dock {
            Some(dock) if self.player.is_none() => (&dock.player, &dock.tile),
            Some(_) => return None,
            None => (self.player.as_ref()?, self.playing.as_ref()?),
        };
        if let instance::Player::Library(_, owner) = player {
            let library = if tile.source == instance::DEVICE {
                &self.on_device
            } else {
                &self.library
            };
            let session = library.session.as_ref()?;
            if session.user != owner.user
                || session.base != owner.base
                || session.token != owner.token
                || state.status.plan.as_ref()?.item.id != tile.id.parse::<Uuid>().ok()?
            {
                return None;
            }
        }
        Some((player, tile))
    }

    // A hidden tab can receive track commands without another GPUI paint.
    // Keep only the in-flight lookup alive until its plan and credits arrive.
    fn follow_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(state) = self.music_output() {
            self.music.poll(cx);
            self.sync_music_session(&state, cx);
        }
    }

    pub(super) fn sync_music_session(&mut self, state: &Output, cx: &mut Context<Self>) {
        if (state.status.busy || self.music.metadata.is_some())
            && self.music.system.pending.is_none()
        {
            let timer = cx.background_executor().timer(Duration::from_millis(350));
            self.music.system.pending = Some(cx.spawn(async move |weak, cx| {
                timer.await;
                let _ = weak.update(cx, |ui, cx| {
                    ui.music.system.pending = None;
                    ui.follow_selection(cx);
                });
            }));
        }
        let Some((player, tile)) = self.session_selection(state) else {
            self.music.system.binding = None;
            return;
        };
        // Refresh only when a lookup finishes or a new jacket arrives.
        let version = (
            self.music.metadata.is_some(),
            self.music.credits.cover.as_ref().map(|art| art.id.0),
        );
        if let Some(binding) = &self.music.system.binding
            && binding.matches(state)
        {
            if binding.published != version {
                publish(&binding.controls, tile, &self.music.credits, state);
                self.music.system.binding.as_mut().unwrap().published = version;
            }
            return;
        }
        let Some(media) = player.media() else {
            self.music.system.clear();
            return;
        };
        let weak = cx.weak_entity();
        let mut app = cx.to_async();
        let command = Closure::wrap(Box::new(move |name: String, value: f64| {
            // A background tab may have no animation frames. Deliver actions
            // to the owning window directly, without synthesizing key presses.
            let _ = weak.update_in(&mut app, |ui, w, cx| ui.system_command(&name, value, w, cx));
        }) as Box<dyn FnMut(String, f64)>);
        let controls = open_music(
            &media,
            state.status.plan.is_some(),
            state.offset(),
            self.music.multiple(),
            &command,
        );
        self.music.system.binding = controls.map(|controls| {
            publish(&controls, tile, &self.music.credits, state);
            Binding {
                controls,
                _command: command,
                plan: state.status.plan.as_ref().map(Arc::downgrade),
                published: version,
            }
        });
    }

    fn system_command(&mut self, name: &str, value: f64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.music_output() else {
            return;
        };
        if !self
            .music
            .system
            .binding
            .as_ref()
            .is_some_and(|b| b.matches(&state))
        {
            return;
        }
        let Some((player, _)) = self.session_selection(&state) else {
            self.music.system.clear();
            return;
        };
        match name {
            "nexttrack" | "previoustrack" if self.music.multiple() => {
                let button = if name == "nexttrack" {
                    Button::Next
                } else {
                    Button::Previous
                };
                self.music_button(button, w, cx);
                self.follow_selection(cx);
            }
            "stop" => self.music_button(Button::Stop, w, cx),
            "play" if state.ended() => {
                self.music_button(Button::Play, w, cx);
                self.follow_selection(cx);
            }
            "play" | "pause" => {
                let pause = name == "pause";
                match player {
                    instance::Player::Library(service, _) => service.send(Command::Pause(pause)),
                    instance::Player::Public(_) if state.status.paused != pause => player.toggle(),
                    _ => return,
                }
                self.sing.monitor.stop();
                cx.notify();
            }
            "seek" => {
                if let Some(seconds) = state.seek_target(value) {
                    player.seek(seconds);
                    self.sing.lyrics.follow();
                    cx.notify();
                }
            }
            _ => {}
        }
    }
}
