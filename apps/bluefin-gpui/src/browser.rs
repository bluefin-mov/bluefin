use super::catalog::{Availability, Shelf, Tile};
use serde_json::Value;
use wasm_bindgen::JsCast;
use web_sys::HtmlVideoElement;
pub fn preferences() -> Result<Availability, String> {
    let err = "Can't read source preferences";
    let store = web_sys::window()
        .ok_or(err)?
        .local_storage()
        .map_err(|_| err)?
        .ok_or(err)?;
    let raw = store
        .get_item("bluefin.freeLibraries.v1")
        .map_err(|_| err)?
        .unwrap_or_else(|| "{}".into());
    let prefs: Value = serde_json::from_str(&raw).map_err(|_| err)?;
    let on = |s: &str| prefs["enabled"] != false && prefs["sourceOverrides"][s] != false;
    Ok(Availability {
        movies: on("blender"),
        music: on("incompetech"),
        hidden: prefs["removedItemIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        live: store
            .get_item("bluefin.freeTV.enabled")
            .map_err(|_| err)?
            .as_deref()
            != Some("false"),
    })
}
pub struct Player(HtmlVideoElement);
impl Player {
    pub fn new(item: &Tile) -> Result<Self, String> {
        let src = if item.shelf == Shelf::Live {
            bluefin_catalog::public_live::channel(&item.id).map(|s| s.stream_url)
        } else {
            item.plan["streamUrl"].as_str()
        }
        .filter(|s| s.starts_with("https://"))
        .ok_or("No playable stream")?;
        let err = "Video playback unavailable";
        let doc = web_sys::window().and_then(|w| w.document()).ok_or(err)?;
        let video: HtmlVideoElement = doc
            .create_element("video")
            .map_err(|_| err)?
            .dyn_into()
            .map_err(|_| err)?;
        if src.contains(".m3u8")
            && video
                .can_play_type("application/vnd.apple.mpegurl")
                .is_empty()
        {
            return Err("This browser needs native HLS playback for this channel.".into());
        }
        video
            .set_attribute(
                "style",
                "position:fixed;inset:80px 2% auto;width:96%;height:calc(100% - 168px);z-index:10",
            )
            .map_err(|_| err)?;
        video.set_attribute("playsinline", "").map_err(|_| err)?;
        video.set_controls(true);
        video.set_autoplay(true);
        video.set_src(src);
        doc.body()
            .ok_or(err)?
            .append_child(&video)
            .map_err(|_| err)?;
        Ok(Self(video))
    }
    pub fn toggle(&self) {
        if self.0.paused() {
            let _ = self.0.play();
        } else {
            let _ = self.0.pause();
        }
    }
    pub fn state(&self) -> (bool, bool, String) {
        (self.0.paused(), self.0.ended(), String::new())
    }
    pub fn frame(&self) -> Option<image::RgbaImage> {
        None
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.pause();
        let _ = self.0.remove_attribute("src");
        self.0.load();
        self.0.remove();
    }
}
