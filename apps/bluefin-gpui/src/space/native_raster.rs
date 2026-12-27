//! Shade the room independently from the decoded movie's presentation pixels.
//! The movie is redrawn through the real CRT material at drawable resolution.
use super::*;

const RESOLVE: &str = r#"
override EXTENDED:bool=false;
struct Vertex { @builtin(position) p: vec4f, @location(0) uv: vec2f, @location(1) tint: vec3f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> Vertex {
    let p = array(vec2f(-1., -1.), vec2f(3., -1.), vec2f(-1., 3.))[i];
    // The final row of the integration map holds the six emitter cells
    // in square-root encoded linear RGB. Integrate once per vertex.
    var energy=vec3f(0.);
    for(var j=0;j<6;j++) {
        let c=textureLoad(zones, vec2i(j,4),0).rgb;
        energy+=c*c;
    }
    return Vertex(vec4f(p, 0., 1.), p * vec2f(.5, -.5) + .5,energy/6.);
}
@group(0) @binding(0) var room: texture_2d<f32>;
@group(0) @binding(1) var linear: sampler;
@group(0) @binding(2) var lit: texture_2d<f32>;
@group(0) @binding(3) var zones: texture_2d<f32>;
@fragment fn fs(v: Vertex) -> @location(0) vec4f {
    let base=textureSample(room,linear,v.uv).rgb;
    let white=textureSample(lit,linear,v.uv).rgb;
    // Bake the response of each surface to unit screen light. Interpolate
    // energy, not gamma-encoded colors, so black frames add no light.
    let rgb=sqrt(mix(base*base,white*white,v.tint));
    if EXTENDED {
        return vec4f(select(pow((rgb+.055)/1.055,vec3f(2.4)),rgb/12.92,rgb<=vec3f(.04045)),1.);
    }
    return vec4f(rgb,1.);
}
"#;

pub(super) fn output_options(output: g::TextureFormat) -> g::PipelineCompilationOptions<'static> {
    g::PipelineCompilationOptions {
        constants: if output == g::TextureFormat::Rgba16Float {
            &[("EXTENDED", 1.0)]
        } else {
            &[]
        },
        ..Default::default()
    }
}

pub(super) fn layout(d: &g::Device) -> g::PipelineLayout {
    // Explicit layout is shared by both native pipelines. An automatically
    // inferred layout is exclusive to its original pipeline in WebGPU.
    let entries: Vec<_> = (0..16)
        .filter(|&binding| binding != 8)
        .map(|binding| {
            let ty = match binding {
                0 => g::BindingType::Buffer {
                    ty: g::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                1 => g::BindingType::Sampler(g::SamplerBindingType::Filtering),
                _ => g::BindingType::Texture {
                    sample_type: g::TextureSampleType::Float { filterable: true },
                    view_dimension: g::TextureViewDimension::D2,
                    multisampled: false,
                },
            };
            g::BindGroupLayoutEntry {
                binding,
                visibility: g::ShaderStages::VERTEX_FRAGMENT,
                ty,
                count: None,
            }
        })
        .collect();
    let group = d.create_bind_group_layout(&g::BindGroupLayoutDescriptor {
        label: Some("Native room materials"),
        entries: &entries,
    });
    d.create_pipeline_layout(&g::PipelineLayoutDescriptor {
        label: Some("Native room materials"),
        bind_group_layouts: &[Some(&group)],
        immediate_size: 0,
    })
}

// Do not include the movie timestamp, VU meters or sky animation here.
// The screen and its light are sampled from the current decoder image.
#[derive(PartialEq)]
pub(super) struct View {
    pub pose: [f32; 36],
    pub controls: [f32; 16],
    pub lamps: geometry::fixtures::Settings,
    pub flags: u32,
    pub minute: i64,
}

impl View {
    // The first four controls are the house light. Neither it nor the
    // individual lamps move the CRT, the bezel, or any room occluder.
    pub(super) fn same_aperture(&self, next: &Self) -> bool {
        self.pose == next.pose
            && self.controls[4..] == next.controls[4..]
            && self.flags == next.flags
    }
}

// Cache the aperture, including room occluders and the receiver bezel, at
// drawable resolution. Only a camera/scene change needs the four samples.
// The decoder and room lighting still shade once per pixel. The multisample
// attachments stay tile-local on hardware that supports memoryless textures.
pub(super) struct Aperture {
    samples: g::TextureView,
    depth: g::TextureView,
    resolved: g::TextureView,
    pub group: g::BindGroup,
}

impl Aperture {
    pub fn size(&self) -> g::Extent3d {
        self.resolved.texture().size()
    }

    pub fn new(d: &g::Device, picture: &g::RenderPipeline, size: g::Extent3d) -> Self {
        let temporary = |format| {
            d.create_texture(&g::TextureDescriptor {
                label: Some("Temporary TV silhouette"),
                size,
                mip_level_count: 1,
                sample_count: 4,
                dimension: g::TextureDimension::D2,
                format,
                usage: g::TextureUsages::RENDER_ATTACHMENT | g::TextureUsages::TRANSIENT,
                view_formats: &[],
            }).create_view(&Default::default())
        };
        let resolved = texture(
            d, size, g::TextureFormat::R8Unorm,
            g::TextureUsages::RENDER_ATTACHMENT | g::TextureUsages::TEXTURE_BINDING,
        ).create_view(&Default::default());
        let group = d.create_bind_group(&g::BindGroupDescriptor {
            label: Some("TV aperture coverage"),
            layout: &picture.get_bind_group_layout(1),
            entries: &[g::BindGroupEntry {
                binding: 0,
                resource: g::BindingResource::TextureView(&resolved),
            }],
        });
        Self {
            samples: temporary(g::TextureFormat::R8Unorm),
            depth: temporary(g::TextureFormat::Depth24Plus),
            resolved,
            group,
        }
    }

    pub fn pass<'a>(&self, encoder: &'a mut g::CommandEncoder) -> g::RenderPass<'a> {
        encoder.begin_render_pass(&g::RenderPassDescriptor {
            label: Some("TV aperture coverage"),
            color_attachments: &[Some(g::RenderPassColorAttachment {
                view: &self.samples,
                resolve_target: Some(&self.resolved),
                depth_slice: None,
                ops: g::Operations {
                    load: g::LoadOp::Clear(g::Color::BLACK),
                    store: g::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(g::Operations {
                    load: g::LoadOp::Clear(1.),
                    store: g::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        })
    }
}

pub(super) struct Raster {
    pub view: Option<View>,
    pub white: Option<g::TextureView>,
    pub picture: g::RenderPipeline,
    pub dark_source: g::TextureView,
    pub bright_source: g::TextureView,
    pub extent: [u32; 2],
    format: g::TextureFormat,
    pub color: Option<g::TextureView>,
    pub depth: Option<g::TextureView>,
    group: Option<g::BindGroup>,
    copy: g::RenderPipeline,
    pub silhouette: g::RenderPipeline,
    pub aperture: Option<Aperture>,
}
impl Raster {
    pub fn new(
        d: &g::Device,
        q: &g::Queue,
        shader: &g::ShaderModule,
        layout: &g::PipelineLayout,
        format: g::TextureFormat,
        output: g::TextureFormat,
    ) -> Self {
        let coverage = d.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("TV silhouette"),
            source: g::ShaderSource::Wgsl(r#"
                @fragment fn fs(@location(3) @interpolate(flat, either) batch: vec2i) -> @location(0) f32 {
                    return select(0., 1., batch.x == 20 || batch.x == 26);
                }
            "#.into()),
        });
        let silhouette = d.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some("Native room occlusion"), layout: Some(layout),
            vertex: g::VertexState { module: shader, entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[g::VertexBufferLayout { array_stride: geometry::STRIDE as u64, step_mode: g::VertexStepMode::Vertex,
                    attributes: &g::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32,4=>Float32x3,5=>Unorm8x4,6=>Unorm8x4,7=>Unorm8x4,8=>Unorm8x4] }] },
            fragment: Some(g::FragmentState {
                module: &coverage, entry_point: Some("fs"), compilation_options: Default::default(),
                targets: &[Some(g::ColorTargetState {
                    format: g::TextureFormat::R8Unorm, blend: None, write_mask: g::ColorWrites::RED,
                })],
            }),
            primitive: Default::default(), multisample: g::MultisampleState { count: 4, ..Default::default() },
            multiview_mask: None, cache: None,
            depth_stencil: Some(g::DepthStencilState { format: g::TextureFormat::Depth24Plus, depth_write_enabled: Some(true),
                depth_compare: Some(g::CompareFunction::LessEqual), stencil: Default::default(), bias: Default::default() }),
        });
        let blit = d.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("Native room resolve"),
            source: g::ShaderSource::Wgsl(RESOLVE.into()),
        });
        let copy = d.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some("Native room resolve"),
            layout: None,
            vertex: g::VertexState {
                module: &blit,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(g::FragmentState {
                module: &blit,
                entry_point: Some("fs"),
                compilation_options: output_options(output),
                targets: &[Some(g::ColorTargetState {
                    format: output,
                    blend: None,
                    write_mask: g::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sample = |value| {
            let data = [value, value, value, 255];
            d.create_texture_with_data(
                q,
                &g::TextureDescriptor {
                    label: Some("Screen illumination reference"),
                    size: g::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: g::TextureDimension::D2,
                    format: g::TextureFormat::Rgba8Unorm,
                    usage: g::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                g::util::TextureDataOrder::LayerMajor,
                &data,
            )
            .create_view(&Default::default())
        };
        Self {
            view: None,
            white: None,
            dark_source: sample(0),
            bright_source: sample(255),
            picture: native_picture::pipeline(d, &silhouette.get_bind_group_layout(0), output),
            extent: [0; 2],
            format,
            color: None,
            depth: None,
            group: None,
            copy,
            silhouette,
            aperture: None,
        }
    }
    pub fn clear(&mut self) {
        // WebGPU wrappers otherwise wait for JavaScript GC. This runs
        // before this frame's encoder is created. Earlier submissions
        // retain their resources until the GPU completes those commands.
        #[cfg(target_family = "wasm")]
        {
            for view in [&self.color, &self.white, &self.depth].into_iter().flatten() {
                view.texture().destroy();
            }
            if let Some(aperture) = &self.aperture {
                for view in [&aperture.samples, &aperture.depth, &aperture.resolved] {
                    view.texture().destroy();
                }
            }
        }
        self.view = None;
        self.white = None;
        self.color = None;
        self.depth = None;
        self.aperture = None;
        self.group = None;
        self.extent = [0; 2];
    }
    pub fn prepare(
        &mut self,
        d: &g::Device,
        sampler: &g::Sampler,
        extent: [u32; 2],
        zones: &g::TextureView,
        bake: bool,
    ) {
        if self.extent == extent && self.color.is_some() && self.white.is_some() == bake {
            return;
        }
        #[cfg(target_family = "wasm")]
        self.clear();
        self.view = None;
        self.extent = extent;
        self.white = bake.then(|| {
            texture(
                d,
                g::Extent3d {
                    width: extent[0],
                    height: extent[1],
                    depth_or_array_layers: 1,
                },
                self.format,
                g::TextureUsages::RENDER_ATTACHMENT | g::TextureUsages::TEXTURE_BINDING,
            )
            .create_view(&Default::default())
        });
        let color = texture(
            d,
            g::Extent3d {
                width: extent[0],
                height: extent[1],
                depth_or_array_layers: 1,
            },
            self.format,
            g::TextureUsages::RENDER_ATTACHMENT | g::TextureUsages::TEXTURE_BINDING,
        );
        self.depth = Some(depth(d, &color));
        let color = color.create_view(&Default::default());
        self.group = Some(d.create_bind_group(&g::BindGroupDescriptor {
            label: Some("Native room resolve"),
            layout: &self.copy.get_bind_group_layout(0),
            entries: &[
                g::BindGroupEntry {
                    binding: 0,
                    resource: g::BindingResource::TextureView(&color),
                },
                g::BindGroupEntry {
                    binding: 1,
                    resource: g::BindingResource::Sampler(sampler),
                },
                g::BindGroupEntry {
                    binding: 2,
                    resource: g::BindingResource::TextureView(
                        self.white.as_ref().unwrap_or(&color),
                    ),
                },
                g::BindGroupEntry {
                    binding: 3,
                    resource: g::BindingResource::TextureView(zones),
                },
            ],
        }));
        self.color = Some(color);
    }
    pub fn resolve(&self, encoder: &mut g::CommandEncoder, target: &g::TextureView) {
        let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
            label: Some("Native room resolve"),
            color_attachments: &[Some(g::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: g::Operations {
                    load: g::LoadOp::Clear(g::Color::BLACK),
                    store: g::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.copy);
        pass.set_bind_group(0, self.group.as_ref().unwrap(), &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paused_light_fade_relights_the_room_without_rebuilding_the_aperture() {
        let view = |lamps| View {
            pose: [0.; 36],
            controls: [0.; 16],
            lamps,
            flags: 0,
            minute: 0,
        };
        let mut fade = geometry::fixtures::FixtureFades::default();
        let mut target = geometry::fixtures::Settings::default();
        let lit = view(fade.step(0., target).0);
        target[0].dimmed = 100;
        let start = view(fade.step(10., target).0);
        let mid = view(fade.step(510., target).0);
        let end = view(fade.step(1110., target).0);
        assert!(lit == start && start != mid && mid != end);
        assert!(lit.same_aperture(&mid) && mid.same_aperture(&end));
        assert!(end == view(fade.step(2000., target).0));
        let mut moved = end;
        moved.pose[1] = 1.;
        assert!(!mid.same_aperture(&moved));
    }

    fn read_center(d: &g::Device, q: &g::Queue, image: &g::Texture) -> [u8; 4] {
        read_pixel(d, q, image, image.width() / 2)
    }

    fn read_pixel(d: &g::Device, q: &g::Queue, image: &g::Texture, x: u32) -> [u8; 4] {
        let bytes = d.create_buffer(&g::BufferDescriptor {
            label: Some("Native renderer pixel readback"),
            size: 256,
            usage: g::BufferUsages::COPY_DST | g::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = d.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            g::TexelCopyTextureInfo {
                texture: image,
                mip_level: 0,
                origin: g::Origin3d {
                    x,
                    y: image.height() / 2,
                    z: 0,
                },
                aspect: g::TextureAspect::All,
            },
            g::TexelCopyBufferInfo {
                buffer: &bytes,
                layout: g::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: None,
                },
            },
            g::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        q.submit([encoder.finish()]);
        let (send, recv) = std::sync::mpsc::sync_channel(1);
        bytes
            .slice(..)
            .map_async(g::MapMode::Read, move |result| send.send(result).unwrap());
        d.poll(g::PollType::wait_indefinitely()).unwrap();
        recv.recv().unwrap().unwrap();
        let mapped = bytes.slice(..).get_mapped_range();
        let pixel = mapped[..4].try_into().unwrap();
        drop(mapped);
        bytes.unmap();
        pixel
    }

    #[test]
    #[ignore = "requires a graphics adapter; run with --features wgpu/vulkan on Linux"]
    fn native_room_pipelines_validate_on_a_real_device() {
        let instance = g::Instance::new(g::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&g::RequestAdapterOptions {
            force_fallback_adapter: !cfg!(target_vendor = "apple"),
            ..Default::default()
        }))
        .expect("software graphics adapter");
        let (d, q) = pollster::block_on(adapter.request_device(&g::DeviceDescriptor {
            label: Some("Native room validation"),
            ..Default::default()
        }))
        .unwrap();
        for format in [g::TextureFormat::Rgba8Unorm, g::TextureFormat::Rgba16Float] {
            verify_movie(&d, &q, format);
        }
    }

    fn verify_movie(d: &g::Device, q: &g::Queue, format: g::TextureFormat) {
        let errors = d.push_error_scope(g::ErrorFilter::Validation);
        let material_layout = layout(&d);
        let shader = d.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("Actual room shader"),
            source: g::ShaderSource::Wgsl(include_str!("interior.wgsl").into()),
        });
        let mut raster = Raster::new(
            &d,
            &q,
            &shader,
            &material_layout,
            g::TextureFormat::Rgba8Unorm,
            format,
        );
        let pipeline = d.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some("Actual movie pipeline"), layout: Some(&material_layout),
            vertex: g::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(),
                buffers: &[g::VertexBufferLayout { array_stride: geometry::STRIDE as u64, step_mode: g::VertexStepMode::Vertex,
                    attributes: &g::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32,4=>Float32x3,5=>Unorm8x4,6=>Unorm8x4,7=>Unorm8x4,8=>Unorm8x4] }] },
            fragment: Some(g::FragmentState { module: &shader, entry_point: Some("fs"), compilation_options: Default::default(),
                targets: &[Some(g::ColorTargetState { format: g::TextureFormat::Rgba8Unorm, blend: None, write_mask: g::ColorWrites::ALL })] }),
            primitive: Default::default(), multisample: Default::default(), multiview_mask: None, cache: None,
            depth_stencil: Some(g::DepthStencilState { format: g::TextureFormat::Depth24Plus, depth_write_enabled: Some(true),
                depth_compare: Some(g::CompareFunction::LessEqual), stencil: Default::default(), bias: Default::default() }),
        });
        let sampler = d.create_sampler(&g::SamplerDescriptor {
            min_filter: g::FilterMode::Linear,
            mag_filter: g::FilterMode::Linear,
            ..Default::default()
        });
        let zones = texture(
            &d,
            g::Extent3d {
                width: 12,
                height: 5,
                depth_or_array_layers: 1,
            },
            g::TextureFormat::Rgba8Unorm,
            g::TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&Default::default());
        raster.prepare(&d, &sampler, [64, 36], &zones, true);
        let uniform = d.create_buffer(&g::BufferDescriptor {
            label: None,
            size: UNIFORM_BYTES as u64,
            usage: g::BufferUsages::UNIFORM | g::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut parameters = vec![0f32; UNIFORM_BYTES / 4];
        parameters[..2].copy_from_slice(&[1., 1.]);
        for offset in [4, 20] {
            for diagonal in [0, 5, 10, 15] {
                parameters[offset + diagonal] = 1.;
            }
        }
        parameters[14] = 0.1;
        parameters[38] = 1.;
        parameters[48] = 6.;
        parameters[49] = 1.;
        q.write_buffer(
            &uniform,
            0,
            &parameters
                .iter()
                .flat_map(|n| n.to_le_bytes())
                .collect::<Vec<_>>(),
        );
        let view = raster.color.as_ref().unwrap();
        // Linear RGBA16F (4, 2, 1, 1). A hidden SDR clamp would lose both
        // red and green highlight levels even on a floating point surface.
        let movie = d.create_texture_with_data(q, &g::TextureDescriptor {
            label: Some("Highlight test"),
            size: g::Extent3d { width:1, height:1, depth_or_array_layers:1 },
            mip_level_count:1, sample_count:1, dimension:g::TextureDimension::D2,
            format:g::TextureFormat::Rgba16Float, usage:g::TextureUsages::TEXTURE_BINDING,
            view_formats:&[],
        }, g::util::TextureDataOrder::LayerMajor, &[0,68,0,64,0,60,0,60])
            .create_view(&Default::default());
        let entries: Vec<_> = (0..16)
            .filter(|&binding| binding != 8)
            .map(|binding| g::BindGroupEntry {
                binding,
                resource: match binding {
                    0 => uniform.as_entire_binding(),
                    1 => g::BindingResource::Sampler(&sampler),
                    6 if format == g::TextureFormat::Rgba16Float => g::BindingResource::TextureView(&movie),
                    6 => g::BindingResource::TextureView(&raster.bright_source),
                    _ => g::BindingResource::TextureView(view),
                },
            })
            .collect();
        let group = d.create_bind_group(&g::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let vertices = d.create_buffer(&g::BufferDescriptor {
            label: None,
            size: 12 * geometry::STRIDE as u64,
            usage: g::BufferUsages::VERTEX | g::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut movie_vertices = vec![0u8; 6 * geometry::STRIDE];
        for (vertex, [x, y, u, v]) in movie_vertices.chunks_exact_mut(geometry::STRIDE).zip([
            [-0.7, 0.7, 0., 0.],
            [0.7, 0.7, 1., 0.],
            [0.7, -0.7, 1., 1.],
            [-0.7, 0.7, 0., 0.],
            [0.7, -0.7, 1., 1.],
            [-0.7, -0.7, 0., 1.],
        ]) {
            let values = [x, y - 0.722, 1.59, 0., 0., 1., u, v, 20.];
            for (bytes, value) in vertex.chunks_exact_mut(4).zip(values) {
                bytes.copy_from_slice(&f32::to_le_bytes(value));
            }
        }
        // Place the near edge of an opaque bezel halfway through pixel 80.
        // Verify the interior, the fractional boundary and hidden glass.
        let mut bezel = movie_vertices.clone();
        for vertex in bezel.chunks_exact_mut(geometry::STRIDE) {
            if f32::from_le_bytes(vertex[..4].try_into().unwrap()) < 0. {
                vertex[..4].copy_from_slice(&(16.5f32 / 64.).to_le_bytes());
            }
            vertex[8..12].copy_from_slice(&1.49f32.to_le_bytes());
            vertex[32..36].copy_from_slice(&1f32.to_le_bytes());
        }
        movie_vertices.extend(bezel);
        q.write_buffer(&vertices, 0, &movie_vertices);
        let target = texture(
            &d,
            g::Extent3d {
                width: 128,
                height: 72,
                depth_or_array_layers: 1,
            },
            format,
            g::TextureUsages::RENDER_ATTACHMENT | g::TextureUsages::COPY_SRC,
        );
        let aperture = Aperture::new(d, &raster.picture, target.size());
        let target = target.create_view(&Default::default());
        let mut encoder = d.create_command_encoder(&Default::default());
        raster.resolve(&mut encoder, &target);
        {
            let mut pass = aperture.pass(&mut encoder);
            pass.set_pipeline(&raster.silhouette);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw(0..12, 1..2);
        }
        {
            let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: &target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: g::Operations {
                        load: g::LoadOp::Load,
                        store: g::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&raster.picture);
            pass.set_bind_group(1, &aperture.group, &[]);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw(0..6, 1..2);
        }
        q.submit([encoder.finish()]);
        d.poll(g::PollType::wait_indefinitely()).unwrap();
        let pixel = read_center(&d, &q, target.texture());
        if format == g::TextureFormat::Rgba16Float {
            let red = u16::from_le_bytes([pixel[0], pixel[1]]);
            let green = u16::from_le_bytes([pixel[2], pixel[3]]);
            assert!((0x4300..=0x4500).contains(&red) && (0x3f00..=0x4100).contains(&green),
                "expected unclipped HDR picture (4, 2), got {red:x}, {green:x}");
        } else {
            assert!(pixel[..3].iter().all(|&channel| channel >= 250),
                "native_picture did not shade the visible white movie: {pixel:?}");
            let edge = read_pixel(d, q, target.texture(), 80)[0];
            let hidden = read_pixel(d, q, target.texture(), 81)[0];
            assert!((120..=136).contains(&edge), "edge coverage {edge}");
            assert_eq!(hidden, 0);
        }
        let error = pollster::block_on(errors.pop());
        assert!(error.is_none(), "{error:?}");
    }

    #[test]
    #[ignore = "requires a graphics adapter; run with --features wgpu/vulkan on Linux"]
    fn native_room_resolve_preserves_ambient_and_tracks_colored_screen_energy() {
        let instance = g::Instance::new(g::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&g::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..Default::default()
        }))
        .expect("software graphics adapter");
        let (d, q) =
            pollster::block_on(adapter.request_device(&g::DeviceDescriptor::default())).unwrap();
        let errors = d.push_error_scope(g::ErrorFilter::Validation);
        let shader = d.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("Actual room shader"),
            source: g::ShaderSource::Wgsl(include_str!("interior.wgsl").into()),
        });
        let mut raster = Raster::new(&d, &q, &shader, &layout(&d), g::TextureFormat::Rgba8Unorm, g::TextureFormat::Rgba8Unorm);
        let sampler = d.create_sampler(&g::SamplerDescriptor {
            min_filter: g::FilterMode::Linear,
            mag_filter: g::FilterMode::Linear,
            ..Default::default()
        });
        let zones = texture(
            &d,
            g::Extent3d {
                width: 12,
                height: 5,
                depth_or_array_layers: 1,
            },
            g::TextureFormat::Rgba8Unorm,
            g::TextureUsages::TEXTURE_BINDING | g::TextureUsages::COPY_DST,
        );
        raster.prepare(
            &d,
            &sampler,
            [8, 8],
            &zones.create_view(&Default::default()),
            true,
        );
        let ambient = [32u8, 64, 96];
        let lit = [160u8, 200, 224];
        let mut encoder = d.create_command_encoder(&Default::default());
        for (view, rgb) in [
            (raster.color.as_ref().unwrap(), ambient),
            (raster.white.as_ref().unwrap(), lit),
        ] {
            let _pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: g::Operations {
                        load: g::LoadOp::Clear(g::Color {
                            r: rgb[0] as f64 / 255.,
                            g: rgb[1] as f64 / 255.,
                            b: rgb[2] as f64 / 255.,
                            a: 1.,
                        }),
                        store: g::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        q.submit([encoder.finish()]);
        let target = texture(
            &d,
            g::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            g::TextureFormat::Rgba8Unorm,
            g::TextureUsages::RENDER_ATTACHMENT | g::TextureUsages::COPY_SRC,
        );
        for (name, cells) in [
            ("black", [[0u8; 3]; 6]),
            ("white", [[255u8; 3]; 6]),
            ("colored", [[255u8, 128, 0]; 6]),
            (
                "mixed",
                [
                    [255, 0, 0],
                    [0, 255, 0],
                    [0, 0, 255],
                    [255, 255, 255],
                    [0, 0, 0],
                    [128, 64, 32],
                ],
            ),
        ] {
            // Other rows and the unused half of the map are deliberately
            // white; only the six designated emitter cells may contribute.
            let mut map = vec![255u8; 12 * 5 * 4];
            for (index, rgb) in cells.iter().enumerate() {
                map[(4 * 12 + index) * 4..(4 * 12 + index) * 4 + 3].copy_from_slice(rgb);
            }
            q.write_texture(
                zones.as_image_copy(),
                &map,
                g::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(48),
                    rows_per_image: None,
                },
                zones.size(),
            );
            let mut encoder = d.create_command_encoder(&Default::default());
            raster.resolve(&mut encoder, &target.create_view(&Default::default()));
            q.submit([encoder.finish()]);
            let pixel = read_center(&d, &q, &target);
            for channel in 0..3 {
                let energy = cells
                    .iter()
                    .map(|rgb| (rgb[channel] as f64 / 255.).powi(2))
                    .sum::<f64>()
                    / 6.;
                let a = ambient[channel] as f64 / 255.;
                let b = lit[channel] as f64 / 255.;
                let expected = ((a * a + (b * b - a * a) * energy).sqrt() * 255.).round() as u8;
                assert!(
                    (pixel[channel] as i16 - expected as i16).abs() <= 1,
                    "{name} channel {channel}: got {pixel:?}, expected {expected}"
                );
            }
            assert_eq!(pixel[3], 255);
            eprintln!("native room {name} resolve pixel {pixel:?}");
        }
        let error = pollster::block_on(errors.pop());
        assert!(error.is_none(), "{error:?}");
    }

    #[test]
    fn native_room_resolve_shader_is_valid() {
        let module = g::naga::front::wgsl::parse_str(RESOLVE)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(RESOLVE)));
        g::naga::valid::Validator::new(
            g::naga::valid::ValidationFlags::all(),
            g::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(RESOLVE)));
    }
}
