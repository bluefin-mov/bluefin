//! TV wire contract, portable client policy, and bounded playback capabilities.
//! This crate makes no content-access decisions. The server backend must apply
//! its existing current-session, account, network and item policy each time.
use serde::{Deserialize, Serialize};

pub mod client;
#[cfg(feature = "server")]
pub mod server;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub const VERSION: u8 = 1;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeaseRequest {
    pub version: u8,
    pub item_id: String,
    pub playback: PlaybackOptions,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlaybackOptions {
    pub kind: MediaKind,
    pub max_bitrate: u32,
    #[serde(default)]
    pub start_ticks: u64,
    #[serde(default)]
    pub audio_stream_index: Option<u16>,
    #[serde(default)]
    pub subtitle_stream_index: Option<u16>,
    /// Omit for original audio. A percentage requests a source-checked Sing mix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_vocal: Option<u8>,
    /// A Sing client may require the same recording as its current playback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_source_id: Option<String>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Video,
    Audio,
}
impl LeaseRequest {
    pub fn valid(&self) -> bool {
        self.version == VERSION
            && self.item_id.len() == 32
            && self.item_id.bytes().all(|c| c.is_ascii_hexdigit())
            && (128_000..=20_000_000).contains(&self.playback.max_bitrate)
            && self.playback.media_source_id.as_ref().is_none_or(|source| {
                self.playback.lead_vocal.is_some()
                    && source.len() == 32
                    && source.bytes().all(|c| c.is_ascii_hexdigit())
                    && source.bytes().any(|c| c != b'0')
            })
            && self.playback.lead_vocal.is_none_or(|gain| {
                gain <= 100
                    && self.playback.kind == MediaKind::Audio
                    && self.playback.audio_stream_index.is_none()
                    && self.playback.subtitle_stream_index.is_none()
            })
            && self.playback.start_ticks <= 7 * 24 * 3600 * 10_000_000
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeaseResponse {
    pub version: u8,
    /// Relative to the configured server origin/base path. Contains no account token.
    pub media_url: String,
    pub release_url: String,
    pub play_session_id: String,
    /// Returned only for explicit source-bound Sing requests on the TV route.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_source_id: Option<String>,
    pub expires_in_seconds: u64,
    pub idle_seconds: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sing_is_an_explicit_audio_only_option() {
        let legacy = r#"{"version":1,"itemId":"0123456789abcdef0123456789abcdef","playback":{"kind":"audio","maxBitrate":320000}}"#;
        let mut request: LeaseRequest = serde_json::from_str(legacy).unwrap();
        assert!(request.valid());
        assert!(
            !serde_json::to_string(&request)
                .unwrap()
                .contains("leadVocal")
        );
        for level in [0, 25, 100, 101, 255] {
            request.playback.lead_vocal = Some(level);
            assert_eq!(request.valid(), level <= 100);
        }
        request.playback.lead_vocal = Some(0);
        request.playback.audio_stream_index = Some(1);
        assert!(!request.valid());
        request.playback.audio_stream_index = None;
        request.playback.kind = MediaKind::Video;
        assert!(!request.valid());
    }
}
