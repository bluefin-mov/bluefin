//! One lookup per playing recording. Local and pasted timing always wins.
//! The online opt-in lasts until Karaoke closes or the queue is discarded.
use super::*;
use bluefin_catalog::lyrics::{LyricsRequest, LyricsResponse, LyricsStatus};
use sing::Line;

#[derive(Default)]
enum Lookup {
    #[default]
    Idle,
    Pending(instance::Job<LyricsResponse>),
    Finished(&'static str),
    Failed(String),
}

#[derive(Default)]
pub(super) struct Sources {
    pub online: bool,
    pasted: bool,
    library_failed: bool,
    track: Option<LyricsRequest>,
    lookup: Lookup,
    source_url: Option<String>,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    file: Option<instance::Job<Local>>,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    file_checked: bool,
}

fn timed(lines: &[Line]) -> bool {
    lines
        .iter()
        .any(|line| line.start.is_some() && !line.text.trim().is_empty())
}

pub(super) fn import(text: &str, duration: f64) -> Option<Vec<Line>> {
    let lines = lyrics::imported(text.trim_start_matches('\u{feff}'), duration)?;
    // An offset can move otherwise valid tags completely past the recording.
    lines
        .iter()
        .any(|line| !line.text.trim().is_empty() && line.start.is_some_and(|t| t < duration))
        .then_some(lines)
}

// Some compatible servers return the original LRC as unsynced text.
// Preserve ordinary text when it isn't a complete, valid LRC document.
fn stored(mut lines: Vec<Line>, duration: f64) -> Vec<Line> {
    if !lines.iter().any(|l| !l.text.trim().is_empty()) {
        return vec![];
    }
    // A placeholder start repeated on every line is not a timeline. Keep
    // simultaneous prepared voices, which have their own explicit intervals.
    let mut starts = lines
        .iter()
        .filter(|l| !l.text.trim().is_empty())
        .filter_map(|l| l.start);
    let usable = starts.next().is_some_and(|first| {
        (duration <= 0. || first < duration)
            && (first != 0.
                || starts.next().is_none_or(|next| next != 0.)
                || starts.any(|t| t != 0.)
                || lines.iter().any(|l| !l.cues.is_empty()))
    });
    if !usable {
        let text = lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if let Some(imported) = import(&text, duration) {
            return imported;
        }
        // A timestamp on a blank row alone can't drive highlighting.
        for line in &mut lines {
            line.start = None;
            line.cues.clear();
        }
    }
    lines
}

fn public_track(item: &serde_json::Value, duration: f64) -> Option<LyricsRequest> {
    // Never infer an artist from display subtitles, or a title from a picked
    // file's name. Browser files have no catalog creator or title in the plan.
    if item["kind"] != "audio" {
        return None;
    }
    lrclib::signature(
        item["title"].as_str()?,
        item["creator"].as_str()?,
        item["album"].as_str().unwrap_or_default(),
        duration,
    )
}

#[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
struct Local {
    track: Option<LyricsRequest>,
    lines: Vec<Line>,
}

#[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
fn local(data: &serde_json::Value, duration: f64) -> Local {
    let metadata = |key: &str| data[key].as_str().unwrap_or_default();
    let track = lrclib::signature(
        metadata("title"),
        metadata("artist"),
        metadata("album"),
        duration,
    );
    let mut plain = Vec::new();
    for text in data["lyrics"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
    {
        if let Some(lines) = import(text, duration) {
            return Local { track, lines };
        }
        if plain.is_empty()
            && text.len() <= 65536
            && !text.contains("-->")
            && !text.lines().any(|s| {
                s.trim_start()
                    .strip_prefix('[')
                    .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
            })
            && !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        {
            let rows = text.lines().map(str::trim).filter(|s| !s.is_empty());
            let lines: Vec<_> = rows
                .map(|s| Line {
                    text: s.to_owned(),
                    start: None,
                    cues: vec![],
                    voice: None,
                })
                .collect();
            if lines.len() <= 2000 && lines.iter().all(|line| line.text.len() <= 4096) {
                plain = lines;
            }
        }
    }
    Local {
        track,
        lines: plain,
    }
}

#[cfg(all(target_family = "wasm", feature = "static-site"))]
async fn file_lyrics(id: String, duration: f64) -> Result<Local, String> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(module = "/site/lyrics.js")]
    extern "C" {
        #[wasm_bindgen(catch, js_name = readLyrics)]
        async fn read(id: &str) -> Result<JsValue, JsValue>;
    }
    const FAILED: &str = "This file’s lyrics could not be read.";
    let raw = read(&id)
        .await
        .map_err(|_| FAILED)?
        .as_string()
        .ok_or(FAILED)?;
    let data = serde_json::from_str(&raw).map_err(|_| FAILED)?;
    Ok(local(&data, duration))
}

impl Panel {
    pub(super) fn pasted_lyrics(&mut self, lines: Vec<Line>, cx: &mut Context<Bluefin>) {
        self.sources = Sources {
            online: self.sources.online,
            pasted: true,
            ..Default::default()
        };
        self.lyrics.replace(lines, cx);
    }

    pub(super) fn library_lyrics(&mut self, song: Song, duration: f64, cx: &mut Context<Bluefin>) {
        if self.sources.pasted {
            return;
        }
        self.sources.library_failed = song.lyrics_failed;
        let lines = stored(song.lines, duration);
        if timed(&lines) {
            self.sources.lookup = Lookup::Idle;
            self.sources.source_url = None;
            self.lyrics.replace(lines, cx);
        } else if !lines.is_empty() && !self.lyrics.timed() {
            self.sources.source_url = None;
            self.lyrics.replace(lines, cx);
        }
    }

    pub(super) fn sync_lyrics(
        &mut self,
        tile: &Tile,
        player: &instance::Player,
        credits: &music::Credits,
        state: &Output,
        cx: &mut Context<Bluefin>,
    ) {
        if self.lyrics.timed() || !state.timed() || (self.request.is_some() && !self.preparing) {
            return;
        }
        let duration = state.status.duration;
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if tile.source == browser_files::SOURCE {
            if !self.sources.file_checked {
                self.sources.file_checked = true;
                self.sources.file = Some(instance::run(file_lyrics(tile.id.clone(), duration)));
            }
            if let Some(job) = &mut self.sources.file {
                job.notify_on_completion(cx);
                let Some(result) = job.poll() else { return };
                self.sources.file = None;
                match result {
                    Ok(data) => {
                        self.sources.track = data.track;
                        if !data.lines.is_empty() {
                            self.lyrics.replace(data.lines, cx);
                        }
                    }
                    Err(e) => self.notice = e,
                }
            }
            if self.lyrics.timed() || self.sources.track.is_none() {
                return;
            }
        }
        if self.sources.track.is_none() {
            self.sources.track = match player {
                instance::Player::Library(..) => state.status.plan.as_ref().and_then(|plan| {
                    lrclib::signature(&plan.item.name, &credits.artist, &credits.album, duration)
                }),
                instance::Player::Public(_) => public_track(&tile.plan["item"], duration),
            };
        }
        if self.sources.can_lookup()
            && let Some(track) = self.sources.track.clone()
        {
            self.sources.lookup = Lookup::Pending(instance::run(lrclib::lookup(track)));
        }
        if let Lookup::Pending(job) = &mut self.sources.lookup {
            job.notify_on_completion(cx);
            let Some(result) = job.poll() else { return };
            match result {
                Err(e) => self.sources.lookup = Lookup::Failed(e),
                Ok(response) => {
                    let (lines, status) = matched(response, self.lyrics.empty());
                    self.sources.lookup = Lookup::Finished(status);
                    if let Some((lines, url)) = lines {
                        self.sources.source_url = url;
                        self.lyrics.replace(lines, cx);
                    }
                }
            }
        }
    }

    pub(super) fn set_online(&mut self, enabled: bool) {
        self.sources.online = enabled;
        if !enabled {
            self.sources.lookup = Lookup::Idle;
        }
    }

    pub(super) fn retry_lyrics(&mut self, player: &instance::Player) {
        if self.sources.library_failed
            && self.request.is_none()
            && let instance::Player::Library(_, session) = player
            && let Some((item, source)) = self.owner.clone()
        {
            let session = session.clone();
            self.request = Some(instance::run(async move {
                Ok(sing::load(&session, item, &source).await)
            }));
            self.sources.library_failed = false;
        }
        if matches!(self.sources.lookup, Lookup::Failed(_)) {
            self.sources.lookup = Lookup::Idle;
        }
    }

    pub(super) fn open_source(&self, cx: &mut Context<Bluefin>) {
        // parse_response constructs this link from a fixed origin and numeric record ID.
        if let Some(url) = &self.sources.source_url {
            cx.open_url(url);
        }
    }

    pub(super) fn lyric_controls(&self, actions: &mut Vec<(Control, String)>) {
        if self.sources.online {
            actions.push((Control::Online(false), "Turn off LRCLIB".into()));
        } else if self.sources.track.is_some() && !self.lyrics.timed() {
            actions.push((Control::Online(true), "Allow LRCLIB".into()));
        }
        if !self.loading_lyrics()
            && !self.lyrics.timed()
            && (self.sources.library_failed || matches!(self.sources.lookup, Lookup::Failed(_)))
        {
            actions.push((Control::Retry, "Retry lyrics".into()));
        }
        if self.sources.source_url.is_some() {
            actions.push((Control::Source, "Lyrics by LRCLIB ↗".into()));
        }
    }

    pub(super) fn loading_lyrics(&self) -> bool {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if self.sources.file.is_some() {
            return true;
        }
        (self.request.is_some() && !self.preparing)
            || matches!(self.sources.lookup, Lookup::Pending(_))
    }

    pub(super) fn lyric_status(&self, state: &Output) -> &str {
        if self.request.is_some() && !self.preparing {
            return "Loading Karaoke…";
        }
        if !state.timed() {
            return "Waiting for track duration…";
        }
        match &self.sources.lookup {
            Lookup::Pending(_) => "Checking LRCLIB…",
            Lookup::Finished(status) => status,
            Lookup::Failed(message) => message,
            Lookup::Idle if self.loading_lyrics() => "Reading lyrics…",
            Lookup::Idle if self.sources.library_failed => "Couldn’t load library lyrics.",
            Lookup::Idle if !self.lyrics.empty() => "These lyrics have no timing.",
            Lookup::Idle => "No local lyrics for this track",
        }
    }

    pub(super) fn lyric_hint(&self) -> &'static str {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if self.sources.file_checked {
            return "Select the song and its matching .lrc file together, or paste timed LRC.";
        }
        "Paste timed LRC to follow along."
    }

    pub(super) fn lyric_note(&self, state: &Output) -> Option<&str> {
        if self.lyrics.timed() {
            return None;
        }
        if !self.sources.online && self.sources.track.is_some() {
            return Some(
                "Allow LRCLIB to receive song titles, artists, albums and durations for this Karaoke queue.",
            );
        }
        (!self.lyrics.empty()).then(|| self.lyric_status(state))
    }
}

impl Sources {
    fn can_lookup(&self) -> bool {
        self.online && !self.pasted && self.track.is_some() && matches!(self.lookup, Lookup::Idle)
    }
}

type Match = (Vec<Line>, Option<String>);

fn matched(response: LyricsResponse, empty: bool) -> (Option<Match>, &'static str) {
    let status = match response.status {
        LyricsStatus::Instrumental => "LRCLIB lists this recording as instrumental.",
        LyricsStatus::Mismatch => "LRCLIB found a different recording.",
        LyricsStatus::NotFound => "No matching lyrics on LRCLIB.",
        LyricsStatus::Available => {
            if let Some(document) = response.lyrics {
                let synced = document.metadata.is_synced;
                if synced || empty {
                    let lines = document
                        .lyrics
                        .into_iter()
                        .map(|line| Line {
                            text: line.text,
                            start: line
                                .start
                                .map(|v| (v + document.metadata.offset) as f64 / 10_000_000.),
                            cues: vec![],
                            voice: None,
                        })
                        .collect();
                    return (
                        Some((lines, response.source_url)),
                        "These lyrics have no timing.",
                    );
                }
            }
            "No timed lyrics on LRCLIB."
        }
    };
    (None, status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn track() -> LyricsRequest {
        lrclib::signature("Demo", "Band", "Live", 90.).unwrap()
    }

    #[test]
    fn online_requires_consent_and_a_specific_song_for_every_lookup() {
        let mut panel = Panel {
            open: true,
            ..Default::default()
        };
        panel.sources.track = Some(track());
        assert!(!panel.sources.can_lookup());
        let mut actions = vec![];
        panel.lyric_controls(&mut actions);
        assert!(actions.iter().any(|v| v.0 == Control::Online(true)));
        assert!(
            panel
                .lyric_note(&Output::default())
                .unwrap()
                .contains("queue")
        );
        panel.set_online(true);
        assert!(panel.sources.can_lookup());
        panel.sources.lookup = Lookup::Finished("No match");
        assert!(!panel.sources.can_lookup());
        panel.sources.source_url = Some("https://lrclib.net/api/get/123".into());
        panel.next_track();
        assert!(panel.open && panel.sources.online);
        assert!(panel.sources.track.is_none() && panel.sources.source_url.is_none());
        assert!(!panel.sources.can_lookup());
        panel.sources.track = Some(track());
        assert!(panel.sources.can_lookup());
        panel.set_online(false);
        assert!(!panel.sources.can_lookup());
        assert!(!Panel::default().sources.online);
    }

    #[test]
    fn only_track_tags_supply_provider_metadata() {
        let display = json!({"kind":"audio","filename":"Private Song.mp3","subtitle":"Device",
            "sourceUrl":"https://private.example/track?token=private"});
        assert!(public_track(&display, 90.).is_none());
        assert!(local(&display, 90.).track.is_none());
        let data =
            json!({"kind":"audio","title":"Demo","artist":"Band","creator":"Band","album":"Live"});
        assert_eq!(public_track(&data, 90.), Some(track()));
        assert_eq!(local(&data, 90.).track, Some(track()));
        assert!(public_track(&data, 0.).is_none());
    }

    #[test]
    fn file_prefers_valid_timing_then_plain_text_and_rejects_bad_times() {
        let rows = local(
            &json!({"lyrics":["[09:00]Out of range", "Text", "[00:01.25]One", "[00:02]Two"]}),
            90.,
        )
        .lines;
        assert_eq!(rows[0].text, "One");
        assert_eq!(rows[0].start, Some(1.25));
        assert!(rows[0].cues.is_empty());
        let plain = local(
            &json!({"lyrics":["[09:00]Out of range", "Plain\nwords"]}),
            90.,
        )
        .lines;
        assert_eq!(plain.len(), 2);
        assert!(!timed(&plain));
        assert!(
            local(&json!({"lyrics":["[09:00]Out of range"]}), 90.)
                .lines
                .is_empty()
        );
    }

    #[test]
    fn library_preserves_supplied_words_and_recovers_raw_lrc() {
        let lines = |data| sing::parse(&data).unwrap();
        let words = stored(
            lines(json!({"Lyrics":[{"Text":"Hi","Start":0,
            "Cues":[{"Start":0,"End":5000000,"Position":0,"EndPosition":2}]}]})),
            10.,
        );
        assert_eq!(words[0].cues, vec![(0., 0.5, 0, 2)]);
        let raw = stored(
            lines(json!({"Metadata":{"IsSynced":false},
            "Lyrics":[{"Text":"[offset:250]"},{"Text":"[00:01.50]One"}]})),
            10.,
        );
        assert_eq!(raw[0].start, Some(1.25));
        assert_eq!(raw[0].text, "One");
        assert!(stored(lines(json!({"Lyrics":[{"Text":" ","Start":0}]})), 10.).is_empty());
        let plain = stored(
            lines(json!({"Lyrics":[{"Text":"","Start":0},{"Text":"Plain"}]})),
            10.,
        );
        assert!(plain.iter().all(|line| line.start.is_none()));
        let placeholders = stored(
            lines(json!({"Lyrics":[{"Text":"One","Start":0},{"Text":"Two","Start":0}]})),
            10.,
        );
        assert!(!timed(&placeholders));
        assert!(import("\u{feff}[00:01]BOM", 10.).is_some());
        assert!(import("[offset:-20000]\n[00:01]Past the end", 10.).is_none());
    }

    #[test]
    fn strict_match_can_upgrade_plain_text_but_never_replace_it_with_plain_text() {
        let mut data = json!({"id":21,"trackName":"Demo","artistName":"Band","albumName":"Live",
            "duration":90,"plainLyrics":"Words", "syncedLyrics":"[offset:250]\n[00:01.00]Words"});
        let parse = |data: &serde_json::Value| {
            bluefin_catalog::lyrics::parse_response(&track(), &serde_json::to_vec(data).unwrap())
                .unwrap()
        };
        let (lines, url) = matched(parse(&data), false).0.unwrap();
        assert_eq!(lines[0].start, Some(0.75));
        assert_eq!(url.as_deref(), Some("https://lrclib.net/api/get/21"));
        for (key, value) in [
            ("artistName", json!("Other")),
            ("albumName", json!("Studio")),
            ("trackName", json!("Demo (remix)")),
            ("duration", json!(93)),
        ] {
            let mut wrong = data.clone();
            wrong[key] = value;
            assert!(matched(parse(&wrong), true).0.is_none());
        }
        data["syncedLyrics"] = json!(null);
        assert!(matched(parse(&data), false).0.is_none());
        assert!(!timed(&matched(parse(&data), true).0.unwrap().0));
        data["instrumental"] = json!(true);
        let (lines, message) = matched(parse(&data), true);
        assert!(lines.is_none() && message.contains("instrumental"));
    }

    #[cfg(all(feature = "render-tests", target_os = "linux"))]
    #[test]
    fn pasted_timing_wins_over_late_lookup_and_library_preparation() {
        let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app
            .open_window(size(px(390.), px(844.)), |w, cx| {
                cx.new(|cx| Bluefin::new(w, cx))
            })
            .unwrap();
        window
            .update(&mut app, |ui, _, cx| {
                let panel = &mut ui.sing;
                panel.open = true;
                panel.set_online(true);
                panel.sources.lookup = Lookup::Pending(instance::run(std::future::pending()));
                panel.pasted_lyrics(lyrics::imported("[00:02]Manual", 90.).unwrap(), cx);
                assert!(!panel.loading_lyrics());
                assert!(!panel.sources.can_lookup());
                let song = Song {
                    lines: lyrics::imported("[00:08]Late", 90.).unwrap(),
                    ..Default::default()
                };
                panel.library_lyrics(song, 90., cx);
                let mut state = Output::default();
                state.status.duration = 90.;
                assert_eq!(panel.lyrics.target(0, &state), Some(2.));
                panel.next_track();
                assert!(panel.lyrics.empty() && !panel.sources.pasted);
            })
            .unwrap();
        window
            .update(&mut app, |_, w, _| w.remove_window())
            .unwrap();
    }
}
