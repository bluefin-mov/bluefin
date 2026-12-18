//! Fixed views baked from the same seated camera. Each entry is the screen
//! aperture at the bezel. The crown of a convex tube sits closer to the
//! viewer than its rim, so the rim sets the bounds of the fixed picture.
use super::*;
const SCREENS: [[f32; 4]; space::TELEVISIONS.len()] = [
    [575., 351., 354., 199.],
    [532., 285., 536., 301.],
    [378., 221., 844., 475.],
    [532., 285., 536., 301.],
    [532., 285., 536., 301.],
    [508., 269., 584., 329.],
    [539., 235., 522., 294.],
    [542., 237., 516., 290.],
    [546., 241., 508., 286.],
    [561., 254., 478., 269.],
    [447., 252., 706., 397.],
];

const UPRIGHT: [[f32; 4]; space::TELEVISIONS.len()] = [
    [158., 769., 388., 218.],
    [111., 696., 587., 331.],
    [66., 747., 678., 382.],
    [111., 696., 587., 331.],
    [111., 696., 587., 331.],
    [86., 680., 638., 359.],
    [119., 644., 570., 322.],
    [123., 646., 563., 318.],
    [127., 649., 557., 314.],
    [143., 663., 524., 295.],
    [32., 668., 746., 419.],
];

type View = (usize, bool);
#[derive(Default)]
pub(super) struct Seat {
    pending: Option<View>,
    active: Option<(View, std::sync::Arc<gpui::Image>)>,
}
impl Room {
    pub(crate) fn load_seat(&mut self, w: &Window, cx: &mut Context<Bluefin>) {
        let area = visible_area(w).size;
        let view = (self.television(), area.width < area.height * 0.85);
        if self.seat.pending.replace(view) == Some(view)
            || self.seat.active.as_ref().is_some_and(|(i, _)| *i == view)
        {
            return;
        }
        let (index, portrait) = view;
        let orientation = if portrait { "upright" } else { "seat" };
        cx.spawn(async move |owner, cx| {
            let Some(bytes) = cabinets::resource(&format!("{orientation}-{index}.webp")).await
            else {
                return;
            };
            let image =
                std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Webp, bytes));
            let _ = owner.update(cx, |ui, cx| {
                if ui.room.seat.pending == Some(view) {
                    ui.room.seat.active = Some((view, image));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
impl Bluefin {
    pub(crate) fn fixed(
        &self,
        video: web_sys::HtmlVideoElement,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let viewport = visible_area(window);
        let index = self.room.television();
        let (width, height) = (
            f32::from(viewport.size.width),
            f32::from(viewport.size.height),
        );
        let portrait = width < height * 0.85;
        let (iw, ih, [x, y, w, h]) = if portrait {
            (810., 1755., UPRIGHT[index])
        } else {
            (1600., 900., SCREENS[index])
        };
        let enlarged = host::television::expanded(&video);
        let scale = if enlarged {
            (width / w).min(height / h) * 0.985
        } else {
            (width / iw)
                .max(height / ih)
                .min(width * 0.94 / w)
                .min(height * 0.87 / h)
        };
        // Keep the entire aperture visible, recentering an off-axis CRT only
        // as far as the frame allows. Never stretch the room to fill a gap.
        let origin = |edge: f32, span: f32, image: f32, focus: f32| {
            let remaining = span - image * scale;
            edge + (span * 0.5 - focus * scale).clamp(remaining.min(0.), remaining.max(0.))
        };
        let left = origin(f32::from(viewport.left()), width, iw, x + w * 0.5);
        let top = origin(f32::from(viewport.top()), height, ih, y + h * 0.5);
        let mut base = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(0x03070d));
        let mut screen = viewport;
        let ready =
            self.room.seat.active.as_ref().filter(|(i, _)| {
                video.has_attribute("data-plain-player") && *i == (index, portrait)
            });
        if let Some((_, image)) = ready {
            let (x, y, w, h) = if index == 2 && video.video_height() > 0 && video.video_width() > 0
            {
                let aspect = video.video_width() as f32 / video.video_height() as f32;
                let fw = w.min(h * aspect);
                let fh = fw / aspect;
                (x + (w - fw) * 0.5, y + (h - fh) * 0.5, fw, fh)
            } else {
                (x, y, w, h)
            };
            screen = Bounds::new(
                gpui::point(px(left + x * scale), px(top + y * scale)),
                gpui::size(px(w * scale), px(h * scale)),
            );
            base = base.child(
                img(image.clone())
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(iw * scale))
                    .h(px(ih * scale))
                    .object_fit(ObjectFit::Contain),
            );
            let tint = if self.room.auto_white || self.room.hue != 0 {
                self.room.light(22)
            } else {
                rgba(0)
            };
            base = base.child(div().absolute().inset_0().bg(tint));
            base = base.child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x02071100 | ((5 - self.room.level) as u32 * 36))),
            );
        }
        if ready.is_some() && index != 2 {
            let center = screen.center();
            let size = window.viewport_size();
            let fixture = backlight::Fixture {
                size: [w * scale, h * scale],
                offset: [
                    f32::from(center.x - size.width * 0.5),
                    f32::from(center.y - size.height * 0.5),
                ],
                panel: matches!(index, 1 | 3 | 4 | 9 | 10),
            };
            self.room
                .environment
                .desk
                .set(f32::from(screen.bottom()) / f32::from(size.height).max(1.));
            base = base.child(self.backlight(fixture, cx));
        }
        let tube = ready.is_some() && matches!(index, 0 | 5 | 6 | 7 | 8);
        let options = host::television::Options {
            lines: self.room.lines,
            curved: self.room.curved,
            tube,
            model: false,
            pan: false,
            lamp: self.room.color(),
            level: self.room.level,
            auto: self.room.auto_white,
        };
        let lamp = self.room.lamp();
        base.child(
            gpui::canvas(
                |_, _, _| (),
                move |_, _, win, _| {
                    if video.has_attribute("data-native-player") || host::television::native(&video)
                    {
                        host::television::hide(&video);
                        return;
                    }
                    host::place_video(&video, screen, 0.);
                    if tube {
                        let raster = options.lines.then(|| {
                            Raster::new(
                                video.video_height(),
                                f32::from(screen.size.height),
                                win.scale_factor(),
                            )
                        });
                        host::set_tube(&video, raster, options.curved, index == 0, lamp);
                    } else {
                        host::clear_tube(&video)
                    }
                    host::television::place(&video, viewport, options);
                },
            )
            .size_full(),
        )
    }
}
