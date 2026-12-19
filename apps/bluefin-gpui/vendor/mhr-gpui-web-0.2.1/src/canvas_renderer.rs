//! Browser-native scene playback. Layout, shaping, hit tests, and gesture
//! recognition stay in GPUI. The browser composites cached artwork and glyph
//! runs at the device pixel ratio, without GPU readback or resizing on pans.
use anyhow::{Result, anyhow, ensure};
use gpui::{
    AtlasBackend, AtlasKey, AtlasState, AtlasTextureId, AtlasTextureKind, AtlasTile, Background,
    Bounds, Corners, DevicePixels, Hsla, PlatformAtlas, PrimitiveBatch, ScaledPixels, Scene, Size,
    TileId, TransformationMatrix,
};
use std::{borrow::Cow, cell::RefCell, collections::HashMap, sync::Arc};
use wasm_bindgen::{Clamped, JsCast};
use web_sys::{CanvasRenderingContext2d as Context, HtmlCanvasElement as Canvas, ImageData};

type Rect = Bounds<ScaledPixels>;
fn context(canvas: &Canvas) -> Result<Context> {
    canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into().ok())
        .ok_or_else(|| anyhow!("2D drawing unavailable"))
}
fn surface(w: u32, h: u32) -> Result<(Canvas, Context)> {
    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.create_element("canvas").ok())
        .and_then(|e| e.dyn_into::<Canvas>().ok())
        .ok_or_else(|| anyhow!("Image buffer unavailable"))?;
    canvas.set_width(w);
    canvas.set_height(h);
    let ctx = context(&canvas)?;
    Ok((canvas, ctx))
}
fn upload(ctx: &Context, pixels: &[u8], w: u32, h: u32, x: u32, y: u32) -> Result<()> {
    ImageData::new_with_u8_clamped_array_and_sh(Clamped(pixels), w, h)
        .and_then(|im| ctx.put_image_data(&im, x as f64, y as f64))
        .map_err(|_| anyhow!("Image upload failed"))
}

// A shelf allocator for small glyph masks. A reset discards the colorized
// copies only. Original coverage remains valid for all live GPUI atlas keys.
const SIDE: u32 = 1024;
#[derive(Default)]
struct Sheet {
    surface: Option<(Canvas, Context)>,
    slots: HashMap<(u32, [u8; 3]), (u32, u32)>,
    x: u32,
    y: u32,
    row: u32,
}
impl Sheet {
    fn glyph(
        &mut self,
        id: u32,
        rgb: [u8; 3],
        w: u32,
        h: u32,
        mask: &[u8],
    ) -> Result<(&Canvas, u32, u32)> {
        if self.surface.is_none() {
            self.surface = Some(surface(SIDE, SIDE)?);
        }
        let (canvas, ctx) = self.surface.as_ref().unwrap();
        if let Some(&(x, y)) = self.slots.get(&(id, rgb)) {
            return Ok((canvas, x, y));
        }
        if self.x + w > SIDE {
            self.x = 0;
            self.y += self.row;
            self.row = 0;
        }
        if self.y + h > SIDE {
            self.slots.clear();
            self.x = 0;
            self.y = 0;
            self.row = 0;
        }
        let (x, y) = (self.x, self.y);
        let mut data = Vec::with_capacity(mask.len() * 4);
        for a in mask {
            data.extend_from_slice(&[rgb[0], rgb[1], rgb[2], *a]);
        }
        upload(ctx, &data, w, h, x, y)?;
        self.slots.insert((id, rgb), (x, y));
        self.x += w;
        self.row = self.row.max(h);
        Ok((canvas, x, y))
    }
}
enum Asset {
    Mask(Vec<u8>),
    Image(Canvas),
}
#[derive(Default)]
struct Cache {
    next: u32,
    assets: HashMap<u32, Asset>,
    sheet: Sheet,
}
impl AtlasBackend for Cache {
    fn insert(
        &mut self,
        kind: AtlasTextureKind,
        size: Size<DevicePixels>,
        bytes: &[u8],
    ) -> Result<AtlasTile> {
        let (w, h) = (size.width.0 as u32, size.height.0 as u32);
        ensure!(
            w > 0 && h > 0 && w <= 16384 && h <= 16384,
            "Invalid image size"
        );
        let len = w as usize * h as usize;
        let asset = if kind == AtlasTextureKind::Polychrome {
            ensure!(bytes.len() == len * 4, "Invalid color image");
            let (canvas, ctx) = surface(w, h)?;
            let mut rgba = bytes.to_vec();
            for p in rgba.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            upload(&ctx, &rgba, w, h, 0, 0)?;
            Asset::Image(canvas)
        } else {
            ensure!(bytes.len() == len && w <= SIDE && h <= SIDE, "Invalid mask");
            Asset::Mask(bytes.to_vec())
        };
        self.next = self
            .next
            .checked_add(1)
            .ok_or_else(|| anyhow!("Image identifiers exhausted"))?;
        self.assets.insert(self.next, asset);
        Ok(AtlasTile {
            texture_id: AtlasTextureId { index: 0, kind },
            tile_id: TileId(self.next),
            padding: 0,
            bounds: Bounds {
                origin: Default::default(),
                size,
            },
        })
    }
    fn remove(&mut self, tile: AtlasTile) {
        if let Some(Asset::Image(c)) = self.assets.remove(&tile.tile_id.0) {
            c.set_width(0);
        }
    }
}
#[derive(Default)]
pub(crate) struct Atlas(RefCell<AtlasState<Cache>>);
impl PlatformAtlas for Atlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> Result<Option<AtlasTile>> {
        self.0.borrow_mut().get_or_insert_with(key, build)
    }
    fn remove(&self, key: &AtlasKey) {
        self.0.borrow_mut().remove(key)
    }
}
fn rgba(color: Hsla) -> ([u8; 3], f64) {
    let c = color.to_rgb();
    (
        [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8),
        c.a as f64,
    )
}
fn css(color: Hsla) -> String {
    let ([r, g, b], a) = rgba(color);
    format!("#{r:02x}{g:02x}{b:02x}{:02x}", (a * 255.).round() as u8)
}
fn rect(b: Rect) -> [f64; 4] {
    [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0].map(f64::from)
}
fn shape(c: &Context, b: Rect, r: Corners<ScaledPixels>) {
    let [x, y, w, h] = rect(b);
    c.begin_path();
    if r == Default::default() {
        c.rect(x, y, w, h);
        return;
    }
    let [tl, tr, br, bl] = [r.top_left, r.top_right, r.bottom_right, r.bottom_left]
        .map(|v| f64::from(v.0).min(w.min(h) * 0.5));
    // Circular corners also work on browsers predating roundRect.
    c.move_to(x + tl, y);
    let _ = c.arc_to(x + w, y, x + w, y + h, tr);
    let _ = c.arc_to(x + w, y + h, x, y + h, br);
    let _ = c.arc_to(x, y + h, x, y, bl);
    let _ = c.arc_to(x, y, x + w, y, tl);
    c.close_path();
}
fn masked(c: &Context, b: Rect, mask: Rect) -> bool {
    if mask.left() <= b.left()
        && mask.top() <= b.top()
        && mask.right() >= b.right()
        && mask.bottom() >= b.bottom()
    {
        return false;
    }
    c.save();
    shape(c, mask, Default::default());
    c.clip();
    true
}
fn paint(c: &Context, b: Rect, bg: Background) {
    let [x, y, w, h] = rect(b);
    if let Some((angle, stops)) = bg.linear_stops() {
        let (sx, sy) = (angle as f64).to_radians().sin_cos();
        let span = (sx.abs() * w + sy.abs() * h) * 0.5;
        let (x, y) = (x + w * 0.5, y + h * 0.5);
        let g =
            c.create_linear_gradient(x - sx * span, y + sy * span, x + sx * span, y - sy * span);
        for stop in stops {
            let _ = g.add_color_stop(stop.percentage.clamp(0., 1.), &css(stop.color));
        }
        c.set_fill_style_canvas_gradient(&g);
    } else if let Some(col) = bg.as_solid() {
        let color = css(col);
        if bg.is_reading_shadow()
            && let Ok(g) = c.create_radial_gradient(
                x + w * 0.13,
                y + h * 0.84,
                0.,
                x + w * 0.13,
                y + h * 0.84,
                w.max(h) * 0.68,
            )
        {
            let _ = g.add_color_stop(0.21, &color);
            let _ = g.add_color_stop(1., "transparent");
            c.set_fill_style_canvas_gradient(&g);
        } else {
            c.set_fill_style_str(&color);
        }
    } else {
        c.set_fill_style_str("transparent");
    }
}
pub(crate) struct Renderer {
    c: Context,
    pub(crate) atlas: Arc<Atlas>,
}
impl Renderer {
    pub fn new(canvas: &Canvas) -> Result<Self> {
        Ok(Self {
            c: context(canvas)?,
            atlas: Default::default(),
        })
    }
    pub fn draw(&self, scene: &Scene) {
        use PrimitiveBatch::*;
        let c = &self.c;
        let mut state = self.atlas.0.borrow_mut();
        let cache = &mut state.backend;
        if let Some(target) = c.canvas() {
            c.clear_rect(0., 0., target.width() as f64, target.height() as f64);
        }
        for batch in scene.batches() {
            match batch {
                Quads(range) => {
                    for q in &scene.quads[range] {
                        let b = q.bounds;
                        let clipped = masked(c, b, q.content_mask.bounds);
                        let [x, y, w, h] = rect(b);
                        let border = q.border_widths;
                        let stroke = border != Default::default() && q.border_color.a > 0.;
                        let rounded = q.corner_radii != Default::default();
                        if rounded || stroke {
                            shape(c, b, q.corner_radii);
                        }
                        if q.background.is_glass() {
                            // Canvas copies the source before drawing to itself.
                            // A clipped magnification keeps the center fixed and
                            // shifts the edge inward without a CPU pixel read.
                            if w > 2. && h > 2. && let Some(canvas) = c.canvas() {
                                let marker = q.background.as_solid().map_or(0., |c| c.l);
                                let magnifier = (0.1..0.9).contains(&marker);
                                let inset = if magnifier {
                                    w.min(h) * 0.07 * f64::from(((marker * 255. - 64.) / 127.).clamp(0., 1.))
                                } else {
                                    w.min(h) * 0.095
                                };
                                c.save();
                                c.clip();
                                let softness = (inset * 0.18).clamp(1., 4.);
                                // Keep labels readable on white art and dark frames
                                // without a colored overlay or framebuffer readback.
                                let contrast = if marker > 0.5 {
                                    "contrast(44%) brightness(175%)"
                                } else {
                                    "brightness(53%)"
                                };
                                if !magnifier {
                                    c.set_filter(&format!("blur({softness}px) {contrast}"));
                                }
                                let _ = c.draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                                    &canvas, x + inset, y + inset, w - inset * 2., h - inset * 2., x, y, w, h,
                                );
                                c.set_filter("none");
                                c.set_stroke_style_str("rgba(255,255,255,0.22)");
                                c.set_line_width((inset * 0.56).max(1.));
                                c.stroke();
                                c.restore();
                            }
                        } else if !q.background.is_transparent() {
                            paint(c, b, q.background);
                            if rounded {
                                c.fill();
                            } else {
                                c.fill_rect(x, y, w, h);
                            }
                        }
                        if stroke {
                            let [t, r, bt, l] =
                                [border.top, border.right, border.bottom, border.left]
                                    .map(|v| v.0 as f64);
                            if t == l && t == r && t == bt {
                                c.save();
                                c.clip();
                                c.set_stroke_style_str(&css(q.border_color));
                                c.set_line_width(t * 2.);
                                c.stroke();
                                c.restore();
                            } else {
                                c.set_fill_style_str(&css(q.border_color));
                                if t > 0. {
                                    c.fill_rect(x, y, w, t);
                                }
                                if bt > 0. {
                                    c.fill_rect(x, y + h - bt, w, bt);
                                }
                                if l > 0. {
                                    c.fill_rect(x, y, l, h);
                                }
                                if r > 0. {
                                    c.fill_rect(x + w - r, y, r, h);
                                }
                            }
                        }
                        if clipped {
                            c.restore();
                        }
                    }
                }
                MonochromeSprites { range, .. } => {
                    for s in &scene.monochrome_sprites[range] {
                        let id = s.tile.tile_id.0;
                        let Some(Asset::Mask(mask)) = cache.assets.get(&id) else {
                            continue;
                        };
                        let size = s.tile.bounds.size;
                        let (w, h) = (size.width.0 as u32, size.height.0 as u32);
                        let (rgb, a) = rgba(s.color);
                        let Ok((canvas, sx, sy)) = cache.sheet.glyph(id, rgb, w, h, mask) else {
                            continue;
                        };
                        let [x, y, dw, dh] = rect(s.bounds);
                        let clipped = masked(c, s.bounds, s.content_mask.bounds);
                        let m = s.transformation;
                        let transformed = m != TransformationMatrix::unit();
                        if transformed {
                            c.save();
                            let [[a, b], [d, e]] = m.rotation_scale;
                            let _ = c.transform(
                                a.into(),
                                d.into(),
                                b.into(),
                                e.into(),
                                m.translation[0].into(),
                                m.translation[1].into(),
                            );
                        }
                        if a < 1. {
                            c.set_global_alpha(a);
                        }
                        let _=c.draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(canvas,sx as f64,sy as f64,w as f64,h as f64,x.round(),y.round(),dw,dh);
                        if a < 1. {
                            c.set_global_alpha(1.);
                        }
                        if transformed {
                            c.restore();
                        }
                        if clipped {
                            c.restore();
                        }
                    }
                }
                PolychromeSprites { range, .. } => {
                    for s in &scene.polychrome_sprites[range] {
                        let Some(Asset::Image(image)) = cache.assets.get(&s.tile.tile_id.0) else {
                            continue;
                        };
                        let [x, y, w, h] = rect(s.bounds);
                        let clipped = masked(c, s.bounds, s.content_mask.bounds);
                        let rounded = s.corner_radii != Default::default();
                        if rounded {
                            c.save();
                            shape(c, s.bounds, s.corner_radii);
                            c.clip();
                        }
                        if s.opacity < 1. {
                            c.set_global_alpha(s.opacity as f64);
                        }
                        let _ =
                            c.draw_image_with_html_canvas_element_and_dw_and_dh(image, x, y, w, h);
                        if s.opacity < 1. {
                            c.set_global_alpha(1.);
                        }
                        if rounded {
                            c.restore();
                        }
                        if clipped {
                            c.restore();
                        }
                    }
                }
                Paths(range) => {
                    for p in &scene.paths[range] {
                        let clipped = masked(c, p.bounds, p.content_mask.bounds);
                        paint(c, p.bounds, p.color);
                        c.begin_path();
                        for tri in p.vertices.chunks_exact(3) {
                            let [a, b, d] = [&tri[0], &tri[1], &tri[2]]
                                .map(|v| (v.xy_position.x.0 as f64, v.xy_position.y.0 as f64));
                            c.move_to(a.0, a.1);
                            if tri[1].st_position.x == 0.5 {
                                c.quadratic_curve_to(b.0, b.1, d.0, d.1);
                            } else {
                                c.line_to(b.0, b.1);
                                c.line_to(d.0, d.1);
                            }
                            c.close_path();
                        }
                        c.fill_with_canvas_winding_rule(web_sys::CanvasWindingRule::Evenodd);
                        if clipped {
                            c.restore();
                        }
                    }
                }
                Underlines(range) => {
                    for line in &scene.underlines[range] {
                        let clipped = masked(c, line.bounds, line.content_mask.bounds);
                        let [x, y, w, _] = rect(line.bounds);
                        c.set_fill_style_str(&css(line.color));
                        c.fill_rect(x, y, w, line.thickness.0 as f64);
                        if clipped {
                            c.restore();
                        }
                    }
                }
                Shadows(range) => {
                    for s in &scene.shadows[range] {
                        c.save();
                        shape(c, s.content_mask.bounds, Default::default());
                        c.clip();
                        shape(c, s.bounds, s.corner_radii);
                        c.set_shadow_blur(s.blur_radius.0 as f64);
                        c.set_shadow_color(&css(s.color));
                        c.set_fill_style_str(&css(s.color));
                        c.fill();
                        c.restore();
                    }
                }
                // No subpixel antialiasing or platform video surfaces on web.
                SubpixelSprites { .. } | Surfaces(_) => {}
            }
        }
    }
}
