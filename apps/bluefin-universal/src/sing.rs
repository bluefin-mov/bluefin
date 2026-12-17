//! Authenticated, bounded Karaoke lyrics shared by the desktop and GPUI players.
//! Timestamps are absolute source seconds. Cue ranges are UTF-8 byte offsets.
use crate::protocol::{self, Session};
use serde_json::{Value, json};
use uuid::Uuid;

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[path = "desktop_microphone.rs"]
pub mod microphone;

#[derive(Debug)]
pub struct Line {
    pub text: String,
    pub start: Option<f64>,
    pub cues: Vec<(f64, f64, usize, usize)>,
    pub voice: Option<Voice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    Lead,
    Partner,
    Together,
    Backing,
}

impl Line {
    pub fn singing(&self, position: f64, latest: bool) -> bool {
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
pub fn prepared(data: &Value, item: uuid::Uuid, source: &str) -> Option<Vec<Line>> {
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

pub fn parse(data: &Value) -> Option<Vec<Line>> {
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
    let synced = data["Metadata"]["IsSynced"] != false;
    let mut size = 0;
    let mut count = 0;
    let mut lines = Vec::new();
    for line in raw {
        let text = line["Text"].as_str()?;
        size += text.len();
        if text.len() > 8192 || size > 262144 {
            return None;
        }
        let start = synced.then(|| seconds(&line["Start"])).flatten();
        let mut cues = Vec::new();
        if start.is_some()
            && let Some(tokens) = line["Cues"].as_array()
        {
            count += tokens.len();
            if tokens.len() > 1000 || count > 16384 {
                return None;
            }
            let mut previous = (0, f64::NEG_INFINITY);
            for (i, cue) in tokens.iter().enumerate() {
                let valid = || {
                    let from = index(text, cue["Position"].as_u64()?)?;
                    let to = index(text, cue["EndPosition"].as_u64()?)?;
                    let begin = seconds(&cue["Start"])?;
                    // Jellyfin cue ends are optional. A following word has a
                    // genuine boundary. Never extrapolate beyond the last one.
                    let end = if cue["End"].is_null() {
                        seconds(&tokens.get(i + 1)?["Start"])?
                    } else {
                        seconds(&cue["End"])?
                    };
                    (from >= previous.0 && from < to && begin >= previous.1 && begin < end)
                        .then_some((begin, end, from, to))
                };
                if i + 1 == tokens.len() && cue["End"].is_null() {
                    break;
                }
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

#[derive(Default)]
pub struct Song {
    pub lines: Vec<Line>,
    /// A failed library read is different from a track with no stored lyrics.
    pub lyrics_failed: bool,
    /// Source-matched, authorized stem manifest, including stem-only packages.
    pub vocals: bool,
    pub can_prepare: bool,
}

fn matches_id(value: &Value, id: Uuid) -> bool {
    !id.is_nil() && value.as_str().and_then(|v| v.parse().ok()) == Some(id)
}

fn package(data: &Value, item: Uuid, source: &str) -> Song {
    let lines = prepared(data, item, source);
    let stem_only = data["timingKind"] == "none" && data["timeline"].is_null();
    let vocals = (stem_only || lines.is_some())
        && matches_id(&data["itemId"], item)
        && source
            .parse()
            .is_ok_and(|id| matches_id(&data["mediaSourceId"], id))
        && data["durationSeconds"]
            .as_f64()
            // The single-decoder mix endpoint admits at most 900 seconds.
            // A longer supplied timeline can still be used for lyrics.
            .is_some_and(|n| n > 0. && n <= 900.)
        && data["accompaniment"].is_object()
        && data["leadVocal"].is_object();
    Song {
        lines: lines.unwrap_or_default(),
        lyrics_failed: false,
        vocals,
        can_prepare: false,
    }
}

/// Only contact the library which owns this playback. Prepared timing must
/// identify the playing edition. Keep ordinary lyrics for stem-only packages.
pub async fn load(session: &Session, item: Uuid, source: &str) -> Song {
    let manifest = protocol::request(
        &session.base,
        &session.token,
        "GET",
        &format!("Bluefin/Karaoke/{}", item.simple()),
        &[("MediaSourceId", source.to_owned())],
        None,
    )
    .await;
    let mut song = manifest
        .as_ref()
        .map(|v| package(v, item, source))
        .unwrap_or_default();
    if song.lines.is_empty() {
        // This route reads the library's scanned sidecars and embedded tags.
        // It never initiates a remote lyric search or modifies the library.
        match protocol::request(
            &session.base,
            &session.token,
            "GET",
            &format!("Audio/{}/Lyrics", item.simple()),
            &[],
            None,
        )
        .await
        {
            Ok(data) => match parse(&data) {
                Some(lines) => song.lines = lines,
                None => song.lyrics_failed = true,
            },
            Err(error) => song.lyrics_failed = !error.contains("HTTP 404"),
        }
    }
    if manifest.is_err_and(|e| e.contains("HTTP 404"))
        && source.parse::<Uuid>().is_ok_and(|id| !id.is_nil())
        && !item.is_nil()
    {
        song.can_prepare = protocol::request(
            &session.base,
            &session.token,
            "GET",
            "Bluefin/Capabilities",
            &[],
            None,
        )
        .await
        .is_ok_and(|v| v["karaokePreparation"]["enabled"] == true);
    }
    song
}

/// One owner per explicit preparation request. Even a cancellation racing
/// the initial POST retires only this same account's request ID.
pub struct Preparation {
    session: Session,
    item: Uuid,
    source: Uuid,
    source_id: String,
    request: Uuid,
}
impl Preparation {
    pub fn new(session: &Session, item: Uuid, source: &str) -> Option<Self> {
        // API selection compares the original string even though response
        // identity checks accept both simple and dashed UUIDs.
        let source_id = source.to_owned();
        let source = source.parse::<Uuid>().ok()?;
        (!item.is_nil() && !source.is_nil()).then(|| Self {
            session: session.clone(),
            item,
            source,
            source_id,
            request: Uuid::new_v4(),
        })
    }

    fn path(&self) -> String {
        format!(
            "Bluefin/Karaoke/{}/Preparation/{}",
            self.item.simple(),
            self.request
        )
    }

    pub async fn cancel(self) {
        let _ = protocol::request(
            &self.session.base,
            &self.session.token,
            "DELETE",
            &self.path(),
            &[],
            None,
        )
        .await;
    }

    fn check(&self, response: &Value) -> Result<Option<u64>, String> {
        if !matches_id(&response["jobId"], self.request)
            || !matches_id(&response["itemId"], self.item)
            || !matches_id(&response["mediaSourceId"], self.source)
        {
            return Err("The library returned a different recording.".into());
        }
        match response["state"].as_str() {
            Some("ready") => Ok(None),
            Some("queued" | "preparing") => Ok(Some(
                response["retryAfterMilliseconds"]
                    .as_u64()
                    .unwrap_or(1000)
                    .clamp(1000, 10000),
            )),
            _ => Err(match response["reason"].as_str() {
                Some("durationUnsupported") => "This track is too long for vocal separation.",
                Some("busy") => "The library is busy. Try again later.",
                Some("timingRequired") => "This library needs supplied timing for Karaoke.",
                _ => "Could not prepare separate vocals for this track.",
            }
            .into()),
        }
    }

    pub async fn run<F: Future<Output = ()>>(
        &self,
        delay: impl Fn(u64) -> F,
    ) -> Result<Song, String> {
        let request = |method, path: String, body| async move {
            protocol::request(
                &self.session.base,
                &self.session.token,
                method,
                &path,
                &[],
                body,
            )
            .await
            .map_err(|_| "Could not reach Karaoke on this library.".to_owned())
        };
        let mut response = request(
            "POST",
            format!("Bluefin/Karaoke/{}/Preparation", self.item.simple()),
            Some(json!({"requestId": self.request, "mediaSourceId": self.source_id})),
        )
        .await?;
        let mut remaining = 900_000u64;
        while let Some(ms) = self.check(&response)? {
            remaining = remaining
                .checked_sub(ms)
                .ok_or("Vocal preparation timed out.")?;
            delay(ms).await;
            response = request("GET", self.path(), None).await?;
        }
        let song = load(&self.session, self.item, &self.source_id).await;
        if !song.vocals {
            return Err("The library did not return vocals for this recording.".into());
        }
        Ok(song)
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

    #[test]
    fn preparation_accepts_only_this_job_and_this_edition() {
        let session = Session {
            base: url::Url::parse("https://library.invalid/").unwrap(),
            token: String::new(),
            user: Uuid::new_v4(),
        };
        let item = Uuid::new_v4();
        let source = Uuid::new_v4().simple().to_string();
        assert!(Preparation::new(&session, item, "bad-id").is_none());
        let prep = Preparation::new(&session, item, &source).unwrap();
        assert_eq!(prep.source_id, source);
        let mut status = json!({"jobId":prep.request, "itemId":item, "mediaSourceId":source,
            "state":"preparing", "retryAfterMilliseconds":0});
        assert_eq!(prep.check(&status), Ok(Some(1000)));
        status["state"] = json!("ready");
        assert_eq!(prep.check(&status), Ok(None));
        for key in ["jobId", "itemId", "mediaSourceId"] {
            let mut invalid = status.clone();
            invalid[key] = json!(Uuid::new_v4());
            assert!(prep.check(&invalid).is_err());
        }
        status["state"] = json!("unknown");
        assert!(prep.check(&status).is_err());
    }

    #[test]
    fn stem_only_does_not_invent_timing_or_authorize_another_source() {
        let item = Uuid::new_v4();
        let source = Uuid::new_v4().to_string();
        let mut data = json!({"itemId":item, "mediaSourceId":source, "timingKind":"none",
            "durationSeconds":3, "accompaniment":{}, "leadVocal":{}});
        let result = package(&data, item, &source);
        assert!(result.vocals && result.lines.is_empty());
        assert!(!package(&data, item, &Uuid::new_v4().to_string()).vocals);
        data["durationSeconds"] = json!(901);
        assert!(!package(&data, item, &source).vocals);
    }

    #[test]
    fn ordinary_lyrics_with_missing_end_use_only_known_boundaries() {
        let mut data = json!({"Lyrics":[{"Start":0, "Text":"A B",
            "Cues":[{"Start":0,"Position":0,"EndPosition":1},
                {"Start":10000000,"Position":2,"EndPosition":3}]}]});
        assert_eq!(parse(&data).unwrap()[0].cues, vec![(0., 1., 0, 1)]);
        data["Metadata"] = json!({"IsSynced":false});
        let lines = parse(&data).unwrap();
        assert!(lines[0].start.is_none() && lines[0].cues.is_empty());
    }
}
