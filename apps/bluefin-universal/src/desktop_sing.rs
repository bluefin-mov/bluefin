//! Native Karaoke uses the playing account, source and player clock. No timer advances the song.
use super::{PlaybackCommand, PlaybackView};
use crate::{
    playback::Plan,
    protocol::Session,
    sing::{self, Line, Voice},
};
use eframe::egui;
use std::sync::mpsc;

#[cfg(any(target_os = "linux", target_os = "windows"))]
use crate::sing::microphone;

#[derive(Default)]
pub(super) struct Panel {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    microphone: microphone::Monitor,
    owner: Option<(String, String, uuid::Uuid)>,
    pending: Option<mpsc::Receiver<Option<Vec<Line>>>>,
    task: Option<tokio::task::JoinHandle<()>>,
    lines: Vec<Line>,
    amount: f64,
    follow: bool,
    active: Option<usize>,
    prepared: bool,
    vocal: u8,
    vocal_source: Option<u8>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Panel {
    fn load(&mut self, ctx: egui::Context, session: &Session, plan: &Plan) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if let Ok(runtime) = crate::public_transport::runtime() {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let session = session.clone();
            let item = plan.item.id;
            let source = plan.media_source.clone();
            self.task = Some(runtime.spawn(async move {
                let lines = Some(sing::load(&session, item, &source).await.lines);
                let _ = tx.send(lines);
                ctx.request_repaint();
            }));
        }
    }

    pub(super) fn clear(&mut self) {
        if self.owner.is_some() {
            *self = Self::default();
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        service: &dyn PlaybackView,
        session: &Session,
        plan: &Plan,
        position: f64,
        _playing: bool,
    ) {
        let owner = (
            plan.play_session.clone(),
            plan.media_source.clone(),
            plan.item.id,
        );
        if self
            .owner
            .as_ref()
            .is_some_and(|old| old.2 == owner.2 && old.1 == owner.1)
        {
            self.owner = Some(owner.clone());
        }
        if self.owner.as_ref() != Some(&owner) {
            self.clear();
        }
        if self.owner.is_none() {
            if !ui.button("Karaoke").clicked() {
                return;
            }
            self.owner = Some(owner);
            self.follow = true;
            self.prepared = plan.sing.is_some();
            self.load(ui.ctx().clone(), session, plan);
        }
        if self.prepared != plan.sing.is_some() {
            self.prepared = plan.sing.is_some();
            // A newly prepared package can add word timing to a song that previously
            // had only ordinary lyrics. Keep the displayed lines during the refresh.
            self.load(ui.ctx().clone(), session, plan);
        }
        let reduce = |amount| {
            service.send(PlaybackCommand::ReduceCenter(
                plan.play_session.clone(),
                amount,
            ))
        };
        if ui.button("Close Karaoke").clicked() {
            reduce(0.0);
            if plan.sing.is_some() {
                service.send(PlaybackCommand::LeadVocal(plan.play_session.clone(), None));
            }
            self.clear();
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Lead vocal");
            let active = plan.sing.as_ref().map(|mix| mix.0);
            for level in [None, Some(0), Some(25), Some(50), Some(75), Some(100)] {
                let title = match level {
                    None => "Original".to_owned(),
                    Some(0) => "Backing only".to_owned(),
                    Some(n) => format!("{n}%"),
                };
                if ui.selectable_label(level == active, title).clicked() && level != active {
                    service.send(PlaybackCommand::LeadVocal(plan.play_session.clone(), level));
                }
            }
        });
        if let Some((level, _)) = &plan.sing {
            if self.vocal_source != Some(*level) {
                self.vocal = *level;
                self.vocal_source = Some(*level);
            }
            let response = ui.add(egui::Slider::new(&mut self.vocal, 0..=100).text("Lead vocal %"));
            if response.drag_stopped() || (response.changed() && !response.dragged()) {
                service.send(PlaybackCommand::LeadVocal(
                    plan.play_session.clone(),
                    Some(self.vocal),
                ));
            }
        } else {
            self.vocal_source = None;
        }
        if plan.sing.is_none()
            && let Some(audio) = service.diagnostics()
            && audio.audio_channels == 2
        {
            let response =
                ui.add(egui::Slider::new(&mut self.amount, 0.0..=1.0).text("Reduce center"));
            if response.drag_stopped() || (response.changed() && !response.dragged()) {
                reduce(self.amount);
            }
            if audio.sing_unavailable {
                ui.label("Center reduction is unavailable on this player.");
            } else {
                ui.small("Softens centered vocals and instruments together.");
            }
        }
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        self.microphone.show(ui, _playing);
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    if self.lines.is_empty() {
                        return;
                    }
                }
                result => {
                    self.lines = result.ok().flatten().unwrap_or_default();
                    self.pending = None;
                }
            }
        }
        if self.lines.is_empty() {
            ui.label("No lyrics available for this track.");
            return;
        }
        let active = self
            .lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| {
                line.start
                    .filter(|&start| start <= position)
                    .map(|start| (i, start))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        let center =
            ui.checkbox(&mut self.follow, "Follow lyrics").changed() || active != self.active;
        self.active = active;
        egui::ScrollArea::vertical()
            .id_salt("sing-lyrics")
            .max_height(240.0)
            .show(ui, |ui| {
                for (i, line) in self.lines.iter().enumerate() {
                    let current = line.singing(position, Some(i) == active);
                    let mut text = egui::text::LayoutJob::default();
                    let format = egui::TextFormat {
                        font_id: egui::FontId::proportional(21.0),
                        color: if current || line.start.is_none() {
                            ui.visuals().text_color()
                        } else {
                            ui.visuals().text_color().gamma_multiply(0.7)
                        },
                        ..Default::default()
                    };
                    if let Some(&(_, _, from, to)) = line
                        .cues
                        .iter()
                        .find(|&&(start, end, _, _)| current && start <= position && position < end)
                    {
                        text.append(&line.text[..from], 0.0, format.clone());
                        text.append(
                            &line.text[from..to],
                            0.0,
                            egui::TextFormat {
                                background: ui.visuals().selection.bg_fill,
                                color: ui.visuals().selection.stroke.color,
                                ..format.clone()
                            },
                        );
                        text.append(&line.text[to..], 0.0, format);
                    } else {
                        text.append(&line.text, 0.0, format);
                    }
                    let target = line.start.filter(|&start| start >= plan.offset);
                    if let Some(voice) = &line.voice {
                        let (title, align) = match voice {
                            Voice::Lead => ("Voice 1", egui::Align::Min),
                            Voice::Partner => ("Voice 2", egui::Align::Max),
                            Voice::Together => ("Together", egui::Align::Center),
                            Voice::Backing => ("Backing", egui::Align::Min),
                        };
                        text.halign = align;
                        ui.label(egui::RichText::new(title).small().color(if current {
                            ui.visuals().selection.stroke.color
                        } else {
                            ui.visuals().weak_text_color()
                        }));
                    }
                    let response =
                        ui.add(egui::Label::new(text).wrap().sense(if target.is_some() {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        }));
                    if Some(i) == active && self.follow && center {
                        response.scroll_to_me(Some(egui::Align::Center));
                    }
                    if response.clicked()
                        && let Some(start) = target
                    {
                        self.follow = true;
                        service.send(PlaybackCommand::Seek(start));
                    }
                }
            });
    }
}
