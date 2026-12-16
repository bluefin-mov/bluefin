//! Read the decoder clock, including between the service's reporting ticks.
//! Commands still belong to the playback owner that negotiated this edition.
use super::*;
use bluefin_universal::service::{Command, Status};

pub(super) struct Output {
    pub status: Status,
    pub center: bool,
    pub failed_center: bool,
}
impl Output {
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
    fn native(mut status: Status, audio: Option<bluefin_universal::mpv::Snapshot>) -> Self {
        let mut center = false;
        let mut failed_center = false;
        if let Some(audio) = audio
            && audio.loaded
            && !audio.stopped
        {
            let offset = status.plan.as_ref().map_or(0., |p| p.offset);
            status.position = audio.position + offset;
            status.duration = audio.duration + offset;
            status.paused = audio.paused;
            center = audio.audio_channels == 2;
            failed_center = audio.sing_unavailable;
        }
        Self {
            status,
            center,
            failed_center,
        }
    }
    #[cfg(target_family = "wasm")]
    fn web(mut status: Status, media: &web_sys::HtmlVideoElement, library: bool) -> Self {
        let offset = status.plan.as_ref().map_or(0., |p| p.offset);
        status.position = media.current_time() + offset;
        status.duration = if media.duration().is_finite() {
            media.duration() + offset
        } else {
            0.
        };
        status.paused = media.paused();
        status.finished |= media.ended();
        // Splitting a mono source into two channels would create an empty
        // right channel. Only offer this for an identified stereo recording.
        let center = library
            && status.plan.as_ref().is_some_and(|plan| {
                plan.tracks
                    .iter()
                    .find(|t| {
                        t.kind == "Audio" && plan.selection.audio.is_none_or(|i| i == t.index)
                    })
                    .and_then(|t| t.channels)
                    == Some(2)
            })
            && web::can_reduce(media);
        Self {
            status,
            center,
            failed_center: false,
        }
    }
}
impl instance::Player {
    pub(super) fn music(&self, tile: &Tile) -> Option<Output> {
        match self {
            Self::Library(service, _) if tile.category == "Audio" => {
                let status = service.snapshot();
                if let Some(plan) = &status.plan
                    && (plan.live
                        || plan.item.kind != "Audio"
                        || tile.id.parse::<uuid::Uuid>().ok() != Some(plan.item.id))
                {
                    return None;
                }
                #[cfg(not(target_family = "wasm"))]
                return Some(Output::native(status, service.diagnostics()));
                #[cfg(target_family = "wasm")]
                return Some(Output::web(status, &self.media()?, true));
            }
            Self::Public(_player)
                if tile.shelf == crate::Shelf::Music && tile.plan["item"]["kind"] == "audio" =>
            {
                #[cfg(all(not(target_family = "wasm"), not(target_os = "tvos")))]
                return Some(Output::native(
                    _player.0.snapshot(),
                    _player.0.diagnostics(),
                ));
                #[cfg(target_family = "wasm")]
                return Some(Output::web(Status::default(), &_player.0, false));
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

    pub(super) fn reduce(&self, session: &str, percentage: u8) -> bool {
        let amount = f64::from(percentage) / 100.;
        #[cfg(not(target_family = "wasm"))]
        {
            let command = Command::ReduceCenter(session.to_owned(), amount);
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
            let _ = session;
            self.media().is_some_and(|m| web::reduce(&m, amount))
        }
    }
}

#[cfg(target_family = "wasm")]
pub(super) mod web {
    use wasm_bindgen::prelude::*;
    use web_sys::HtmlVideoElement;
    #[wasm_bindgen(module = "/sing-audio.js")]
    extern "C" {
        pub fn can_reduce(video: &HtmlVideoElement) -> bool;
        pub fn reduce(video: &HtmlVideoElement, amount: f64) -> bool;
        pub fn mic_supported() -> bool;
        pub fn mic_start(video: &HtmlVideoElement);
        pub fn mic_stop();
        pub fn mic_state() -> i32;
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
        if self.active() {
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
    pub fn active(&self) -> bool {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        return self.local.active();
        #[cfg(target_family = "wasm")]
        return web::mic_state() > 0;
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_family = "wasm")))]
        false
    }
    pub fn failed(&self) -> bool {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        return self.local.unavailable();
        #[cfg(target_family = "wasm")]
        return web::mic_state() < 0;
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_family = "wasm")))]
        false
    }
    pub fn label(&self) -> Option<&'static str> {
        #[cfg(target_family = "wasm")]
        {
            if !web::mic_supported() {
                return None;
            }
            if web::mic_state() == 1 {
                return Some("Cancel mic");
            }
        }
        if cfg!(any(
            target_os = "linux",
            target_os = "windows",
            target_family = "wasm"
        )) {
            Some(if self.active() {
                "Stop mic"
            } else {
                "Monitor mic"
            })
        } else {
            None
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop();
    }
}
