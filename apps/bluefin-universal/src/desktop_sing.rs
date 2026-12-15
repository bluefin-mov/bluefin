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
    prepared: bool,
    vocal: u8,
    vocal_source: Option<u8>,
}

#[derive(Debug)]
struct Line {
    text: String,
    start: Option<f64>,
    cues: Vec<(f64, f64, usize, usize)>,
    voice: Option<Voice>,
}

#[derive(Debug, PartialEq)]
enum Voice {
    Lead,
    Partner,
    Together,
    Backing,
}

impl Line {
    fn singing(&self, position: f64, latest: bool) -> bool {
        if self.voice.is_none() {
            return latest;
        }
        self.cues
            .first()
            .zip(self.cues.last())
            .is_some_and(|(first, last)| first.0 <= position && position < last.1)
    }
}

// Prepared timing describes the complete source, including overlapping duet parts.
// Reject malformed optional timing and retain the ordinary lyric fallback.
fn prepared(data: &Value, item: uuid::Uuid, source: &str) -> Option<Vec<Line>> {
    if data["itemId"].as_str()?.parse::<uuid::Uuid>().ok()? != item
        || data["mediaSourceId"].as_str()?.parse::<uuid::Uuid>().ok()?
            != source.parse::<uuid::Uuid>().ok()?
        || !(data["timingKind"].is_null()
            || matches!(data["timingKind"].as_str(), Some("word" | "syllable")))
    {
        return None;
    }
    let duration = data["durationSeconds"].as_f64()?;
    let timeline = &data["timeline"];
    let offset = timeline["offsetSeconds"].as_f64()?;
    let raw = timeline["lines"].as_array()?;
    if !(0.0..=14400.0).contains(&duration)
        || duration == 0.0
        || !offset.is_finite()
        || offset.abs() > 14400.0
        || raw.is_empty()
        || raw.len() > 4096
    {
        return None;
    }
    let mut ids = std::collections::HashSet::new();
    let (mut count, mut size, mut previous) = (0, 0, -1.0);
    let mut lines = Vec::new();
    for raw in raw {
        let id = raw["id"].as_str()?;
        let tokens = raw["tokens"].as_array()?;
        count += tokens.len();
        if id.is_empty()
            || id.len() > 128
            || !ids.insert(id)
            || tokens.is_empty()
            || tokens.len() > 1000
            || count > 16384
        {
            return None;
        }
        let voice = match if raw["voice"].is_null() {
            "lead"
        } else {
            raw["voice"].as_str()?
        } {
            "lead" => Voice::Lead,
            "partner" => Voice::Partner,
            "together" => Voice::Together,
            "backing" => Voice::Backing,
            _ => return None,
        };
        let mut line = Line {
            text: String::new(),
            start: None,
            cues: Vec::new(),
            voice: Some(voice),
        };
        let mut last = 0.0;
        for token in tokens {
            let word = token["text"].as_str()?;
            let start = token["start"].as_f64()?;
            let end = token["end"].as_f64()?;
            size += word.len();
            if word.is_empty()
                || word.len() > 4096
                || line.text.len() + word.len() > 8192
                || size > 262144
                || !start.is_finite()
                || !end.is_finite()
                || start < last
                || end <= start
                || end + offset > duration + 0.05
            {
                return None;
            }
            if line.start.is_none() {
                if start < previous {
                    return None;
                }
                previous = start;
                line.start = Some(start + offset);
            }
            let from = line.text.len();
            line.text.push_str(word);
            line.cues
                .push((start + offset, end + offset, from, line.text.len()));
            last = end;
        }
        lines.push(line);
    }
    Some(lines)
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
            voice: None,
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
                let timing = protocol::request(
                    &session.base,
                    &session.token,
                    "GET",
                    &format!("Bluefin/Karaoke/{}", item.simple()),
                    &[("mediaSourceId", source.clone())],
                    None,
                )
                .await
                .ok()
                .and_then(|v| prepared(&v, item, &source));
                let lines = match timing {
                    Some(lines) => Some(lines),
                    None => protocol::request(
                        &session.base,
                        &session.token,
                        "GET",
                        &format!("Audio/{}/Lyrics", item.simple()),
                        &[],
                        None,
                    )
                    .await
                    .ok()
                    .and_then(|v| parse(&v)),
                };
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
            if !ui.button("Sing").clicked() {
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
        if ui.button("Close Sing").clicked() {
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

    fn duet() -> Value {
        json!({"itemId":uuid::Uuid::nil(),"mediaSourceId":uuid::Uuid::nil(),"durationSeconds":3,"timingKind":"syllable",
            "timeline":{"offsetSeconds":0.1,"lines":[
                {"id":"one","voice":"lead","tokens":[{"text":"Go 🎵","start":0,"end":1}]},
                {"id":"two","voice":"partner","tokens":[{"text":"Hello","start":0.5,"end":1.5}]}]}})
    }

    #[test]
    fn prepared_duets_overlap_and_end_on_the_source_clock() {
        let lines = prepared(&duet(), uuid::Uuid::nil(), &uuid::Uuid::nil().to_string()).unwrap();
        assert_eq!(lines[0].start, Some(0.1));
        assert_eq!(lines[0].cues, vec![(0.1, 1.1, 0, 7)]);
        assert_eq!(lines[1].voice, Some(Voice::Partner));
        assert!(lines[0].singing(0.7, false));
        assert!(lines[1].singing(0.7, true));
        assert!(!lines[0].singing(1.1, true));
        assert!(!lines[1].singing(1.6, true));
        assert!(!lines[1].singing(0.4, true));
    }

    #[test]
    fn prepared_timing_falls_back_for_other_editions_or_invalid_tokens() {
        let source = uuid::Uuid::nil().to_string();
        assert!(prepared(&duet(), uuid::Uuid::new_v4(), &source).is_none());
        assert!(
            prepared(
                &duet(),
                uuid::Uuid::nil(),
                &uuid::Uuid::new_v4().to_string()
            )
            .is_none()
        );
        for change in [
            json!({"text":"Bad","start":1,"end":0.5}),
            json!({"text":"Bad","start":0,"end":4}),
        ] {
            let mut data = duet();
            data["timeline"]["lines"][0]["tokens"][0] = change;
            assert!(prepared(&data, uuid::Uuid::nil(), &source).is_none());
        }
        let mut data = duet();
        data["timeline"]["lines"][1]["voice"] = json!("unknown");
        assert!(prepared(&data, uuid::Uuid::nil(), &source).is_none());
        data["timingKind"] = json!("none");
        assert!(prepared(&data, uuid::Uuid::nil(), &source).is_none());
    }
}
