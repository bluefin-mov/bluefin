use super::catalog::{Availability, Shelf, Tile};
use bluefin_universal::{
    public_playback::{Service, Source},
    public_preferences::Preferences,
    service::Command,
};
pub fn preferences() -> Result<Availability, String> {
    let p = Preferences::load()?;
    let on = |s: &str| p.enabled && p.sources.get(s).copied().unwrap_or(true);
    Ok(Availability {
        movies: on("blender"),
        music: on("incompetech"),
        live: p.free_tv,
        hidden: p.removed.into_iter().collect(),
    })
}
pub struct Player(Service);
impl Player {
    pub fn new(item: &Tile) -> Result<Self, String> {
        let source = if item.shelf == Shelf::Live {
            Source::live(&item.id)
        } else {
            Source::library(&item.plan)
        };
        source
            .and_then(|src| Service::start(src, None))
            .map(Self)
            .map_err(|e| e.to_string())
    }
    pub fn toggle(&self) {
        self.0.send(Command::Pause(!self.0.snapshot().paused))
    }
    pub fn state(&self) -> (bool, bool, String) {
        let s = self.0.snapshot();
        (s.paused, s.finished, s.message)
    }
    pub fn frame(&self) -> Option<image::RgbaImage> {
        let frame = self.0.frame()?;
        image::RgbaImage::from_raw(
            frame.size[0].try_into().ok()?,
            frame.size[1].try_into().ok()?,
            frame.rgba,
        )
    }
}
