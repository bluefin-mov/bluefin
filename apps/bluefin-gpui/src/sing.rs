//! Shared Now Playing view for songs. The selected player owns all transport
//! commands. Karaoke checks local lyrics first. LRCLIB requires queue consent.
use super::*;
use audio::Output;
use bluefin_universal::{
    service::Command,
    sing::{self, Preparation, Song},
};
use std::time::Duration;
use uuid::Uuid;

mod album_light;
mod audio;
pub(crate) use audio::karaoke_song;
mod lrclib;
mod lyric_sources;
mod lyrics;
mod music;
mod now_playing;
use music::Button;
pub(super) use music::Music;
#[cfg(not(target_os = "tvos"))]
mod slider;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Control {
    #[cfg(target_family = "wasm")]
    Room,
    Play,
    Sing,
    Settings,
    Follow,
    Line(usize),
    Paste,
    Online(bool),
    Retry,
    Source,
    Prepare,
    Cancel,
    Mic,
    MicLevel(u8),
    MicAdjust(i8),
    Center(u8),
    Lead(Option<u8>),
    Adjust(i8),
}

#[derive(Default)]
pub(super) struct Panel {
    open: bool,
    owner: Option<(Uuid, String)>,
    request: Option<instance::Job<Song>>,
    preparing: bool,
    can_prepare: bool,
    vocals: bool,
    center: u8,
    #[cfg(target_family = "wasm")]
    source_offset: std::rc::Rc<std::cell::Cell<f64>>,
    #[cfg(not(target_os = "tvos"))]
    slider: slider::Slider,
    #[cfg(not(target_os = "tvos"))]
    microphone_slider: slider::Slider,
    monitor: audio::Monitor,
    lyrics: lyrics::Lyrics,
    sources: lyric_sources::Sources,
    controls: Vec<Control>,
    focus: Option<Control>,
    notice: String,
    paste: Option<(Uuid, gpui::Task<()>)>,
}

// The request ID belongs to the operation, even while waiting for the
// creation response. Dropping a pending job cancels at both ends.
struct Pending(Option<Preparation>);
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(job) = self.0.take() {
            instance::schedule(job.cancel());
        }
    }
}

impl Panel {
    // Only the mode and explicit queue consent survive a change of track.
    // Dropping every outstanding job also retires late completions.
    fn next_track(&mut self) {
        let online = self.sources.online;
        let mic_level = self.monitor.level();
        *self = Self {
            open: self.open,
            ..Self::default()
        };
        self.sources.online = online;
        self.monitor.set_level(mic_level);
    }

    fn sync(&mut self, player: &instance::Player, state: &Output, cx: &mut Context<Bluefin>) {
        if let instance::Player::Library(_, session) = player
            && let Some(plan) = &state.status.plan
            && self
                .owner
                .as_ref()
                .is_none_or(|(item, source)| *item != plan.item.id || source != &plan.media_source)
        {
            let item = plan.item.id;
            let source = plan.media_source.clone();
            let s = session.clone();
            self.next_track();
            self.owner = Some((item, source.clone()));
            self.request = Some(instance::run(async move {
                Ok(sing::load(&s, item, &source).await)
            }));
        }
        // Progressive transcoded audio has a zero-based decoder clock. Lyrics
        // retain the original source timeline, just like the main Sing view.
        #[cfg(target_family = "wasm")]
        self.source_offset.set(state.offset());
        if let Some(job) = &mut self.request {
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                self.request = None;
                self.preparing = false;
                match result {
                    Ok(song) => {
                        self.can_prepare = song.can_prepare;
                        self.vocals = song.vocals;
                        // A completed preparation replaces the center controls.
                        // Keep "Original" truthful until a lead level is selected.
                        if self.vocals && self.center != 0 && player.reduce_for(state, 0) {
                            self.center = 0;
                        }
                        self.library_lyrics(song, state.status.duration, cx);
                    }
                    Err(e) => self.notice = e,
                }
            }
        }
        if state.mix().is_some() || state.failed_center {
            self.center = 0;
        }
    }

    fn prepare(&mut self, player: &instance::Player, cx: &mut Context<Bluefin>) {
        if self.request.is_some() || !self.can_prepare {
            return;
        }
        let instance::Player::Library(_, session) = player else {
            return;
        };
        let Some((item, source)) = self.owner.as_ref() else {
            return;
        };
        let Some(preparation) = Preparation::new(session, *item, source) else {
            return;
        };
        let executor = cx.background_executor().clone();
        self.preparing = true;
        self.request = Some(instance::run(async move {
            let mut guard = Pending(Some(preparation));
            let result = guard
                .0
                .as_ref()
                .unwrap()
                .run(|ms| executor.timer(Duration::from_millis(ms)))
                .await;
            if result.is_ok() {
                guard.0 = None;
            }
            result
        }));
    }

    fn paste(&mut self, duration: f64, cx: &mut Context<Bluefin>) {
        let clipboard = cx.read_from_clipboard_async();
        let id = Uuid::new_v4();
        self.paste = Some((
            id,
            cx.spawn(async move |weak, cx| {
                let lines = clipboard
                    .await
                    .ok()
                    .flatten()
                    .and_then(|c| c.text())
                    .and_then(|text| lyric_sources::import(&text, duration));
                let _ = weak.update(cx, |this, cx| {
                    if this
                        .sing
                        .paste
                        .as_ref()
                        .is_none_or(|(pending, _)| *pending != id)
                    {
                        return;
                    }
                    if let Some(lines) = lines {
                        this.sing.pasted_lyrics(lines, cx);
                        this.sing.notice =
                            "Pasted lyrics stay on this device for this track.".into();
                    } else {
                        this.sing.notice =
                            "Copy timed LRC text for this song, then paste again.".into();
                    }
                    cx.notify();
                });
            }),
        ));
    }

    fn controls(&self, state: &Output, slider: bool) -> Vec<(Control, String)> {
        let mut actions = vec![];
        if !state.status.finished {
            actions.push((
                Control::Play,
                if state.status.paused { "Play" } else { "Pause" }.to_owned(),
            ));
            actions.push((
                Control::Sing,
                if self.open { "Back to player" } else { "Sing" }.to_owned(),
            ));
        }
        if !self.open || state.status.finished {
            return actions;
        }
        #[cfg(target_family = "wasm")]
        if self.lyrics.timed() && super::host::room_mode() != crate::catalog::RoomMode::Off {
            actions.push((Control::Room, "Karaoke room".into()));
        }
        if self.lyrics.browsing && self.lyrics.timed() {
            actions.push((Control::Follow, "Follow lyrics".into()));
        }
        if state.timed() {
            actions.push((Control::Paste, "Paste LRC".into()));
        }
        self.lyric_controls(&mut actions);
        if self.preparing {
            actions.push((Control::Cancel, "Cancel preparation".into()));
        } else if self.can_prepare && state.status.duration > 0. && state.status.duration <= 300. {
            actions.push((Control::Prepare, "Prepare in library".into()));
        }
        if self.vocals || state.mix().is_some() {
            let level = state.mix().unwrap_or(100);
            for &n in if slider {
                &[0][..]
            } else {
                &[0, 25, 50, 75, 100][..]
            } {
                actions.push((
                    Control::Lead(Some(n)),
                    if n == 0 {
                        "Backing".into()
                    } else {
                        format!("{n}%")
                    },
                ));
            }
            if !slider && state.mix().is_some() {
                if level > 0 {
                    actions.push((Control::Adjust(-5), "−5".into()));
                }
                if level < 100 {
                    actions.push((Control::Adjust(5), "+5".into()));
                }
            }
            actions.push((Control::Lead(None), "Original".into()));
        } else if state.center && !state.failed_center {
            for &level in if slider {
                &[0][..]
            } else {
                &[0, 25, 50, 75, 100][..]
            } {
                actions.push((
                    Control::Center(level),
                    if level == 0 {
                        "Original".into()
                    } else {
                        if level == 100 {
                            "Minimum".to_owned()
                        } else {
                            format!("{}%", 100 - level)
                        }
                    },
                ));
            }
        }
        if let Some(label) = self.monitor.label()
            && !state.status.paused
            && !state.status.busy
        {
            actions.push((Control::Mic, label.into()));
        }
        if !slider && self.monitor.active() {
            if self.monitor.level() > 0 {
                actions.push((Control::MicAdjust(-5), "Mic −5".into()));
            }
            if self.monitor.level() < 100 {
                actions.push((Control::MicAdjust(5), "Mic +5".into()));
            }
        }
        actions
    }

    fn detail(&self, state: &Output, slider: bool) -> String {
        if !self.notice.is_empty() {
            return self.notice.clone();
        }
        if self.preparing {
            return "Preparing separate vocals in your library…".into();
        }
        if state.status.busy {
            return "Preparing playback…".into();
        }
        if state.status.message.starts_with("This mix is unavailable") {
            return state.status.message.clone();
        }
        if self.monitor.pending() {
            return "Starting microphone… Allow access when asked, or cancel.".into();
        }
        if self.monitor.failed() {
            return "Microphone unavailable. Check permissions and the input device.".into();
        }
        if self.monitor.active() {
            return "Local microphone monitor · Use headphones".into();
        }
        if slider && (state.mix().is_some() || self.vocals) {
            return if self.lyrics.timed() {
                "Select a line to seek.".into()
            } else {
                String::new()
            };
        }
        if let Some(level) = state.mix() {
            return format!("Lead vocal {level}% · Library mix");
        }
        if self.vocals {
            return "Lead vocal · Choose a library mix".into();
        }
        if state.failed_center {
            return "Center reduction unavailable on this player.".into();
        }
        if state.center {
            return if slider {
                "Stereo reduction also softens centered instruments and retains some vocals. Separate vocal tracks give finer control.".into()
            } else {
                "Reduce center · Also softens centered instruments".into()
            };
        }
        if self.lyrics.timed() {
            return "Select a line to seek. Vocal adjustment is unavailable for this source."
                .into();
        }
        "Vocal adjustment is unavailable for this source.".into()
    }
}

impl Bluefin {
    fn sing_command(&mut self, command: Control, cx: &mut Context<Self>) {
        let (Some(player), Some(tile)) = (&self.player, &self.playing) else {
            return;
        };
        let Some(state) = player.music(tile) else {
            return;
        };
        let panel = &mut self.sing;
        panel.notice.clear();
        panel.focus = panel.focus.filter(|&focused| focused == command);
        let command = match (command, state.mix()) {
            (Control::MicAdjust(delta), _) => {
                Control::MicLevel(panel.monitor.level().saturating_add_signed(delta).min(100))
            }
            (Control::Adjust(delta), level) if panel.vocals || level.is_some() => Control::Lead(
                Some(level.unwrap_or(100).saturating_add_signed(delta).min(100)),
            ),
            (Control::Adjust(delta), None) if state.center => {
                Control::Center(panel.center.saturating_add_signed(-delta).min(100))
            }
            _ => command,
        };
        match command {
            #[cfg(target_family = "wasm")]
            Control::Room => {
                panel.monitor.stop();
                self.enter_room(cx);
                return;
            }
            Control::Play => {
                panel.monitor.stop();
                match player {
                    instance::Player::Library(service, _) => {
                        service.send(Command::Pause(!state.status.paused))
                    }
                    instance::Player::Public(_) => player.toggle(),
                }
            }
            Control::Sing if !panel.open => panel.open = true,
            Control::Sing => {
                if state.status.busy {
                    return;
                }
                if panel.center > 0 {
                    player.reduce_for(&state, 0);
                }
                if let Some(plan) = &state.status.plan {
                    if plan.sing.is_some()
                        && let instance::Player::Library(p, _) = player
                    {
                        p.send(Command::LeadVocal(plan.play_session.clone(), None));
                    }
                }
                *panel = Panel::default();
            }
            Control::Settings => panel.open = true,
            _ if !panel.open && !self.music.lyrics => return,
            Control::Follow => panel.lyrics.follow(),
            Control::Line(row) => {
                if let Some(start) = panel.lyrics.target(row, &state) {
                    player.seek(start);
                    panel.lyrics.follow();
                }
            }
            Control::Paste => panel.paste(state.status.duration, cx),
            Control::Online(enabled) => panel.set_online(enabled),
            Control::Retry => panel.retry_lyrics(player),
            Control::Source => panel.open_source(cx),
            Control::Prepare => panel.prepare(player, cx),
            Control::Cancel => {
                panel.request = None;
                panel.preparing = false;
            }
            Control::Mic if !state.status.paused && !state.status.busy => {
                panel.monitor.toggle(player)
            }
            Control::MicLevel(level) if level <= 100 && panel.monitor.active() => {
                panel.monitor.set_level(level);
            }
            Control::Center(n) if state.center && state.mix().is_none() && n <= 100 => {
                if player.reduce_for(&state, n) {
                    panel.center = n;
                } else {
                    panel.notice = "The audio output could not reduce the center.".into();
                }
            }
            Control::Lead(level) if !state.status.busy && state.mix() != level => {
                if let instance::Player::Library(p, _) = player
                    && let Some(plan) = &state.status.plan
                    && panel.owner.as_ref().is_some_and(|(item, source)| {
                        *item == plan.item.id && *source == plan.media_source
                    })
                {
                    panel.monitor.stop();
                    p.send(Command::LeadVocal(plan.play_session.clone(), level));
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn sing_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.player.is_none() {
            return false;
        }
        if self.music.lyrics && !self.sing.open {
            match key {
                "escape" | "back" | "s" => self.music.lyrics = false,
                "up" | "down" => self.sing.lyrics.select(if key == "up" { -1 } else { 1 }),
                "enter" => {
                    if let Some(row) = self.sing.lyrics.selected() {
                        self.sing_command(Control::Line(row), cx);
                    }
                }
                _ => return false,
            }
            cx.notify();
            return true;
        }
        if !self.sing.open || self.sing.controls.is_empty() {
            return false;
        }
        let panel = &mut self.sing;
        match key {
            "s" => self.sing_command(Control::Sing, cx),
            "escape" | "back" if panel.open => self.sing_command(Control::Sing, cx),
            "left" | "right" => {
                let i = panel
                    .focus
                    .and_then(|v| panel.controls.iter().position(|&c| c == v))
                    .unwrap_or(0);
                let n = panel.controls.len();
                let next = if key == "left" {
                    (i + n - 1) % n
                } else {
                    (i + 1) % n
                };
                panel.focus = Some(panel.controls[next]);
                panel.lyrics.follow();
            }
            "-" | "+" | "=" if panel.open => {
                self.sing_command(Control::Adjust(if key == "-" { -5 } else { 5 }), cx)
            }
            "up" | "down" if panel.open => {
                panel.focus = None;
                panel.lyrics.select(if key == "up" { -1 } else { 1 });
            }
            "enter" => {
                let command = panel
                    .lyrics
                    .selected()
                    .map(Control::Line)
                    .or(panel
                        .focus
                        .filter(|focused| panel.controls.contains(focused)))
                    .unwrap_or(Control::Play);
                self.sing_command(command, cx);
            }
            "space" => self.sing_command(Control::Play, cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn sing_playback(
        &mut self,
        w: &mut Window,
        moving: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let state = self.music_output()?;
        self.prepare_music(&state, cx);
        let animate =
            w.is_window_active() && !state.status.paused && !state.status.busy && !state.ended();
        self.music.light.update(
            self.music.credits.cover.as_ref(),
            animate,
            motion::reduced(cx),
        );
        let area = crate::visible_area(w).size;
        let compact = area.width < px(650.);
        let short = area.height < px(480.);
        let status = &state.status;
        if (self.sing.open || self.music.lyrics) && animate && !motion::reduced(cx) {
            w.request_animation_frame();
        }
        if !self.sing.open || state.ended() {
            let inline = if self.music.lyrics && !state.ended() {
                let (tile, player) = (self.playing.as_ref()?, self.player.as_ref()?);
                let panel = &mut self.sing;
                panel.sync(player, &state, cx);
                panel.sync_lyrics(tile, player, &self.music.credits, &state, cx);
                let font = if compact { 24. } else { 30. };
                let mut lyrics = div().size_full().flex().flex_col().gap_1();
                if panel.lyrics.empty() {
                    lyrics = lyrics.child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_center()
                            .child(panel.lyric_status(&state).to_owned()),
                    );
                } else {
                    lyrics = lyrics.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .child(panel.lyrics.view(&state, font, cx)),
                    );
                }
                let mut actions = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_none()
                    .gap_2();
                if panel.lyrics.browsing && panel.lyrics.timed() {
                    actions = actions.child(
                        div()
                            .id("lyrics-follow")
                            .min_h(px(36.))
                            .px_2()
                            .cursor_pointer()
                            .text_sm()
                            .child("Follow lyrics")
                            .on_click(
                                cx.listener(|ui, _, _, cx| ui.sing_command(Control::Follow, cx)),
                            ),
                    );
                }
                actions = actions.child(
                    div()
                        .id("lyrics-options")
                        .min_h(px(36.))
                        .px_2()
                        .cursor_pointer()
                        .text_sm()
                        .child("Lyrics & Sing options")
                        .on_click(
                            cx.listener(|ui, _, _, cx| ui.sing_command(Control::Settings, cx)),
                        ),
                );
                Some(lyrics.child(actions))
            } else {
                None
            };
            if self.sing.open {
                self.sing = Default::default();
            }
            let room =
                if self.music.receiver != 0 && !moving && !self.music.info && !self.music.up_next {
                    let side = Music::layout(area, self.television).8;
                    let name = &self.playing.as_ref()?.title;
                    let lamp = self.room.lamp();
                    let jacket = self.music.jacket.texture(
                        self.music.credits.cover.as_ref(),
                        name,
                        side * 0.65,
                        lamp,
                        w,
                    );
                    let progress = if state.timed() {
                        (status.position / status.duration).clamp(0., 1.) as f32
                    } else {
                        0.
                    };
                    let receiver = self.album_receiver(
                        w,
                        side,
                        status.paused || status.busy || state.ended(),
                        progress,
                        jacket,
                        cx,
                    );
                    self.room.environment.desk.set(if area.width > area.height {
                        0.76
                    } else {
                        0.417
                    });
                    Some((self.room.wall(&mut self.cabinets, w, cx), receiver))
                } else {
                    None
                };
            return Some(self.music.now_playing(
                self.playing.as_ref()?,
                &state,
                area,
                self.television,
                moving,
                room,
                inline,
                cx,
            ));
        }
        let (tile, player) = (self.playing.as_ref()?, self.player.as_ref()?);
        let panel = &mut self.sing;
        panel.sync(player, &state, cx);
        panel.sync_lyrics(tile, player, &self.music.credits, &state, cx);
        panel
            .monitor
            .pulse(w.is_window_active() && !status.paused && !status.busy);
        #[cfg(not(target_os = "tvos"))]
        if !panel.monitor.active() {
            panel.microphone_slider.preview = None;
        }
        if w.is_window_active()
            && !status.paused
            && (panel.lyrics.timed() || panel.monitor.active() || panel.monitor.pending())
        {
            w.request_animation_frame();
        }
        let slider = !cfg!(target_os = "tvos") && !self.television && !short;
        let actions = panel.controls(&state, slider);
        panel.controls = actions.iter().map(|(action, _)| *action).collect();
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .when(compact && !short && area.width >= px(450.), |d| {
                d.child(self.music.cover(tile, 42.))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .child(tile.title.clone()),
                    )
                    .when_some(crate::quality::label(tile, player), |d, text| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(rgb(material::PLAYER_INK))
                                .truncate()
                                .child(text),
                        )
                    }),
            );
        header = header.child(crate::video::output_buttons());
        let mut controls = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .items_center()
            .justify_center();
        for (i, (command, label)) in actions.into_iter().enumerate() {
            let selected = match command {
                Control::Sing => panel.open,
                Control::Lead(n) => state.mix() == n,
                Control::Center(n) => panel.center == n,
                Control::Mic => panel.monitor.active(),
                _ => false,
            };
            let button = div()
                .id(("sing-control", i))
                .role(gpui::Role::Button)
                .aria_label(label.clone())
                .aria_selected(selected)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .min_w(px(44.))
                .min_h(px(if short { 36. } else { 44. }))
                .px_2()
                .rounded_full()
                .text_sm()
                .cursor_pointer()
                .border_2()
                .border_color(rgba(0))
                .map(material::player_button)
                .when(selected, |d| d.bg(material::player_selected()))
                .when(panel.focus == Some(command), |d| {
                    d.bg(material::player_focus())
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.sing_command(command, cx)));
            if i < 2 {
                header = header.child(button);
            } else {
                controls = controls.child(button);
            }
        }
        let mut body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .items_center()
            .justify_center()
            .gap_4();
        if !compact && !short {
            let side = f32::from(area.height.min(area.width)) * 0.31;
            body = body.child(self.music.cover(tile, side));
        }
        {
            let main = if panel.lyrics.empty() {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_center()
                    .child(panel.lyric_status(&state).to_owned())
                    .when(state.timed() && !panel.loading_lyrics(), |d| {
                        d.child(div().text_sm().child(panel.lyric_hint()))
                    })
            } else {
                panel.lyrics.view(
                    &state,
                    if short {
                        20.
                    } else if compact {
                        25.
                    } else if self.television {
                        38.
                    } else {
                        32.
                    },
                    cx,
                )
            };
            body = body.child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .justify_center()
                    .items_center()
                    .child(main),
            );
        }
        let mut view = div()
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .text_color(rgb(material::PLAYER_INK))
            .p_2()
            .gap_2()
            .overflow_hidden()
            .child(header)
            .child(body);
        if status.finished
            || (status.plan.is_none() && matches!(player, instance::Player::Library(..)))
        {
            view = view.child(div().text_sm().child(status.message.clone()));
        } else if panel.open {
            if let Some(note) = panel.lyric_note(&state) {
                view = view.child(
                    div()
                        .text_center()
                        .text_sm()
                        .text_color(rgb(material::PLAYER_INK))
                        .child(note.to_owned()),
                );
            }
            let detail = panel.detail(&state, slider);
            if !detail.is_empty() {
                view = view.child(div().text_center().text_sm().child(detail));
            }
            #[cfg(not(target_os = "tvos"))]
            if slider && !status.busy && !panel.preparing {
                if panel.vocals || state.mix().is_some() {
                    view = view.child(panel.slider.view(state.mix().unwrap_or(100), true, cx));
                } else if state.center && !state.failed_center {
                    view = view.child(panel.slider.view(panel.center, false, cx));
                }
            }
            #[cfg(not(target_os = "tvos"))]
            if slider && panel.monitor.active() {
                view = view.child(
                    panel
                        .microphone_slider
                        .microphone(panel.monitor.level(), cx),
                );
            }
            view = view.child(controls);
            if !short
                && panel.monitor.label().is_some()
                && !status.paused
                && !panel.monitor.active()
            {
                view =
                    view.child(div().text_center().text_xs().child(
                        "Use headphones before monitoring. Your voice stays on this device.",
                    ));
            }
        }
        if state.timed() {
            view = view.child(self.music.timeline(&state, true, cx));
        }
        if !tile.credit.is_empty() {
            view = view.child(div().text_xs().truncate().child(tile.credit.clone()));
        }
        Some(view)
    }
}

fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(all(test, feature = "render-tests", target_os = "linux"))]
mod acceptance;

#[cfg(target_family = "wasm")]
pub(super) struct Screen {
    lines: std::rc::Rc<Vec<bluefin_universal::sing::Line>>,
    times: Vec<(f64, usize)>,
    offset: std::rc::Rc<std::cell::Cell<f64>>,
    words: std::cell::RefCell<Vec<PaintWord>>,
    word_row: std::cell::Cell<Option<usize>>,
    ready: std::cell::Cell<bool>,
}
#[cfg(target_family = "wasm")]
struct PaintWord {
    start: f64,
    end: f64,
    element: web_sys::Element,
    paint: u16,
}
#[cfg(target_family = "wasm")]
impl Panel {
    pub(super) fn has_screen(&self) -> bool {
        self.open && self.lyrics.timed()
    }
    pub(super) fn screen(&self) -> Option<Screen> {
        self.has_screen()
            .then(|| self.lyrics.screen(self.source_offset.clone()))
    }
}
// Paint only the interval supplied by the lyric source, including backward seeks.
#[cfg(any(test, target_family = "wasm"))]
fn cue_paint(start: f64, end: f64, position: f64) -> u16 {
    if !position.is_finite()
        || !start.is_finite()
        || !end.is_finite()
        || end <= start
        || position < start
    {
        0
    } else if position >= end {
        102
    } else {
        1 + (((position - start) / (end - start) * 100.) as u16).min(100)
    }
}
#[cfg(target_family = "wasm")]
impl Screen {
    pub(super) fn update(&self, root: &web_sys::HtmlElement, position: f64) {
        let position = position + self.offset.get();
        let count = self.times.partition_point(|(t, _)| *t <= position);
        let row = count.to_string();
        let index = count.checked_sub(1).map(|i| self.times[i].1);
        let changed = !self.ready.get()
            || self.word_row.get() != index
            || root.get_attribute("data-row").as_deref() != Some(&row);
        if changed {
            let _ = root.set_attribute("data-row", &row);
            for (tag, line) in [
                ("span:first-child", index.and_then(|i| i.checked_sub(1))),
                ("strong", index),
                ("span:last-child", Some(index.map_or(0, |i| i + 1))),
            ] {
                if let Ok(Some(el)) = root.query_selector(&format!(".lyric-screen {tag}")) {
                    let text = line
                        .and_then(|i| self.lines.get(i))
                        .map_or("", |line| line.text.as_str());
                    if el.text_content().as_deref() != Some(text) {
                        el.set_text_content(Some(text));
                        let _ = el.set_attribute(
                            "data-length",
                            match text.chars().count() {
                                0..=40 => "short",
                                41..=74 => "medium",
                                _ => "long",
                            },
                        );
                    }
                }
            }
            self.word_row.set(index);
            self.ready.set(true);
            self.words.borrow_mut().clear();
            if let Some(document) = root.owner_document() {
                for (selector, part) in [
                    ("span:first-child", index.and_then(|i| i.checked_sub(1))),
                    ("strong", index),
                    ("span:last-child", Some(index.map_or(0, |i| i + 1))),
                ] {
                    let Some(line) = part.and_then(|i| self.lines.get(i)) else {
                        continue;
                    };
                    if line.cues.is_empty() {
                        continue;
                    }
                    let mut cursor = 0;
                    let valid = line.cues.iter().all(|&(start, end, from, to)| {
                        let good = start.is_finite()
                            && end.is_finite()
                            && end > start
                            && from >= cursor
                            && from < to
                            && line.text.get(cursor..from).is_some()
                            && line.text.get(from..to).is_some();
                        cursor = to;
                        good
                    });
                    if !valid {
                        continue;
                    }
                    let Ok(Some(element)) =
                        root.query_selector(&format!(".lyric-screen {selector}"))
                    else {
                        continue;
                    };
                    element.set_text_content(None);
                    cursor = 0;
                    for &(start, end, from, to) in &line.cues {
                        if cursor < from {
                            if let Ok(gap) = document.create_element("b") {
                                gap.set_text_content(line.text.get(cursor..from));
                                let _ =
                                    gap.set_attribute("style", "font:inherit;white-space:pre-wrap");
                                let _ = element.append_child(&gap);
                            }
                        }
                        if let Ok(word) = document.create_element("b") {
                            word.set_text_content(line.text.get(from..to));
                            let _ = element.append_child(&word);
                            self.words.borrow_mut().push(PaintWord {
                                start,
                                end,
                                element: word,
                                paint: u16::MAX,
                            });
                        }
                        cursor = to;
                    }
                    if cursor < line.text.len() {
                        if let Ok(tail) = document.create_element("b") {
                            tail.set_text_content(line.text.get(cursor..));
                            let _ =
                                tail.set_attribute("style", "font:inherit;white-space:pre-wrap");
                            let _ = element.append_child(&tail);
                        }
                    }
                }
            }
        }
        // Keep browser-shaped words intact. The only moving boundary comes
        // from supplied cue intervals. Untimed lyrics retain plain text.
        for word in self.words.borrow_mut().iter_mut() {
            let paint = cue_paint(word.start, word.end, position);
            if word.paint == paint {
                continue;
            }
            word.paint = paint;
            let base = "font:inherit;white-space:pre-wrap;text-shadow:none;";
            let style = match paint {
                0 => format!("{base}color:#bbc3d4"),
                102 => format!("{base}color:white"),
                n => format!(
                    "{base}color:transparent;background:linear-gradient(90deg,#{:06x} {}%,#bbc3d4 {}%);background-clip:text;-webkit-background-clip:text",
                    PERIWINKLE,
                    n - 1,
                    n - 1
                ),
            };
            let _ = word.element.set_attribute("style", &style);
        }
    }
}

#[cfg(test)]
mod experience_tests {
    use super::*;
    #[test]
    fn room_words_follow_actual_cues_and_rewind() {
        for (position, expected) in [(3., 102), (2.5, 51), (2., 1), (1., 0)] {
            assert_eq!(cue_paint(2., 3., position), expected);
        }
        assert_eq!(cue_paint(2., 3., f64::NAN), 0);
        assert_eq!(cue_paint(3., 2., 2.5), 0);
        assert_eq!(cue_paint(2., f64::INFINITY, 2.5), 0);
    }
    #[test]
    fn vocal_slider_has_clear_endpoints_without_duplicate_presets() {
        let mut panel = Panel::default();
        panel.open = true;
        panel.vocals = true;
        let mut output = Output::default();
        output.status.duration = 180.;
        let actions = panel.controls(&output, true);
        let lead: Vec<_> = actions
            .iter()
            .filter_map(|(c, _)| {
                if let Control::Lead(v) = c {
                    Some(*v)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(lead, vec![Some(0), None]);
        assert!(!actions.iter().any(|(c, _)| matches!(c, Control::Center(_))));
        panel.vocals = false;
        output.center = true;
        assert!(panel.detail(&output, true).contains("centered instruments"));
        output.center = false;
        assert!(panel.detail(&output, true).contains("unavailable"));
    }
}
