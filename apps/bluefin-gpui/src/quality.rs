//! Describe the active output. PlaybackInfo tracks describe the original
//! edition, even when a different mix or a transcode is playing.
use crate::{Tile, instance::Player};
use bluefin_universal::{
    playback::{Plan, Quality, Track},
    service::Status,
};
use serde_json::Value;

pub(super) fn label(tile: &Tile, player: &Player) -> Option<String> {
    let status = match player {
        Player::Library(service, _) => service.snapshot(),
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        Player::Public(player) => player.0.snapshot(),
        #[cfg(target_family = "wasm")]
        Player::Public(player) => {
            let mut status = Status::default();
            read_web(&mut status, &player.0);
            status
        }
        #[cfg(target_os = "tvos")]
        Player::Public(_) => return None,
    };
    status_label(tile, &status)
}

#[cfg(target_family = "wasm")]
pub(super) fn read_web(status: &mut Status, media: &web_sys::HtmlVideoElement) {
    use js_sys::Reflect;
    let Ok(data) = Reflect::get(media, &"__bluefinQuality".into()) else {
        return;
    };
    if !data.is_object() {
        return;
    }
    let field = |name: &str| Reflect::get(&data, &name.into()).ok();
    let codec = |name| field(name).and_then(|v| v.as_string()).unwrap_or_default();
    status.quality = Quality {
        video_codec: codec("videoCodec"),
        audio_codec: codec("audioCodec"),
        bitrate: web_rate(
            field("bitrate").and_then(|v| v.as_f64()),
            field("byteCount").and_then(|v| v.as_f64()),
            &media.current_src(),
            media.duration(),
        ),
        ..Default::default()
    };
}

#[cfg(any(target_family = "wasm", test))]
fn web_rate(bps: Option<f64>, bytes: Option<f64>, src: &str, duration: f64) -> Option<u64> {
    let valid = |n: &f64| n.is_finite() && *n >= 1.;
    let rate = bps.filter(valid).or_else(|| {
        // File.size is for the entire local blob. A network response could
        // instead be a byte range, playlist or a single media segment.
        if !src.starts_with("blob:") || !duration.is_finite() || duration <= 0. {
            return None;
        }
        Some(bytes.filter(valid)? * 8. / duration)
    })?;
    valid(&rate).then(|| rate.round() as u64)
}

pub(super) fn status_label(tile: &Tile, status: &Status) -> Option<String> {
    describe(&status.quality, status.plan.as_deref(), &tile.plan)
}

fn track<'a>(plan: &'a Plan, kind: &str, index: Option<i32>) -> Option<&'a Track> {
    let mut tracks = plan.tracks.iter().filter(|t| t.kind == kind);
    if let Some(index) = index {
        return tracks.find(|t| t.index == index);
    }
    let first = tracks.clone().next()?;
    if tracks.clone().nth(1).is_none() {
        return Some(first);
    }
    let mut defaults = tracks.filter(|t| t.is_default == Some(true));
    let default = defaults.next()?;
    defaults.next().is_none().then_some(default)
}

fn describe(q: &Quality, plan: Option<&Plan>, public: &Value) -> Option<String> {
    let direct = plan.filter(|p| p.method == bluefin_universal::playback::PlaybackMethod::DirectPlay && p.sing.is_none() && !p.hls);
    let active = !q.audio_codec.is_empty() || !q.video_codec.is_empty();
    let stream = |kind, raw: &str, rate: Option<u64>, index| {
        let mut name = codec(raw);
        let mut bps = rate;
        if let Some(p) = direct
            && (!active || !raw.is_empty())
            && let Some(t) = track(p, kind, index)
        {
            let source = codec(&t.codec);
            if !active || (index.is_some() && source == name) {
                name = name.or(source);
                bps = bps.or(t.bit_rate);
            }
        }
        match (name, bps.and_then(bitrate)) {
            (Some(name), Some(rate)) => Some(format!("{name} {rate}")),
            (Some(name), _) => Some(name),
            (_, Some(rate)) => Some(format!("{kind} {rate}")),
            _ => None,
        }
    };
    let mut parts = Vec::new();
    if !plan.is_some_and(|p| p.item.kind == "Audio")
        && let Some(video) = stream("Video", &q.video_codec, q.video_bitrate, q.video_index)
    {
        parts.push(video);
    }
    let audio_index = q.audio_index.or_else(|| direct?.selection.audio);
    if let Some(audio) = stream("Audio", &q.audio_codec, q.audio_bitrate, audio_index) {
        parts.push(audio);
    }
    if parts.is_empty()
        && plan.is_none_or(|p| p.method == bluefin_universal::playback::PlaybackMethod::PublicLibrary && !p.hls && p.sing.is_none())
        && let Some(mime) = public["mimeType"].as_str()
        && let Some(format) = media_format(mime)
    {
        parts.push(format);
    }
    if let Some(rate) = q.bitrate.and_then(bitrate) {
        parts.push(format!("{rate} avg"));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

// A MIME type can identify the container without revealing its codecs.
fn media_format(mime: &str) -> Option<String> {
    let mime = mime.split(';').next()?.trim().to_ascii_lowercase();
    let (kind @ ("audio" | "video"), format) = mime.split_once('/')? else {
        return None;
    };
    match (kind, format) {
        ("audio", "mpeg") => Some("MPEG audio".into()),
        (_, "ogg") => Some("Ogg".into()),
        (_, "webm") => Some("WebM".into()),
        (_, "mp4" | "wav" | "flac" | "aac" | "mpeg" | "mp3" | "opus") => codec(format),
        _ => None,
    }
}

fn codec(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() > 48
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return None;
    }
    let id = raw.to_ascii_lowercase();
    Some(match id.split('.').next()? {
        "" | "unknown" | "none" | "copy" | "auto" | "undefined" | "null" => return None,
        "avc1" | "avc3" | "h264" => "H.264".into(),
        "hevc" | "hvc1" | "hev1" | "h265" => "HEVC".into(),
        "vp09" | "vp9" => "VP9".into(),
        "vp08" | "vp8" => "VP8".into(),
        "av01" | "av1" => "AV1".into(),
        "mp4a"
            if matches!(
                id.as_str(),
                "mp4a.40.1" | "mp4a.40.2" | "mp4a.40.3" | "mp4a.40.4" | "mp4a.40.5" | "mp4a.40.29"
            ) =>
        {
            "AAC".into()
        }
        "mp4a" if matches!(id.as_str(), "mp4a.40.34" | "mp4a.6b") => "MP3".into(),
        "opus" => "Opus".into(),
        "vorbis" => "Vorbis".into(),
        "ac3" | "ac-3" => "AC-3".into(),
        "eac3" | "ec-3" => "E-AC-3".into(),
        _ => raw.to_ascii_uppercase().replace('_', " "),
    })
}

fn bitrate(bps: u64) -> Option<String> {
    Some(match bps {
        0 => return None,
        1..=999 => format!("{bps} bps"),
        1000..=999_999 => format!("{:.0} kbps", bps as f64 / 1_000.),
        _ => format!("{:.2} Mbps", bps as f64 / 1_000_000.),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bluefin_universal::{
        playback::{self, Selection},
        protocol::{Item, Session},
    };
    use serde_json::json;

    fn movie() -> Plan {
        let session = Session {
            base: "https://fixture.invalid/".parse().unwrap(),
            token: String::new(),
            user: uuid::Uuid::nil(),
        };
        let item = Item {
            kind: "Movie".into(),
            ..Default::default()
        };
        let info = json!({
            "PlaySessionId":"fixture", "MediaSources":[{
                "Id":"film", "SupportsDirectPlay":true, "Bitrate":8000000,
                "DefaultAudioStreamIndex":3, "MediaStreams":[
                    {"Index":0,"Type":"Video","Codec":"hevc","BitRate":4250000},
                    {"Index":1,"Type":"Audio","Codec":"flac","BitRate":716000},
                    {"Index":2,"Type":"Subtitle","Codec":"srt","BitRate":-1},
                    {"Index":3,"Type":"Audio","Codec":"opus","Bitrate":"96000"}
                ]
            }]
        });
        playback::plan(&session, item, Selection::default(), &info).unwrap()
    }

    #[test]
    fn status_reads_share_plan_and_keep_previous_generation_immutable() {
        use std::sync::{Arc, Mutex};
        let original = Arc::new(movie());
        let state = Mutex::new(Status::default());
        state.lock().unwrap().plan = Some(original.clone());
        // Service::snapshot returns this actual Status clone. Progress reads
        // retain one immutable source and track description per generation.
        let first = state.lock().unwrap().clone();
        state.lock().unwrap().position = 42.;
        let next = state.lock().unwrap().clone();
        assert!(Arc::ptr_eq(first.plan.as_ref().unwrap(), next.plan.as_ref().unwrap()));
        assert!(Arc::ptr_eq(&original, next.plan.as_ref().unwrap()));
        assert_eq!(first.position, 0.);
        assert_eq!(next.position, 42.);
        let old_label = describe(&first.quality, first.plan.as_deref(), &Value::Null);
        let mut replacement = movie();
        replacement.selection.audio = Some(1);
        state.lock().unwrap().plan = Some(Arc::new(replacement));
        let after_switch = state.lock().unwrap().clone();
        assert!(!Arc::ptr_eq(first.plan.as_ref().unwrap(), after_switch.plan.as_ref().unwrap()));
        assert_eq!(old_label, describe(&first.quality, first.plan.as_deref(), &Value::Null));
        assert_ne!(old_label, describe(&after_switch.quality, after_switch.plan.as_deref(), &Value::Null));
    }

    #[test]
    fn direct_play_uses_only_the_selected_or_unambiguous_streams() {
        let mut p = movie();
        let direct = |p: &Plan| describe(&Quality::default(), Some(p), &Value::Null).unwrap();
        assert_eq!(direct(&p), "HEVC 4.25 Mbps · Opus 96 kbps");
        p.selection.audio = Some(1);
        assert_eq!(direct(&p), "HEVC 4.25 Mbps · FLAC 716 kbps");
        p.selection.audio = None;
        p.tracks[3].is_default = None;
        assert_eq!(direct(&p), "HEVC 4.25 Mbps");
        p.tracks[1].is_default = Some(true);
        assert_eq!(direct(&p), "HEVC 4.25 Mbps · FLAC 716 kbps");
    }

    #[test]
    fn decoder_overrides_source_even_when_track_numbers_change() {
        let p = movie();
        let q = Quality {
            audio_codec: "mp3".into(),
            audio_bitrate: Some(192000),
            audio_index: Some(3),
            video_codec: "h264".into(),
            video_index: Some(0),
            ..Default::default()
        };
        assert_eq!(
            describe(&q, Some(&p), &Value::Null).unwrap(),
            "H.264 · MP3 192 kbps"
        );
        let q = Quality {
            audio_codec: "flac".into(),
            audio_index: Some(1),
            ..Default::default()
        };
        assert_eq!(
            describe(&q, Some(&p), &Value::Null).unwrap(),
            "FLAC 716 kbps"
        );
    }

    #[test]
    fn transcodes_and_karaoke_never_inherit_source_rates_or_codecs() {
        let mut p = movie();
        p.method = bluefin_universal::playback::PlaybackMethod::Transcode;
        p.selection.audio = Some(1);
        let public = json!({"mimeType":"audio/aac"});
        assert_eq!(describe(&Quality::default(), Some(&p), &public), None);
        p.sing = Some((20, String::new()));
        let q = Quality {
            audio_codec: "pcm_s16le".into(),
            audio_bitrate: Some(512000),
            ..Default::default()
        };
        assert_eq!(
            describe(&q, Some(&p), &public).unwrap(),
            "PCM S16LE 512 kbps"
        );
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    #[ignore = "requires ffmpeg and libmpv"]
    fn decoder_reports_the_playing_tracks_of_generated_media() {
        use bluefin_universal::mpv::Decoder;
        use std::{
            process::Command,
            time::{Duration, Instant},
        };

        let decode = |extension: &str, args: &str| {
            let path = std::env::temp_dir().join(format!("{}.{}", uuid::Uuid::new_v4(), extension));
            let generated = Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=sample_rate=16000",
                ])
                .args(args.split_whitespace())
                .args(["-t", "5"])
                .arg(&path)
                .status()
                .unwrap();
            assert!(generated.success());
            let decoder =
                Decoder::start(path.to_string_lossy().into_owned(), 0., true, false).unwrap();
            let deadline = Instant::now() + Duration::from_secs(8);
            let q = loop {
                let s = decoder.snapshot();
                if s.failed
                    || s.eof
                    || Instant::now() >= deadline
                    || (s.quality.audio_bitrate.is_some()
                        && (extension == "wav" || s.quality.video_bitrate.is_some()))
                {
                    break s.quality;
                }
                std::thread::sleep(Duration::from_millis(30));
            };
            decoder.stop();
            while !decoder.snapshot().stopped && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            std::fs::remove_file(path).unwrap();
            q
        };
        let pcm = decode("wav", "-ac 2 -c:a pcm_s16le");
        assert_eq!(
            describe(&pcm, None, &Value::Null).unwrap(),
            "PCM S16LE 512 kbps"
        );
        // The first audio track is MP3. The second track is the default.
        let video = decode(
            "mkv",
            "-f lavfi -i testsrc2=size=128x72:rate=12 -map 1:v -map 0:a -map 0:a \
            -c:v libx264 -g 12 -c:a:0 libmp3lame -c:a:1 libopus -disposition:a:0 0 -disposition:a:1 default",
        );
        assert_eq!(video.audio_index, Some(2));
        assert_eq!(video.audio_codec, "opus");
        assert_eq!(video.video_codec, "h264");
        assert!(video.audio_bitrate.is_some_and(|b| b > 0));
        assert!(video.video_bitrate.is_some_and(|b| b > 0));
        eprintln!(
            "{}",
            describe(&video, Some(&movie()), &Value::Null).unwrap()
        );
    }

    #[test]
    fn browser_rates_and_containers_are_not_guesses_about_individual_tracks() {
        let q: Quality = serde_json::from_value(json!({
            "videoCodec":"avc1.4d401e", "audioCodec":"mp4a.40.2", "bitrate":2400000
        }))
        .unwrap();
        assert_eq!(
            describe(&q, None, &Value::Null).unwrap(),
            "H.264 · AAC · 2.40 Mbps avg"
        );
        let q = Quality::default();
        assert_eq!(
            describe(&q, None, &json!({"mimeType":"audio/mp4"})).unwrap(),
            "MP4"
        );
        assert_eq!(
            describe(&q, None, &json!({"mimeType":"audio/ogg"})).unwrap(),
            "Ogg"
        );
        assert_eq!(
            describe(&q, None, &json!({"streamUrl":"example.mp3"})),
            None
        );
        assert_eq!(
            web_rate(None, Some(960000.), "blob:local", 60.),
            Some(128000)
        );
        for seconds in [0., -1., f64::INFINITY, f64::NAN] {
            assert_eq!(web_rate(None, Some(960000.), "blob:local", seconds), None);
        }
        assert_eq!(
            web_rate(None, Some(960000.), "https://fixture.invalid/", 60.),
            None
        );
        assert_eq!(
            web_rate(Some(51000.), None, "blob:stream", f64::INFINITY),
            Some(51000)
        );
    }
}
