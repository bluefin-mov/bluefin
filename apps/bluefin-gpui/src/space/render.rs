use super::*;
use web_sys::{WebGl2RenderingContext as Gl, WebGlProgram, WebGlTexture, WebGlUniformLocation};

struct GlPass {
    software: bool,
    bank: geometry::fixtures::Bank,
    gl: Gl,
    program: WebGlProgram,
    integrator: WebGlProgram,
    lights: web_sys::WebGlFramebuffer,
    radiance: web_sys::WebGlFramebuffer,
    uniforms: std::collections::HashMap<&'static str, WebGlUniformLocation>,
    textures: Vec<WebGlTexture>,
    vertices: web_sys::WebGlBuffer,
    elements: web_sys::WebGlBuffer,
    indices: i32,
    mirror_start: i32,
    plan: geometry::DrawPlan,
    pending: std::collections::VecDeque<web_sys::WebGlSync>,
}
enum Driver {
    Gl(GlPass),
    Gpu(Box<gpu::Pass>),
}
#[derive(Clone, Copy)]
pub(super) struct Layout {
    extent: [f32; 2],
    picture: [f32; 4],
}
impl Layout {
    fn safe_area(s: &Scene) -> [f32; 4] {
        let mut safe = [0.; 4];
        let window = web_sys::window().unwrap();
        if let Ok(Some(style)) = window.get_computed_style(&s.root) {
            for (edge, name) in safe.iter_mut().zip([
                "padding-left",
                "padding-top",
                "padding-right",
                "padding-bottom",
            ]) {
                *edge += style
                    .get_property_value(name)
                    .unwrap_or_default()
                    .trim_end_matches("px")
                    .parse::<f32>()
                    .unwrap_or(0.);
            }
        }
        safe
    }
    fn presentation(s: &Scene, w: f32, h: f32) -> Self {
        let win = web_sys::window().unwrap();
        let (w, h) = if let Ok(screen) = win.screen()
            && let (Ok(a), Ok(b)) = (screen.width(), screen.height())
            && a > 0
            && b > 0
        {
            let (short, long) = (a.min(b) as f32, a.max(b) as f32);
            let [left, top, right, bottom] = Self::safe_area(s);
            if win
                .match_media("(orientation: landscape)")
                .ok()
                .flatten()
                .is_some_and(|m| m.matches())
            {
                ((long - left - right).max(short), short)
            } else {
                (short, (long - top - bottom).max(short))
            }
        } else {
            (w, h)
        };
        Self {
            extent: [w, h],
            picture: [0., 0., w, h],
        }
    }
    fn measure(s: &Scene, w: f32, h: f32) -> Self {
        // The room uses a stable document-sized backing on mobile Safari.
        // Inset just the controls into the live visual viewport. Recompute
        // on viewport events, never on individual movie frames.
        let window = web_sys::window().unwrap();
        let rect = s.canvas.get_bounding_client_rect();
        // Safari sometimes keeps a keyboard-sized VisualViewport after
        // the input mirror is disarmed. Conversely clientHeight can stay at
        // the short, toolbar-visible height after rotating into landscape.
        // innerHeight follows Safari's bars in both cases. Follow the visual
        // viewport itself for real text editing and page zoom.
        let document = s.root.owner_document().unwrap();
        let root = document.document_element().unwrap();
        let editing = document.active_element().is_some_and(|e| {
            e.matches(
                "input:not([type=range]),textarea:not([inputmode=none]),[contenteditable=true]",
            )
            .unwrap_or(false)
        });
        let (left, top, width, height) = match window.visual_viewport() {
            Some(v)
                if v.width() > 0.
                    && v.height() > 0.
                    && (editing || (v.scale() - 1.).abs() > 0.001 || v.offset_left() != 0.) =>
            {
                (v.offset_left(), v.offset_top(), v.width(), v.height())
            }
            _ => (
                0.,
                0.,
                window
                    .inner_width()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .filter(|v| *v > 0.)
                    .unwrap_or_else(|| root.client_width() as f64),
                window
                    .inner_height()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .filter(|v| *v > 0.)
                    .unwrap_or_else(|| root.client_height() as f64),
            ),
        };
        let x = left - rect.left();
        let y = top - rect.top();
        let inset = [
            x as f32,
            y as f32,
            w - (x + width) as f32,
            h - (y + height) as f32,
        ]
        .map(|d| d.max(0.));
        let [l, t, r, b] = inset;
        let _ = s
            .root
            .style()
            .set_property("--bf-controls", &format!("{t}px {r}px {b}px {l}px"));
        // Padding is a probe for env(safe-area-inset-*). Absolute children
        // still draw across the entire padding box, including the notch.
        let mut safe = Self::safe_area(s);
        for (edge, extra) in safe.iter_mut().zip(inset) {
            *edge += extra;
        }
        let [x, y, right, bottom] = safe;
        Self {
            extent: [w, h],
            picture: [x, y, (w - x - right).max(1.), (h - y - bottom).max(1.)],
        }
    }
}

pub struct Renderer {
    driver: Driver,
    budget: camera::FrameBudget,
    set: Option<(usize, u32, bool)>,
    split: i32,
    count: i32,
    actor: i32,
    visitors: [Option<[f32; 3]>; party::COUNT],
    pub(super) moving: bool,
    wall: Option<usize>,
    updated: f64,
    last: f64,
    refresh_picture: bool,
    blocked: bool,
    plane: [f32; 5],
    strip: [f32; 4],
    source: Vec<u8>,
    bay: Option<Vec<u8>>,
    tv: Vec<u8>,
}
// Project an eye ray to normalized screen coordinates for the light
// reflected on the wall. Black or unsampleable pictures need no readback.
fn program(gl: &Gl, vertex: &str, fragment: &str) -> Result<WebGlProgram, JsValue> {
    let p = gl.create_program().ok_or("program")?;
    for (ty, s) in [(Gl::VERTEX_SHADER, vertex), (Gl::FRAGMENT_SHADER, fragment)] {
        let sh = gl.create_shader(ty).ok_or("shader")?;
        gl.shader_source(&sh, s);
        gl.compile_shader(&sh);
        if gl.get_shader_parameter(&sh, Gl::COMPILE_STATUS).as_bool() != Some(true) {
            return Err(gl.get_shader_info_log(&sh).unwrap_or_default().into());
        }
        gl.attach_shader(&p, &sh);
        gl.delete_shader(Some(&sh));
    }
    gl.link_program(&p);
    if gl.get_program_parameter(&p, Gl::LINK_STATUS).as_bool() != Some(true) {
        return Err(gl.get_program_info_log(&p).unwrap_or_default().into());
    }
    gl.use_program(Some(&p));
    Ok(p)
}

fn webp(bytes: &[u8]) -> Result<image::RgbaImage, JsValue> {
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::WebP);
    let (w, h) = reader.into_dimensions().map_err(|_| "dimensions")?;
    if w > 2048 || h > 2048 {
        return Err("atlas dimensions".into());
    }
    Ok(
        image::load_from_memory_with_format(bytes, image::ImageFormat::WebP)
            .map_err(|_| "atlas")?
            .into_rgba8(),
    )
}

pub(super) fn pixels(
    unit: usize,
    kit: &geometry::Kit<'_>,
    tv: &[u8],
    album: Option<&RenderImage>,
) -> Result<image::RgbaImage, JsValue> {
    Ok(match unit {
        0 => webp(kit.texture)?,
        7 => webp(kit.timber)?,
        8 => webp(kit.hardware)?,
        1 => webp(kit.weave)?,
        2 if !tv.is_empty() => {
            let len = u32::from_le_bytes(
                tv.get(4..8)
                    .ok_or("model")?
                    .try_into()
                    .map_err(|_| "mesh")?,
            ) as usize;
            webp(
                tv.get(8usize.checked_add(len).ok_or("atlas")?..)
                    .ok_or("chassis")?,
            )?
        }
        3 if album.is_some() => {
            let art = album.ok_or("album")?;
            let size = art.size(0);
            let mut img = image::RgbaImage::from_raw(
                size.width.0 as u32,
                size.height.0 as u32,
                art.as_bytes(0).ok_or("art")?.to_vec(),
            )
            .ok_or("album dimensions")?;
            for c in img.pixels_mut() {
                c.0.swap(0, 2);
            }
            img
        }
        3 => image::RgbaImage::from_fn(256, 256, |x, y| {
            let [r, g, b] = crate::listening::print(None, x as f32 / 255., y as f32 / 255., 11);
            image::Rgba([r as u8, g as u8, b as u8, 255])
        }),
        _ => image::RgbaImage::from_pixel(1, 1, image::Rgba([5, 10, 12, 255])),
    })
}
impl GlPass {
    fn sample_lights(&self, raster: &[f32; 2], mix: f32) {
        let gl = &self.gl;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&self.radiance));
        gl.viewport(0, 0, 96, 64);
        gl.use_program(Some(&self.integrator));
        gl.uniform2fv_with_f32_array(
            gl.get_uniform_location(&self.integrator, "rasterScale")
                .as_ref(),
            raster,
        );
        gl.disable(Gl::DEPTH_TEST);
        gl.disable(Gl::DITHER);
        gl.disable(Gl::BLEND);
        let reducing = gl.get_uniform_location(&self.integrator, "reducing");
        let picture = gl.get_uniform_location(&self.integrator, "picture");
        gl.uniform1i(reducing.as_ref(), 1);
        gl.uniform1i(picture.as_ref(), 4);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&self.lights));
        gl.viewport(0, 0, 12, 5);
        gl.uniform1i(reducing.as_ref(), 0);
        gl.uniform1i(picture.as_ref(), 12);
        gl.enable(Gl::BLEND);
        gl.blend_color(mix, mix, mix, mix);
        gl.blend_func(Gl::CONSTANT_ALPHA, Gl::ONE_MINUS_CONSTANT_ALPHA);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        gl.disable(Gl::BLEND);
        gl.enable(Gl::DITHER);
        gl.enable(Gl::DEPTH_TEST);
        gl.use_program(Some(&self.program));
        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
    }

    pub fn new(
        canvas: &HtmlCanvasElement,
        source: &[u8],
        tv: &[u8],
        album: Option<&RenderImage>,
    ) -> Result<Self, JsValue> {
        // A forced room on the software fallback shares a CPU with the
        // browser compositor. Avoid multisampling a high-DPI canvas there.
        let software = canvas
            .owner_document()
            .and_then(|doc| doc.query_selector("canvas[data-gpui-software]").ok().flatten())
            .is_some();
        let options = js_sys::Object::new();
        for (name, enabled) in [
            ("alpha", true),
            ("antialias", !software),
            ("xrCompatible", true),
            ("depth", true),
        ] {
            js_sys::Reflect::set(&options, &name.into(), &enabled.into())?;
        }
        let gl: Gl = canvas
            .get_context_with_context_options("webgl2", &options)?
            .ok_or("WebGL2")?
            .dyn_into()?;
        let integrator = program(&gl, include_str!("light.vert"), include_str!("light.frag"))?;
        gl.uniform1i(gl.get_uniform_location(&integrator, "picture").as_ref(), 4);
        let program = program(
            &gl,
            include_str!("interior.vert"),
            include_str!("interior.frag"),
        )?;
        let uniforms = [
            "cabinet",
            "lookingGlass",
            "visitor",
            "fabric",
            "projection",
            "view",
            "eye",
            "lamp",
            "bulbs[0]",
            "pendantShare[0]",
            "sourceDiscs[0]",
            "sourcePower[0]",
            "spin",
            "feet",
            "aperture",
            "panelBox",
            "stripBox",
            "phosphor[0]",
            "amplitude",
            "receiver",
            "rack",
            "deckState",
            "daylight",
            "solar",
            "luna",
            "westAxis",
            "upAxis",
            "northAxis",
            "harbor",
            "solarFlux",
            "lunarFlux",
            "incidenceMoon",
            "optics",
            "lunarX",
            "lunarY",
            "lunarZ",
            "earthShadow",
            "wick",
            "wax",
            "celestial",
            "fleet[0]",
            "navigation[0]",
            "hasPicture",
            "composite",
            "led",
            "lines",
            "curved",
            "finishId",
            "rasterScale",
            "shutdown",
            "auditorium",
        ]
        .into_iter()
        .filter_map(|name| gl.get_uniform_location(&program, name).map(|v| (name, v)))
        .collect();
        let mut textures = Vec::new();
        let kit = geometry::Kit::read(&source).ok_or("kit")?;
        for (unit, name) in [
            "atlas",
            "printTex",
            "chassis",
            "recordArt",
            "decoder",
            "interiorMap",
            "lightmap",
            "timber",
            "hardware",
            "waterfront",
            "stillLife",
        ]
        .into_iter()
        .enumerate()
        {
            let t = gl.create_texture().ok_or("texture")?;
            gl.active_texture(Gl::TEXTURE0 + unit as u32);
            gl.bind_texture(Gl::TEXTURE_2D, Some(&t));
            let pixels = pixels(unit, &kit, tv, album)?;
            gl.tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_u8_array(
                Gl::TEXTURE_2D,
                0,
                Gl::RGBA as i32,
                pixels.width() as i32,
                pixels.height() as i32,
                0,
                Gl::RGBA,
                Gl::UNSIGNED_BYTE,
                Some(pixels.as_raw()),
            )?;
            for wrap in [Gl::TEXTURE_WRAP_S, Gl::TEXTURE_WRAP_T] {
                gl.tex_parameteri(Gl::TEXTURE_2D, wrap, Gl::CLAMP_TO_EDGE as i32);
            }
            gl.tex_parameteri(
                Gl::TEXTURE_2D,
                Gl::TEXTURE_MIN_FILTER,
                if unit == 4 {
                    Gl::LINEAR
                } else {
                    Gl::LINEAR_MIPMAP_LINEAR
                } as i32,
            );
            if unit != 4 {
                gl.generate_mipmap(Gl::TEXTURE_2D);
            }
            gl.uniform1i(
                gl.get_uniform_location(&program, name).as_ref(),
                unit as i32,
            );
            textures.push(t);
        }
        let mut light_target = |unit, name: &str, width, height| -> Result<_, String> {
            let zones = gl.create_texture().ok_or("light texture")?;
            gl.active_texture(Gl::TEXTURE0 + unit);
            gl.bind_texture(Gl::TEXTURE_2D, Some(&zones));
            gl.tex_storage_2d(Gl::TEXTURE_2D, 1, Gl::RGBA8, width, height);
            for wrap in [Gl::TEXTURE_WRAP_S, Gl::TEXTURE_WRAP_T] {
                gl.tex_parameteri(Gl::TEXTURE_2D, wrap, Gl::CLAMP_TO_EDGE as i32);
            }
            gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR as i32);
            gl.uniform1i(
                gl.get_uniform_location(&program, name).as_ref(),
                unit as i32,
            );
            let lights = gl.create_framebuffer().ok_or("light buffer")?;
            gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&lights));
            gl.framebuffer_texture_2d(
                Gl::FRAMEBUFFER,
                Gl::COLOR_ATTACHMENT0,
                Gl::TEXTURE_2D,
                Some(&zones),
                0,
            );
            if gl.check_framebuffer_status(Gl::FRAMEBUFFER) != Gl::FRAMEBUFFER_COMPLETE {
                return Err("light buffer".into());
            }
            gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
            textures.push(zones);
            Ok(lights)
        };
        let lights = light_target(11, "zones", 12, 5)?;
        let radiance = light_target(12, "screenMap", 96, 64)?;
        let probe = gl.create_texture().ok_or("radiance atlas")?;
        gl.active_texture(Gl::TEXTURE0 + 13);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&probe));
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR as i32);
        gl.uniform1i(gl.get_uniform_location(&program, "roomProbe").as_ref(), 13);
        textures.push(probe);
        gl.active_texture(Gl::TEXTURE4);
        let elements = gl.create_buffer().ok_or("index buffer")?;
        gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&elements));
        let vertices = gl.create_buffer().ok_or("buffer")?;
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vertices));
        for (i, (size, offset)) in [(3, 0), (3, 12), (2, 24), (1, 32), (3, 36)]
            .into_iter()
            .enumerate()
        {
            gl.enable_vertex_attrib_array(i as u32);
            gl.vertex_attrib_pointer_with_i32(
                i as u32,
                size,
                Gl::FLOAT,
                false,
                geometry::STRIDE as i32,
                offset,
            );
        }
        for attribute in 5..=8 {
            gl.enable_vertex_attrib_array(attribute);
            gl.vertex_attrib_pointer_with_i32(
                attribute,
                4,
                Gl::UNSIGNED_BYTE,
                true,
                geometry::STRIDE as i32,
                48 + (attribute as i32 - 5) * 4,
            );
        }
        gl.enable(Gl::DEPTH_TEST);
        gl.depth_func(Gl::LEQUAL);
        Ok(Self {
            software,
            bank: Default::default(),
            gl,
            program,
            integrator,
            lights,
            radiance,
            uniforms,
            textures,
            vertices,
            elements,
            indices: 0,
            mirror_start: 0,
            plan: Default::default(),
            pending: Default::default(),
        })
    }
}
impl Renderer {
    pub async fn new(
        canvas: &HtmlCanvasElement,
        source: Vec<u8>,
        tv: Vec<u8>,
        album: Option<&RenderImage>,
        first: usize,
    ) -> Result<Self, JsValue> {
        if let Some(pass) = gpu::Pass::new(canvas, &source, &tv, album, first).await {
            canvas.set_attribute("data-renderer", "webgpu")?;
            return Ok(Self::create(Driver::Gpu(Box::new(pass)), source, tv));
        }
        Self::compatibility(canvas, source, tv, album)
    }
    pub fn compatibility(
        canvas: &HtmlCanvasElement,
        source: Vec<u8>,
        tv: Vec<u8>,
        album: Option<&RenderImage>,
    ) -> Result<Self, JsValue> {
        let gl = GlPass::new(canvas, &source, &tv, album)?;
        canvas.set_attribute("data-renderer", "webgl2")?;
        Ok(Self::create(Driver::Gl(gl), source, tv))
    }
    fn create(driver: Driver, source: Vec<u8>, tv: Vec<u8>) -> Self {
        Self {
            driver,
            budget: Default::default(),
            set: None,
            split: 0,
            count: 0,
            actor: 0,
            visitors: Default::default(),
            moving: false,
            wall: None,
            updated: 0.,
            last: -1.,
            refresh_picture: false,
            blocked: false,
            plane: [0.; 5],
            strip: [0.; 4],
            source,
            bay: None,
            tv,
        }
    }
    pub fn has_interior(&self, expected: Option<usize>) -> bool {
        self.wall.is_some() && self.wall == expected
    }
    pub fn install(&mut self, id: usize, assets: Interior) -> bool {
        self.bay = assets.bay;
        if let Some(model) = assets.vintage
            && self.tv.is_empty()
        {
            let Some(length) = model
                .get(4..8)
                .and_then(|b| b.try_into().ok())
                .map(u32::from_le_bytes)
            else {
                return false;
            };
            let Some(image) = 8usize
                .checked_add(length as usize)
                .and_then(|i| model.get(i..))
            else {
                return false;
            };
            if !self.replace_texture(2, image) {
                return false;
            }
            self.tv = model;
        }
        if !self.replace_texture(5, &assets.plate) {
            return false;
        }
        // Texture unit 10 alternates between cloth and close-up optics. Never
        // retain a previous room's texture on a missing or corrupt download.
        let surface = assets
            .still
            .as_deref()
            .and_then(|bytes| webp(bytes).ok())
            .unwrap_or_else(|| image::RgbaImage::new(1, 1));
        if !self.upload_pixels(10, &surface) {
            return false;
        }
        if let Some(bytes) = assets.sky {
            let Ok(mut pixels) = webp(&bytes) else {
                return false;
            };
            if id == 5 {
                geometry::sky::install_surface(&mut pixels, assets.lunar.as_deref());
            }
            if !self.upload_pixels(9, &pixels) {
                return false;
            }
        }
        // Never show the previous room's illumination while offline.
        let probe = assets
            .radiance
            .as_deref()
            .and_then(|bytes| webp(bytes).ok())
            .filter(|img| img.dimensions() == (976, 820))
            .unwrap_or_else(|| image::RgbaImage::new(1, 1));
        if !self.upload_pixels(13, &probe) {
            return false;
        }
        if let Driver::Gpu(gpu) = &mut self.driver {
            gpu.select_room(id);
        }
        self.wall = Some(id);
        true
    }
    fn replace_texture(&mut self, unit: usize, bytes: &[u8]) -> bool {
        let Ok(img) = webp(bytes) else {
            return false;
        };
        self.upload_pixels(unit, &img)
    }
    fn upload_pixels(&mut self, unit: usize, img: &image::RgbaImage) -> bool {
        let Driver::Gl(driver) = &mut self.driver else {
            if let Driver::Gpu(gpu) = &mut self.driver {
                gpu.replace(unit, img);
                return true;
            }
            return false;
        };
        let gl = &driver.gl;
        gl.active_texture(Gl::TEXTURE0 + unit as u32);
        let ok = gl
            .tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_u8_array(
                Gl::TEXTURE_2D,
                0,
                Gl::RGBA as i32,
                img.width() as i32,
                img.height() as i32,
                0,
                Gl::RGBA,
                Gl::UNSIGNED_BYTE,
                Some(img.as_raw()),
            )
            .is_ok();
        if ok && unit != 13 {
            gl.generate_mipmap(Gl::TEXTURE_2D);
        }
        gl.active_texture(Gl::TEXTURE4);
        ok
    }
    // A paused seek can present a new frame after currentTime has
    // already changed. Keep the picture and the light field in lockstep.
    pub(super) fn refresh_picture(&mut self) {
        self.refresh_picture = true;
    }
    pub fn busy(&mut self) -> bool {
        let busy = match &mut self.driver {
            Driver::Gpu(gpu) => gpu.busy(),
            Driver::Gl(p) => {
                // Poll at most two fences, without waiting on the UI thread.
                // Discard failed fences too, e.g. following context loss.
                while let Some(sync) = p.pending.front() {
                    if p.gl.client_wait_sync_with_u32(sync, 0, 0) == Gl::TIMEOUT_EXPIRED {
                        break;
                    }
                    p.gl.delete_sync(Some(sync));
                    p.pending.pop_front();
                }
                p.pending.len() >= 2
            }
        };
        if busy {
            self.budget.saturated(motion::now());
        }
        busy
    }
    pub fn needs_refine(&self) -> bool {
        self.budget.needs_refine(motion::now())
    }
    pub fn settling(&self) -> bool {
        self.budget.moving
    }
    pub fn needs_frame(&self, s: &Scene) -> bool {
        if self.moving {
            return true;
        }
        if s.screen {
            !self.blocked && self.last != s.video.current_time()
        } else {
            !s.video.paused() && !s.reduced
        }
    }
    pub fn update(&mut self, s: &Scene) {
        let now = motion::now();
        let alpha = if s.reduced {
            1.
        } else {
            1. - (-(now - self.updated) / 65.).exp() as f32
        };
        self.updated = now;
        let targets = s
            .party
            .borrow()
            .as_ref()
            .map(|p| p.figures())
            .unwrap_or_default();
        self.moving = false;
        for (current, target) in self.visitors.iter_mut().zip(targets) {
            if let (Some(a), Some(b)) = (*current, target) {
                *current = Some(std::array::from_fn(|i| {
                    let mut d = b[i] - a[i];
                    if i == 2 {
                        d = d.sin().atan2(d.cos())
                    }
                    if d.abs() < 0.002 {
                        return b[i];
                    }
                    self.moving = true;
                    a[i] + d * alpha
                }));
            } else {
                *current = target
            }
        }
        if self.moving {
            s.schedule()
        }
        let v = &s.video;
        let k = s.kind.get();
        let decoded = s.picture_aspect();
        let ratio = if s.theater() || s.screen && k == 10 {
            decoded
        } else {
            decoded.clamp(0.38, 3.5)
        };
        let key = (
            k,
            if s.screen && k == 0 {
                0
            } else {
                ratio.to_bits()
            },
            s.record,
        );
        flag(&s.root, "data-seated", s.seated());
        if self.set != Some(key)
            && let Some(mut kit) = geometry::Kit::read(&self.source)
        {
            kit.bay = self.bay.as_deref();
            let profiles = s.profiles.borrow();
            kit.fixtures = profiles.as_deref();
            let Some(mesh) =
                geometry::Mesh::build(&kit, k, s.screen, ratio, s.record, &self.tv, s.room_id())
            else {
                let _ = s.tx.unbounded_send(super::Command::Failed);
                return;
            };
            self.set = Some(key);

            self.plane = mesh.plane;
            self.strip = mesh.strip;
            self.split = mesh.split;
            self.count = mesh.count();
            self.actor = mesh.actor;
            match &mut self.driver {
                Driver::Gl(p) => {
                    p.bank = mesh.bank.clone();
                    p.gl.uniform4fv_with_f32_array(p.uniforms.get("feet"), &mesh.feet);
                    p.gl.uniform4fv_with_f32_array(
                        p.uniforms.get("phosphor[0]"),
                        mesh.phosphor.as_flattened(),
                    );
                    p.mirror_start = mesh.mirror_start as i32;
                    p.indices =
                        (mesh.indices.len() / if p.mirror_start > 0 { 4 } else { 2 }) as i32;
                    let (plan, indices) = mesh.draw_plan();
                    p.plan = plan;
                    if p.indices > 0 {
                        p.gl.buffer_data_with_u8_array(
                            Gl::ELEMENT_ARRAY_BUFFER,
                            &indices,
                            Gl::STATIC_DRAW,
                        );
                    }
                    p.gl.buffer_data_with_u8_array(Gl::ARRAY_BUFFER, &mesh.data, Gl::STATIC_DRAW);
                }
                Driver::Gpu(gpu) => gpu.geometry(&mesh),
            }
        }
        // Keep the original decoder running for CORS-restricted sources and
        // browser captions. No readback, proxy, or second media request.
        flag(
            v,
            "data-edge-light",
            s.backlight() && s.spin.get().abs() < 0.14,
        );
        // Drop an old programme only when the Den tube is idle. Buffering,
        // seeking and pausing keep the last complete frame behind the glass.
        let browsing = s.remote.browse.get();
        let panel = s.remote.take_panel();
        let blank = !browsing
            && k == 0
            && s.screen
            && s.song.is_none()
            && (v.ended() || v.ready_state() == 0);
        if blank {
            self.last = -1.;
        }
        let stamp = v.current_time();
        let upload = !browsing
            && s.screen
            && !blank
            && !v.seeking()
            && v.ready_state() >= 2
            && v.video_width() > 0
            && v.video_height() > 0
            && super::show::picture_due(
                self.last,
                stamp,
                self.refresh_picture,
                s.decoded.get().is_some() && !v.paused(),
            );
        let captions = s.song.is_some() || v.has_attribute("data-cc-active");
        let Driver::Gl(driver) = &mut self.driver else {
            if let Driver::Gpu(gpu) = &mut self.driver {
                if let Some(panel) = &panel {
                    gpu.panel(panel);
                    self.last = stamp;
                }
                let display_only = !browsing
                    && s.screen
                    && !blank
                    && if upload {
                        !gpu.can_sample(v)
                    } else {
                        s.root.has_attribute("data-display-only")
                    };
                if display_only {
                    self.last = -1.;
                }
                let composite = !browsing
                    && s.shutdown() < 1.
                    && !blank
                    && (display_only || s.screen && captions);
                flag(&s.root, "data-display-only", display_only);
                flag(v, "data-edge-filter", display_only);
                if upload && !display_only {
                    gpu.upload(
                        v,
                        super::show::light_mix(self.last, stamp, v.paused(), v.playback_rate()),
                    );
                    self.last = stamp;
                    self.refresh_picture = false;
                }
                // The seated Penthouse has a flat OLED. Project the original
                // decoder behind its glass so movie presentation does not
                // wait for the animated set. Keep sampling each new picture
                // for the room lights. The shader still supplies reflections
                // and occlusion, and the controls keep their GPU optics.
                gpu.browser_picture = s.screen
                    && k == 10
                    && self.last >= 0.
                    && !browsing
                    && !composite
                    && s.shutdown() == 0.
                    && s.seated()
                    && !s.receiver.get()
                    && s.look.get() == [0., 0.]
                    && s.zoom.get() == 1.
                    && s.spin.get() == 0.
                    && s.presentation.borrow().is_none()
                    && !s.root.has_attribute("data-edit")
                    && !s.root.has_attribute("data-fill-tv");
                flag(v, "data-room-plane", gpu.browser_picture || composite && s.song.is_none());
                flag(&s.root, "data-composite", composite);
            }
            return;
        };
        let gl = &driver.gl;
        if let Some(panel) = &panel {
            if gl
                .tex_image_2d_with_u32_and_u32_and_html_canvas_element(
                    Gl::TEXTURE_2D,
                    0,
                    Gl::RGBA as i32,
                    Gl::RGBA,
                    Gl::UNSIGNED_BYTE,
                    panel,
                )
                .is_ok()
            {
                driver.sample_lights(&[1., 1.], 1.);
                self.last = stamp;
            }
        } else if upload && !self.blocked {
            if gl
                .tex_image_2d_with_u32_and_u32_and_html_video_element(
                    Gl::TEXTURE_2D,
                    0,
                    Gl::RGBA as i32,
                    Gl::RGBA,
                    Gl::UNSIGNED_BYTE,
                    v,
                )
                .is_ok()
            {
                driver.sample_lights(
                    &s.raster_scale(),
                    super::show::light_mix(self.last, stamp, v.paused(), v.playback_rate()),
                );
                self.last = stamp;
                self.refresh_picture = false;
            } else {
                self.blocked = true;
            }
        }
        let u = &driver.uniforms;
        gl.uniform1f(u.get("shutdown"), s.shutdown());
        gl.uniform2fv_with_f32_array(u.get("rasterScale"), &s.raster_scale());
        gl.uniform1i(u.get("finishId"), 5 + s.room_id() as i32);
        let composite =
            !browsing && s.shutdown() < 1. && !blank && s.screen && (self.blocked || captions);
        flag(&s.root, "data-display-only", !browsing && self.blocked);
        flag(v, "data-edge-filter", self.blocked);
        flag(&s.video, "data-room-plane", composite && s.song.is_none());
        flag(&s.root, "data-composite", composite);
        gl.uniform1i(u.get("composite"), composite as i32);
        gl.uniform1i(
            u.get("hasPicture"),
            ((!self.blocked || browsing) && self.last >= 0. && s.shutdown() < 1.) as i32,
        );
        gl.uniform4fv_with_f32_array(u.get("lamp"), &s.lighting());
        let bulbs = driver
            .bank
            .palette(s.lighting(), &s.rendered_bulbs.get());
        let (lamps, power) =
            geometry::fixtures::specular(s.room_id(), s.lighting(), &s.rendered_bulbs.get());
        gl.uniform4fv_with_f32_array(u.get("sourceDiscs[0]"), lamps.as_flattened());
        gl.uniform4fv_with_f32_array(u.get("sourcePower[0]"), power.as_flattened());
        gl.uniform4fv_with_f32_array(u.get("bulbs[0]"), bulbs.as_flattened());
        if s.room_id() == 0 {
            gl.uniform4fv_with_f32_array(u.get("pendantShare[0]"), &driver.bank.pendant_shares());
        }
        gl.uniform4fv_with_f32_array(u.get("panelBox"), &self.plane[..4]);
        gl.uniform4fv_with_f32_array(u.get("stripBox"), &self.strip);
        gl.uniform4fv_with_f32_array(
            u.get("aperture"),
            &camera::aperture(self.plane, s.room_id()),
        );
        gl.uniform1i(u.get("led"), s.backlight() as i32);
        gl.uniform1i(u.get("curved"), s.curve.get() as i32);
        gl.uniform1i(u.get("lines"), s.lines.get() as i32);
        gl.uniform1i(u.get("auditorium"), s.theater() as i32);
        gl.uniform1f(u.get("spin"), if s.theater() { 0. } else { s.spin.get() });
        let sky = s.sky_uniforms();
        for (name, data) in [
            "daylight",
            "solar",
            "luna",
            "westAxis",
            "upAxis",
            "northAxis",
            "harbor",
            "solarFlux",
            "lunarFlux",
            "incidenceMoon",
            "optics",
            "lunarX",
            "lunarY",
            "lunarZ",
            "earthShadow",
            "wick",
            "wax",
            "celestial",
        ]
        .into_iter()
        .zip(sky.chunks_exact(4))
        {
            gl.uniform4fv_with_f32_array(u.get(name), data);
        }
        let (fleet, lamps) = sky[72..].split_at(geometry::marine::PASSAGES.len() * 4);
        gl.uniform4fv_with_f32_array(u.get("fleet[0]"), fleet);
        gl.uniform4fv_with_f32_array(u.get("navigation[0]"), lamps);
        gl.uniform1f(u.get("amplitude"), s.meter());
        gl.uniform4fv_with_f32_array(u.get("receiver"), &s.instruments());
        gl.uniform4fv_with_f32_array(
            u.get("rack"),
            &geometry::Receiver::for_room(s.room_id()).map_or([0.; 4], |r| r.pose()),
        );
        gl.uniform4fv_with_f32_array(u.get("deckState"), &s.transport_state());
        if s.theater() {
            gl.uniform4fv_with_f32_array(u.get("feet"), &s.show_cues());
        }
    }

    fn draw(&self, projection: &[f32], view: &[f32], eye: [f32; 3], ar: bool) {
        if view.len() != 16 || projection.len() != 16 {
            return;
        }
        let Driver::Gl(driver) = &self.driver else {
            return;
        };
        let gl = &driver.gl;
        let u = &driver.uniforms;
        gl.uniform_matrix4fv_with_f32_array(u.get("projection"), false, projection);
        gl.uniform_matrix4fv_with_f32_array(u.get("view"), false, view);
        gl.uniform3fv_with_f32_array(u.get("eye"), &eye);
        gl.uniform1i(u.get("cabinet"), 1);
        gl.draw_arrays(Gl::TRIANGLES, self.split, self.actor - self.split);
        gl.uniform1i(u.get("cabinet"), 0);
        let reflect = !ar
            && driver.mirror_start > 0
            && driver.mirror_start < driver.indices
            && (self.wall == Some(5) || camera::sees_mirror(projection, view, eye));
        if !ar {
            if driver.indices > 0 {
                let (format, width) = if driver.mirror_start > 0 {
                    (Gl::UNSIGNED_INT, 4)
                } else {
                    (Gl::UNSIGNED_SHORT, 2)
                };
                let draw = |reflected| {
                    driver.plan.visible(
                        reflected,
                        self.budget.moving,
                        projection,
                        view,
                        eye,
                        |range| {
                            gl.draw_elements_with_i32(
                                Gl::TRIANGLES,
                                range.len() as i32,
                                format,
                                range.start as i32 * width,
                            );
                        },
                    )
                };
                draw(false);
                if reflect {
                    gl.uniform1i(u.get("lookingGlass"), 1);
                    draw(true);
                    gl.uniform1i(u.get("lookingGlass"), 0);
                }
            } else {
                gl.draw_arrays(Gl::TRIANGLES, 0, self.split);
            }
        }
        for (i, person) in self.visitors.iter().enumerate() {
            let Some([x, z, yaw]) = *person else { continue };
            if (eye[0] - x).hypot(eye[2] - z) < 0.31 {
                continue;
            }
            let c = [
                [0.95, 0.63, 0.29],
                [0.39, 0.77, 0.85],
                [0.69, 0.58, 0.99],
                [0.39, 0.82, 0.55],
                [0.99, 0.46, 0.51],
            ][i];
            gl.uniform3fv_with_f32_array(u.get("fabric"), &c);
            gl.uniform4f(u.get("visitor"), x, z, yaw, 1.);
            gl.draw_arrays(Gl::TRIANGLES, self.actor, self.count - self.actor);
            if reflect && self.wall == Some(0) {
                gl.uniform1i(u.get("lookingGlass"), 1);
                gl.draw_arrays(Gl::TRIANGLES, self.actor, self.count - self.actor);
                gl.uniform1i(u.get("lookingGlass"), 0);
            }
        }
        gl.uniform4f(u.get("visitor"), 0., 0., 0., 0.);
    }
    fn clear(&self, ar: bool) {
        let Driver::Gl(p) = &self.driver else {
            return;
        };
        p.gl.clear_color(0., 0., 0., if ar { 0. } else { 1. });
        p.gl.clear(Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT);
    }
    pub fn pending(&self) -> bool {
        matches!(&self.driver, Driver::Gpu(gpu) if gpu.pending())
    }
    pub fn flat(&mut self, s: &Scene) -> bool {
        let c = &s.canvas;
        let (mut w, mut h) = (
            c.client_width().max(1) as f32,
            c.client_height().max(1) as f32,
        );
        let native = s.presentation.borrow().is_some();
        if native {
            let layout = s.layout.get().unwrap_or_else(|| {
                // AVKit fits wide content between the sensor cutouts. Render
                // at that aspect so we do not also letterbox top and bottom.
                let layout = Layout::presentation(s, w, h);
                s.layout.set(Some(layout));
                layout
            });
            [w, h] = layout.extent;
        }
        let density = web_sys::window().map_or(1., |w| w.device_pixel_ratio() as f32);
        let density = if matches!(&self.driver, Driver::Gl(gl) if gl.software) {
            density.min(1.)
        } else {
            density
        };
        let [cw, ch] = self.budget.extent(
            motion::now(),
            [(w * density) as u32, (h * density) as u32],
            s.eye.get(),
            s.look.get(),
            s.zoom.get(),
            !s.video.paused(),
        );
        if c.width() != cw {
            c.set_width(cw);
        }
        if c.height() != ch {
            c.set_height(ch);
        }

        let layout = s
            .layout
            .get()
            .filter(|v| v.extent == [w, h])
            .unwrap_or_else(|| {
                let next = Layout::measure(s, w, h);
                s.layout.set(Some(next));
                next
            });
        let aspect = layout.picture[2] / layout.picture[3];
        let mut camera = camera::Camera::new(
            s.room_id(),
            s.eye.get(),
            s.look.get(),
            aspect,
            s.zoom.get(),
            s.seated(),
            self.plane,
        );
        if s.receiver.get()
            && s.seated()
            && let Some(seat) = camera::Camera::at_receiver(
                s.room_id(),
                s.look.get(),
                aspect,
                s.zoom.get(),
                self.plane,
            )
        {
            camera = seat;
        }
        if s.screen
            && !s.receiver.get()
            && s.seated()
            && s.root.has_attribute("data-fill-tv")
            && television::expanded(&s.video)
        {
            camera.focus(
                self.plane,
                aspect,
                s.zoom.get(),
                if s.tube() { 0.92 } else { 0.985 },
            );
        }
        if s.root.has_attribute("data-remote") {
            // Keep the physical screen clear of the remote, including on
            // short landscape displays. Reuse this frustum for the decoder.
            let [x, y, w, h] = layout.picture;
            let frame = if w > h {
                [x, y + 46., (w - 234.).max(w * 0.46), (h - 52.).max(1.)]
            } else {
                [x, y + 56., w, (h - 454.).max(h * 0.26)]
            };
            camera.focus(self.plane, frame[2] / frame[3], 1., 0.82);
            camera.viewport(layout.extent, frame);
        } else {
            camera.viewport(layout.extent, layout.picture);
        }
        s.last_view.set(Some((camera.clone(), self.plane)));
        s.wick_visible.set(
            s.room_id() == 5 && {
                let [x, y, z] = camera.project([0.363, 0.788, -0.762], 1., 1.);
                z > 0. && (-0.06 * z..=1.06 * z).contains(&x) && (-0.06 * z..=1.06 * z).contains(&y)
            },
        );
        if s.root.has_attribute("data-composite") || s.video.has_attribute("data-room-plane") {
            self.composite(s, w, h, &camera);
        }
        match &mut self.driver {
            Driver::Gpu(gpu) => {
                gpu.draw(
                    s,
                    [cw, ch],
                    &camera,
                    self.last >= 0. && !s.root.has_attribute("data-display-only"),
                    self.budget.moving,
                    &self.visitors,
                )
            }
            Driver::Gl(p) => {
                p.gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
                p.gl.viewport(0, 0, cw as i32, ch as i32);
                self.clear(false);
                self.draw(&camera.projection, &camera.view, camera.eye, false);
                if let Driver::Gl(p) = &mut self.driver
                    && let Some(sync) = p.gl.fence_sync(Gl::SYNC_GPU_COMMANDS_COMPLETE, 0)
                {
                    p.pending.push_back(sync);
                }
                true
            }
        }
    }
    // Lift the decoder plane through the same model, view and perspective
    // matrices as the glass. Its transparent fragment still writes depth,
    // so visitors, bezels and furniture can occlude the picture.
    fn composite(&self, s: &Scene, w: f32, h: f32, camera: &camera::Camera) {
        let [x, y, z, width, height] = self.plane;
        let (sn, cs) = if s.theater() {
            (0., 1.)
        } else {
            s.spin.get().sin_cos()
        };
        let at = |x: f32, y: f32| {
            camera.project(
                [
                    cs * x + sn * z,
                    y + 0.722,
                    cs * z - sn * x + geometry::cabinet_z(s.room_id()),
                ],
                w,
                h,
            )
        };
        let scale = if s.kind.get() == 0 { 1. } else { 1.002 };
        let [u, v] = s.raster_scale();
        let (width, height) = (width / u, height / v);
        let left = x - width * scale * 0.5;
        let top = y + height * scale * 0.5;
        let [tx, ty, tw] = at(left, top);
        let [xx, xy, xw] = at(left + width * scale, top);
        let [yx, yy, yw] = at(left, top - height * scale);
        // A fixed CSS square uses object-fit:fill. Its projected aspect
        // comes from the mesh, including cinema letterboxing.
        let height = if s.song.is_some() { 576. } else { 1024. };
        let m = [
            (xx - tx) / 1024.,
            (xy - ty) / 1024.,
            (xw - tw) / 1024.,
            (yx - tx) / height,
            (yy - ty) / height,
            (yw - tw) / height,
        ];
        // Normalize homogeneous coordinates. Some video compositors
        // flatten an affine matrix before dividing by its constant w.
        let unit = tw.abs().max(0.0001);
        let [a, b, c, d, e, g] = m.map(|component| component / unit);
        let [tx, ty, tw] = [tx, ty, tw].map(|component| component / unit);
        let matrix = format!("matrix3d({a},{b},0,{c},{d},{e},0,{g},0,0,1,0,{tx},{ty},0,{tw})");
        let style = if s.song.is_some() {
            s.root.style()
        } else {
            s.video.style()
        };
        let _ = style.set_property("--bf-plane", &matrix);
    }
    pub fn context(&self) -> Option<Gl> {
        match &self.driver {
            Driver::Gl(p) => Some(p.gl.clone()),
            _ => None,
        }
    }
    pub fn stereo(&self, frame: &JsValue, session: &xr::Session) -> Option<()> {
        let gl = self.context()?;
        let pose = xr::call(frame, "getViewerPose", &session.reference).ok()?;
        if pose.is_null() {
            return None;
        }
        let fb = xr::get(&session.layer, "framebuffer")?
            .dyn_into::<web_sys::WebGlFramebuffer>()
            .ok()?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&fb));
        self.clear(session.ar);
        for view in js_sys::Array::from(&xr::get(&pose, "views")?).iter() {
            let viewport = xr::call(&session.layer, "getViewport", &view).ok()?;
            let n = |name: &str| {
                xr::get(&viewport, name)
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.) as i32
            };
            gl.viewport(n("x"), n("y"), n("width"), n("height"));
            let projection =
                js_sys::Float32Array::new(&xr::get(&view, "projectionMatrix")?).to_vec();
            let inverse = xr::get(&xr::get(&view, "transform")?, "inverse")?;
            let matrix = js_sys::Float32Array::new(&xr::get(&inverse, "matrix")?).to_vec();
            self.draw(&projection, &matrix, [0., 1.24, 0.], session.ar);
        }
        Some(())
    }
}
impl Drop for GlPass {
    fn drop(&mut self) {
        for texture in &self.textures {
            self.gl.delete_texture(Some(texture));
        }
        self.gl.delete_framebuffer(Some(&self.lights));
        self.gl.delete_framebuffer(Some(&self.radiance));
        self.gl.delete_program(Some(&self.integrator));
        self.gl.delete_program(Some(&self.program));
        self.gl.delete_buffer(Some(&self.vertices));
        self.gl.delete_buffer(Some(&self.elements));
    }
}
