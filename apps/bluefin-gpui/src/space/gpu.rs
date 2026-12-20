//! The room owns a transient presentation surface, sharing GPUI's validated
//! adapter, device and queue. No second adapter request or CPU video staging.
use super::*;
#[cfg(not(target_family = "wasm"))]
use super::{WgpuContext, g};
use crate::turntable::{depth, texture};
use g::util::DeviceExt;
#[cfg(target_family = "wasm")]
use gpui_wgpu::{WgpuContext, overlay, wgpu as g};

pub struct Pass {
    ctx: WgpuContext,
    surface: g::Surface<'static>,
    config: g::SurfaceConfiguration,
    pipeline: g::RenderPipeline,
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
    mesh: Option<g::Buffer>,
    indices: Option<g::Buffer>,
    bounds: [u32; 3],
    mirror_start: u32,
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
const UNIFORM_BYTES: usize = (136 + geometry::sky::WORDS) * 4;
impl Pass {
    #[cfg(target_family = "wasm")]
    pub async fn new(
        canvas: &HtmlCanvasElement,
        source: &[u8],
        tv: &[u8],
        album: Option<&RenderImage>,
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
        Self::build(ctx, test, &kit, tv, canvas, album).await
    }

    pub(super) async fn build(
        ctx: WgpuContext,
        test: g::Surface<'static>,
        kit: &geometry::Kit<'_>,
        tv: &[u8],
        #[cfg(target_family = "wasm")] canvas: &HtmlCanvasElement,
        #[cfg(target_family = "wasm")] album: Option<&RenderImage>,
    ) -> Option<Self> {
        let d = &ctx.device;
        let cap = test.get_capabilities(&ctx.adapter);
        let format = cap.formats.into_iter().find(|t| {
            matches!(
                t,
                g::TextureFormat::Rgba8Unorm | g::TextureFormat::Bgra8Unorm
            )
        })?;
        let mut config = test.get_default_config(&ctx.adapter, 1, 1)?;
        config.format = format;
        #[cfg(target_family = "wasm")]
        {
            config.usage |= g::TextureUsages::COPY_SRC;
            config.alpha_mode = g::CompositeAlphaMode::PreMultiplied;
        }
        let validation = d.push_error_scope(g::ErrorFilter::Validation);
        let memory = d.push_error_scope(g::ErrorFilter::OutOfMemory);
        let shader = d.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("Listening room"),
            source: g::ShaderSource::Wgsl(include_str!("interior.wgsl").into()),
        });
        let pipeline=d.create_render_pipeline(&g::RenderPipelineDescriptor{
            label:Some("Listening room"),layout:None,
            vertex:g::VertexState{module:&shader,entry_point:Some("vs"),compilation_options:Default::default(),
            buffers:&[g::VertexBufferLayout{array_stride:geometry::STRIDE as u64,step_mode:g::VertexStepMode::Vertex,
                attributes:&g::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32,4=>Float32x3,5=>Unorm8x4,6=>Unorm8x4,7=>Unorm8x4,8=>Unorm8x4]}]},
            fragment:Some(g::FragmentState{module:&shader,entry_point:Some("fs"),compilation_options:Default::default(),
                targets:&[Some(g::ColorTargetState{format,blend:None,write_mask:g::ColorWrites::ALL})]}),
            primitive:Default::default(),multisample:Default::default(),multiview_mask:None,cache:None,
            depth_stencil:Some(g::DepthStencilState{format:g::TextureFormat::Depth24Plus,depth_write_enabled:Some(true),
                depth_compare:Some(g::CompareFunction::LessEqual),stencil:Default::default(),bias:Default::default()}),
        });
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
                    compilation_options: Default::default(),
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
        let mut maps = Vec::with_capacity(13);
        for unit in 0..11 {
            #[cfg(target_family = "wasm")]
            let img = render::pixels(unit, kit, tv, album).ok()?;
            #[cfg(not(target_family = "wasm"))]
            let img = pixels(unit, kit, tv)?;
            maps.push(image_view(&ctx, &img));
        }
        maps.push(allocate(&ctx, 12, 5, true));
        maps.push(allocate(&ctx, 96, 64, true));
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
            surface,
            config,
            pipeline,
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
            mesh: None,
            indices: None,
            bounds: [0; 3],
            mirror_start: 0,
            feet: [0.; 4],
            plane: [0.; 5],
            strip: [0.; 4],
            phosphor: [[0.; 4]; 12],
        })
    }
    pub fn geometry(&mut self, m: &geometry::Mesh) {
        self.mesh = Some(
            self.ctx
                .device
                .create_buffer_init(&g::util::BufferInitDescriptor {
                    label: Some("Room mesh"),
                    contents: &m.data,
                    usage: g::BufferUsages::VERTEX,
                }),
        );
        self.indices = (!m.indices.is_empty()).then(|| {
            self.ctx
                .device
                .create_buffer_init(&g::util::BufferInitDescriptor {
                    label: Some("Seated mesh indices"),
                    contents: &m.indices,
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
    pub fn can_sample(&self, v: &HtmlVideoElement) -> bool {
        let lim = self.ctx.device.limits().max_texture_dimension_2d;
        (v.current_src().starts_with("blob:") || v.cross_origin().is_some())
            && v.video_width().max(v.video_height()) <= lim
    }
    #[cfg(target_family = "wasm")]
    pub fn upload(&mut self, v: &HtmlVideoElement, mix: f32) {
        self.blend = Some(mix);
        let (w, h) = (v.video_width(), v.video_height());
        if self.maps[4].texture().width() != w || self.maps[4].texture().height() != h {
            self.maps[4] = allocate(&self.ctx, w, h, true);
            self.source = None;
            self.group = None;
        }
        let movie = self.maps[4].texture();
        self.ctx.queue.copy_external_image_to_texture(
            &g::CopyExternalImageSourceInfo {
                source: g::ExternalImageSource::HTMLVideoElement(v.clone()),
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

    pub fn draw(
        &mut self,
        s: &Scene,
        [w, h]: [u32; 2],
        camera: &camera::Camera,
        picture: bool,
        people: &[Option<[f32; 3]>; party::COUNT],
    ) -> bool {
        let d = &self.ctx.device;
        let q = &self.ctx.queue;
        if self.depth.is_none() || self.config.width != w || self.config.height != h {
            s.controls_changed.set(true);
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(d, &self.config);
            self.depth = None;
        }
        let frame = match self.surface.get_current_texture() {
            g::CurrentSurfaceTexture::Success(f) | g::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                self.depth = None;
                return false;
            }
        };
        let color = frame.texture.create_view(&Default::default());
        let depth = self.depth.get_or_insert_with(|| depth(d, &frame.texture));
        let group = self.group.get_or_insert_with(|| {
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
                entries.push(g::BindGroupEntry {
                    binding: i as u32 + 2,
                    resource: g::BindingResource::TextureView(view),
                });
            }
            d.create_bind_group(&g::BindGroupDescriptor {
                label: None,
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &entries,
            })
        });
        let mut values = [0f32; UNIFORM_BYTES / 4 - 4];
        values[80..84].copy_from_slice(&self.plane[..4]);
        values[84..88].copy_from_slice(&self.strip);
        values[88..136].copy_from_slice(self.phosphor.as_flattened());
        let sky = s.sky_uniforms();
        values[76..80].copy_from_slice(&sky[..4]);
        values[136..].copy_from_slice(&sky[4..]);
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
            f32::from(picture),
            f32::from(composite),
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
            .zip([u, v, 0., 0.].into_iter().chain(values))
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
        {
            let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                label: Some("Room and screen"),
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: &color,
                    resolve_target: None,
                    depth_slice: None,
                    ops: g::Operations {
                        load: g::LoadOp::Clear(g::Color::BLACK),
                        store: g::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(g::Operations {
                        load: g::LoadOp::Clear(1.),
                        store: g::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &*group, &[]);
            let Some(mesh) = &self.mesh else { return false };
            pass.set_vertex_buffer(0, mesh.slice(..));
            let [split, actor, count] = self.bounds;
            pass.draw(split..actor, 1..2);
            let reflect = self.mirror_start != 0
                && self
                    .indices
                    .as_ref()
                    .is_some_and(|b| b.size() > u64::from(self.mirror_start) * 4)
                && camera::sees_mirror(&camera.projection, &camera.view, camera.eye);
            if let Some(indices) = &self.indices {
                if self.mirror_start != 0 {
                    pass.set_index_buffer(indices.slice(..), g::IndexFormat::Uint32);
                    pass.draw_indexed(0..self.mirror_start, 0, 0..1);
                    if reflect {
                        pass.draw_indexed(self.mirror_start..(indices.size() / 4) as u32, 0, 8..9);
                    }
                } else {
                    pass.set_index_buffer(indices.slice(..), g::IndexFormat::Uint16);
                    pass.draw_indexed(0..(indices.size() / 2) as u32, 0, 0..1);
                }
            } else {
                pass.draw(0..split, 0..1);
            }
            for i in 0..party::COUNT {
                let instance = i as u32 + 2;
                if values[55 + 4 * i] > 0. {
                    pass.draw(actor..count, instance..instance + 1);
                    if reflect {
                        pass.draw(actor..count, instance + 8..instance + 9);
                    }
                }
            }
        }
        #[cfg(target_family = "wasm")]
        self.optics
            .composite(s, d, &self.sampler, &frame.texture, &color, &mut encoder);
        q.submit([encoder.finish()]);
        frame.present();
        true
    }
}
