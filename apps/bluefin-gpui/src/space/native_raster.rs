//! Shade the room independently from the decoded movie's presentation pixels.
//! The movie is redrawn through the real CRT material at drawable resolution.
use super::*;

const RESOLVE: &str = r#"
struct Vertex { @builtin(position) p: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> Vertex {
    let p = array(vec2f(-1., -1.), vec2f(3., -1.), vec2f(-1., 3.))[i];
    return Vertex(vec4f(p, 0., 1.), p * vec2f(.5, -.5) + .5);
}
@group(0) @binding(0) var room: texture_2d<f32>;
@group(0) @binding(1) var linear: sampler;
@fragment fn fs(v: Vertex) -> @location(0) vec4f { return textureSample(room, linear, v.uv); }
"#;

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

pub(super) struct Raster {
    pub extent: [u32; 2],
    format: g::TextureFormat,
    pub color: Option<g::TextureView>,
    pub depth: Option<g::TextureView>,
    group: Option<g::BindGroup>,
    copy: g::RenderPipeline,
    pub depth_only: g::RenderPipeline,
}
impl Raster {
    pub fn new(
        d: &g::Device,
        shader: &g::ShaderModule,
        layout: &g::PipelineLayout,
        format: g::TextureFormat,
    ) -> Self {
        let depth_only = d.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some("Native room occlusion"), layout: Some(layout),
            vertex: g::VertexState { module: shader, entry_point: Some("vs"), compilation_options: Default::default(),
                buffers: &[g::VertexBufferLayout { array_stride: geometry::STRIDE as u64, step_mode: g::VertexStepMode::Vertex,
                    attributes: &g::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32,4=>Float32x3,5=>Unorm8x4,6=>Unorm8x4,7=>Unorm8x4,8=>Unorm8x4] }] },
            fragment: None, primitive: Default::default(), multisample: Default::default(), multiview_mask: None, cache: None,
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
                compilation_options: Default::default(),
                targets: &[Some(g::ColorTargetState {
                    format,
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
        Self {
            extent: [0; 2],
            format,
            color: None,
            depth: None,
            group: None,
            copy,
            depth_only,
        }
    }
    pub fn clear(&mut self) {
        self.color = None;
        self.depth = None;
        self.group = None;
        self.extent = [0; 2];
    }
    pub fn prepare(&mut self, d: &g::Device, sampler: &g::Sampler, extent: [u32; 2]) {
        if self.extent == extent && self.color.is_some() {
            return;
        }
        self.extent = extent;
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
    #[ignore = "requires a graphics adapter; run with --features wgpu/vulkan on Linux"]
    fn native_room_pipelines_validate_on_a_real_device() {
        let instance = g::Instance::new(g::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&g::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..Default::default()
        }))
        .expect("software graphics adapter");
        let (d, q) = pollster::block_on(adapter.request_device(&g::DeviceDescriptor {
            label: Some("Native room validation"),
            ..Default::default()
        }))
        .unwrap();
        let errors = d.push_error_scope(g::ErrorFilter::Validation);
        let material_layout = layout(&d);
        let shader = d.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("Actual room shader"),
            source: g::ShaderSource::Wgsl(include_str!("interior.wgsl").into()),
        });
        let mut raster = Raster::new(&d, &shader, &material_layout, g::TextureFormat::Rgba8Unorm);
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
        raster.prepare(&d, &sampler, [64, 36]);
        let uniform = d.create_buffer(&g::BufferDescriptor {
            label: None,
            size: UNIFORM_BYTES as u64,
            usage: g::BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        let view = raster.color.as_ref().unwrap();
        let entries: Vec<_> = (0..16)
            .filter(|&binding| binding != 8)
            .map(|binding| g::BindGroupEntry {
                binding,
                resource: match binding {
                    0 => uniform.as_entire_binding(),
                    1 => g::BindingResource::Sampler(&sampler),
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
            size: 6 * geometry::STRIDE as u64,
            usage: g::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });
        let target = texture(
            &d,
            g::Extent3d {
                width: 128,
                height: 72,
                depth_or_array_layers: 1,
            },
            g::TextureFormat::Rgba8Unorm,
            g::TextureUsages::RENDER_ATTACHMENT,
        );
        let target_depth = depth(&d, &target);
        let target = target.create_view(&Default::default());
        let mut encoder = d.create_command_encoder(&Default::default());
        raster.resolve(&mut encoder, &target);
        {
            let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment {
                    view: &target_depth,
                    depth_ops: Some(g::Operations {
                        load: g::LoadOp::Clear(1.),
                        store: g::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&raster.depth_only);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw(0..6, 0..1);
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
                depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment {
                    view: &target_depth,
                    depth_ops: Some(g::Operations {
                        load: g::LoadOp::Load,
                        store: g::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw(0..6, 1..2);
        }
        q.submit([encoder.finish()]);
        d.poll(g::PollType::wait_indefinitely()).unwrap();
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
