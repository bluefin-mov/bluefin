//! Read the decoder clock, including between the service's reporting ticks.
//! Commands still belong to the playback owner that negotiated this edition.
use super::*;
use bluefin_universal::service::{Command, Status};

// Both the player and the queue must use the same decision. In particular,
// a queued library item may be reconstructed later without its genre tags.
pub(crate) fn karaoke_song(tile: &Tile) -> bool {
    if tile.shelf != Shelf::Music
        || tile.action != Action::Play
        || !matches!(tile.category.as_str(), "Audio" | "Tracks")
        || matches!(
            tile.source.as_str(),
            podcasts::SOURCE | "librivox" | editions::ARCHIVE | "radio-browser"
        )
        || tile.plan["live"] == true
        || tile.plan["mimeType"].as_str().is_some_and(|mime| {
            mime.split('/')
                .next()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("video"))
        })
    {
        return false;
    }
    let kind = &tile.plan["item"]["kind"];
    let music = match tile.source.as_str() {
        instance::DEVICE | instance::LIBRARY | attached::SOURCE => {
            tile.category == "Audio" && (kind.is_null() || kind == "audio")
        }
        _ => kind == "audio",
    };
    music
        && !tile.plan["genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|tag| tag.as_str())
            .any(spoken)
}

fn spoken(tag: &str) -> bool {
    tag.split([';', '|', '/', ',']).any(|genre| {
        matches!(
            genre.trim().to_ascii_lowercase().as_str(),
            "speech"
                | "spoken"
                | "spoken word"
                | "spoken-word"
                | "spokenword"
                | "non-music"
                | "audiobook"
                | "audiobooks"
                | "audio book"
                | "audio books"
                | "podcast"
                | "podcasts"
                | "talk"
                | "talk radio"
                | "lecture"
                | "lectures"
                | "interview"
                | "interviews"
                | "audio drama"
                | "radio drama"
        )
    })
}

fn song_plan(plan: &bluefin_universal::playback::Plan) -> bool {
    !plan.live
        && plan.item.kind == "Audio"
        && !plan.item.genres.iter().flatten().any(|tag| spoken(tag))
}

#[derive(Default)]
pub(super) struct Output {
    pub status: Status,
    pub center: bool,
    pub failed_center: bool,
}
impl Output {
    pub fn ended(&self) -> bool {
        self.status.finished || self.status.natural_completion
    }
    pub fn timed(&self) -> bool {
        self.status.duration.is_finite() && self.status.duration > self.offset().max(0.)
    }
    pub fn seek_target(&self, seconds: f64) -> Option<f64> {
        if !self.timed() || !seconds.is_finite() || self.ended() {
            return None;
        }
        // The decoder's timeline can start partway through a transcoded track.
        // Keep even a release at the far right inside the playable range.
        let last = (self.status.duration - 0.01).max(self.offset());
        let target = seconds.clamp(self.offset().max(0.), last.max(0.));
        self.seekable(target).then_some(target)
    }

    pub fn offset(&self) -> f64 {
        self.status.plan.as_ref().map_or(0., |p| p.offset)
    }
    pub fn mix(&self) -> Option<u8> {
        self.status.plan.as_ref()?.sing.as_ref().map(|mix| mix.0)
    }
    pub fn seekable(&self, start: f64) -> bool {
        !self.status.busy
            && !self.status.finished
            && lyrics::valid_seek(start, self.offset(), self.status.duration)
    }
    #[cfg(not(target_family = "wasm"))]
    fn native(mut status: Status, audio: Option<bluefin_universal::mpv::Snapshot>) -> Option<Self> {
        // The decoder can identify a video even when the catalog called it audio.
        if audio.as_ref().is_some_and(|a| a.video_decoded) {
            return None;
        }
        let mut center = false;
        let mut failed_center = false;
        if let Some(audio) = audio
            && audio.loaded
            && !audio.stopped
            && !audio.failed
        {
            let offset = status.plan.as_ref().map_or(0., |p| p.offset);
            status.position = audio.position + offset;
            status.duration = audio.duration + offset;
            status.paused = audio.paused;
            center = audio.audio_channels == 2 && !audio.sing_unavailable;
            failed_center = audio.sing_unavailable;
        }
        Some(Self {
            status,
            center,
            failed_center,
        })
    }
    #[cfg(target_family = "wasm")]
    fn web(mut status: Status, media: &web_sys::HtmlVideoElement, library: bool) -> Option<Self> {
        if media.video_width() > 0 {
            return None;
        }
        if !library {
            crate::quality::read_web(&mut status, media);
        }
        let offset = status.plan.as_ref().map_or(0., |p| p.offset);
        status.position = media.current_time() + offset;
        status.duration = if media.duration().is_finite() {
            media.duration() + offset
        } else {
            0.
        };
        status.paused = media.paused();
        status.natural_completion |= media.ended();
        status.finished |= media.ended() || media.error().is_some();
        if media.error().is_some() {
            status.message = "This track could not be played.".into();
        }
        // Skip known non-stereo streams. For missing channel metadata (including
        // local files), check the decoded channels before touching the signal.
        let candidate = !status.finished
            && (!library
                || status.plan.as_ref().is_some_and(|plan| {
                    let mut audio = plan.tracks.iter().filter(|t| t.kind == "Audio");
                    let selected = match plan.selection.audio {
                        Some(index) => audio.find(|t| t.index == index),
                        None => audio
                            .clone()
                            .find(|t| t.is_default == Some(true))
                            .or_else(|| {
                                let first = audio.next()?;
                                audio.next().is_none().then_some(first)
                            }),
                    };
                    plan.sing.is_none() && selected.and_then(|t| t.channels).is_none_or(|n| n == 2)
                }));
        Some(Self {
            status,
            center: candidate && web::can_reduce(media, !library),
            failed_center: candidate && web::failed_center(media),
        })
    }
}
impl instance::Player {
    pub(super) fn music(&self, tile: &Tile) -> Option<Output> {
        if !karaoke_song(tile) {
            return None;
        }
        match self {
            Self::Library(service, _) if tile.category == "Audio" => {
                let status = service.snapshot();
                if let Some(plan) = &status.plan
                    && (!song_plan(plan)
                        || tile.id.parse::<uuid::Uuid>().ok() != Some(plan.item.id))
                {
                    return None;
                }
                #[cfg(not(target_family = "wasm"))]
                return Output::native(status, service.diagnostics());
                #[cfg(target_family = "wasm")]
                return Output::web(status, &self.media()?, true);
            }
            Self::Public(_player) if tile.plan["item"]["kind"] == "audio" => {
                #[cfg(all(not(target_family = "wasm"), not(target_os = "tvos")))]
                {
                    let status = _player.0.snapshot();
                    if status.plan.as_ref().is_some_and(|plan| !song_plan(plan)) {
                        return None;
                    }
                    return Output::native(status, _player.0.diagnostics());
                }
                #[cfg(target_family = "wasm")]
                return Output::web(Status::default(), &_player.0, false);
                // AVKit owns the entire presentation for TV public streams.
                #[cfg(target_os = "tvos")]
                return None;
            }
            _ => None,
        }
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn media(&self) -> Option<web_sys::HtmlVideoElement> {
        use wasm_bindgen::JsCast;
        match self {
            Self::Library(..) => web_sys::window()?
                .document()?
                .get_element_by_id("media")?
                .dyn_into()
                .ok(),
            Self::Public(p) => Some(p.0.clone()),
        }
    }

    pub(super) fn seek(&self, start: f64) {
        match self {
            Self::Library(p, _) => p.send(Command::Seek(start)),
            #[cfg(all(not(target_family = "wasm"), not(target_os = "tvos")))]
            Self::Public(p) => p.0.send(Command::Seek(start)),
            #[cfg(target_family = "wasm")]
            Self::Public(p) => p.0.set_current_time(start),
            #[cfg(target_os = "tvos")]
            Self::Public(_) => {}
        }
    }

    pub(super) fn reduce_for(&self, state: &Output, percentage: u8) -> bool {
        if percentage != 0
            && (!state.center
                || state.failed_center
                || state.ended()
                || state.status.busy
                || state.mix().is_some())
        {
            return false;
        }
        let Some(amount) = center_amount(percentage) else {
            return false;
        };
        #[cfg(not(target_family = "wasm"))]
        {
            let Some(plan) = &state.status.plan else {
                return false;
            };
            let command = Command::ReduceCenter(plan.play_session.clone(), amount);
            match self {
                Self::Library(p, _) => p.send(command),
                #[cfg(not(target_os = "tvos"))]
                Self::Public(p) => p.0.send(command),
                #[cfg(target_os = "tvos")]
                Self::Public(_) => return false,
            }
            true
        }
        #[cfg(target_family = "wasm")]
        {
            // Only the library reuses a media element across sessions.
            if let Self::Library(service, _) = self {
                let Some(plan) = &state.status.plan else {
                    return false;
                };
                if service
                    .snapshot()
                    .plan
                    .is_none_or(|p| p.play_session != plan.play_session)
                {
                    return false;
                }
            }
            self.media()
                .is_some_and(|m| web::reduce(&m, amount, matches!(self, Self::Public(_))))
        }
    }
}

// A nominally stereo track can be dual mono, or the output can be downmixed
// to mono. Full L-R cancellation would mute both. Keep at least -20 dB of
// the center at maximum strength. This limit never applies to isolated stems.
fn center_amount(percentage: u8) -> Option<f64> {
    (percentage <= 100).then_some(f64::from(percentage) / 100. * 0.9)
}

#[cfg(target_family = "wasm")]
pub(super) mod web {
    use wasm_bindgen::prelude::*;
    use web_sys::HtmlVideoElement;
    #[wasm_bindgen(module = "/sing-audio.js")]
    extern "C" {
        pub fn can_reduce(video: &HtmlVideoElement, local: bool) -> bool;
        pub fn failed_center(video: &HtmlVideoElement) -> bool;
        pub fn reduce(video: &HtmlVideoElement, amount: f64, local: bool) -> bool;
        pub fn mic_supported() -> bool;
        pub fn mic_start(video: &HtmlVideoElement);
        pub fn mic_stop();
        pub fn mic_state() -> i32;
        pub fn mic_level() -> f64;
        pub fn mic_set_level(level: f64) -> bool;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MicPhase {
    Unsupported,
    Off,
    Pending,
    Active,
    Failed,
}
impl MicPhase {
    #[cfg(any(target_family = "wasm", test))]
    fn from_web(state: i32) -> Self {
        match state {
            1 => Self::Pending,
            2 => Self::Active,
            n if n < 0 => Self::Failed,
            _ => Self::Off,
        }
    }
}
#[derive(Default)]
pub(super) struct Monitor {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    local: sing::microphone::Monitor,
}

impl Monitor {
    pub fn pulse(&mut self, allowed: bool) {
        if !allowed {
            self.stop();
        }
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        self.local.pulse(allowed);
    }
    pub fn stop(&mut self) {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        self.local.stop();
        #[cfg(target_family = "wasm")]
        web::mic_stop();
    }
    pub fn toggle(&mut self, _player: &instance::Player) {
        if self.active() || self.pending() {
            self.stop();
            return;
        }
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        self.local.start();
        #[cfg(target_family = "wasm")]
        if let Some(media) = _player.media() {
            web::mic_start(&media);
        }
    }
    fn phase(&self) -> MicPhase {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            if self.local.unavailable() {
                MicPhase::Failed
            } else if self.local.active() {
                MicPhase::Active
            } else if self.local.starting() {
                MicPhase::Pending
            } else {
                MicPhase::Off
            }
        }
        #[cfg(target_family = "wasm")]
        {
            if !web::mic_supported() {
                MicPhase::Unsupported
            } else {
                MicPhase::from_web(web::mic_state())
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_family = "wasm")))]
        {
            MicPhase::Unsupported
        }
    }
    pub fn active(&self) -> bool {
        self.phase() == MicPhase::Active
    }
    pub fn pending(&self) -> bool {
        self.phase() == MicPhase::Pending
    }
    pub fn failed(&self) -> bool {
        self.phase() == MicPhase::Failed
    }
    pub fn level(&self) -> u8 {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            self.local.level()
        }
        #[cfg(target_family = "wasm")]
        {
            web::mic_level().clamp(0., 100.) as u8
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_family = "wasm")))]
        {
            12
        }
    }
    pub fn set_level(&self, level: u8) -> bool {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            self.local.set_level(level)
        }
        #[cfg(target_family = "wasm")]
        {
            web::mic_set_level(f64::from(level))
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_family = "wasm")))]
        {
            let _ = level;
            false
        }
    }
    pub fn label(&self) -> Option<&'static str> {
        match self.phase() {
            MicPhase::Unsupported => None,
            MicPhase::Pending => Some("Cancel microphone"),
            MicPhase::Active => Some("Turn off microphone"),
            MicPhase::Failed => Some("Retry microphone"),
            MicPhase::Off => Some("Turn on microphone"),
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn microphone_waiting_is_not_active_and_unknown_state_is_off() {
        assert_eq!(MicPhase::from_web(1), MicPhase::Pending);
        assert_ne!(MicPhase::from_web(1), MicPhase::Active);
        assert_eq!(MicPhase::from_web(2), MicPhase::Active);
        assert_eq!(MicPhase::from_web(-1), MicPhase::Failed);
        assert_eq!(MicPhase::from_web(99), MicPhase::Off);
    }
    #[test]
    fn karaoke_is_only_for_playable_music() {
        let mut track = attached::decode(
            &json!({"key": Uuid::new_v4(), "kind": "Audio", "title": "Talk", "genres": "Rock"}),
            &None,
        )
        .unwrap();
        for source in [attached::SOURCE, instance::DEVICE, instance::LIBRARY] {
            track.source = source.into();
            assert!(karaoke_song(&track));
        }
        for genre in [
            "Speech",
            "Spoken Word",
            "Spoken",
            "News / Speech",
            "PODCAST",
            "Audiobook",
            " Talk Radio ",
        ] {
            track.plan["genres"] = json!(["Rock", genre]);
            assert!(!karaoke_song(&track));
        }
        track.plan = json!({"item": {"kind": "audio"}});
        track.source = "browser-files".into();
        assert!(karaoke_song(&track));
        track.category = "Tracks".into();
        track.source = "ccmixter".into();
        assert!(karaoke_song(&track));
        for shelf in [
            Shelf::Movies,
            Shelf::Podcasts,
            Shelf::Audiobooks,
            Shelf::Live,
        ] {
            track.shelf = shelf;
            assert!(!karaoke_song(&track));
        }
        track.shelf = Shelf::Music;
        for kind in ["audiobook", "musicVideo", "movie", "episode", "tvChannel"] {
            track.plan["item"]["kind"] = json!(kind);
            assert!(!karaoke_song(&track));
        }
        track.plan["item"]["kind"] = json!("audio");
        for source in [
            podcasts::SOURCE,
            "librivox",
            "radio-browser",
            "internet-archive",
        ] {
            track.source = source.into();
            assert!(!karaoke_song(&track));
        }
        track.source = instance::LIBRARY.into();
        track.category = "MusicVideo".into();
        assert!(!karaoke_song(&track));
        track.category = "Audio".into();
        track.action = Action::Browse;
        assert!(!karaoke_song(&track));
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn native_reduction_requires_a_working_stereo_decoder() {
        use bluefin_universal::mpv::Snapshot;
        let mut audio = Snapshot {
            loaded: true,
            ..Default::default()
        };
        let output = |s: &Snapshot| Output::native(Status::default(), Some(s.clone())).unwrap();
        for count in [0, 1, 6] {
            audio.audio_channels = count;
            assert!(!output(&audio).center);
        }
        audio.audio_channels = 2;
        assert!(output(&audio).center);
        audio.sing_unavailable = true;
        assert!(output(&audio).failed_center && !output(&audio).center);
        audio.sing_unavailable = false;
        audio.stopped = true;
        assert!(!output(&audio).center);
        audio.stopped = false;
        audio.video_decoded = true;
        assert!(Output::native(Status::default(), Some(audio)).is_none());
    }

    #[test]
    fn maximum_strength_keeps_dual_mono_audible() {
        assert_eq!(center_amount(0), Some(0.));
        assert_eq!(center_amount(50), Some(0.45));
        assert_eq!(center_amount(100), Some(0.9));
        assert_eq!(center_amount(101), None);
    }
}
