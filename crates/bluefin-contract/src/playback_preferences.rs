//! Per-play language policy. Contains no stream capabilities or account state.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleMode {
    Auto,
    On,
    Off,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrackPreferences {
    pub audio: String,
    pub text: String,
    pub mode: SubtitleMode,
}
#[derive(Clone, Copy)]
pub enum TrackKind {
    Audio,
    Subtitle,
    Other,
}
#[derive(Clone, Copy)]
pub struct Track<'a> {
    pub index: i32,
    pub kind: TrackKind,
    pub language: &'a str,
    pub title: &'a str,
    pub original: bool,
    pub default: bool,
    pub forced: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub struct TrackChoice {
    pub audio: Option<i32>,
    pub subtitle: i32,
}
const LANGUAGES: &[(&str, &str, &str)] = &[
    ("en", "eng", "English"),
    ("ja", "jpn", "Japanese"),
    ("es", "spa", "Spanish"),
    ("fr", "fra fre", "French"),
    ("de", "deu ger", "German"),
    ("it", "ita", "Italian"),
    ("pt", "por", "Portuguese"),
    ("ko", "kor", "Korean"),
    ("zh", "zho chi cmn", "Chinese"),
    ("yue", "yue", "Cantonese"),
    ("ar", "ara", "Arabic"),
    ("hi", "hin", "Hindi"),
    ("bn", "ben", "Bengali"),
    ("cs", "ces cze", "Czech"),
    ("da", "dan", "Danish"),
    ("nl", "nld dut", "Dutch"),
    ("fi", "fin", "Finnish"),
    ("el", "ell gre", "Greek"),
    ("he", "heb", "Hebrew"),
    ("hu", "hun", "Hungarian"),
    ("id", "ind", "Indonesian"),
    ("ms", "msa may", "Malay"),
    ("no", "nor nob nno nb nn", "Norwegian"),
    ("pl", "pol", "Polish"),
    ("ro", "ron rum", "Romanian"),
    ("ru", "rus", "Russian"),
    ("sv", "swe", "Swedish"),
    ("ta", "tam", "Tamil"),
    ("te", "tel", "Telugu"),
    ("th", "tha", "Thai"),
    ("tr", "tur", "Turkish"),
    ("uk", "ukr", "Ukrainian"),
    ("vi", "vie", "Vietnamese"),
];
fn language(tag: &str) -> Option<&'static str> {
    let code = tag.trim().split(['-', '_']).next()?;
    LANGUAGES
        .iter()
        .find(|(id, aliases, name)| {
            id.eq_ignore_ascii_case(code)
                || aliases.split(' ').any(|a| a.eq_ignore_ascii_case(code))
                || name.eq_ignore_ascii_case(code)
        })
        .map(|r| r.0)
}
fn spoken(track: Track<'_>) -> Option<&'static str> {
    language(track.language).or_else(|| {
        LANGUAGES
            .iter()
            .find(|(_, _, name)| {
                track
                    .title
                    .split(|c: char| !c.is_ascii_alphabetic())
                    .any(|w| w.eq_ignore_ascii_case(name))
            })
            .map(|r| r.0)
    })
}
fn contains_ascii(text: &str, needle: &str) -> bool {
    text.as_bytes()
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}
fn described(track: Track<'_>) -> bool {
    ["commentary", "audio description", "descriptive audio"]
        .iter()
        .any(|s| contains_ascii(track.title, s))
}
fn signs(track: Track<'_>) -> bool {
    let title = track.title.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    track.forced
        || ["forced", "signs", "songs only"].iter().any(|needle| {
            title.windows(needle.len()).enumerate().any(|(i, w)| {
                w.eq_ignore_ascii_case(needle.as_bytes())
                    && (i == 0 || !word(title[i - 1]))
                    && (i + w.len() == title.len() || !word(title[i + w.len()]))
            })
        })
}
impl TrackPreferences {
    pub fn valid(&self) -> bool {
        self.audio.len() <= 32
            && self.text.len() <= 32
            && (self.audio == "default" || language(&self.audio).is_some())
            && language(&self.text).is_some()
    }
    /// Select independently for this exact source. Indexes must never be reused
    /// for another edition. The caller still applies device and owner policy.
    pub fn choose(
        &self,
        tracks: &[Track<'_>],
        current_subtitle: Option<i32>,
    ) -> Option<TrackChoice> {
        if !self.valid() || tracks.len() > 256 {
            return None;
        }
        let audio = || {
            tracks
                .iter()
                .filter(|t| (0..=1024).contains(&t.index) && matches!(t.kind, TrackKind::Audio))
        };
        let preferred = language(&self.audio);
        let selected = audio()
            .find(|t| preferred.is_some() && spoken(**t) == preferred && !described(**t))
            .or_else(|| {
                (self.audio != "default")
                    .then(|| audio().find(|t| t.original && !described(**t)))
                    .flatten()
            })
            .or_else(|| audio().find(|t| t.default && !described(**t)))
            .or_else(|| audio().find(|t| !described(**t)))
            .or_else(|| audio().next())
            .copied();
        let text = language(&self.text);
        let subtitles = || {
            tracks.iter().filter(|t| {
                (0..=1024).contains(&t.index)
                    && matches!(t.kind, TrackKind::Subtitle)
                    && spoken(**t) == text
                    && !described(**t)
            })
        };
        let wants = self.mode == SubtitleMode::On
            || (self.mode == SubtitleMode::Auto
                && selected.is_some_and(|t| spoken(t).is_some() && spoken(t) != text));
        let sub = if wants {
            subtitles().find(|t| !signs(**t))
        } else if self.mode == SubtitleMode::Auto {
            subtitles().find(|t| t.forced)
        } else {
            None
        };
        let mut subtitle = sub.map_or(-1, |t| t.index);
        if self.mode == SubtitleMode::Auto
            && selected.is_some_and(|t| spoken(t).is_none())
            && subtitles().any(|t| Some(t.index) == current_subtitle)
        {
            subtitle = current_subtitle.unwrap();
        }
        Some(TrackChoice {
            audio: selected.map(|t| t.index),
            subtitle,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn track<'a>(index: i32, kind: TrackKind, lang: &'a str, title: &'a str) -> Track<'a> {
        Track {
            index,
            kind,
            language: lang,
            title,
            default: false,
            original: false,
            forced: false,
        }
    }
    #[test]
    fn wire_preferences_are_bounded_and_cannot_carry_effects() {
        let p: TrackPreferences =
            serde_json::from_str(r#"{"audio":"en","text":"en","mode":"auto"}"#).unwrap();
        assert!(p.valid());
        for raw in [
            r#"{"audio":"en","text":"en","mode":"anything"}"#,
            r#"{"audio":"en","text":"en","mode":"on","grant":"other"}"#,
        ] {
            assert!(serde_json::from_str::<TrackPreferences>(raw).is_err());
        }
        let p = TrackPreferences {
            audio: "x".repeat(100),
            ..p
        };
        assert!(!p.valid());
    }
    #[test]
    fn exact_source_dub_captions_and_manual_off() {
        let mut p = TrackPreferences {
            audio: "en".into(),
            text: "en".into(),
            mode: SubtitleMode::Auto,
        };
        let list = [
            Track {
                default: true,
                ..track(1, TrackKind::Audio, "jpn", "")
            },
            track(2, TrackKind::Audio, "eng", "Commentary"),
            track(3, TrackKind::Audio, "en-US", "5.1"),
            track(4, TrackKind::Subtitle, "eng", "Signs & Songs"),
            track(5, TrackKind::Subtitle, "eng", "Full subtitles"),
        ];
        assert_eq!(
            p.choose(&list, None),
            Some(TrackChoice {
                audio: Some(3),
                subtitle: -1
            })
        );
        let foreign: Vec<_> = list.iter().filter(|t| t.index != 3).copied().collect();
        assert_eq!(
            p.choose(&foreign, None),
            Some(TrackChoice {
                audio: Some(1),
                subtitle: 5
            })
        );
        p.mode = SubtitleMode::Off;
        assert_eq!(p.choose(&foreign, None).unwrap().subtitle, -1);
        p.mode = SubtitleMode::On;
        assert_eq!(p.choose(&list, None).unwrap().subtitle, 5);
        p.audio = "https://example.invalid".into();
        assert!(p.choose(&list, None).is_none());
    }
    #[test]
    fn original_unknown_language_forced_and_source_bounds() {
        let p = TrackPreferences {
            audio: "en".into(),
            text: "en".into(),
            mode: SubtitleMode::Auto,
        };
        let list = [
            Track {
                default: true,
                ..track(1, TrackKind::Audio, "fr", "")
            },
            Track {
                original: true,
                ..track(2, TrackKind::Audio, "ja", "")
            },
            track(3, TrackKind::Subtitle, "", "English (US)"),
        ];
        assert_eq!(
            p.choose(&list, None).unwrap(),
            TrackChoice {
                audio: Some(2),
                subtitle: 3
            }
        );
        let unknown = [
            track(1, TrackKind::Audio, "und", ""),
            track(2, TrackKind::Subtitle, "eng", ""),
        ];
        assert_eq!(p.choose(&unknown, Some(2)).unwrap().subtitle, 2);
        assert!(p.choose(&vec![unknown[0]; 257], None).is_none());
        assert_eq!(
            p.choose(&[track(1025, TrackKind::Audio, "eng", "")], None)
                .unwrap()
                .audio,
            None
        );
    }
}
