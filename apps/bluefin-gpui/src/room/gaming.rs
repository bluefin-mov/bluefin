//! Fixed theater presentation using the existing seated room and its measured
//! screen aperture. GPUI draws the current emulator image directly. No canvas
//! capture, media decoder, readback or extra game instance is introduced.
use super::*;

struct Picture {
    room: [f32; 5],
    screen: [f32; 4],
}
fn placement(width: f32, height: f32, aspect: f32) -> Picture {
    let portrait = width < height * 0.85;
    let (iw, ih, [x, y, sw, sh]): (f32, f32, [f32; 4]) = if portrait {
        (810., 1755., [66., 747., 678., 382.])
    } else {
        (1600., 900., [378., 221., 844., 475.])
    };
    let scale = (width / iw)
        .max(height / ih)
        .min(width * 0.94 / sw)
        .min(height * 0.87 / sh);
    let origin = |span: f32, image: f32, focus: f32| {
        let remaining = span - image * scale;
        (span * 0.5 - focus * scale).clamp(remaining.min(0.), remaining.max(0.))
    };
    let left = origin(width, iw, x + sw * 0.5);
    let top = origin(height, ih, y + sh * 0.5);
    let fw = sw.min(sh * aspect);
    let fh = fw / aspect;
    Picture {
        room: [left, top, iw * scale, ih * scale, scale],
        screen: [
            left + (x + (sw - fw) * 0.5) * scale,
            top + (y + (sh - fh) * 0.5) * scale,
            fw * scale,
            fh * scale,
        ],
    }
}
impl Room {
    pub(crate) fn game_picture(
        &self,
        frame: Arc<gpui::RenderImage>,
        width: f32,
        height: f32,
        aspect: f32,
    ) -> gpui::Div {
        static LANDSCAPE: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
        static PORTRAIT: std::sync::OnceLock<Arc<gpui::Image>> = std::sync::OnceLock::new();
        let portrait = width < height * 0.85;
        let image = if portrait { &PORTRAIT } else { &LANDSCAPE }.get_or_init(|| {
            let bytes: &[u8] = if portrait {
                include_bytes!("../../assets/cabinets/upright-2.webp")
            } else {
                include_bytes!("../../assets/cabinets/seat-2.webp")
            };
            Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Webp,
                bytes.to_vec(),
            ))
        });
        let Picture {
            room: [x, y, w, h, _],
            screen: [sx, sy, sw, sh],
        } = placement(width, height, aspect);
        div()
            .relative()
            .overflow_hidden()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .bg(rgb(0))
            .child(
                img(image.clone())
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h)),
            )
            .child(
                img(frame)
                    .absolute()
                    .left(px(sx))
                    .top(px(sy))
                    .w(px(sw))
                    .h(px(sh)),
            )
    }
}
#[test]
fn game_frame_stays_inside_theater_aperture_without_stretching() {
    for (w, h) in [
        (320., 400.),
        (390., 844.),
        (844., 390.),
        (1280., 720.),
        (1920., 1080.),
    ] {
        for aspect in [1., 1.3333334, 1.7777778, 2.] {
            let Picture {
                screen: [x, y, sw, sh],
                ..
            } = placement(w, h, aspect);
            assert!(x >= 0. && y >= 0. && x + sw <= w + 0.01 && y + sh <= h + 0.01);
            assert!((sw / sh - aspect).abs() < 0.001);
        }
    }
}
