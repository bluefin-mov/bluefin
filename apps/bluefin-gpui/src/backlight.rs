//! Ambient lighting for planar players. The WebGPU cabinet instead reads
//! its existing picture texture directly in the vertex shader.
use super::*;

#[derive(Default)]
pub(super) struct Halo {
    cache: std::rc::Rc<std::cell::RefCell<Option<(Colors, Arc<RenderImage>)>>>,
    #[cfg(target_family = "wasm")]
    data: std::cell::RefCell<Sampler>,
}

impl Halo {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

const N: usize = 8;
type Colors = [[u32; N]; 4];

fn perimeter(mut sample: impl FnMut(f32, f32) -> [u8; 3]) -> Colors {
    std::array::from_fn(|side| {
        std::array::from_fn(|i| {
            let mut energy = [0.; 3];
            for j in 0..5 {
                let t = (i as f32 + (j as f32 - 2.) * 0.33 + 0.5) / N as f32;
                let edge = |depth| match side {
                    0 => (t, depth),
                    1 => (t, 1. - depth),
                    2 => (depth, t),
                    _ => (1. - depth, t),
                };
                let (x, y) = edge(0.04);
                let a = sample(x, y);
                let (x, y) = edge(0.12);
                let b = sample(x, y);
                for k in 0..3 {
                    energy[k] +=
                        (f32::from(a[k]).powi(2)).max(f32::from(b[k]).powi(2) * 0.73) * 0.2;
                }
            }
            energy.into_iter().fold(0, |color, value| {
                color << 8 | (value.sqrt() as u32).min(255)
            })
        })
    })
}

#[cfg(target_family = "wasm")]
#[derive(Default)]
struct Sampler {
    canvas: Option<web_sys::CanvasRenderingContext2d>,
    colors: Option<Colors>,
    blocked: bool,
    last: f64,
    pending: bool,
}

#[cfg(target_family = "wasm")]
impl Sampler {
    fn read(&mut self, v: &web_sys::HtmlVideoElement) -> Option<Colors> {
        use wasm_bindgen::JsCast;
        const W: u32 = 24;
        const H: u32 = 14;
        if self.canvas.is_none() {
            let c = web_sys::window()?
                .document()?
                .create_element("canvas")
                .ok()?
                .dyn_into::<web_sys::HtmlCanvasElement>()
                .ok()?;
            c.set_width(W);
            c.set_height(H);
            self.canvas = Some(c.get_context("2d").ok()??.dyn_into().ok()?);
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
            let coord = |s: f32, n: u32| (s * n as f32).floor().clamp(0., (n - 1) as f32) as u32;
            let k = ((coord(y, H) * W + coord(x, W)) * 4) as usize;
            [data[k], data[k + 1], data[k + 2]]
        }))
    }
}

impl Bluefin {
    #[cfg(target_family = "wasm")]
    fn edge_colors(&self, cx: &mut Context<Self>) -> Option<Colors> {
        let v = self.video_element()?;
        if !turntable::Model::permitted(&v)
            || !(v.current_src().starts_with("blob:") || v.cross_origin().is_some())
        {
            return None;
        }
        let mut state = self.room.halo.data.borrow_mut();
        if state.blocked {
            return None;
        }
        if !state.pending && (state.colors.is_none() || state.last != v.current_time()) {
            state.last = v.current_time();
            state.colors = state.read(&v);
            if state.colors.is_none() {
                state.blocked = true;
                return None;
            }
        }
        if !v.paused() && !state.pending {
            state.pending = true;
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(100));
            cx.spawn(async move |owner, cx| {
                timer.await;
                owner
                    .update(cx, |ui, cx| {
                        ui.room.halo.data.borrow_mut().pending = false;
                        if ui.room.leds && ui.player.is_some() {
                            cx.notify();
                        }
                    })
                    .ok();
            })
            .detach();
        }
        state.colors
    }

    #[cfg(not(target_family = "wasm"))]
    fn edge_colors(&self, _cx: &mut Context<Self>) -> Option<Colors> {
        let f = self.frame.as_ref()?;
        let size = f.size(0);
        let (w, h) = (size.width.0 as usize, size.height.0 as usize);
        let bytes = f.as_bytes(0)?;
        if w == 0 || h == 0 || bytes.len() < w * h * 4 {
            return None;
        }
        Some(perimeter(|x, y| {
            let coord = |s: f32, n: usize| ((s * n as f32) as usize).min(n - 1);
            let k = (coord(y, h) * w + coord(x, w)) * 4;
            [bytes[k + 2], bytes[k + 1], bytes[k]]
        }))
    }

    pub(super) fn backlight(&self, width: f32, height: f32, cx: &mut Context<Self>) -> gpui::Div {
        // Protected pictures stay on the native decoder. Only spill the
        // selected room white or accent if no pixels are available.
        let edges = self.edge_colors(cx).unwrap_or([[self.room.color(); N]; 4]);
        let cache = self.room.halo.cache.clone();
        let (dw, dh) = (width * 1.76, height * 1.96);
        div()
            .absolute()
            .top(gpui::relative(0.5))
            .left(gpui::relative(0.5))
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        let mut cache = cache.borrow_mut();
                        if cache.as_ref().is_none_or(|(colors, _)| *colors != edges) {
                            let light = image_for(diffuse(&edges));
                            if let Some((_, old)) = cache.replace((edges, light)) {
                                let _ = window.drop_image(old);
                            }
                        }
                        if let Some((_, image)) = &*cache {
                            let _ = window.paint_image(
                                b,
                                b,
                                Default::default(),
                                image.clone(),
                                0,
                                false,
                            );
                        }
                    },
                )
                .absolute()
                .left(px(-dw * 0.5))
                .top(px(-dh * 0.5))
                .w(px(dw))
                .h(px(dh)),
            )
    }
}

#[test]
fn backlight_preserves_screen_directions() {
    let edges = perimeter(|x, y| {
        if y < 0.15 {
            [252, 0, 0]
        } else if y > 0.85 {
            [0, 0, 245]
        } else if x < 0.5 {
            [0, 225, 0]
        } else {
            [213, 213, 0]
        }
    });
    assert_eq!(edges[0][3], 0xfc0000);
    assert_eq!(edges[1][4], 0x0000f5);
    assert_eq!(edges[2][3], 0x00e100);
    assert_eq!(edges[3][3], 0xd5d500);
}

// A small continuous field avoids hard seams on backends without
// shadow blur. Scale it with the same bilinear sampler as the artwork.
fn diffuse(edges: &Colors) -> image::RgbaImage {
    image::RgbaImage::from_fn(88, 68, |x, y| {
        let x = (x as f32 + 0.5) / 88. * 1.76 - 0.88;
        let y = (y as f32 + 0.5) / 68. * 1.96 - 0.98;
        let mut energy = [0.; 3];
        let mut weight = 0.;
        for (side, colors) in edges.iter().enumerate() {
            let (a, b) = if side < 2 { (x, y) } else { (y, x) };
            let depth = (b - if side % 2 == 0 { -0.5 } else { 0.5 }).abs();
            if depth > 0.46 {
                continue;
            }
            for (i, &color) in colors.iter().enumerate() {
                let dx = a + 0.5 - (i as f32 + 0.5) / N as f32;
                let q = 1. + (dx * 7.).powi(2) + (depth * 4.8).powi(2);
                let factor = 1. / (q * q);
                weight += factor;
                for (k, sum) in energy.iter_mut().enumerate() {
                    *sum += factor * ((color >> (16 - k * 8)) & 255) as f32;
                }
            }
        }
        let [r, g, b] = energy.map(|v| (v / weight.max(0.001_f32)) as u8);
        let alpha = (r.max(g).max(b) as f32 * 0.66 * weight.min(1.7) / 1.7) as u8;
        image::Rgba([r, g, b, alpha])
    })
}
