//! The room owns a transient presentation surface, sharing GPUI's validated
//! adapter, device and queue. No second adapter request or CPU video staging.
use super::*;
#[cfg(not(target_family = "wasm"))]
use super::{WgpuContext, g};
use crate::turntable::{depth, texture};
use g::util::DeviceExt;
#[cfg(target_family = "wasm")]
use gpui_wgpu::{WgpuContext, overlay, wgpu as g};

#[path = "native_picture.rs"]
mod native_picture;
#[path = "native_raster.rs"]
mod native_raster;

pub struct Pass {
    submitted: std::sync::Arc<std::sync::atomic::AtomicU32>,
    ctx: WgpuContext,
    surface: Option<g::Surface<'static>>,
    config: g::SurfaceConfiguration,
    pipelines: RoomPipelines,
    #[cfg(target_family = "wasm")]
    materials: Option<BrowserMaterials>,
    raster: native_raster::Raster,
    #[cfg(not(target_family = "wasm"))]
    room_extent: Option<[u32; 2]>,
    #[cfg(target_family = "wasm")]
    optics: lens::Optics,
    uniform: g::Buffer,
    sampler: g::Sampler,
    maps: Vec<g::TextureView>,
    group: Option<g::BindGroup>,
    reduce: g::RenderPipeline,
    reduced: g::BindGroup,
    emitters: g::RenderPipeline,
    source: Option<g::BindGroup>,
    blend: Option<f32>,
    depth: Option<g::TextureView>,
    #[cfg(target_family = "wasm")]
    readable: Option<(String, bool)>,
    bank: geometry::fixtures::Bank,
    mesh: Option<g::Buffer>,
    indices: Option<g::Buffer>,
    bounds: [u32; 3],
    mirror_start: u32,
    plan: geometry::DrawPlan,
    feet: [f32; 4],
    plane: [f32; 5],
    strip: [f32; 4],
    phosphor: [[f32; 4]; 12],
}

fn allocate(ctx: &WgpuContext, width: u32, height: u32, dynamic: bool) -> g::TextureView {
    let mut usage = g::TextureUsages::TEXTURE_BINDING | g::TextureUsages::COPY_DST;
    if dynamic {
        usage |= g::TextureUsages::RENDER_ATTACHMENT;
    }
    texture(
        &ctx.device,
        g::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        g::TextureFormat::Rgba8Unorm,
        usage,
    )
    .create_view(&Default::default())
}
fn image_view(ctx: &WgpuContext, pixels: &image::RgbaImage) -> g::TextureView {
    let view = allocate(ctx, pixels.width(), pixels.height(), false);
    ctx.queue.write_texture(
        view.texture().as_image_copy(),
        pixels.as_raw(),
        g::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(pixels.width() * 4),
            rows_per_image: None,
        },
        view.texture().size(),
    );
    view
}
const BASE_WORDS: usize = 136 + geometry::sky::WORDS;
const UNIFORM_BYTES: usize = (BASE_WORDS
    + geometry::fixtures::PROFILES
    + 4 * (geometry::fixtures::PROFILES + 4 + 2 * geometry::fixtures::GLOSS_LIGHTS))
    * 4;

struct RoomPipelines {
    color: g::RenderPipeline,
    #[cfg(target_family = "wasm")]
    penthouse_depth: Option<g::RenderPipeline>,
}

// Compile only the opening room during setup. Switch the color and depth
// pipelines together, retaining at most one set for each room variant.
#[cfg(target_family = "wasm")]
struct BrowserMaterials {
    shader: g::ShaderModule,
    layout: g::PipelineLayout,
    alternate: Option<RoomPipelines>,
}

// An optional prepass must not cost the entire WebGPU room. The single-pass
// variant needs neither invariant positions nor pipeline overrides. It still
// evaluates the live room uniform for all geometry, lighting and reflections.
#[cfg(target_family = "wasm")]
fn generic_room_shader() -> String {
    include_str!("interior.wgsl")
        .replace("@invariant ", "")
        .replace("override PENTHOUSE:", "const PENTHOUSE:")
}

fn room_pipelines(
    d: &g::Device,
    shader: &g::ShaderModule,
    layout: &g::PipelineLayout,
    format: g::TextureFormat,
    penthouse: bool,
) -> RoomPipelines {
    let descriptor = g::RenderPipelineDescriptor {
        label: Some("Listening room"),
        layout: Some(layout),
        vertex: g::VertexState {
            module: shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[g::VertexBufferLayout {
                array_stride: geometry::STRIDE as u64,
                step_mode: g::VertexStepMode::Vertex,
                attributes: &g::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32,4=>Float32x3,5=>Unorm8x4,6=>Unorm8x4,7=>Unorm8x4,8=>Unorm8x4],
            }],
        },
        fragment: Some(g::FragmentState {
            module: shader,
            entry_point: Some("fs"),
            compilation_options: g::PipelineCompilationOptions {
                constants: if penthouse { &[("PENTHOUSE", 1.)] } else { &[] },
                ..Default::default()
            },
            targets: &[Some(g::ColorTargetState {
                format,
                blend: None,
                write_mask: g::ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
        depth_stencil: Some(g::DepthStencilState {
            format: g::TextureFormat::Depth24Plus,
            depth_write_enabled: Some(true),
            depth_compare: Some(g::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
    };
    let color = d.create_render_pipeline(&descriptor);
    #[cfg(target_family = "wasm")]
    let penthouse_depth = penthouse.then(|| {
        d.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some("Penthouse depth"),
            fragment: Some(g::FragmentState {
                module: shader,
                entry_point: Some("penthouse_depth"),
                compilation_options: Default::default(),
                targets: &[Some(g::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: g::ColorWrites::empty(),
                })],
            }),
            ..descriptor
        })
    });
    RoomPipelines {
        color,
        #[cfg(target_family = "wasm")]
        penthouse_depth,
    }
}

impl Pass {
    #[cfg(target_family = "wasm")]
    pub async fn new(
        canvas: &HtmlCanvasElement,
        source: &[u8],
        tv: &[u8],
        album: Option<&RenderImage>,
        first: usize,
    ) -> Option<Self> {
        let ctx = overlay::shared()?;
        let kit = geometry::Kit::read(source)?;
        // Probe on a disposable surface. The real canvas is still unbound
        // if validation fails and the compatibility renderer takes over.
        let probe = canvas
            .owner_document()?
            .create_element("canvas")
            .ok()?
            .dyn_into::<HtmlCanvasElement>()
            .ok()?;
        let test = ctx
            .instance
            .create_surface(g::SurfaceTarget::Canvas(probe))
            .ok()?;
        Self::build(ctx, test, &kit, tv, canvas, album, first == 5).await
    }

    pub(super) async fn build(
        ctx: WgpuContext,
        test: g::Surface<'static>,
        kit: &geometry::Kit<'_>,
        tv: &[u8],
        #[cfg(not(target_family = "wasm"))] extended: bool,
        #[cfg(target_family = "wasm")] canvas: &HtmlCanvasElement,
        #[cfg(target_family = "wasm")] album: Option<&RenderImage>,
        #[cfg(target_family = "wasm")] penthouse: bool,
    ) -> Option<Self> {
        let d = &ctx.device;
        let cap = test.get_capabilities(&ctx.adapter);
        #[cfg(target_family = "wasm")]
        let extended = false;
        // Keep the two cached room maps at eight bits. Only the movie and
        // final drawable need highlight headroom, even at 4K.
        let format = cap.formats.iter().copied().find(|t| {
            matches!(
                t,
                g::TextureFormat::Rgba8Unorm | g::TextureFormat::Bgra8Unorm
            )
        })?;
        let mut config = test.get_default_config(&ctx.adapter, 1, 1)?;
        config.format = if extended {
            cap.formats.contains(&g::TextureFormat::Rgba16Float)
                .then_some(g::TextureFormat::Rgba16Float)?
        } else {
            format
        };
        #[cfg(target_family = "wasm")]
        {
            config.usage |= g::TextureUsages::COPY_SRC;
            config.alpha_mode = g::CompositeAlphaMode::PreMultiplied;
        }
        #[cfg(target_family = "wasm")]
        let optimized = {
            let validation = d.push_error_scope(g::ErrorFilter::Validation);
            let memory = d.push_error_scope(g::ErrorFilter::OutOfMemory);
            let layout = native_raster::layout(d);
            let shader = d.create_shader_module(g::ShaderModuleDescriptor {
                label: Some("Listening room"),
                source: g::ShaderSource::Wgsl(include_str!("interior.wgsl").into()),
            });
            let pipelines = room_pipelines(d, &shader, &layout, format, penthouse);
            // Pop both scopes before yielding. GPUI also uses this device.
            let memory = memory.pop();
            let validation = validation.pop();
            if memory.await.is_some() || ctx.device_lost() {
                return None;
            }
            if validation.await.is_some() {
                None
            } else {
                Some((layout, shader, pipelines, true))
            }
        };
        let validation = d.push_error_scope(g::ErrorFilter::Validation);
        let memory = d.push_error_scope(g::ErrorFilter::OutOfMemory);
        #[cfg(target_family = "wasm")]
        let (native_layout, shader, pipelines, specialized) = optimized.unwrap_or_else(|| {
            let layout = native_raster::layout(d);
            let shader = d.create_shader_module(g::ShaderModuleDescriptor {
                label: Some("Single-pass listening room"),
                source: g::ShaderSource::Wgsl(generic_room_shader().into()),
            });
            let pipelines = room_pipelines(d, &shader, &layout, format, false);
            (layout, shader, pipelines, false)
        });
        #[cfg(not(target_family = "wasm"))]
        let shader = d.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("Listening room"),
            source: g::ShaderSource::Wgsl(include_str!("interior.wgsl").into()),
        });
        #[cfg(not(target_family = "wasm"))]
        let native_layout = native_raster::layout(d);
        #[cfg(not(target_family = "wasm"))]
        let pipelines = room_pipelines(d, &shader, &native_layout, format, false);
        let raster = native_raster::Raster::new(d, &ctx.queue, &shader, &native_layout, format, config.format);
        let integrator = d.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("Video light sources"),
            source: g::ShaderSource::Wgsl(include_str!("light.wgsl").into()),
        });
        // One tiny render target holds the running linear-light average.
        // Fixed-function blending avoids a copy or readback of the history.
        let component = g::BlendComponent {
            src_factor: g::BlendFactor::Constant,
            dst_factor: g::BlendFactor::OneMinusConstant,
            operation: g::BlendOperation::Add,
        };
        let light_options = [
            ("NATIVE_LIGHT_SAMPLING", 1.0),
            ("LINEAR_MOVIE", if extended { 1.0 } else { 0.0 }),
        ];
        let light_pipeline = |entry, temporal: bool| {
            d.create_render_pipeline(&g::RenderPipelineDescriptor {
                label: Some(entry),
                layout: None,
                vertex: g::VertexState {
                    module: &integrator,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(g::FragmentState {
                    module: &integrator,
                    entry_point: Some(entry),
                    compilation_options: g::PipelineCompilationOptions {
                        constants: if cfg!(target_vendor = "apple") && entry == "integrate" {
                            &light_options
                        } else {
                            &[]
                        },
                        ..Default::default()
                    },
                    targets: &[Some(g::ColorTargetState {
                        format: g::TextureFormat::Rgba8Unorm,
                        blend: temporal.then_some(g::BlendState {
                            color: component,
                            alpha: g::BlendComponent::REPLACE,
                        }),
                        write_mask: g::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
                depth_stencil: None,
            })
        };
        let reduce = light_pipeline("integrate", false);
        let emitters = light_pipeline("fs", true);
        let uniform = d.create_buffer(&g::BufferDescriptor {
            label: None,
            size: UNIFORM_BYTES as u64,
            usage: g::BufferUsages::UNIFORM | g::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = d.create_sampler(&g::SamplerDescriptor {
            min_filter: g::FilterMode::Linear,
            mag_filter: g::FilterMode::Linear,
            ..Default::default()
        });
        let mut maps = Vec::with_capacity(14);
        for unit in 0..11 {
            #[cfg(target_family = "wasm")]
            let img = render::pixels(unit, kit, tv, album).ok()?;
            #[cfg(not(target_family = "wasm"))]
            let img = pixels(unit, kit, tv)?;
            maps.push(image_view(&ctx, &img));
        }
        maps.push(allocate(&ctx, 12, 5, true));
        maps.push(allocate(&ctx, 96, 64, true));
        maps.push(allocate(&ctx, 1, 1, false));
        let reduced = d.create_bind_group(&g::BindGroupDescriptor {
            label: Some("Screen radiance"),
            layout: &emitters.get_bind_group_layout(0),
            entries: &[
                g::BindGroupEntry {
                    binding: 0,
                    resource: g::BindingResource::TextureView(&maps[12]),
                },
                g::BindGroupEntry {
                    binding: 1,
                    resource: g::BindingResource::Sampler(&sampler),
                },
            ],
        });
        #[cfg(target_family = "wasm")]
        let optics = lens::Optics::new(d, format);
        let memory = memory.pop();
        let validation = validation.pop();
        if memory.await.is_some() || validation.await.is_some() || ctx.device_lost() {
            return None;
        }
        #[cfg(not(target_family = "wasm"))]
        let surface = test;
        #[cfg(target_family = "wasm")]
        let surface = ctx
            .instance
            .create_surface(g::SurfaceTarget::Canvas(canvas.clone()))
            .ok()?;
        Some(Self {
            ctx,
            surface: Some(surface),
            config,
            pipelines,
            #[cfg(target_family = "wasm")]
            materials: specialized.then_some(BrowserMaterials {
                shader,
                layout: native_layout,
                alternate: None,
            }),
            raster,
            #[cfg(not(target_family = "wasm"))]
            room_extent: None,
            #[cfg(target_family = "wasm")]
            optics,
            uniform,
            sampler,
            maps,
            group: None,
            reduce,
            reduced,
            emitters,
            source: None,
            blend: None,
            depth: None,
            #[cfg(target_family = "wasm")]
            readable: None,
            bank: Default::default(),
            submitted: Default::default(),
            mesh: None,
            indices: None,
            bounds: [0; 3],
            mirror_start: 0,
            plan: Default::default(),
            feet: [0.; 4],
            plane: [0.; 5],
            strip: [0.; 4],
            phosphor: [[0.; 4]; 12],
        })
    }

    // Switch with the installed assets, never in the camera or video loop.
    // All pipelines use the same explicit material bind group layout.
    #[cfg(target_family = "wasm")]
    pub(super) fn select_room(&mut self, id: usize) {
        // A validated single-pass pipeline handles every room. Never retry
        // the rejected specialization on a later synchronous room switch.
        let Some(materials) = &mut self.materials else { return };
        let penthouse = id == 5;
        if penthouse != self.pipelines.penthouse_depth.is_some() {
            let alternate = materials.alternate.get_or_insert_with(|| {
                room_pipelines(
                    &self.ctx.device,
                    &materials.shader,
                    &materials.layout,
                    self.config.format,
                    penthouse,
                )
            });
            std::mem::swap(&mut self.pipelines, alternate);
        }
    }

    pub fn geometry(&mut self, m: &geometry::Mesh) {
        self.raster.view = None;
        self.bank = m.bank.clone();
        self.mesh = Some(
            self.ctx
                .device
                .create_buffer_init(&g::util::BufferInitDescriptor {
                    label: Some("Room mesh"),
                    contents: &m.data,
                    usage: g::BufferUsages::VERTEX,
                }),
        );
        let (plan, indices) = m.draw_plan();
        self.plan = plan;
        self.indices = (!indices.is_empty()).then(|| {
            self.ctx
                .device
                .create_buffer_init(&g::util::BufferInitDescriptor {
                    label: Some("Seated mesh indices"),
                    contents: &indices,
                    usage: g::BufferUsages::INDEX,
                })
        });
        self.mirror_start = m.mirror_start;
        self.bounds = [m.split as u32, m.actor as u32, m.count() as u32];
        self.feet = m.feet;
        self.strip = m.strip;
        self.phosphor = m.phosphor;
        self.plane = m.plane;
    }
    pub fn replace(&mut self, unit: usize, img: &image::RgbaImage) {
        self.maps[unit] = image_view(&self.ctx, img);
        self.group = None;
    }
    #[cfg(target_family = "wasm")]
    pub fn can_sample(&mut self, v: &HtmlVideoElement) -> bool {
        let lim = self.ctx.device.limits().max_texture_dimension_2d;
        if v.video_width().max(v.video_height()) > lim || v.ready_state() < 2 {
            return false;
        }
        let src = v.current_src();
        if let Some((key, yes)) = &self.readable
            && *key == src
        {
            return *yes;
        }
        // currentSrc may name a same-origin URL which redirects. Check
        // origin cleanliness on the decoded source once, even for streams
        // without a URL. Never submit unreadable video to the GPU queue.
        let keyed = js_sys::Reflect::get(v.as_ref(), &JsValue::from_str("mediaKeys"))
            .is_ok_and(|k| !k.is_null() && !k.is_undefined());
        let yes = !keyed
            && (src.starts_with("blob:")
                || v.cross_origin().is_some()
                || Self::readable_frame(v).is_some());
        self.readable = Some((src, yes));
        yes
    }
    #[cfg(target_family = "wasm")]
    fn readable_frame(v: &HtmlVideoElement) -> Option<()> {
        let canvas = v
            .owner_document()?
            .create_element("canvas")
            .ok()?
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .ok()?;
        canvas.set_width(1);
        canvas.set_height(1);
        let ctx = canvas
            .get_context("2d")
            .ok()??
            .dyn_into::<web_sys::CanvasRenderingContext2d>()
            .ok()?;
        ctx.draw_image_with_html_video_element_and_dw_and_dh(v, 0., 0., 1., 1.)
            .ok()?;
        ctx.get_image_data(0., 0., 1., 1.).ok().map(|_| ())
    }
    #[cfg(target_family = "wasm")]
    pub fn upload(&mut self, v: &HtmlVideoElement, mix: f32) {
        self.external(
            g::ExternalImageSource::HTMLVideoElement(v.clone()),
            v.video_width(),
            v.video_height(),
            mix,
        );
    }
    #[cfg(target_family = "wasm")]
    pub fn panel(&mut self, c: &HtmlCanvasElement) {
        self.external(
            g::ExternalImageSource::HTMLCanvasElement(c.clone()),
            c.width(),
            c.height(),
            1.,
        );
    }
    #[cfg(target_family = "wasm")]
    fn external(&mut self, source: g::ExternalImageSource, w: u32, h: u32, mix: f32) {
        self.blend = Some(mix);
        if self.maps[4].texture().width() != w || self.maps[4].texture().height() != h {
            self.maps[4] = allocate(&self.ctx, w, h, true);
            self.source = None;
            self.group = None;
        }
        let movie = self.maps[4].texture();
        self.ctx.queue.copy_external_image_to_texture(
            &g::CopyExternalImageSourceInfo {
                source,
                origin: g::Origin2d::ZERO,
                flip_y: false,
            },
            g::CopyExternalImageDestInfo {
                texture: movie,
                mip_level: 0,
                origin: g::Origin3d::ZERO,
                aspect: g::TextureAspect::All,
                color_space: g::PredefinedColorSpace::Srgb,
                premultiplied_alpha: false,
            },
            movie.size(),
        );
    }
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn movie(&mut self, movie: g::Texture, mix: f32) {
        self.maps[4] = movie.create_view(&Default::default());
        self.blend = Some(mix);
        self.source = None;
        self.group = None;
    }

    // Keep expensive immutable resources, never the old presentation layer
    // or a decoded picture. A new Metal layer always gets a fresh surface.
    #[cfg(target_vendor = "apple")]
    pub(super) fn park(&mut self) {
        self.raster.clear();
        self.room_extent = None;
        self.surface = None;
        self.depth = None;
        self.group = None;
        self.source = None;
        self.blend = None;
        self.maps[4] = allocate(&self.ctx, 1, 1, false);
        self.maps[11] = allocate(&self.ctx, 12, 5, true);
        self.maps[12] = allocate(&self.ctx, 96, 64, true);
        self.reduced = self.ctx.device.create_bind_group(&g::BindGroupDescriptor {
            label: Some("Screen radiance"),
            layout: &self.emitters.get_bind_group_layout(0),
            entries: &[
                g::BindGroupEntry {
                    binding: 0,
                    resource: g::BindingResource::TextureView(&self.maps[12]),
                },
                g::BindGroupEntry {
                    binding: 1,
                    resource: g::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
    }

    #[cfg(target_vendor = "apple")]
    pub(super) fn attach(&mut self, surface: g::Surface<'static>) -> bool {
        if !surface
            .get_capabilities(&self.ctx.adapter)
            .formats
            .contains(&self.config.format)
        {
            return false;
        }
        self.surface = Some(surface);
        true
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn room_extent(&mut self, extent: [u32; 2]) {
        self.room_extent = Some(extent);
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn pending(&self) -> bool {
        self.submitted.load(std::sync::atomic::Ordering::Relaxed) != 0
    }

    pub fn busy(&self) -> bool {
        let pending = self.submitted.load(std::sync::atomic::Ordering::Relaxed);
        pending >= 2
    }
    pub fn draw(
        &mut self,
        s: &Scene,
        [w, h]: [u32; 2],
        camera: &camera::Camera,
        picture: bool,
        moving: bool,
        people: &[Option<[f32; 3]>; party::COUNT],
    ) -> bool {
        let Some(surface) = self.surface.as_ref() else {
            return false;
        };
        let d = &self.ctx.device;
        let q = &self.ctx.queue;
        if self.depth.is_none() || self.config.width != w || self.config.height != h {
            s.controls_changed.set(true);
            self.raster.view = None;
            self.config.width = w;
            self.config.height = h;
            // Metal mutates the backing UIView's layer on configuration.
            // Only hop queues on initial attach, resize or surface recovery.
            // Shader preparation, decoding and all ordinary draws stay off main.
            let config = &self.config;
            #[cfg(target_vendor = "apple")]
            if objc2::MainThreadMarker::new().is_some() {
                surface.configure(d, config);
            } else {
                dispatch2::DispatchQueue::main().exec_sync(|| surface.configure(d, config));
            }
            #[cfg(not(target_vendor = "apple"))]
            surface.configure(d, config);
            self.depth = None;
        }
        let frame = match surface.get_current_texture() {
            g::CurrentSurfaceTexture::Success(f) | g::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                self.depth = None;
                return false;
            }
        };
        let color = frame.texture.create_view(&Default::default());
        let depth = self.depth.get_or_insert_with(|| depth(d, &frame.texture));
        #[cfg(not(target_family = "wasm"))]
        let separate_movie = self.room_extent.is_some();
        #[cfg(not(target_family = "wasm"))]
        let bake = separate_movie
            && !moving
            && s.shutdown() == 0.
            && !s.theater()
            && picture
            && people.iter().all(Option::is_none)
            && (s.frame.light >= 0. || s.frame.time - s.start >= 2.2 || s.reduced());
        #[cfg(not(target_family = "wasm"))]
        if let Some(extent) = self.room_extent {
            self.raster
                .prepare(d, &self.sampler, extent, &self.maps[11], bake);
        }
        // A seated Den has the same fixed surfaces as the native player.
        // Reuse its two lighting references instead of running every room
        // material for every decoded frame. Keep the movie and its aperture
        // at the drawable's complete resolution. Moving or animated scenes
        // continue through the ordinary renderer.
        #[cfg(target_family = "wasm")]
        let bake = s.room_id() == 0
            && !moving
            && picture
            && w as u64 * h as u64 <= 4_200_000
            && s.shutdown() == 0.
            && !s.remote.browse.get()
            && !s.root.has_attribute("data-composite")
            && !s.root.has_attribute("data-display-only")
            && people.iter().all(Option::is_none)
            && s.rendered_bulbs.get() == s.bulbs.borrow()[0]
            && (s.faded.get() == 0. || s.faded.get() == s.lamp.get()[3]);
        #[cfg(target_family = "wasm")]
        let separate_movie = bake;
        #[cfg(target_family = "wasm")]
        if bake {
            self.raster.prepare(d, &self.sampler, [w, h], &self.maps[11], true);
        } else if self.raster.color.is_some() {
            self.raster.clear();
        }
        let room_color = &color;
        let room_depth = &*depth;
        let (room_color, room_depth) = if separate_movie {
            (
                self.raster.color.as_ref().unwrap(),
                self.raster.depth.as_ref().unwrap(),
            )
        } else {
            (room_color, room_depth)
        };
        let bind = |light: Option<&g::TextureView>| {
            let mut entries = vec![
                g::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                g::BindGroupEntry {
                    binding: 1,
                    resource: g::BindingResource::Sampler(&self.sampler),
                },
            ];
            for (i, view) in self.maps.iter().enumerate() {
                // Unit 6 was the fixed-view lightmap. Keep the later texture slots stable.
                if i == 6 {
                    continue;
                }
                entries.push(g::BindGroupEntry {
                    binding: i as u32 + 2,
                    resource: g::BindingResource::TextureView(match i {
                        11 | 12 => light.unwrap_or(view),
                        _ => view,
                    }),
                });
            }
            d.create_bind_group(&g::BindGroupDescriptor {
                label: None,
                layout: &self.pipelines.color.get_bind_group_layout(0),
                entries: &entries,
            })
        };
        let group = self.group.get_or_insert_with(|| bind(None));
        let mut values = [0f32; UNIFORM_BYTES / 4 - 4];
        values[80..84].copy_from_slice(&self.plane[..4]);
        values[84..88].copy_from_slice(&self.strip);
        values[88..136].copy_from_slice(self.phosphor.as_flattened());
        let sky = s.sky_uniforms();
        values[76..80].copy_from_slice(&sky[..4]);
        values[136..BASE_WORDS - 4].copy_from_slice(&sky[4..]);
        let bulbs = self
            .bank
            .palette(s.lighting(), &s.rendered_bulbs.get());
        let (lights, receiver) = values[BASE_WORDS - 4..].split_at_mut(bulbs.as_flattened().len());
        lights.copy_from_slice(bulbs.as_flattened());
        receiver[..4].copy_from_slice(&s.instruments());
        receiver[4..8].copy_from_slice(
            &geometry::Receiver::for_room(s.room_id()).map_or([0.; 4], |r| r.pose()),
        );
        receiver[8..12].copy_from_slice(&s.transport_state());
        let (lamps, power) =
            geometry::fixtures::specular(s.room_id(), s.lighting(), &s.rendered_bulbs.get());
        let (discs, flux) = receiver[12..].split_at_mut(4 * geometry::fixtures::GLOSS_LIGHTS);
        discs.copy_from_slice(lamps.as_flattened());
        let (flux, pendant) = flux.split_at_mut(power.as_flattened().len());
        flux.copy_from_slice(power.as_flattened());
        if s.room_id() == 0 {
            pendant.copy_from_slice(&self.bank.pendant_shares());
        }
        values[..16].copy_from_slice(&camera.projection);
        values[16..32].copy_from_slice(&camera.view);
        values[32..35].copy_from_slice(&camera.eye);
        if !s.theater() {
            values[35] = s.spin.get();
        }
        values[36..40].copy_from_slice(&s.lighting());
        let mount = if s.theater() {
            s.show_cues()
        } else {
            self.feet
        };
        values[40..44].copy_from_slice(&mount);
        #[cfg(not(target_family = "wasm"))]
        let composite = false;
        #[cfg(target_family = "wasm")]
        let composite = s.root.has_attribute("data-composite");
        values[44..48].copy_from_slice(&[
            5. + s.room_id() as f32,
            f32::from(picture && s.shutdown() < 1.),
            f32::from(composite && s.shutdown() < 1.),
            f32::from(s.backlight()),
        ]);
        values[48..52].copy_from_slice(&[
            f32::from(s.curve.get()),
            f32::from(s.lines.get()),
            f32::from(s.theater()),
            s.meter(),
        ]);
        for (i, p) in people.iter().enumerate() {
            if let Some([x, z, yaw]) = *p
                && (values[32] - x).hypot(values[34] - z) >= 0.31
            {
                values[52 + 4 * i..56 + 4 * i].copy_from_slice(&[x, z, yaw, 1.]);
            }
        }
        values[72..76].copy_from_slice(&camera::aperture(self.plane, s.room_id()));
        let mut bytes = [0u8; UNIFORM_BYTES];
        let [u, v] = s.raster_scale();
        for (slot, v) in bytes
            .chunks_exact_mut(4)
            .zip([u, v, s.shutdown(), 0.].into_iter().chain(values))
        {
            slot.copy_from_slice(&v.to_le_bytes());
        }
        q.write_buffer(&self.uniform, 0, &bytes);
        let mut encoder = d.create_command_encoder(&Default::default());
        if let Some(mix) = self.blend.take() {
            let source = self.source.get_or_insert_with(|| {
                d.create_bind_group(&g::BindGroupDescriptor {
                    label: None,
                    layout: &self.reduce.get_bind_group_layout(0),
                    entries: &[
                        g::BindGroupEntry {
                            binding: 0,
                            resource: g::BindingResource::TextureView(&self.maps[4]),
                        },
                        g::BindGroupEntry {
                            binding: 2,
                            resource: self.uniform.as_entire_binding(),
                        },
                    ],
                })
            });
            {
                let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                    label: Some("Integrate displayed pixels"),
                    color_attachments: &[Some(g::RenderPassColorAttachment {
                        view: &self.maps[12],
                        resolve_target: None,
                        depth_slice: None,
                        ops: g::Operations {
                            load: g::LoadOp::Clear(g::Color::BLACK),
                            store: g::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&self.reduce);
                pass.set_bind_group(0, &*source, &[]);
                pass.draw(0..3, 0..1);
            }
            let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                label: Some("Integrate video light"),
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: &self.maps[11],
                    resolve_target: None,
                    depth_slice: None,
                    ops: g::Operations {
                        load: g::LoadOp::Load,
                        store: g::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.emitters);
            pass.set_bind_group(0, &self.reduced, &[]);
            let a = mix as f64;
            pass.set_blend_constant(g::Color {
                r: a,
                g: a,
                b: a,
                a,
            });
            pass.draw(0..3, 0..1);
        }
        let Some(mesh) = &self.mesh else { return false };
        let draw_room = |encoder: &mut g::CommandEncoder,
                         room_color: &g::TextureView,
                         materials: &g::BindGroup| {
            let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                label: Some("Room and screen"),
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: room_color,
                    resolve_target: None,
                    depth_slice: None,
                    ops: g::Operations {
                        load: g::LoadOp::Clear(g::Color::BLACK),
                        store: g::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment {
                    view: room_depth,
                    depth_ops: Some(g::Operations {
                        load: g::LoadOp::Clear(1.),
                        store: g::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, materials, &[]);
            pass.set_vertex_buffer(0, mesh.slice(..));
            let [split, actor, count] = self.bounds;
            let reflect = self.mirror_start != 0
                && self
                    .indices
                    .as_ref()
                    .is_some_and(|b| b.size() > u64::from(self.mirror_start) * 4)
                && (s.room_id() == 5
                    || camera::sees_mirror(&camera.projection, &camera.view, camera.eye));
            if let Some(indices) = &self.indices {
                let format = if self.mirror_start != 0 {
                    g::IndexFormat::Uint32
                } else {
                    g::IndexFormat::Uint16
                };
                pass.set_index_buffer(indices.slice(..), format);
                let mut draw_main = |pipeline: &g::RenderPipeline| {
                    pass.set_pipeline(pipeline);
                    pass.draw(split..actor, 1..2);
                    self.plan.visible(
                        false,
                        moving,
                        &camera.projection,
                        &camera.view,
                        camera.eye,
                        |range| pass.draw_indexed(range, 0, 0..1),
                    );
                };
                // Populate the same depth attachment before expensive shading.
                // Keep LessEqual and the original order for coplanar surfaces.
                #[cfg(target_family = "wasm")]
                if let Some(depth) = &self.pipelines.penthouse_depth {
                    draw_main(depth);
                }
                draw_main(&self.pipelines.color);
                if reflect {
                    self.plan.visible(
                        true,
                        moving,
                        &camera.projection,
                        &camera.view,
                        camera.eye,
                        |range| pass.draw_indexed(range, 0, 8..9),
                    );
                }
            } else {
                pass.set_pipeline(&self.pipelines.color);
                pass.draw(split..actor, 1..2);
                pass.draw(0..split, 0..1);
            }
            for i in 0..party::COUNT {
                let instance = i as u32 + 2;
                if values[55 + 4 * i] > 0. {
                    pass.draw(actor..count, instance..instance + 1);
                    if reflect && s.room_id() == 0 {
                        pass.draw(actor..count, instance + 8..instance + 9);
                    }
                }
            }
        };
        let refresh_aperture = if bake {
            // A pair of room-light references is enough for every video frame
            // from the same seat. A lighting change only invalidates those
            // references. A new viewpoint or geometry also changes occlusion.
            let view = native_raster::View {
                pose: values[0..36].try_into().unwrap(),
                controls: values[36..52].try_into().unwrap(),
                // The requested setting stays constant throughout a fade.
                lamps: s.rendered_bulbs.get(),
                #[cfg(not(target_family = "wasm"))]
                flags: s.frame.flags,
                #[cfg(target_family = "wasm")]
                flags: 0,
                #[cfg(not(target_family = "wasm"))]
                minute: (s.frame.utc / 60.) as i64,
                #[cfg(target_family = "wasm")]
                minute: (js_sys::Date::now() / 60_000.) as i64,
            };
            if self.raster.view.as_ref() == Some(&view) {
                false
            } else {
                draw_room(
                    &mut encoder,
                    room_color,
                    &bind(Some(&self.raster.dark_source)),
                );
                draw_room(
                    &mut encoder,
                    self.raster.white.as_ref().unwrap(),
                    &bind(Some(&self.raster.bright_source)),
                );
                let moved = self
                    .raster
                    .view
                    .as_ref()
                    .is_none_or(|old| !old.same_aperture(&view));
                self.raster.view = Some(view);
                moved
            }
        } else {
            self.raster.view = None;
            draw_room(&mut encoder, room_color, group);
            true
        };
        if separate_movie {
            self.raster.resolve(&mut encoder, &color);
            let size = frame.texture.size();
            let aperture = &mut self.raster.aperture;
            let resized = aperture.as_ref().is_none_or(|a| a.size() != size);
            if resized {
                *aperture = Some(native_raster::Aperture::new(d, &self.raster.picture, size));
            }
            let aperture = aperture.as_ref().unwrap();
            let [split, actor, _] = self.bounds;
            if refresh_aperture || resized {
                let mut pass = aperture.pass(&mut encoder);
                pass.set_bind_group(0, &*group, &[]);
                pass.set_vertex_buffer(0, mesh.slice(..));
                pass.set_pipeline(&self.raster.silhouette);
                // The tube extends under the wooden lip. Without the receiver
                // in this pass, that hidden glass paints over the bezel.
                pass.draw(split..actor, 1..2);
                if let Some(indices) = &self.indices {
                    pass.set_index_buffer(
                        indices.slice(..),
                        if self.mirror_start != 0 {
                            g::IndexFormat::Uint32
                        } else {
                            g::IndexFormat::Uint16
                        },
                    );
                    self.plan.visible(
                        false,
                        moving,
                        &camera.projection,
                        &camera.view,
                        camera.eye,
                        |range| pass.draw_indexed(range, 0, 0..1),
                    );
                } else {
                    pass.draw(0..split, 0..1);
                }
            }
            let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                label: Some("Native full-resolution movie"),
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: &color,
                    resolve_target: None,
                    depth_slice: None,
                    ops: g::Operations {
                        load: g::LoadOp::Load,
                        store: g::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &*group, &[]);
            pass.set_vertex_buffer(0, mesh.slice(..));
            pass.set_pipeline(&self.raster.picture);
            pass.set_bind_group(1, &aperture.group, &[]);
            pass.draw(split..actor, 1..2);
        }
        #[cfg(target_family = "wasm")]
        self.optics
            .composite(s, d, &self.sampler, &frame.texture, &color, &mut encoder);
        q.submit([encoder.finish()]);
        {
            use std::sync::atomic::Ordering;
            let pending = self.submitted.clone();
            pending.fetch_add(1, Ordering::Relaxed);
            q.on_submitted_work_done(move || {
                pending.fetch_sub(1, Ordering::Relaxed);
            });
        }
        frame.present();
        true
    }
}
