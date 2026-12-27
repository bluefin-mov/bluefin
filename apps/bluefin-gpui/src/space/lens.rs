//! Local GPU refraction for the room. Copy all visible groups first, then
//! composite them together in one pass. A hidden dock costs no GPU work.
use super::*;
use gpui_wgpu::wgpu as g;

// Match the reduced texture stride in lens.wgsl.
const BLOCK: u32 = 6;

struct Pane {
    bounds: [u32; 4],
    texture: g::Texture,
    filter_source: g::BindGroup,
    reduced: g::TextureView,
    bind: g::BindGroup,
}

pub(super) struct Optics {
    filter: g::RenderPipeline,
    pipeline: g::RenderPipeline,
    panes: Vec<Pane>,
    dirty: bool,
    density: u32,
    visibility: f32,
    transition: Option<(f64, f32, bool)>,
}

impl Optics {
    pub fn new(device: &g::Device, format: g::TextureFormat) -> Self {
        let module = device.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("Clear control optics"),
            source: g::ShaderSource::Wgsl(include_str!("lens.wgsl").into()),
        });
        let pipeline = |fragment| {
            device.create_render_pipeline(&g::RenderPipelineDescriptor {
                label: Some("Room glass"),
                layout: None,
                vertex: g::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(g::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: g::PrimitiveState {
                    topology: g::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            filter: pipeline("diffuse"),
            pipeline: pipeline("fs"),
            panes: Vec::new(),
            dirty: true,
            density: 256,
            visibility: 0.,
            transition: None,
        }
    }

    fn measure(&mut self, s: &Scene, frame: &g::Texture, device: &g::Device, sampler: &g::Sampler) {
        let base = s.canvas.get_bounding_client_rect();
        if base.width() <= 0. || base.height() <= 0. {
            self.panes.clear();
            self.dirty = true;
            return;
        }
        let sx = f64::from(frame.width()) / base.width();
        let sy = f64::from(frame.height()) / base.height();
        self.density = (sx * 256.).round() as u32;
        let mut count = 0;
        for selector in [
            ".head .group:first-child",
            ".head .outputs",
            // The playback deck is a transparent layout grid. Only sheet
            // mode has a single backdrop. Sampling the grid blurs the movie
            // behind the logo, as well as the gaps between control groups.
            ".deck:not(:has(#room-playback:not([hidden])))",
            ".dialog-frame aside",
        ] {
            let Ok(Some(element)) = s.root.query_selector(selector) else {
                continue;
            };
            let r = element.get_bounding_client_rect();
            let x = ((r.left() - base.left()) * sx).round() as u32;
            let y = ((r.top() - base.top()) * sy).round() as u32;
            let width = ((r.width() * sx).round() as u32).min(frame.width().saturating_sub(x));
            let height = ((r.height() * sy).round() as u32).min(frame.height().saturating_sub(y));
            if width == 0 || height == 0 {
                continue;
            }
            let bounds = [x, y, width, height];
            if self
                .panes
                .get(count)
                .is_none_or(|p| p.bounds[2..] != bounds[2..])
            {
                self.panes.truncate(count);
                let texture = device.create_texture(&g::TextureDescriptor {
                    label: Some("Room control backdrop"),
                    size: g::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: g::TextureDimension::D2,
                    format: frame.format(),
                    usage: g::TextureUsages::TEXTURE_BINDING | g::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                let view = texture.create_view(&Default::default());
                let filter_source = device.create_bind_group(&g::BindGroupDescriptor {
                    label: Some("Room control optics"),
                    layout: &self.filter.get_bind_group_layout(0),
                    entries: &[
                        g::BindGroupEntry {
                            binding: 0,
                            resource: g::BindingResource::TextureView(&view),
                        },
                        g::BindGroupEntry {
                            binding: 1,
                            resource: g::BindingResource::Sampler(sampler),
                        },
                    ],
                });
                let reduced = device
                    .create_texture(&g::TextureDescriptor {
                        label: Some("Room control diffusion"),
                        size: g::Extent3d {
                            width: width.div_ceil(BLOCK),
                            height: height.div_ceil(BLOCK),
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: g::TextureDimension::D2,
                        format: frame.format(),
                        usage: g::TextureUsages::TEXTURE_BINDING
                            | g::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    })
                    .create_view(&Default::default());
                let bind = device.create_bind_group(&g::BindGroupDescriptor {
                    label: Some("Room control optics"),
                    layout: &self.pipeline.get_bind_group_layout(0),
                    entries: &[
                        g::BindGroupEntry {
                            binding: 0,
                            resource: g::BindingResource::TextureView(&view),
                        },
                        g::BindGroupEntry {
                            binding: 1,
                            resource: g::BindingResource::Sampler(sampler),
                        },
                        g::BindGroupEntry {
                            binding: 2,
                            resource: g::BindingResource::TextureView(&reduced),
                        },
                    ],
                });
                self.panes.push(Pane {
                    bounds,
                    texture,
                    filter_source,
                    reduced,
                    bind,
                });
            } else {
                self.panes[count].bounds = bounds;
            }
            count += 1;
        }
        self.panes.truncate(count);
        self.dirty = false;
    }

    pub fn composite(
        &mut self,
        s: &Scene,
        device: &g::Device,
        sampler: &g::Sampler,
        frame: &g::Texture,
        color: &g::TextureView,
        encoder: &mut g::CommandEncoder,
    ) {
        if !s.root.has_attribute("data-glass")
            || !s.root.has_attribute("data-ready")
            || s.presentation.borrow().is_some()
            || s.root.has_attribute("data-composite")
            || s.root.has_attribute("data-party")
        {
            self.dirty = true;
            self.transition = None;
            self.visibility = 0.;
            return;
        }
        // Modulate the refraction itself in step with the controls. When
        // interrupted, start from the last displayed optical strength.
        let show = !s.root.has_attribute("data-idle");
        let target = if show { 1. } else { 0. };
        if s.reduced {
            self.visibility = target;
            self.transition = None;
        } else if self.visibility != target {
            let now = motion::now();
            if self
                .transition
                .is_none_or(|(_, _, opening)| opening != show)
            {
                self.transition = Some((now, self.visibility, show));
            }
            if let Some((start, from, _)) = self.transition {
                let t = ((now - start) / 220.) as f32;
                if t >= 1. {
                    self.visibility = target;
                    self.transition = None;
                } else {
                    self.visibility = from + (target - from) * motion::ease(t);
                    s.wake();
                }
            }
        } else {
            self.transition = None;
        }
        if self.visibility <= 0. {
            self.dirty = true;
            return;
        }
        if s.controls_changed.replace(false) || self.dirty {
            self.measure(s, frame, device, sampler);
        }
        if self.panes.is_empty() {
            return;
        }
        for pane in &self.panes {
            let [x, y, width, height] = pane.bounds;
            encoder.copy_texture_to_texture(
                g::TexelCopyTextureInfo {
                    origin: g::Origin3d { x, y, z: 0 },
                    ..frame.as_image_copy()
                },
                pane.texture.as_image_copy(),
                g::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
        for pane in &self.panes {
            let mut filter = encoder.begin_render_pass(&g::RenderPassDescriptor {
                label: Some("Diffuse room control backdrop"),
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: &pane.reduced,
                    resolve_target: None,
                    depth_slice: None,
                    ops: g::Operations {
                        load: g::LoadOp::Clear(g::Color::TRANSPARENT),
                        store: g::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            filter.set_pipeline(&self.filter);
            filter.set_bind_group(0, &pane.filter_source, &[]);
            filter.draw(0..4, 0..1);
        }
        let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
            label: Some("Clear room controls"),
            color_attachments: &[Some(g::RenderPassColorAttachment {
                view: color,
                resolve_target: None,
                depth_slice: None,
                ops: g::Operations {
                    load: g::LoadOp::Load,
                    store: g::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        // Pass density and attenuation with the draw, without a per-frame
        // uniform allocation or writing the texture back to the CPU.
        let attenuation = ((1. - self.visibility) * 255.).round() as u32;
        let density = (attenuation << 16) | self.density.min(65535);
        pass.set_pipeline(&self.pipeline);
        for pane in &self.panes {
            let [x, y, width, height] = pane.bounds.map(|v| v as f32);
            pass.set_viewport(x, y, width, height, 0., 1.);
            pass.set_bind_group(0, &pane.bind, &[]);
            pass.draw(0..4, density..density + 1);
        }
    }
}
