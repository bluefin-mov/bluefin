//! Shared Now Playing view for songs. The selected player owns all transport
//! commands. Sing never requests public lyric matches or stores voice samples.
use super::*;
use audio::Output;
use bluefin_universal::{
    service::Command,
    sing::{self, Preparation, Song},
};
use std::time::Duration;
use uuid::Uuid;

mod audio;
mod lyrics;
#[cfg(not(target_os = "tvos"))]
mod slider;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Control {
    Play,
    Sing,
    Follow,
    Line(usize),
    Paste,
    Prepare,
    Cancel,
    Mic,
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
    #[cfg(not(target_os = "tvos"))]
    slider: slider::Slider,
    monitor: audio::Monitor,
    lyrics: lyrics::Lyrics,
    controls: Vec<Control>,
    focus: Option<Control>,
    notice: String,
    paste: Option<gpui::Task<()>>,
    wake: Option<gpui::Task<()>>,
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
            *self = Self {
                open: true,
                owner: Some((item, source.clone())),
                request: Some(instance::run(async move {
                    Ok(sing::load(&s, item, &source).await)
                })),
                ..Default::default()
            };
        }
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
                        if self.vocals
                            && self.center != 0
                            && let Some(plan) = &state.status.plan
                            && player.reduce(&plan.play_session, 0)
                        {
                            self.center = 0;
                        }
                        if !song.lines.is_empty() {
                            self.lyrics.replace(song.lines, cx);
                        }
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
        self.paste = Some(cx.spawn(async move |weak, cx| {
            let lines = clipboard
                .await
                .ok()
                .flatten()
                .and_then(|c| c.text())
                .and_then(|text| lyrics::imported(&text, duration));
            let _ = weak.update(cx, |this, cx| {
                if let Some(lines) = lines {
                    this.sing.lyrics.replace(lines, cx);
                    this.sing.notice = "Pasted lyrics stay on this device for this session.".into();
                } else {
                    this.sing.notice =
                        "Copy timed LRC text for this song, then paste again.".into();
                }
                cx.notify();
            });
        }));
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
                if self.open { "Close Sing" } else { "Sing" }.to_owned(),
            ));
        }
        if !self.open || state.status.finished {
            return actions;
        }
        if self.lyrics.browsing && self.lyrics.timed() {
            actions.push((Control::Follow, "Follow lyrics".into()));
        }
        if self.lyrics.empty() && self.request.is_none() && state.status.duration > 0. {
            actions.push((Control::Paste, "Paste LRC".into()));
        }
        if self.preparing {
            actions.push((Control::Cancel, "Cancel preparation".into()));
        } else if self.can_prepare && state.status.duration > 0. && state.status.duration <= 300. {
            actions.push((Control::Prepare, "Prepare in library".into()));
        }
        if self.vocals || state.mix().is_some() {
            let level = state.mix().unwrap_or(100);
            for &n in if slider {
                &[0, 50][..]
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
                &[0, 50, 100][..]
            } else {
                &[0, 25, 50, 75, 100][..]
            } {
                actions.push((
                    Control::Center(level),
                    if level == 0 {
                        "Original".into()
                    } else {
                        format!("{level}%")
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
                "Center reduction can also soften instruments.".into()
            } else {
                "Reduce center · Also softens centered instruments".into()
            };
        }
        if self.lyrics.timed() {
            return "Select a line to seek.".into();
        }
        String::new()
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
            (Control::Adjust(delta), level) if panel.vocals || level.is_some() => Control::Lead(
                Some(level.unwrap_or(100).saturating_add_signed(delta).min(100)),
            ),
            (Control::Adjust(delta), None) if state.center => {
                Control::Center(panel.center.saturating_add_signed(delta).min(100))
            }
            _ => command,
        };
        match command {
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
                if let Some(plan) = &state.status.plan {
                    if panel.center > 0 {
                        player.reduce(&plan.play_session, 0);
                    }
                    if plan.sing.is_some()
                        && let instance::Player::Library(p, _) = player
                    {
                        p.send(Command::LeadVocal(plan.play_session.clone(), None));
                    }
                }
                *panel = Panel::default();
            }
            _ if !panel.open => return,
            Control::Follow => panel.lyrics.follow(),
            Control::Line(row) => {
                if let Some(start) = panel.lyrics.target(row, &state) {
                    player.seek(start);
                    panel.lyrics.follow();
                }
            }
            Control::Paste => panel.paste(state.status.duration, cx),
            Control::Prepare => panel.prepare(player, cx),
            Control::Cancel => {
                panel.request = None;
                panel.preparing = false;
            }
            Control::Mic if !state.status.paused && !state.status.busy => {
                panel.monitor.toggle(player)
            }
            Control::Center(n) if state.center && state.mix().is_none() && n <= 100 => {
                if let Some(plan) = &state.status.plan {
                    if player.reduce(&plan.play_session, n) {
                        panel.center = n;
                    } else {
                        panel.notice = "The audio output could not reduce the center.".into();
                    }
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
        if self.player.is_none() || self.sing.controls.is_empty() {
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
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let (tile, player) = (self.playing.as_ref()?, self.player.as_ref()?);
        let state = player.music(tile)?;
        let compact = crate::visible_area(w).size.width < px(650.);
        let short = crate::visible_area(w).size.height < px(480.);
        let cover = self.artwork(tile);
        let panel = &mut self.sing;
        let status = &state.status;
        if panel.open {
            panel.sync(player, &state, cx);
        }
        panel.monitor.pulse(
            panel.open
                && w.is_window_active()
                && !status.paused
                && !status.busy
                && !status.finished,
        );
        if !status.finished && !status.paused {
            w.request_animation_frame();
        } else if !status.finished && panel.wake.is_none() {
            // Paused native players can resume externally or complete a mix
            // while paused. Keep the view responsive without a busy frame loop.
            let timer = cx.background_executor().timer(Duration::from_millis(200));
            panel.wake = Some(cx.spawn(async move |weak, cx| {
                timer.await;
                let _ = weak.update(cx, |this, cx| {
                    this.sing.wake = None;
                    cx.notify();
                });
            }));
        }
        let slider = !cfg!(target_os = "tvos") && !self.television && !short;
        let actions = panel.controls(&state, slider);
        panel.controls = actions.iter().map(|(action, _)| *action).collect();
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .id("sing-back")
                    .cursor_pointer()
                    .rounded_full()
                    .px_3()
                    .py_2()
                    .min_h(px(44.))
                    .flex()
                    .items_center()
                    .bg(rgb(PERIWINKLE))
                    .text_color(rgb(NAVY))
                    .child("Back")
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.stop(w);
                        this.changed(cx);
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .child(tile.title.clone()),
            );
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
                .bg(rgba(0xa2acb024))
                .when(selected, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                .when(panel.focus == Some(command), |d| {
                    d.border_color(rgb(SILVER))
                })
                .hover(|d| d.border_color(rgb(PERIWINKLE)))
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
        if !panel.open || (!compact && !short) {
            let side = f32::from(crate::visible_area(w).size.height)
                .min(f32::from(crate::visible_area(w).size.width))
                * if panel.open { 0.31 } else { 0.51 };
            if let Some(cover) = cover {
                body = body.child(
                    img(cover)
                        .size(px(side))
                        .object_fit(ObjectFit::Contain)
                        .rounded_xl(),
                );
            } else if !panel.open {
                body = body.child(
                    nav_icon(Shelf::Music)
                        .size(px(side * 0.45))
                        .text_color(rgb(PERIWINKLE)),
                );
            }
        }
        if panel.open {
            let main = if panel.lyrics.empty() {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_center()
                    .child(if panel.request.is_some() {
                        "Loading Sing…"
                    } else {
                        "No lyrics for this track"
                    })
                    .when(panel.request.is_none(), |d| {
                        d.child(
                            div()
                                .text_sm()
                                .child("Paste timed LRC lyrics to follow along."),
                        )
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
        let material = self.materials[1].get_or_init(|| decode(texture::NAVY));
        let mut view = div()
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(rgb(NAVY))
            .text_color(rgb(SILVER))
            .rounded_xl()
            .p_2()
            .gap_2()
            .child(texture::layer(material, 12.))
            .child(header)
            .child(body);
        if status.finished
            || (status.plan.is_none() && matches!(player, instance::Player::Library(..)))
        {
            view = view.child(div().text_sm().child(status.message.clone()));
        } else if panel.open {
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
        let progress = (status.position / status.duration).clamp(0., 1.);
        if status.duration > 0. && progress.is_finite() {
            view = view.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .child(clock(status.position))
                    .child(
                        div()
                            .flex_1()
                            .h(px(5.))
                            .rounded_full()
                            .bg(rgba(0x8088a553))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(PERIWINKLE))
                                    .w(gpui::relative(progress as f32)),
                            ),
                    )
                    .child(clock(status.duration)),
            );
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
