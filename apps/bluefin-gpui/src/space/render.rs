use super::*;
use web_sys::{WebGl2RenderingContext as Gl, WebGlProgram, WebGlTexture, WebGlUniformLocation};

pub struct Renderer {
    gl: Gl,
    program: WebGlProgram,
    uniforms: std::collections::HashMap<&'static str, WebGlUniformLocation>,
    textures: Vec<WebGlTexture>,
    vertices: web_sys::WebGlBuffer,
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
    source: Vec<u8>,
    tv: Vec<u8>,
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

impl Renderer {
    pub fn new(
        canvas: &HtmlCanvasElement,
        source: Vec<u8>,
        tv: Vec<u8>,
        print: &[u8],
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
            "amplitude",
            "hasPicture",
            "led",
            "lines",
            "curved",
            "finishId",
        ]
        .into_iter()
        .filter_map(|name| gl.get_uniform_location(&program, name).map(|v| (name, v)))
        .collect();
        let mut textures = Vec::new();
        for (unit, name) in [
            "atlas",
            "printTex",
            "chassis",
            "recordArt",
            "decoder",
            "interiorMap",
        ]
        .into_iter()
        .enumerate()
        {
            let t = gl.create_texture().ok_or("texture")?;
            gl.active_texture(Gl::TEXTURE0 + unit as u32);
            gl.bind_texture(Gl::TEXTURE_2D, Some(&t));
            let pixels = match unit {
                0 => webp(geometry::Kit::read(&source).ok_or("kit")?.texture)?,
                1 => webp(print)?,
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
                    let [r, g, b] =
                        crate::listening::print(None, x as f32 / 255., y as f32 / 255., 11);
                    image::Rgba([r as u8, g as u8, b as u8, 255])
                }),
                _ => image::RgbaImage::from_pixel(1, 1, image::Rgba([5, 10, 12, 255])),
            };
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
        let vertices = gl.create_buffer().ok_or("buffer")?;
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vertices));
        for (i, (size, offset)) in [(3, 0), (3, 12), (2, 24), (1, 32), (3, 36)]
            .into_iter()
            .enumerate()
        {
            gl.enable_vertex_attrib_array(i as u32);
            gl.vertex_attrib_pointer_with_i32(i as u32, size, Gl::FLOAT, false, 48, offset);
        }
        gl.enable(Gl::DEPTH_TEST);
        gl.depth_func(Gl::LEQUAL);
        Ok(Self {
            gl,
            program,
            uniforms,
            textures,
            vertices,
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
            source,
            tv,
        })
    }
    pub fn finish(&mut self, id: usize, bytes: &[u8]) {
        let Ok(img) = webp(bytes) else { return };
        let gl = &self.gl;
        gl.active_texture(Gl::TEXTURE5);
        if gl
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
            .is_ok()
        {
            gl.generate_mipmap(Gl::TEXTURE_2D);
            self.wall = Some(id);
        }
        gl.active_texture(Gl::TEXTURE4);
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
        let gl = &self.gl;
        if self.set != Some(key)
            && let Some(kit) = geometry::Kit::read(&self.source)
        {
            let mesh = geometry::Mesh::build(&kit, k, s.screen, ratio, s.record, &self.tv);
            self.set = Some(key);
            gl.uniform4fv_with_f32_array(self.uniforms.get("feet"), &mesh.feet);
            self.split = mesh.split;
            self.count = mesh.count();
            self.actor = mesh.actor;
            gl.buffer_data_with_u8_array(Gl::ARRAY_BUFFER, &mesh.data, Gl::STATIC_DRAW);
        }
        if s.screen && !self.blocked && self.last != v.current_time() && v.ready_state() >= 2 {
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
                s.status("This source restricts 3D video. Return to the player to watch.");
            }
        }
        let u = &self.uniforms;
        let era = geometry::era(s.screen, k);
        gl.uniform1i(
            u.get("finishId"),
            if self.wall == Some(era) {
                era as i32
            } else {
                -1
            },
        );
        gl.uniform1i(u.get("hasPicture"), (self.last >= 0.) as i32);
        gl.uniform4fv_with_f32_array(u.get("lamp"), &s.lamp.get());
        gl.uniform1i(u.get("led"), s.led.get() as i32);
        gl.uniform1i(u.get("curved"), s.curve.get() as i32);
        gl.uniform1i(u.get("lines"), s.lines.get() as i32);
        gl.uniform1f(u.get("spin"), s.spin.get());
        let t = motion::now();
        let level = if v.paused() || v.muted() || s.reduced {
            0.
        } else {
            crate::receiver::instruments::simulated(t, v.volume() as f32)[0]
        };
        gl.uniform1f(u.get("amplitude"), level);
    }

    fn draw(&self, projection: &[f32], view: &[f32], eye: [f32; 3], ar: bool) {
        if view.len() != 16 || projection.len() != 16 {
            return;
        }
        let gl = &self.gl;
        let u = &self.uniforms;
        gl.uniform_matrix4fv_with_f32_array(u.get("projection"), false, projection);
        gl.uniform_matrix4fv_with_f32_array(u.get("view"), false, view);
        gl.uniform3fv_with_f32_array(u.get("eye"), &eye);
        if !ar {
            gl.uniform1i(u.get("cabinet"), 0);
            gl.draw_arrays(Gl::TRIANGLES, 0, self.split);
        }
        gl.uniform1i(u.get("cabinet"), 1);
        gl.draw_arrays(Gl::TRIANGLES, self.split, self.actor - self.split);
        gl.uniform1i(u.get("cabinet"), 0);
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
        self.gl.clear_color(0., 0., 0., if ar { 0. } else { 1. });
        self.gl.clear(Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT);
    }
    pub fn flat(&self, s: &Scene) {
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
        self.gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        self.gl.viewport(0, 0, cw as i32, ch as i32);
        self.clear(false);
        let aspect = w / h;
        let f = ((if s.record { 1.87 } else { 2.03 }) * aspect).min(1.55) * s.zoom.get();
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
        self.draw(&projection, &view, s.eye.get(), false);
    }
    pub fn context(&self) -> &Gl {
        &self.gl
    }
    pub fn stereo(&self, frame: &JsValue, session: &xr::Session) -> Option<()> {
        let gl = &self.gl;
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
impl Drop for Renderer {
    fn drop(&mut self) {
        for texture in &self.textures {
            self.gl.delete_texture(Some(texture));
        }
        self.gl.delete_program(Some(&self.program));
        self.gl.delete_buffer(Some(&self.vertices));
    }
}
