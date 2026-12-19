//! Shared lighting controls for receivers and video players. The
//! picture always occupies an unobstructed, aspect-fitted native video plane.
use super::*;
#[cfg(target_family = "wasm")]
mod seat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Display {
    Heritage,
    Studio,
    Tube,
    Panel,
    Theater,
    Plain,
}
impl Display {
    const ALL: [Self; 6] = [
        Self::Heritage,
        Self::Panel,
        Self::Theater,
        Self::Plain,
        Self::Studio,
        Self::Tube,
    ];
    fn for_title(shelf: Shelf, kind: &str, category: &str, aspect: f32) -> Self {
        let tv = |label: &str| {
            [
                "episode",
                "series",
                "show",
                "season",
                "tvchannel",
                "tv shows",
                "live",
                "tv",
                "channel",
            ]
            .iter()
            .any(|name| label.eq_ignore_ascii_case(name))
        };
        if matches!(shelf, Shelf::Live | Shelf::Guide | Shelf::Series) || tv(kind) || tv(category) {
            Self::Heritage
        } else if shelf == Shelf::Movies
            || kind.eq_ignore_ascii_case("movie")
            || category.eq_ignore_ascii_case("film")
            || category.eq_ignore_ascii_case("movie")
        {
            Self::Panel
        } else {
            Self::automatic(aspect)
        }
    }
    fn automatic(aspect: f32) -> Self {
        if aspect < 1.0 {
            Self::Studio
        } else if aspect < 1.56 {
            Self::Heritage
        } else if aspect < 2.0 {
            Self::Panel
        } else {
            Self::Theater
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Heritage => "Tube",
            Self::Studio => "Studio",
            Self::Tube => "CRT",
            Self::Panel => "Flat",
            Self::Theater => "Cinema",
            Self::Plain => "Wide",
        }
    }
}
// A stable field of an interlaced CRT. For video without field metadata the
// SD raster is inferred from height. We do not simulate temporal flicker.
// The fundamental of a periodic Gaussian spot (sigma = 0.335 line pitches)
// is attenuated by the pixel aperture sinc. Fade it out at the sampling
// limit rather than aliasing a subpixel raster into broad moiré bands.
#[derive(Clone, Copy)]
pub(super) struct Raster {
    pub fields: f32,
    pub pitch: f32,
    pub shade: f32,
}
impl Raster {
    pub fn new(source_height: u32, height: f32, density: f32) -> Self {
        let lines = match source_height {
            288 | 576 | 1152 => 288.,
            _ => 240.,
        };
        // Below the original field resolution group adjacent lines into
        // one beam. A minimum of three device samples resolves the bright
        // core and the two shoulders without shimmering or vanishing.
        let fields = f32::min(lines, (height * density.max(1.) / 3.).floor().max(1.));
        let pitch = height.max(1.) / fields;
        let samples = pitch * density.max(1.);
        let aperture = std::f32::consts::PI / samples.max(1.);
        let modulation = 2. * (-2. * (std::f32::consts::PI * 0.335).powi(2)).exp();
        let contrast = modulation * aperture.sin() / aperture;
        let fade = ((samples - 1.7) / 0.65).clamp(0., 1.);
        let shade = (1. - ((1. - contrast) / (1. + contrast)).powf(1. / 2.2)) * fade;
        Self {
            fields,
            pitch,
            shade,
        }
    }
}

// Lengthen only the uninterrupted rail sections. Keep the 4:3 bezel,
// controls and 360 x 270 mm minimum screen in their original proportions.
pub(super) fn extension(ratio: f32) -> (f32, f32) {
    ((0.27 * ratio - 0.36).max(0.), (0.36 / ratio - 0.27).max(0.))
}
// The mesh and front render have a 467 mm frame. The feet are
// 228.4 mm below its centre, before extending the vertical rails.
#[cfg(any(target_family = "wasm", test))]
#[path = "space/foot.rs"]
mod foot;
#[cfg(any(target_family = "wasm", test))]
pub(super) use foot::FOOT;

#[cfg(any(target_family = "wasm", test))]
pub(super) struct Stand {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub shadow_x: f32,
    pub span: f32,
    pub bottom: f32,
    pub rest: f32,
}

#[cfg(any(target_family = "wasm", test))]
fn stand(
    [width, height]: [f32; 2],
    ratio: f32,
    cabinet_width: f32,
    angle: f32,
    zoom: f32,
    offset: [f32; 2],
) -> Stand {
    let (dw, dh) = extension(ratio);
    let (sin, cos) = angle.sin_cos();
    let frame = 0.61 + dw;
    let projected = cos.abs() + 0.52 / frame * sin.abs();
    let fit = (width / projected.max(1.)).min(cabinet_width);
    let foot = (FOOT + dh * 0.5) / frame;
    let rest = cabinet_width * foot;
    let size = (fit * (1. + zoom))
        .min((height * 0.5 + rest) / (2. * foot))
        .max(1.);
    // Rotating changes the projected width. Scale about the feet, never
    // about the middle of the tube. A deliberate move can slide it on the top.
    let travel = width.min(height) * 0.024;
    let bottom = rest
        + (offset[1] * height)
            .clamp(-travel, travel)
            .max(size * 2. * foot - rest - height * 0.5);
    let unit = size / frame;
    Stand {
        x: offset[0].clamp(-0.4, 0.4) * width,
        y: bottom - size * foot,
        size,
        // Feet span -112 to +183 mm on the depth axis.
        shadow_x: unit * 0.0355 * sin,
        span: unit * ((0.544 + dw) * cos.abs() + 0.295 * sin.abs()),
        bottom,
        rest,
    }
}

#[cfg(target_family = "wasm")]
fn contact_shadow(x: f32, y: f32, span: f32) -> gpui::Div {
    // A shared alpha mask keeps the soft penumbra even on implementations
    // that draw GPUI box shadows as solid quads. Only its bounds move.
    static MASK: std::sync::OnceLock<Arc<RenderImage>> = std::sync::OnceLock::new();
    let mask = MASK.get_or_init(|| {
        image_for(image::RgbaImage::from_fn(128, 32, |col, row| {
            let u = ((col as f32 + 0.5) / 64. - 1.).abs();
            let v = (row as f32 + 0.5) / 16. - 1.;
            let falloff = |edge: f32, width: f32, depth: f32| {
                let d = (u - edge).max(0.) / width;
                (-(d * d + (v / depth).powi(2))).exp()
            };
            let alpha = 127. * falloff(0.76, 0.09, 0.16) + 108. * falloff(0.64, 0.19, 0.52);
            image::Rgba([6, 4, 4, alpha as u8])
        }))
    });
    let depth = (span * 0.046).clamp(6., 30.);
    div()
        .absolute()
        .left(px(x - span * 0.60))
        .top(px(y - depth))
        .w(px(span * 1.20))
        .h(px(depth * 2.))
        .child(img(mask.clone()).size_full().object_fit(ObjectFit::Fill))
}

fn aspect(w: f32, h: f32) -> f32 {
    if w > 0. && h > 0. && (w / h).is_finite() {
        w / h
    } else {
        16. / 9.
    }
}
fn fit(width: f32, height: f32, ratio: f32) -> (f32, f32) {
    let w = width.max(1.).min(height.max(1.) * ratio);
    (w, w / ratio)
}

const HUES: [u32; 5] = [0xffa75b, 0x66dbda, 0x939eff, 0xff8f95, 0xe6f1ff];
// A manual change belongs to one TV, even when several share an interior.
// Every TV and the theater surround start with the video backlight on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct VideoLeds {
    level: [u8; 11],
}
impl Default for VideoLeds {
    fn default() -> Self {
        Self { level: [65; 11] }
    }
}
impl VideoLeds {
    pub(super) fn level(self, tv: usize) -> u8 {
        self.level[tv]
    }
    pub(super) fn set_level(&mut self, tv: usize, level: u8) {
        self.level[tv] = level.clamp(1, 100);
    }
}

pub(super) struct Room {
    #[cfg(target_family = "wasm")]
    seat: seat::Seat,
    #[cfg(target_family = "wasm")]
    pub(super) studio: crate::turntable::Studio,
    pub output_help: bool,
    pub environment: listening::Environment,
    #[cfg(target_family = "wasm")]
    pub gallery: Option<crate::space::Gallery>,
    #[cfg(target_family = "wasm")]
    pub radio_style: usize,
    hue: usize,
    level: u8,
    previous: u8,
    pub(super) auto_white: bool,
    daylight: u32,
    clock: Option<gpui::Task<()>>,
    pub(super) leds: VideoLeds,
    pub halo: crate::backlight::Halo,
    current: String,
    automatic: Display,
    view: Display,
    pub(super) manual: bool,
    #[cfg(target_family = "wasm")]
    pub(super) edition: Option<usize>,
    #[cfg(target_family = "wasm")]
    pub(super) radio_edition: Option<(usize, usize)>,
    pub(super) lines: bool,
    #[cfg(target_family = "wasm")]
    pub(super) curved: bool,
    pub meters: bool,
    #[cfg(target_family = "wasm")]
    pub hiss: bool,
}
impl Default for Room {
    fn default() -> Self {
        Self {
            #[cfg(target_family = "wasm")]
            seat: Default::default(),
            environment: Default::default(),
            #[cfg(target_family = "wasm")]
            gallery: None,
            #[cfg(target_family = "wasm")]
            radio_style: 4,
            hue: 0,
            level: 3,
            previous: 3,
            daylight: HUES[0],
            auto_white: true,
            clock: None,
            leds: VideoLeds::default(),
            halo: Default::default(),
            #[cfg(target_family = "wasm")]
            studio: Default::default(),
            output_help: false,
            current: String::new(),
            automatic: Display::Panel,
            view: Display::Panel,
            manual: false,
            #[cfg(target_family = "wasm")]
            edition: None,
            #[cfg(target_family = "wasm")]
            radio_edition: None,
            lines: true,
            #[cfg(target_family = "wasm")]
            curved: true,
            meters: true,
            #[cfg(target_family = "wasm")]
            hiss: true,
        }
    }
}
impl Tile {
    pub(super) fn screen_media(&self) -> bool {
        self.shelf == Shelf::Live || self.shelf.cinema() || self.plan["item"]["kind"] == "movie"
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Light {
    Power,
    Dim,
    Color,
    Brighter,
    #[cfg(any(target_family = "wasm", test))]
    FromFade {
        fraction: f32,
        brighter: bool,
    },
    Auto,
}
impl Room {
    pub(crate) fn adjust(&mut self, key: Light) {
        match key {
            Light::Power => {
                if self.level == 0 {
                    self.level = self.previous
                } else {
                    self.previous = self.level;
                    self.level = 0
                }
            }
            Light::Dim => self.level = self.level.saturating_sub(1),
            Light::Brighter => self.level = (self.level + 1).min(5),
            #[cfg(any(target_family = "wasm", test))]
            Light::FromFade { fraction, brighter } => {
                // The first manual step leaves automatic dimming. Choose the
                // next detent in the requested direction from the *visible*
                // intensity, including during a playback fade.
                let scaled = fraction.clamp(0., 1.) * 5.;
                self.level = if brighter {
                    (scaled.floor() as u8 + 1).min(5)
                } else {
                    (scaled.ceil() as u8).saturating_sub(1)
                };
            }
            Light::Color => {
                self.auto_white = false;
                self.hue = (self.hue + 1) % HUES.len();
                self.level = self.level.max(1);
            }
            Light::Auto => {
                self.auto_white = !self.auto_white;
                self.clock = None;
                if self.auto_white && self.level == 0 {
                    self.level = self.previous;
                }
            }
        }
    }

    // Local wall clock only. No location, account or smart-home access.
    fn white_at(minute: u32) -> u32 {
        let points = [
            (0, 0xff8a3a_u32),
            (330, 0xff8a3a),
            (420, HUES[0]),
            (600, 0xffdec1),
            (780, 0xfff4ea),
            (960, 0xffe3cb),
            (1170, HUES[0]),
            (1350, 0xff8a3a),
            (1440, 0xff8a3a),
        ];
        for pair in points.windows(2) {
            let ((start, a), (end, b)) = (pair[0], pair[1]);
            if minute <= end {
                let f = (minute - start) as f32 / (end - start) as f32;
                let t = f * f * (3. - 2. * f);
                let blend = |shift: u32| {
                    let value = |v: u32| ((v >> shift) & 255) as f32;
                    ((value(a) * (1. - t) + value(b) * t).round() as u32) << shift
                };
                return blend(16) | blend(8) | blend(0);
            }
        }
        HUES[0]
    }
    pub fn refresh_light(&mut self, cx: &mut Context<Bluefin>) {
        if !self.auto_white || self.level == 0 || self.clock.is_some() {
            return;
        }
        use chrono::Timelike;
        let now = chrono::Local::now();
        self.daylight = Self::white_at(now.hour() * 60 + now.minute());
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_secs((60 - now.second()).into()));
        self.clock = Some(cx.spawn(async move |weak, cx| {
            timer.await;
            weak.update(cx, |ui, cx| {
                ui.room.clock = None;
                cx.notify();
            })
            .ok();
        }));
    }
    #[cfg(target_family = "wasm")]
    pub fn default_television(&self) -> usize {
        if self.automatic == Display::Panel {
            return 10;
        }
        Display::ALL
            .iter()
            .position(|v| *v == self.automatic)
            .unwrap_or(1)
    }
    pub fn skin_index(&self) -> usize {
        Display::ALL
            .iter()
            .position(|view| *view == self.view)
            .unwrap_or_default()
    }
    // One identity for the native decoder backdrop and the interactive scene.
    pub(super) fn television(&self) -> usize {
        #[cfg(not(target_family = "wasm"))]
        return self.skin_index();
        #[cfg(target_family = "wasm")]
        self.edition.unwrap_or_else(|| {
            if !self.manual && self.view == Display::Panel {
                10
            } else {
                self.skin_index()
            }
        })
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn choose(&mut self, index: usize) {
        let base = [0, 1, 2, 3, 4, 5, 0, 5, 4, 1, 1][index];
        self.change(base as isize - self.skin_index() as isize);
        self.edition = (index >= 6).then_some(index);
    }
    pub(super) fn heritage(&self) -> bool {
        self.view == Display::Heritage
    }
    pub fn color(&self) -> u32 {
        if self.auto_white {
            self.daylight
        } else {
            HUES[self.hue]
        }
    }
    pub fn light(&self, alpha: u32) -> gpui::Rgba {
        rgba((self.color() << 8) | (alpha * self.level as u32 / 5))
    }
    pub fn lamp(&self) -> [f32; 4] {
        let c = self.color();
        [
            ((c >> 16) & 255) as f32 / 255.,
            ((c >> 8) & 255) as f32 / 255.,
            (c & 255) as f32 / 255.,
            self.level as f32 / 5.,
        ]
    }
    pub fn wall(
        &self,
        cabinets: &mut cabinets::Cabinets,
        w: &Window,
        cx: &mut Context<Bluefin>,
    ) -> gpui::Div {
        self.environment.wall(self.lamp(), cabinets, w, cx)
    }
    pub fn choose_tv_room(&mut self) {
        use cabinets::Cabinet;
        self.environment.scene = Some(match self.view {
            Display::Heritage => Cabinet::Den,
            Display::Tube => Cabinet::Parlor,
            Display::Studio => Cabinet::Loft,
            Display::Theater => Cabinet::Auditorium,
            _ => Cabinet::Cinema,
        });
    }
    pub fn spill(&self) -> gpui::Div {
        let dim = (5 - self.level) as u32;
        div()
            .absolute()
            .inset_0()
            .bg(linear_gradient(
                142.,
                linear_color_stop(self.light(58), 0.),
                linear_color_stop(rgba(0x05091300 | (22 + dim * 24)), 1.),
            ))
            .child(div().absolute().inset_0().bg(rgba(0x05091200 | dim * 14)))
    }
    pub fn change(&mut self, direction: isize) {
        #[cfg(target_family = "wasm")]
        self.studio.leave();
        let index = Display::ALL
            .iter()
            .position(|&view| view == self.view)
            .unwrap_or_default();
        self.view = Display::ALL
            [(index as isize + direction).rem_euclid(Display::ALL.len() as isize) as usize];
        self.manual = true;
        #[cfg(target_family = "wasm")]
        {
            self.edition = None;
        }
    }
    pub fn select_media(&mut self, tile: &Tile, aspect: f32) {
        let kind = tile.plan["item"]["kind"].as_str().unwrap_or_default();
        self.select_view(
            &tile.id,
            Display::for_title(tile.shelf, kind, &tile.category, aspect),
        );
    }
    #[cfg(test)]
    fn select(&mut self, id: &str, aspect: f32) {
        self.select_view(id, Display::automatic(aspect));
    }
    fn select_view(&mut self, id: &str, preferred: Display) {
        if self.current != id {
            self.halo.clear();
            self.manual = false;
            #[cfg(target_family = "wasm")]
            self.studio.leave();
            #[cfg(target_family = "wasm")]
            {
                self.edition = None;
            }
            #[cfg(target_family = "wasm")]
            {
                self.seat = Default::default();
            }
            self.current = id.to_owned();
        }
        self.automatic = preferred;
        if !self.manual {
            self.view = self.automatic;
        }
    }
    fn step(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .h(px(40.))
            .min_w(px(36.))
            .rounded_full()
            .cursor_pointer()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(material::PAPER))
            .hover(|d| d.bg(rgba((SILVER << 8) | 40)))
            .child(label)
    }
    pub fn controls(&self, radio: bool, glass: bool, cx: &Context<Bluefin>) -> gpui::Div {
        let mut row = self.lights(glass, false, !radio, cx);
        if radio {
            row = row.child(
                Self::step("meters", "Meters")
                    .px_2()
                    .when(self.meters, |d| d.text_color(rgb(self.color())))
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.room.meters = !ui.room.meters;
                        cx.notify();
                    })),
            );
            #[cfg(target_family = "wasm")]
            {
                row = row.child(
                    Self::step("static", "Hiss")
                        .px_1()
                        .when(self.hiss, |d| d.text_color(rgb(self.color())))
                        .on_click(cx.listener(|ui, _, _, cx| {
                            ui.room.hiss = !ui.room.hiss;
                            cx.notify();
                        })),
                );
            }
        } else {
            row = row.child(
                Self::step("views", self.view.label())
                    .px_2()
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.room.change(1);
                        cx.notify();
                    })),
            );
        }
        row
    }
    pub(crate) fn lights(
        &self,
        glass: bool,
        vertical: bool,
        video: bool,
        cx: &Context<Bluefin>,
    ) -> gpui::Div {
        let row =
            div()
                .flex()
                .flex_none()
                .items_center()
                .rounded_full()
                .when(vertical, |d| d.flex_col().py_1())
                .when(!vertical, |d| d.px_1())
                .relative()
                .when(glass, |d| d.child(material::navigation(1000., SILVER)))
                .when(!glass, |d| d.bg(rgba(0x071828cf)))
                .child(
                    Self::step("lights", if self.level == 0 { "On" } else { "Off" }).on_click(
                        cx.listener(|ui, _, _, cx| {
                            ui.room.adjust(Light::Power);
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    Self::step("dimmer", "−")
                        .text_lg()
                        .on_click(cx.listener(|ui, _, _, cx| {
                            ui.room.adjust(Light::Dim);
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id("hue")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(40.))
                        .cursor_pointer()
                        .child(
                            div()
                                .size(px(23.))
                                .rounded_full()
                                .border_2()
                                .border_color(rgb(self.color()))
                                .bg(self.light(255)),
                        )
                        .on_click(cx.listener(|ui, _, _, cx| {
                            ui.room.adjust(Light::Color);
                            cx.notify();
                        })),
                )
                .child(Self::step("brighter", "+").text_lg().on_click(cx.listener(
                    |ui, _, _, cx| {
                        ui.room.adjust(Light::Brighter);
                        cx.notify();
                    },
                )))
                .child(
                    Self::step("auto-white", "Auto")
                        .min_w(px(44.))
                        .when(self.auto_white, |d| {
                            d.bg(rgba(0xffffff21)).text_color(rgb(self.color()))
                        })
                        .on_click(cx.listener(|ui, _, _, cx| {
                            ui.room.adjust(Light::Auto);
                            cx.notify();
                        })),
                );
        #[cfg(target_family = "wasm")]
        let row = row.when(!video, |d| {
            d.child(
                Self::step("listen-room", "Room")
                    .px_1()
                    .on_click(cx.listener(|ui, _, _, cx| ui.enter_room(cx))),
            )
        });
        row
    }
}

impl Bluefin {
    #[cfg(target_family = "wasm")]
    pub(super) fn tv_only(&self, w: &Window) -> bool {
        let _ = w;
        self.video_element().is_some_and(|v| {
            v.get_attribute("data-native-player").as_deref() != Some("inline")
                && !host::playback_failed(&v)
        })
    }
    #[cfg(target_family = "wasm")]
    pub(super) fn expanded_tv(&self) -> bool {
        self.video_element()
            .is_some_and(|v| host::television::expanded(&v))
    }
    pub(super) fn picture_aspect(&self) -> f32 {
        #[cfg(target_family = "wasm")]
        if let Some(v) = self.video_element() {
            return aspect(v.video_width() as f32, v.video_height() as f32);
        }
        if let Some(frame) = &self.frame {
            let dimensions = frame.size(0);
            return aspect(dimensions.width.0 as f32, dimensions.height.0 as f32);
        }
        16. / 9.
    }
    pub(super) fn video_room(
        &self,
        tile: &Tile,
        paused: bool,
        failed: bool,
        ratio: f32,
        moving: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let width = f32::from(visible_area(w).size.width);
        let height = f32::from(visible_area(w).size.height);
        let narrow = width < 470. || height < 400.;
        let action = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .rounded_full()
                .size(px(44.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .relative()
                .when(self.preferences.glass, |d| {
                    d.child(material::navigation(1000., SILVER))
                })
                .when(!self.preferences.glass, |d| d.bg(rgba((NAVY << 8) | 166)))
                .text_lg()
                .child(label)
        };
        let quality = self
            .player
            .as_ref()
            .and_then(|p| crate::quality::label(tile, p));
        let heading = div()
            .flex()
            .w_full()
            .h(px(48.))
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                action("minimize-set", "⌄").on_click(cx.listener(|ui, _, _, cx| {
                    ui.slide.input(dismiss::Drag::Release(true), motion::now());
                    cx.notify();
                })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .child(div().truncate().child(if self.room.output_help {
                        "Use system audio output".to_owned()
                    } else {
                        tile.title.clone()
                    }))
                    .when_some(quality, |d, text| {
                        d.child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(rgb(material::LILAC))
                                .child(text),
                        )
                    }),
            )
            .child(self.player_outputs(false, cx));
        let view = self.room.view;
        let heritage = if self.room.heritage() {
            self.cabinets.image(cabinets::Cabinet::Heritage)
        } else {
            None
        };
        let tube = matches!(view, Display::Tube | Display::Heritage);
        let panel = view == Display::Panel;
        let theater = view == Display::Theater;
        let rim = match view {
            Display::Studio => {
                if narrow {
                    9.
                } else {
                    19.
                }
            }
            Display::Heritage if heritage.is_some() => 0.,
            Display::Heritage | Display::Tube => {
                if narrow {
                    11.
                } else {
                    20.
                }
            }
            Display::Panel => {
                if narrow {
                    3.
                } else {
                    6.
                }
            }
            Display::Theater => 0.,
            Display::Plain => 0.,
        };
        let speaker = if tube && heritage.is_none() {
            if narrow { 40. } else { 74. }
        } else {
            0.
        };
        let extra = (if tile.parent.is_some() { 46. } else { 0. })
            + if cfg!(not(target_family = "wasm")) && tile.shelf != Shelf::Live {
                52.
            } else {
                0.
            };
        let hints = height > 490.;
        let show_controls = hints || tube || self.room.manual;
        #[cfg(target_family = "wasm")]
        let web_set = self.tv_only(w) && !failed;
        #[cfg(not(target_family = "wasm"))]
        let web_set = false;
        let (max_w, max_h) = if web_set {
            (
                (width - rim * 2. - speaker).max(1.),
                (height * if view == Display::Plain { 1. } else { 0.92 }
                    - rim * 2.
                    - if panel { 10. } else { 2. })
                .max(1.),
            )
        } else {
            (
                (width - 24. - rim * 2. - speaker).max(1.),
                (height - 126. - if show_controls { 44. } else { 0. } - extra - rim * 2.).max(1.),
            )
        };
        let (dx, dy) = extension(ratio);
        let (dw, dh) = (dx * 2000., dy * 2000.);
        let (cab_w, cab_h) = fit(max_w, max_h, (1220. + dw) / (934. + dh));
        if !web_set {
            self.room
                .environment
                .desk
                .set(0.5 + (cab_h * 0.49 - 54.) / height.max(1.));
        }
        let unit = cab_w / (1220. + dw);
        let has_cabinet = heritage.is_some();
        let stage = if web_set {
            width.min(height * 1.80)
        } else {
            max_w.min(max_h * 1.65)
        };
        let (sw, sh) = if has_cabinet {
            ((720. + dw) * unit, (540. + dh) * unit)
        } else if view == Display::Studio {
            fit(max_w.min(820.), max_h, ratio)
        } else if theater {
            fit(stage * 0.754, stage * 0.376, ratio)
        } else {
            fit(max_w, max_h, ratio)
        };
        let lines = self.room.lines;
        #[cfg(target_family = "wasm")]
        let curved = self.room.curved;
        let mut screen = div()
            .relative()
            .w(px(sw))
            .h(px(sh))
            .flex_none()
            .overflow_hidden()
            .bg(rgb(0x000000));
        #[cfg(not(target_family = "wasm"))]
        let _ = moving;
        #[cfg(target_family = "wasm")]
        if let Some(video) = self.video_element() {
            let lamp = self.room.lamp();
            let preview = if moving { self.slide.preview } else { None };
            screen = screen.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |b, _, _window, _| {
                        let native = video.get_attribute("data-native-player");
                        if native.as_deref() == Some("fullscreen")
                            || host::television::native(&video)
                        {
                            host::clear_tube(&video);
                            return;
                        }
                        if let Some((end, t)) = preview {
                            host::clear_tube(&video);
                            let center = b.center() + (end - b.center()) * t;
                            let width = b.size.width + (px(80.) - b.size.width) * t;
                            let height = b.size.height + (px(45.) - b.size.height) * t;
                            let bounds = Bounds::new(
                                center - gpui::point(width * 0.5, height * 0.5),
                                size(width, height),
                            );
                            host::place_video(&video, bounds, 10. + (1. - t) * 8.);
                            return;
                        }
                        host::place_video(&video, b, 0.);
                        if tube && native.is_none() {
                            let raster = lines.then(|| {
                                Raster::new(
                                    video.video_height(),
                                    f32::from(b.size.height),
                                    web_sys::window().map_or(1., |w| w.device_pixel_ratio() as f32),
                                )
                            });
                            host::set_tube(&video, raster, curved, has_cabinet, lamp);
                        } else {
                            host::clear_tube(&video);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        #[cfg(not(target_family = "wasm"))]
        if let Some(frame) = &self.frame {
            screen = screen.child(
                img(frame.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        }

        #[allow(unused_mut)]
        let mut set = if let Some(art) = heritage {
            // Physical screen well in the orthographic render, in model
            // coordinates. A different shaped source is centered inside.
            let knob = |id: &'static str, top: f32| {
                div()
                    .id(id)
                    .cursor_pointer()
                    .absolute()
                    .top(px(top * unit))
                    .left(px((950. + dw) * unit))
                    .size(px(165. * unit))
                    .rounded_full()
                    .hover(|d| d.bg(self.room.light(42)))
            };
            // The native decoder fallback uses the same fixed end caps as
            // the mesh. Repeat just a strip of rail or speaker grille.
            let mut frame = div().absolute().inset_0();
            let horizontal = dw >= dh;
            let (length, start, span, addition): (f32, f32, f32, f32) = if horizontal {
                (1220., 300., 360., dw)
            } else {
                (934., 555., 52., dh)
            };
            let section = |from: f32, to: f32, dest: f32| {
                let (x, y, w, h, tx, ty) = if horizontal {
                    (dest, 0., to - from, 934., -from, 0.)
                } else {
                    (0., dest, 1220., to - from, 0., -from)
                };
                div()
                    .absolute()
                    .left(px(x * unit))
                    .top(px(y * unit))
                    .w(px(w * unit))
                    .h(px(h * unit))
                    .overflow_hidden()
                    .child(
                        img(art.clone())
                            .absolute()
                            .left(px(tx * unit))
                            .top(px(ty * unit))
                            .w(px(1220. * unit))
                            .h(px(934. * unit))
                            .object_fit(ObjectFit::Fill),
                    )
            };
            if addition < 0.01 {
                frame = frame.child(section(0., length, 0.));
            } else {
                frame = frame.child(section(0., start, 0.));
                let mut remaining = addition;
                for _ in 0..64 {
                    if remaining <= 0. {
                        break;
                    }
                    let n = span.min(remaining);
                    frame = frame.child(section(start, start + n, start + addition - remaining));
                    remaining -= n;
                }
                frame = frame.child(section(start, length, start + addition));
            }
            div()
                .w(px(cab_w))
                .h(px(cab_h))
                .flex_none()
                .relative()
                .child(
                    div()
                        .absolute()
                        .top(px(135.438 * unit))
                        .left(px(119.197 * unit))
                        .child(screen),
                )
                .child(frame.child(self.room.spill()))
                .child(
                    knob("cabinet-display", 150.).on_click(cx.listener(|ui, _, _, cx| {
                        ui.room.change(1);
                        cx.notify();
                    })),
                )
                .child(
                    knob("cabinet-lines", 310.).on_click(cx.listener(|ui, _, _, cx| {
                        ui.room.lines = !ui.room.lines;
                        cx.notify();
                    })),
                )
        } else {
            let mut set = div()
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(if tube { rim * 1.35 } else { rim * 0.65 }))
                .p(px(rim))
                .when(view != Display::Plain && !theater, |d| {
                    d.shadow(vec![
                        gpui::BoxShadow::new(px(0.), px(11.), rgba(0x000000c4).into())
                            .blur_radius(px(18.)),
                    ])
                    .border_1()
                    .border_color(self.room.light(122))
                    .bg(linear_gradient(
                        132.,
                        linear_color_stop(rgb(if tube { 0x995533 } else { 0x4b545b }), 0.),
                        linear_color_stop(rgb(0x151c21), 1.),
                    ))
                })
                .child(screen);
            if rim >= 5. && view != Display::Plain {
                let mark = (rim * 0.87).min(17.);
                set = set.relative().child(
                    div()
                        .absolute()
                        .bottom(px(0.))
                        .left(px((sw + rim * 2. - mark) * 0.5))
                        .child(fin(mark, SILVER)),
                );
            }
            if tube {
                let mut grille = div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap_1()
                    .w(px(speaker))
                    .pl(px(rim));
                for _ in 0..2 {
                    grille = grille.child(
                        div()
                            .rounded_full()
                            .size(px(speaker * 0.52))
                            .bg(linear_gradient(
                                139.,
                                linear_color_stop(rgb(0x948067), 0.),
                                linear_color_stop(rgb(0x17100e), 0.75),
                            ))
                            .border_2()
                            .border_color(rgb(SILVER))
                            .child(div().h(px(6.)).w(px(2.)).mx_auto().bg(self.room.light(230))),
                    );
                }
                for _ in 0..((sh - speaker * 1.6) / 8.).clamp(0., 12.) as usize {
                    grille =
                        grille.child(div().w_full().rounded_full().h(px(4.)).bg(rgba(0x0b111ac4)));
                }
                set = set.child(
                    grille.child(div().size(px(6.)).rounded_full().bg(self.room.light(255))),
                );
            }
            if panel {
                set = div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_center()
                    .child(set)
                    .child(div().w(px(sw * 0.13)).h(px(5.)).bg(rgb(0x1e2127)))
                    .child(
                        div()
                            .w(px(sw * 0.37))
                            .h(px(3.))
                            .rounded_full()
                            .bg(rgb(0x73767a))
                            .shadow_md(),
                    );
            } else if theater {
                use cabinets::Cabinet;
                let art = self.cabinets.image(Cabinet::Auditorium);
                let h = (stage * 2.25).min(if web_set { height } else { max_h });
                // The camera plate is cropped symmetrically, never stretched.
                let mut auditorium = div()
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(stage))
                    .h(px(h))
                    .overflow_hidden()
                    .bg(rgb(0x030408))
                    .when_some(art, |d, art| {
                        d.child(
                            img(art)
                                .absolute()
                                .left(px(0.))
                                .top(px((h - stage * 2.25) * 0.5))
                                .w(px(stage))
                                .h(px(stage * 2.25)),
                        )
                    })
                    .child(self.room.spill());
                if !moving && !failed {
                    auditorium = auditorium.child(
                        div()
                            .absolute()
                            .w(px(stage * 0.756))
                            .h(px(stage * 0.378))
                            .left(px(stage * 0.122))
                            .top(px((h - stage * 0.378) * 0.5))
                            .child(self.backlight(
                                backlight::Fixture {
                                    size: [stage * 0.756, stage * 0.378],
                                    offset: [0.; 2],
                                    panel: false,
                                },
                                cx,
                            )),
                    );
                }
                set = auditorium.child(
                    div()
                        .relative()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(stage * 0.756))
                        .h(px(stage * 0.378))
                        .bg(rgb(0x010101))
                        .child(set),
                );
            }
            set
        };
        #[cfg(not(target_family = "wasm"))]
        if tube && lines {
            let mut texture = div()
                .absolute()
                .top(px(if has_cabinet {
                    135.438 * unit
                } else {
                    rim + 1.
                }))
                .left(px(if has_cabinet {
                    119.197 * unit
                } else {
                    rim + 1.
                }))
                .w(px(sw))
                .h(px(sh))
                .overflow_hidden();
            let source_h = self
                .frame
                .as_ref()
                .map_or(0, |frame| frame.size(0).height.0 as u32);
            let raster = Raster::new(source_h, sh, w.scale_factor());
            if raster.shade > 0. {
                texture = texture.child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |bounds, _, w, _| {
                            let mut y = 0.;
                            let ink = rgba((raster.shade * 255.).round() as u32);
                            while y < sh {
                                let stripe = Bounds::new(
                                    bounds.origin + gpui::point(px(0.), px(y)),
                                    size(bounds.size.width, px(raster.pitch * 0.5)),
                                );
                                w.paint_quad(gpui::fill(stripe, ink));
                                y += raster.pitch;
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
            }
            set = set.relative().child(texture);
        }
        #[cfg(target_family = "wasm")]
        let can_project = !moving
            && !failed
            && has_cabinet
            && self.room.studio.needs_model()
            && self.room.studio.model.is_some()
            && self
                .video_element()
                .as_ref()
                .is_some_and(turntable::Model::permitted);
        #[cfg(target_family = "wasm")]
        let pose = {
            let studio = &self.room.studio;
            let (angle, zoom, offset) = if can_project {
                (studio.angle, studio.zoom, studio.offset)
            } else {
                (0., 0., [0.; 2])
            };
            stand([width, height], ratio, cab_w, angle, zoom, offset)
        };
        #[cfg(target_family = "wasm")]
        if can_project
            && let (Some(model), Some(video)) = (&self.room.studio.model, self.video_element())
        {
            if turntable::Model::samples(&video) {
                host::mesh_surface(&video);
                model.wake(&video, cx);
            }
            set = self.room.studio.stage(
                turntable::Surface {
                    model: model.clone(),
                    video,
                    angle: self.room.studio.angle,
                    lines,
                    curve: curved,
                    lamp: self.room.lamp(),
                },
                &pose,
            );
        } else if let Some(video) = self.video_element() {
            host::native_surface(&video);
            if !web_set || moving || video.has_attribute("data-native-player") {
                host::television::hide(&video);
                video.set_controls(!web_set || video.has_attribute("data-native-player"));
            }
        }
        #[cfg(not(target_family = "wasm"))]
        let can_project = false;
        if !failed && !moving && !theater {
            #[allow(unused_mut)]
            let mut fixture = backlight::Fixture {
                size: if has_cabinet {
                    [cab_w, cab_h]
                } else {
                    [sw + 2. * rim + speaker, sh + 2. * rim]
                },
                offset: [0., if panel { -4. } else { 0. }],
                panel,
            };
            #[cfg(target_family = "wasm")]
            if can_project {
                let (sin, cos) = self.room.studio.angle.sin_cos();
                let unit = pose.size / (0.61 + dx);
                fixture.size = [
                    pose.size * cos.abs() + 0.49 * unit * sin.abs(),
                    (0.467 + dy) * unit,
                ];
                fixture.offset = [pose.x, pose.y];
            }
            let light = self.backlight(fixture, cx);
            set = div()
                .relative()
                .when(can_project, |d| d.size_full())
                .when(!can_project, |d| d.flex_none())
                .child(light)
                .child(set);
        }
        #[cfg(target_family = "wasm")]
        if web_set && let Some(video) = self.video_element() {
            let (contact, span, x) = if has_cabinet {
                (pose.bottom, pose.span, pose.x + pose.shadow_x)
            } else if panel {
                // Face, two 1px borders and the pedestal.
                (sh * 0.5 + rim + 5., sw * 0.37, 0.)
            } else if theater {
                (stage * 0.19, 0., 0.)
            } else {
                (sh * 0.5 + rim + 1., sw + 2. * rim + speaker, 0.)
            };
            // The room covers the overscan behind browser chrome. The
            // player itself is centred in the visible part of that canvas.
            let center = visible_area(w).center();
            let rest = if has_cabinet { pose.rest } else { contact };
            self.room
                .environment
                .desk
                .set((f32::from(center.y) + rest) / f32::from(w.viewport_size().height).max(1.));
            let options = host::television::Options {
                lines,
                curved,
                tube,
                model: has_cabinet,
                pan: self.room.studio.pan,
                lamp: self.room.color(),
                level: self.room.level,
                auto: self.room.auto_white,
            };
            return div()
                .size_full()
                .flex()
                .relative()
                .items_center()
                .justify_center()
                .when(!moving && view != Display::Plain && !theater, |d| {
                    d.child(contact_shadow(
                        width * 0.5 + x,
                        height * 0.5 + contact,
                        span,
                    ))
                })
                .child(set)
                .child(
                    gpui::canvas(
                        |_, _, _| (),
                        move |_, _, w, _| {
                            if moving
                                || video.has_attribute("data-native-player")
                                || host::television::native(&video)
                            {
                                host::television::hide(&video);
                            } else {
                                host::television::place(&video, visible_area(w), options);
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
        }
        let mut extras = div()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .flex_none()
            .h(px(if web_set { 100. } else { 36. }));
        if tube && !(cfg!(target_family = "wasm") && has_cabinet) {
            extras = extras.child(
                div()
                    .id("scanlines")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .px_3()
                    .h(px(36.))
                    .rounded_full()
                    .text_sm()
                    .relative()
                    .when(self.preferences.glass, |d| {
                        d.child(material::navigation(1000., SILVER))
                    })
                    .when(!self.preferences.glass, |d| d.bg(rgba(0x151e2bee)))
                    .text_color(rgb(if lines { self.room.color() } else { SILVER }))
                    .child(if lines {
                        "Scanlines on"
                    } else {
                        "Scanlines off"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.room.lines = !this.room.lines;
                        cx.notify();
                    })),
            );
        }
        #[cfg(target_family = "wasm")]
        if tube && !(cfg!(target_family = "wasm") && has_cabinet) {
            extras = extras.child(
                div()
                    .id("curvature")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .px_2()
                    .h(px(36.))
                    .rounded_full()
                    .text_sm()
                    .relative()
                    .when(self.preferences.glass, |d| {
                        d.child(material::navigation(1000., SILVER))
                    })
                    .when(!self.preferences.glass, |d| d.bg(rgba(0x151e2bee)))
                    .text_color(rgb(if curved { self.room.color() } else { SILVER }))
                    .child(if curved { "Curve on" } else { "Curve off" })
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.room.curved = !ui.room.curved;
                        cx.notify();
                    })),
            );
        }
        if self.room.manual {
            extras = extras.child(
                div()
                    .id("auto-display")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .px_3()
                    .h(px(36.))
                    .rounded_full()
                    .text_sm()
                    .relative()
                    .when(self.preferences.glass, |d| {
                        d.child(material::navigation(1000., SILVER))
                    })
                    .when(!self.preferences.glass, |d| d.bg(rgba(0x151e2bee)))
                    .child("Auto")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.room.manual = false;
                        cx.notify();
                    })),
            );
        } else if hints && !tube && !failed {
            extras = extras.child(
                div()
                    .text_sm()
                    .text_color(rgb(SILVER))
                    .child("Swipe to switch views"),
            );
        }
        if failed {
            extras = extras.child(div().text_sm().child("Playback unavailable"));
        }
        #[cfg(target_family = "wasm")]
        if has_cabinet
            && !moving
            && let Some(video) = self.video_element()
            && video.get_attribute("data-native-player").as_deref() == Some("inline")
        {
            extras = extras.child(
                div()
                    .id("return-television")
                    .cursor_pointer()
                    .px_2()
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .relative()
                    .when(self.preferences.glass, |d| {
                        d.child(material::navigation(1000., SILVER))
                    })
                    .when(!self.preferences.glass, |d| d.bg(rgb(NAVY)))
                    .child("Back to TV")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let _ = video.remove_attribute("data-native-player");
                        cx.notify();
                    })),
            );
        }
        let stage = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .text_color(rgb(material::PAPER))
            .relative()
            .child(heading.relative().when(web_set, |d| d.px_2()))
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(set)
                    .when(show_controls || failed, |d| d.child(extras)),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .gap_1()
                    .flex_none()
                    .items_center()
                    .child(self.room.controls(false, self.preferences.glass, cx))
                    .child(action("tv-pause", if paused { "▶" } else { "Ⅱ" }).on_click(
                        cx.listener(|ui, _, _, cx| {
                            #[cfg(target_family = "wasm")]
                            if let Some(video) = ui.video_element() {
                                host::presentation::toggle(&video);
                                cx.notify();
                                return;
                            }
                            if let Some(p) = &ui.player {
                                p.toggle();
                            }
                            cx.notify();
                        }),
                    )),
            );
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        let stage = if tile.shelf != Shelf::Live
            && let Some(p) = &self.player
        {
            let state = p.video_status();
            let skip = |id, label, offset| {
                action(id, label)
                    .text_sm()
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        if let Some(p) = &ui.player {
                            p.jump(offset);
                        }
                        ui.changed(cx);
                    }))
            };
            let clock = |v: f64| format!("{}:{:02}", v as u64 / 60, v as u64 % 60);
            stage.when(state.duration.is_finite() && state.duration > 0., |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(skip("rewind", "−10", -10.))
                        .child(format!(
                            "{} / {}",
                            clock(state.position),
                            clock(state.duration)
                        ))
                        .child(skip("advance", "+10", 10.)),
                )
            })
        } else {
            stage
        };
        stage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn titles_choose_their_room_independently_of_decoded_dimensions() {
        for r in [0.57, 1.33, 1.78, 2.39] {
            for shelf in [Shelf::Live, Shelf::Series, Shelf::Guide] {
                assert_eq!(Display::for_title(shelf, "movie", "", r), Display::Heritage);
            }
            assert_eq!(
                Display::for_title(Shelf::Movies, "movie", "", r),
                Display::Panel
            );
            assert_eq!(
                Display::for_title(Shelf::Movies, "movie", "Episode", r),
                Display::Heritage
            );
        }
    }
    #[test]
    fn video_leds_follow_the_panel_and_keep_overrides_separate() {
        let mut lights = VideoLeds::default();
        lights.set_level(10, 92);
        assert_eq!(lights.level(10), 92);
        assert_eq!(lights.level(0), 65);
        lights.set_level(0, 0);
        assert_eq!(lights.level(0), 1);
        assert_eq!(lights.level(10), 92);
    }

    #[test]
    fn manual_steps_never_reverse_direction_after_auto_dim() {
        let mut room = Room::default();
        for i in 0..=1000 {
            let fraction = i as f32 / 1000.;
            for brighter in [false, true] {
                room.adjust(Light::FromFade { fraction, brighter });
                let change = room.level as f32 / 5. - fraction;
                assert!(change.abs() <= 0.20001);
                if brighter {
                    assert!(change > 0. || i == 1000);
                } else {
                    assert!(change < 0. || i == 0);
                }
            }
        }
    }
    #[test]
    fn auto_uses_decoded_shape_and_keeps_overrides_local_to_the_title() {
        for (ratio, display) in [
            (9. / 16., Display::Studio),
            (1., Display::Heritage),
            (4. / 3., Display::Heritage),
            (1.375, Display::Heritage),
            (16. / 9., Display::Panel),
            (1.85, Display::Panel),
            (2., Display::Theater),
            (2.39, Display::Theater),
            (2.76, Display::Theater),
        ] {
            assert_eq!(Display::automatic(ratio), display);
        }
        let mut r = Room::default();
        r.select("first", 16. / 9.);
        r.select("first", 4. / 3.);
        assert_eq!(r.view, Display::Heritage);
        r.change(1);
        r.select("first", 2.39);
        assert_eq!(r.view, Display::Panel);
        r.select("second", 2.39);
        assert_eq!(r.view, Display::Theater);
    }
    #[test]
    fn heritage_has_mapped_tube_faces_and_bounded_atlas() {
        let bytes = include_bytes!("../assets/cabinets/heritage.bin");
        assert_eq!(&bytes[..4], b"BFTV");
        assert!(bytes.len() <= 512 * 1024);
        let n = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        assert!(n > 0 && n <= 256 * 1024 && n % 48 == 0);
        let mut glass = 0;
        for triangle in bytes[8..8 + n].chunks_exact(48) {
            let surface = |v: &[u8]| i16::from_le_bytes([v[6], v[7]]);
            let kind = surface(triangle);
            assert!(matches!(kind, 0 | 1));
            assert!(triangle.chunks_exact(16).all(|v| surface(v) == kind));
            glass += kind;
        }
        assert_eq!(glass, 162);
        let lowest = bytes[8..8 + n]
            .chunks_exact(16)
            .map(|v| i16::from_le_bytes([v[4], v[5]]))
            .min()
            .unwrap();
        assert_eq!(-lowest as f32 / 10000., FOOT);
        assert_eq!(&bytes[8 + n + 8..8 + n + 12], b"WEBP");
    }
    #[test]
    fn rotating_or_zooming_does_not_lift_the_set_off_the_counter() {
        for [width, height] in [[390., 844.], [844., 390.], [320., 568.], [1024., 768.]] {
            for ratio in [4. / 3., 16. / 9., 9. / 16., 2.39] {
                let (dw, dh) = extension(ratio);
                let (cabinet, _) = fit(width, height * 0.92 - 2., (0.61 + dw) / (0.467 + dh));
                let expected = (FOOT + dh * 0.5) * cabinet / (0.61 + dw);
                for i in 0..36 {
                    for zoom in [-0.52, 0., 0.32, 1.24] {
                        let pose = stand(
                            [width, height],
                            ratio,
                            cabinet,
                            (i as f32 * 10.).to_radians(),
                            zoom,
                            [0.; 2],
                        );
                        let feet = pose.y + pose.size * (FOOT + dh * 0.5) / (0.61 + dw);
                        assert!((feet - expected).abs() < 0.001);
                        assert!((pose.rest - expected).abs() < 0.001);
                        assert!((pose.bottom - feet).abs() < 0.001);
                        assert!(pose.x == 0. && pose.span > 2. * pose.shadow_x.abs());
                        assert!(feet < height * 0.5);
                    }
                }
            }
        }
    }
    #[test]
    fn raster_scales_with_fields_and_rejects_pixel_aliases() {
        let ntsc = Raster::new(480, 480., 2.);
        let pal = Raster::new(576, 576., 2.);
        assert_eq!(ntsc.pitch, 2.);
        assert_eq!(ntsc.pitch, pal.pitch);
        assert_eq!(ntsc.shade, pal.shade);
        assert!((0.1..0.22).contains(&ntsc.shade));
        let small = Raster::new(480, 160., 1.);
        assert!(small.pitch >= 3. && small.shade > 0.1);
        assert_eq!(small.fields, 53.);
        assert_eq!(ntsc.fields, 240.);
        assert!(Raster::new(480, 160., 3.).shade > 0.);
        assert!(Raster::new(576, 480., 2.).pitch < ntsc.pitch);
    }
    #[test]
    fn cabinet_fits_the_source_without_distorting_badges_or_knobs() {
        let mut room = Room::default();
        for (i, (w, h, view)) in [
            (640., 480., Display::Heritage),
            (1920., 1080., Display::Panel),
            (1920., 804., Display::Theater),
            (720., 1280., Display::Studio),
        ]
        .into_iter()
        .enumerate()
        {
            let aspect = aspect(w, h);
            let (dw, dh) = extension(aspect);
            assert!(((0.36 + dw) / (0.27 + dh) - aspect).abs() < 1e-5);
            assert!(dw.abs() < 1e-5 || dh.abs() < 1e-5);
            room.select(&i.to_string(), aspect);
            assert_eq!(room.view, view);
            for (width, height) in [(315., 420.), (760., 167.), (1900., 920.)] {
                let (sw, sh) = fit(width, height, aspect);
                assert!(
                    sw <= width + 0.001
                        && sh <= height + 0.001
                        && (sw / sh - aspect).abs() < 0.0001
                );
            }
        }
        for view in Display::ALL {
            room.view = view;
            room.change(1);
            room.change(-1);
            assert_eq!(room.view, view);
        }
        room.select("a", aspect(0., 0.));
        room.select("a", 4. / 3.);
        assert_eq!(room.view, Display::Heritage);
        room.change(1);
        room.select("a", 4. / 3.);
        assert_eq!(room.view, Display::Panel);
        room.select("b", 4. / 3.);
        assert_eq!(room.view, Display::Heritage);
    }
}

#[test]
fn adaptive_white_follows_local_time_and_returns_to_night() {
    assert_eq!(Room::white_at(0), Room::white_at(1439));
    assert_eq!(Room::white_at(420), HUES[0]);
    assert!(Room::white_at(780) > Room::white_at(420));
    assert!(Room::white_at(420) > Room::white_at(1350));
}
