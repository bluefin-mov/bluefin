//! The room owns a transient presentation surface, sharing GPUI's validated
//! adapter, device and queue. No second adapter request or CPU video staging.
use super::*;
use crate::turntable::{depth, texture};
use g::util::DeviceExt;
use gpui_wgpu::{WgpuContext, overlay, wgpu as g};

pub struct Pass {
    ctx: WgpuContext,
    surface: g::Surface<'static>,
    config: g::SurfaceConfiguration,
    pipeline: g::RenderPipeline,
    panes: g::RenderPipeline,
    pane_uniform: g::BindGroup,
    uniform: g::Buffer,
    sampler: g::Sampler,
    maps: Vec<g::TextureView>,
    group: Option<g::BindGroup>,
    emitters: g::RenderPipeline,
    source: Option<g::BindGroup>,
    blend: Option<f32>,
    depth: Option<g::TextureView>,
    mesh: Option<g::Buffer>,
    indices: Option<g::Buffer>,
    bounds: [u32; 3],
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
    pub async fn new(
        canvas: &HtmlCanvasElement,
        source: &[u8],
        tv: &[u8],
        album: Option<&RenderImage>,
    ) -> Option<Self> {
        let ctx = overlay::shared()?;
        let kit = geometry::Kit::read(source)?;
        let d = &ctx.device;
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
        let cap = test.get_capabilities(&ctx.adapter);
        let format = cap.formats.into_iter().find(|t| {
            matches!(
                t,
                g::TextureFormat::Rgba8Unorm | g::TextureFormat::Bgra8Unorm
            )
        })?;
        let mut config = test.get_default_config(&ctx.adapter, 1, 1)?;
        config.format = format;
        config.alpha_mode = g::CompositeAlphaMode::PreMultiplied;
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
                attributes:&g::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32,4=>Float32x3,5=>Unorm8x4,6=>Unorm8x4,7=>Unorm8x4]}]},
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
        let emitters = d.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some("Sample room lights"),
            layout: None,
            vertex: g::VertexState {
                module: &integrator,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(g::FragmentState {
                module: &integrator,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(g::ColorTargetState {
                    format: g::TextureFormat::Rgba8Unorm,
                    blend: Some(g::BlendState {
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
        });
        let uniform = d.create_buffer(&g::BufferDescriptor {
            label: None,
            size: UNIFORM_BYTES as u64,
            usage: g::BufferUsages::UNIFORM | g::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Blend only the cut glass, after the opaque room has established
        // depth. The decoder aperture must retain its independent alpha.
        let panes = d.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some("Leaded glass"),
            layout: None,
            vertex: g::VertexState {
                module: &shader,
                entry_point: Some("leaded"),
                compilation_options: Default::default(),
                buffers: &[g::VertexBufferLayout {
                    array_stride: geometry::STRIDE as u64,
                    step_mode: g::VertexStepMode::Vertex,
                    attributes: &g::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2],
                }],
            },
            fragment: Some(g::FragmentState {
                module: &shader,
                entry_point: Some("stainedGlass"),
                compilation_options: Default::default(),
                targets: &[Some(g::ColorTargetState {
                    format,
                    blend: Some(g::BlendState::ALPHA_BLENDING),
                    write_mask: g::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
            depth_stencil: Some(g::DepthStencilState {
                format: g::TextureFormat::Depth24Plus,
                depth_write_enabled: Some(false),
                depth_compare: Some(g::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
        });
        let pane_uniform = d.create_bind_group(&g::BindGroupDescriptor {
            label: None,
            layout: &panes.get_bind_group_layout(0),
            entries: &[g::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let sampler = d.create_sampler(&g::SamplerDescriptor {
            min_filter: g::FilterMode::Linear,
            mag_filter: g::FilterMode::Linear,
            ..Default::default()
        });
        let mut maps = Vec::with_capacity(12);
        for unit in 0..11 {
            let img = render::pixels(unit, &kit, tv, album).ok()?;
            maps.push(image_view(&ctx, &img));
        }
        maps.push(allocate(&ctx, 12, 5, true));
        let memory = memory.pop();
        let validation = validation.pop();
        if memory.await.is_some() || validation.await.is_some() || ctx.device_lost() {
            return None;
        }
        let surface = ctx
            .instance
            .create_surface(g::SurfaceTarget::Canvas(canvas.clone()))
            .ok()?;
        Some(Self {
            ctx,
            surface,
            config,
            pipeline,
            panes,
            pane_uniform,
            uniform,
            sampler,
            maps,
            group: None,
            emitters,
            source: None,
            blend: None,
            depth: None,
            mesh: None,
            indices: None,
            bounds: [0; 3],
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
    pub fn can_sample(&self, v: &HtmlVideoElement) -> bool {
        let lim = self.ctx.device.limits().max_texture_dimension_2d;
        (v.current_src().starts_with("blob:") || v.cross_origin().is_some())
            && v.video_width().max(v.video_height()) <= lim
    }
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
    pub fn draw(
        &mut self,
        s: &Scene,
        [w, h]: [u32; 2],
        camera: &camera::Camera,
        picture: bool,
        people: &[Option<[f32; 3]>; party::COUNT],
    ) {
        let d = &self.ctx.device;
        let q = &self.ctx.queue;
        if self.depth.is_none() || self.config.width != w || self.config.height != h {
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(d, &self.config);
            self.depth = None;
        }
        let frame = match self.surface.get_current_texture() {
            g::CurrentSurfaceTexture::Success(f) | g::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                self.depth = None;
                return;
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
        values[72..76].copy_from_slice(&render::aperture(self.plane, s));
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
                    layout: &self.emitters.get_bind_group_layout(0),
                    entries: &[
                        g::BindGroupEntry {
                            binding: 0,
                            resource: g::BindingResource::TextureView(&self.maps[4]),
                        },
                        g::BindGroupEntry {
                            binding: 1,
                            resource: g::BindingResource::Sampler(&self.sampler),
                        },
                        g::BindGroupEntry {
                            binding: 2,
                            resource: self.uniform.as_entire_binding(),
                        },
                    ],
                })
            });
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
            pass.set_bind_group(0, &*source, &[]);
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
            let Some(mesh) = &self.mesh else { return };
            pass.set_vertex_buffer(0, mesh.slice(..));
            let [split, actor, count] = self.bounds;
            pass.draw(split..actor, 1..2);
            let mut glass = 0..0;
            if let Some(indices) = &self.indices {
                pass.set_index_buffer(indices.slice(..), g::IndexFormat::Uint16);
                let end = (indices.size() / 2) as u32;
                let split = if s.room_id() == 0 {
                    end - geometry::SHADE_INDICES
                } else {
                    end
                };
                pass.draw_indexed(0..split, 0, 0..1);
                glass = split..end;
            } else {
                pass.draw(0..split, 0..1);
            }
            for i in 0..party::COUNT {
                let instance = i as u32 + 2;
                if values[55 + 4 * i] > 0. {
                    pass.draw(actor..count, instance..instance + 1);
                }
            }
            if !glass.is_empty() {
                pass.set_pipeline(&self.panes);
                pass.set_bind_group(0, &self.pane_uniform, &[]);
                pass.draw_indexed(glass, 0, 0..1);
            }
        }
        q.submit([encoder.finish()]);
        frame.present();
    }
}
