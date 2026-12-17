//! Shared lighting controls for receivers and video players. The
//! picture always occupies an unobstructed, aspect-fitted native video plane.
use super::*;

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
    fn automatic(_aspect: f32) -> Self {
        Self::Heritage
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
    pub pitch: f32,
    pub shade: f32,
}
impl Raster {
    pub fn new(source_height: u32, height: f32, density: f32) -> Self {
        let lines = match source_height {
            288 | 576 | 1152 => 288.,
            _ => 240.,
        };
        let pitch = height.max(1.) / lines;
        let samples = pitch * density.max(1.);
        let aperture = std::f32::consts::PI / samples.max(1.);
        let modulation = 2. * (-2. * (std::f32::consts::PI * 0.335).powi(2)).exp();
        let contrast = modulation * aperture.sin() / aperture;
        let fade = ((samples - 1.7) / 0.65).clamp(0., 1.);
        let shade = (1. - ((1. - contrast) / (1. + contrast)).powf(1. / 2.2)) * fade;
        Self { pitch, shade }
    }
}

// Lengthen only the uninterrupted rail sections. Keep the 4:3 bezel,
// controls and 360 x 270 mm minimum screen in their original proportions.
pub(super) fn extension(ratio: f32) -> (f32, f32) {
    ((0.27 * ratio - 0.36).max(0.), (0.36 / ratio - 0.27).max(0.))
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

// Folded curtains, proscenium, aisle lamps and upholstered seats are
// rasterized once. Size the opening separately from the artwork.
fn auditorium() -> Arc<gpui::Image> {
    use std::fmt::Write;
    static ART: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
    ART.get_or_init(|| {
        let mut svg=String::from(r##"<svg xmlns="http://www.w3.org/2000/svg" width="2400" height="1440" viewBox="0 0 1000 600" preserveAspectRatio="none">
        <defs>
        <linearGradient id="fold"><stop stop-color="#150608"/><stop offset=".31" stop-color="#782033"/><stop offset=".56" stop-color="#50101b"/><stop offset="1" stop-color="#0e0508"/></linearGradient>
        <linearGradient id="seat" x2="0" y2="1"><stop stop-color="#983c40"/><stop offset=".09" stop-color="#4a101c"/><stop offset=".66" stop-color="#170a11"/><stop offset="1" stop-color="#060408"/></linearGradient>
        <radialGradient id="spill"><stop stop-color="#647080"/><stop offset=".87" stop-color="#151119"/><stop offset="1" stop-color="#07060a"/></radialGradient>
        </defs>
        <rect width="1000" height="600" fill="url(#spill)"/>
        <path d="M0 516Q500 485 1000 516V600H0Z" fill="#0f090d"/>
        <path d="M0 520Q500 493 1000 520" stroke="#b57439" stroke-width="4" fill="none"/>"##);
        for side in ["","translate(1000 0) scale(-1 1)"] {
            write!(svg,r##"<g transform="{side}">"##).unwrap();
            for n in 0..5 {
                let x=n*17;
                write!(svg,r##"<path d="M{x} 0 h23 q-35 282 -4 512 l-21 4 Z" fill="url(#fold)"/>"##).unwrap();
            }
            for n in 0..3 {
                let x=15+n*23;
                write!(svg,r##"<circle cx="{x}" cy="523" r="4" fill="#ffc077"/>"##).unwrap();
            }
            svg.push_str("</g>");
        }
        for (count,y,step) in [(15,540,70),(12,570,90)] {
            for i in 0..count {
                let x=(1000-(count-1)*step)/2+i*step;
                write!(svg,r##"<g transform="translate({x} {y}) scale({})"><rect x="-33" width="66" height="78" rx="16" fill="url(#seat)" stroke="#13090b" stroke-width="3"/><path d="M-24 14 Q0 6 24 14" stroke="#812533" fill="none"/></g>"##,step as f32/70.).unwrap();
            }
        }
        svg.push_str("</svg>");
        Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg,svg.into_bytes()))
    }).clone()
}

const HUES: [u32; 5] = [0xffb458, 0x66dbda, 0x939eff, 0xff8f95, 0xe6f1ff];
pub(super) struct Room {
    #[cfg(target_family = "wasm")]
    pub(super) studio: crate::turntable::Studio,
    pub output_help: bool,
    hue: usize,
    level: u8,
    previous: u8,
    current: String,
    automatic: Display,
    view: Display,
    manual: bool,
    lines: bool,
    #[cfg(target_family = "wasm")]
    curved: bool,
    pub swipe: Option<(u64, f32, f32)>,
    pub meters: bool,
    #[cfg(target_family = "wasm")]
    pub hiss: bool,
}
impl Default for Room {
    fn default() -> Self {
        Self {
            hue: 0,
            level: 3,
            previous: 3,
            #[cfg(target_family = "wasm")]
            studio: Default::default(),
            output_help: false,
            current: String::new(),
            automatic: Display::Panel,
            view: Display::Panel,
            manual: false,
            lines: false,
            #[cfg(target_family = "wasm")]
            curved: true,
            swipe: None,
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
impl Room {
    pub(super) fn heritage(&self) -> bool {
        self.view == Display::Heritage
    }
    pub fn color(&self) -> u32 {
        HUES[self.hue]
    }
    pub fn light(&self, alpha: u32) -> gpui::Rgba {
        rgba((self.color() << 8) | (alpha * self.level as u32 / 5))
    }
    pub fn wall(&self) -> gpui::Background {
        linear_gradient(
            147.,
            linear_color_stop(self.light(87), 0.),
            linear_color_stop(self.light(8), 0.91),
        )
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
        self.manual = self.view != self.automatic;
    }
    pub fn select(&mut self, id: &str, aspect: f32) {
        if self.current != id {
            self.manual = false;
            #[cfg(target_family = "wasm")]
            self.studio.leave();
            self.current = id.to_owned();
        }
        self.automatic = Display::automatic(aspect);
        if !self.manual {
            self.view = self.automatic;
        }
    }
    pub fn controls(&self, radio: bool, cx: &Context<Bluefin>) -> gpui::Div {
        let step = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .h(px(40.))
                .min_w(px(40.))
                .rounded_full()
                .cursor_pointer()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(material::PAPER))
                .hover(|d| d.bg(rgba((SILVER << 8) | 40)))
                .child(label)
        };
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .rounded_full()
            .px_1()
            .bg(rgba(0x071828cf))
            .child(
                step("lights", if self.level == 0 { "On" } else { "Off" }).on_click(cx.listener(
                    |ui, _, _, cx| {
                        ui.room.level = if ui.room.level == 0 {
                            ui.room.previous
                        } else {
                            ui.room.previous = ui.room.level;
                            0
                        };
                        cx.notify();
                    },
                )),
            )
            .child(
                step("dimmer", "−")
                    .text_lg()
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.room.level = ui.room.level.saturating_sub(1);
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
                        ui.room.hue = (ui.room.hue + 1) % HUES.len();
                        ui.room.level = ui.room.level.max(1);
                        cx.notify();
                    })),
            )
            .child(
                step("brighter", "+")
                    .text_lg()
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.room.level = (ui.room.level + 1).min(5);
                        cx.notify();
                    })),
            );
        if radio {
            row = row.child(
                step("meters", "Meters")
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
                    step("static", "Hiss")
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
                step("views", self.view.label())
                    .px_2()
                    .on_click(cx.listener(|ui, _, _, cx| {
                        ui.room.change(1);
                        cx.notify();
                    })),
            );
        }
        row
    }
}

impl Bluefin {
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
                .bg(rgba((NAVY << 8) | 166))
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
            Display::Theater => 2.,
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
        let max_w = (width - 24. - rim * 2. - speaker).max(1.);
        let max_h =
            (height - 126. - if show_controls { 44. } else { 0. } - extra - rim * 2.).max(1.);
        let (dx, dy) = extension(ratio);
        let (dw, dh) = (dx * 2000., dy * 2000.);
        let (cab_w, cab_h) = fit(max_w, max_h, (1220. + dw) / (934. + dh));
        let unit = cab_w / (1220. + dw);
        let has_cabinet = heritage.is_some();
        let (sw, sh) = if has_cabinet {
            ((720. + dw) * unit, (540. + dh) * unit)
        } else if view == Display::Studio {
            fit(max_w.min(820.), max_h, ratio)
        } else if theater {
            fit(max_w * 0.816, max_h * 0.732, ratio)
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
            let preview = if moving { self.slide.preview } else { None };
            screen = screen.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |b, _, _, _| {
                        let native = video.get_attribute("data-native-player");
                        if native.as_deref() == Some("fullscreen")
                            || video
                                .owner_document()
                                .is_some_and(|d| d.fullscreen_element().is_some())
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
                            host::set_tube(&video, raster, curved, has_cabinet);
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
                .child(frame)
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
                .when(view != Display::Plain, |d| {
                    d.shadow(vec![
                        gpui::BoxShadow::new(px(0.), px(11.), rgba(0x000000c4).into())
                            .blur_radius(px(18.)),
                        gpui::BoxShadow::new(
                            px(0.),
                            px(0.),
                            self.room.light(if panel { 105 } else { 49 }).into(),
                        )
                        .blur_radius(px(sw.min(720.) * 0.1)),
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
                set = div()
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(sw / 0.816 + 4.))
                    .h(px(sh / 0.732 + 4.))
                    .child(
                        img(auditorium())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                    .child(set.relative().top(px(-sh * 0.067)));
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
            && self.room.studio.model.is_some()
            && self
                .video_element()
                .as_ref()
                .is_some_and(turntable::Model::permitted);
        #[cfg(target_family = "wasm")]
        let projecting = can_project;
        #[cfg(target_family = "wasm")]
        if projecting
            && let (Some(model), Some(video)) = (&self.room.studio.model, self.video_element())
        {
            host::mesh_surface(&video);
            model.wake(&video, cx);
            set = self.room.studio.stage(
                turntable::Surface {
                    model: model.clone(),
                    video,
                    angle: self.room.studio.angle,
                    lines,
                    curve: curved,
                },
                cab_w,
                cx,
            );
        } else if let Some(video) = self.video_element() {
            host::native_surface(&video);
        }
        let mut extras = div()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .flex_none()
            .h(px(36.));
        if tube {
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
                    .bg(rgba(0x151e2bee))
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
        if tube {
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
                    .bg(rgba(0x151e2bee))
                    .text_color(rgb(if curved { self.room.color() } else { SILVER }))
                    .child("Curve")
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
                    .bg(rgba(0x151e2bee))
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
        if can_project {
            if self.room.studio.adjusting {
                extras = self.room.studio.controls(cx);
            } else {
                let button = |id: &'static str, title: &'static str| {
                    div()
                        .id(id)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .h(px(36.))
                        .px_2()
                        .text_sm()
                        .bg(rgba(0x151e2bee))
                        .child(title)
                };
                if projecting {
                    extras = extras.child(button("placement", "3D").on_click(cx.listener(
                        |ui, _, _, cx| {
                            ui.room.studio.adjusting = true;
                            cx.notify();
                        },
                    )));
                }
            }
        }
        #[cfg(target_family = "wasm")]
        if has_cabinet
            && !self.room.studio.adjusting
            && !moving
            && let Some(video) = self.video_element()
        {
            if video.get_attribute("data-native-player").as_deref() == Some("inline") {
                extras = extras.child(
                    div()
                        .id("return-television")
                        .cursor_pointer()
                        .px_2()
                        .h(px(36.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(rgb(NAVY))
                        .child("Back to TV")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let _ = video.remove_attribute("data-native-player");
                            cx.notify();
                        })),
                );
            } else {
                set = div()
                    .relative()
                    .when(projecting, |d| d.size_full())
                    .child(set)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .id("watch-in-player")
                            .cursor_pointer()
                            .on_click(cx.listener(move |_, _, _, cx| {
                                host::open_native(&video);
                                cx.notify();
                            })),
                    );
            }
        }
        let stage = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .text_color(rgb(material::PAPER))
            .relative()
            .child(heading.relative())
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
                    .child(self.room.controls(false, cx))
                    .child(action("tv-pause", if paused { "▶" } else { "Ⅱ" }).on_click(
                        cx.listener(|ui, _, _, cx| {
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
        assert_eq!(&bytes[8 + n + 8..8 + n + 12], b"WEBP");
    }
    #[test]
    fn raster_scales_with_fields_and_rejects_pixel_aliases() {
        let ntsc = Raster::new(480, 480., 2.);
        let pal = Raster::new(576, 576., 2.);
        assert_eq!(ntsc.pitch, 2.);
        assert_eq!(ntsc.pitch, pal.pitch);
        assert_eq!(ntsc.shade, pal.shade);
        assert!((0.1..0.22).contains(&ntsc.shade));
        assert_eq!(Raster::new(480, 160., 1.).shade, 0.);
        assert!(Raster::new(480, 160., 3.).shade > 0.);
        assert!(Raster::new(576, 480., 2.).pitch < ntsc.pitch);
    }
    #[test]
    fn cabinet_fits_the_source_without_distorting_badges_or_knobs() {
        let mut room = Room::default();
        for (i, (w, h, view)) in [
            (640., 480., Display::Heritage),
            (1920., 1080., Display::Heritage),
            (1920., 804., Display::Heritage),
            (720., 1280., Display::Heritage),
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
