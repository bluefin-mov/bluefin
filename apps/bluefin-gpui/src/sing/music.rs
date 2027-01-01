//! The collapsed player owns the same decoder as Now Playing. Taking it out
//! of the foreground slot lets navigation, search, and new selections work
//! exactly as they do before the first song is played.
use super::*;
use bluefin_universal::protocol::{self, Item};

#[cfg(target_family = "wasm")]
#[path = "../music_session.rs"]
mod media_session;

struct Dock {
    player: instance::Player,
    tile: Tile,
    shuffle: shuffle::Queue,
}

// Keep only display metadata and identities for the original selection.
// In particular, never cache public stream URLs or a library playback plan.
struct Track {
    id: String,
    title: String,
    album: Option<String>,
    provider_favorite: Option<bool>,
}

impl From<&Tile> for Track {
    fn from(tile: &Tile) -> Self {
        Self {
            id: tile.id.clone(),
            title: tile.title.clone(),
            album: tile.plan["album"].as_str().map(str::to_owned),
            provider_favorite: tile.plan["favorite"].as_bool(),
        }
    }
}

#[derive(Default)]
pub(super) struct Credits {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<Arc<RenderImage>>,
}

async fn credits(
    session: protocol::Session,
    id: Uuid,
    needs_cover: bool,
) -> Result<Credits, String> {
    let detail = protocol::request(
        &session.base,
        &session.token,
        "GET",
        &format!("Users/{}/Items/{id}", session.user),
        &[],
        None,
    )
    .await?;
    if detail["Id"].as_str().and_then(|n| n.parse().ok()) != Some(id) {
        return Err("Track changed".into());
    }
    let mut artist = detail["Artists"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str())
        .filter(|s| !s.trim().is_empty())
        .take(8)
        .collect::<Vec<_>>()
        .join(", ");
    if artist.is_empty() {
        artist = detail["AlbumArtist"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
    }
    let album = detail["Album"].as_str().unwrap_or_default().to_owned();
    let mut cover = None;
    if needs_cover {
        let album_id = detail["AlbumId"]
            .as_str()
            .and_then(|s| s.parse::<Uuid>().ok())
            .filter(|n| !n.is_nil() && *n != id);
        for item in album_id.into_iter().chain([id]) {
            if let Ok(bytes) = protocol::artwork(&session, item, false).await
                && let Ok(image) = instance::decode_artwork(bytes, (512, 512))
            {
                cover = Some(image_for(image));
                break;
            }
        }
    }
    Ok(Credits {
        title: String::new(),
        artist,
        album,
        cover,
    })
}

#[derive(Default)]
pub(crate) struct Music {
    #[cfg(target_family = "wasm")]
    system: media_session::Session,
    pub(super) glass: bool,
    dock: Option<Box<Dock>>,
    pub(crate) receiver: usize,
    pub(super) jacket: listening::Sleeve,
    pub(super) light: album_light::Light,
    #[cfg(not(target_os = "tvos"))]
    pub(crate) album_drag: Option<(Option<u64>, gpui::Point<gpui::Pixels>)>,
    list: Vec<Track>,
    order: Vec<usize>,
    index: usize,
    pub(super) repeat: bool,
    pub(super) shuffled: bool,
    pub(super) info: bool,
    pub(super) up_next: bool,
    pub(super) lyrics: bool,
    pub(super) favorite: bool,
    play_recorded: bool,
    pub(super) focus: Option<Button>,
    pub(super) credits: Credits,
    #[cfg(not(target_os = "tvos"))]
    pub(super) sleeve: std::rc::Rc<std::cell::Cell<Option<Bounds<gpui::Pixels>>>>,
    metadata: Option<instance::Job<Credits>>,
    #[cfg(not(target_os = "tvos"))]
    pub(super) seek: slider::Slider,
    wake: Option<gpui::Task<()>>,
    switching: bool,
    pub(super) notice: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Button {
    Collapse,
    Stop,
    Favorite,
    Queue,
    Shuffle,
    Previous,
    Play,
    Next,
    Repeat,
    Sing,
    Karaoke,
    Info,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    Route,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    Share,
    Expand,
}

impl Music {
    pub(crate) fn cycle_receiver(&mut self, step: isize) {
        self.receiver = (self.receiver as isize + step).rem_euclid(7) as usize;
    }
    #[cfg(not(target_os = "tvos"))]
    pub(crate) fn swipe_album(
        &mut self,
        id: Option<u64>,
        phase: gpui::TouchPhase,
        p: gpui::Point<gpui::Pixels>,
    ) -> bool {
        use gpui::TouchPhase::*;
        if self.lyrics || self.info || self.up_next {
            self.album_drag = None;
            return false;
        }
        if phase == Started {
            if id.is_some() || self.album_drag.is_none() {
                self.album_drag = self
                    .sleeve
                    .get()
                    .filter(|b| b.contains(&p))
                    .map(|_| (id, p));
            }
        } else if phase != Moved
            && let Some((owner, start)) = self.album_drag
            && id == owner
        {
            self.album_drag = None;
            let delta = p - start;
            if phase == Ended && delta.x.abs() > px(40.) && delta.x.abs() > delta.y.abs() * 1.65 {
                self.cycle_receiver(if delta.x < px(0.) { 1 } else { -1 });
                return true;
            }
        }
        false
    }
    #[cfg(target_family = "wasm")]
    pub(crate) fn record_art(&self) -> Option<Arc<RenderImage>> {
        self.credits.cover.clone()
    }
    pub(crate) fn docked(&self) -> bool {
        self.dock.is_some()
    }

    // The outer player owns the full canvas. Only its controls are inset.
    pub(crate) fn album_background(&self) -> gpui::Div {
        self.light.background()
    }

    pub(crate) fn expanded(&self) -> bool {
        !self.docked() && !self.list.is_empty()
    }

    pub(super) fn multiple(&self) -> bool {
        self.order.len() > 1
    }

    pub(super) fn tracks(&self) -> impl Iterator<Item = (usize, &str, bool)> {
        self.order
            .iter()
            .enumerate()
            .map(|(i, slot)| (i, self.list[*slot].title.as_str(), i == self.index))
    }

    pub(super) fn next_title(&self) -> Option<&str> {
        let next = self.order.get(self.index + 1)?;
        Some(&self.list[*next].title)
    }

    pub(super) fn queue(
        &mut self,
        tile: &Tile,
        rows: &[&Tile],
        pending: &[surface::Target],
        occurrence: usize,
    ) {
        // Import a shelf shuffle in exactly its existing order. Cross-source
        // selections stay with the shelf's resolver and its account checks.
        let upcoming = pending
            .iter()
            .rev()
            .map(|target| rows.iter().position(|t| target.matches(t)))
            .collect::<Option<Vec<_>>>();
        if let Some(upcoming) = upcoming.filter(|ids| !ids.is_empty()) {
            self.list = rows
                .iter()
                .enumerate()
                .filter(|(i, t)| t.id == tile.id || upcoming.contains(i))
                .map(|(_, t)| Track::from(*t))
                .collect();
            self.shuffled = true;
        } else {
            self.list = rows
                .iter()
                .copied()
                .take(shuffle::LIMIT)
                .map(Track::from)
                .collect();
        }
        self.index = self
            .list
            .iter()
            .enumerate()
            .filter(|(_, t)| t.id == tile.id)
            .nth(if self.shuffled { 0 } else { occurrence })
            .map(|(i, _)| i)
            .unwrap_or_else(|| {
                self.list.insert(0, Track::from(tile));
                0
            });
        self.order = (0..self.list.len()).collect();
        if self.shuffled {
            self.order = std::iter::once(self.index)
                .chain(pending.iter().rev().filter_map(|target| {
                    let row = rows.iter().find(|t| target.matches(t))?;
                    self.list.iter().position(|t| t.id == row.id)
                }))
                .collect();
            self.index = 0;
        }
    }

    fn shuffle(&mut self) {
        let current = self.order[self.index];
        if self.shuffled {
            self.order.sort_unstable();
            self.index = current;
        } else {
            self.order.swap(0, self.index);
            self.order[1..].sort_by_cached_key(|_| Uuid::new_v4());
            self.index = 0;
        }
        self.shuffled = !self.shuffled;
    }

    fn load(&mut self, player: &instance::Player, tile: &Tile, cover: Option<Arc<RenderImage>>) {
        #[cfg(target_family = "wasm")]
        self.system.clear();
        self.favorite = super::super::progress::is_favorite(tile);
        self.play_recorded = false;
        self.up_next = false;
        self.metadata = match player {
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            instance::Player::Public(_) if tile.source == browser_files::SOURCE => {
                let id = tile.id.clone();
                Some(instance::run(async move {
                    let (info, art) = crate::local_media::credits(&id).await?;
                    let text = |k: &str| {
                        info[k]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect()
                    };
                    Ok(Credits {
                        title: text("title"),
                        album: text("album"),
                        artist: text("artist"),
                        cover: art
                            .and_then(|b| instance::decode_artwork(b, (700, 700)).ok())
                            .map(image_for),
                    })
                }))
            }
            instance::Player::Library(_, session) => tile
                .id
                .parse()
                .ok()
                .map(|id| instance::run(credits(session.clone(), id, cover.is_none()))),
            _ => None,
        };
        self.credits = Credits {
            title: String::new(),
            artist: if tile.subtitle == "Audio" || tile.subtitle == tile.source_title {
                String::new()
            } else {
                tile.subtitle.clone()
            },
            album: tile.plan["album"].as_str().unwrap_or_default().into(),
            cover,
        };
    }

    fn poll(&mut self, cx: &mut Context<Bluefin>) {
        if let Some(job) = &mut self.metadata {
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                self.metadata = None;
                if let Ok(data) = result {
                    self.credits.title = data.title;
                    if !data.artist.is_empty() {
                        self.credits.artist = data.artist;
                    }
                    if !data.album.is_empty() {
                        self.credits.album = data.album;
                    }
                    self.credits.cover = data.cover.or_else(|| self.credits.cover.take());
                }
            }
        }
    }

    // Avoid drawing the entire library at the display refresh rate for a
    // one-pixel progress change. Only timed lyrics need every frame.
    pub(crate) fn refresh(&mut self, cx: &mut Context<Bluefin>) {
        if self.wake.is_none() {
            let ms = if self.docked() { 350 } else { 150 };
            let timer = cx.background_executor().timer(Duration::from_millis(ms));
            self.wake = Some(cx.spawn(async move |weak, cx| {
                timer.await;
                let _ = weak.update(cx, |this, cx| {
                    this.music.wake = None;
                    cx.notify();
                });
            }));
        }
    }
}

impl Bluefin {
    #[cfg(not(target_os = "tvos"))]
    pub(crate) fn scrubbing(&self) -> bool {
        self.music.seek.preview.is_some()
            || self.sing.slider.preview.is_some()
            || self.sing.microphone_slider.preview.is_some()
    }

    #[cfg(not(target_os = "tvos"))]
    pub(crate) fn can_pull_player(&self) -> bool {
        !self.music.info
            && !self.music.up_next
            && !self.sing.open
            && !(self.music.lyrics && self.sing.lyrics.browsing)
    }

    #[cfg(not(target_os = "tvos"))]
    pub(crate) fn moving_sleeve(&self, t: f32, left: f32, width: f32) -> Option<gpui::Div> {
        let bounds = self.music.sleeve.get()?;
        let start: f32 = bounds.size.width.into();
        let end = 9. + (width - 940.).max(0.) * 0.5;
        let x = (f32::from(bounds.origin.x) - left) * (1. - t) + end * t;
        let y = f32::from(bounds.origin.y) * (1. - t) + 9. * t;
        let side = start * (1. - t) + 44. * t;
        Some(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .child(self.music.cover(self.playing.as_ref()?, side)),
        )
    }

    #[cfg(not(target_os = "tvos"))]
    pub(crate) fn landing_player(&self, width: f32, cx: &Context<Self>) -> Option<gpui::Div> {
        let tile = self.playing.as_ref()?;
        Some(if let Some(out) = self.music_output() {
            self.music.mini(tile, &out, width, cx)
        } else {
            self.compact_player(tile, self.player.as_ref()?, false, cx)
        })
    }

    pub(crate) fn dock_music(&mut self) {
        self.mini_pull = Default::default();
        #[cfg(target_family = "wasm")]
        {
            self.room.gallery = None;
        }
        self.presented = false;
        self.pull = Default::default();
        self.slide = Default::default();
        if let (Some(player), Some(tile)) = (self.player.take(), self.playing.take()) {
            self.sing.monitor.stop();
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            if crate::host::docked(true) {
                // There is no usable decoder to keep in the mini player.
                self.library_video = None;
                self.music = Default::default();
                self.shuffle = Default::default();
                return;
            }
            self.music.info = false;
            self.music.up_next = false;
            self.music.focus = None;
            #[cfg(not(target_os = "tvos"))]
            {
                self.music.album_drag = None;
                self.music.seek.preview = None;
            }
            self.music.dock = Some(Box::new(Dock {
                player,
                tile,
                shuffle: std::mem::take(&mut self.shuffle),
            }));
        }
    }

    // Returning from Home to the same public file must keep the decoder,
    // object URL and exact playhead. Account-backed plans still go through
    // their owning library's authorization and playback path.
    pub(crate) fn resume_docked(&mut self, tile: &Tile) -> bool {
        let Some(dock) = &self.music.dock else {
            return false;
        };
        if !matches!(&dock.player, instance::Player::Public(_))
            || dock.tile.id != tile.id
            || dock.tile.source != tile.source
            || dock.tile.plan != tile.plan
        {
            return false;
        }
        let (paused, ended, _) = dock.player.state();
        if ended {
            return false;
        }
        if paused {
            dock.player.toggle();
        }
        self.restore_player();
        true
    }

    pub(crate) fn toggle_docked(&self) {
        if let Some(d) = &self.music.dock {
            d.player.toggle();
        }
    }
    pub(crate) fn restore_player(&mut self) {
        self.expand_music();
    }

    #[cfg(target_family = "wasm")]
    pub(crate) fn docked_player(&self) -> Option<&instance::Player> {
        self.music.dock.as_deref().map(|d| &d.player)
    }
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    pub(crate) fn end_docked_library(&mut self, handle: &str) -> bool {
        if !self
            .music
            .dock
            .as_ref()
            .is_some_and(|d| d.tile.plan["libraryHandle"] == handle)
        {
            return false;
        }
        self.music = Music::default();
        self.sing = Panel::default();
        self.library_video = None;
        true
    }

    fn expand_music(&mut self) {
        if let Some(dock) = self.music.dock.take() {
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            crate::host::docked(false);
            self.player = Some(dock.player);
            self.playing = Some(dock.tile);
            #[cfg(target_family = "wasm")]
            if self
                .playing
                .as_ref()
                .is_some_and(|item| item.screen_media())
                && let Some(video) = self.video_element()
                && !crate::host::direct(&video)
            {
                crate::host::television::launch(&video);
            }
            self.shuffle = dock.shuffle;
        }
    }

    pub(crate) fn music_tick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let docked = self.music.docked();
        if let Some(dock) = &self.music.dock {
            let signed_out = match &dock.player {
                instance::Player::Library(_, owner) => {
                    let library = if dock.tile.source == instance::DEVICE {
                        &self.on_device
                    } else {
                        &self.library
                    };
                    library.session.as_ref().is_none_or(|s| {
                        s.user != owner.user || s.base != owner.base || s.token != owner.token
                    })
                }
                _ => false,
            };
            if signed_out || self.player.is_some() || self.attached.starting() {
                // Drop the previous account's private art and player together.
                #[cfg(target_family = "wasm")]
                {
                    self.library_video = None;
                }
                self.music = Music::default();
                self.sing = Panel::default();
                return;
            }
            // Keep browse focus intact between track changes.
            if !self.music_output().is_some_and(|out| out.ended()) {
                return;
            }
            self.expand_music();
        }
        if self.music.repeat || self.music.shuffled {
            let ended = match self.player.as_ref() {
                Some(instance::Player::Library(p, _)) => p.natural_completion(),
                #[cfg(target_family = "wasm")]
                Some(instance::Player::Public(p)) => p.0.ended(),
                #[cfg(not(any(target_os = "tvos", target_family = "wasm")))]
                Some(instance::Player::Public(p)) => p.0.take_natural_completion(),
                _ => false,
            };
            if ended && !self.music.switching {
                let next = self.music.index + usize::from(!self.music.repeat);
                if next < self.music.order.len() {
                    self.play_track(next);
                }
            }
        } else {
            self.advance_shuffle(w, cx);
        }
        if docked {
            self.dock_music();
        }
    }

    pub(super) fn music_output(&self) -> Option<Output> {
        let (player, tile) = if let Some(dock) = &self.music.dock {
            (&dock.player, &dock.tile)
        } else {
            (self.player.as_ref()?, self.playing.as_ref()?)
        };
        let mut output = player.music(tile).or_else(|| {
            // A command to the library can take one reporting tick to replace
            // the previous item's plan. Never display or seek its old clock.
            self.music.switching.then(Output::default)
        })?;
        if self.music.switching && output.status.plan.is_none() {
            output.status.busy |=
                output.status.natural_completion || output.status.message.is_empty();
            output.status.natural_completion = false;
            output.status.position = 0.;
            output.status.duration = 0.;
        }
        Some(output)
    }

    pub(super) fn prepare_music(&mut self, state: &Output, cx: &mut Context<Self>) {
        let (player, tile) = if let Some(dock) = &self.music.dock {
            (&dock.player, &dock.tile)
        } else {
            (
                self.player.as_ref().unwrap(),
                self.playing.as_ref().unwrap(),
            )
        };
        // Record the first moving decoder clock once, including docked play.
        let started = !self.music.play_recorded
            && !state.status.busy
            && !state.status.paused
            && !state.ended()
            && state.status.position > 0.
            && (matches!(player, instance::Player::Public(_)) || state.status.plan.is_some());
        if started {
            self.remember_music_play(player, tile);
        }
        self.music.favorite = crate::progress::is_favorite(tile);
        if self.music.list.is_empty() {
            let all = self.results();
            let rows: Vec<_> = all
                .iter()
                .copied()
                .filter(|t| t.source == tile.source)
                .collect();
            let songs =
                shuffle::tracks(&rows, self.parent.as_ref(), self.preferences.skip_holidays);
            let mut music = Music::default();
            // The same recording may occur several times in a playlist.
            let occurrence = if self
                .parent
                .as_ref()
                .is_some_and(|p| p.category == "Playlist")
                && all
                    .get(self.selected)
                    .is_some_and(|t| t.id == tile.id && t.source == tile.source)
            {
                all[..self.selected]
                    .iter()
                    .filter(|t| t.id == tile.id && t.source == tile.source)
                    .count()
            } else {
                0
            };
            music.queue(tile, &songs, &self.shuffle.pending, occurrence);
            music.load(player, tile, self.artwork(tile));
            if music.shuffled {
                self.shuffle.pending.clear();
            }
            music.dock = self.music.dock.take();
            self.music = music;
        } else if self.music.credits.cover.is_none() {
            self.music.credits.cover = self.artwork(tile);
        }
        self.music.glass = self.preferences.glass;
        self.music.play_recorded |= started;
        if state.status.plan.is_some() || (!state.status.message.is_empty() && !state.status.busy) {
            self.music.switching = false;
        }
        self.music.poll(cx);
        #[cfg(target_family = "wasm")]
        self.sync_music_session(state, cx);
        if !state.status.finished && !state.status.natural_completion {
            self.music.refresh(cx);
        }
    }

    pub(super) fn play_track(&mut self, index: usize) {
        let Some(&slot) = self.music.order.get(index) else {
            return;
        };
        let track = &self.music.list[slot];
        let (Some(tile), Some(player)) = (&self.playing, &self.player) else {
            return;
        };
        let mut next;
        match player {
            instance::Player::Library(service, _) => {
                let Ok(id) = track.id.parse() else { return };
                next = tile.clone();
                next.id = track.id.clone();
                next.title = track.title.clone();
                next.subtitle.clear();
                next.plan = serde_json::json!({"album":track.album,
                    "musicScope":tile.plan["musicScope"],"favorite":track.provider_favorite});
                // Re-negotiate with the original account even when a new
                // browse page has evicted this album's displayed rows.
                let item = Item {
                    id,
                    name: track.title.clone(),
                    kind: "Audio".into(),
                    album: track.album.clone(),
                    ..Default::default()
                };
                service.send(Command::Play(Box::new(item), Default::default(), None));
                self.music.switching = true;
            }
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            instance::Player::Public(p) if tile.source == browser_files::CARD => {
                // Replaying this edition must not create a second owner for
                // the first decoder's temporary grant or object URL.
                if tile.id == track.id {
                    p.0.set_current_time(0.);
                    if p.0.paused() {
                        p.toggle();
                    }
                }
                return;
            }
            instance::Player::Public(_) => {
                let matches =
                    |t: &&Tile| t.source == tile.source && t.id == track.id && shuffle::song(t);
                let target = self.items.iter().find(matches);
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                let target = target.or_else(|| self.files.rows.iter().find(matches));
                let Some(target) = target.or_else(|| (tile.id == track.id).then_some(tile)) else {
                    self.music.notice = "This track is no longer available.".into();
                    return;
                };
                next = target.clone();
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                let local = next.source == browser_files::SOURCE;
                #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
                let local = false;
                if !local && !self.preferences.permits(&next) {
                    self.music.notice = "This source is disabled.".into();
                    return;
                }
                match host::Player::new(&next) {
                    Ok(p) => self.player = Some(instance::Player::Public(p)),
                    Err(e) => {
                        self.music.notice = e;
                        return;
                    }
                }
            }
        }
        self.sing.next_track();
        self.music.index = index;
        self.music.notice.clear();
        self.music.info = false;
        self.music
            .load(self.player.as_ref().unwrap(), &next, self.artwork(&next));
        self.playing = Some(next);
    }

    pub(crate) fn turn_record(&mut self, seek: f32) {
        self.music_seek(|out| {
            (out.status.position + out.status.duration * f64::from(seek))
                .clamp(0., out.status.duration.max(0.))
        });
    }
    pub(super) fn music_seek(&mut self, position: impl FnOnce(&Output) -> f64) {
        if let Some(player) = self.player.as_ref()
            && let Some(out) = self.music_output()
            && let Some(seconds) = out.seek_target(position(&out))
        {
            player.seek(seconds);
            self.sing.lyrics.follow();
        }
    }

    pub(super) fn music_button(&mut self, button: Button, w: &mut Window, cx: &mut Context<Self>) {
        let docked = self.music.docked();
        if docked {
            self.expand_music();
        }
        match button {
            Button::Collapse if !self.television && !motion::reduced(cx) => self
                .slide
                .input(dismiss::Drag::Release(true), motion::now()),
            Button::Collapse => self.dock_music(),
            Button::Expand => self.restore_player(),
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Button::Share => host::share(),
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Button::Route => {
                if host::can_route() {
                    host::route();
                }
            }
            Button::Stop => self.stop(w),
            Button::Play => {
                if self.music_output().is_some_and(|out| out.ended()) {
                    self.play_track(self.music.index);
                } else {
                    self.sing_command(Control::Play, cx);
                }
            }
            Button::Previous | Button::Next => {
                let forward = button == Button::Next;
                let count = self.music.order.len();
                if count > 1 {
                    let step = if forward { 1 } else { count - 1 };
                    self.shuffle = Default::default();
                    self.play_track((self.music.index + step) % count);
                } else {
                    self.music_seek(|out| out.status.position + if forward { 15. } else { -15. });
                }
            }
            Button::Repeat => self.music.repeat = !self.music.repeat,
            Button::Shuffle if self.music.multiple() => {
                self.shuffle = Default::default();
                self.music.shuffle();
            }
            Button::Shuffle => (),
            Button::Sing => {
                self.music.lyrics = !self.music.lyrics;
                self.music.info = false;
                self.music.up_next = false;
                self.sing.lyrics.follow();
            }
            Button::Karaoke => {
                self.music.info = false;
                self.music.lyrics = true;
                self.sing.open = true;
            }
            Button::Info => {
                self.music.up_next = false;
                self.music.info = !self.music.info;
            }
            Button::Queue => {
                self.music.info = false;
                self.music.up_next = !self.music.up_next;
            }
            Button::Favorite => match self.toggle_music_favorite() {
                Ok(value) => {
                    self.music.favorite = value;
                    self.music.notice.clear();
                    self.changed(cx);
                }
                Err(()) => self.music.notice = "Unable to save favorite".into(),
            },
        }
        if docked && !matches!(button, Button::Expand | Button::Stop) {
            self.dock_music();
        }
        cx.notify();
    }

    pub(crate) fn music_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        use Button::*;
        if self.music.docked() {
            if self.searching || self.reader.is_some() || self.detail.is_some() {
                return false;
            }
            match key {
                "m" => self.music_button(Expand, w, cx),
                "space" if self.television => self.music_button(Expand, w, cx),
                _ => return false,
            }
            return true;
        }
        if self.player.is_none() || self.music.list.is_empty() || self.sing.open {
            return false;
        }
        match key {
            "back" | "escape" if self.music.up_next => self.music_button(Queue, w, cx),
            "q" => self.music_button(Queue, w, cx),
            "f" => self.music_button(Favorite, w, cx),
            "back" | "escape" if self.music.info => self.music_button(Info, w, cx),
            "back" | "escape" | "m" => self.music_button(Collapse, w, cx),
            "s" => self.music_button(Sing, w, cx),
            "i" => self.music_button(Info, w, cx),
            "space" => self.music_button(Play, w, cx),
            "enter" => self.music_button(self.music.focus.unwrap_or(Play), w, cx),
            "left" | "right" | "tab" => {
                let mut buttons = vec![
                    Previous, Play, Next, Repeat, Favorite, Sing, Queue, Info, Collapse,
                ];
                if self.music.info {
                    buttons.push(Karaoke);
                    buttons.push(Stop);
                }
                if self.music.multiple() {
                    buttons.push(Shuffle);
                }
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                if host::can_route() {
                    buttons.push(Route);
                }
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                if host::can_share() {
                    buttons.push(Share);
                }
                let at = buttons
                    .iter()
                    .position(|b| Some(*b) == self.music.focus)
                    .unwrap_or(1);
                let step = if key == "left" { buttons.len() - 1 } else { 1 };
                self.music.focus = Some(buttons[(at + step) % buttons.len()]);
            }
            "up" | "down" => {
                self.music_seek(|out| out.status.position + if key == "up" { 10. } else { -10. })
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(crate) fn with_mini_player(
        &mut self,
        page: gpui::AnyElement,
        inset: Option<(gpui::Pixels, gpui::Pixels)>,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        #[cfg(target_family = "wasm")]
        let official = self.apple_music.has_playback;
        #[cfg(not(target_family = "wasm"))]
        let official = false;
        if !self.music.docked() && !official {
            return page;
        }
        #[cfg(target_family = "wasm")]
        let official_mini = official.then(|| self.apple_music_mini(cx));
        #[cfg(not(target_family = "wasm"))]
        let official_mini: Option<gpui::Div> = None;
        let mini = if let Some(mini) = official_mini {
            mini
        } else if let Some(out) = self.music_output() {
            self.prepare_music(&out, cx);
            let tile = &self.music.dock.as_ref().unwrap().tile;
            self.music
                .mini(tile, &out, visible_area(w).size.width.into(), cx)
        } else {
            let dock = self.music.dock.as_ref().unwrap();
            self.compact_player(&dock.tile, &dock.player, true, cx)
        };
        let dock = div()
            .relative()
            .flex_none()
            .w_full()
            .child(mini)
            .child(self.mini_gesture(cx));
        let column = div().flex().flex_col().flex_1().min_h_0().min_w_0();
        if let Some((x, bottom)) = inset {
            return column
                .relative()
                .child(page)
                .child(
                    div()
                        .absolute()
                        .left(x)
                        .right(x)
                        .bottom(bottom)
                        .flex()
                        .justify_center()
                        .child(dock.max_w(px(crate::player_layout::BAR_LIMIT)).occlude()),
                )
                .into_any_element();
        }
        column
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(page),
            )
            .child(dock)
            .into_any_element()
    }
}
