//! The guide is scoped to the player that requested it. No guide lookup
//! is needed to start the decoder. Dropping a job cancels outstanding reads.
use super::*;
use bluefin_universal::{
    protocol::{self, Item, Session},
    service::{Command, Status},
};
use instance::Job;
use serde_json::Value;
use std::sync::{Mutex, Weak};
use uuid::Uuid;

// Bake the shadow once when the logo arrives. Only the visible strokes
// contribute to it, so clear margins stay clear over the movie.
fn guide_logo(mut logo: image::RgbaImage) -> image::RgbaImage {
    use image::Pixel;
    let (w, h) = logo.dimensions();
    let alpha = image::GrayImage::from_fn(w, h, |x, y| image::Luma([logo[(x, y)][3]]));
    let mask = image::imageops::fast_blur(&alpha, (h as f32 * 0.025).max(1.));
    let offset = (h / 60).max(1);
    for (x, y, ink) in logo.enumerate_pixels_mut() {
        if y >= offset && ink[3] != 255 {
            let strength = (u16::from(mask[(x, y - offset)][0]) * 42 / 100) as u8;
            if strength > 0 {
                let mut shadow = image::Rgba([17, 24, 37, strength]);
                shadow.blend(ink);
                *ink = shadow;
            }
        }
    }
    logo
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Segment {
    label: &'static str,
    start: f64,
    end: f64,
}
fn segment(value: &Value, id: Uuid) -> Option<Segment> {
    if let Some(owner) = value.get("ItemId")
        && Uuid::parse_str(owner.as_str()?).ok()? != id
    {
        return None;
    }
    let label = match value["Type"].as_str().unwrap_or("") {
        "Intro" => "Skip intro",
        "Recap" => "Skip recap",
        "Commercial" => "Skip commercial",
        "Outro" => "Skip outro",
        "Preview" => "Skip preview",
        _ => match value["Type"].as_u64()? {
            1 => "Skip commercial",
            2 => "Skip preview",
            3 => "Skip recap",
            4 => "Skip outro",
            5 => "Skip intro",
            _ => return None,
        },
    };
    let start = value["StartTicks"].as_u64()? as f64 / 1e7;
    let end = value["EndTicks"].as_u64()? as f64 / 1e7;
    (start < end).then_some(Segment { label, start, end })
}
fn active(markers: &[Segment], position: f64, duration: f64) -> Option<Segment> {
    markers
        .iter()
        .copied()
        .find(|m| m.start <= position && position < m.end && m.end <= duration)
}
/// The server returns at most one item on either side, filtered for this
/// account. A partial response must never select a different show's item.
#[derive(Default)]
struct Neighbors {
    previous: Option<Item>,
    next: Option<Item>,
}

fn neighbors(mut page: Value, id: Uuid, series: Uuid) -> Neighbors {
    let Some(rows) = page["Items"].as_array_mut().filter(|r| r.len() <= 3) else {
        return Neighbors::default();
    };
    let mut items = [None, None, None];
    for (slot, row) in items.iter_mut().zip(rows) {
        *slot = serde_json::from_value::<Item>(row.take()).ok().filter(|item| {
            !item.id.is_nil() && item.kind == "Episode" && item.series_id == Some(series)
        });
    }
    let Some(index) = items.iter().position(|item| item.as_ref().is_some_and(|i| i.id == id)) else {
        return Neighbors::default();
    };
    let mut other = |i: usize| items.get_mut(i).and_then(Option::take).filter(|item| item.id != id);
    Neighbors {
        previous: index.checked_sub(1).and_then(&mut other),
        next: other(index + 1),
    }
}
async fn get(
    session: &Session,
    path: String,
    mut args: Vec<(&str, String)>,
) -> Result<Value, String> {
    args.push(("UserId", session.user.to_string()));
    protocol::request(&session.base, &session.token, "GET", &path, &args, None).await
}
fn job<T: Send + 'static>(
    future: impl std::future::Future<Output = Result<T, String>> + instance::Runnable + 'static,
    cx: &mut Context<Bluefin>,
) -> Option<Job<T>> {
    let mut task = instance::run(future);
    task.notify_on_completion(cx);
    Some(task)
}
fn take<T>(task: &mut Option<Job<T>>) -> Option<Result<T, String>> {
    let result = task.as_ref()?.poll()?;
    *task = None;
    Some(result)
}
#[derive(Default, Copy, Clone, PartialEq)]
enum Panel {
    #[default]
    Closed,
    More,
    Seasons,
    Episodes,
    Cast,
    Information,
}
fn control_opacity(elapsed: f64, menu: bool, reduced: bool) -> f32 {
    let delay = if menu { 12_000. } else { 4_000. };
    if elapsed <= delay {
        return 1.;
    }
    if reduced {
        return 0.;
    }
    (1. - (elapsed - delay) / 220.).clamp(0., 1.) as f32
}
fn control_deadline(activity: f64, now: f64, menu: bool) -> f64 {
    let due = activity + if menu { 12_000. } else { 4_000. };
    if due > now { due } else { now + 16. }
}
#[cfg(target_family = "wasm")]
mod browser_menu {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = r#"
        export function playerLogo(bytes) { return URL.createObjectURL(new Blob([bytes],{type:"image/png"})) }
        export function releaseLogo(src) { URL.revokeObjectURL(src) }
        export function playerLevels(video, choice) {
            const hls = video.__bluefinHls
            if (!hls?.levels?.length) return "[]"
            if (choice >= -1 && choice < hls.levels.length) hls.nextLevel = choice
            const label = (index,name) => [(index === (hls.autoLevelEnabled ? -1 : hls.manualLevel) ? "✓ " : "") + name, "level:" + index]
            return JSON.stringify([label(-1, "Auto"), ...hls.levels.map((l,i) => {
                const rate = l.bitrate ? (l.bitrate/1e6).toFixed(2)+" Mbps" : ""
                return label(i,[l.height?l.height+"p":"",rate].filter(Boolean).join(" · ")||"Stream "+(i+1))
            })])
        }
    "#)]
    extern "C" {
        #[wasm_bindgen(catch)]
        fn playerLogo(bytes: &[u8]) -> Result<String,JsValue>;
        fn releaseLogo(src: &str);
        #[wasm_bindgen(catch)]
        pub(super) fn playerLevels(video: &web_sys::HtmlVideoElement, choice: i32) -> Result<String,JsValue>;
    }
    pub(super) struct Logo(pub String);
    impl Logo {
        pub fn new(image: &image::RgbaImage) -> Option<Self> {
            use image::ImageEncoder;
            let mut data=Vec::new();
            image::codecs::png::PngEncoder::new(&mut data).write_image(image.as_raw(), image.width(), image.height(), image::ExtendedColorType::Rgba8).ok()?;
            playerLogo(&data).ok().map(Self)
        }
    }
    impl Drop for Logo {
        fn drop(&mut self) {releaseLogo(&self.0)}
    }
    #[derive(Default)]
    pub(super) struct Menu {
        pub logo: Option<Logo>,
        pub submenu: Option<&'static str>,
        pub saving: Option<super::Job<bool>>,
        pub failed: bool,
    }
}

#[derive(Default)]
pub(super) struct Guide {
    #[cfg(target_family = "wasm")]
    web_action: Option<String>,
    #[cfg(target_family = "wasm")]
    menu: browser_menu::Menu,
    #[cfg(target_family = "wasm")]
    selection: bluefin_universal::playback::Selection,
    #[cfg(target_family = "wasm")]
    edition: Option<String>,
    activity: Option<f64>,
    deadline: Option<f64>,
    owner: Weak<Mutex<Status>>,
    item: Option<Item>,
    markers: Vec<Segment>,
    previous: Option<Item>,
    next: Option<Item>,
    logo: Option<Arc<RenderImage>>,
    load_logo: Option<Job<image::RgbaImage>>,
    load_markers: Option<Job<Vec<Segment>>>,
    load_next: Option<Job<Neighbors>>,
    panel: Panel,
    rows: Vec<Item>,
    people: Vec<String>,
    page: Option<Job<Value>>,
    season: Option<Uuid>,
    offset: usize,
    more: bool,
    failed: bool,
    manual: bool,
}
impl Guide {

    pub(super) fn adjacent(&self, forward: bool) -> Option<&Item> {
        let current = self.item.as_ref().filter(|i| i.kind == "Episode")?;
        let series = current.series_id?;
        let valid = |i: &&Item| {
            i.kind == "Episode" && i.series_id == Some(series) && !i.id.is_nil() && i.id != current.id
        };
        let neighbor = if forward { &self.next } else { &self.previous };
        neighbor.as_ref().filter(valid).or_else(|| {
            let index = self.rows.iter().position(|i| i.id == current.id)?;
            let index = if forward { index.checked_add(1)? } else { index.checked_sub(1)? };
            self.rows.get(index).filter(valid)
        })
    }

    pub(super) fn clear(&mut self, w: &mut Window) {
        if let Some(image) = self.logo.take() {
            let _ = w.drop_image(image);
        }
        let manual = self.manual;
        *self = Self {
            manual,
            ..Default::default()
        };
    }
    fn start(&mut self, item: Item, session: &Session, cx: &mut Context<Bluefin>) {
        if matches!(item.kind.as_str(),"TvChannel" | "Program" | "LiveTvChannel") {
            self.item=Some(item);
            return;
        }
        let id = item.id;
        let s = session.clone();
        self.load_markers = job(
            async move {
                let v = get(
                    &s,
                    format!("MediaSegments/{id}"),
                    vec![(
                        "includeSegmentTypes",
                        "Intro,Recap,Commercial,Outro,Preview".into(),
                    )],
                )
                .await?;
                Ok(v["Items"]
                    .as_array()
                    .or_else(|| v.as_array())
                    .into_iter()
                    .flatten()
                    .take(512)
                    .filter_map(|m| segment(m, id))
                    .collect())
            },
            cx,
        );
        if let Some(series) = item.series_id.filter(|_| item.kind == "Episode") {
            let s = session.clone();
            self.load_next = job(
                async move {
                    let response = get(
                        &s,
                        format!("Shows/{series}/Episodes"),
                        vec![("AdjacentTo", id.to_string()), ("Limit", "3".into())],
                    )
                    .await?;
                    Ok(neighbors(response, id, series))
                },
                cx,
            );
        }
        let s = session.clone();
        let title = item.series_id.unwrap_or(id);
        self.load_logo = job(
            async move {
                super::cinema::decode_logo(protocol::title_logo(&s, title).await?).map(guide_logo)
            },
            cx,
        );
        self.item = Some(item);
    }
    fn open(
        &mut self,
        panel: Panel,
        season: Option<Uuid>,
        offset: usize,
        s: &Session,
        cx: &mut Context<Bluefin>,
    ) {
        self.panel = panel;
        self.page = None;
        self.people.clear();
        self.rows.clear();
        self.failed = false;
        self.season = season;
        self.offset = offset;
        self.more = false;
        let Some(item) = self.item.as_ref() else {
            return;
        };
        let mut args = vec![("StartIndex", offset.to_string()), ("Limit", "50".into())];
        let path = match (panel, item.series_id, season) {
            (Panel::Cast, _, _) => {
                args = vec![("Fields", "People".into())];
                format!(
                    "Users/{}/Items/{}",
                    s.user,
                    item.series_id.unwrap_or(item.id)
                )
            }
            (Panel::Seasons, Some(id), _) => format!("Shows/{id}/Seasons"),
            (Panel::Episodes, Some(id), Some(season)) => {
                args.push(("SeasonId", season.to_string()));
                format!("Shows/{id}/Episodes")
            }
            _ => return,
        };
        let s = s.clone();
        self.page = job(async move { get(&s, path, args).await }, cx);
    }
    fn poll(&mut self) {
        if let Some(Ok(logo)) = take(&mut self.load_logo) {
            #[cfg(target_family = "wasm")]
            { self.menu.logo=browser_menu::Logo::new(&logo); }
            #[cfg(not(target_family = "wasm"))]
            { self.logo = Some(image_for(logo)); }
        }
        if let Some(Ok(markers)) = take(&mut self.load_markers) {
            self.markers = markers;
        }
        if let Some(Ok(next)) = take(&mut self.load_next) {
            self.previous = next.previous;
            self.next = next.next;
        }
        let Some(response) = take(&mut self.page) else {
            return;
        };
        let Ok(page) = response else {
            self.failed = true;
            return;
        };
        if self.panel == Panel::Cast {
            self.people = page["People"]
                .as_array()
                .into_iter()
                .flatten()
                .take(200)
                .filter_map(|p| {
                    let name = p["Name"].as_str()?.trim();
                    let role = p["Role"]
                        .as_str()
                        .or_else(|| p["Type"].as_str())
                        .unwrap_or("");
                    (!name.is_empty()).then(|| {
                        if role.is_empty() {
                            name.into()
                        } else {
                            format!("{name}  ·  {role}")
                        }
                    })
                })
                .collect();
            return;
        }
        let series = self.item.as_ref().and_then(|i| i.series_id);
        let Some(rows) = page["Items"].as_array() else {
            self.failed = true;
            return;
        };
        self.more = rows.len() >= 50
            && page["TotalRecordCount"]
                .as_u64()
                .is_none_or(|n| n as usize > self.offset + 50);
        self.rows = rows
            .iter()
            .take(50)
            .filter_map(|v| serde_json::from_value::<Item>(v.clone()).ok())
            .filter(|i| {
                !i.id.is_nil()
                    && match self.panel {
                        Panel::Seasons => {
                            i.kind == "Season" && i.series_id.or(i.parent_id) == series
                        }
                        Panel::Episodes => {
                            i.kind == "Episode"
                                && i.series_id == series
                                && i.season_id.or(i.parent_id) == self.season
                        }
                        _ => false,
                    }
            })
            .collect();
    }
}

impl Bluefin {
    #[cfg(target_family = "wasm")]
    pub(super) fn queue_video_guide(&mut self, action: String) {
        self.video_guide.web_action = Some(action);
    }
    #[cfg(target_family = "wasm")]
    fn web_guide_action(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.video_guide.web_action.take() else {
            return;
        };
        self.video_guide.menu.submenu=None;
        match action.as_str() {
            "favorite" => {
                let Some(instance::Player::Library(_, session))=&self.player else {return};
                let Some(item)=self.video_guide.item.as_ref() else {return};
                if self.video_guide.menu.saving.is_some() {return;}
                let on = !item.user_data.as_ref().is_some_and(|v| v.is_favorite);
                let s=session.clone();
                let path=format!("Users/{}/FavoriteItems/{}",s.user,item.id);
                self.video_guide.menu.failed=false;
                self.video_guide.menu.saving=job(async move{
                    let result=protocol::request(&s.base,&s.token,if on {"POST"}else{"DELETE"},&path,&[],None).await?;
                    if result["IsFavorite"].as_bool().is_some_and(|saved| saved!=on) { return Err("Not saved".into()) }
                    Ok(on)
                },cx);
            }
            "audio"|"subtitles"|"quality" => {
                self.open_panel(Panel::Closed,None,0,cx);
                self.video_guide.menu.submenu=Some(match action.as_str(){"audio"=>"Audio","subtitles"=>"Subtitle",_=>"Quality"});
            }
            choice if choice.starts_with("level:") => {
                if let Some(v)=self.video_element() && let Ok(index)=choice[6..].parse::<i32>() {
                    let _=browser_menu::playerLevels(&v,index);
                }
                self.open_panel(Panel::Closed,None,0,cx);
            }
            choice if choice.starts_with("track:") => {
                let Some((kind,index))=choice[6..].split_once(':') else{return};
                let Ok(index)=index.parse::<i32>() else {return};
                let Some(instance::Player::Library(service,_))=&self.player else{return};
                let state=service.snapshot();
                let Some(plan)=state.plan else {return};
                if plan.live || state.busy || state.finished || !matches!(kind,"Audio"|"Subtitle")
                    || !self.video_guide.item.as_ref().is_some_and(|i|i.id==plan.item.id)
                    || !(kind=="Subtitle" && index == -1 || plan.tracks.iter().any(|t|t.kind==kind&&t.index==index)) {return}
                let mut selection=plan.selection;
                if kind=="Audio" { selection.audio=Some(index) } else { selection.subtitle=Some(index) }
                selection.start_paused=state.paused;
                selection.position=state.position;
                service.play_edition(plan.item.clone(), selection, plan.media_source.clone());
                self.open_panel(Panel::Closed,None,0,cx);
            }
            "close" => self.open_panel(Panel::Closed, None, 0, cx),
            "more" => self.open_panel(Panel::More, None, 0, cx),
            "seasons" => self.open_panel(Panel::Seasons, None, 0, cx),
            "cast" => self.open_panel(Panel::Cast, None, 0, cx),
            "information" => self.open_panel(Panel::Information, None, 0, cx),
            "autoplay" => {
                self.video_guide.manual = !self.video_guide.manual;
                self.changed(cx);
            }
            "replay" => {
                let Some(instance::Player::Library(service, _)) = &self.player else { return };
                let status = service.snapshot();
                let Some(item) = self.video_guide.item.clone() else { return };
                if status.plan.is_some() || status.busy || status.finished { return }
                let mut selection = self.video_guide.selection;
                selection.position = if status.natural_completion { 0. } else { status.position };
                selection.start_paused = false;
                if let Some(edition) = self.video_guide.edition.clone() {
                    service.play_edition(item, selection, edition);
                } else {
                    service.send(Command::Play(Box::new(item), selection, None));
                }
                self.open_panel(Panel::Closed, None, 0, cx);
            }
            "previous" => {
                if let Some(previous) = self.video_guide.adjacent(false).cloned() {
                    self.choose_episode(previous, w, cx);
                }
            }
            "next" => {
                if let Some(next) = self.video_guide.adjacent(true).cloned() {
                    self.choose_episode(next, w, cx);
                }
            }
            "skip" => {
                if let Some(instance::Player::Library(service, _)) = &self.player {
                    let state = service.snapshot();
                    if let Some(marker) =
                        active(&self.video_guide.markers, state.position, state.duration)
                    {
                        service.send(Command::Seek(marker.end));
                    }
                }
            }
            _ => {
                if let Some(id) = action
                    .strip_prefix("season:")
                    .and_then(|v| Uuid::parse_str(v).ok())
                {
                    if self
                        .video_guide
                        .rows
                        .iter()
                        .any(|r| r.id == id && r.kind == "Season")
                    {
                        self.open_panel(Panel::Episodes, Some(id), 0, cx);
                    }
                } else if let Some(id) = action
                    .strip_prefix("episode:")
                    .and_then(|v| Uuid::parse_str(v).ok())
                {
                    if let Some(item) = self
                        .video_guide
                        .rows
                        .iter()
                        .find(|r| r.id == id && r.kind == "Episode")
                        .cloned()
                    {
                        self.choose_episode(item, w, cx);
                    }
                } else if let Some(offset) = action
                    .strip_prefix("page:")
                    .and_then(|v| v.parse::<usize>().ok())
                {
                    if offset == self.video_guide.offset.saturating_sub(50)
                        || (self.video_guide.more && offset == self.video_guide.offset + 50)
                    {
                        self.open_panel(
                            self.video_guide.panel,
                            self.video_guide.season,
                            offset,
                            cx,
                        );
                    }
                }
            }
        }
    }
    #[cfg(target_family = "wasm")]
    fn web_guide(&self, state: &Status) -> bool {
        let Some(video) = self.video_element() else {
            return false;
        };
        let guide = &self.video_guide;
        let Some(item) = &guide.item else {
            return false;
        };
        let mut rows = Vec::<[String; 2]>::new();
        let row = |label: &str, action: &str| [label.to_owned(), action.to_owned()];
        // Decoder retirement releases its lease, not the title or its guide.
        let plan = state.plan.as_ref().filter(|p| p.item.id == item.id && !state.busy);
        let live = plan.map_or_else(|| self.playing.as_ref().is_some_and(|t| t.shelf == Shelf::Live), |p| p.live);
        let tracks = plan.filter(|p| !live && p.method.reports_to_server()
            && p.tracks.iter().any(|t| matches!(t.kind.as_str(), "Audio" | "Subtitle")));
        if let Some(menu)=guide.menu.submenu {
            rows.push(row("Back","more"));
            if menu=="Quality" {
                let levels=browser_menu::playerLevels(&video,-2).ok()
                    .and_then(|s|serde_json::from_str::<Vec<[String;2]>>(&s).ok()).unwrap_or_default();
                if levels.len()>2 { rows.extend(levels); } else {rows.push(row("One quality available",""));}
            } else if let Some(plan) = tracks {
                let selected=if menu=="Audio" {plan.selection.audio.or_else(||plan.tracks.iter().find(|t|t.kind==menu&&t.is_default==Some(true)).map(|t|t.index))}
                    else {plan.selection.subtitle};
                if menu=="Subtitle" {rows.push(row(if selected.unwrap_or(-1)==-1 {"✓ Off"} else {"Off"},"track:Subtitle:-1"))}
                for t in plan.tracks.iter().filter(|t|t.kind==menu) {
                    let name=if t.display_title.is_empty(){format!("{} · {} {}",menu,t.language,t.codec)}else{t.display_title.clone()};
                    rows.push(row(&format!("{}{name}",if selected==Some(t.index) {"✓ "}else{""}),&format!("track:{menu}:{}",t.index)));
                }
                if rows.len()==1 { rows.push(row("No alternate tracks","")); }
            }
        } else if guide.page.is_some() {
            rows.push(row("Loading…", ""));
        } else if guide.failed {
            rows.push(row("This library couldn’t load the list.", ""));
        } else {
            match guide.panel {
                Panel::More => {
                    if item.series_id.is_some() {
                        rows.push(row("Episodes and seasons", "seasons"));
                    }
                    if !live { rows.push(row("Cast & Crew", "cast")); }
                    if plan.is_some() {
                        rows.push(row("Quality", "quality"));
                        rows.push(row("Playback Information", "information"));
                    }
                    if item.kind == "Episode" {
                        rows.push(row(
                            if guide.manual {
                                "Autoplay next · Off"
                            } else {
                                "Autoplay next · On"
                            },
                            "autoplay",
                        ));
                    }
                }
                Panel::Cast => {
                    rows.push(row("Back", "more"));
                    for person in &guide.people {
                        rows.push(row(person, ""));
                    }
                    if guide.people.is_empty() {
                        rows.push(row("No credits available.", ""));
                    }
                }
                Panel::Information => {
                    rows.push(row("Back", "more"));
                    if let Some(plan) = &state.plan {
                        let method = plan.method.label();
                        rows.push(row(&format!("Playback · {method}"), ""));
                        if video.video_width() > 0 {
                            rows.push(row(&format!("Resolution · {} × {}", video.video_width(), video.video_height()), ""));
                        }
                        for (kind, raw) in [("Video", &state.quality.video_codec), ("Audio", &state.quality.audio_codec)] {
                            let name = match raw.split('.').next().unwrap_or("") {
                                "avc1" | "avc3" => "H.264",
                                "hvc1" | "hev1" => "HEVC",
                                "mp4a" if raw.starts_with("mp4a.40.") => "AAC",
                                "" => continue,
                                _ => raw.as_str(),
                            };
                            rows.push(row(&format!("{kind} · {name}"), ""));
                        }
                        if let Some(bitrate) = state.quality.bitrate {
                            rows.push(row(
                                &format!("Stream · {:.1} Mbps", bitrate as f64 / 1e6),
                                "",
                            ));
                        }
                        rows.push(row("Player · Browser", ""));
                    }
                }
                Panel::Seasons | Panel::Episodes => {
                    rows.push(row(
                        "Back",
                        if guide.panel == Panel::Seasons {
                            "more"
                        } else {
                            "seasons"
                        },
                    ));
                    for item in &guide.rows {
                        let label = if Some(item.id) == guide.item.as_ref().map(|i| i.id) {
                            format!("Playing · {}", item.name)
                        } else {
                            item.name.clone()
                        };
                        rows.push(row(
                            &label,
                            &format!(
                                "{}:{}",
                                if guide.panel == Panel::Seasons {
                                    "season"
                                } else {
                                    "episode"
                                },
                                item.id
                            ),
                        ));
                    }
                    if guide.offset >= 50 {
                        rows.push(row("Previous page", &format!("page:{}", guide.offset - 50)));
                    }
                    if guide.more {
                        rows.push(row("More episodes", &format!("page:{}", guide.offset + 50)));
                    }
                }
                Panel::Closed => {}
            }
        }
        host::television::guide(
            &video,
            &serde_json::json!({
                "title": item.series_name.as_ref().unwrap_or(&item.name),
                "subtitle": if item.series_name.is_some(){Some(&item.name)}else{item.channel_name.as_ref()},
                "logoSrc": guide.menu.logo.as_ref().map(|v|&v.0),
                "open":guide.panel != Panel::Closed || guide.menu.submenu.is_some(),
                "tracks":tracks.is_some(), "live":live, "canFavorite":true,
                "retired":plan.is_none() && !state.busy,
                "completed":state.natural_completion,
                "favorite":item.user_data.as_ref().is_some_and(|d|d.is_favorite),
                "favoriteError":guide.menu.failed,
                "skip":plan.and_then(|_| active(&guide.markers,state.position,state.duration)).map(|s|s.label),
                "next":guide.adjacent(true).is_some(), "previous":guide.adjacent(false).is_some(), "rows":rows
            }),
        )
    }
    pub(super) fn choose_episode(&mut self, item: Item, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(instance::Player::Library(_, session)), Some(current)) =
            (&self.player, &self.playing)
        else {
            return;
        };
        if item.kind != "Episode"
            || item.series_id.is_none()
            || item.series_id != self.video_guide.item.as_ref().and_then(|i| i.series_id)
        {
            return;
        }
        if item.id.to_string() == current.id {
            self.open_panel(Panel::Closed, None, 0, cx);
            return;
        }
        let Some(mut tile) = instance::tile(
            &item,
            current.source_title.clone(),
            Shelf::Series,
            item.season_id,
        ) else {
            return;
        };
        tile.source = current.source.clone();
        let owner = if tile.source == instance::DEVICE {
            &mut self.on_device
        } else {
            &mut self.library
        };
        // The browser may have changed accounts while this view was open.
        if !owner.session.as_ref().is_some_and(|s| {
            s.base == session.base && s.user == session.user && s.token == session.token
        }) {
            return;
        }
        owner.objects.insert(item.id, item.clone());
        #[cfg(target_family = "wasm")]
        {
            // Keep the decoder element, camera, light settings and fullscreen
            // owner. The service retires the old stream before starting this one.
            let Some(instance::Player::Library(service, session)) = &self.player else { return };
            let mut selection = bluefin_universal::playback::Selection::default();
            selection.position = item.user_data.as_ref().map_or(0., |d| d.playback_position_ticks as f64 / 1e7);
            if let Some(gallery) = &self.room.gallery {
                gallery.change_episode(&tile);
            }
            #[cfg(feature = "static-site")]
            if let Some(v) = self.video_element() {
                host::playing(&v, &tile.title, &tile.subtitle, false);
            }
            self.video_guide.clear(w);
            self.video_guide.owner = Arc::downgrade(&service.status);
            self.video_guide.start(item.clone(), session, cx);
            self.video_guide.selection = selection;
            self.playing = Some(tile);
            service.send(Command::Play(Box::new(item), selection, None));
        }
        #[cfg(not(target_family = "wasm"))]
        {
            self.stop(w);
            self.activate(tile, cx);
        }
        self.changed(cx);
    }
    fn open_panel(
        &mut self,
        target: Panel,
        season: Option<Uuid>,
        offset: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(instance::Player::Library(_, s)) = &self.player {
            self.video_guide.open(target, season, offset, s, cx);
            self.changed(cx);
        }
    }
    fn prepare_native_controls(&mut self, cx: &mut Context<Self>) {
        #[cfg(all(
            not(target_family = "wasm"),
            any(target_os = "linux", target_os = "macos", target_os = "windows")
        ))]
        {
            if !self.playing.as_ref().is_some_and(Tile::screen_media) {
                return;
            }
            let now = motion::now();
            let activity = *self.video_guide.activity.get_or_insert(now);
            // A shorter panel deadline replaces a pending reading timer. New
            // activity can reuse an earlier timer, which will recheck the clock.
            let deadline = control_deadline(activity, now, self.video_guide.panel != Panel::Closed);
            let wait = (deadline - now).max(1.).ceil() as u64;
            if self.native_control_opacity(cx) > 0.
                && self
                    .video_guide
                    .deadline
                    .is_none_or(|pending| pending > deadline)
            {
                self.video_guide.deadline = Some(deadline);
                let owner = self.video_guide.owner.clone();
                // Sleep until the deadline, then draw only the brief opacity transition.
                let timer = cx
                    .background_executor()
                    .timer(std::time::Duration::from_millis(wait));
                cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |this, cx| {
                        if owner.ptr_eq(&this.video_guide.owner)
                            && this.video_guide.deadline == Some(deadline)
                        {
                            this.video_guide.deadline = None;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        let _ = cx;
    }
    pub(super) fn native_control_opacity(&self, cx: &App) -> f32 {
        #[cfg(all(
            not(target_family = "wasm"),
            any(target_os = "linux", target_os = "macos", target_os = "windows")
        ))]
        if self.playing.as_ref().is_some_and(Tile::screen_media) {
            return control_opacity(
                motion::now() - self.video_guide.activity.unwrap_or_else(motion::now),
                self.video_guide.panel != Panel::Closed,
                motion::reduced(cx),
            );
        }
        let _ = cx;
        1.
    }
    pub(super) fn video_control_surface(&self, controls: gpui::Div, cx: &App) -> gpui::Div {
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if self.jump_controls.editing() { return controls; }
        let alpha = self.native_control_opacity(cx);
        controls.opacity(alpha).when(alpha <= 0., |d| d.invisible())
    }
    fn native_control_input(&self, surface: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        #[cfg(all(
            not(target_family = "wasm"),
            any(target_os = "linux", target_os = "macos", target_os = "windows")
        ))]
        if self.playing.as_ref().is_some_and(Tile::screen_media) {
            return surface
                .on_mouse_move(cx.listener(|this, _, _, cx| {
                    this.video_guide.activity = Some(motion::now());
                    cx.notify();
                }))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.video_guide.activity = Some(motion::now());
                        cx.notify();
                    }),
                )
                .on_key_down(cx.listener(|this, _, _, cx| {
                    this.video_guide.activity = Some(motion::now());
                    cx.notify();
                }));
        }
        let _ = cx;
        surface
    }
    pub(super) fn playback(
        &mut self,
        w: &mut Window,
        moving: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        #[cfg(target_family = "wasm")]
        self.web_guide_action(w, cx);
        let Some(instance::Player::Library(service, session)) = &self.player else {
            if self.video_guide.item.is_some() {
                self.video_guide.clear(w);
            }
            self.prepare_native_controls(cx);
            let surface = self.playback_surface(w, moving, cx);
            return self.native_control_input(surface, cx);
        };
        let owner = Arc::downgrade(&service.status);
        if !owner.ptr_eq(&self.video_guide.owner) {
            self.video_guide.clear(w);
            self.video_guide.owner = owner;
        }
        let status = service.snapshot();
        if self.video_guide.item.is_none()
            && let Some(plan) = &status.plan
            && (plan.live || matches!(plan.item.kind.as_str(), "Movie" | "Episode" | "MusicVideo" | "Video"))
        {
            self.video_guide.start(plan.item.clone(), session, cx);
        }
        #[cfg(target_family = "wasm")]
        if let Some(plan) = &status.plan
            && self.video_guide.item.as_ref().is_some_and(|item| item.id == plan.item.id)
        {
            self.video_guide.selection = plan.selection;
            if !plan.live && self.video_guide.edition.as_deref() != Some(plan.media_source.as_str()) {
                self.video_guide.edition = Some(plan.media_source.clone());
            }
        }
        self.video_guide.poll();
        #[cfg(target_family="wasm")]
        if let Some(result)=take(&mut self.video_guide.menu.saving) {
            self.video_guide.menu.failed=result.is_err();
            if let Ok(on)=result && let Some(item)=self.video_guide.item.as_mut() {
                item.user_data.get_or_insert_default().is_favorite=on;
                let owner=if self.playing.as_ref().is_some_and(|tile|tile.source==instance::DEVICE){&mut self.on_device}else{&mut self.library};
                if let Some(cached)=owner.objects.get_mut(&item.id) {cached.user_data.get_or_insert_default().is_favorite=on;}
            }
        }
        if status.natural_completion
            && !self.video_guide.manual
            && let Some(next) = self.video_guide.next.take()
        {
            self.choose_episode(next, w, cx);
            return div().size_full();
        }
        let surface = self.playback_surface(w, moving, cx);
        self.prepare_native_controls(cx);
        #[cfg(target_family = "wasm")]
        if self.web_guide(&status) {
            return surface;
        }
        let opacity = self.native_control_opacity(cx);
        let g = &self.video_guide;
        let Some(item) = &g.item else {
            return self.native_control_input(surface, cx);
        };
        let glass = material::guide_glass(self.frame.as_deref(), self.preferences.glass);
        let button = |key: &'static str, label: &'static str| {
            div()
                .id(key)
                .role(gpui::Role::Button)
                .aria_label(label)
                .flex()
                .items_center()
                .justify_center()
                .min_h(px(40.))
                .px_3()
                .rounded_full()
                .cursor_pointer()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .map(material::player_button)
                .bg(glass)
                .child(label)
        };
        let mut bar = div().flex().gap_1().items_center();
        let skip =
            active(&g.markers, status.position, status.duration).filter(|_| status.plan.is_some());
        if let Some(marker) = skip {
            bar = bar.child(button("marker-skip", marker.label).on_click(cx.listener(
                move |this, _, _, _| {
                    if let Some(instance::Player::Library(player, _)) = &this.player {
                        let now = player.snapshot();
                        if active(&this.video_guide.markers, now.position, now.duration)
                            == Some(marker)
                        {
                            player.send(Command::Seek(marker.end));
                        }
                    }
                },
            )));
        }
        if opacity > 0. && g.next.is_some() {
            bar = bar.child(button("play-next", "Next episode").on_click(cx.listener(
                |this, _, w, cx| {
                    if let Some(next) = this.video_guide.next.clone() {
                        this.choose_episode(next, w, cx)
                    }
                },
            )));
        }
        let panel = g.panel;
        let toggle = if panel == Panel::Closed {
            Panel::More
        } else {
            Panel::Closed
        };
        if opacity > 0. {
            bar = bar.child(
                button(
                    "video-more",
                    if panel == Panel::Closed {
                        "More"
                    } else {
                        "Close"
                    },
                )
                .when(panel != Panel::Closed, |d| {
                    d.bg(material::player_selected())
                })
                .on_click(cx.listener(move |this, _, _, cx| this.open_panel(toggle, None, 0, cx))),
            );
        }
        let mut menu = div()
            .absolute()
            .right(px(16.))
            .bottom(px(104.))
            .flex()
            .flex_col()
            .items_end()
            .gap_2()
            .text_color(rgb(material::PLAYER_INK));
        if panel != Panel::Closed && opacity > 0. {
            let mut list = div()
                .id("player-guide")
                .w(px(
                    (f32::from(w.viewport_size().width) - 32.).clamp(180., 415.)
                ))
                .max_h(px((f32::from(w.viewport_size().height) - 190.).max(110.)))
                .overflow_y_scroll()
                .map(material::player_surface)
                .bg(glass)
                .rounded_2xl()
                .p_3()
                .flex()
                .flex_col()
                .gap_1()
                .text_sm();
            let row = |n: usize| {
                div()
                    .id(("guide-item", n))
                    .flex_none()
                    .cursor_pointer()
                    .rounded_lg()
                    .p_3()
                    .map(material::player_row)
            };
            if let Some(logo) = &g.logo {
                list = list.child(
                    img(logo.clone())
                        .w(px(152.))
                        .h(px(60.))
                        .flex_none()
                        .object_fit(ObjectFit::Contain),
                )
            }
            list = list.child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .p_2()
                    .child(item.name.clone()),
            );
            if panel != Panel::More {
                let back = if panel == Panel::Episodes {
                    Panel::Seasons
                } else {
                    Panel::More
                };
                list = list.child(row(0).child("‹  Back").on_click(
                    cx.listener(move |this, _, _, cx| this.open_panel(back, None, 0, cx)),
                ));
            }
            if g.page.is_some() {
                list = list.child("Loading…");
            } else if g.failed {
                list = list.child("This library couldn’t load the list.");
            } else {
                match panel {
                    Panel::More => {
                        for (idx, (name, target)) in [
                            ("Episodes", Panel::Seasons),
                            ("Cast & Crew", Panel::Cast),
                            ("Playback Information", Panel::Information),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if target == Panel::Seasons && item.series_id.is_none() {
                                continue;
                            }
                            list = list.child(row(idx + 1).child(name).on_click(cx.listener(
                                move |this, _, _, cx| this.open_panel(target, None, 0, cx),
                            )));
                        }
                        if item.kind == "Episode" {
                            list = list.child(
                                row(5)
                                    .child(if g.manual {
                                        "Autoplay next    Off"
                                    } else {
                                        "Autoplay next    On"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.video_guide.manual = !this.video_guide.manual;
                                        this.changed(cx)
                                    })),
                            );
                        }
                    }
                    Panel::Cast => {
                        if g.people.is_empty() {
                            list = list.child("No credits available.")
                        }
                        for person in &g.people {
                            list = list.child(div().p_2().flex_none().child(person.clone()))
                        }
                    }
                    Panel::Information => {
                        if let Some(plan) = &status.plan {
                            let q = &status.quality;
                            for value in [
                                format!("Playback    {}", plan.method),
                                format!("Video    {}", q.video_codec),
                                format!("Audio    {}", q.audio_codec),
                                q.bitrate
                                    .map(|v| format!("Stream    {:.1} Mbps", v as f64 / 1e6))
                                    .unwrap_or_default(),
                                format!(
                                    "Player    {}",
                                    if cfg!(target_family = "wasm") {
                                        "Browser"
                                    } else {
                                        "libmpv"
                                    }
                                ),
                            ] {
                                if !value.is_empty() && !value.ends_with(' ') {
                                    list = list.child(div().p_2().flex_none().child(value))
                                }
                            }
                        } else {
                            list = list.child(status.message.clone())
                        }
                    }
                    Panel::Episodes | Panel::Seasons => {
                        if g.rows.is_empty() {
                            list = list.child("No entries available.")
                        }
                        for (index, i) in g.rows.iter().enumerate() {
                            let id = i.id;
                            let name = if i.id == item.id {
                                format!("Playing  ·  {}", i.name)
                            } else {
                                i.name.clone()
                            };
                            let episode = row(index + 1)
                                .when(id == item.id, |d| d.bg(material::player_selected()))
                                .child(name);
                            list =
                                list.child(episode.on_click(cx.listener(move |this, _, w, cx| {
                                    if panel == Panel::Seasons {
                                        this.open_panel(Panel::Episodes, Some(id), 0, cx)
                                    } else if let Some(episode) =
                                        this.video_guide.rows.iter().find(|e| e.id == id).cloned()
                                    {
                                        this.choose_episode(episode, w, cx)
                                    }
                                })));
                        }
                        let season = g.season;
                        for (index, (label, offset)) in [
                            ("Previous page", g.offset.checked_sub(50)),
                            ("More episodes", g.more.then_some(g.offset + 50)),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            if let Some(offset) = offset {
                                list = list.child(row(index + 55).child(label).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.open_panel(panel, season, offset, cx)
                                    }),
                                ))
                            }
                        }
                    }
                    Panel::Closed => {}
                }
            }
            menu = menu.child(list);
        }
        let native = cfg!(all(
            not(target_family = "wasm"),
            any(
                target_os = "linux",
                target_os = "macos",
                target_os = "windows"
            )
        ));
        let pinned =
            panel != Panel::Closed || status.paused || status.natural_completion || skip.is_some();
        let menu = menu.child(bar).when(!native && !pinned, |d| {
            d.opacity(0.).group_hover("cinema", |d| d.opacity(1.))
        });
        self.native_control_input(
            div()
                .size_full()
                .relative()
                .group("cinema")
                .child(surface)
                .when(opacity > 0. || skip.is_some(), |d| {
                    d.child(menu.when(native, |menu| {
                        menu.opacity(if opacity > 0. { opacity } else { 1. })
                    }))
                }),
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn controls_sleep_until_the_deadline_and_shorten_when_a_menu_closes() {
        assert_eq!(control_deadline(100., 300., false), 4100.);
        assert_eq!(control_deadline(100., 899.9, false), 4100.);
        assert_eq!(control_deadline(100., 300., true), 12_100.);
        assert_eq!(control_deadline(2000., 2000., false), 6000.);
        assert_eq!(control_deadline(100., 4110., false), 4126.);
    }
    #[test]
    fn transport_skips_only_known_adjacent_episodes() {
        let series=Uuid::from_u128(40);
        let episode=|n| Item {id:Uuid::from_u128(n),kind:"Episode".into(),series_id:Some(series),..Default::default()};
        let mut guide=Guide::default();
        guide.item=Some(episode(2));guide.rows=vec![episode(1),episode(2),episode(3)];
        assert_eq!(guide.adjacent(false).unwrap().id,Uuid::from_u128(1));
        assert_eq!(guide.adjacent(true).unwrap().id,Uuid::from_u128(3));
        guide.rows.clear();assert!(guide.adjacent(false).is_none());assert!(guide.adjacent(true).is_none());
        guide.next=Some(episode(3));assert_eq!(guide.adjacent(true).unwrap().id,Uuid::from_u128(3));
        guide.next.as_mut().unwrap().series_id=Some(Uuid::from_u128(99));assert!(guide.adjacent(true).is_none());
    }

    #[test]
    fn inactive_transport_and_menus_fade_with_reading_time() {
        assert_eq!(control_opacity(3999., false, false), 1.);
        assert_eq!(control_opacity(4110., false, false), 0.5);
        assert_eq!(control_opacity(4220., false, false), 0.);
        assert_eq!(control_opacity(11_999., true, false), 1.);
        assert_eq!(control_opacity(12_110., true, false), 0.5);
        assert_eq!(control_opacity(12_220., true, false), 0.);
        assert_eq!(control_opacity(0., false, false), 1.);
        assert_eq!(control_opacity(4001., false, true), 0.);
    }
    #[test]
    fn guide_logo_keeps_clear_corners_and_original_ink() {
        let logo = image::RgbaImage::from_fn(100, 60, |x, y| {
            image::Rgba([
                255,
                255,
                255,
                if (40..60).contains(&x) && (10..50).contains(&y) {
                    255
                } else {
                    0
                },
            ])
        });
        let result = guide_logo(logo);
        assert_eq!(result[(50, 30)].0, [255; 4]);
        assert_eq!(result[(0, 0)][3], 0);
        assert!((1..=107).contains(&result[(50, 50)][3]));
    }

    #[test]
    fn prompts_follow_the_current_clock_and_item() {
        let id = Uuid::from_u128(1);
        let mut m =
            json!({"ItemId":id,"Type":"Commercial","StartTicks":10000000,"EndTicks":30000000});
        let list = [segment(&m, id).unwrap()];
        assert_eq!(active(&list, 1., 5.).unwrap().label, "Skip commercial");
        for pos in [0., 3., 5., f64::NAN] {
            assert!(active(&list, pos, 5.).is_none())
        }
        assert!(active(&list, 1., 2.).is_none());
        assert!(segment(&m, Uuid::nil()).is_none());
        m["EndTicks"] = json!(0);
        assert!(segment(&m, id).is_none());
    }
    #[test]
    fn following_requires_current_and_successor_in_order_in_one_show() {
        let (id, series, next) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let mut page = json!({"Items":[{"Id":id,"Type":"Episode","SeriesId":series},{"Id":next,"Type":"Episode","SeriesId":series}]});
        assert_eq!(neighbors(page.clone(), id, series).next.unwrap().id, next);
        assert!(neighbors(page.clone(), next, series).next.is_none());
        assert_eq!(neighbors(page.clone(), next, series).previous.unwrap().id, id);
        assert!(neighbors(page.clone(), id, series).previous.is_none());
        page["Items"][1]["SeriesId"] = json!(Uuid::nil());
        assert!(neighbors(page.clone(), id, series).next.is_none());
    }
}
