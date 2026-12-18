use super::*;
use web_sys::{WebGl2RenderingContext as Gl, WebGlProgram, WebGlTexture, WebGlUniformLocation};

struct GlPass {
    gl: Gl,
    program: WebGlProgram,
    uniforms: std::collections::HashMap<&'static str, WebGlUniformLocation>,
    textures: Vec<WebGlTexture>,
    vertices: web_sys::WebGlBuffer,
    elements: web_sys::WebGlBuffer,
    indices: i32,
}
enum Driver {
    Gl(GlPass),
    Gpu(Box<gpu::Pass>),
}
pub struct Renderer {
    driver: Driver,
    set: Option<(usize, u32, bool)>,
    split: i32,
    count: i32,
    actor: i32,
    visitors: [Option<[f32; 3]>; party::COUNT],
    pub(super) moving: bool,
    wall: Option<usize>,
    updated: f64,
    last: f64,
    blocked: bool,
    plane: [f32; 5],
    source: Vec<u8>,
    tv: Vec<u8>,
}
// Project an eye ray to normalized screen coordinates for the light
// reflected on the wall. Black or unsampleable pictures need no readback.
pub(super) fn aperture([x, y, z, w, h]: [f32; 5], s: &Scene) -> [f32; 4] {
    let [ex, ey, ez] = geometry::seat(s.room_id());
    let d = ez + 1.59 - z;
    if w <= 0. || h <= 0. {
        return [0.; 4];
    }
    [
        d / w,
        -d / h,
        0.5 + (ex - x) / w,
        0.5 + (y + 0.722 - ey) / h,
    ]
}
fn program(gl: &Gl) -> Result<WebGlProgram, JsValue> {
    let p = gl.create_program().ok_or("program")?;
    for (ty, s) in [
        (Gl::VERTEX_SHADER, include_str!("interior.vert")),
        (Gl::FRAGMENT_SHADER, include_str!("interior.frag")),
    ] {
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
        6 => webp(kit.irradiance)?,
        7 => webp(kit.timber)?,
        8 => webp(kit.hardware)?,
        9 => webp(kit.transfer)?,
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
    pub fn new(
        canvas: &HtmlCanvasElement,
        source: &[u8],
        tv: &[u8],
        album: Option<&RenderImage>,
    ) -> Result<Self, JsValue> {
        let options = js_sys::Object::new();
        for (name, enabled) in [
            ("alpha", true),
            ("antialias", true),
            ("xrCompatible", true),
            ("depth", true),
        ] {
            js_sys::Reflect::set(&options, &name.into(), &enabled.into())?;
        }
        let gl: Gl = canvas
            .get_context_with_context_options("webgl2", &options)?
            .ok_or("WebGL2")?
            .dyn_into()?;
        let program = program(&gl)?;
        let uniforms = [
            "cabinet",
            "visitor",
            "fabric",
            "projection",
            "view",
            "eye",
            "lamp",
            "spin",
            "feet",
            "aperture",
            "panelBox",
            "amplitude",
            "daylight",
            "hasPicture",
            "composite",
            "led",
            "lines",
            "curved",
            "finishId",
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
            "transferMap",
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
        gl.enable_vertex_attrib_array(5);
        gl.vertex_attrib_pointer_with_i32(
            5,
            4,
            Gl::UNSIGNED_BYTE,
            true,
            geometry::STRIDE as i32,
            48,
        );
        gl.enable(Gl::DEPTH_TEST);
        gl.depth_func(Gl::LEQUAL);
        Ok(Self {
            gl,
            program,
            uniforms,
            textures,
            vertices,
            elements,
            indices: 0,
        })
    }
}
impl Renderer {
    pub async fn new(
        canvas: &HtmlCanvasElement,
        source: Vec<u8>,
        tv: Vec<u8>,
        album: Option<&RenderImage>,
    ) -> Result<Self, JsValue> {
        if let Some(pass) = gpu::Pass::new(canvas, &source, &tv, album).await {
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
            set: None,
            split: 0,
            count: 0,
            actor: 0,
            visitors: Default::default(),
            moving: false,
            wall: None,
            updated: 0.,
            last: -1.,
            blocked: false,
            plane: [0.; 5],
            source,
            tv,
        }
    }
    pub fn has_interior(&self, expected: Option<usize>) -> bool {
        self.wall.is_some() && self.wall == expected
    }
    pub fn finish(&mut self, id: usize, bytes: &[u8]) -> bool {
        if !self.replace_texture(5, bytes) {
            return false;
        }
        self.wall = Some(id);
        true
    }
    pub fn lounge(&mut self, sky: Option<&[u8]>, still: Option<&[u8]>) {
        if let Some(bytes) = sky {
            self.replace_texture(10, bytes);
        }
        if let Some(bytes) = still {
            self.replace_texture(11, bytes);
        }
    }
    fn replace_texture(&mut self, unit: usize, bytes: &[u8]) -> bool {
        let Ok(mut img) = webp(bytes) else {
            return false;
        };
        if unit == 11 {
            super::lounge::transmission(img.as_mut());
        }
        let Driver::Gl(driver) = &mut self.driver else {
            if let Driver::Gpu(gpu) = &mut self.driver {
                gpu.replace(unit, &img);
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
        if ok {
            gl.generate_mipmap(Gl::TEXTURE_2D);
        }
        gl.active_texture(Gl::TEXTURE4);
        ok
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
        let ratio = if v.video_height() == 0 {
            16. / 9.
        } else {
            (v.video_width() as f32 / v.video_height() as f32).clamp(0.38, 3.5)
        };
        let key = (k, ratio.to_bits(), s.record);
        flag(&s.root, "data-seated", s.seated());
        if self.set != Some(key)
            && let Some(kit) = geometry::Kit::read(&self.source)
        {
            let Some(mesh) =
                geometry::Mesh::build(&kit, k, s.screen, ratio, s.record, &self.tv, s.room_id())
            else {
                let _ = s.tx.unbounded_send(super::Command::Failed);
                return;
            };
            self.set = Some(key);

            self.plane = mesh.plane;
            self.split = mesh.split;
            self.count = mesh.count();
            self.actor = mesh.actor;
            match &mut self.driver {
                Driver::Gl(p) => {
                    p.gl.uniform4fv_with_f32_array(p.uniforms.get("feet"), &mesh.feet);
                    p.indices = (mesh.indices.len() / 2) as i32;
                    if p.indices > 0 {
                        p.gl.buffer_data_with_u8_array(
                            Gl::ELEMENT_ARRAY_BUFFER,
                            &mesh.indices,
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
        let captions = s.song.is_some() || v.has_attribute("data-cc-active");
        let Driver::Gl(driver) = &mut self.driver else {
            if let Driver::Gpu(gpu) = &mut self.driver {
                let composite = s.screen && (!gpu.can_sample(v) || captions);
                if s.screen
                    && !composite
                    && self.last != v.current_time()
                    && v.ready_state() >= 2
                    && v.video_width() > 0
                {
                    gpu.upload(v);
                    self.last = v.current_time();
                }
                flag(v, "data-room-plane", composite && s.song.is_none());
                flag(&s.root, "data-composite", composite);
            }
            return;
        };
        let gl = &driver.gl;
        if s.screen
            && !self.blocked
            && !captions
            && self.last != v.current_time()
            && v.ready_state() >= 2
        {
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
                self.last = v.current_time();
            } else {
                self.blocked = true;
            }
        }
        let u = &driver.uniforms;
        gl.uniform1i(u.get("finishId"), 5 + s.room_id() as i32);
        let composite = s.screen && (self.blocked || captions);
        flag(&s.video, "data-room-plane", composite && s.song.is_none());
        flag(&s.root, "data-composite", composite);
        gl.uniform1i(u.get("composite"), composite as i32);
        gl.uniform1i(u.get("hasPicture"), (!composite && self.last >= 0.) as i32);
        gl.uniform4fv_with_f32_array(u.get("lamp"), &s.lighting());
        gl.uniform4fv_with_f32_array(u.get("panelBox"), &self.plane[..4]);
        gl.uniform4fv_with_f32_array(u.get("aperture"), &aperture(self.plane, s));
        gl.uniform1i(u.get("led"), s.backlight() as i32);
        gl.uniform1i(u.get("curved"), s.curve.get() as i32);
        gl.uniform1i(u.get("lines"), s.lines.get() as i32);
        gl.uniform1i(u.get("auditorium"), s.theater() as i32);
        gl.uniform1f(u.get("spin"), if s.theater() { 0. } else { s.spin.get() });
        gl.uniform4fv_with_f32_array(u.get("daylight"), &s.daylight.get());
        gl.uniform1f(u.get("amplitude"), s.meter());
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
        if !ar {
            if driver.indices > 0 {
                gl.draw_elements_with_i32(Gl::TRIANGLES, driver.indices, Gl::UNSIGNED_SHORT, 0);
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
    pub fn flat(&mut self, s: &Scene) {
        let c = &s.canvas;
        let (w, h) = (
            c.client_width().max(1) as f32,
            c.client_height().max(1) as f32,
        );
        let density = web_sys::window()
            .map_or(1., |w| w.device_pixel_ratio() as f32)
            .min((4200000. / (w * h)).sqrt());
        let (cw, ch) = ((w * density) as u32, (h * density) as u32);
        if c.width() != cw {
            c.set_width(cw);
        }
        if c.height() != ch {
            c.set_height(ch);
        }

        let aspect = w / h;
        let nominal = if s.theater() {
            (0.956 * aspect).min(1.50)
        } else if s.kind.get() == 10 {
            (1.42 * aspect).min(1.37)
        } else {
            ((if s.record { 1.87 } else { 2.03 }) * aspect).min(1.55)
        };
        // Bound the long axis of the perspective frustum. An unbounded
        // field of view turned straight rooms into a fisheye at wide zoom.
        let mut f = (nominal * s.zoom.get()).max(0.805 * aspect.max(1.));
        // A wide projection screen can extend past both edges on a phone.
        // Fit its physical width at the seated position, allowing manual zoom.
        if s.theater() && aspect < 0.85 {
            let [_, _, z, width, _] = self.plane;
            let distance = geometry::seat(s.room_id())[2] + 1.59 - z;
            let fit = 1.78 * distance * aspect / width.max(0.1);
            f = (0.96_f32.min(fit) * s.zoom.get()).max(fit.min(0.65));
        }
        let [yaw, pitch] = s.look.get();
        let (a, b) = yaw.sin_cos();
        let (c, d) = pitch.sin_cos();
        let view = [
            b,
            c * a,
            -d * a,
            0.,
            0.,
            d,
            c,
            0.,
            a,
            -c * b,
            d * b,
            0.,
            0.,
            0.,
            0.,
            1.,
        ];
        let projection = [
            f / aspect,
            0.,
            0.,
            0.,
            0.,
            f,
            0.,
            0.,
            0.,
            0.,
            -1.004,
            -1.,
            0.,
            0.,
            -0.06012,
            0.,
        ];
        if s.root.has_attribute("data-composite") {
            self.composite(s, w, h, f, &view);
        }
        match &mut self.driver {
            Driver::Gpu(gpu) => gpu.draw(
                s,
                [cw, ch],
                projection,
                view,
                self.last >= 0.,
                &self.visitors,
            ),
            Driver::Gl(p) => {
                p.gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
                p.gl.viewport(0, 0, cw as i32, ch as i32);
                self.clear(false);
                self.draw(&projection, &view, s.eye.get(), false);
            }
        }
    }
    // Lift the decoder plane through the same model, view and perspective
    // matrices as the glass. Its transparent fragment still writes depth,
    // so visitors, bezels and furniture can occlude the picture.
    fn composite(&self, s: &Scene, w: f32, h: f32, f: f32, view: &[f32; 16]) {
        let [x, y, z, width, height] = self.plane;
        let [ex, ey, ez] = geometry::seat(s.room_id());
        let (sn, cs) = if s.theater() {
            (0., 1.)
        } else {
            s.spin.get().sin_cos()
        };
        let at = |x: f32, y: f32| {
            let a = cs * x + sn * z - ex;
            let b = y + 0.722 - ey;
            let c = cs * z - sn * x - 1.59 - ez;
            let axis = |i: usize| view[i] * a + view[i + 4] * b + view[i + 8] * c;
            let depth = -axis(2);
            [
                (w * depth + f * h * axis(0)) * 0.5,
                (h * depth - f * h * axis(1)) * 0.5,
                depth,
            ]
        };
        let scale = if s.kind.get() == 0 { 1.045 } else { 1.002 };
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
        let [a, b, c, d, e, g] = m;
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
        self.gl.delete_program(Some(&self.program));
        self.gl.delete_buffer(Some(&self.vertices));
        self.gl.delete_buffer(Some(&self.elements));
    }
}
