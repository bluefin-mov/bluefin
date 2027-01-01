//! Portable PlaybackInfo planning, reporting and queue policy. No transport credentials in plans.
use crate::protocol::{self, Item, Result, Session};
pub use bluefin_contract::playback_method::PlaybackMethod;
use bluefin_contract::{QueueState, RepeatMode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub audio: Option<i32>,
    pub subtitle: Option<i32>,
    pub position: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub start_paused: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// Metadata for the streams currently being decoded. Rates are in bits per
/// second. An aggregate rate (e.g. a multiplexed HLS level) belongs to neither
/// track individually.
#[derive(Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Quality {
    pub video_codec: String,
    pub audio_codec: String,
    pub video_bitrate: Option<u64>,
    pub audio_bitrate: Option<u64>,
    pub video_index: Option<i32>,
    pub audio_index: Option<i32>,
    pub bitrate: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Track {
    pub index: i32,
    #[serde(rename = "Type", default)]
    pub kind: String,
    #[serde(default)]
    pub display_title: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub codec: String,
    #[serde(
        default,
        skip_serializing,
        alias = "Bitrate",
        deserialize_with = "track_rate"
    )]
    pub bit_rate: Option<u64>,
    #[serde(default, skip_serializing)]
    pub is_default: Option<bool>,
    // Web Audio has no reliable channel count on a media element. Keep
    // this decoder hint local to the client when publishing a worker plan.
    #[serde(default, skip_serializing)]
    pub channels: Option<u32>,
}

// Optional display metadata should not cause a playable plan to be rejected.
fn track_rate<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> std::result::Result<Option<u64>, D::Error> {
    let rate = Value::deserialize(de)?;
    Ok(rate
        .as_u64()
        .or_else(|| rate.as_str()?.parse().ok())
        .filter(|&bps| bps > 0))
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// Mix level and validated release path. Never serialize a release capability.
    #[serde(skip)]
    pub sing: Option<(u8, String)>,
    pub item: Item,
    pub url: Url,
    pub prefix: String,
    pub play_session: String,
    pub media_source: String,
    pub live_stream: Option<String>,
    pub method: PlaybackMethod,
    pub hls: bool,
    pub live: bool,
    pub offset: f64,
    pub selection: Selection,
    pub tracks: Vec<Track>,
}
#[derive(Clone, Copy)]
pub enum Platform {
    Native,
    Browser,
}

pub fn ticks(seconds: f64) -> u64 {
    if !seconds.is_finite() || seconds < 0.0 {
        return 0;
    }
    // The signed wire maximum rounds up to 2^63 in f64. Clamp after conversion.
    ((seconds * 10_000_000.0) as u64).min(i64::MAX as u64)
}
fn id(value: &Value, key: &str) -> Result<String> {
    value[key]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 512
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        })
        .map(str::to_owned)
        .ok_or_else(|| format!("Missing or invalid {key}"))
}
/// A negotiated item prefix is the only upstream media authority. Strip legacy
/// credentials emitted by compatible servers; never use them as authentication.
pub fn pinned_url(base: &Url, prefix: &str, raw: &str) -> Result<Url> {
    if raw.len() > 16384 || raw.contains('\\') || raw.chars().any(char::is_control) {
        return Err("Invalid media URL".into());
    }
    let mut url = base.join(raw).map_err(|_| "Invalid media URL")?;
    if url.origin() != base.origin()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !url
            .path()
            .to_ascii_lowercase()
            .starts_with(&prefix.to_ascii_lowercase())
        || url.path().contains('%')
    {
        return Err("Media URL escaped the negotiated origin/item path".into());
    }
    let query: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !protocol::credential(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    url.set_query(None);
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url)
}
// Advertise only the transfer functions measured on the current output.
// A Dolby Vision HDR10 base layer may play as HDR10 without decoding RPU
// metadata. Profile 5 has no such fallback and needs its own decoder probe.
fn range_profiles(caps: &Value, tone_map: bool) -> Value {
    let mut profiles = Vec::new();
    for codec in ["hevc", "av1", "vp9"] {
        let mut ranges = vec!["SDR", "Unknown"];
        if tone_map || caps[format!("{codec}Pq")] == true {
            ranges.extend(["HDR10", "HDR10Plus"]);
            if codec == "hevc" {
                ranges.extend(["DOVIWithHDR10", "DOVIWithHDR10Plus"]);
            }
        }
        if tone_map || caps[format!("{codec}Hlg")] == true {
            ranges.push("HLG");
            if codec == "hevc" {
                ranges.push("DOVIWithHLG");
            }
        }
        if codec == "hevc" && caps["dolbyVision5"] == true {
            ranges.push("DOVI");
        }
        profiles.push(json!({"Type":"Video","Codec":codec,"Conditions":[
            {"Condition":"EqualsAny","Property":"VideoRangeType","Value":ranges.join("|"),"IsRequired":false}
        ]}));
    }
    Value::Array(profiles)
}

#[cfg(not(target_arch = "wasm32"))]
fn native_codecs(known: Option<&std::collections::HashSet<String>>, fallback: &str, extra: &str) -> String {
    let Some(known) = known else { return fallback.into() };
    fallback.split(',').chain(extra.split(','))
        .filter(|name| known.contains(*name)).collect::<Vec<_>>().join(",")
}

fn profile(platform: Platform) -> Value {
    #[cfg(target_arch = "wasm32")]
    if matches!(platform, Platform::Browser) {
        return browser_profile();
    }
    // Restrict browser claims to common HTML/MSE codecs. Decode failure is surfaced.
    let video = match platform {
        Platform::Native => "h264,hevc,vp8,vp9,av1,mpeg2video,mpeg4",
        Platform::Browser => "h264,vp8,vp9,av1",
    };
    let audio = match platform {
        Platform::Native => "aac,mp3,opus,vorbis,flac,alac,pcm_s16le,ac3,eac3",
        Platform::Browser => "aac,mp3,opus,vorbis,flac,pcm_s16le",
    };
    let ceiling = if matches!(platform, Platform::Native) { 160_000_000 } else { 40_000_000 };
    let mut profile = json!({"Name":"Bluefin Universal", "MaxStreamingBitrate":ceiling,
        "DirectPlayProfiles":[{"Container": if matches!(platform,Platform::Native) {"mp4,m4v,mkv,webm,ts"}else{"mp4,m4v,webm"},"Type":"Video","VideoCodec":video,"AudioCodec":audio},
          {"Container":"mp3,aac,m4a,flac,wav,ogg,opus,webm","Type":"Audio","AudioCodec":audio}],
        "TranscodingProfiles":[{"Container":"ts","Type":"Video","VideoCodec":"h264","AudioCodec":"aac","Protocol":"hls","Context":"Streaming","MinSegments":1,"BreakOnNonKeyFrames":false},
          {"Container":"aac","Type":"Audio","AudioCodec":"aac","Protocol":"hls","Context":"Streaming"}],
        "SubtitleProfiles":[{"Format":"srt","Method":"Encode"},{"Format":"ass","Method":"Encode"},{"Format":"subrip","Method":"Encode"},{"Format":"pgssub","Method":"Encode"}]});
    #[cfg(not(target_arch = "wasm32"))]
    if matches!(platform, Platform::Native) {
        let known = crate::mpv::decoders();
        let video = native_codecs(known, video, "");
        let audio = native_codecs(known, audio, "truehd,dts,pcm_s24le,pcm_s32le");
        profile["DirectPlayProfiles"][0]["VideoCodec"] = json!(video);
        for entry in profile["DirectPlayProfiles"].as_array_mut().unwrap() {
            entry["AudioCodec"] = json!(audio);
        }
        // Empty lists are wildcards in some PlaybackInfo implementations.
        profile["DirectPlayProfiles"].as_array_mut().unwrap().retain(|entry| {
            !audio.is_empty() && (entry["Type"] == "Audio" || !video.is_empty())
        });
        profile["CodecProfiles"] = range_profiles(&Value::Null, crate::mpv::tone_maps_hdr());
    }
    profile
}
#[cfg(target_arch = "wasm32")]
fn browser_profile() -> Value {
    use wasm_bindgen::JsCast;
    let media = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.create_element("video").ok())
        .and_then(|e| e.dyn_into::<web_sys::HtmlMediaElement>().ok());
    let supports = |mime: &str| {
        media
            .as_ref()
            .is_some_and(|m| !m.can_play_type(mime).is_empty())
    };
    let mut direct = Vec::new();
    for (container, mime, codec) in [
        ("mp4,m4v", "video/mp4; codecs=\"avc1.42E01E\"", "h264"),
        ("mp4,m4v", "video/mp4; codecs=\"hvc1.1.6.L93.B0\"", "hevc"),
        ("webm", "video/webm; codecs=\"vp8\"", "vp8"),
        ("webm", "video/webm; codecs=\"vp09.00.10.08\"", "vp9"),
        ("mp4", "video/mp4; codecs=\"av01.0.04M.08\"", "av1"),
    ] {
        if supports(mime) {
            let audio = if container == "webm" {
                [
                    ("opus", "audio/webm; codecs=\"opus\""),
                    ("vorbis", "audio/webm; codecs=\"vorbis\""),
                ]
                .into_iter()
                .filter(|(_, m)| supports(m))
                .map(|(c, _)| c)
                .collect::<Vec<_>>()
                .join(",")
            } else {
                [("aac", "mp4a.40.2"), ("ac3", "ac-3"), ("eac3", "ec-3"),
                 ("alac", "alac"), ("flac", "flac")]
                    .into_iter()
                    .filter(|(name, codec)| {
                        let mime = format!("audio/mp4; codecs=\"{codec}\"");
                        if *name == "aac" { supports(&mime) }
                        else { media.as_ref().is_some_and(|m| m.can_play_type(&mime) == "probably") }
                    })
                    .map(|(name, _)| name).collect::<Vec<_>>().join(",")
            };
            if audio.is_empty() { continue; }
            direct.push(
                json!({"Container":container,"Type":"Video","VideoCodec":codec,"AudioCodec":audio}),
            );
        }
    }
    for (container, mime, codec) in [
        ("mp3", "audio/mpeg", "mp3"),
        ("aac", "audio/aac", "aac"),
        ("m4a,mp4", "audio/mp4; codecs=\"mp4a.40.2\"", "aac"),
        ("flac", "audio/flac", "flac"),
        ("wav", "audio/wav; codecs=\"1\"", "pcm_s16le"),
        ("ogg,opus", "audio/ogg; codecs=\"opus\"", "opus"),
    ] {
        if supports(mime) {
            direct.push(json!({"Container":container,"Type":"Audio","AudioCodec":codec}));
        }
    }
    // The static site downloads hls.js only after it has a playlist. Probe
    // the same MSE codecs before negotiation, including on a cold first play.
    let hls = supports("application/vnd.apple.mpegurl")
        || js_sys::Reflect::get(&js_sys::global(), &"bluefinCanLoadHls".into())
            .ok()
            .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
            .and_then(|f| f.call0(&js_sys::global()).ok())
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        || js_sys::Reflect::get(&js_sys::global(), &"Hls".into())
            .ok()
            .and_then(|h| {
                js_sys::Reflect::get(&h, &"isSupported".into())
                    .ok()
                    .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
                    .and_then(|f| f.call0(&h).ok())
            })
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    let transcode = if hls {
        json!([
            {"Container":"ts","Type":"Video","VideoCodec":"h264","AudioCodec":"aac","Protocol":"hls","Context":"Streaming","MinSegments":1,"BreakOnNonKeyFrames":false},
            {"Container":"aac","Type":"Audio","AudioCodec":"aac","Protocol":"hls","Context":"Streaming"}
        ])
    } else {
        json!([])
    };
    json!({"Name":"Bluefin Browser","MaxStreamingBitrate":40000000,"DirectPlayProfiles":direct,"TranscodingProfiles":transcode,
        "SubtitleProfiles":[{"Format":"srt","Method":"Encode"},{"Format":"ass","Method":"Encode"},{"Format":"subrip","Method":"Encode"},{"Format":"pgssub","Method":"Encode"}]})
}
// Payload throughput of this library connection, including relay throttling.
// Leave room for transport-stream packets, keyframe peaks and library traffic.
// A browser's Wi-Fi/downlink estimate says nothing about the paired route.
pub(crate) fn relay_budget(sample_bps: Option<u64>) -> u64 {
    // A cold connection has no sample, which is different from a measured
    // slow route. Avoid negotiating an entire movie at the minimum tier.
    match sample_bps {
        None => 4_000_000,
        Some(rate) => (rate.saturating_mul(3) / 5).clamp(135_000, 40_000_000),
    }
}

// Apply the hardware and user limits even on a direct peer connection.
// Only measured payload can raise the budget above the initial 40 Mb/s.
fn direct_video_budget(sample_bps: Option<u64>, ceiling: u64) -> u64 {
    let budget = match sample_bps {
        None => 40_000_000,
        Some(rate) => (rate.saturating_mul(3) / 5).clamp(135_000, 120_000_000),
    };
    budget.min(ceiling)
}

#[derive(Clone, Copy)]
enum MediaPath {
    DirectVideo,
    Relay,
}

fn paired_profile(profile: &mut Value, audio: bool, sample_bps: Option<u64>, path: MediaPath) {
    // A new session has no throughput measurement. Give compatible songs
    // the same direct-play opportunity as video until the route is sampled.
    let ceiling = profile["MaxStreamingBitrate"].as_u64().unwrap_or(40_000_000);
    let budget = match path {
        MediaPath::DirectVideo if !audio => direct_video_budget(sample_bps, ceiling),
        _ => relay_budget(sample_bps).min(ceiling),
    };
    profile["MaxStreamingBitrate"] = json!(budget);
    if audio {
        // A seekable progressive audio transcode avoids an entire album's
        // worth of playlist entries and doesn't require an MSE video decoder.
        profile["TranscodingProfiles"] = json!([{
            "Type":"Audio","Protocol":"http","Context":"Streaming",
            "Container":"mp3","AudioCodec":"mp3","MaxAudioChannels":"2"
        }]);
        return;
    }
    if let Some(profiles) = profile["TranscodingProfiles"].as_array_mut() {
        for entry in profiles.iter_mut().filter(|p| p["Type"] == "Video") {
            entry["SegmentLength"] = json!(2);
            entry["MaxAudioChannels"] = json!("2");
        }
    }
    // Allocate audio before the server divides the remaining bitrate between
    // video frames. Its default 128 kb/s track can consume the entire budget.
    let (audio, width) = match budget {
        ..=249_999 => (48_000, 384),
        ..=499_999 => (64_000, 512),
        ..=999_999 => (96_000, 720),
        ..=1_999_999 => (128_000, 960),
        ..=3_999_999 => (160_000, 1280),
        ..=7_999_999 => (192_000, 1920),
        _ => return,
    };
    let restrictions = json!([
        {"Type":"VideoAudio","Codec":"aac","Conditions":[
            {"Condition":"LessThanEqual","Property":"AudioBitrate","Value":audio.to_string(),"IsRequired":true}
        ]},
        {"Type":"Video","Codec":"h264","Conditions":[
            {"Condition":"LessThanEqual","Property":"Width","Value":width.to_string(),"IsRequired":true}
        ]}
    ]);
    let limits = profile["CodecProfiles"].as_array_mut();
    if let Some(limits) = limits {
        limits.extend(restrictions.as_array().unwrap().iter().cloned());
    } else {
        profile["CodecProfiles"] = restrictions;
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/web-player.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = browserPlaybackCapabilities)]
    async fn browser_capabilities() -> std::result::Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
    #[wasm_bindgen(catch, js_name = browserEditionCapabilities)]
    async fn edition_capabilities(raw: &str) -> std::result::Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;

    #[wasm_bindgen(catch, js_name = videoTrackPreferences)]
    fn video_track_preferences() -> std::result::Result<String, wasm_bindgen::JsValue>;

    #[wasm_bindgen(catch, js_name = preferredVideoStreams)]
    fn preferred_video_streams(descriptor: &str) -> std::result::Result<String, wasm_bindgen::JsValue>;
}

pub async fn negotiate(
    session: &Session,
    item: Item,
    selection: Selection,
    platform: Platform,
) -> Result<Plan> {
    negotiate_edition(session, item, selection, platform, None).await
}

pub(crate) async fn negotiate_edition(
    session: &Session,
    item: Item,
    selection: Selection,
    platform: Platform,
    edition: Option<&str>,
) -> Result<Plan> {
    if !item.playable() {
        return Err("Select a movie, episode, track or live channel".into());
    }
    if selection.audio.is_some_and(|n| !(0..=1024).contains(&n))
        || selection
            .subtitle
            .is_some_and(|n| !(-1..=1024).contains(&n))
    {
        return Err("Invalid stream selection".into());
    }
    let force = selection.audio.is_some() || selection.subtitle.is_some_and(|s| s >= 0);
    let mut device = profile(platform);
    #[cfg(target_arch = "wasm32")]
    if matches!(platform, Platform::Browser) && item.kind != "Audio" {
        let caps = browser_capabilities().await.ok()
            .and_then(|v| v.as_string())
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok()).unwrap_or_default();
        device["CodecProfiles"] = range_profiles(&caps, false);
        if caps["efficientUhd"] == true {
            device["MaxStreamingBitrate"] = json!(120_000_000);
        }
        if let Some(limit) = caps["budget"].as_u64().filter(|b| (135_000..=40_000_000).contains(b)) {
            device["MaxStreamingBitrate"] = json!(limit);
        }
    }
    let paired = cfg!(target_arch = "wasm32")
        && matches!(platform, Platform::Browser)
        && item.kind != "TvChannel"
        && crate::mesh::is_mesh(&session.token)
        && (item.kind == "Audio"
            || device["TranscodingProfiles"]
                .as_array()
                .is_some_and(|p| !p.is_empty()));
    #[cfg(target_arch = "wasm32")]
    let direct = paired && item.kind != "Audio" && crate::mesh::direct_library_path(&session.token);
    #[cfg(not(target_arch = "wasm32"))]
    let direct = false;
    if paired {
        #[cfg(target_arch = "wasm32")]
        let rate = crate::mesh::payload_rate(&session.token);
        #[cfg(not(target_arch = "wasm32"))]
        let rate = None;
        let audio = item.kind == "Audio";
        let path = if direct { MediaPath::DirectVideo } else { MediaPath::Relay };
        paired_profile(&mut device, audio, rate, path);
    }
    let budget = device["MaxStreamingBitrate"].as_u64().unwrap_or(40_000_000);
    let mut request = json!({
        "UserId":session.user, "IsPlayback":true, "AutoOpenLiveStream":true,
        "EnableDirectPlay":!force, "EnableDirectStream":false, "EnableTranscoding":true,
        "AudioStreamIndex":selection.audio, "SubtitleStreamIndex":selection.subtitle,
        "StartTimeTicks":ticks(selection.position), "MaxStreamingBitrate":budget, "DeviceProfile":device
    });
    // New servers resolve the same per-play language policy against each exact
    // source before negotiating. Older servers ignore this optional field and
    // retain the descriptor-based fallback below.
    #[cfg(target_arch = "wasm32")]
    if matches!(platform, Platform::Browser) && matches!(item.kind.as_str(), "Movie" | "Episode" | "Video")
        && crate::mesh::is_mesh(&session.token)
        && selection.audio.is_none() && selection.subtitle.is_none()
        && let Ok(raw) = video_track_preferences()
        && let Ok(preferences) = serde_json::from_str::<bluefin_contract::playback_preferences::TrackPreferences>(&raw)
        && preferences.valid()
    {
        request["BluefinTrackPreferences"] = json!(preferences);
    }
    // The server applies stream indices only for a named media source.
    if let Some(edition) = edition {
        request["MediaSourceId"] = json!(edition);
    } else if selection.audio.is_some() || selection.subtitle.is_some() {
        request["MediaSourceId"] = json!(item.id.simple().to_string());
    }
    if matches!(item.kind.as_str(), "Movie" | "Episode" | "Video") {
        // The server can preserve compatible video when only the audio
        // needs conversion. A measured relay budget still takes priority.
        let unrestricted = (!paired || direct) && budget >= 8_000_000;
        request["AllowVideoStreamCopy"] = json!(unrestricted);
        request["AllowAudioStreamCopy"] = json!(unrestricted);
    }
    let mut info = protocol::request(
        &session.base,
        &session.token,
        "POST",
        &format!("Items/{}/PlaybackInfo", item.id),
        &[],
        Some(request),
    )
    .await?;
    // Some servers list originals alongside the requested reduced stream.
    // Never let quality ranking lift a measured route or user ceiling.
    if matches!(item.kind.as_str(), "Movie" | "Episode" | "Video")
        && let Some(sources) = info.get_mut("MediaSources").and_then(Value::as_array_mut)
    {
        for source in sources.iter_mut().take(32) {
            if source["SupportsDirectPlay"] == true
                && source["Bitrate"].as_u64().or_else(|| source["BitRate"].as_u64()).is_some_and(|v| v > budget)
            {
                source["SupportsDirectPlay"] = json!(false);
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    let measured_edition = if matches!(platform, Platform::Browser) && matches!(item.kind.as_str(), "Movie" | "Episode" | "Video")
        && edition.is_none() && selection.audio.is_none() && selection.subtitle.is_none()
        && let Some(sources) = info["MediaSources"].as_array()
        && let Some(configs) = edition_probes(sources)
        && let Ok(result) = edition_capabilities(&configs.to_string()).await
        && let Some(modes) = result.as_string()
            .and_then(|s| serde_json::from_str::<Vec<Option<DecodeMode>>>(&s).ok())
    {
        measured_original(sources, &modes)
    } else { None };
    #[cfg(target_arch = "wasm32")]
    let edition = edition.or(measured_edition.as_deref());
    // A manual choice is scoped to this play. Only renegotiate a movie or
    // episode when the host actually needs a different audio mix or captions.
    #[cfg(target_arch = "wasm32")]
    if matches!(platform, Platform::Browser) && matches!(item.kind.as_str(), "Movie" | "Episode" | "Video")
        && selection.audio.is_none() && selection.subtitle.is_none()
        && let Some(sources) = info["MediaSources"].as_array().filter(|s| s.len() <= 32)
        && info["BluefinReadOnly"] != true
        && let Some(source) = edition_sources(sources, edition)
            .and_then(|sources| preferred_source(sources, &item, selection))
        && source["LiveStreamId"].is_null()
        && let Some(streams) = source["MediaStreams"].as_array().filter(|t| t.len() <= 256)
    {
        let tracks = streams.iter().map(|t| json!({
            "Language":t["Language"], "Index":t["Index"], "Type":t["Type"],
            "DisplayTitle":t["DisplayTitle"], "IsDefault":t["IsDefault"], "IsForced":t["IsForced"],
            "IsOriginal":t["IsOriginal"]
        })).collect::<Vec<_>>();
        let descriptor = json!({"tracks":tracks, "direct":source["SupportsDirectPlay"]==true,
            "audio":source["DefaultAudioStreamIndex"],"subtitle":source["DefaultSubtitleStreamIndex"]});
        if let Ok(raw) = preferred_video_streams(&descriptor.to_string())
            && let Ok(choice) = serde_json::from_str::<Value>(&raw)
            && let Some(subtitle) = choice["subtitle"].as_i64().filter(|i|(-1..=1024).contains(i))
        {
            let audio = choice["audio"].as_i64().filter(|i|(0..=1024).contains(i));
            let valid = |kind:&str,i:i64| streams.iter().any(|t|t["Type"]==kind && t["Index"]==i);
            if audio.is_none_or(|i|valid("Audio",i)) && (subtitle == -1 || valid("Subtitle",subtitle)) {
                release_info(session, &info).await?;
                let chosen = Selection { audio:audio.map(|i|i as i32),subtitle:Some(subtitle as i32),..selection };
                let source_id = id(source, "Id")?;
                return Box::pin(negotiate_edition(session, item, chosen, platform, Some(&source_id))).await;
            }
        }
    }
    match plan_edition(session, item, selection, &info, edition) {
        Ok(plan) => {
            // AutoOpenLiveStream may prepare more than one source. Release only
            // unselected live resources, retaining the chosen transcode session.
            let mut failures = Vec::new();
            for source in info["MediaSources"]
                .as_array()
                .into_iter()
                .flatten()
                .take(32)
            {
                if source["LiveStreamId"].as_str() != plan.live_stream.as_deref()
                    && let Some(live) = source["LiveStreamId"].as_str()
                    && let Err(e) = close_live(session, live).await
                {
                    failures.push(e);
                }
            }
            if !failures.is_empty() {
                let _ = release(session, &plan).await;
                return Err("Unselected live-source cleanup was not acknowledged".into());
            }
            Ok(plan)
        }
        Err(error) => {
            let result = release_info(session, &info).await;
            Err(if result.is_ok() {
                error
            } else {
                format!("{error}; prepared playback cleanup was not acknowledged")
            })
        }
    }
}
fn playback_source(sources: &[Value], allow_local: bool) -> Result<(&Value, bool)> {
    if let Some(source) = sources.iter().find(|s| {
        s["SupportsDirectPlay"] == true || s["TranscodingUrl"].is_string()
    }) {
        return Ok((source, false));
    }
    if allow_local && let Some(source) = sources.iter().find(|s| {
        s["LiveStreamId"].is_null() && s["TranscodingUrl"].is_null()
            && s["RequiresOpening"] != true && s["IsInfiniteStream"] != true
            && matches!(s["Protocol"].as_str(), None | Some("File" | "file"))
            && s["Container"].as_str().is_some_and(|v| !v.is_empty())
    }) {
        return Ok((source, true));
    }
    Err("No negotiated playable source".into())
}

#[cfg(any(test, target_arch = "wasm32"))]
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum DecodeMode { Strained, Smooth, Efficient }

#[cfg(any(test, target_arch = "wasm32"))]
fn frame_rate(video: &Value) -> Option<f64> {
    ["ReferenceFrameRate", "AverageFrameRate", "RealFrameRate"].iter()
        .filter_map(|key| video[*key].as_f64()).find(|fps| *fps > 0.0 && *fps < 1000.0)
}

// Codec strings describe representative decoder levels, never a change to
// the media. The original file and all dynamic metadata stay in the video tag.
#[cfg(any(test, target_arch = "wasm32"))]
fn edition_probe(source: &Value) -> Option<Value> {
    if !direct_edition(source) { return None; }
    let video = source["MediaStreams"].as_array()?.iter()
        .find(|s| s["Type"] == "Video" && s["IsImage"] != true)?;
    let (width, height) = (video["Width"].as_u64()?, video["Height"].as_u64()?);
    let fps = frame_rate(video)?;
    let bitrate = [ &video["BitRate"], &video["Bitrate"], &source["Bitrate"], &source["BitRate"] ]
        .into_iter().filter_map(Value::as_u64).find(|n| (1..=u32::MAX as u64).contains(n))?;
    if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) { return None; }
    let mut probe = json!({"width":width,"height":height,"bitrate":bitrate,"framerate":fps});
    let range = video["VideoRangeType"].as_str().unwrap_or("");
    let hdr = match range {
        "HLG" | "DOVIWithHLG" => Some("hlg"),
        "HDR10" | "HDR10Plus" | "DOVI" | "DOVIWithHDR10" | "DOVIWithHDR10Plus" => Some("pq"),
        _ => None,
    };
    if let Some(transfer) = hdr {
        probe["transferFunction"] = json!(transfer);
        probe["colorGamut"] = json!("rec2020");
    }
    let ten = hdr.is_some() || video["BitDepth"].as_u64() == Some(10);
    let load = (width * height) as f64 * fps;
    let level = if load <= 3840.0 * 2160.0 * 30.0 { 0 }
        else if load <= 3840.0 * 2160.0 * 60.0 { 1 } else { 2 };
    let codec = match video["Codec"].as_str()? {
        "hevc" if range == "DOVI" => *["dvh1.05.07","dvh1.05.09"].get(level)?,
        "hevc" if ten => ["hvc1.2.4.L150.B0","hvc1.2.4.L153.B0","hvc1.2.4.L156.B0"][level],
        "hevc" => ["hvc1.1.6.L150.B0","hvc1.1.6.L153.B0","hvc1.1.6.L156.B0"][level],
        "av1" if ten => ["av01.0.12M.10","av01.0.13M.10","av01.0.14M.10"][level],
        "av1" => ["av01.0.12M.08","av01.0.13M.08","av01.0.14M.08"][level],
        "vp9" if ten => ["vp09.02.50.10","vp09.02.51.10","vp09.02.52.10"][level],
        "vp9" => ["vp09.00.50.08","vp09.00.51.08","vp09.00.52.08"][level],
        "h264" if !ten => ["avc1.640033","avc1.640034","avc1.64003C"][level],
        _ => return None,
    };
    let container = if source["Container"] == "webm" { "webm" } else { "mp4" };
    probe["contentType"] = json!(format!("video/{container}; codecs=\"{codec}\""));
    Some(probe)
}

#[cfg(any(test, target_arch = "wasm32"))]
fn edition_probes(sources: &[Value]) -> Option<Value> {
    if !(2..=32).contains(&sources.len()) { return None; }
    let configs = sources.iter().map(edition_probe).collect::<Vec<_>>();
    (configs.iter().flatten().count() >= 2).then(|| json!(configs))
}

#[cfg(any(test, target_arch = "wasm32"))]
fn measured_original(sources: &[Value], modes: &[Option<DecodeMode>]) -> Option<String> {
    if modes.len() != sources.len() || !modes.iter().enumerate().any(|(i, mode)|
        matches!(mode, Some(DecodeMode::Smooth | DecodeMode::Efficient)) && direct_edition(&sources[i]))
    {
        return None;
    }
    let best = sources.iter().enumerate().rev().filter(|(_, s)| direct_edition(s))
        .max_by_key(|(i, s)| {
            let (pixels, hdr, channels, rate) = video_rank(s);
            let fps = s["MediaStreams"].as_array().and_then(|tracks| tracks.iter()
                .find(|t| t["Type"] == "Video" && t["IsImage"] != true)).and_then(frame_rate);
            let smooth = matches!(modes[*i], Some(DecodeMode::Smooth | DecodeMode::Efficient));
            (modes[*i] != Some(DecodeMode::Strained), pixels, hdr,
                if smooth { (fps.unwrap_or_default() * 1000.0) as u64 } else { 0 },
                channels, modes[*i] == Some(DecodeMode::Efficient), rate)
        }).map(|(_, source)| source)?;
    let selected = id(best, "Id").ok()?;
    // Keep the full response for resource cleanup. Ambiguous identifiers
    // cannot be used to bind a decoder result to a particular edition.
    (sources.iter().filter(|s| s["Id"].as_str()
        .is_some_and(|id| id.eq_ignore_ascii_case(&selected))).count() == 1).then_some(selected)
}

fn direct_edition(s: &Value) -> bool {
    s["SupportsDirectPlay"] == true && s["LiveStreamId"].is_null() && id(s, "Id").is_ok()
        && s["MediaStreams"].as_array().is_none_or(|v| v.len() <= 256)
}

// Compare only editions the server already approved for direct play. Keep
// the original order on ties and never infer audio quality from commentary.
fn video_rank(source: &Value) -> (u64, bool, u64, u64) {
    let tracks = source["MediaStreams"].as_array().map(Vec::as_slice).unwrap_or_default();
    let Some(video) = tracks.iter().find(|s| s["Type"] == "Video" && s["IsImage"] != true)
        else { return Default::default() };
    let pixels = video["Width"].as_u64().unwrap_or(0).min(8192)
        * video["Height"].as_u64().unwrap_or(0).min(4320);
    let hdr = matches!(video["VideoRangeType"].as_str(),
        Some("HDR10" | "HDR10Plus" | "HLG" | "DOVI" | "DOVIWithHDR10" | "DOVIWithHLG" | "DOVIWithHDR10Plus"));
    let channels = tracks.iter().find(|s| s["Type"] == "Audio" &&
        (s["IsDefault"] == true || source["DefaultAudioStreamIndex"].is_number()
            && s["Index"] == source["DefaultAudioStreamIndex"]))
        .and_then(|a| a["Channels"].as_u64()).unwrap_or(0).min(8);
    let rate = source["Bitrate"].as_u64().or_else(|| source["BitRate"].as_u64()).unwrap_or(0);
    (pixels, hdr, channels, rate)
}

// Keep explicit tracks on their negotiated edition, and live sources in
// server order. Use the same choice for track preferences and for playback.
fn preferred_source<'a>(sources: &'a [Value], item: &Item, selection: Selection) -> Option<&'a Value> {
    let force = selection.audio.is_some() || selection.subtitle.is_some_and(|n| n >= 0);
    if selection.audio.is_none() && selection.subtitle.is_none()
        && matches!(item.kind.as_str(), "Movie" | "Episode" | "Video")
        && let Some(original) = sources.iter().rev().filter(|s| direct_edition(s))
            .max_by_key(|s| video_rank(s))
    {
        return Some(original);
    }
    sources.iter().find(|s| (!force && s["SupportsDirectPlay"] == true) || s["TranscodingUrl"].is_string())
}

// Some compatible servers return every edition even when one was named.
// Never apply another edition's stream numbers to the first response row.
fn edition_sources<'a>(sources: &'a [Value], edition: Option<&str>) -> Option<&'a [Value]> {
    let Some(edition) = edition else { return Some(sources) };
    sources.iter()
        .find(|source| source["Id"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(edition)))
        .map(std::slice::from_ref)
}

pub fn plan(session: &Session, item: Item, selection: Selection, info: &Value) -> Result<Plan> {
    plan_edition(session, item, selection, info, None)
}

fn plan_edition(
    session: &Session,
    item: Item,
    selection: Selection,
    info: &Value,
    edition: Option<&str>,
) -> Result<Plan> {
    if info.get("ErrorCode").is_some_and(|v| !v.is_null()) {
        return Err("Server could not prepare playback".into());
    }
    let play_session = id(info, "PlaySessionId")?;
    let sources = info["MediaSources"]
        .as_array()
        .filter(|s| s.len() <= 32)
        .ok_or("Missing or excessive media sources")?;
    let sources = edition_sources(sources, edition).ok_or("Selected edition is no longer available")?;
    // A read grant can lack a server-side conversion target. Fetch only the
    // negotiated item's static bytes. Never use a server-supplied file path.
    let eligible = crate::mesh::is_mesh(&session.token) && item.kind != "TvChannel";
    let (source, local) = match preferred_source(sources, &item, selection) {
        Some(source) => (source, false),
        None => playback_source(sources, eligible)?,
    };
    let media_source = id(source, "Id")?;
    let mut item = item;
    // A tile can omit duration or refer to a different edition. The selected
    // source is authoritative for the fixed-segment VOD timeline.
    if let Some(ticks) = source["RunTimeTicks"].as_u64().filter(|n| *n > 0) {
        item.run_time_ticks = Some(ticks);
    }
    let live_stream = source["LiveStreamId"].as_str().map(str::to_owned);
    let live = item.kind == "TvChannel" || live_stream.is_some();
    let family = if item.kind == "Audio" {
        "Audio"
    } else {
        "Videos"
    };
    let mut prefix = format!("{}{family}/{}/", session.base.path(), item.id.simple());
    let force = selection.audio.is_some() || selection.subtitle.is_some_and(|s| s >= 0);
    let (url, method) = if local || (!live && !force && source["SupportsDirectPlay"] == true) {
        let mut url = session
            .base
            .join(&format!(
                "{}/{}/stream",
                if item.kind == "Audio" {
                    "Audio"
                } else {
                    "Videos"
                },
                item.id.simple()
            ))
            .map_err(|_| "Invalid stream URL")?;
        url.query_pairs_mut()
            .append_pair("Static", "true")
            .append_pair("MediaSourceId", &media_source)
            .append_pair("PlaySessionId", &play_session);
        (url, if local { PlaybackMethod::LocalPlayback } else if info["BluefinReadOnly"] == true { PlaybackMethod::ReadOnly } else { PlaybackMethod::DirectPlay })
    } else {
        let raw = source["TranscodingUrl"]
            .as_str()
            .ok_or("Server did not provide a stream for this track/live selection")?;
        // Bluefin's StreamInfo emits a hyphenated UUID. Other compatible
        // servers emit compact UUIDs. Pin the exact negotiated directory
        // throughout the playlist, deriving both candidates from this item.
        let url = pinned_url(&session.base, &prefix, raw).or_else(|_| {
            prefix = format!("{}{family}/{}/", session.base.path(), item.id);
            pinned_url(&session.base, &prefix, raw)
        })?;
        (url, PlaybackMethod::Transcode)
    };
    #[cfg(target_arch = "wasm32")]
    let selection = if method == PlaybackMethod::Transcode && selection.subtitle.is_none() {
        Selection {subtitle:source["DefaultSubtitleStreamIndex"].as_i64()
            .filter(|i|(-1..=1024).contains(i)).map(|i|i as i32), ..selection}
    } else {selection};
    let hls = url.path().ends_with(".m3u8");
    let offset = timeline_offset(&url, hls, method, item.kind == "Audio")?;
    // Check before allocating track strings. Deserialize from the borrowed
    // array rather than cloning the complete, possibly nested response tree.
    let mut tracks = match source.get("MediaStreams") {
        None => Vec::new(),
        Some(Value::Array(list)) if list.len() > 256 => return Err("Too many media streams".into()),
        Some(raw) => Vec::<Track>::deserialize(raw).map_err(|_| "Invalid stream list")?,
    };
    if let Some(index) = source["DefaultAudioStreamIndex"]
        .as_i64()
        .filter(|i| *i >= 0)
    {
        for track in tracks.iter_mut().filter(|t| t.kind == "Audio") {
            track.is_default = Some(i64::from(track.index) == index);
        }
    }
    // For a converted movie the server may have selected a dub even when
    // the client sent no explicit index. Preserve it across caption changes.
    let mut selection = selection;
    if method == PlaybackMethod::Transcode && !live && item.kind != "Audio"
        && selection.audio.is_none()
    {
        selection.audio = tracks.iter()
            .find(|t| t.kind == "Audio" && t.is_default == Some(true) && (0..=1024).contains(&t.index))
            .map(|t| t.index);
    }
    for (kind, selected) in [("Audio", selection.audio), ("Subtitle", selection.subtitle)] {
        if let Some(index) = selected
            && index >= 0
            && !tracks.iter().any(|s| s.kind == kind && s.index == index)
        {
            return Err("Selected stream was absent from negotiated source".into());
        }
    }
    Ok(Plan {
        sing: None,
        item,
        url,
        prefix,
        play_session,
        media_source,
        live_stream,
        method,
        hls,
        live,
        offset,
        selection,
        tracks,
    })
}
/// HLS manifests enumerate the complete source timeline even when their
/// initial encoder job starts at a resume segment. Progressive audio is a
/// cropped stream and starts its browser clock at zero.
fn timeline_offset(url: &Url, hls: bool, method: PlaybackMethod, audio: bool) -> Result<f64> {
    if hls || method != PlaybackMethod::Transcode || !audio {
        return Ok(0.0);
    }
    let mut values = url
        .query_pairs()
        .filter(|(key, _)| key.eq_ignore_ascii_case("StartTimeTicks"));
    let value = values.next().map(|(_, value)| value.into_owned());
    if values.next().is_some() {
        return Err("Ambiguous audio stream offset".into());
    }
    value
        .map(|value| {
            value
                .parse::<u64>()
                .ok()
                .filter(|ticks| *ticks <= 9_007_199_254_740_991)
                .map(|ticks| ticks as f64 / 10_000_000.0)
                .ok_or_else(|| "Invalid audio stream offset".to_owned())
        })
        .transpose()
        .map(|value| value.unwrap_or(0.0))
}
pub async fn report(
    session: &Session,
    plan: &Plan,
    phase: &str,
    position: f64,
    paused: bool,
) -> Result<()> {
    // A downstream play must not change the original account's watch history.
    if !plan.method.reports_to_server() {
        return Ok(());
    }
    let path = match phase {
        "started" => "Sessions/Playing",
        "progress" => "Sessions/Playing/Progress",
        "stopped" => "Sessions/Playing/Stopped",
        _ => return Err("Invalid playback event".into()),
    };
    protocol::request(&session.base,&session.token,"POST",path,&[],Some(json!({"ItemId":plan.item.id,"MediaSourceId":plan.media_source,"PlaySessionId":plan.play_session,"PositionTicks":ticks(position),"IsPaused":paused,"CanSeek":!plan.live,"PlayMethod":plan.method,"AudioStreamIndex":plan.selection.audio,"SubtitleStreamIndex":plan.selection.subtitle}))).await.map(|_|())
}
async fn close_live(session: &Session, live: &str) -> Result<()> {
    protocol::request(
        &session.base,
        &session.token,
        "POST",
        "LiveStreams/Close",
        &[("liveStreamId", live.into())],
        None,
    )
    .await
    .map(|_| ())
}
fn mix_paths(response: &Value) -> Result<(String, String)> {
    let grant = response["releaseUrl"]
        .as_str()
        .and_then(|url| url.strip_prefix("/Bluefin/TV/v1/leases/"))
        .filter(|g| {
            g.len() == 64
                && g.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or("Invalid audio release route")?;
    let path = format!("Bluefin/TV/v1/media/{grant}/0");
    if response["version"] != 1 || response["mediaUrl"] != format!("/{path}") {
        return Err("Invalid audio stream route".into());
    }
    Ok((path, format!("Bluefin/TV/v1/leases/{grant}")))
}

/// Prepare the complete song so a backward lyric seek can cross the switch point.
pub async fn vocal_mix(session: &Session, playing: &Plan, level: u8) -> Result<Plan> {
    if playing.live || playing.item.kind != "Audio" || level > 100 {
        return Err("Select a song in your library".into());
    }
    let source = playing
        .media_source
        .parse::<uuid::Uuid>()
        .ok()
        .filter(|id| !id.is_nil())
        .ok_or("Missing audio source")?;
    let body = json!({"version":1,"itemId":playing.item.id.simple().to_string(),
        "playback":{"kind":"audio","maxBitrate":320000,"startTicks":0,"leadVocal":level,
            "mediaSourceId":source.simple().to_string()}});
    let response = protocol::request(
        &session.base,
        &session.token,
        "POST",
        "Bluefin/TV/v1/leases",
        &[],
        Some(body),
    )
    .await?;
    let (path, retire) = mix_paths(&response)?;
    // The single-stream endpoint may select a different edition from native
    // PlaybackInfo. Retire that lease before it can replace the playing source.
    if !same_sing_source(&response, &playing.media_source) {
        let _ =
            protocol::request(&session.base, &session.token, "DELETE", &retire, &[], None).await;
        return Err("This mix does not match the playing version".into());
    }
    let play = id(&response, "playSessionId");
    let url = protocol::api_url(&session.base, &path, &[]);
    let (Ok(play_session), Ok(url)) = (play, url) else {
        let _ =
            protocol::request(&session.base, &session.token, "DELETE", &retire, &[], None).await;
        return Err("Invalid audio session".into());
    };
    let mut plan = playing.clone();
    plan.sing = Some((level, retire));
    plan.play_session = play_session;
    // The media worker accepts only directory scopes. Limit it to this
    // single validated lease and keep the release path out of its plan.
    #[cfg(target_arch = "wasm32")]
    {
        plan.prefix = url.path().trim_end_matches('0').to_owned();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        plan.prefix = url.path().to_owned();
    }
    plan.url = url;
    plan.method = PlaybackMethod::Transcode;
    plan.offset = 0.;
    plan.hls = false;
    plan.tracks.clear();
    plan.selection.audio = None;
    plan.selection.subtitle = None;
    Ok(plan)
}

fn same_sing_source(response: &Value, source: &str) -> bool {
    source.parse::<uuid::Uuid>().ok().is_some_and(|source| {
        response["mediaSourceId"]
            .as_str()
            .and_then(|v| v.parse::<uuid::Uuid>().ok())
            == Some(source)
    })
}

pub async fn release(session: &Session, plan: &Plan) -> Result<()> {
    if let Some((_, path)) = &plan.sing {
        return protocol::request(&session.base, &session.token, "DELETE", path, &[], None)
            .await
            .map(|_| ());
    }
    let mut errors = Vec::new();
    if let Some(live) = &plan.live_stream
        && let Err(e) = close_live(session, live).await
    {
        errors.push(e);
    }
    if plan.method == PlaybackMethod::Transcode
        && let Err(e) = protocol::request(
            &session.base,
            &session.token,
            "DELETE",
            "Videos/ActiveEncodings",
            &[
                ("deviceId", protocol::device_id()),
                ("playSessionId", plan.play_session.clone()),
            ],
            None,
        )
        .await
    {
        errors.push(e);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err("Playback resource release was not acknowledged".into())
    }
}
async fn release_info(session: &Session, info: &Value) -> Result<()> {
    let mut failed = false;
    for source in info["MediaSources"]
        .as_array()
        .into_iter()
        .flatten()
        .take(32)
    {
        if let Some(live) = source["LiveStreamId"].as_str() {
            failed |= close_live(session, live).await.is_err();
        }
    }
    if let Some(play) = info["PlaySessionId"].as_str() {
        failed |= protocol::request(
            &session.base,
            &session.token,
            "DELETE",
            "Videos/ActiveEncodings",
            &[
                ("deviceId", protocol::device_id()),
                ("playSessionId", play.into()),
            ],
            None,
        )
        .await
        .is_err();
    }
    if failed {
        Err("Prepared playback release not acknowledged".into())
    } else {
        Ok(())
    }
}
/// A play run owns one order of queue indices, including duplicates. Repeat
/// Off exhausts it; Repeat All creates a fresh cycle. No account state is saved.
#[derive(Clone)]
pub struct QueueRun {
    pub state: QueueState,
    order: Vec<usize>,
    position: usize,
}
fn shuffle(order: &mut [usize], mut seed: u64) {
    if seed == 0 {
        seed = 0x9e3779b97f4a7c15;
    }
    for i in (1..order.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        order.swap(i, seed as usize % (i + 1));
    }
}
impl QueueRun {
    pub fn new(state: QueueState, current: usize, seed: u64) -> Option<Self> {
        if !state.is_valid() || current >= state.item_ids.len() {
            return None;
        }
        let mut order: Vec<_> = (0..state.item_ids.len()).collect();
        let position = if state.shuffle {
            order.retain(|n| *n != current);
            shuffle(&mut order, seed);
            order.insert(0, current);
            0
        } else {
            current
        };
        Some(Self {
            state,
            order,
            position,
        })
    }
    pub fn current(&self) -> usize {
        self.order[self.position]
    }
    pub fn advance(&mut self, seed: u64) -> Option<usize> {
        if self.state.repeat == RepeatMode::One {
            return Some(self.current());
        }
        if self.position + 1 < self.order.len() {
            self.position += 1;
            return Some(self.current());
        }
        if self.state.repeat != RepeatMode::All {
            return None;
        }
        let previous = self.current();
        self.order = (0..self.state.item_ids.len()).collect();
        if self.state.shuffle {
            shuffle(&mut self.order, seed);
            if self.order.len() > 1 && self.order[0] == previous {
                self.order.swap(0, 1);
            }
        }
        self.position = 0;
        Some(self.current())
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn positions_fit_the_signed_server_clock() {
        assert_eq!(super::ticks(123.25), 1_232_500_000);
        for invalid in [-1., f64::NEG_INFINITY, f64::INFINITY, f64::NAN] {
            assert_eq!(super::ticks(invalid), 0);
        }
        for huge in [1e12, f64::MAX] {
            assert_eq!(super::ticks(huge), i64::MAX as u64);
        }
    }

    use super::*;
    #[test]
    fn local_playback_requires_a_paired_file_and_prefers_negotiated_sources() {
        let file = json!({"Container":"mkv","Protocol":"File","SupportsDirectPlay":false});
        assert!(playback_source(std::slice::from_ref(&file), true).unwrap().1);
        assert!(playback_source(std::slice::from_ref(&file), false).is_err());
        for field in [json!({"Protocol":"Http"}), json!({"LiveStreamId":"tuner"}),
            json!({"RequiresOpening":true}), json!({"IsInfiniteStream":true})] {
            let mut excluded = file.clone();
            excluded.as_object_mut().unwrap().extend(field.as_object().unwrap().clone());
            assert!(playback_source(&[excluded], true).is_err());
        }
        for available in [json!({"SupportsDirectPlay":true}), json!({"TranscodingUrl":"/playlist"})] {
            assert!(!playback_source(&[file.clone(), available], true).unwrap().1);
        }
    }

    #[test]
    fn video_ranges_require_the_matching_probe_and_keep_relay_limits() {
        let mut device = json!({"MaxStreamingBitrate":750000,
            "CodecProfiles":range_profiles(&json!({"hevcPq":true}), false)});
        paired_profile(&mut device, false, Some(10_000_000), MediaPath::Relay);
        assert_eq!(device["MaxStreamingBitrate"], 750000);
        let ranges = &device["CodecProfiles"][0]["Conditions"][0]["Value"];
        assert!(ranges.as_str().unwrap().split('|').any(|v| v == "HDR10"));
        assert!(!ranges.as_str().unwrap().split('|').any(|v| matches!(v, "DOVI" | "HLG")));
        assert_eq!(device["CodecProfiles"][1]["Conditions"][0]["Value"], "SDR|Unknown");
        assert_eq!(device["CodecProfiles"][4]["Conditions"][0]["Value"], "720");
        let dv = range_profiles(&json!({"dolbyVision5":true}), false);
        assert_eq!(dv[0]["Conditions"][0]["Value"], "SDR|Unknown|DOVI");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_audio_formats_follow_installed_decoders() {
        let known = ["aac", "eac3", "truehd"].map(str::to_owned).into_iter().collect();
        assert_eq!(native_codecs(Some(&known), "aac,ac3,eac3", "dts,truehd"), "aac,eac3,truehd");
        assert_eq!(native_codecs(None, "aac", "truehd"), "aac");
    }

    #[test]
    fn rank_direct_editions_without_replacing_selected_tracks_or_live_sources() {
        let source = |id, width, hdr| json!({"Id":id,"SupportsDirectPlay":true,"TranscodingUrl":"chosen",
            "MediaStreams":[{"Type":"Video","Width":width,"Height":1080,"VideoRangeType":hdr}]});
        let sources = [source("first",1280,"SDR"),source("second",1920,"SDR"),source("third",1920,"HDR10")];
        let item = Item {kind:"Movie".into(), ..Default::default()};
        assert_eq!(preferred_source(&sources,&item,Selection::default()).unwrap()["Id"],"third");
        let chosen = Selection {subtitle:Some(-1),..Default::default()};
        assert_eq!(preferred_source(&sources,&item,chosen).unwrap()["Id"],"first");
        let live = Item {kind:"TvChannel".into(),..Default::default()};
        assert_eq!(preferred_source(&sources,&live,Selection::default()).unwrap()["Id"],"first");
    }

    #[test]
    fn browser_measures_only_authorized_originals_at_the_source_cadence() {
        use DecodeMode::*;
        let original = |id, rate, hdr, bitrate| json!({"Id":id, "Bitrate":bitrate,
            "SupportsDirectPlay":true, "Container":"mp4",
            "MediaStreams":[{"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,
                "VideoRangeType":hdr, "ReferenceFrameRate":rate}]});
        let mut sources = [
            original("cinema", 23.976, "HDR10", 72_000_000),
            original("sport", 119.88, "HLG", 64_000_000),
            original("vision", 59.94, "DOVI", 80_000_000),
        ];
        let probes = edition_probes(&sources).unwrap();
        assert_eq!(probes[0]["transferFunction"], "pq");
        assert_eq!(probes[1]["framerate"], 119.88);
        assert_eq!(probes[1]["transferFunction"], "hlg");
        assert_eq!(probes[1]["bitrate"], 64_000_000);
        assert_eq!(probes[2]["contentType"], "video/mp4; codecs=\"dvh1.05.09\"");
        assert!(!probes.to_string().contains("cinema"));
        let modes = [Some(Efficient), Some(Efficient), Some(Smooth)];
        assert_eq!(measured_original(&sources, &modes).as_deref(), Some("sport"));
        let slow = [Some(Efficient), Some(Strained), Some(Efficient)];
        assert_eq!(measured_original(&sources, &slow).as_deref(), Some("vision"));
        assert!(measured_original(&sources, &[None; 3]).is_none());
        assert!(measured_original(&sources, &modes[..2]).is_none());
        assert!(edition_probes(&sources[..1]).is_none());
        sources[1]["SupportsDirectPlay"] = json!(false);
        assert!(edition_probes(&sources).unwrap()[1].is_null());
        assert_eq!(measured_original(&sources, &modes).as_deref(), Some("vision"));
        sources[1]["Id"] = json!("VISION");
        assert!(measured_original(&sources, &modes).is_none());
        sources[2]["LiveStreamId"] = json!("live");
        assert!(edition_probes(&sources).is_none());
    }

    #[test]
    fn paired_video_preserves_uhd_headroom_only_on_a_fast_direct_channel() {
        for (path, sample, ceiling, expected) in [
            (MediaPath::Relay, None, 120_000_000, 4_000_000),
            (MediaPath::Relay, Some(250_000_000), 120_000_000, 40_000_000),
            (MediaPath::DirectVideo, None, 120_000_000, 40_000_000),
            (MediaPath::DirectVideo, Some(250_000_000), 120_000_000, 120_000_000),
            (MediaPath::DirectVideo, Some(150_000_000), 120_000_000, 90_000_000),
            (MediaPath::DirectVideo, Some(8_000_000), 120_000_000, 4_800_000),
            (MediaPath::DirectVideo, Some(u64::MAX), 390_000, 390_000),
        ] {
            let mut profile = json!({"MaxStreamingBitrate":ceiling,
                "CodecProfiles":range_profiles(&json!({"hevcPq":true, "dolbyVision5":true}), false)});
            let hdr = profile["CodecProfiles"][0].clone();
            paired_profile(&mut profile, false, sample, path);
            assert_eq!(profile["MaxStreamingBitrate"], expected);
            assert_eq!(profile["CodecProfiles"][0], hdr);
        }
    }

    #[test]
    fn paired_music_preserves_native_audio_on_cold_routes_and_respects_measured_limits() {
        for (rate, limit, expected) in [
            (None, 40_000_000, 4_000_000),
            (None, 192_000, 192_000),
            (Some(250_000), 40_000_000, 150_000),
            (Some(20_000_000), 40_000_000, 12_000_000),
        ] {
            let direct = json!([{"Container":"flac","Type":"Audio","AudioCodec":"flac"}]);
            let mut device = json!({"DirectPlayProfiles":direct,"MaxStreamingBitrate":limit});
            paired_profile(&mut device, true, rate, MediaPath::Relay);
            assert_eq!(device["MaxStreamingBitrate"], expected);
            assert_eq!(device["DirectPlayProfiles"], direct);
            assert_eq!(device["TranscodingProfiles"][0]["AudioCodec"], "mp3");
        }
    }

    #[test]
    fn an_unknown_route_is_distinct_from_a_measured_slow_route() {
        assert_eq!(relay_budget(None), 4_000_000);
        assert_eq!(relay_budget(Some(250_000)), 150_000);
        assert_eq!(relay_budget(Some(20_000_000)), 12_000_000);
        assert_eq!(relay_budget(Some(u64::MAX)), 40_000_000);
    }

    #[test]
    fn prefer_native_video_without_overriding_a_track_or_a_live_order() {
        let mut item = Item {kind:"Episode".into(), ..Default::default()};
        let sources = [json!({"Id":"edition", "TranscodingUrl":"/converted"}), json!({"Id":"native","SupportsDirectPlay":true})];
        assert_eq!(preferred_source(&sources,&item,Selection::default()).unwrap()["Id"],"native");
        let with_track = Selection { audio:Some(2),..Default::default() };
        assert_eq!(preferred_source(&sources,&item,with_track).unwrap()["Id"],"edition");
        item.kind="TvChannel".into();
        assert_eq!(preferred_source(&sources,&item,Selection::default()).unwrap()["Id"],"edition");
    }
    #[test]
    fn negotiated_transcodes_pin_both_server_uuid_spellings_to_one_item() {
        let id = uuid::Uuid::from_u128(42);
        let session = Session {
            base: Url::parse("https://example.test/root/").unwrap(),
            token: String::new(),
            user: uuid::Uuid::nil(),
        };
        for (kind, path) in [("Episode", "videos"), ("Audio", "audio")] {
            let prepare = |raw: &str| {
                let info = json!({"PlaySessionId":"play","MediaSources":[{
                    "Id":"test","SupportsDirectPlay":false,"TranscodingUrl":raw
                }]});
                plan(
                    &session,
                    Item {
                        id,
                        kind: kind.into(),
                        ..Default::default()
                    },
                    Selection {
                        position: 213.,
                        ..Default::default()
                    },
                    &info,
                )
            };
            for spelling in [id.to_string(), id.simple().to_string()] {
                let url = format!(
                    "/root/{path}/{spelling}/master.m3u8?api_key=discard&StartTimeTicks=2130000000"
                );
                let p = prepare(&url).unwrap();
                assert!(
                    p.hls
                        && p.url
                            .path()
                            .to_lowercase()
                            .starts_with(&p.prefix.to_lowercase())
                );
                assert_eq!(p.url.query(), Some("StartTimeTicks=2130000000"));
                assert_eq!(p.selection.position - p.offset, 213.);
            }
            for url in [
                format!("/root/{path}/{}/master.m3u8", uuid::Uuid::from_u128(43)),
                format!("https://elsewhere.test/root/{path}/{id}/master.m3u8"),
                format!("/root/{path}/{id}1/master.m3u8"),
                format!("/root/{path}/{id}/../other/stream"),
                format!("/root/{path}/{id}/%2fother"),
            ] {
                assert!(prepare(&url).is_err());
            }
        }
    }
    #[test]
    fn negotiation_keeps_automatic_dub_when_captions_change() {
        let id = uuid::Uuid::from_u128(42);
        let session = Session {
            base: Url::parse("https://example.test/").unwrap(),
            token: String::new(),
            user: uuid::Uuid::nil(),
        };
        let item = Item { id, kind: "Movie".into(), ..Default::default() };
        let info = json!({"PlaySessionId":"play","MediaSources":[{
            "Id":"alternate","TranscodingUrl":format!("/Videos/{id}/master.m3u8"),
            "DefaultAudioStreamIndex":2, "DefaultSubtitleStreamIndex":-1,
            "MediaStreams":[{"Type":"Audio","Index":1,"IsDefault":true},
                {"Type":"Audio","Index":2},{"Type":"Subtitle","Index":3}]
        }]});
        let initial = plan(&session, item.clone(), Selection::default(), &info).unwrap();
        assert_eq!(initial.selection.audio, Some(2));
        let chosen = Selection {subtitle: Some(3), ..initial.selection};
        let mut reordered = info.clone();
        let mut other = info["MediaSources"][0].clone();
        other["Id"] = json!("other");
        other["DefaultAudioStreamIndex"] = json!(1);
        reordered["MediaSources"].as_array_mut().unwrap().insert(0, other);
        let source = Some(initial.media_source.as_str());
        let changed = plan_edition(&session, item.clone(), chosen, &reordered, source).unwrap();
        assert_eq!(changed.media_source, "alternate");
        assert_eq!(changed.selection.audio, Some(2));
        assert_eq!(changed.selection.subtitle, Some(3));
        reordered["MediaSources"].as_array_mut().unwrap().pop();
        assert!(plan_edition(&session, item, chosen, &reordered, source).is_err());
    }

    #[test]
    fn full_hls_and_progressive_audio_have_distinct_timelines() {
        let hls =
            Url::parse("https://example.test/Videos/id/master.m3u8?StartTimeTicks=18000000000")
                .unwrap();
        let mp3 = Url::parse("https://example.test/Audio/id/stream.mp3?StartTimeTicks=18000000000")
            .unwrap();
        assert_eq!(
            timeline_offset(&hls, true, PlaybackMethod::Transcode, false).unwrap(),
            0.0
        );
        assert_eq!(timeline_offset(&hls, true, PlaybackMethod::Transcode, true).unwrap(), 0.0);
        assert_eq!(
            timeline_offset(&mp3, false, PlaybackMethod::Transcode, true).unwrap(),
            1800.0
        );
        assert_eq!(
            timeline_offset(&mp3, false, PlaybackMethod::DirectPlay, true).unwrap(),
            0.0
        );
        let bad =
            Url::parse("https://example.test/Audio/id/stream.mp3?StartTimeTicks=bad").unwrap();
        assert!(timeline_offset(&bad, false, PlaybackMethod::Transcode, true).is_err());
    }
    #[test]
    fn url_pins_and_header_credentials() {
        let base = Url::parse("https://example.test/root/").unwrap();
        let prefix = "/root/Videos/abc/";
        let url = pinned_url(
            &base,
            prefix,
            "Videos/abc/master.m3u8?api_key=discard&AudioStreamIndex=1",
        )
        .unwrap();
        assert_eq!(url.query(), Some("AudioStreamIndex=1"));
        for raw in [
            "https://evil.test/root/Videos/abc/a.ts",
            "../Videos/abc/a.ts",
            "Videos/other/a.ts",
            "Videos/abc/%2fsecret",
        ] {
            assert!(pinned_url(&base, prefix, raw).is_err());
        }
        assert!(protocol::authorization("x\r\nInjected:yes").is_err());
        assert!(
            protocol::authorization("quote\"slash\\")
                .unwrap()
                .contains("Token=\"quote\\\"slash\\\\\"")
        );
    }
    #[test]
    fn queue_duplicates_eof_repeat_and_shuffle() {
        let mut q = QueueState {
            item_ids: vec![uuid::Uuid::from_u128(1); 3],
            ..Default::default()
        };
        let mut run = QueueRun::new(q.clone(), 0, 1).unwrap();
        assert_eq!(run.advance(2), Some(1));
        assert_eq!(run.advance(3), Some(2));
        assert_eq!(run.advance(4), None);
        q.repeat = RepeatMode::All;
        let mut run = QueueRun::new(q.clone(), 2, 1).unwrap();
        assert_eq!(run.advance(2), Some(0));
        q.repeat = RepeatMode::One;
        let mut run = QueueRun::new(q, 1, 1).unwrap();
        assert_eq!(run.advance(2), Some(1));
    }
    #[test]
    fn shuffle_repeat_off_is_finite() {
        let mut q = QueueState {
            item_ids: vec![uuid::Uuid::from_u128(1); 12],
            shuffle: true,
            ..Default::default()
        };
        for seed in 0..24 {
            let mut run = QueueRun::new(q.clone(), 4, seed).unwrap();
            let mut seen = std::collections::BTreeSet::from([run.current()]);
            while let Some(index) = run.advance(seed + 1) {
                assert!(
                    seen.insert(index),
                    "shuffled index repeated before exhaustion"
                );
            }
            assert_eq!(seen.len(), q.item_ids.len());
        }
        q.repeat = RepeatMode::All;
        let mut run = QueueRun::new(q, 0, 7).unwrap();
        for _ in 0..24 {
            assert!(run.advance(8).is_some());
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn native_sing_requires_one_matching_media_and_release_capability() {
    let grant = "a".repeat(64);
    let mut response = json!({"version":1,"mediaUrl":format!("/Bluefin/TV/v1/media/{grant}/0"),
        "releaseUrl":format!("/Bluefin/TV/v1/leases/{grant}")});
    assert!(mix_paths(&response).is_ok());
    for path in [
        "/Bluefin/TV/v1/media/b/0",
        "https://example.invalid/0",
        "/Audio/1/stream.mp3",
    ] {
        response["mediaUrl"] = json!(path);
        assert!(mix_paths(&response).is_err());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn native_sing_never_switches_to_another_or_unidentified_edition() {
    let source = "99999999-9999-4999-8999-999999999999";
    assert!(same_sing_source(
        &json!({"mediaSourceId":source.replace('-', "")}),
        source
    ));
    assert!(!same_sing_source(&json!({}), source));
    assert!(!same_sing_source(
        &json!({"mediaSourceId":uuid::Uuid::nil()}),
        source
    ));
    assert!(!same_sing_source(
        &json!({"mediaSourceId":"not-a-source"}),
        "not-a-source"
    ));
}
