//! Native Sing uses the playing account, source and player clock. No timer advances the song.
use super::{PlaybackCommand, PlaybackView};
use crate::{
    playback::Plan,
    protocol::{self, Session},
};
use eframe::egui;
use serde_json::Value;
use std::sync::mpsc;

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[path = "desktop_microphone.rs"]
mod microphone;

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
}

#[derive(Debug)]
struct Line {
    text: String,
    start: Option<f64>,
    cues: Vec<(f64, f64, usize, usize)>,
}

fn index(text: &str, units: u64) -> Option<usize> {
    let mut n = 0;
    for (offset, c) in text.char_indices() {
        if n == units {
            return Some(offset);
        }
        n += c.len_utf16() as u64;
    }
    (n == units).then_some(text.len())
}

fn parse(data: &Value) -> Option<Vec<Line>> {
    let raw = data["Lyrics"].as_array()?;
    if raw.len() > 4096 {
        return None;
    }
    let offset = if data["Metadata"]["Offset"].is_null() {
        0
    } else {
        data["Metadata"]["Offset"].as_i64()?
    };
    let seconds = |v: &Value| Some(v.as_i64()?.checked_add(offset)? as f64 / 10_000_000.0);
    let mut size = 0;
    let mut count = 0;
    let mut lines = Vec::new();
    for line in raw {
        let text = line["Text"].as_str()?;
        size += text.len();
        if text.len() > 8192 || size > 262144 {
            return None;
        }
        let start = seconds(&line["Start"]);
        let mut cues = Vec::new();
        if let Some(tokens) = line["Cues"].as_array() {
            count += tokens.len();
            if tokens.len() > 1000 || count > 16384 {
                return None;
            }
            let mut previous = (0, f64::NEG_INFINITY);
            for cue in tokens {
                let valid = || {
                    let from = index(text, cue["Position"].as_u64()?)?;
                    let to = index(text, cue["EndPosition"].as_u64()?)?;
                    let begin = seconds(&cue["Start"])?;
                    let end = seconds(&cue["End"])?;
                    (from >= previous.0 && from < to && begin >= previous.1 && begin < end)
                        .then_some((begin, end, from, to))
                };
                let Some(cue) = valid() else {
                    cues.clear();
                    break;
                };
                previous = (cue.3, cue.1);
                cues.push(cue);
            }
        }
        lines.push(Line {
            text: text.to_owned(),
            start,
            cues,
        });
    }
    Some(lines)
}

impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Panel {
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
            if !ui.button("Sing").clicked() {
                return;
            }
            self.owner = Some(owner);
            self.follow = true;
            if let Ok(runtime) = crate::public_transport::runtime() {
                let (tx, rx) = mpsc::channel();
                self.pending = Some(rx);
                let session = session.clone();
                let path = format!("Audio/{}/Lyrics", plan.item.id.simple());
                let ctx = ui.ctx().clone();
                self.task = Some(runtime.spawn(async move {
                    let lines =
                        protocol::request(&session.base, &session.token, "GET", &path, &[], None)
                            .await
                            .ok()
                            .and_then(|v| parse(&v));
                    let _ = tx.send(lines);
                    ctx.request_repaint();
                }));
            }
        }
        let reduce = |amount| {
            service.send(PlaybackCommand::ReduceCenter(
                plan.play_session.clone(),
                amount,
            ))
        };
        if ui.button("Close Sing").clicked() {
            reduce(0.0);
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
                    return;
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
                    let current = Some(i) == active;
                    let mut text = egui::text::LayoutJob::default();
                    let format = egui::TextFormat {
                        font_id: egui::FontId::proportional(21.0),
                        color: if current {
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
                    let response =
                        ui.add(egui::Label::new(text).wrap().sense(if target.is_some() {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        }));
                    if current && self.follow && center {
                        response.scroll_to_me(Some(egui::Align::Center));
                    }
                    if response.clicked()
                        && let Some(start) = target
                    {
                        service.send(PlaybackCommand::Seek(start));
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn lyrics_keep_utf16_boundaries_and_apply_offset_once() {
        let mut data = json!({"Metadata":{"Offset":-5000000},"Lyrics":[{"Start":10000000,"Text":"🎵 Sing",
            "Cues":[{"Position":3,"EndPosition":7,"Start":15000000,"End":20000000}]}]});
        let lines = parse(&data).unwrap();
        assert_eq!(lines[0].start, Some(0.5));
        assert_eq!(lines[0].cues, vec![(1.0, 1.5, 5, 9)]);
        data["Lyrics"][0]["Cues"][0]["Position"] = json!(1);
        assert!(parse(&data).unwrap()[0].cues.is_empty());
    }
}
