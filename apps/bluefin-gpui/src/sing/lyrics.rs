//! Only visible rows are shaped. The fill reuses the shaped glyphs, including
//! kerning and ligatures. No width or timing is guessed from a character count.
use super::*;
use bluefin_universal::sing::{Line, Voice};
use gpui::{ListAlignment, ListOffset, ListState, StyledText};
use std::rc::Rc;

#[derive(Default)]
pub(super) struct Lyrics {
    lines: Rc<Vec<Line>>,
    times: Vec<(f64, usize)>,
    list: Option<ListState>,
    anchor: Option<usize>,
    cursor: Option<usize>,
    pub browsing: bool,
}

// Build a seekable follow index once. When a shorter duet part ends first,
// return to the sustaining voice even when several other parts intervened.
fn follow_times(lines: &[Line]) -> Vec<(f64, usize)> {
    let mut events = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        if let Some(start) = line.start {
            events.push((start, true, row));
            if line.voice.is_some()
                && let Some(&(_, end, _, _)) = line.cues.last()
            {
                events.push((end, false, row));
            }
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut times = Vec::new();
    let mut parts = std::collections::BTreeSet::new();
    for (time, start, row) in events {
        if lines[row].voice.is_none() {
            times.push((time, row));
            continue;
        }
        if start {
            parts.insert(row);
        } else {
            parts.remove(&row);
        }
        if let Some(&active) = parts.last() {
            times.push((time, active));
        }
    }
    times
}

impl Lyrics {
    #[cfg(target_family = "wasm")]
    pub(super) fn screen(&self, offset: Rc<std::cell::Cell<f64>>) -> super::Screen {
        super::Screen {
            lines: self.lines.clone(),
            times: self.times.clone(),
            offset,
            words: Default::default(),
            word_row: Default::default(),
            ready: Default::default(),
        }
    }
    pub fn replace(&mut self, lines: Vec<Line>, cx: &mut Context<Bluefin>) {
        let times = follow_times(&lines);
        let list = ListState::new(lines.len(), ListAlignment::Top, px(160.));
        let weak = cx.weak_entity();
        list.set_scroll_handler(move |_, _, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.sing.lyrics.browsing = true;
                this.sing.lyrics.cursor = None;
                cx.notify();
            });
        });
        *self = Self {
            lines: Rc::new(lines),
            times,
            list: Some(list),
            ..Self::default()
        };
    }

    pub fn empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn timed(&self) -> bool {
        !self.times.is_empty()
    }

    fn current(&self, position: f64) -> Option<usize> {
        let i = self.times.partition_point(|&(t, _)| t <= position);
        Some(self.times[i.checked_sub(1)?].1)
    }

    // Show instrumental time only when the source actually supplies a gap.
    // Untimed lyrics and a long sentence without an end time keep their text.
    fn gap(&self, position: f64) -> bool {
        if !position.is_finite() || position < 0. || self.times.is_empty() {
            return false;
        }
        let next = self.times.partition_point(|&(t, _)| t <= position);
        if next == 0 {
            return self.times[0].0 - position > 1.;
        }
        let Some(&(_, row)) = self.times.get(next - 1) else {
            return false;
        };
        let line = &self.lines[row];
        if line.text.trim().is_empty() {
            return self.times.get(next).is_some();
        }
        if let Some(&(_, end, _, _)) = line.cues.last() {
            let sustaining = self
                .lines
                .iter()
                .any(|l| l.voice.is_some() && l.singing(position, false));
            return !sustaining
                && position >= end
                && self
                    .times
                    .get(next)
                    .is_some_and(|&(start, _)| start - end > 1.5);
        }
        false
    }

    pub fn follow(&mut self) {
        self.browsing = false;
        self.anchor = None;
        self.cursor = None;
    }

    pub fn select(&mut self, delta: isize) {
        if let Some(list) = &self.list
            && !self.empty()
        {
            let row = self
                .cursor
                .or(self.anchor)
                .unwrap_or(0)
                .saturating_add_signed(delta)
                .min(self.lines.len() - 1);
            self.browsing = true;
            self.cursor = Some(row);
            list.scroll_to_reveal_item(row);
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.cursor
    }

    pub fn target(&self, row: usize, state: &Output) -> Option<f64> {
        self.lines
            .get(row)?
            .start
            .filter(|&start| state.seekable(start))
    }

    pub fn view(&mut self, state: &Output, font: f32, cx: &Context<Bluefin>) -> gpui::Div {
        let Some(list) = &self.list else { return div() };
        let position = state.status.position;
        let current = self.current(position);
        let gap = self.gap(position);
        if !self.browsing && self.anchor != current {
            self.anchor = current;
            // Leave the preceding part visible during a duet.
            let row = current.unwrap_or(0).saturating_sub(1);
            list.scroll_to(ListOffset {
                item_ix: row,
                offset_in_item: px(0.),
            });
        }
        let selected = self.cursor;
        let lines = self.lines.clone();
        let owner = cx.weak_entity();
        let min = state.offset();
        let duration = state.status.duration;
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(gap, |d| {
                d.child(pause_dots(
                    position,
                    state.status.paused || motion::reduced(cx),
                ))
            })
            .child(
                gpui::list(list.clone(), move |i, _, _| {
                    let line = &lines[i];
                    let active = !gap && line.singing(position, current == Some(i));
                    let seek = line.start.is_some_and(|v| valid_seek(v, min, duration));
                    let target = owner.clone();
                    let mut row = div()
                        .id(("sing-line", i))
                        .w_full()
                        .py_2()
                        .px_3()
                        .flex()
                        .flex_col()
                        .rounded_lg()
                        .items_start()
                        .when(selected == Some(i), |d| d.bg(material::player_focus()))
                        .when(
                            !active && line.start.is_some() && selected != Some(i),
                            |d| d.opacity(0.65),
                        )
                        .when(seek, |d| {
                            d.cursor_pointer().map(material::player_row).on_click(
                                move |_, _, cx| {
                                    let _ = target.update(cx, |this, cx| {
                                        this.sing_command(Control::Line(i), cx)
                                    });
                                },
                            )
                        });
                    if let Some(voice) = line.voice {
                        let label = match voice {
                            Voice::Lead => "Voice 1",
                            Voice::Partner => "Voice 2",
                            Voice::Together => "Together",
                            Voice::Backing => "Backing",
                        };
                        row = row
                            .when(voice == Voice::Partner, |d| d.items_end())
                            .when(voice == Voice::Together, |d| d.items_center())
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label));
                    }
                    row.child(line_text(line, active, position, font))
                        .into_any_element()
                })
                .size_full()
                .flex_1()
                .min_h_0(),
            )
    }
}

fn pause_dots(position: f64, still: bool) -> impl gpui::IntoElement {
    let mut dots = div()
        .id("lyrics-interlude")
        .aria_label("Instrumental passage")
        .flex()
        .items_center()
        .h(px(32.))
        .gap_2()
        .px_3()
        .flex_none();
    for i in 0..3 {
        let phase = (position * 3.5 - i as f64 * 0.9).sin() as f32;
        dots = dots.child(
            div()
                .size(px(7.))
                .rounded_full()
                .bg(rgb(0xffffff))
                .opacity(if still {
                    0.65
                } else {
                    0.35 + (phase + 1.) * 0.325
                }),
        );
    }
    dots
}

pub(super) fn valid_seek(start: f64, min: f64, duration: f64) -> bool {
    start.is_finite() && start >= min.max(0.) && (duration <= 0. || start < duration)
}

/// Last completed byte and the actual active interval. Gaps do not advance.
fn fill(line: &Line, position: f64) -> (usize, Option<(usize, usize, f32)>) {
    let done = line.cues.partition_point(|&(_, end, _, _)| end <= position);
    let prefix = done.checked_sub(1).map_or(0, |i| line.cues[i].3);
    let current = line.cues.get(done).and_then(|&(start, end, from, to)| {
        (position >= start).then_some((from, to, ((position - start) / (end - start)) as f32))
    });
    (prefix, current)
}

fn line_text(line: &Line, active: bool, position: f64, font: f32) -> gpui::Div {
    let mut content = div()
        .relative()
        .max_w_full()
        .text_size(px(font))
        .line_height(px(font * 1.24))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(if active { 0xffffff } else { 0xbbc3d4 }));
    if !active || line.cues.is_empty() {
        return content
            .when(active, |d| d.font_weight(FontWeight::EXTRA_BOLD))
            .child(line.text.clone());
    }
    let (prefix, current) = fill(line, position);
    let text = StyledText::new(line.text.clone());
    #[cfg(not(target_os = "tvos"))]
    let layout = text.layout().clone();
    #[cfg(target_os = "tvos")]
    let prefix = current.map_or(prefix, |v| v.1);
    content = content
        .text_color(rgb(PERIWINKLE))
        .child(text.with_highlights((prefix != 0).then_some((
            0..prefix,
            gpui::HighlightStyle {
                color: Some(rgb(SILVER).into()),
                ..Default::default()
            },
        ))));
    #[cfg(not(target_os = "tvos"))]
    if let Some((from, to, fraction)) = current {
        content = content.child(
            gpui::canvas(
                |_, _, _| (),
                move |_, _, w, cx| {
                    let (Some(start), Some(end)) = (
                        layout.position_for_index(from),
                        layout.position_for_index(to),
                    ) else {
                        return;
                    };
                    let colors = [(from..to, rgb(SILVER).into())];
                    // Wrapped cues cannot use a single horizontal clip. Highlight
                    // that cue for its interval and preserve the original shaping.
                    if start.y != end.y || end.x <= start.x {
                        let _ = layout.paint_foreground_with_colors(&colors, w, cx);
                        return;
                    }
                    let clip = gpui::ContentMask {
                        bounds: Bounds::new(
                            start,
                            size((end.x - start.x) * fraction, layout.line_height()),
                        ),
                    };
                    w.with_content_mask(Some(clip), |w| {
                        let _ = layout.paint_foreground_with_colors(&colors, w, cx);
                    });
                },
            )
            .absolute()
            .inset_0(),
        );
    }
    content
}

pub(super) fn imported(text: &str, duration: f64) -> Option<Vec<Line>> {
    let (lines, offset) = bluefin_catalog::lyrics::parse_lrc(text, duration)?;
    Some(
        lines
            .into_iter()
            .map(|line| Line {
                text: line.text,
                start: line.start.map(|v| (v + offset) as f64 / 10_000_000.),
                cues: vec![],
                voice: None,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn follow_returns_to_a_sustaining_voice() {
        let part = |voice, start, end| Line {
            start: Some(start),
            text: "Go".into(),
            cues: vec![(start, end, 0, 2)],
            voice: Some(voice),
        };
        let lyrics = Lyrics {
            times: follow_times(&[part(Voice::Lead, 1., 9.), part(Voice::Partner, 3., 5.)]),
            ..Default::default()
        };
        assert_eq!(lyrics.current(0.), None);
        assert_eq!(lyrics.current(4.), Some(1));
        assert_eq!(lyrics.current(5.), Some(0));
        assert_eq!(lyrics.current(2.), Some(0));
    }
    #[test]
    fn fill_follows_real_words_gaps_and_rewinds() {
        let lines = bluefin_universal::sing::parse(&json!({"Lyrics":[
            {"Start":0, "Text":"Go 🎶", "Cues":[
                {"Start":0,"End":10000000,"Position":0,"EndPosition":2},
                {"Start":20000000,"End":30000000,"Position":3,"EndPosition":5}
            ]}
        ]}))
        .unwrap();
        assert_eq!(fill(&lines[0], 2.5), (2, Some((3, 7, 0.5))));
        assert_eq!(fill(&lines[0], 3.), (7, None));
        assert_eq!(fill(&lines[0], 1.5), (2, None));
        assert_eq!(fill(&lines[0], 0.25), (0, Some((0, 2, 0.25))));
        assert_eq!(fill(&lines[0], -0.1), (0, None));
    }
    #[test]
    fn local_lrc_obeys_offset_bounds_and_never_invents_words() {
        let lines = imported("[offset:250]\n[00:02.50]Song 🎵\n[00:10.00]", 15.).unwrap();
        assert_eq!(lines[0].start, Some(2.25));
        assert_eq!(lines[0].text, "Song 🎵");
        assert!(lines[0].cues.is_empty());
        assert!(lines[1].text.is_empty());
        assert!(imported("[03:00.00]Outside", 15.).is_none());
        assert!(imported("[00:01.00]Unknown", 0.).is_none());
        assert!(!valid_seek(1., 2., 20.));
        assert!(!valid_seek(20., 2., 20.));
        assert!(!valid_seek(f64::NAN, 0., 20.));
        assert!(valid_seek(2., 2., 20.));
    }
    #[test]
    fn interludes_require_source_timing_and_keep_sustaining_duets() {
        let line = |text: &str, start: f64, end: Option<f64>, voice| Line {
            text: text.to_owned(),
            start: Some(start),
            voice,
            cues: end
                .map(|end| vec![(start, end, 0, text.len())])
                .unwrap_or_default(),
        };
        let lines = vec![
            line("First", 2., Some(4.), None),
            line("", 5., None, None),
            line("Next", 10., None, None),
        ];
        let l = Lyrics {
            times: follow_times(&lines),
            lines: Rc::new(lines),
            ..Default::default()
        };
        assert!(l.gap(0.));
        assert!(!l.gap(2.5));
        assert!(l.gap(5.5));
        assert!(!l.gap(10.));
        assert!(!l.gap(80.)); // No end time, never guess an instrumental break.
        assert!(!l.gap(f64::NAN));
        let lines = vec![
            line("Sustain", 1., Some(8.), Some(Voice::Lead)),
            line("Reply", 3., Some(4.), Some(Voice::Partner)),
            line("Next", 12., Some(14.), None),
        ];
        let l = Lyrics {
            times: follow_times(&lines),
            lines: Rc::new(lines),
            ..Default::default()
        };
        assert!(!l.gap(5.));
        assert!(l.gap(9.));
    }
}
