//! On the canvas-only backend the browser still composites the decoder.
//! Rasterize just the rigid model on a change of pose, never on a video
//! frame. Keep one bounded image and release the previous atlas entry.
use super::*;

pub(super) struct Pose {
    atlas: image::RgbaImage,
    key: Option<(u32, u32, u32, [u32; 4])>,
    image: Option<Arc<RenderImage>>,
}

impl Pose {
    pub(super) fn new(bytes: &[u8]) -> Option<Self> {
        let atlas = image::load_from_memory_with_format(bytes, image::ImageFormat::WebP)
            .ok()?
            .into_rgba8();
        Some(Self {
            atlas,
            key: None,
            image: None,
        })
    }

    pub(super) fn paint(
        &mut self,
        vertices: &[u8],
        angle: f32,
        ratio: f32,
        rect: Bounds<Pixels>,
        lamp: [f32; 4],
        w: &mut Window,
    ) {
        let (dw, dh) = room::extension(ratio);
        let (sin, cos) = angle.sin_cos();
        let span = (0.61 + dw) * cos.abs() + 0.53 * sin.abs();
        let extent = 0.467 + dh;
        let scale = f32::from(rect.size.width) / (0.61 + dw);
        let density = (w.scale_factor() * scale).min(896. / span.max(extent));
        let width = (span * density).ceil().max(1.) as u32;
        let height = (extent * density).ceil().max(1.) as u32;
        let key = (
            angle.to_bits(),
            ratio.to_bits(),
            width,
            lamp.map(f32::to_bits),
        );
        if self.key != Some(key) {
            let mut output = image::RgbaImage::new(width, height);
            let mut depth = vec![f32::INFINITY; (width * height) as usize];
            let vertex = |v: &[u8]| {
                let coord = |i: usize| i16::from_le_bytes([v[i], v[i + 1]]) as f32 / 10000.;
                let uv = |i: usize| u16::from_le_bytes([v[i], v[i + 1]]) as f32 * (2047. / 65535.);
                let (x, y, z) = (coord(0), coord(2), coord(4));
                let x = x + dw * ((x + 0.065402) / 0.18).clamp(-0.5, 0.5);
                let z = z + dh * ((z + 0.057) / 0.026).clamp(-0.5, 0.5);
                [
                    (x * cos + y * sin + span * 0.5) * density,
                    (extent * 0.5 - z) * density,
                    y * cos - x * sin,
                    uv(8),
                    uv(10),
                ]
            };
            for tri in vertices.chunks_exact(48) {
                if tri[6] != 0 {
                    continue;
                }
                let (a, b, c) = (vertex(tri), vertex(&tri[16..]), vertex(&tri[32..]));
                let cross = |x: f32, y: f32, p: [f32; 5]| x * (p[1] - a[1]) - y * (p[0] - a[0]);
                let det = cross(b[0] - a[0], b[1] - a[1], c);
                if det.abs() < 0.001 {
                    continue;
                }
                let range = |i: usize, limit: u32| {
                    (a[i].min(b[i]).min(c[i]) as u32)
                        ..(a[i].max(b[i]).max(c[i]).ceil() as u32).min(limit)
                };
                for y in range(1, height) {
                    for x in range(0, width) {
                        let (dx, dy) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                        let u = cross(dx, dy, c) / det;
                        let v = -cross(dx, dy, b) / det;
                        if u < 0. || v < 0. || u + v > 1. {
                            continue;
                        }
                        let mix = |i: usize| a[i] + u * (b[i] - a[i]) + v * (c[i] - a[i]);
                        let closest = &mut depth[(y * width + x) as usize];
                        let z = mix(2);
                        if z >= *closest {
                            continue;
                        }
                        *closest = z;
                        let texel = |i| (mix(i).round() as u32).min(2047);
                        let mut color = *self.atlas.get_pixel(texel(3), texel(4));
                        let power = lamp[3]
                            * (1.4
                                - 0.48 * x as f32 / width as f32
                                - 0.34 * y as f32 / height as f32);
                        for k in 0..3 {
                            color[k] =
                                (color[k] as f32 * (0.4 + power * (0.44 + 0.62 * lamp[k]))) as u8;
                        }
                        output.put_pixel(x, y, color);
                    }
                }
            }
            if let Some(old) = self.image.replace(image_for(output)) {
                let _ = w.drop_image(old);
            }
            self.key = Some(key);
        }
        let region = Bounds::new(
            rect.center() - gpui::point(px(span * scale * 0.5), px(extent * scale * 0.5)),
            size(px(span * scale), px(extent * scale)),
        );
        if let Some(frame) = &self.image {
            let _ = w.paint_image(region, region, Default::default(), frame.clone(), 0, false);
        }
    }
}
