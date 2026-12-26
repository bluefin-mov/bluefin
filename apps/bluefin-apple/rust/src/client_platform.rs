//! Host identity and conservative platform admission; never viewer authority.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Platform {
    Apple,
    Android,
}
impl Platform {
    pub fn read(v: &Value) -> Result<Self> {
        match v
            .get("clientPlatform")
            .filter(|v| !v.is_null())
            .and_then(Value::as_str)
        {
            None if v.get("clientPlatform").is_none_or(|v| v.is_null()) => Ok(Self::Apple),
            Some("apple") => Ok(Self::Apple),
            Some("android") => Ok(Self::Android),
            _ => Err(err("Unsupported client platform")),
        }
    }
    pub fn identity(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Apple => ("Bluefin Apple", "Apple", "bluefin-apple"),
            Self::Android => ("Bluefin Android", "Android", "bluefin-android"),
        }
    }
}

pub(super) enum VideoCapabilities {
    Apple(native_video::Capabilities),
    Android(AndroidCapabilities),
}
impl VideoCapabilities {
    pub fn read(v: &Value) -> Result<Self> {
        match Platform::read(v)? {
            Platform::Apple => native_video::Capabilities::read(v).map(Self::Apple),
            Platform::Android => AndroidCapabilities::read(v).map(Self::Android),
        }
    }
    pub fn accepts(&self, stream: &Value) -> bool {
        match self {
            Self::Apple(c) => c.accepts(stream),
            Self::Android(c) => c.accepts(stream),
        }
    }
    pub fn requires_probe(&self, stream: &Value) -> bool {
        match self {
            Self::Apple(c) => c.requires_probe(stream),
            Self::Android(_) => false,
        }
    }
    pub fn accepts_audio(&self, stream: &Value) -> bool {
        match self {
            Self::Apple(_) => matches!(stream["Codec"].as_str(), Some("aac" | "ac3" | "eac3")),
            Self::Android(c) => c.accepts_audio(stream),
        }
    }
    pub fn profile(&self) -> Value {
        match self {
            Self::Apple(c) => c.profile(),
            Self::Android(c) => c.profile(),
        }
    }
}

pub(super) struct AndroidCapabilities {
    mimes: Vec<String>,
    video: Vec<AndroidVideoProfile>,
    audio_outputs: Vec<AndroidAudioOutput>,
}
struct AndroidAudioOutput {
    codec: String,
    channels: u64,
    sample_rate: u64,
}
struct AndroidVideoProfile {
    codec: String,
    profile: String,
    width: u64,
    height: u64,
    fps: f64,
    level: u64,
    depth: u64,
    bitrate: u64,
    ranges: Vec<String>,
    dolby_profiles: Vec<u64>,
}
impl AndroidVideoProfile {
    fn read(v: &Value, mimes: &[String], display: &[String]) -> Result<Self> {
        let codec = text(v, "codec")?;
        let profile = text(v, "profile")?;
        let valid = match codec {
            "h264" => {
                mimes.iter().any(|m| m == "video/avc")
                    && matches!(profile, "baseline" | "main" | "high")
            }
            "hevc" => {
                mimes.iter().any(|m| m == "video/hevc") && matches!(profile, "main" | "main 10")
            }
            "av1" => mimes.iter().any(|m| m == "video/av01") && matches!(profile, "main" | "main 10"),
            _ => false,
        };
        let number = |key: &str, low, high| {
            v[key]
                .as_u64()
                .filter(|n| (low..=high).contains(n))
                .ok_or_else(|| err("Invalid Android video capability"))
        };
        let width = number("maximumWidth", 256, 3840)?;
        let height = number("maximumHeight", 144, 2160)?;
        let fps = v["maximumFrameRate"]
            .as_f64()
            .filter(|n| n.is_finite() && (1.0..=60.0).contains(n))
            .ok_or_else(|| err("Invalid Android frame rate"))?;
        let level = number("maximumLevel", 0, 186)?;
        let depth = number("bitDepth", 8, 10)?;
        let bitrate = number("maximumBitrate", 1, 2_000_000_000)?;
        if !valid
            || depth != if profile == "main 10" { 10 } else { 8 }
            || (codec == "h264" && !(10..=62).contains(&level))
            || (codec == "hevc" && !(30..=186).contains(&level))
            || (codec == "av1" && level != 0)
        {
            return Err(err("Unqualified Android video profile"));
        }
        let ranges = match v.get("videoRangeTypes") {
            None => vec!["SDR".to_owned()],
            Some(value) => value.as_array().filter(|v| !v.is_empty() && v.len() <= 9)
                .ok_or_else(|| err("Invalid Android dynamic ranges"))?.iter().map(|r| {
                    let r = r.as_str().ok_or_else(|| err("Invalid Android dynamic range"))?;
                    let display_range = if r.starts_with("DOVI") { "DOVI" } else { r };
                    if r != "SDR" && (depth != 10 || codec == "h264" || !display.iter().any(|d| d == display_range)) {
                        return Err(err("Android HDR needs both a matching decoder and active display"));
                    }
                    if !matches!(r, "SDR" | "HDR10" | "HLG" | "HDR10Plus" | "DOVI" | "DOVIWithHDR10" | "DOVIWithHLG" | "DOVIWithSDR" | "DOVIWithHDR10Plus") {
                        return Err(err("Unsupported Android dynamic range"));
                    }
                    Ok(r.to_owned())
                }).collect::<Result<Vec<_>>>()?,
        };
        let dolby_profiles = match v.get("dolbyVisionProfiles") {
            None => Vec::new(),
            Some(value) => value.as_array().filter(|v| v.len() <= 2).ok_or_else(|| err("Invalid Android Dolby profiles"))?
                .iter().map(|p| p.as_u64().filter(|p| matches!(p, 5 | 8)).ok_or_else(|| err("Unsupported Android Dolby layer")))
                .collect::<Result<Vec<_>>>()?,
        };
        if ranges.iter().any(|r| r.starts_with("DOVI")) && (codec != "hevc" || dolby_profiles.is_empty() || !mimes.iter().any(|m| m == "video/dolby-vision")) {
            return Err(err("Dolby Vision requires an observed native Dolby decoder"));
        }
        Ok(Self {
            codec: codec.into(),
            profile: profile.into(),
            width,
            height,
            fps,
            level,
            depth,
            bitrate,
            ranges,
            dolby_profiles,
        })
    }
    fn accepts(&self, s: &Value) -> bool {
        let profile = s["Profile"].as_str().unwrap_or("").to_ascii_lowercase();
        let profile = match profile.as_str() {
            "main10" => "main 10",
            "constrained baseline" => "baseline",
            v => v,
        };
        let range = s["VideoRangeType"].as_str().or_else(|| s["VideoRange"].as_str()).unwrap_or("");
        let dolby = !range.starts_with("DOVI") || (
            s["ElPresentFlag"] != true && s["ElPresentFlag"] != 1 &&
            s["DvProfile"].as_u64().is_some_and(|p| self.dolby_profiles.contains(&p) &&
                (p != 8 || matches!(s["DvBlSignalCompatibilityId"].as_u64(), Some(1 | 2 | 4))))) ;
        s["Codec"] == self.codec
            && self.ranges.iter().any(|r| r == range)
            && dolby
            && (profile == self.profile || self.codec == "av1" && profile == "main" && self.profile == "main 10")
            && s["Width"]
                .as_u64()
                .is_some_and(|n| n > 0 && n <= self.width)
            && s["Height"]
                .as_u64()
                .is_some_and(|n| n > 0 && n <= self.height)
            && s["BitDepth"].as_u64().is_some_and(|n| n == self.depth)
            && (self.level == 0
                || s["Level"]
                    .as_f64()
                    .is_some_and(|n| n > 0.0 && n <= self.level as f64))
            && s["RealFrameRate"]
                .as_f64()
                .or_else(|| s["AverageFrameRate"].as_f64())
                .is_some_and(|n| n.is_finite() && n > 0.0 && n <= self.fps)
            && s["BitRate"].as_u64().is_none_or(|n| n <= self.bitrate)
    }
}
impl AndroidCapabilities {
    fn read(v: &Value) -> Result<Self> {
        let Some(caps) = v.get("androidCapabilities").filter(|c| !c.is_null()) else {
            return Ok(Self { mimes: Vec::new(), video: Vec::new(), audio_outputs: Vec::new() });
        };
        let mimes = caps["decoderMimeTypes"]
            .as_array()
            .filter(|v| v.len() <= 128)
            .ok_or_else(|| err("Invalid Android decoder observations"))?;
        if !matches!(caps["schemaVersion"].as_u64(), Some(1 | 2))
            || [
                "nativeProbeSupported",
                "hdrQualified",
                "passthroughQualified",
            ]
            .iter()
            .any(|k| caps[*k] != false)
        {
            return Err(err("Unsupported Android capability qualification"));
        }
        let mimes = mimes
            .iter()
            .map(|v| {
                v.as_str()
                    .filter(|s| {
                        s.len() <= 128
                            && s.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"/.-_".contains(&b))
                    })
                    .map(str::to_owned)
                    .ok_or_else(|| err("Invalid Android decoder MIME type"))
            })
            .collect::<Result<Vec<_>>>()?;
        let display = match caps.get("displayHdrTypes") {
            None => Vec::new(),
            Some(value) => value.as_array().filter(|v| v.len() <= 4).ok_or_else(|| err("Invalid Android HDR display"))?
                .iter().map(|d| d.as_str().filter(|d| matches!(*d, "HDR10" | "HLG" | "HDR10Plus" | "DOVI"))
                    .map(str::to_owned).ok_or_else(|| err("Unsupported Android HDR display"))).collect::<Result<Vec<_>>>()?,
        };
        let audio_outputs = match caps.get("audioOutputProfiles") {
            None => Vec::new(),
            Some(value) => value.as_array().filter(|v| v.len() <= 8).ok_or_else(|| err("Invalid Android audio outputs"))?
                .iter().map(|a| {
                    let codec = text(a, "codec")?;
                    let decoded_aac = codec == "aac" && a["decodedPcm"] == true && a["audioProfile"] == "LC" && mimes.iter().any(|m| m == "audio/mp4a-latm");
                    if !decoded_aac && (!matches!(codec, "ac3" | "eac3" | "truehd" | "dts" | "dts_hd") || a["direct"] != true) {
                        return Err(err("Unobserved Android audio output"));
                    }
                    let channels = a["maximumChannels"].as_u64().filter(|c| (2..=8).contains(c)).ok_or_else(|| err("Invalid Android audio channels"))?;
                    let sample_rate = a["sampleRate"].as_u64().filter(|r| *r == 48_000).ok_or_else(|| err("Unobserved Android audio sample rate"))?;
                    Ok(AndroidAudioOutput { codec: codec.to_owned(), channels, sample_rate })
                }).collect::<Result<Vec<_>>>()?,
        };
        let video = match caps.get("videoProfiles").filter(|v| !v.is_null()) {
            None => Vec::new(),
            Some(v) => v
                .as_array()
                .filter(|v| v.len() <= 32)
                .ok_or_else(|| err("Invalid Android video profile list"))?
                .iter()
                .map(|v| AndroidVideoProfile::read(v, &mimes, &display))
                .collect::<Result<Vec<_>>>()?,
        };
        Ok(Self { mimes, video, audio_outputs })
    }
    fn has(&self, mime: &str) -> bool {
        self.mimes.iter().any(|v| v == mime)
    }
    fn accepts(&self, s: &Value) -> bool {
        if s["Type"] != "Video" { return false; }
        if self.video.iter().any(|p| p.accepts(s)) {
            return true;
        }
        self.has("video/avc")
            && s["Type"] == "Video"
            && s["Codec"] == "h264"
            && matches!(
                s["Profile"]
                    .as_str()
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("baseline" | "constrained baseline" | "main" | "high")
            )
            && s["Width"].as_u64().is_some_and(|v| (1..=1920).contains(&v))
            && s["Height"]
                .as_u64()
                .is_some_and(|v| (1..=1080).contains(&v))
            && s["Level"].as_f64().is_some_and(|v| v > 0.0 && v <= 41.0)
            && s["BitDepth"].as_u64().is_some_and(|v| (1..=8).contains(&v))
            && s["VideoRangeType"]
                .as_str()
                .or_else(|| s["VideoRange"].as_str())
                == Some("SDR")
    }
    fn accepts_audio(&self, stream: &Value) -> bool {
        let channels = stream["Channels"].as_u64().unwrap_or(0);
        if stream["Codec"] == "aac" && self.has("audio/mp4a-latm") && (1..=2).contains(&channels) { return true; }
        let codec = stream["Codec"].as_str().unwrap_or("");
        let profile = stream["Profile"].as_str().unwrap_or("").to_ascii_lowercase();
        let codec = if codec == "dts" && profile.contains("hd") { "dts_hd" } else { codec };
        self.audio_outputs.iter().any(|a| codec == a.codec && channels > 0 && channels <= a.channels &&
            (codec != "aac" || profile == "lc") && stream["SampleRate"].as_u64() == Some(a.sample_rate))
    }
    pub fn audio(&self, source: &Value) -> bool {
        if source["SupportsDirectPlay"] != true {
            return false;
        }
        let container = source["Container"].as_str().unwrap_or("");
        let Some(streams) = source["MediaStreams"].as_array() else {
            return false;
        };
        streams.iter().any(|s| s["Type"] == "Audio")
            && !streams.iter().any(|s| s["Type"] == "Video")
            && streams
                .iter()
                .filter(|s| s["Type"] == "Audio")
                .all(|s| self.audio_container(s["Codec"].as_str().unwrap_or(""), container))
    }
    fn audio_container(&self, codec: &str, container: &str) -> bool {
        self.audio_codec(codec)
            && match codec {
                "aac" => matches!(container, "aac" | "m4a" | "mp4"),
                "mp3" => container == "mp3",
                "flac" => container == "flac",
                "pcm_s16le" => container == "wav",
                _ => false,
            }
    }
    pub fn audio_codec(&self, codec: &str) -> bool {
        match codec {
            "aac" => self.has("audio/mp4a-latm"),
            "mp3" => self.has("audio/mpeg"),
            "flac" => self.has("audio/flac"),
            "pcm_s16le" => true,
            _ => false,
        }
    }
    fn profile(&self) -> Value {
        let mut value = super::profile();
        value["Name"] = json!("Bluefin Android Media3 observed display and audio route");
        let mut direct = Vec::new();
        if self.has("video/avc") && self.has("audio/mp4a-latm") {
            direct.push(json!({"Container":"mp4,m4v,mkv","Type":"Video","VideoCodec":"h264","AudioCodec":"aac"}));
        }
        for (codec, containers) in [
            ("aac", "aac,m4a,mp4"),
            ("mp3", "mp3"),
            ("flac", "flac"),
            ("pcm_s16le", "wav"),
        ] {
            if self.audio_codec(codec) {
                direct.push(json!({"Container":containers,"Type":"Audio","AudioCodec":codec}));
            }
        }
        for output in &self.audio_outputs {
            for codec in ["h264", "hevc", "av1"] {
                if self.video.iter().any(|v| v.codec == codec) {
                    direct.push(json!({"Container":"mp4,m4v,mkv","Type":"Video","VideoCodec":codec,"AudioCodec":if output.codec == "dts_hd" { "dts" } else { &output.codec }}));
                }
            }
        }
        for codec in ["hevc", "av1"] {
            if self.has("audio/mp4a-latm") && self.video.iter().any(|v| v.codec == codec) {
                direct.push(json!({"Container":"mp4,m4v,mkv","Type":"Video","VideoCodec":codec,"AudioCodec":"aac"}));
            }
        }
        let profiles = value["CodecProfiles"].as_array_mut().unwrap();
        for codec in ["h264", "hevc", "av1"] {
            let qualified: Vec<_> = self.video.iter().filter(|v| v.codec == codec).collect();
            if qualified.is_empty() {
                continue;
            }
            let width = qualified.iter().map(|v| v.width).max().unwrap();
            let height = qualified.iter().map(|v| v.height).max().unwrap();
            let level = qualified.iter().map(|v| v.level).max().unwrap();
            let fps = qualified.iter().map(|v| v.fps).fold(0.0, f64::max);
            let depth = qualified.iter().map(|v| v.depth).max().unwrap();
            let mut ranges: Vec<_> = qualified.iter().flat_map(|v| v.ranges.clone()).collect();
            ranges.sort(); ranges.dedup();
            let mut names: Vec<_> = qualified.iter().map(|v| v.profile.clone()).collect();
            if codec == "h264" && names.iter().any(|v| v == "baseline") {
                names.push("constrained baseline".into());
            }
            names.sort();
            names.dedup();
            let mut conditions = vec![
                json!({"Condition":"EqualsAny","Property":"VideoProfile","Value":names.join("|"),"IsRequired":true}),
                json!({"Condition":"LessThanEqual","Property":"Width","Value":width.to_string(),"IsRequired":true}),
                json!({"Condition":"LessThanEqual","Property":"Height","Value":height.to_string(),"IsRequired":true}),
                json!({"Condition":"LessThanEqual","Property":"VideoFramerate","Value":fps.to_string(),"IsRequired":true}),
                json!({"Condition":"LessThanEqual","Property":"VideoBitDepth","Value":depth.to_string(),"IsRequired":true}),
                json!({"Condition":"EqualsAny","Property":"VideoRangeType","Value":ranges.join("|"),"IsRequired":true}),
            ];
            if level > 0 {
                conditions.push(json!({"Condition":"LessThanEqual","Property":"VideoLevel","Value":level.to_string(),"IsRequired":true}));
            }
            profiles.retain(|p| p["Type"] != "Video" || p["Codec"] != codec);
            profiles.push(json!({"Type":"Video","Codec":codec,"Conditions":conditions}));
        }
        for codec in ["ac3", "eac3", "truehd", "dts"] {
            let Some(channels) = self.audio_outputs.iter().filter(|a| a.codec == codec || codec == "dts" && a.codec == "dts_hd").map(|a| a.channels).max() else { continue; };
            profiles.push(json!({"Type":"Audio","Codec":codec,"Conditions":[
                {"Condition":"LessThanEqual","Property":"AudioChannels","Value":channels.to_string(),"IsRequired":true},
                {"Condition":"Equals","Property":"AudioSampleRate","Value":"48000","IsRequired":true}
            ]}));
        }
        value["DirectPlayProfiles"] = json!(direct);
        let aac_channels = self.audio_outputs.iter().filter(|a| a.codec == "aac").map(|a| a.channels).max().unwrap_or(2);
        value["CodecProfiles"].as_array_mut().unwrap().push(json!({"Type":"Audio","Codec":"aac","Conditions":[
            {"Condition":"LessThanEqual","Property":"AudioChannels","Value":aac_channels.to_string(),"IsRequired":true}
        ]}));
        value
    }
}

pub(super) fn audio(v: &Value, source: &Value) -> Result<bool> {
    Ok(match Platform::read(v)? {
        Platform::Apple => super::native_audio(source),
        Platform::Android => AndroidCapabilities::read(v)?.audio(source),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn android() -> Value {
        json!({"clientPlatform":"android","androidCapabilities":{"schemaVersion":1,"decoderMimeTypes":["video/avc","video/hevc","audio/mp4a-latm","audio/flac"],"nativeProbeSupported":false,"hdrQualified":false,"passthroughQualified":false}})
    }
    #[test]
    fn identity_and_unknown_platform_are_explicit() {
        assert_eq!(
            Platform::read(&android()).unwrap().identity().0,
            "Bluefin Android"
        );
        assert_eq!(
            Platform::read(&json!({})).unwrap().identity().0,
            "Bluefin Apple"
        );
        assert!(Platform::read(&json!({"clientPlatform":"official-client"})).is_err());
        assert!(Platform::read(&json!({"clientPlatform":1})).is_err());
        let mut request = android();
        request["server"] = json!("https://example.com");
        request["token"] = json!("fixture-token");
        request["deviceId"] = json!("fixture-device");
        let header = Api::new(&request).unwrap().auth(true).unwrap();
        assert!(header.contains("Client=\"Bluefin Android\""));
        assert!(!header.contains("Apple"));
    }
    #[test]
    fn android_does_not_inherit_apple_hdr_or_decoder_claims() {
        let mut v = android();
        v["videoCapabilities"] =
            json!({"schemaVersion":1,"nativeProbeSupported":true,"hevcHardwareDecode":true});
        let caps = VideoCapabilities::read(&v).unwrap();
        let s = json!({"Type":"Video","Codec":"h264","Profile":"High","Width":1920,"Height":1080,"Level":41,"BitDepth":8,"VideoRangeType":"SDR"});
        assert!(caps.accepts(&s));
        assert!(!caps.requires_probe(&s));
        for (key, value) in [
            ("Codec", json!("hevc")),
            ("VideoRangeType", json!("DOVI")),
            ("Width", json!(3840)),
            ("Level", json!(52)),
        ] {
            let mut bad = s.clone();
            bad[key] = value;
            assert!(!caps.accepts(&bad));
        }
        let profile = caps.profile().to_string();
        assert!(!profile.contains("Apple"));
        assert!(!profile.contains("alac"));
        assert!(!profile.contains("eac3"));
    }
    #[test]
    fn android_audio_keeps_codec_and_container_coupled() {
        let caps = AndroidCapabilities::read(&android()).unwrap();
        let mut source = json!({"SupportsDirectPlay":true,"Container":"flac","MediaStreams":[{"Type":"Audio","Codec":"flac"}]});
        assert!(caps.audio(&source));
        for container in ["wav", "mp3", "mp4"] {
            source["Container"] = json!(container);
            assert!(!caps.audio(&source));
        }
        let profile = caps.profile();
        for entry in profile["DirectPlayProfiles"].as_array().unwrap() {
            if entry["Type"] == "Audio" && entry["AudioCodec"] == "flac" {
                assert_eq!(entry["Container"], "flac");
            }
        }
    }
    fn observed_android() -> Value {
        let mut v = android();
        v["androidCapabilities"]["videoProfiles"] = json!([
            {"codec":"h264","profile":"high","maximumWidth":3840,"maximumHeight":2160,"maximumFrameRate":60,"maximumLevel":52,"bitDepth":8,"maximumBitrate":120000000},
            {"codec":"hevc","profile":"main 10","maximumWidth":3840,"maximumHeight":2160,"maximumFrameRate":30,"maximumLevel":153,"bitDepth":10,"maximumBitrate":80000000}
        ]);
        v
    }
    #[test]
    fn android_native_4k_uses_the_reported_codec_profile_size_and_cadence() {
        let v = observed_android();
        let caps = VideoCapabilities::read(&v).unwrap();
        let mut s = json!({"Type":"Video","Codec":"h264","Profile":"High","Width":3840,"Height":2160,"Level":51,"BitDepth":8,"VideoRangeType":"SDR","RealFrameRate":59.94});
        assert!(caps.accepts(&s));
        s["RealFrameRate"] = json!(120.0);
        assert!(!caps.accepts(&s));
        s["RealFrameRate"] = json!(23.976);
        s["Codec"] = json!("hevc");
        s["Profile"] = json!("Main 10");
        s["BitDepth"] = json!(10);
        s["Level"] = json!(153);
        assert!(caps.accepts(&s));
        for (key, value) in [
            ("VideoRangeType", json!("HDR10")),
            ("Level", json!(156)),
            ("BitRate", json!(100000000)),
            ("RealFrameRate", json!(60.0)),
        ] {
            let mut other = s.clone();
            other[key] = value;
            assert!(!caps.accepts(&other), "{key}");
        }
        let profile = caps.profile();
        assert!(profile["DirectPlayProfiles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["VideoCodec"] == "hevc"));
        assert!(!profile.to_string().contains("HDR10"));
    }
    #[test]
    fn android_rejects_contradictory_or_unbounded_decoder_observations() {
        for (key, value) in [
            ("codec", json!("unknown")),
            ("maximumWidth", json!(7680)),
            ("maximumFrameRate", json!(120)),
            ("bitDepth", json!(10)),
        ] {
            let mut v = observed_android();
            v["androidCapabilities"]["videoProfiles"][0][key] = value;
            assert!(VideoCapabilities::read(&v).is_err(), "{key}");
        }
        let mut v = observed_android();
        v["androidCapabilities"]["decoderMimeTypes"] = json!(["video/avc"]);
        assert!(VideoCapabilities::read(&v).is_err());
    }
    #[test]
    fn android_hdr_needs_both_the_active_display_and_an_exact_decoder_format() {
        let mut v = observed_android();
        v["androidCapabilities"]["schemaVersion"] = json!(2);
        v["androidCapabilities"]["displayHdrTypes"] = json!(["HDR10"]);
        v["androidCapabilities"]["videoProfiles"][1]["videoRangeTypes"] = json!(["SDR", "HDR10"]);
        let stream = json!({"Type":"Video","Codec":"hevc","Profile":"Main 10","Width":3840,"Height":2160,"Level":153,"BitDepth":10,"VideoRangeType":"HDR10","RealFrameRate":23.976});
        assert!(VideoCapabilities::read(&v).unwrap().accepts(&stream));
        let mut unsupported = stream.clone(); unsupported["VideoRangeType"] = json!("HLG");
        assert!(!VideoCapabilities::read(&v).unwrap().accepts(&unsupported));
        v["androidCapabilities"]["displayHdrTypes"] = json!([]);
        assert!(VideoCapabilities::read(&v).is_err());
    }
    #[test]
    fn android_dolby_vision_rejects_unobserved_profiles_and_enhancement_layers() {
        let mut v = observed_android();
        v["androidCapabilities"]["schemaVersion"] = json!(2);
        v["androidCapabilities"]["decoderMimeTypes"] = json!(["video/avc","video/hevc","video/dolby-vision","audio/mp4a-latm"]);
        v["androidCapabilities"]["displayHdrTypes"] = json!(["DOVI"]);
        v["androidCapabilities"]["videoProfiles"][1]["videoRangeTypes"] = json!(["SDR","DOVIWithHDR10"]);
        v["androidCapabilities"]["videoProfiles"][1]["dolbyVisionProfiles"] = json!([8]);
        let mut stream = json!({"Type":"Video","Codec":"hevc","Profile":"Main 10","Width":3840,"Height":2160,"Level":153,"BitDepth":10,"VideoRangeType":"DOVIWithHDR10","RealFrameRate":23.976,"DvProfile":8,"DvBlSignalCompatibilityId":1});
        let caps = VideoCapabilities::read(&v).unwrap();
        assert!(caps.accepts(&stream));
        stream["ElPresentFlag"] = json!(true); assert!(!caps.accepts(&stream));
        stream["ElPresentFlag"] = json!(false); stream["DvProfile"] = json!(7); assert!(!caps.accepts(&stream));
        stream["DvProfile"] = json!(8); stream["DvBlSignalCompatibilityId"] = json!(0); assert!(!caps.accepts(&stream));
        v["androidCapabilities"]["decoderMimeTypes"] = json!(["video/avc","video/hevc"]);
        assert!(VideoCapabilities::read(&v).is_err());
    }
    #[test]
    fn android_surround_requires_the_current_route_channels_and_sample_rate() {
        let mut v = android();
        v["androidCapabilities"]["schemaVersion"] = json!(2);
        v["androidCapabilities"]["audioOutputProfiles"] = json!([
            {"codec":"eac3","maximumChannels":8,"sampleRate":48000,"direct":true,"jocTransport":true}
        ]);
        let mut stream = json!({"Type":"Audio","Codec":"eac3","Channels":6,"SampleRate":48000});
        let caps = VideoCapabilities::read(&v).unwrap();
        assert!(caps.accepts_audio(&stream));
        stream["Channels"] = json!(9); assert!(!caps.accepts_audio(&stream));
        stream["Channels"] = json!(6); stream["SampleRate"] = json!(96000); assert!(!caps.accepts_audio(&stream));
        stream["SampleRate"] = json!(48000);
        assert!(!VideoCapabilities::read(&android()).unwrap().accepts_audio(&stream));
        v["androidCapabilities"]["audioOutputProfiles"][0]["direct"] = json!(false);
        assert!(VideoCapabilities::read(&v).is_err());
    }

    #[test]
    fn android_decoded_aac_surround_and_dts_hd_keep_their_format_evidence() {
        let mut v = android();
        v["androidCapabilities"]["schemaVersion"] = json!(2);
        v["androidCapabilities"]["audioOutputProfiles"] = json!([
            {"codec":"aac","maximumChannels":6,"sampleRate":48000,"direct":false,"decodedPcm":true,"audioProfile":"LC"},
            {"codec":"dts_hd","maximumChannels":8,"sampleRate":48000,"direct":true}
        ]);
        let caps = VideoCapabilities::read(&v).unwrap();
        let mut stream = json!({"Type":"Audio","Codec":"aac","Profile":"LC","Channels":6,"SampleRate":48000});
        assert!(caps.accepts_audio(&stream));
        stream["Profile"] = json!("HE-AAC"); assert!(!caps.accepts_audio(&stream));
        stream["Codec"] = json!("dts"); stream["Profile"] = json!("DTS-HD MA"); assert!(caps.accepts_audio(&stream));
        v["androidCapabilities"]["audioOutputProfiles"] = json!([{"codec":"dts","maximumChannels":8,"sampleRate":48000,"direct":true}]);
        assert!(!VideoCapabilities::read(&v).unwrap().accepts_audio(&stream));
    }

}
