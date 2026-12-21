//! One opt-in for supplied caption and subtitle tracks. Live HLS may add
//! or replace tracks long after playback has started. Keep timed metadata,
//! descriptions and chapters entirely under the transport's control.
use super::{Update, remember, store};
use futures_channel::mpsc::UnboundedSender;
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{HtmlVideoElement, TextTrack, TextTrackKind, TextTrackList, TextTrackMode};

const KEY: &str = "bluefin.gpui.captions.v1";
const EVENTS: &[&str] = &["addtrack", "removetrack", "change"];
const SHOW: TextTrackMode = TextTrackMode::Showing;

fn tracks(list: &TextTrackList) -> impl Iterator<Item = TextTrack> + '_ {
    (0..list.length())
        .filter_map(|i| list.get(i))
        .filter(|t| matches!(t.kind(), TextTrackKind::Captions | TextTrackKind::Subtitles))
}
fn choose(list: &TextTrackList, enabled: bool) {
    let selected = enabled
        .then(|| {
            let language = web_sys::window()
                .and_then(|w| w.navigator().language())
                .unwrap_or_default();
            let base = |s: &str| s.split('-').next().unwrap_or("").to_ascii_lowercase();
            tracks(list).max_by_key(|t| {
                (
                    t.mode() == SHOW,
                    base(&t.language()) == base(&language),
                    t.kind() == TextTrackKind::Captions,
                )
            })
        })
        .flatten();
    for track in tracks(list) {
        let mode = if selected.as_ref() == Some(&track) {
            SHOW
        } else {
            TextTrackMode::Disabled
        };
        if track.mode() != mode {
            track.set_mode(mode);
        }
    }
}
fn save(video: &HtmlVideoElement, enabled: bool) {
    let value = if enabled { "on" } else { "off" };
    let _ = video.set_attribute("data-cc-choice", value);
    let _ = remember(KEY, value, "Unable to save caption preference");
}

pub(super) fn toggle(video: &HtmlVideoElement) {
    if let Some(list) = video.text_tracks()
        && tracks(&list).next().is_some()
    {
        let enabled = !tracks(&list).any(|t| t.mode() == SHOW);
        save(video, enabled);
        sync(video, false);
    }
}

// The native player has its own menu. Observe its changes, but never
// interpret an HLS manifest default as the viewer opting in.
pub(super) fn sync(video: &HtmlVideoElement, from_controls: bool) {
    let Some(list) = video.text_tracks() else {
        return;
    };
    let available = tracks(&list).next().is_some();
    let showing = tracks(&list).any(|t| t.mode() == SHOW);
    let enabled = video.get_attribute("data-cc-choice").as_deref() == Some("on");
    if available && from_controls && video.has_attribute("data-cc-available") && enabled != showing
    {
        save(video, showing);
    } else if available {
        choose(&list, enabled);
    }
    for (attr, state) in [
        ("data-cc-available", available),
        ("data-cc-active", tracks(&list).any(|t| t.mode() == SHOW)),
    ] {
        if state != video.has_attribute(attr) {
            if state {
                let _ = video.set_attribute(attr, "");
            } else {
                let _ = video.remove_attribute(attr);
            }
        }
    }
}

pub(super) struct Captions {
    list: TextTrackList,
    listener: Closure<dyn Fn(web_sys::Event)>,
}
impl Captions {
    pub(super) fn attach(video: &HtmlVideoElement, tx: UnboundedSender<Update>) -> Option<Self> {
        let list = video.text_tracks()?;
        let pref = store().ok().and_then(|s| s.get_item(KEY).ok().flatten());
        let _ = video.set_attribute(
            "data-cc-choice",
            if pref.as_deref() == Some("on") {
                "on"
            } else {
                "off"
            },
        );
        sync(video, false);
        let v = video.clone();
        let listener = Closure::wrap(Box::new(move |e: web_sys::Event| {
            let native = super::direct(&v)
                || v.has_attribute("data-native-player")
                || super::television::native(&v);
            sync(&v, e.type_() == "change" && native);
            let _ = tx.unbounded_send(Update::State);
        }) as Box<dyn Fn(web_sys::Event)>);
        for event in EVENTS {
            list.add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())
                .ok()?;
        }
        Some(Self { list, listener })
    }
}
impl Drop for Captions {
    fn drop(&mut self) {
        for event in EVENTS {
            let _ = self
                .list
                .remove_event_listener_with_callback(event, self.listener.as_ref().unchecked_ref());
        }
    }
}
