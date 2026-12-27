//! PlaybackInfo / client boundary. A requested codec is not proof that the
//! server actually used a hardware encoder or preserved the original tracks.
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackMethod {
    DirectPlay,
    DirectStream,
    Transcode,
    LocalPlayback,
    ReadOnly,
    #[serde(rename = "Public broadcaster")]
    PublicBroadcaster,
    #[serde(rename = "Public library")]
    PublicLibrary,
    #[serde(rename = "Shared song")]
    SharedSong,
}

impl PlaybackMethod {
    pub fn reports_to_server(self) -> bool {
        matches!(
            self,
            Self::DirectPlay | Self::DirectStream | Self::Transcode
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DirectPlay => "Direct play",
            Self::DirectStream => "Direct stream",
            Self::Transcode => "Transcoding",
            Self::LocalPlayback => "Local playback",
            Self::ReadOnly => "Read only",
            Self::PublicBroadcaster => "Public broadcaster",
            Self::PublicLibrary => "Public library",
            Self::SharedSong => "Shared song",
        }
    }
}

impl fmt::Display for PlaybackMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[cfg(test)]
mod tests {
    use super::PlaybackMethod::*;
    #[test]
    fn preserve_wire_names_and_reject_unknown_methods() {
        for (value, tag, reports) in [
            (DirectPlay, "DirectPlay", true),
            (DirectStream, "DirectStream", true),
            (Transcode, "Transcode", true),
            (LocalPlayback, "LocalPlayback", false),
            (ReadOnly, "ReadOnly", false),
            (PublicBroadcaster, "Public broadcaster", false),
            (PublicLibrary, "Public library", false),
            (SharedSong, "Shared song", false),
        ] {
            assert_eq!(serde_json::to_value(value).unwrap(), tag);
            assert_eq!(value.reports_to_server(), reports);
        }
        assert!(serde_json::from_str::<super::PlaybackMethod>(r#""directplay""#).is_err());
    }
}
