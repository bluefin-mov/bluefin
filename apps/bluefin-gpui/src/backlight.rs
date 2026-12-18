//! Lighting for the fixed camera. The media stays on the original decoder.
//! Only a thumbnail is needed for all four strips and the reflected picture.
use super::*;
use cabinets::Cabinet;
use std::{cell::RefCell, rc::Rc};

mod surface;

#[derive(Default)]
pub(super) struct Halo {
    cache: Rc<RefCell<surface::Cache>>,
    #[cfg(target_family = "wasm")]
    data: Rc<RefCell<Sampler>>,
}

impl Halo {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

const W: usize = 128;
const H: usize = 72;
const N: usize = 48;
const REFLECTION: usize = 12;
type Color = [u8; 3];
type Strip = [Color; N];

#[derive(PartialEq)]
struct Light {
    edges: [Strip; 4],
    mirror: [Strip; REFLECTION],
}

// Ignore symmetric encoded black bars, not individual dark zones of a scene.
// Inspect the complete row/column so a black patch never moves its own LED.
fn bars(len: usize, mut dark: impl FnMut(usize) -> bool) -> usize {
    let limit = len / 4;
    for i in 0..=limit {
        if !dark(i) || !dark(len - 1 - i) {
            return i;
        }
    }
    0
}

fn radiance(c: Color) -> [f32; 3] {
    c.map(|v| f32::from(v).powi(2))
}

fn perimeter(sample: impl Fn(usize, usize) -> Color) -> Light {
    let dark = |x, y| sample(x, y).into_iter().max().unwrap_or(0) <= 14;
    let top = bars(H, |y| (0..W).step_by(3).all(|x| dark(x, y)));
    let left = bars(W, |x| (top..H - top).step_by(2).all(|y| dark(x, y)));
    let (width, height) = (W - left * 2, H - top * 2);
    let edges = std::array::from_fn(|side| {
        let (span, depth) = if side < 2 {
            (width, height)
        } else {
            (height, width)
        };
        std::array::from_fn(|i| {
            let mut sum = [0.; 3];
            // Integrate the first few percent of the active image in linear
            // light. No channel-wise maxima or 'fill' from the centre.
            for (j, weight) in [0.56, 0.30, 0.14].into_iter().enumerate() {
                let d = (j * depth + 32) / 64;
                for k in 0..3 {
                    let a = (6 * i + 2 * k + 1) * span / (6 * N);
                    let (x, y) = match side {
                        0 => (a, d),
                        1 => (a, height - 1 - d),
                        2 => (d, a),
                        _ => (width - 1 - d, a),
                    };
                    let energy = radiance(sample(left + x, top + y));
                    for (value, c) in sum.iter_mut().zip(energy) {
                        *value += c * (weight / 3.);
                    }
                }
            }
            sum.map(|v| v.sqrt().round() as u8)
        })
    });
    let mirror = std::array::from_fn(|row| {
        std::array::from_fn(|i| {
            let x = left + (2 * i + 1) * width / (2 * N);
            let y = top + height - 1 - row * height / (REFLECTION * 3);
            sample(x, y)
        })
    });
    Light { edges, mirror }
}

#[cfg(target_family = "wasm")]
#[derive(Default)]
struct Sampler {
    canvas: Option<web_sys::CanvasRenderingContext2d>,
    light: Option<Rc<Light>>,
    last: Option<f64>,
    pending: bool,
}

#[cfg(target_family = "wasm")]
impl Sampler {
    fn read(&mut self, v: &web_sys::HtmlVideoElement) -> Option<Light> {
        use wasm_bindgen::JsCast;
        if self.canvas.is_none() {
            let c = web_sys::window()?
                .document()?
                .create_element("canvas")
                .ok()?
                .dyn_into::<web_sys::HtmlCanvasElement>()
                .ok()?;
            c.set_width(W as u32);
            c.set_height(H as u32);
            let settings = js_sys::Object::new();
            js_sys::Reflect::set(&settings, &"willReadFrequently".into(), &true.into()).ok()?;
            self.canvas = Some(
                c.get_context_with_context_options("2d", &settings)
                    .ok()??
                    .dyn_into()
                    .ok()?,
            );
        }
        let ctx = self.canvas.as_ref()?;
        ctx.draw_image_with_html_video_element_and_dw_and_dh(v, 0., 0., W as f64, H as f64)
            .ok()?;
        let data = ctx
            .get_image_data(0., 0., W as f64, H as f64)
            .ok()?
            .data()
            .0;
        Some(perimeter(|x, y| {
            let k = (y * W + x) * 4;
            [data[k], data[k + 1], data[k + 2]]
        }))
    }
}

enum Frame {
    Pixels(Rc<Light>),
    #[cfg(target_family = "wasm")]
    Display(web_sys::HtmlVideoElement, f64),
}

impl Bluefin {
    #[cfg(target_family = "wasm")]
    fn edge_colors(&self, cx: &mut Context<Self>) -> Option<Frame> {
        let v = self.video_element()?;
        if !turntable::Model::permitted(&v) {
            return None;
        }
        let mut state = self.room.halo.data.borrow_mut();
        let time = v.current_time();
        let readable = v.current_src().starts_with("blob:") || v.cross_origin().is_some();
        if (!state.pending || v.paused()) && state.last != Some(time) {
            state.last = Some(time);
            state.light = if readable {
                state.read(&v).map(Rc::new)
            } else {
                None
            };
        }
        let light = match state.light.clone() {
            Some(data) if readable => Frame::Pixels(data),
            _ => Frame::Display(v.clone(), state.last?),
        };
        if !v.paused() && !state.pending {
            state.pending = true;
            let weak = Rc::downgrade(&self.room.halo.data);
            // Only the diffuse wall field is rate-limited. The native picture
            // keeps its own presentation cadence. Ignore stale source timers.
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(55));
            cx.spawn(async move |owner, cx| {
                timer.await;
                if let Some(state) = weak.upgrade() {
                    state.borrow_mut().pending = false;
                    owner
                        .update(cx, |ui, cx| {
                            if ui.room.video_leds() && ui.room.gallery.is_none() && ui.player.is_some() {
                                cx.notify();
                            }
                        })
                        .ok();
                }
            })
            .detach();
        }
        Some(light)
    }

    #[cfg(not(target_family = "wasm"))]
    fn edge_colors(&self, _cx: &mut Context<Self>) -> Option<Frame> {
        let f = self.frame.as_ref()?;
        let size = f.size(0);
        let (w, h) = (size.width.0 as usize, size.height.0 as usize);
        let bytes = f.as_bytes(0)?;
        if w == 0 || h == 0 || bytes.len() < w * h * 4 {
            return None;
        }
        Some(Frame::Pixels(Rc::new(perimeter(|x, y| {
            let k = (((y * 2 + 1) * h / (2 * H)) * w + (x * 2 + 1) * w / (2 * W)) * 4;
            [bytes[k + 2], bytes[k + 1], bytes[k]]
        }))))
    }

    pub(super) fn backlight(&self, fixture: Fixture, cx: &mut Context<Self>) -> gpui::Div {
        let Some(light) = self.edge_colors(cx) else {
            return div().absolute();
        };
        let cache = self.room.halo.cache.clone();
        let scene = self.room.environment.scene.unwrap_or(Cabinet::Den);
        let art = self.cabinets.image(scene);
        let desk = self.room.environment.desk.clone();
        let lamp = self.room.lamp();
        let [width, height] = fixture.size;
        let [x, y] = fixture.offset;
        let spread = width.min(height) * 0.55;
        let (dw, dh) = (width + 2. * spread, height + 2. * spread);
        div()
            .absolute()
            .top(gpui::relative(0.5))
            .left(gpui::relative(0.5))
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let surface = art.clone().and_then(|i| i.get_render_image(window, cx));
                        let key = surface::Layout::new(
                            scene,
                            fixture,
                            bounds,
                            desk.get(),
                            lamp,
                            window.viewport_size(),
                            surface.is_some(),
                        );
                        cache
                            .borrow_mut()
                            .paint(key, light, surface.as_deref(), window);
                    },
                )
                .absolute()
                .left(px(x - dw * 0.5))
                .top(px(y - dh * 0.5))
                .w(px(dw))
                .h(px(dh)),
            )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Fixture {
    pub size: [f32; 2],
    pub offset: [f32; 2],
    pub panel: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_follow_the_active_frame_even_with_encoded_mattes() {
        for (left, top) in [(0, 0), (11, 0), (0, 9), (7, 5)] {
            let f = perimeter(|x, y| {
                if x < left || x >= W - left || y < top || y >= H - top {
                    [0; 3]
                } else if y < top + 4 {
                    [252, 0, 0]
                } else if y >= H - top - 4 {
                    [0, 0, 245]
                } else if x < left + 6 {
                    [0, 225, 0]
                } else if x >= W - left - 6 {
                    [213, 213, 0]
                } else {
                    [255; 3]
                }
            });
            assert_eq!(
                f.edges.map(|v| v[N / 2]),
                [[252, 0, 0], [0, 0, 245], [0, 225, 0], [213, 213, 0]]
            );
        }
    }

    #[test]
    fn preserves_orientation_and_does_not_invent_light_from_black() {
        let f = perimeter(|x, y| [x as u8 + 26, y as u8 + 20, 0]);
        for side in 0..4 {
            let k = usize::from(side >= 2);
            assert!(f.edges[side].windows(2).all(|a| a[1][k] > a[0][k]));
        }
        assert!(f.mirror[0][4][1] > f.mirror[5][4][1]);
        assert!(
            perimeter(|_, _| [0; 3])
                .edges
                .into_iter()
                .flatten()
                .all(|p| p == [0; 3])
        );
    }
}
