//! The expanded video player opens a room after the decoder delivers a picture.
//! The flat player stays available during startup and on unsupported devices.
//! Both presentations share the original media element.
use super::*;
use futures_channel::mpsc::{self, UnboundedSender};
use futures_util::StreamExt;
use host::television::{self, flag};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{HtmlCanvasElement, HtmlElement, HtmlVideoElement};
mod ambient;
mod camera;
mod controls;
use controls::Remote;
pub(crate) use controls::{START_HOME, panel_size, start_on_home};
mod geometry;
mod gpu;
mod gyro;
mod gyro_math;
mod lens;
mod lounge;
mod party;
mod render;
mod show;
mod voice;
mod xr;

pub(super) mod catalog;
pub(super) use catalog::TELEVISIONS;
pub(super) use geometry::PictureFit;
enum Command {
    Remote,
    Restore,
    Close,
    Failed,
    Minimize,
    Light(room::Light),
    Backlight(room::VideoLeds),
    Volume(f32),
    Station(isize),
    Next,
    Lines,
    Curve,
    Rooms(crate::catalog::RoomMode),
}
type Frame = Closure<dyn FnMut(f64, JsValue)>;
// WebKit can synchronously emit presentation events while handling the
// gesture that entered fullscreen or PiP. The listener captures only a Weak.
type Listener = Closure<dyn Fn(web_sys::Event)>;
#[derive(Clone, Copy)]
struct Pinch {
    fingers: [(i32, f32, f32); 2],
    start: f32,
    angle: f32,
    trim: f32,
    zoom: f32,
}
type Drag = (i32, f32, f32, [f32; 2]);
struct Interior {
    plate: Vec<u8>,
    radiance: Option<Vec<u8>>,
    sky: Option<Vec<u8>>,
    bay: Option<Vec<u8>>,
    lunar: Option<Vec<u8>>,
    still: Option<Vec<u8>>,
    vintage: Option<Vec<u8>>,
}
impl Interior {
    async fn load(id: usize, vintage: bool) -> Option<Self> {
        let optional = |needed, name| async move {
            if needed {
                cabinets::resource(name).await.map(Some)
            } else {
                Some(None)
            }
        };
        let plate = cabinets::resource(catalog::PLATES[id]);
        let (plate, radiance, sky, still, vintage, lunar, bay) = futures_util::join!(
            plate,
            cabinets::resource(catalog::RADIANCE[id]),
            optional(
                matches!(id, 0 | 2 | 5),
                if id == 0 {
                    "coast.webp"
                } else {
                    "waterfront.webp"
                },
            ),
            async {
                match id {
                    0 => optional(true, "textiles.webp").await,
                    5 => Some(cabinets::resource("still-life.webp").await),
                    _ => Some(None),
                }
            },
            optional(vintage, "heritage.bin"),
            optional(id == 5, "lunar.bin"),
            optional(
                cfg!(feature = "static-site") && matches!(id, 2 | 5),
                "bay.bin"
            ),
        );
        Some(Self {
            plate: plate?,
            radiance,
            sky: sky?,
            bay: bay?,
            lunar: lunar.flatten(),
            still: still?,
            vintage: vintage?,
        })
    }
}
// GPU submission can precede completion by seconds on a cold shader cache.
// Keep the original video visible during that interval, including room changes.
#[derive(Clone, Copy, PartialEq)]
enum RoomFrame {
    Needed,
    Submitted,
    Visible,
}

struct Scene {
    root: HtmlElement,
    canvas: HtmlCanvasElement,
    layout: Cell<Option<render::Layout>>,
    controls_changed: Cell<bool>,
    video: HtmlVideoElement,
    screen: bool,
    full_idle_pending: Cell<bool>,
    #[cfg(feature = "static-site")]
    primary: bool,
    auto: Cell<bool>,
    preferred: usize,
    tap: Cell<bool>,
    song: Option<crate::sing::Screen>,
    media_title: RefCell<String>,
    picture_size: Cell<(u32, u32)>,
    party: RefCell<Option<Rc<party::Party>>>,
    record: bool,
    art: Option<Arc<RenderImage>>,
    finish: Cell<Option<usize>>,
    first_frame: Cell<RoomFrame>,
    reduced: bool,
    renderer: RefCell<Option<render::Renderer>>,
    xr: RefCell<Option<xr::Session>>,
    gyro: RefCell<gyro::Sensor>,
    gravity: Cell<f32>,
    trim: Cell<f32>,
    callback: RefCell<Option<Frame>>,
    frame: Cell<Option<i32>>,
    decoded: Cell<Option<u32>>,
    on_video: RefCell<Option<Closure<dyn FnMut()>>>,
    dirty: Cell<bool>,
    closed: Cell<bool>,
    daylight: Cell<[f32; 8]>,
    ignition: Cell<Option<f64>>,
    wick_visible: Cell<bool>,
    wick_pending: Cell<bool>,
    manhattan: Cell<(i64, geometry::sky::Uniforms)>,
    profiles: RefCell<Option<Vec<u8>>>,
    bulbs: RefCell<[geometry::fixtures::Settings; 6]>,
    selected_bulb: Cell<usize>,
    fixture_fades: RefCell<[geometry::fixtures::FixtureFades; 6]>,
    rendered_bulbs: Cell<geometry::fixtures::Settings>,
    manual_fade: RefCell<geometry::fixtures::PowerFade>,
    groups: RefCell<controls::Groups>,
    lamp: Cell<[f32; 4]>,
    leds: Cell<room::VideoLeds>,
    faded: Cell<f32>,
    auto_dim: Cell<bool>,
    auto_white: Cell<bool>,
    entered: Cell<f64>,
    on_demand: bool,
    episode: bool,
    credits: Cell<Option<f64>>,
    phase: Cell<show::Phase>,
    curtain: Cell<show::Curtains>,
    drawn_opening: Cell<f32>,
    aisle: Cell<f32>,
    lines: Cell<bool>,
    curve: Cell<bool>,
    fit: Cell<geometry::PictureFit>,
    remote: Remote,
    spin: Cell<f32>,
    target: Cell<f32>,
    kind: Cell<usize>,
    receiver: Cell<bool>,
    last_view: Cell<Option<(camera::Camera, [f32; 5])>>,
    audio: Option<std::rc::Weak<crate::radio_audio::RadioAudio>>,
    movement: RefCell<crate::receiver::instruments::Movement>,
    dials: Cell<[f32; 2]>,
    station: bool,
    knob: Cell<Option<(i32, bool, f32, f32)>>,
    look: Cell<[f32; 2]>,
    eye: Cell<[f32; 3]>,
    zoom: Cell<f32>,
    drag: Cell<Option<Drag>>,
    pull: Cell<Option<(i32, f32)>>,
    pulled: Cell<bool>,
    pinch: Cell<Option<Pinch>>,
    walk_mode: Cell<bool>,
    activity: Cell<f64>,
    last: Cell<f64>,
    tx: UnboundedSender<Command>,
}

impl Scene {
    fn sky_uniforms(&self) -> geometry::sky::Uniforms {
        let id = self.room_id();
        let now = if matches!(id, 2 | 5) {
            js_sys::Date::now() / 1000.
        } else {
            0.
        };
        let mut flame = [0.; 8];
        if id == 5 {
            let clock = motion::now();
            let start = self.ignition.get().unwrap_or_else(|| {
                self.ignition.set(Some(clock));
                clock
            });
            flame = geometry::wick::burn((clock - start) * 0.001, self.reduced);
            if flame[3] == 0. {
                self.wick_visible.set(false);
            }
        }
        ambient::uniforms(
            id,
            now,
            self.daylight.get(),
            &self.manhattan,
            self.reduced,
            flame,
        )
    }
    fn button(&self, key: &str) -> Option<web_sys::Element> {
        self.root
            .query_selector(&format!("[data-key={key}]"))
            .ok()
            .flatten()
    }
    fn status(&self, msg: &str) {
        if let Ok(Some(p)) = self.root.query_selector("p") {
            p.set_text_content(Some(msg));
        }
    }
    fn backlight(&self) -> bool {
        self.screen && self.song.is_none() && self.shutdown() < 1.
    }
    fn tube(&self) -> bool {
        self.screen && self.kind.get() == 0
    }
    fn darkened(&self) -> bool {
        self.auto_dim.get() && self.screen && self.faded.get() == 0.
    }
    fn lighting(&self) -> [f32; 4] {
        let mut light = self.lamp.get();
        light[3] = self.faded.get();
        light
    }
    // Chapters may arrive after the first decoded picture. Read them on
    // media events, not on the display clock. Never enable subtitle tracks.
    fn credit_marker(&self) -> Option<f64> {
        if let Some(start) = self.credits.get() {
            return Some(start);
        }
        use web_sys::{TextTrackKind, TextTrackMode};
        let tracks = self.video.text_tracks()?;
        for track in (0..tracks.length()).filter_map(|i| tracks.get(i)) {
            if !matches!(
                track.kind(),
                TextTrackKind::Chapters | TextTrackKind::Metadata
            ) {
                continue;
            }
            if track.kind() == TextTrackKind::Chapters && track.mode() == TextTrackMode::Disabled {
                track.set_mode(TextTrackMode::Hidden);
            }
            let Some(cues) = track.cues() else {
                continue;
            };
            for i in (0..cues.length()).rev().take(64) {
                let Some(cue) = cues.get(i) else {
                    continue;
                };
                let start = cue.start_time();
                if start > 0.
                    && start < self.video.duration()
                    && (show::credit_label(&cue.id())
                        || (cue.is_instance_of::<web_sys::VttCue>()
                            && show::credit_label(&cue.text())))
                {
                    self.credits.set(Some(start));
                    return Some(start);
                }
            }
        }
        None
    }
    fn update_phase(&self) {
        if !self.on_demand || self.video.ready_state() == 0 {
            return;
        }
        let phase = show::phase(
            self.video.duration(),
            self.video.current_time(),
            self.video.ended(),
            self.credit_marker(),
            self.episode,
        );
        if self.phase.replace(phase) != phase {
            let closing = phase == show::Phase::End;
            self.curtain
                .set(self.curtain.get().change(motion::now(), closing));
            flag(&self.root, "data-credits", phase == show::Phase::Credits);
            flag(&self.root, "data-finale", closing);
            self.wake();
        }
    }
    // In the auditorium the foot-shadow uniform drives the two curtain
    // tracks, projector shutter and a separate aisle lighting circuit.
    fn show_cues(&self) -> [f32; 4] {
        let [opening, shutter] = self.curtain.get().position(motion::now(), self.reduced);
        [opening, shutter, self.aisle.get(), 0.]
    }
    fn transport_state(&self) -> [f32; 4] {
        let playing = !self.video.paused() && self.video.ready_state() >= 2;
        let rps = if self.room_id() == 1 {
            78. / 60.
        } else {
            100. / 180.
        };
        let phase = if self.reduced || self.station || self.screen {
            0.
        } else {
            (self.video.current_time() * rps).fract() as f32
        };
        [
            phase,
            geometry::Receiver::for_room(self.room_id()).is_some() as u8 as f32,
            playing as u8 as f32,
            self.station as u8 as f32,
        ]
    }
    fn instruments(&self) -> [f32; 4] {
        let [tune, volume] = self.dials.get();
        let now = motion::now();
        let target = if self.video.paused()
            || self.video.muted()
            || self.video.ready_state() < 3
            || self.reduced
            || volume <= 0.
        {
            [0.; 2]
        } else {
            self.audio
                .as_ref()
                .and_then(|a| a.upgrade())
                .and_then(|a| a.levels())
                .unwrap_or_else(|| crate::receiver::instruments::simulated(now, volume))
        };
        let [l, r] = self.movement.borrow_mut().update(now, target);
        [l, r, tune, volume]
    }
    fn meter(&self) -> f32 {
        if self.screen {
            f32::from(self.leds.get().level(self.kind.get())) / 50.
        } else {
            0.
        }
    }
    fn match_video(&self) {
        if self.auto.get() && self.screen && !self.follower() && self.video.video_height() > 0 {
            self.kind.set(self.preferred);
        }
    }
    fn lyrics(&self) {
        if let Some(song) = &self.song {
            song.update(&self.root, self.video.current_time());
        }
    }
    fn seated(&self) -> bool {
        !self.walk_mode.get() && self.xr.borrow().is_none() && self.party.borrow().is_none()
    }
    fn room_id(&self) -> usize {
        if self.screen {
            catalog::television_room(self.kind.get())
        } else {
            geometry::era(self.screen, self.kind.get())
        }
    }
    fn raster_scale(&self) -> [f32; 2] {
        if self.remote.browse.get() {
            return [1.; 2];
        }
        if self.tube() {
            let (width, height) = self.picture_dimensions();
            self.fit.get().scale(width, height)
        } else if self.screen && self.kind.get() == 10 {
            let picture = self.picture_aspect();
            self.fit.get().scale_for_screen(picture, picture.max(16. / 9.))
        } else {
            [1.; 2]
        }
    }
    // WebKit reports 0 × 0 while releasing the old source. Only a decoded
    // replacement can change the physical screen's aspect or tube projection.
    fn picture_dimensions(&self) -> (u32, u32) {
        let size = (self.video.video_width(), self.video.video_height());
        if size.0 > 0 && size.1 > 0 && self.video.ready_state() >= 2 {
            self.picture_size.set(size);
        }
        self.picture_size.get()
    }
    fn picture_aspect(&self) -> f32 {
        let (width, height) = self.picture_dimensions();
        if width > 0 && height > 0 {
            width as f32 / height as f32
        } else {
            16. / 9.
        }
    }
    fn theater(&self) -> bool {
        self.screen && self.kind.get() == 2
    }
    fn follower(&self) -> bool {
        self.party.borrow().as_ref().is_some_and(|p| p.follower())
    }
    fn return_to_playback(&self) {
        let opener = ["picture", "lighting", "view", "volume", "remote"].into_iter()
            .filter_map(|key| self.button(key))
            .find(|button| button.get_attribute("aria-expanded").as_deref() == Some("true"));
        self.tray("playback");
        if let Some(button) = opener.and_then(|button| button.dyn_into::<HtmlElement>().ok()) {
            host::focus_in_place(&button);
        }
    }
    fn sync_room_screen(&self) {
        if let Some(b) = self.button("room-screen") {
            let label = b.owner_document().as_ref().and_then(television::room_screen)
                .map(television::RoomScreen::label);
            flag(&b, "hidden", label.is_none());
            if label.is_some() && b.text_content().as_deref() != label {
                b.set_text_content(label);
            }
        }
    }
    fn tray(&self, selected: &str) {
        if selected == "view" {
            self.sync_room_screen();
        }
        television::sync_room_mode(&self.root);
        if let Ok(sections) = self.root.query_selector_all("details.room-advanced[open]") {
            for index in 0..sections.length() {
                if let Some(section) = sections.item(index).and_then(|node| node.dyn_into::<web_sys::Element>().ok()) {
                    let _ = section.remove_attribute("open");
                }
            }
        }
        self.controls_changed.set(true);
        for name in [
            "playback", "picture", "lighting", "view", "volume", "remote",
        ] {
            let on = name == selected;
            if let Ok(Some(t)) = self.root.query_selector(&format!("#room-{name}")) {
                flag(&t, "hidden", !on);
            }
            if let Some(b) = self.button(name) {
                let _ = b.set_attribute("aria-expanded", if on { "true" } else { "false" });
            }
        }
        flag(&self.root, "data-edit", selected != "playback");
        flag(&self.root, "data-remote", selected == "remote");
        if selected == "remote" {
            self.receiver.set(false);
            self.walk_mode.set(false);
            self.reset();
            self.spin.set(0.);
        }
        if selected == "lighting" {
            if let Ok(Some(field)) = self.root.query_selector(".fixtures") {
                flag(&field, "hidden", self.profiles.borrow().is_none());
            }
            self.sync_bulbs();
        }
        if selected == "picture" {
            if let Ok(Some(el)) = self
                .root
                .query_selector("#room-picture [aria-pressed=true]")
            {
                // scrollIntoView also scrolls the outer Safari document. Move only
                // the list, and only when the chosen room is outside its viewport.
                if let Ok(Some(list)) = el.closest(".room-list") {
                    let frame = list.get_bounding_client_rect();
                    let item = el.get_bounding_client_rect();
                    let shift = (item.top() - frame.top()).min(0.)
                        + (item.bottom() - frame.bottom()).max(0.);
                    if shift != 0. {
                        list.set_scroll_top(list.scroll_top() + shift.round() as i32);
                    }
                }
            }
        }
    }
    fn sync(&self) {
        if self.seated() != self.root.has_attribute("data-couch") {
            flag(&self.root, "data-couch", self.seated());
            if self.seated() {
                self.reset();
            }
        }
        if self.theater() != self.root.has_attribute("data-theater") {
            flag(&self.root, "data-theater", self.theater());
            self.reset();
            self.spin.set(0.);
        }
        let names: &[&str] = if self.screen {
            &TELEVISIONS
        } else {
            &catalog::RADIOS
        };
        let name = names[self.kind.get()];
        flag(
            &self.root,
            "data-receiver",
            self.receiver.get() && self.seated(),
        );
        for (key, listen) in [("receiver", true), ("walk", false)] {
            if let Some(b) = self.button(key) {
                flag(
                    &b,
                    "hidden",
                    self.party.borrow().is_some()
                        || if listen {
                            self.room_id() == 4
                        } else {
                            self.room_id() == 1
                        },
                );
                let _ = b.set_attribute(
                    "aria-pressed",
                    if self.seated() && self.receiver.get() == listen {
                        "true"
                    } else {
                        "false"
                    },
                );
            }
        }
        self.sync_remote();
        for key in ["station-prev", "station-next"] {
            if let Some(b) = self.button(key) {
                flag(&b, "hidden", !self.station || self.follower());
            }
        }
        if let Some(b) = self.button("skyline") {
            flag(&b, "hidden", !self.screen || self.kind.get() != 10);
        }
        if let Some(b) = self.button("explore") {
            flag(&b, "hidden", self.party.borrow().is_some());
            b.set_text_content(Some(if self.walk_mode.get() {
                "Sit down"
            } else {
                "Explore"
            }));
        }
        if let Some(b) = self.button("match") {
            let _ = b.set_attribute(
                "aria-pressed",
                if self.auto.get() { "true" } else { "false" },
            );
        }
        self.lyrics();
        if let Ok(Some(list)) = self.root.query_selector(".room-list") {
            if list.child_element_count() == 0 {
                for &index in catalog::order(self.screen) {
                    if let Some(entry) = self
                        .root
                        .owner_document()
                        .and_then(|d| d.create_element("button").ok())
                    {
                        let _ = entry.set_attribute("data-key", &format!("room-{index}"));
                        entry.set_text_content(Some(names[index]));
                        let _ = list.append_child(&entry);
                    }
                }
            }
            for index in 0..names.len() {
                if let Some(entry) = self.button(&format!("room-{index}")) {
                    flag(&entry, "disabled", self.follower());
                    let _ = entry.set_attribute(
                        "aria-pressed",
                        if index == self.kind.get() {
                            "true"
                        } else {
                            "false"
                        },
                    );
                }
            }
        }
        if let Ok(Some(e)) = self.root.query_selector(".name")
            && e.text_content().as_deref() != Some(name)
        {
            e.set_text_content(Some(name));
        }
        if let Some(b) = self.button("raster") {
            flag(
                &b,
                "disabled",
                self.remote.browse.get() || self.remote.off.get(),
            );
            let name = self.fit.get().label();
            if b.get_attribute("data-mode").as_deref() != Some(name) {
                let _ = b.set_attribute("data-mode", name);
                let _ = b.set_attribute(
                    "aria-label",
                    &format!("Media aspect ratio, {name}. Change picture size"),
                );
                if let Ok(Some(label)) = b.query_selector("span") {
                    label.set_text_content(Some(name));
                }
            }
        }
        for key in ["lines", "curve"] {
            if let Some(b) = self.button(key) {
                flag(
                    &b,
                    "hidden",
                    !self.screen || !matches!(self.kind.get(), 0 | 5),
                );
            }
        }
        if let Some(b) = self.button("spin") {
            b.set_text_content(Some(if self.target.get().abs() > 1. {
                "Front"
            } else {
                "Rear"
            }));
        }
        let follower = self.follower();
        if let Some(b) = self.button("play") {
            let _ = b.set_attribute(
                "aria-label",
                if follower {
                    "Synced"
                } else if self.video.paused() {
                    "Play"
                } else {
                    "Pause"
                },
            );
        }
        for key in ["play", "rewind", "forward", "native", "expand"] {
            if let Some(b) = self.button(key) {
                flag(&b, "disabled", follower);
            }
        }
        if let Ok(Some(input)) = self.root.query_selector(".seek input[type=range]") {
            flag(&input, "disabled", follower);
        }
        self.sync_led();
        flag(&self.root, "data-paused", self.video.paused());
        flag(
            &self.root,
            "data-expanded",
            television::expanded(&self.video),
        );
        if !television::expanded(&self.video) {
            flag(&self.root, "data-fill-tv", false);
        }
        if let Some(b) = self.button("zoom-tv") {
            flag(&b, "hidden", television::expanded(&self.video));
        }
        if let Some(b) = self.button("cc") {
            flag(
                &b,
                "disabled",
                !self.video.has_attribute("data-cc-available"),
            );
        }
        television::update_time(&self.root, &self.video);
        for (key, disabled) in [
            ("dim", self.lamp.get()[3] <= 0. || self.darkened()),
            (
                "bright",
                self.lamp.get()[3] >= 1. && (!self.auto_dim.get() || self.faded.get() >= 1.),
            ),
        ] {
            if let Some(b) = self.button(key) {
                flag(&b, "disabled", disabled);
            }
        }
        for (key, on) in [
            ("cc", self.video.has_attribute("data-cc-active")),
            ("lines", self.lines.get()),
            ("curve", self.curve.get()),
            ("fade", self.auto_dim.get()),
            ("auto", self.auto_white.get()),
            ("power", self.lamp.get()[3] > 0. && !self.darkened()),
        ] {
            if let Some(b) = self.button(key) {
                let _ = b.set_attribute("aria-pressed", if on { "true" } else { "false" });
            }
        }
    }
    fn sync_led(&self) {
        if !self.screen {
            return;
        }
        if let Ok(Some(row)) = self.root.query_selector("#room-lighting .bias") {
            flag(&row, "hidden", self.theater());
        }
        if let Ok(Some(title)) = self.root.query_selector("label[for=bf-screen-light]") {
            title.set_text_content(Some(if self.room_id() == 5 {
                "Light strip brightness"
            } else {
                "TV glow"
            }));
        }
        let value = self.leds.get().level(self.kind.get());
        if let Ok(Some(input)) = self.root.query_selector("#bf-screen-light")
            && let Some(slider) = input.dyn_ref::<web_sys::HtmlInputElement>()
        {
            slider.set_disabled(!self.backlight());
            slider.set_value_as_number(f64::from(value));
        }
        if let Ok(Some(label)) = self.root.query_selector("#room-lighting output") {
            label.set_text_content(Some(&format!("{value}%")));
        }
    }
    fn shared(&self, k: &str) {
        use room::Light::*;
        let send = |cmd| {
            let _ = self.tx.unbounded_send(cmd);
        };
        match k {
            "match" if self.screen && self.song.is_none() => {
                self.auto.set(true);
                self.match_video();
                send(Command::Next);
            }
            "reverse" | "next" => {
                self.auto.set(false);
                let step = if k == "next" { 1 } else { -1 };
                let order = catalog::order(self.screen);
                let i = order
                    .iter()
                    .position(|v| *v == self.kind.get())
                    .unwrap_or(0);
                self.kind
                    .set(order[(i as isize + step).rem_euclid(order.len() as isize) as usize]);
                send(Command::Next);
            }
            "power" => {
                // When auto-dim already turned the room dark, one press
                // restores the saved level without toggling it down to zero.
                let restore = self.darkened() && self.lamp.get()[3] > 0.;
                self.auto_dim.set(false);
                if !restore {
                    send(Command::Light(Power));
                }
            }
            "color" | "auto" => {
                if self.darkened() {
                    self.auto_dim.set(false);
                }
                send(Command::Light(if k == "color" { Color } else { Auto }));
            }
            "dim" | "bright" if self.auto_dim.replace(false) => {
                send(Command::Light(FromFade {
                    fraction: self.faded.get(),
                    brighter: k == "bright",
                }));
            }
            "bright" => send(Command::Light(Brighter)),
            "dim" => send(Command::Light(Dim)),
            _ => (),
        }
    }
    fn cancel_frame(&self) {
        if let Some(id) = self.frame.take()
            && let Some(w) = web_sys::window()
        {
            let _ = w.cancel_animation_frame(id);
        }
    }
    fn wake(&self) {
        self.dirty.set(true);
        self.schedule();
    }
    fn schedule(&self) {
        if self.frame.get().is_some() || self.closed.get() {
            return;
        }
        let cb = self.callback.borrow();
        let Some(cb) = cb.as_ref() else {
            return;
        };
        if let Some(xr) = self.xr.borrow().as_ref() {
            self.frame.set(Some(-1));
            xr.request(cb.as_ref());
        } else if let Some(w) = web_sys::window() {
            self.frame
                .set(w.request_animation_frame(cb.as_ref().unchecked_ref()).ok());
        }
    }
    // One pending callback per decoder. Camera and XR input remain
    // display-paced even when a low-frame-rate movie is playing.
    fn wait_video(&self) -> bool {
        if self.decoded.get().is_some() {
            return true;
        }
        let callback = self.on_video.borrow();
        let Some(cb) = callback.as_ref() else {
            return false;
        };
        let id = xr::call(&self.video, "requestVideoFrameCallback", cb.as_ref())
            .ok()
            .and_then(|v| v.as_f64());
        self.decoded.set(id.map(|v| v as u32));
        id.is_some()
    }
    fn finish(self: &Rc<Self>) {
        let id = self.room_id();
        if self.finish.replace(Some(id)) == Some(id) {
            return;
        }
        self.receiver.set(!self.screen);
        self.last_view.take();
        self.reset();
        self.status("Loading room…");
        let weak = Rc::downgrade(self);
        let vintage = id == 0;
        wasm_bindgen_futures::spawn_local(async move {
            let assets = Interior::load(id, vintage).await;
            if let Some(scene) = weak.upgrade() {
                scene.install(id, assets);
            }
        });
    }

    fn install(&self, id: usize, assets: Option<Interior>) {
        if self.closed.get() || self.finish.get() != Some(id) || self.room_id() != id {
            return;
        }
        let ok = assets.is_some_and(|assets| {
            self.renderer
                .borrow_mut()
                .as_mut()
                .is_some_and(|r| r.install(id, assets))
        });
        if !ok {
            if self.screen && self.song.is_none() {
                let _ = self.tx.unbounded_send(Command::Failed);
            } else {
                self.status("Couldn’t display that room. Choose another room to retry.");
            }
            return;
        }
        self.entered.set(motion::now());
        self.curtain.set(show::Curtains {
            at: self.entered.get(),
            closing: self.phase.get() == show::Phase::End,
            ..Default::default()
        });
        self.faded.set(self.lamp.get()[3]);
        self.first_frame.set(RoomFrame::Needed);
        let _ = self.root.remove_attribute("data-interior");
        if self.screen && self.song.is_none() {
            flag(&self.video, "data-room-warming", true);
            flag(&self.root, "data-warming", true);
        }
        self.status("");
        self.wake();
    }
    fn full_video(&self) -> bool {
        self.root.has_attribute("data-full-video")
    }

    fn set_full_video(self: &Rc<Self>, full: bool) {
        if full == self.full_video() {
            return;
        }
        // Keep the room, camera and real decoder mounted. The transparent
        // canvas remains the gesture target, with the transport above it.
        self.drag.set(None);
        self.pinch.set(None);
        self.tap.set(false);
        self.tray("playback");
        self.activity.set(motion::now());
        flag(&self.root, "data-idle", false);
        flag(&self.root, "data-full-video", full);
        flag(&self.video, "data-full-video", full);
        self.cancel_frame();
        if full && !self.full_idle_pending.replace(true) {
            // An invisible canvas may stop receiving frame callbacks.
            // Keep transport timing independent of the room renderer.
            let weak = Rc::downgrade(self);
            wasm_bindgen_futures::spawn_local(async move {
                loop {
                    host::delay(500).await;
                    let Some(s) = weak.upgrade() else { return };
                    if s.closed.get() || !s.full_video() {
                        s.full_idle_pending.set(false);
                        return;
                    }
                    if motion::now() - s.activity.get() >= 4000.
                        && s.drag.get().is_none()
                        && !["data-edit", "data-party", "data-seek", "data-guide-open", "data-idle"]
                            .iter().any(|name| s.root.has_attribute(name))
                    {
                        flag(&s.root, "data-idle", true);
                    }
                }
            });
        }
        if let Some(b) = self.button("expand") {
            let label = if full { "Exit full screen" } else { "Full screen" };
            let _ = b.set_attribute("aria-label", label);
            let _ = b.set_attribute("title", label);
            let _ = b.set_attribute("aria-pressed", if full { "true" } else { "false" });
        }
        if full {
            if let Some(id) = self.decoded.take() {
                let _ = xr::call(&self.video, "cancelVideoFrameCallback", &id.into());
            }
            television::full_video(&self.video, true);
        } else {
            television::full_video(&self.video, false);
            self.layout.set(None);
            self.controls_changed.set(true);
            if let Some(renderer) = self.renderer.borrow_mut().as_mut() {
                renderer.refresh_picture();
            }
        }
        host::focus_in_place(&self.root);
        self.sync();
        self.wake();
    }

    fn video_gesture(self: &Rc<Self>, kind: &str, e: &web_sys::PointerEvent) {
        let id = e.pointer_id();
        let (x, y) = (e.client_x() as f32, e.client_y() as f32);
        if kind == "pointerdown" && e.button() == 0 && e.is_primary() {
            let _ = self.canvas.set_pointer_capture(id);
            self.drag.set(Some((id, x, y, self.look.get())));
        } else if let Some((finger, start_x, start_y, _)) = self.drag.get()
            && id == finger && matches!(kind, "pointerup" | "pointercancel" | "lostpointercapture")
        {
            self.drag.set(None);
            if kind != "pointerup" {
                return;
            }
            let (dx, dy) = ((x - start_x).abs(), y - start_y);
            if dy >= (self.canvas.client_height() as f32 * 0.12).clamp(50., 100.) && dy > dx {
                self.set_full_video(false);
            } else if dx < 12. && dy.abs() < 12. {
                self.activity.set(motion::now());
                self.tray("playback");
                flag(&self.root, "data-idle", !self.root.has_attribute("data-idle"));
                self.wake();
            }
        }
    }

    fn redraw(self: &Rc<Self>, at: f64, frame: JsValue) {
        self.frame.set(None);
        if self.closed.get() || (self.screen && self.video.has_attribute("data-native-player")) {
            return;
        }
        if self.full_video() {
            return;
        }
        let elapsed = (at - self.last.replace(at)).clamp(0., 90.) as f32;
        let switching = self.remote.advance(at, self.reduced);
        if switching {
            self.dirty.set(true);
        }
        let delta = self.target.get() - self.spin.get();
        if delta.abs() > 0.0001 {
            self.spin.set(if self.reduced || delta.abs() < 0.003 {
                self.target.get()
            } else {
                self.spin.get() + delta * (1. - (-elapsed / 90.).exp())
            });
            self.dirty.set(true);
        }
        let delay = if self.root.has_attribute("data-edit") || self.root.has_attribute("data-guide-open") { 12_000. } else { 4_000. };
        // A cold shader or room load may outlast the entire idle delay.
        // Start the interval from the first presented room frame.
        let idle = self.root.has_attribute("data-ready")
            && motion::now() - self.activity.get() > delay
            && self.drag.get().is_none()
            && self.pinch.get().is_none()
            && self.pull.get().is_none();
        if idle
            && !self.root.has_attribute("data-party")
            && self.root.query_selector("#bulb-editor:not([hidden])").ok().flatten().is_none()
            && !self.root.has_attribute("data-seek")
            && !self.root.has_attribute("data-jump-edit")
            && !self.root.has_attribute("data-idle")
        {
            let _ = self.root.set_attribute("data-idle", "");
            self.dirty.set(true);
        }
        // Fade only the house circuit. Video, cove lighting and sunlight
        // are independent. Pause restores the chosen pre-show brightness.
        let dim = self.auto_dim.get()
            && self.root.has_attribute("data-ready")
            && motion::now() - self.entered.get() > 480.
            && !self.video.paused();
        let end = self.phase.get() == show::Phase::End;
        let credits = self.phase.get() == show::Phase::Credits && self.auto_dim.get();
        let opening = self.show_cues()[0];
        let presenting = self.theater() && opening != if end { 0. } else { 1. };
        let walking = if !self.theater() || !self.auto_dim.get() {
            0.
        } else if end {
            1.
        } else if credits {
            0.68
        } else {
            0.
        };
        let aisle = self.aisle.get();
        let changing = (walking - aisle).abs() > 0.002 && !self.reduced;
        if walking != aisle {
            self.aisle.set(if changing {
                walking + (aisle - walking) * (-elapsed / 1100.).exp()
            } else {
                walking
            });
            self.dirty.set(true);
        }
        // Draw the exact final curtain position before going idle.
        if self.theater() && (self.drawn_opening.replace(opening) != opening || presenting) {
            self.dirty.set(true);
        }
        let selected = self.lamp.get()[3];
        let target = if end && self.auto_dim.get() {
            1.
        } else if !dim {
            selected
        } else if self.theater() && opening < 0.72 {
            0.45 * selected
        } else if credits {
            selected * if self.theater() { 0.09 } else { 0.17 }
        } else if self.screen && self.song.is_none() {
            0.
        } else {
            0.78 * selected
        };
        let previous = self.faded.get();
        let delta_light = target - previous;
        let mut fading = delta_light.abs() > 0.004 && !self.reduced;
        if !self.auto_dim.get() {
            let (value, active) = self.manual_fade.borrow_mut().step(at, target);
            self.faded.set(value);
            fading = active;
            if value != previous || active { self.dirty.set(true); }
        } else {
            self.manual_fade.borrow_mut().reset(previous);
        }
        if self.auto_dim.get() && delta_light != 0. {
            let t = if end || credits && dim {
                1050.
            } else if dim {
                515.
            } else {
                240.
            };
            self.faded.set(if fading {
                target - delta_light * (-elapsed / t).exp()
            } else {
                target
            });
            if self.auto_dim.get()
                && ((previous == 0.) != (self.faded.get() == 0.)
                    || (previous >= 1.) != (self.faded.get() >= 1.))
            {
                self.sync();
            }
            self.dirty.set(true);
        }
        let (bulbs, fixture_fading) = self.fixture_fades.borrow_mut()[self.room_id()]
            .step(at, self.bulbs.borrow()[self.room_id()]);
        if self.rendered_bulbs.replace(bulbs) != bulbs || fixture_fading {
            self.dirty.set(true);
        }
        let xr = self.xr.borrow();
        // The waterfront remains alive with the film paused. Let the
        // browser suspend animation when the window is out of sight.
        let [yaw, pitch] = self.look.get();
        let river = !self.reduced
            && !self.root.has_attribute("data-loading")
            && match self.room_id() {
                5 => yaw.sin().abs() > 0.52,
                2 => yaw.sin() > 0.55,
                _ => false,
            }
            && pitch.abs() < 0.82;
        // Keep listening to the decoder even while the river or XR needs
        // display-rate draws. A camera redraw is not a new video frame.
        let animate_video = !self.video.paused()
            && if self.screen {
                !self.root.has_attribute("data-display-only") && !self.wait_video()
            } else {
                !self.reduced
            };
        let moving = xr.is_some() || river || animate_video;
        if let Some(renderer) = self.renderer.borrow_mut().as_mut() {
            self.finish();
            // Keep the playing picture in the flat player until the initial
            // room texture is ready. Don't briefly flash an unrelated 3D set.
            if !renderer.has_interior(self.finish.get()) {
                return;
            }
            // Do not fill the queue behind a pipeline still being compiled.
            // No synchronous wait on the browser thread. The next paint uses
            // the current decoder time, even when a seek occurred meanwhile.
            let handoff = self.first_frame.get();
            if handoff == RoomFrame::Submitted && xr.is_none() && renderer.pending() {
                self.schedule();
                return;
            }
            let changed = self.dirty.replace(false);
            if handoff != RoomFrame::Visible
                || xr.is_some()
                || changed
                || river
                || (moving && renderer.needs_frame(self))
                || renderer.moving
                || renderer.needs_refine()
            {
                // Input continues to update the pose while the queue drains.
                // Upload only the newest decoder image once there is space.
                if xr.is_none() && renderer.busy() {
                    self.wake();
                    return;
                }
                renderer.update(self);
                if let Some(session) = xr.as_ref() {
                    renderer.stereo(&frame, session);
                } else {
                    if !renderer.flat(self) {
                        self.wake();
                        return;
                    }
                    if handoff == RoomFrame::Needed && renderer.pending() {
                        self.first_frame.set(RoomFrame::Submitted);
                        self.schedule();
                        return;
                    }
                    if handoff != RoomFrame::Visible {
                        self.first_frame.set(RoomFrame::Visible);
                        flag(&self.video, "data-room-warming", false);
                        flag(&self.root, "data-warming", false);
                        let _ = self.root.set_attribute("data-interior", &self.room_id().to_string());
                    }
                    if !self.root.has_attribute("data-ready") {
                        self.status("");
                        self.entered.set(motion::now());
                        self.activity.set(motion::now());
                        // Publish one control surface in this paint. Waiting for
                        // another UI turn exposed both the flat and room bars.
                        if self.root.is_connected() {
                            television::hide(&self.video);
                        }
                        flag(&self.root, "data-loading", false);
                        flag(&self.root, "data-ready", true);
                        self.wake();
                    }
                }
            }
            if renderer.settling() {
                self.schedule();
            }
        }
        if presenting
            || switching
            || changing
            || fading
            || fixture_fading
            || moving
            || delta.abs() > 0.0001
            || (!idle
                && !self.root.has_attribute("data-idle"))
        {
            self.schedule();
        }
        // A paused decoder supplies no animation callbacks. Refresh only
        // while the candle can be seen, and never throttle camera input.
        if self.wick_visible.get()
            && !self.reduced
            && self.video.paused()
            && !moving
            && !self.wick_pending.replace(true)
        {
            let weak = Rc::downgrade(self);
            wasm_bindgen_futures::spawn_local(async move {
                host::delay(42).await;
                if let Some(room) = weak.upgrade() {
                    room.wick_pending.set(false);
                    if room.wick_visible.get() && room.video.paused() && !room.closed.get() {
                        room.wake();
                    }
                }
            });
        }
    }
    fn walk(&self, forward: f32, right: f32) {
        if self.seated() {
            self.zoom
                .set((self.zoom.get() * forward.exp()).clamp(0.42, 2.9));
            if right != 0. {
                let [yaw, pitch] = self.look.get();
                self.look.set([yaw + right, pitch]);
            }
            return;
        }
        self.eye.set(camera::step(
            self.room_id(),
            self.eye.get(),
            self.look.get()[0],
            forward,
            right,
        ));
    }
    fn look_around(&self) {
        self.tap.set(false);
        if !self.root.has_attribute("data-idle") && !self.root.has_attribute("data-party") {
            self.tray("playback");
            flag(&self.root, "data-idle", true);
        }
    }
    fn switch_seat(&self) {
        if matches!(self.room_id(), 1 | 4) || !self.seated() {
            return;
        }
        self.receiver.set(!self.receiver.get());
        flag(&self.root, "data-fill-tv", false);
        self.reset();
        self.spin.set(0.);
        self.tray("playback");
        self.sync();
        self.wake();
    }
    fn device_hit(&self, x: f32, y: f32) -> Option<camera::Target> {
        if !self.seated() {
            return None;
        }
        let (camera, plane) = self.last_view.take()?;
        let bounds = self.canvas.get_bounding_client_rect();
        let uv = [
            (x - bounds.left() as f32) / bounds.width() as f32,
            (y - bounds.top() as f32) / bounds.height() as f32,
        ];
        let hit = camera.device(
            self.room_id(),
            uv,
            plane,
            self.spin.get(),
            self.receiver.get(),
        );
        self.last_view.set(Some((camera, plane)));
        hit
    }
    fn mark_camera(&self) {
        let [yaw, pitch] = self.look.get();
        let displaced = self.eye.get() != geometry::seat(self.room_id());
        let offset = displaced || self.trim.get().abs() > 0.001 || yaw.abs() + pitch.abs() + (self.zoom.get() - 1.).abs() > 0.001;
        flag(&self.root, "data-offset", offset);
        if offset {
            flag(&self.root, "data-explored", true);
        }
    }
    fn reset(&self) {
        self.knob.set(None);
        gyro::rebase(self);
        self.trim.set(0.);
        self.look.set([0., 0.]);
        self.eye.set(geometry::seat(self.room_id()));
        self.zoom.set(1.);
        self.mark_camera();
        self.pinch.set(None);
        self.drag.set(None);
        self.target.set(0.);
    }
    // Only the chevron owns a pull to the mini player. A vertical drag
    // anywhere on the picture must stay a camera gesture, even near the top.
    fn pull_player(&self, kind: &str, e: &web_sys::PointerEvent) {
        let id = e.pointer_id();
        let y = e.client_y() as f32;
        if kind == "pointerdown" && e.button() == 0 && self.pull.get().is_none() {
            if let Some(b) = self.button("minimize") {
                let _ = b.set_pointer_capture(id);
            }
            self.pulled.set(false);
            self.pull.set(Some((id, y)));
            return;
        }
        let Some((finger, start)) = self.pull.get() else {
            return;
        };
        if id != finger {
            return;
        }
        let distance = (y - start).max(0.);
        if kind == "pointermove" {
            if distance > 8. || self.pulled.get() {
                self.pulled.set(true);
                if !self.reduced {
                    flag(&self.root, "data-pulling", true);
                    let offset = format!("0 {distance}px");
                    let _ = self.root.style().set_property("translate", &offset);
                    if self.video.has_attribute("data-room-plane") {
                        let _ = self.video.style().set_property("translate", &offset);
                    }
                }
            }
        } else if matches!(kind, "pointerup" | "pointercancel" | "lostpointercapture") {
            self.pull.set(None);
            flag(&self.root, "data-pulling", false);
            let _ = self.root.style().remove_property("translate");
            let _ = self.video.style().remove_property("translate");
            if kind == "pointerup"
                && self.pulled.get()
                && distance >= (self.canvas.client_height() as f32 * 0.15).clamp(55., 112.)
            {
                let _ = self.tx.unbounded_send(Command::Minimize);
            }
        }
    }
    fn event(self: &Rc<Self>, event: &web_sys::Event) {
        let kind = event.type_();
        if self.closed.get() {
            return;
        }
        if kind == "visibilitychange" || kind == "pagehide" {
            gyro::rebase(self);
            if kind == "visibilitychange" { return; }
        }
        if self.full_video() {
            if kind.ends_with("fullscreenchange") && !television::expanded(&self.video) {
                self.set_full_video(false);
                return;
            }
            if let Some(e) = event.dyn_ref::<web_sys::KeyboardEvent>()
                && e.key() == "Escape"
            {
                event.prevent_default();
                event.stop_propagation();
                self.set_full_video(false);
                return;
            }
            if event.target().is_some_and(|t| t.is_instance_of::<HtmlCanvasElement>()) {
                if let Some(e) = event.dyn_ref::<web_sys::PointerEvent>() {
                    self.video_gesture(&kind, e);
                }
                event.stop_propagation();
                return;
            }
        }
        if kind == "guidechange" {
            if self.root.has_attribute("data-retired") {
                self.activity.set(motion::now());
                flag(&self.root, "data-idle", false);
            }
            if self.root.has_attribute("data-guide-open") {
                self.tray("playback");
            }
            self.controls_changed.set(true);
            self.dirty.set(true);
            self.wake();
            return;
        }
        if matches!(
            kind.as_str(),
            "resize" | "scroll" | "fullscreenchange" | "webkitfullscreenchange"
        ) {
            self.layout.set(None);
            self.controls_changed.set(true);
            self.wake();
            if kind != "resize"
                || !event
                    .target()
                    .is_some_and(|t| t.is_instance_of::<HtmlVideoElement>())
            {
                if kind.ends_with("fullscreenchange") {
                    self.sync_room_screen();
                    if !self.video.has_attribute("data-native-player") {
                        self.activity.set(motion::now());
                        flag(&self.root, "data-idle", false);
                    }
                    self.sync();
                }
                return;
            }
        }
        // The library owns the decoder across episodes. An empty source is
        // expected on EOF, track changes and retries. Only releasing the
        // player (or explicitly leaving the room) should release the scene.
        if self.screen && self.video.id() == "media" && matches!(kind.as_str(), "emptied" | "error") {
            if kind == "emptied" {
                if let Some(id) = self.decoded.take() {
                    let _ = xr::call(&self.video, "cancelVideoFrameCallback", &id.into());
                }
                self.sync();
                self.wake();
            }
            return;
        }
        if (kind == "error" && !host::playback_failed(&self.video))
            || (kind == "emptied" && self.video.has_attribute("data-hls-managed"))
        {
            return;
        }
        if kind == "pagehide" || kind == "emptied" || kind == "error" {
            party::leave(self);
            if kind != "pagehide" {
                let _ = self.tx.unbounded_send(Command::Close);
            }
            return;
        }
        if self.screen && kind == "seeked" {
            if let Some(renderer) = self.renderer.borrow_mut().as_mut() {
                renderer.refresh_picture();
            }
            self.wake();
        }
        // Adaptive streams may change dimensions between renditions. Keep
        // the selected room and rebuild only the screen for its new ratio.
        // The Automatic action explicitly re-evaluates the selection.
        if matches!(
            kind.as_str(),
            "playing" | "ended" | "pause" | "timeupdate" | "durationchange" | "seeked"
        ) {
            self.update_phase();
        }
        if matches!(kind.as_str(), "timeupdate" | "durationchange") {
            self.lyrics();
            if !self.root.has_attribute("data-idle") {
                television::update_time(&self.root, &self.video);
            }
            if self.screen
                && self.button("cc").is_some_and(|b| {
                    b.has_attribute("disabled") == self.video.has_attribute("data-cc-available")
                        || (b.get_attribute("aria-pressed").as_deref() == Some("true"))
                            != self.video.has_attribute("data-cc-active")
                })
            {
                self.sync();
                self.wake();
            }
            return;
        }
        let key = event
            .target()
            .and_then(|v| v.dyn_into::<web_sys::Element>().ok())
            .and_then(|e| e.closest("[data-key]").ok().flatten())
            .and_then(|e| e.get_attribute("data-key"));
        let send = |cmd| {
            let _ = self.tx.unbounded_send(cmd);
        };
        if kind == "keydown" && event.target()
            .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|target| target.closest(".bar").ok().flatten().is_some())
        {
            self.activity.set(motion::now());
            flag(&self.root, "data-idle", false);
            self.wake();
        }
        if let Some(control) = key.as_deref().filter(|k| k.starts_with("bulb-")) {
            self.activity.set(motion::now());
            flag(&self.root, "data-idle", false);
            self.fixture_event(event, control, &kind);
            return;
        }
        if kind == "pointerdown" && key.is_some() {
            television::highlight(event);
        }
        if key.as_deref() == Some("minimize")
            && kind != "click"
            && let Some(e) = event.dyn_ref::<web_sys::PointerEvent>()
        {
            self.activity.set(motion::now());
            self.pull_player(&kind, e);
            return;
        }
        let surface = event
            .target()
            .is_some_and(|t| t.is_instance_of::<HtmlCanvasElement>());
        let hidden = self.root.has_attribute("data-idle");
        if kind == "lostpointercapture" {
            if let Some(e) = event.dyn_ref::<web_sys::PointerEvent>() {
                let id = e.pointer_id();
                if self.drag.get().is_some_and(|d| d.0 == id)
                    || self
                        .pinch
                        .get()
                        .is_some_and(|p| p.fingers.iter().any(|f| f.0 == id))
                {
                    self.tap.set(false);
                    self.drag.set(None);
                    self.pinch.set(None);
                }
            }
            return;
        }
        if surface
            && self.knob.get().is_none()
            && (kind == "click"
                || (kind == "pointermove"
                    && self.drag.get().is_none()
                    && self.pinch.get().is_none()))
        {
            flag(&self.root, "data-hover", false);
            return;
        }
        if kind == "pointermove"
            && event
                .dyn_ref::<web_sys::PointerEvent>()
                .is_some_and(|e| e.pointer_type() == "mouse")
        {
            flag(&self.root, "data-hover", !surface);
        }
        if kind == "pointermove"
            && !hidden
            && self.knob.get().is_none()
            && self.drag.get().is_none()
            && self.pinch.get().is_none()
            && motion::now() - self.activity.get() < 220.
        {
            return;
        }
        if !matches!(
            kind.as_str(),
            "resize" | "seeked" | "timeupdate" | "pause" | "playing"
        ) && !surface
            && !event.dyn_ref::<web_sys::KeyboardEvent>().is_some_and(|e| {
                matches!(
                    e.key().as_str(),
                    "w" | "a" | "s" | "d" | "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight"
                )
            })
        {
            self.activity.set(motion::now());
            let _ = self.root.remove_attribute("data-idle");
        }
        if let Some(input) = event
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
        {
            event.stop_propagation();
            if key.as_deref() == Some("led-level") {
                if self.backlight() && matches!(kind.as_str(), "input" | "change") {
                    let mut lights = self.leds.get();
                    lights.set_level(self.kind.get(), input.value_as_number() as u8);
                    if self.leds.replace(lights) != lights {
                        let _ = self.tx.unbounded_send(Command::Backlight(lights));
                        self.sync_led();
                        self.wake();
                    }
                    if kind == "change" && self.party.borrow().is_none() {
                        lights.save();
                    }
                }
                return;
            }
            if input.type_() == "range" && !self.follower() && self.video.duration().is_finite() {
                let time = input.value_as_number() / 1000. * self.video.duration();
                match kind.as_str() {
                    "input" | "pointerdown" => {
                        flag(&self.root, "data-seek", true);
                        television::display_time(&self.root, time, self.video.duration());
                    }
                    "change" | "pointercancel" | "pointerup" => {
                        flag(&self.root, "data-seek", false);
                        if kind == "change" {
                            self.video.set_current_time(time);
                        }
                        self.schedule();
                    }
                    _ => (),
                }
            }
            return;
        }
        if let Some(e) = event.dyn_ref::<web_sys::PointerEvent>()
            && surface
        {
            event.stop_propagation();
            let id = e.pointer_id();
            let (x, y) = (e.client_x() as f32, e.client_y() as f32);
            if let Some((contact, volume, start, initial)) = self.knob.get()
                && contact == id
            {
                let travel = x - y - start;
                if kind == "pointerup" || kind == "pointercancel" {
                    self.knob.set(None);
                    if !volume && kind == "pointerup" && travel.abs() > 8. {
                        send(Command::Station(if travel > 0. { 1 } else { -1 }));
                    }
                }
                if volume && kind == "pointermove" {
                    let value = (initial + travel / 145.).clamp(0., 1.);
                    let [t, last] = self.dials.get();
                    self.dials.set([t, value]);
                    send(Command::Volume(value - last));
                    self.wake();
                }
                return;
            }
            if kind == "pointerdown" {
                if e.button() != 0 {
                    return;
                }
                if !self.screen
                    && self.receiver.get()
                    && self.drag.get().is_none()
                    && !self.follower()
                    && let Some(camera::Target::Receiver([dx, dy])) = self.device_hit(x, y)
                    && dx.abs() > 0.136
                    && (dy + if self.room_id() == 1 { 0.176 } else { 0. }).abs() < 0.044
                    && (dx > 0. || self.station)
                {
                    self.knob
                        .set(Some((id, dx > 0., x - y, self.dials.get()[1])));
                    let _ = self.canvas.set_pointer_capture(id);
                    return;
                }
                flag(&self.root, "data-hover", false);
                self.tap
                    .set(self.drag.get().is_none() && self.pinch.get().is_none());
                let _ = self.canvas.set_pointer_capture(id);
                if let Some((first, ax, ay, _)) = self.drag.get()
                    && id != first
                {
                    self.look_around();
                    self.pinch.set(Some(Pinch {
                        fingers: [(first, ax, ay), (id, x, y)],
                        start: (ax - x).hypot(ay - y).max(4.),
                        angle: (ay - y).atan2(ax - x),
                        trim: self.trim.get(),
                        zoom: self.zoom.get(),
                    }));
                    self.drag.set(None);
                } else if self.pinch.get().is_none() {
                    self.drag.set(Some((id, x, y, self.look.get())));
                }
            } else if let Some(mut pinch) = self.pinch.get() {
                if let Some(point) = pinch.fingers.iter_mut().find(|p| p.0 == id) {
                    if kind == "pointermove" {
                        if !self.seated() {
                            // Each finger contributes half of the centroid displacement.
                            let step = 1.2
                                / self
                                    .canvas
                                    .client_width()
                                    .min(self.canvas.client_height())
                                    .max(1) as f32;
                            self.walk((point.2 - y) * step, (x - point.1) * step);
                        }
                        *point = (id, x, y);
                        let [(_, ax, ay), (_, bx, by)] = pinch.fingers;
                        if matches!(*self.gyro.borrow(), gyro::Sensor::Active(_)) {
                            self.trim.set(gyro_math::twist(pinch.trim, pinch.angle, ax - bx, ay - by));
                        }
                        if self.seated() {
                            self.zoom.set(
                                (pinch.zoom * (ax - bx).hypot(ay - by) / pinch.start)
                                    .clamp(0.42, 2.9),
                            );
                        }
                        self.pinch.set(Some(pinch));
                    } else if kind == "pointerup" || kind == "pointercancel" {
                        self.pinch.set(None);
                        // A pinch can continue straight into a one-finger pan.
                        if kind == "pointerup"
                            && let Some(&(other, x, y)) = pinch.fingers.iter().find(|p| p.0 != id)
                        {
                            self.drag.set(Some((other, x, y, self.look.get())));
                            self.tap.set(false);
                        }
                    }
                }
            } else if let Some((contact, ax, ay, [yaw, pitch])) = self.drag.get()
                && id == contact
            {
                // Pixel motion scales with focal length, not the short side
                // of the screen. Rotating the device keeps the same feel.
                let span = self
                    .canvas
                    .client_width()
                    .max(self.canvas.client_height())
                    .max(1) as f32;
                let factor = 1.64 / (span * self.zoom.get().max(1.));
                // A thumb often rolls a few CSS pixels on release. Keep that
                // within the tap gesture, without reducing mouse precision.
                let slop = if e.pointer_type() == "touch" { 10. } else { 4. };
                if matches!(kind.as_str(), "pointermove" | "pointerup")
                    && (ax - x).hypot(ay - y) >= slop
                {
                    if self.tap.get() {
                        self.look_around();
                    }
                    let (sn, cs) = (self.gravity.get() + self.trim.get()).sin_cos();
                    let (dx, dy) = (x - ax, y - ay);
                    self.look.set([
                        (yaw - (cs * dx + sn * dy) * factor) % std::f32::consts::TAU,
                        (pitch - (cs * dy - sn * dx) * factor).clamp(-1.39, 1.39),
                    ]);
                }
                if kind == "pointerup" || kind == "pointercancel" {
                    self.drag.set(None);
                    if self.tap.replace(false) && kind == "pointerup" {
                        // Touch selects the object under the initial contact.
                        // A permitted thumb roll can finish just outside the glass
                        // or start on the wall and end over the screen.
                        let hit = if e.pointer_type() == "touch" {
                            self.device_hit(ax, ay)
                        } else {
                            self.device_hit(x, y)
                        };
                        if !self.screen
                            && self.receiver.get()
                            && !self.follower()
                            && let Some(camera::Target::Receiver([dx, dy])) = hit
                            && dx.abs() < 0.129
                            && (self.room_id() != 1 || dy < -0.11)
                        {
                            host::presentation::toggle(&self.video);
                            self.sync();
                            return;
                        }
                        // A stationary tap on the television hands its original
                        // decoder to the device. Camera drags and receiver taps
                        // retain their existing room actions.
                        if self.screen && !self.receiver.get()
                            && matches!(hit, Some(camera::Target::Television))
                            && self.song.is_none() && !self.follower()
                        {
                            host::presentation::open(&self.video);
                            return;
                        }
                        if matches!(
                            (self.receiver.get(), hit),
                            (false, Some(camera::Target::Receiver(_)))
                                | (true, Some(camera::Target::Television))
                        ) {
                            self.switch_seat();
                            return;
                        }
                        self.tray("playback");
                        flag(&self.root, "data-idle", !hidden);
                        if hidden {
                            self.activity.set(motion::now());
                            self.sync();
                        }
                    }
                }
            }
        }
        // Pointer movement never needs a full transport or menu sync.
        if surface && kind.starts_with("pointer") {
            self.mark_camera();
            self.wake();
            return;
        }
        if let Some(wheel) = event.dyn_ref::<web_sys::WheelEvent>()
            && surface
        {
            wheel.prevent_default();
            self.look_around();
            self.walk((-wheel.delta_y() * 0.0012).clamp(-0.4, 0.4) as f32, 0.);
        }
        if let Some(e) = event.dyn_ref::<web_sys::KeyboardEvent>() {
            e.stop_propagation();
            // Native summary, button and slider behavior keeps keyboard input
            // inside the menu. Camera shortcuts belong to the room surface.
            if key.is_some() && e.key() != "Escape" { return; }
            match e.key().as_str() {
                "w" | "ArrowUp" => self.walk(0.1, 0.),
                "s" | "ArrowDown" => self.walk(-0.1, 0.),
                "a" | "ArrowLeft" => self.walk(0., -0.1),
                "d" | "ArrowRight" => self.walk(0., 0.1),
                "Escape" if self.root.has_attribute("data-party") => {
                    flag(&self.root, "data-party", false)
                }
                "Escape" if self.root.has_attribute("data-edit") => self.return_to_playback(),
                "Escape" if self.screen && television::expanded(&self.video) => {
                    television::collapse(&self.video);
                }
                "Escape" if self.screen && self.song.is_none() => send(Command::Minimize),
                "Escape" => send(Command::Close),
                " " if key.is_some() => return,
                " " if !self.party.borrow().as_ref().is_some_and(|p| p.follower()) => {
                    host::presentation::toggle(&self.video)
                }
                _ => return,
            }
            e.prevent_default();
        }
        if kind == "click"
            && let Some(k) = key.as_deref()
        {
            if party::action(self, k) {
                self.wake();
                return;
            }
            match k {
                "panel-done" => self.return_to_playback(),
                "rooms-on" | "rooms-off" | "rooms-auto" => {
                    send(Command::Rooms(crate::catalog::RoomMode::parse(k.strip_prefix("rooms-"))));
                }
                "close" => send(Command::Close),
                "collapse" => send(Command::Minimize),
                "minimize" => {
                    let keyboard = event
                        .dyn_ref::<web_sys::MouseEvent>()
                        .is_some_and(|e| e.detail() == 0);
                    if !self.pulled.replace(false) || keyboard {
                        send(Command::Minimize);
                    }
                }
                "airplay" => television::airplay(&self.video, &self.root),
                "room-screen" => {
                    self.return_to_playback();
                    television::toggle_room_screen(&self.video);
                }
                key if key.starts_with("room-") && !self.follower() => {
                    if let Ok(index) = key[5..].parse::<usize>()
                        && catalog::order(self.screen).contains(&index)
                    {
                        self.auto.set(false);
                        self.kind.set(index);
                        self.reset();
                        self.tray("playback");
                        send(Command::Next);
                    }
                }
                "match" if !self.follower() => {
                    self.shared(k);
                    self.reset();
                    self.tray("playback");
                }
                "picture" | "view" | "lighting" | "volume" | "remote" => {
                    let active = self.button(k).is_some_and(|b| {
                        b.get_attribute("aria-expanded").as_deref() == Some("true")
                    });
                    self.tray(if active { "playback" } else { k });
                }
                "receiver" | "walk" => {
                    self.walk_mode.set(false);
                    self.receiver.set(k == "receiver");
                    flag(&self.root, "data-fill-tv", false);
                    self.reset();
                    self.spin.set(0.);
                    self.tray("playback");
                }
                "tv-power" | "tv-home" | "tv-play" | "tv-up" | "tv-down" | "tv-left"
                | "tv-right" | "tv-select" | "tv-back"
                    if self.screen =>
                {
                    self.remote_key(k)
                }
                "station-prev" | "station-next" if self.station && !self.follower() => {
                    send(Command::Station(if k == "station-next" { 1 } else { -1 }))
                }
                "zoom-tv" => {
                    self.receiver.set(false);
                    flag(&self.root, "data-fill-tv", true);
                    if !television::expanded(&self.video) && self.party.borrow().is_none() {
                        self.walk_mode.set(false);
                        self.reset();
                        self.spin.set(0.);
                    }
                    television::expand(&self.video);
                }
                #[cfg(feature = "static-site")]
                "tracks" => {
                    if let Ok(event) = web_sys::Event::new("bluefin-tracks") {
                        let _ = self.video.dispatch_event(&event);
                    }
                }
                "cc" => television::captions(&self.video),
                "pip" => {
                    television::pip(&self.video, &self.root);
                    if self.video.has_attribute("data-native-player") {
                        self.set_full_video(false);
                    }
                }
                "rewind" | "forward" if !self.follower() && self.video.duration().is_finite() => {
                    self.video.set_current_time(
                        (self.video.current_time() + television::jump_seconds(&self.root, k))
                            .clamp(0., self.video.duration()),
                    );
                }
                "back-to-room" => {
                    host::presentation::back_to_room(&self.video);
                    flag(&self.root, "data-idle", false);
                    self.activity.set(motion::now());
                }
                // Full screen keeps Bluefin controls. Device player and
                // a direct tap on the 3D TV use the native controls.
                "expand" if self.screen && (!self.follower() || self.full_video()) => {
                    self.set_full_video(!self.full_video());
                }
                "native" if self.screen && !self.follower() => {
                    self.set_full_video(false);
                    host::presentation::open(&self.video);
                }
                "play" if self.remote.browse.get() || self.remote.off.get() => {
                    self.remote_key("tv-play")
                }
                "play" if !self.party.borrow().as_ref().is_some_and(|p| p.follower()) => {
                    host::presentation::toggle(&self.video)
                }
                "fade" => self.auto_dim.set(!self.auto_dim.get()),
                "skyline" if self.kind.get() == 10 => {
                    self.reset();
                    self.look.set([-0.83, 0.]);
                    self.mark_camera();
                    self.tray("playback");
                }
                "home" | "center" => self.reset(),
                "explore" if self.party.borrow().is_none() => {
                    self.walk_mode.set(!self.walk_mode.get());
                    self.reset();
                }
                "spin" => self.target.set(if self.target.get().abs() > 1. {
                    0.
                } else {
                    std::f32::consts::PI
                }),
                "near" => self.walk(0.19, 0.),
                "far" => self.walk(-0.19, 0.),
                "gyro" => gyro::toggle(self),
                "vr" | "ar" => {
                    gyro::stop(self);
                    xr::launch(self, k == "ar");
                }
                "lines" => {
                    self.lines.set(!self.lines.get());
                    send(Command::Lines);
                }
                "raster" if self.screen && !self.remote.browse.get() => {
                    self.fit.set(self.fit.get().next());
                    if let Some(r) = self.renderer.borrow_mut().as_mut() {
                        r.refresh_picture();
                    }
                }
                "curve" => {
                    self.curve.set(!self.curve.get());
                    send(Command::Curve);
                }
                "louder" => send(Command::Volume(0.1)),
                "quieter" => send(Command::Volume(-0.1)),
                _ => self.shared(k),
            }
            if matches!(k, "fade" | "power" | "dim" | "bright" | "auto" | "color") {
                self.save_auto_dim();
            }
        }
        if matches!(kind.as_str(), "wheel" | "keydown" | "click") {
            self.mark_camera();
        }
        if matches!(
            kind.as_str(),
            "click" | "keydown" | "loadedmetadata" | "resize"
        ) {
            self.controls_changed.set(true);
        }
        if kind != "pointermove" {
            self.sync();
        }
        self.wake();
    }
}

const ROOT_EVENTS: &[&str] = &[
    "guidechange",
    "click",
    "change",
    "input",
    "pointerdown",
    "pointermove",
    "pointerup",
    "pointercancel",
    "lostpointercapture",
    "wheel",
    "keydown",
];
const MEDIA_EVENTS: &[&str] = &[
    "playing",
    "webkitendfullscreen",
    "webkitpresentationmodechanged",
    "pause",
    "durationchange",
    "timeupdate",
    "seeked",
    "resize",
    "ended",
    "error",
    "emptied",
];
pub(super) struct Gallery {
    scene: Rc<Scene>,
    listener: Listener,
}
impl Gallery {
    pub(super) fn change_episode(&self, tile: &Tile) {
        let scene = &self.scene;
        party::leave(scene);
        scene.media_title.replace(tile.title.trim().to_lowercase());
        scene.credits.set(show::plan_marker(&tile.plan));
        scene.tray("playback");
        scene.wake();
    }
    pub fn ready(&self) -> bool {
        self.scene.root.has_attribute("data-ready")
    }
    pub fn open(&self, lamp: [f32; 4], leds: room::VideoLeds, white: bool) -> bool {
        let s = &self.scene;
        if !s.video.is_connected()
            || s.closed.get()
            || (host::playback_failed(&s.video) && !(s.screen && s.video.id() == "media"))
            || s.video.get_attribute("data-native-player").as_deref() == Some("inline")
        {
            return false;
        }
        if s.party.borrow().as_ref().is_some_and(|p| p.follower()) {
            return true;
        }
        if s.screen
            && s.video.controls()
            && !s.video.has_attribute("data-native-player")
            && !television::native(&s.video)
        {
            s.video.set_controls(false);
        }
        let changed = s.lamp.replace(lamp) != lamp;
        let balance = s.auto_white.replace(white) != white;
        if s.leds.replace(leds) != leds
            || changed
            || balance
            || s.root.has_attribute("data-expanded") != television::expanded(&s.video)
        {
            s.sync();
            s.wake();
        }
        true
    }
    fn new(
        ui: &Bluefin,
        media: HtmlVideoElement,
        screen: bool,
        record: bool,
        primary: bool,
        tx: UnboundedSender<Command>,
        cx: &Context<Bluefin>,
    ) -> Option<Self> {
        let window = web_sys::window()?;
        let d = window.document()?;
        let root = d
            .create_element("div")
            .ok()?
            .dyn_into::<HtmlElement>()
            .ok()?;
        root.set_id("bf-room");
        root.set_tab_index(-1);
        television::dock(&root, include_str!("../assets/room.html"), true);
        let song = ui.sing.screen();
        if song.is_some() {
            root.set_attribute("data-sing", "").ok()?;
        }
        if screen {
            root.set_attribute("data-tv", "").ok()?;
        }
        if let Some(tile) = ui.playing.as_ref().filter(|t| t.shelf == Shelf::Radio)
            && let Ok(Some(label)) = root.query_selector(".guide span")
        {
            label.set_text_content(Some(&tile.title));
        }
        let canvas = root
            .query_selector("canvas")
            .ok()??
            .dyn_into::<HtmlCanvasElement>()
            .ok()?;
        let scene = Rc::new(Scene {
            root,
            canvas,
            layout: Cell::new(None),
            controls_changed: Cell::new(true),
            video: media.clone(),
            full_idle_pending: Cell::new(false),
            screen,
            #[cfg(feature = "static-site")]
            primary,
            media_title: RefCell::new(ui.playing.as_ref()?.title.trim().to_lowercase()),
            picture_size: Cell::new((media.video_width(), media.video_height())),
            party: Default::default(),
            record,
            art: if record { ui.music.record_art() } else { None },
            finish: Cell::new(None),
            first_frame: Cell::new(RoomFrame::Needed),
            reduced: motion::reduced(cx),
            renderer: Default::default(),
            xr: Default::default(),
            gyro: Default::default(),
            gravity: Cell::new(0.),
            trim: Cell::new(0.),
            callback: Default::default(),
            frame: Cell::new(None),
            decoded: Default::default(),
            on_video: Default::default(),
            dirty: Cell::new(true),
            closed: Cell::new(false),
            profiles: RefCell::default(),
            bulbs: RefCell::new(controls::fixtures()),
            fixture_fades: Default::default(),
            rendered_bulbs: Cell::new(Default::default()),
            manual_fade: Default::default(),
            selected_bulb: Cell::new(0),
            groups: RefCell::new(controls::Groups::load()),
            lamp: Cell::new(ui.room.lamp()),
            leds: Cell::new(ui.room.leds),
            faded: Cell::new(ui.room.lamp()[3]),
            auto_dim: Cell::new(controls::auto_dim()),
            auto_white: Cell::new(ui.room.auto_white),
            entered: Cell::new(0.),
            on_demand: screen && song.is_none() && ui.playing.as_ref()?.shelf != Shelf::Live,
            episode: ui.playing.as_ref()?.shelf == Shelf::Series,
            credits: Cell::new(show::plan_marker(&ui.playing.as_ref()?.plan)),
            phase: Default::default(),
            curtain: Default::default(),
            drawn_opening: Cell::new(0.),
            aisle: Default::default(),
            curve: Cell::new(ui.room.curved),
            fit: Cell::default(),
            remote: Default::default(),
            lines: Cell::new(ui.room.lines),
            spin: Cell::new(0.),
            target: Cell::new(0.),
            kind: Cell::new(catalog::canonical(
                screen,
                if song.is_some() {
                    9
                } else if screen {
                    ui.room.television()
                } else {
                    ui.room
                        .radio_edition
                        .filter(|(base, _)| *base == ui.room.radio_style)
                        .map_or(ui.room.radio_style, |v| v.1)
                },
            )),
            preferred: catalog::canonical(true, ui.room.default_television()),
            tap: Cell::new(false),
            auto: Cell::new(
                screen && song.is_none() && !ui.room.manual && ui.room.edition.is_none(),
            ),
            song,
            receiver: Cell::new(!screen),
            last_view: Cell::new(None),
            audio: match &ui.player {
                Some(instance::Player::Public(player)) => player.3.as_ref().map(Rc::downgrade),
                _ => None,
            },
            dials: Cell::new(ui.receiver_dials()),
            station: ui.playing.as_ref()?.shelf == Shelf::Radio,
            movement: Default::default(),
            knob: Cell::new(None),
            look: Cell::new([0.; 2]),
            eye: Cell::new([0.; 3]),
            daylight: Cell::new([0.; 8]),
            ignition: Cell::new(None),
            wick_visible: Cell::new(false),
            wick_pending: Cell::new(false),
            manhattan: Cell::new((i64::MIN, [0.; geometry::sky::WORDS])),
            zoom: Cell::new(1.),
            drag: Cell::new(None),
            pull: Cell::new(None),
            pulled: Cell::new(false),
            pinch: Cell::new(None),
            walk_mode: Cell::new(false),
            activity: Cell::new(motion::now()),
            last: Cell::new(0.),
            tx,
        });
        let weak = Rc::downgrade(&scene);
        let listener = Listener::new(move |e| {
            if let Some(s) = weak.upgrade() {
                s.event(&e);
            }
        });
        let cb = listener.as_ref().unchecked_ref();
        for name in ROOT_EVENTS {
            scene.root.add_event_listener_with_callback(name, cb).ok()?;
        }
        for name in MEDIA_EVENTS {
            scene
                .video
                .add_event_listener_with_callback(name, cb)
                .ok()?;
        }
        for kind in ["resize", "scroll"] {
            window.add_event_listener_with_callback(kind, cb).ok()?;
            if let Some(viewport) = window.visual_viewport() {
                viewport.add_event_listener_with_callback(kind, cb).ok()?;
            }
        }
        for kind in ["fullscreenchange", "webkitfullscreenchange", "visibilitychange"] {
            d.add_event_listener_with_callback(kind, cb).ok()?;
        }
        window
            .add_event_listener_with_callback("pagehide", cb)
            .ok()?;
        let weak = Rc::downgrade(&scene);
        scene
            .callback
            .replace(Some(Closure::<dyn FnMut(f64, JsValue)>::new(
                move |time, frame| {
                    if let Some(s) = weak.upgrade() {
                        s.redraw(time, frame);
                    }
                },
            )));
        let weak = Rc::downgrade(&scene);
        scene
            .on_video
            .replace(Some(Closure::<dyn FnMut()>::new(move || {
                if let Some(s) = weak.upgrade() {
                    s.decoded.set(None);
                    if let Some(renderer) = s.renderer.borrow_mut().as_mut() {
                        renderer.refresh_picture();
                    }
                    s.wake()
                }
            })));
        d.body()?.append_child(&scene.root).ok()?;
        scene.match_video();
        scene.update_phase();
        scene.reset();
        let clock = Rc::downgrade(&scene);
        wasm_bindgen_futures::spawn_local(async move {
            let mut last_minute = None;
            loop {
                {
                    let Some(room) = clock.upgrade().filter(|room| !room.closed.get()) else {
                        break;
                    };
                    use chrono::{Datelike, Timelike};
                    let utc = (js_sys::Date::now() / 1000.) as i64;
                    let minute = utc.div_euclid(60);
                    if room.screen && room.kind.get() == 10 {
                        if room.manhattan.get().0 != utc {
                            room.wake();
                        }
                    }
                    if last_minute != Some(minute) {
                        last_minute = Some(minute);
                        let now = chrono::Local::now();
                        let options = js_sys::Intl::DateTimeFormat::new(
                            &js_sys::Array::new(),
                            &js_sys::Object::new(),
                        )
                        .resolved_options();
                        let site = js_sys::Reflect::get(&options, &"timeZone".into())
                            .ok()
                            .and_then(|zone| zone.as_string())
                            .and_then(|name| geometry::zone(&name));
                        let sun = geometry::sun(
                            now.ordinal(),
                            if now.date_naive().leap_year() {
                                366
                            } else {
                                365
                            },
                            (now.hour() * 60 + now.minute()) as i32,
                            now.offset().local_minus_utc() / 60,
                            site,
                        );
                        if room.daylight.replace(sun) != sun
                            && (!room.screen || room.kind.get() != 10)
                        {
                            room.wake();
                        }
                    }
                }
                host::delay(5000).await;
            }
        });
        // Keep the decoder and controls usable during the single handoff.
        if primary {
            flag(&scene.root, "data-loading", true);
        }
        scene.sync();
        host::focus_in_place(&scene.root);

        let art = scene.art.clone();
        let first = scene.room_id();
        scene.finish.set(Some(first));
        let weak = Rc::downgrade(&scene);
        wasm_bindgen_futures::spawn_local(async move {
            let build = async {
                let (kit, profiles) = futures_util::join!(
                    cabinets::resource("furnishings.bin"),
                    cabinets::resource("fixtures.bin")
                );
                let kit = kit.ok_or("kit")?;
                if primary && screen {
                    #[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
                        export function firstPicture() {
                            return new Promise(resolve => {
                                const timer = setTimeout(resolve, 180);
                                requestAnimationFrame(() => requestAnimationFrame(() => {
                                    clearTimeout(timer);
                                    resolve();
                                }));
                            });
                        }
                    "#)]
                    extern "C" {
                        #[wasm_bindgen::prelude::wasm_bindgen(js_name = firstPicture)]
                        async fn first_picture();
                    }
                    first_picture().await;
                }
                let s = weak.upgrade().filter(|s| !s.closed.get()).ok_or("closed")?;
                s.profiles.replace(profiles);
                render::Renderer::new(&s.canvas, kit, Vec::new(), art.as_deref(), first).await
            };
            let (result, assets) =
                futures_util::future::join(build, Interior::load(first, first == 0)).await;
            let Some(s) = weak.upgrade().filter(|s| !s.closed.get()) else {
                return;
            };
            if let Ok(renderer) = result {
                s.renderer.replace(Some(renderer));
                if s.room_id() == first {
                    s.install(first, assets);
                } else {
                    s.finish();
                }
                gyro::detect(&s);
                xr::detect(&s);
            } else if s.screen && s.song.is_none() {
                let _ = s.tx.unbounded_send(Command::Failed);
            } else {
                s.status("The 3D room couldn’t load. Return to the player and try again.");
            }
        });
        Some(Self { scene, listener })
    }
}
impl Drop for Gallery {
    fn drop(&mut self) {
        let s = &self.scene;
        s.closed.set(true);
        gyro::stop(s);
        if s.full_video() {
            flag(&s.video, "data-full-video", false);
            television::full_video(&s.video, false);
        }
        host::presentation::back_to_room(&s.video);
        party::leave(s);
        if let Some(session) = s.xr.borrow_mut().take() {
            session.end();
        }
        s.cancel_frame();
        if let Some(id) = s.decoded.take() {
            let _ = xr::call(&s.video, "cancelVideoFrameCallback", &id.into());
        }
        let cb = self.listener.as_ref().unchecked_ref();
        for name in ROOT_EVENTS {
            let _ = s.root.remove_event_listener_with_callback(name, cb);
        }
        for name in MEDIA_EVENTS {
            let _ = s.video.remove_event_listener_with_callback(name, cb);
        }
        if let Some(w) = web_sys::window() {
            for kind in ["resize", "scroll"] {
                let _ = w.remove_event_listener_with_callback(kind, cb);
                if let Some(viewport) = w.visual_viewport() {
                    let _ = viewport.remove_event_listener_with_callback(kind, cb);
                }
            }
            if let Some(d) = w.document() {
                for kind in ["fullscreenchange", "webkitfullscreenchange", "visibilitychange"] {
                    let _ = d.remove_event_listener_with_callback(kind, cb);
                }
            }
            let _ = w.remove_event_listener_with_callback("pagehide", cb);
        }
        if s.pull.get().is_some() {
            let _ = s.video.style().remove_property("translate");
        }
        flag(&s.video, "data-room-warming", false);
        flag(&s.video, "data-room-plane", false);
        flag(&s.video, "data-edge-light", false);
        flag(&s.video, "data-edge-filter", false);
        let _ = s.video.style().remove_property("--bf-plane");
        s.root.remove();
    }
}

impl Bluefin {
    // Opening a room as the player's first view must not add a second
    // Back step. Entering it explicitly from the flat player still does.
    #[cfg(feature = "static-site")]
    pub(super) fn room_separate(&self) -> bool {
        self.room.gallery.as_ref().is_some_and(|g| !g.scene.primary)
    }

    pub(super) fn open_video_room(&mut self, cx: &mut Context<Self>) {
        if self.room.gallery.is_some() {
            return;
        }
        let Some(v) = self.video_element() else {
            return;
        };
        if v.has_attribute("data-plain-player")
            || v.has_attribute("data-native-player")
            || host::playback_failed(&v)
            || v.video_width() == 0
            || v.video_height() == 0
            || v.ready_state() < 2
            || v.ended()
        {
            return;
        }
        if let Some(t) = &self.playing {
            self.room.select_media(t, self.picture_aspect());
        }
        self.start_room(true, cx);
    }

    pub(super) fn open_radio_room(&mut self, cx: &mut Context<Self>) {
        if self.room.gallery.is_none()
            && let Some(instance::Player::Public(p)) = &self.player
            && !p.0.has_attribute("data-plain-player")
            && !host::playback_failed(&p.0)
        {
            self.start_room(true, cx);
        }
    }
    pub(super) fn enter_room(&mut self, cx: &mut Context<Self>) {
        if self.room.gallery.is_none() {
            self.start_room(false, cx);
        }
        if let Some(g) = &self.room.gallery {
            television::launch(&g.scene.video);
            g.scene.tray("picture");
            g.scene.wake();
        }
    }

    pub(super) fn choose_room_mode(&mut self, mode: crate::catalog::RoomMode, cx: &mut Context<Self>) {
        let Some(media) = self.room.gallery.as_ref().map(|g| g.scene.video.clone()).or_else(|| self.video_element()) else { return };
        match host::apply_room_preference(&media, mode) {
            Ok(enabled) => {
                self.preferences.rooms = mode;
                if enabled { self.enter_room(cx); } else {
                    self.room.gallery = None;
                    television::reveal_direct(&media);
                }
                self.changed(cx);
            }
            Err(message) => {
                if let Some(gallery) = &self.room.gallery {
                    if let Ok(Some(label)) = gallery.scene.root.query_selector("p.notice") { label.set_text_content(Some(&message)); }
                } else { television::preference_error(&media, &message); }
            }
        }
    }

    fn start_room(&mut self, primary: bool, cx: &mut Context<Self>) {
        if self.room.gallery.is_some() {
            return;
        }
        let media = match self.player.as_ref() {
            Some(instance::Player::Public(p)) => p.0.clone(),
            _ => {
                let Some(v) = self.video_element() else {
                    return;
                };
                v
            }
        };
        // The current element has already latched its route from the shared
        // preference. The settings screen may still have the previous title’s value.
        if host::direct(&media) || host::room_mode() == crate::catalog::RoomMode::Off {
            return;
        }
        let screen =
            self.playing.as_ref().is_some_and(Tile::screen_media) || self.sing.has_screen();
        let record = self.music.expanded();
        let (tx, mut rx) = mpsc::unbounded();
        self.room.restore_lamp();
        self.room.refresh_light(cx);
        let Some(gallery) = Gallery::new(self, media.clone(), screen, record, primary, tx, cx)
        else {
            flag(&media, "data-plain-player", true);
            television::room_failed(&media);
            return;
        };
        let weak = Rc::downgrade(&gallery.scene);
        self.room.gallery = Some(gallery);
        cx.spawn(async move |owner, cx| {
            while let Some(action) = rx.next().await {
                let Some(scene) = weak.upgrade() else { break };
                if owner
                    .update(cx, |ui, cx| {
                        if !ui
                            .room
                            .gallery
                            .as_ref()
                            .is_some_and(|g| Rc::ptr_eq(&g.scene, &scene))
                        {
                            return;
                        }
                        match action {
                            Command::Rooms(mode) => ui.choose_room_mode(mode, cx),
                            Command::Remote => (),
                            Command::Close | Command::Failed => {
                                if screen || scene.station {
                                    flag(&scene.video, "data-plain-player", true);
                                }
                                if matches!(action, Command::Failed) {
                                    television::room_failed(&scene.video);
                                }
                                ui.room.gallery = None;
                            }
                            Command::Minimize => {
                                television::collapse(&scene.video);
                                flag(&scene.video, "data-plain-player", false);
                                ui.dock_music();
                                ui.changed(cx);
                            }
                            Command::Restore => scene.kind.set(catalog::canonical(
                                screen,
                                if screen {
                                    ui.room.television()
                                } else {
                                    ui.room.radio_style
                                },
                            )),
                            Command::Light(key) => {
                                ui.room.adjust(key);
                                if scene.party.borrow().is_none() {
                                    ui.room.save_lamp();
                                }
                                ui.room.refresh_light(cx);
                                scene.lamp.set(ui.room.lamp());
                                scene.auto_white.set(ui.room.auto_white);
                                scene.sync();
                                scene.wake();
                            }
                            Command::Backlight(lights) => {
                                ui.room.leds = lights;
                                ui.room.halo.clear();
                            }
                            Command::Station(step) => {
                                ui.room.radio_edition =
                                    Some((ui.room.radio_style, scene.kind.get()));
                                ui.step_station(step, cx);
                            }
                            Command::Volume(delta) => {
                                ui.room_volume(delta);
                                scene.dials.set(ui.receiver_dials());
                                scene.wake();
                            }
                            Command::Curve => ui.room.curved = scene.curve.get(),
                            Command::Lines => ui.room.lines = scene.lines.get(),
                            Command::Next if scene.song.is_some() => (),
                            Command::Next => {
                                let index = scene.kind.get();
                                if screen && scene.auto.get() {
                                    ui.room.edition = None;
                                    ui.room.manual = false;
                                } else if screen {
                                    ui.room.choose(index);
                                } else if index < 6 && !scene.station {
                                    ui.room.radio_edition = None;
                                    ui.set_room_radio(index);
                                } else {
                                    ui.room.radio_edition = Some((ui.room.radio_style, index));
                                }
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
}
