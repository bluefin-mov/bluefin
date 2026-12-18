//! A cross-origin video can be displayed without permission to read pixels.
//! Keep it in a separate, display-only canvas chain. All three masks are
//! built exclusively from the room plate, never from the movie.
use super::*;
use wasm_bindgen::{Clamped, JsCast};
use web_sys::{
    CanvasRenderingContext2d as Context2d, HtmlCanvasElement as Canvas, HtmlVideoElement, ImageData,
};

struct Layer {
    canvas: Canvas,
    ctx: Context2d,
}
impl Layer {
    fn new(w: u32, h: u32) -> Option<Self> {
        let canvas: Canvas = web_sys::window()?
            .document()?
            .create_element("canvas")
            .ok()?
            .dyn_into()
            .ok()?;
        canvas.set_width(w);
        canvas.set_height(h);
        let ctx = canvas.get_context("2d").ok()??.dyn_into().ok()?;
        Some(Self { canvas, ctx })
    }
    fn draw(&self, source: &Canvas, [x, y, w, h]: [f64; 4], [a, b, c, d]: [f64; 4]) -> Option<()> {
        self.ctx
            .draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                source, x, y, w, h, a, b, c, d,
            )
            .ok()
    }
}

pub(super) struct Projection {
    root: web_sys::Element,
    source: Layer,
    diffuse: Layer,
    scratch: Layer,
    result: Layer,
    masks: Vec<Canvas>,
    stamp: Option<f64>,
}
impl Drop for Projection {
    fn drop(&mut self) {
        self.root.remove();
    }
}

impl Projection {
    pub(super) fn new(map: &Map) -> Option<Self> {
        let doc = web_sys::window()?.document()?;
        let root = doc.create_element("div").ok()?;
        root.set_id("bf-reflection");
        root.set_attribute("aria-hidden", "true").ok()?;
        let b = map.layout.bounds;
        root.set_attribute(
            "style",
            &format!(
                "left:{}px;top:{}px;width:{}px;height:{}px",
                f32::from(b.left()),
                f32::from(b.top()),
                f32::from(b.size.width),
                f32::from(b.size.height)
            ),
        )
        .ok()?;
        let [w, h] = map.size;
        let mut masks = Vec::new();
        for layer in 0..3 {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for p in &map.samples {
                let strength = [p.horizontal, p.vertical, p.reflection][layer].gain;
                let tint = (u32::from(p.tint[0]) + u32::from(p.tint[1]) + u32::from(p.tint[2]))
                    as f32
                    / (3. * 255.);
                rgba[p.pixel as usize * 4 + 3] =
                    (strength as f32 * tint * [0.66, 0.66, 0.48][layer]) as u8;
            }
            let mask = Layer::new(w, h)?;
            let data = ImageData::new_with_u8_clamped_array_and_sh(Clamped(&rgba), w, h).ok()?;
            mask.ctx.put_image_data(&data, 0., 0.).ok()?;
            masks.push(mask.canvas);
        }
        let source = Layer::new(48, 28)?;
        let diffuse = Layer::new(12, 12)?;
        let scratch = Layer::new(w, h)?;
        let result = Layer::new(w, h)?;
        result.ctx.set_global_composite_operation("lighter").ok()?;
        root.append_child(&result.canvas).ok()?;
        doc.body()?.append_child(&root).ok()?;
        Some(Self {
            root,
            source,
            diffuse,
            scratch,
            result,
            masks,
            stamp: None,
        })
    }

    pub(super) fn paint(&mut self, video: &HtmlVideoElement, stamp: f64, map: &Map) -> Option<()> {
        if self.stamp == Some(stamp) {
            return Some(());
        }
        let [w, h] = map.size.map(f64::from);
        let b = map.layout.bounds;
        let sx = w / f64::from(f32::from(b.size.width));
        let sy = h / f64::from(f32::from(b.size.height));
        let [cx, cy] = map.layout.center;
        let x = f64::from(cx - f32::from(b.left())) * sx;
        let y = f64::from(cy - f32::from(b.top())) * sy;
        let [width, height] = map.layout.fixture.size.map(f64::from);
        let (a, b) = (width * sx, height * sy);
        let (l, t) = (x - a / 2., y - b / 2.);
        self.result.ctx.clear_rect(0., 0., w, h);
        self.source
            .ctx
            .draw_image_with_html_video_element_and_dw_and_dh(video, 0., 0., 48., 28.)
            .ok()?;
        // Downsample along each strip only. Widen the penumbra without
        // mixing in pixels further into the frame. Retain the full thumbnail
        // for the sharper specular image on the console.
        let image = &self.source.canvas;
        for (edge, offset) in [(0., 0.), (1., 11.)] {
            self.diffuse
                .draw(image, [0., 27. * edge, 48., 1.], [1., offset, 10., 1.])?;
            self.diffuse
                .draw(image, [47. * edge, 0., 1., 28.], [offset, 1., 1., 10.])?;
        }
        let src = &self.diffuse.canvas;
        let layer = &self.scratch;
        for (i, mask) in self.masks.iter().enumerate() {
            let ctx = &layer.ctx;
            ctx.set_global_composite_operation("source-over").ok()?;
            ctx.clear_rect(0., 0., w, h);
            match i {
                0 => {
                    for (v, dy, dh) in [(0., 0., y), (11., y, h - y)] {
                        layer.draw(src, [1., v, 10., 1.], [l, dy, a, dh])?;
                        if l > 0. {
                            layer.draw(src, [1., v, 1., 1.], [0., dy, l, dh])?;
                        }
                        if l + a < w {
                            layer.draw(src, [10., v, 1., 1.], [l + a, dy, w - l - a, dh])?;
                        }
                    }
                }
                1 => {
                    for (u, dx, dw) in [(0., 0., x), (11., x, w - x)] {
                        layer.draw(src, [u, 1., 1., 10.], [dx, t, dw, b])?;
                        if t > 0. {
                            layer.draw(src, [u, 1., 1., 1.], [dx, 0., dw, t])?;
                        }
                        if t + b < h {
                            layer.draw(src, [u, 10., 1., 1.], [dx, t + b, dw, h - t - b])?;
                        }
                    }
                }
                _ => {
                    ctx.save();
                    ctx.scale(1., -1.).ok()?;
                    let mirror = layer.draw(
                        image,
                        [0., 18., 48., 10.],
                        [l - 0.025 * a, -t - 1.025 * b - b / 3., a * 1.05, b / 3.],
                    );
                    ctx.restore();
                    mirror?;
                }
            }
            ctx.set_global_composite_operation("destination-in").ok()?;
            ctx.draw_image_with_html_canvas_element(mask, 0., 0.).ok()?;
            self.result
                .ctx
                .draw_image_with_html_canvas_element(&layer.canvas, 0., 0.)
                .ok()?;
        }
        self.stamp = Some(stamp);
        Some(())
    }
}
