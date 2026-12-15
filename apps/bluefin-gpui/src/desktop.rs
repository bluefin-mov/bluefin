use super::catalog::{Availability, Shelf, Tile};
use bluefin_universal::{
    public_playback::{Service, Source},
    public_preferences::Preferences,
    service::Command,
};
pub fn preferences() -> Result<Availability, String> {
    let p = Preferences::load()?;
    Ok(Availability {
        enabled: p.enabled,
        live: p.free_tv,
        country: p.country,
        sources: p.sources,
        hidden: p.removed.into_iter().collect(),
        order: p.tab_order,
    })
}
pub fn save_sources(
    enabled: bool,
    live: bool,
    country: &str,
    sources: &std::collections::BTreeMap<String, bool>,
) -> Result<(), String> {
    let mut p = Preferences::load()?;
    p.enabled = enabled;
    p.free_tv = live;
    p.country = country.into();
    p.sources = sources.clone();
    p.save()
}
pub fn save_order(order: &[String]) -> Result<(), String> {
    let mut p = Preferences::load()?;
    p.tab_order = order.to_vec();
    p.save()
}
pub struct Pending(
    std::sync::mpsc::Receiver<Result<serde_json::Value, String>>,
    Option<tokio::task::AbortHandle>,
);
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(job) = self.1.take() {
            job.abort()
        }
    }
}
impl Pending {
    pub fn poll(&self) -> Option<Result<serde_json::Value, String>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err(
                "The source request ended before a response arrived.".into()
            )),
        }
    }
}
pub fn read_book(item: &Tile) -> Result<Pending, String> {
    let input = preferences()?.book_request(item)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| {
                rt.block_on(bluefin_catalog::free_books_http::FreeBookClient::new().read(&input))
                    .map_err(str::to_owned)
            });
        let _ = tx.send(result);
    });
    Ok(Pending(rx, None))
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
pub fn guide() -> Result<Pending, String> {
    if !preferences()?.live {
        return Err("Enable free live TV & radio in Sources to load schedules.".into());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let input = serde_json::json!({"operation":"publicLiveGuide","channelIds":["public-live-ebs","public-live-ebsplus"]});
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| {
                rt.block_on(bluefin_catalog::public_live_guide_http::dispatch(&input))
                    .map_err(str::to_owned)
            });
        let _ = tx.send(result);
    });
    Ok(Pending(rx, None))
}

pub fn edition(input: serde_json::Value) -> Result<Pending, String> {
    use bluefin_catalog::{archive_cover, free_libraries_http::FreeLibraryClient};
    use tokio::runtime::{Builder, Runtime};
    static RUNTIME: std::sync::OnceLock<Result<Runtime, String>> = std::sync::OnceLock::new();
    let rt = RUNTIME
        .get_or_init(|| {
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)?;
    let (tx, rx) = std::sync::mpsc::channel();
    let job = rt.spawn(async move {
        let result = if input["operation"] == "freeLibraryCover" {
            archive_cover::fetch(&input).await.map_err(str::to_owned)
        } else {
            match FreeLibraryClient::new() {
                Ok(client) => client.dispatch(&input).await.map_err(str::to_owned),
                Err(_) => Err("The publisher is unavailable.".into()),
            }
        };
        let _ = tx.send(result);
    });
    Ok(Pending(rx, Some(job.abort_handle())))
}
