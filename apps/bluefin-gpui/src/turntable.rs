//! A single optional pass on GPUI's existing GPU device. The media element
//! owns playback. No decoded video bytes ever pass through Wasm memory.
use super::*;
use g::util::DeviceExt;
use gpui::{DispatchPhase, MouseButton, Pixels, Point, TouchPhase};
use gpui_wgpu::{overlay, wgpu as g};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::JsCast;
use web_sys::HtmlVideoElement;

#[derive(Default)]
pub(super) struct Studio {
    pub model: Option<Rc<Model>>,
    loading: bool,
    pub adjusting: bool,
    pub pan: bool,

    pub angle: f32,
    pub zoom: f32,
    pub offset: [f32; 2],
    drag: Option<(Option<u64>, Point<Pixels>)>,
}
impl Studio {
    pub fn load(&mut self, cx: &mut Context<Bluefin>) {
        if self.model.is_some() || self.loading || !overlay::available() {
            return;
        }
        self.loading = true;
        cx.spawn(async move |owner, cx| {
            let model = cabinets::model().await.and_then(Model::decode).map(Rc::new);
            let _ = owner.update(cx, |app, cx| {
                app.room.studio.model = model;
                cx.notify();
            });
        })
        .detach();
    }
    pub fn reset(&mut self) {
        self.offset = [0.; 2];
        self.angle = 0.;
        self.zoom = 0.;
        self.drag = None;
    }
    pub fn leave(&mut self) {
        self.adjusting = false;

        self.pan = false;
        self.reset();
        if let Some(model) = &self.model {
            model.pending.set(false);
            model.gpu.borrow_mut().take();
        }
    }
}

pub(super) struct Model {
    verts: Vec<u8>,
    image: Vec<u8>,
    gpu: RefCell<Option<Pass>>,
    pending: Cell<bool>,
}
impl Model {
    fn decode(data: Vec<u8>) -> Option<Self> {
        if data.get(..4)? != b"BFTV" {
            return None;
        }
        let n = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?) as usize;
        if n == 0 || n > 256 * 1024 || n % 48 != 0 {
            return None;
        }
        let webp = data.get(8 + n..)?;
        let image =
            image::ImageReader::with_format(std::io::Cursor::new(webp), image::ImageFormat::WebP);
        if image.into_dimensions().ok()? != (2048, 2048) {
            return None;
        }
        Some(Self {
            verts: data[8..8 + n].to_vec(),
            image: webp.to_vec(),
            gpu: Default::default(),
            pending: Default::default(),
        })
    }
    pub fn permitted(video: &HtmlVideoElement) -> bool {
        let w = video.video_width();
        let h = video.video_height();
        let url = video.current_src();
        w > 0
            && h > 0
            && w <= 4096
            && h <= 4096
            && video.ready_state() >= 2
            && (url.starts_with("blob:") || video.cross_origin().is_some())
            && !video.has_attribute("data-native-player")
            && !video.has_attribute("data-stream-failed")
            && !video.has_attribute("data-mesh-failed")
            && overlay::available()
            && video
                .owner_document()
                .is_some_and(|d| d.fullscreen_element().is_none())
    }
    // Wake GPUI for new decoded frames only. The callback does not keep the
    // player or element alive when a source is removed.
    pub fn wake(self: &Rc<Self>, video: &HtmlVideoElement, cx: &mut Context<Bluefin>) {
        if video.paused() || self.pending.get() {
            return;
        }
        let method = js_sys::Reflect::get(video, &"requestVideoFrameCallback".into())
            .ok()
            .and_then(|v| v.dyn_into::<js_sys::Function>().ok());
        self.pending.set(true);
        let weak = Rc::downgrade(self);
        let (send, recv) = futures_channel::oneshot::channel();
        let callback = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = send.send(());
        });
        if method.is_none_or(|f| f.call1(video, &callback).is_err()) {
            if let Some(window) = web_sys::window() {
                let _ = window.request_animation_frame(callback.unchecked_ref());
            }
        }
        cx.spawn(async move |owner, cx| {
            if recv.await.is_ok()
                && let Some(model) = weak.upgrade()
            {
                model.pending.set(false);
                let _ = owner.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }
}

#[derive(Clone)]
pub(super) struct Surface {
    pub model: Rc<Model>,
    pub video: HtmlVideoElement,
    pub angle: f32,
    pub lines: bool,
    pub curve: bool,
}
impl Surface {
    pub fn submit(self, rect: Bounds<Pixels>, scale: f32) {
        let center = rect.center();
        let width = f32::from(rect.size.width) * scale;
        let pos = [f32::from(center.x) * scale, f32::from(center.y) * scale];
        overlay::draw(Box::new(move |device, queue, encoder, target| {
            if !self.video.is_connected() || !Model::permitted(&self.video) {
                return;
            }
            let size = [self.video.video_width(), self.video.video_height()];
            let dest = target.texture();
            let mut slot = self.model.gpu.borrow_mut();
            if slot.as_ref().is_none_or(|p| {
                p.device != *device
                    || p.movie.width() != size[0]
                    || p.movie.height() != size[1]
                    || p.format != dest.format()
            }) {
                *slot = Pass::new(device, queue, &self.model, size, dest);
            }
            let Some(p) = slot.as_mut() else {
                self.video.set_attribute("data-mesh-failed", "").ok();
                host::native_surface(&self.video);
                return;
            };
            let w = dest.width() as f32;
            let h = dest.height() as f32;
            let ratio = size[0] as f32 / size[1] as f32;
            let (extra_w, extra_h) = super::room::extension(ratio);
            let data = [
                2. * pos[0] / w - 1.,
                1. - 2. * pos[1] / h,
                2. * width / ((0.61 + extra_w) * w),
                2. * width / ((0.61 + extra_w) * h),
                self.angle.cos(),
                self.angle.sin(),
                f32::from(dest.format().is_srgb()),
                f32::from(self.curve),
                extra_w,
                extra_h,
                if matches!(size[1], 288 | 576 | 1152) {
                    288.
                } else {
                    240.
                },
                f32::from(self.lines),
            ];
            let mut bytes = [0u8; 48];
            for (b, x) in bytes.chunks_exact_mut(4).zip(data) {
                b.copy_from_slice(&x.to_le_bytes())
            }
            queue.write_buffer(&p.view, 0, &bytes);
            if p.last != self.video.current_time() || p.source.as_ref() != Some(&self.video) {
                queue.copy_external_image_to_texture(
                    &g::CopyExternalImageSourceInfo {
                        source: g::ExternalImageSource::HTMLVideoElement(self.video.clone()),
                        origin: g::Origin2d::ZERO,
                        flip_y: false,
                    },
                    g::CopyExternalImageDestInfo {
                        texture: &p.movie,
                        mip_level: 0,
                        origin: g::Origin3d::ZERO,
                        aspect: g::TextureAspect::All,
                        color_space: g::PredefinedColorSpace::Srgb,
                        premultiplied_alpha: false,
                    },
                    p.movie.size(),
                );
                p.last = self.video.current_time();
                p.source = Some(self.video.clone());
            }
            if p.depth.texture().size() != dest.size() {
                p.depth = depth(device, dest)
            }
            let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                label: Some("Cabinet and glass"),
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: g::Operations {
                        load: g::LoadOp::Load,
                        store: g::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(g::RenderPassDepthStencilAttachment {
                    view: &p.depth,
                    depth_ops: Some(g::Operations {
                        load: g::LoadOp::Clear(1.),
                        store: g::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&p.pipeline);
            pass.set_bind_group(0, &p.bind, &[]);
            pass.set_vertex_buffer(0, p.mesh.slice(..));
            pass.draw(0..(self.model.verts.len() / 16) as u32, 0..1);
        }));
    }
}
fn texture(
    d: &g::Device,
    size: g::Extent3d,
    format: g::TextureFormat,
    usage: g::TextureUsages,
) -> g::Texture {
    d.create_texture(&g::TextureDescriptor {
        label: Some("Television"),
        size,
        format,
        usage,
        mip_level_count: 1,
        sample_count: 1,
        dimension: g::TextureDimension::D2,
        view_formats: &[],
    })
}
fn depth(d: &g::Device, t: &g::Texture) -> g::TextureView {
    texture(
        d,
        t.size(),
        g::TextureFormat::Depth24Plus,
        g::TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&Default::default())
}
struct Pass {
    device: g::Device,
    format: g::TextureFormat,
    pipeline: g::RenderPipeline,
    bind: g::BindGroup,
    mesh: g::Buffer,
    depth: g::TextureView,
    view: g::Buffer,
    movie: g::Texture,
    last: f64,
    source: Option<HtmlVideoElement>,
}
impl Pass {
    fn new(
        d: &g::Device,
        q: &g::Queue,
        model: &Model,
        size: [u32; 2],
        target: &g::Texture,
    ) -> Option<Self> {
        // Retain the compressed atlas for device recreation, not its 16 MiB RGBA copy.
        let pixels = image::load_from_memory_with_format(&model.image, image::ImageFormat::WebP)
            .ok()?
            .into_rgba8();
        let shader = d.create_shader_module(g::ShaderModuleDescriptor {
            label: Some("Faceplate"),
            source: g::ShaderSource::Wgsl(include_str!("faceplate.wgsl").into()),
        });
        let pipeline = d.create_render_pipeline(&g::RenderPipelineDescriptor {
            label: Some("CRT"),
            layout: None,
            vertex: g::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[g::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: g::VertexStepMode::Vertex,
                    attributes: &g::vertex_attr_array![0=>Sint16x4,1=>Unorm16x2,2=>Snorm8x4],
                }],
            },
            fragment: Some(g::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(g::ColorTargetState {
                    format: target.format(),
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
        });
        let usage = g::TextureUsages::TEXTURE_BINDING | g::TextureUsages::COPY_DST;
        let extent = |width, height| g::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let atlas = texture(d, extent(2048, 2048), g::TextureFormat::Rgba8Unorm, usage);
        q.write_texture(
            atlas.as_image_copy(),
            pixels.as_raw(),
            g::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8192),
                rows_per_image: None,
            },
            atlas.size(),
        );
        drop(pixels);
        let movie = texture(
            d,
            extent(size[0], size[1]),
            g::TextureFormat::Rgba8Unorm,
            usage | g::TextureUsages::RENDER_ATTACHMENT,
        );
        let sampler = d.create_sampler(&g::SamplerDescriptor {
            min_filter: g::FilterMode::Linear,
            mag_filter: g::FilterMode::Linear,
            ..Default::default()
        });
        let buffer = |contents, usage| {
            d.create_buffer_init(&g::util::BufferInitDescriptor {
                label: None,
                contents,
                usage,
            })
        };
        let mesh = buffer(&model.verts, g::BufferUsages::VERTEX);
        let view = buffer(
            &[0; 48],
            g::BufferUsages::UNIFORM | g::BufferUsages::COPY_DST,
        );
        let bind = d.create_bind_group(&g::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                g::BindGroupEntry {
                    binding: 0,
                    resource: view.as_entire_binding(),
                },
                g::BindGroupEntry {
                    binding: 1,
                    resource: g::BindingResource::TextureView(
                        &atlas.create_view(&Default::default()),
                    ),
                },
                g::BindGroupEntry {
                    binding: 2,
                    resource: g::BindingResource::TextureView(
                        &movie.create_view(&Default::default()),
                    ),
                },
                g::BindGroupEntry {
                    binding: 3,
                    resource: g::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Some(Self {
            device: d.clone(),
            format: target.format(),
            pipeline,
            bind,
            mesh,
            depth: depth(d, target),
            view,
            movie,
            last: -1.,
            source: None,
        })
    }
}

impl Studio {
    fn input(
        &mut self,
        id: Option<u64>,
        phase: TouchPhase,
        p: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> bool {
        if !self.adjusting {
            return false;
        }
        match phase {
            TouchPhase::Started if self.drag.is_none() && bounds.contains(&p) => {
                self.drag = Some((id, p));
                true
            }
            TouchPhase::Moved | TouchPhase::Ended | TouchPhase::Cancelled => {
                let Some((owner, last)) = self.drag else {
                    return false;
                };
                if id != owner {
                    return false;
                }
                if phase == TouchPhase::Moved {
                    let dx = f32::from(p.x - last.x);
                    let dy = f32::from(p.y - last.y);
                    if self.pan {
                        self.offset[0] = (self.offset[0]
                            + dx / f32::from(bounds.size.width).max(1.))
                        .clamp(-0.48, 0.48);
                        self.offset[1] = (self.offset[1]
                            + dy / f32::from(bounds.size.height).max(1.))
                        .clamp(-0.48, 0.48);
                    } else {
                        self.angle = (self.angle
                            - dx / f32::from(bounds.size.width).max(1.) * std::f32::consts::TAU)
                            .rem_euclid(std::f32::consts::TAU);
                    }
                    self.drag = Some((id, p));
                } else {
                    self.drag = None;
                }
                true
            }
            _ => false,
        }
    }
    pub fn stage(&self, surface: Surface, cabinet_width: f32, cx: &Context<Bluefin>) -> gpui::Div {
        let owner = cx.weak_entity();
        let adjusting = self.adjusting;
        let ratio = surface.video.video_width() as f32 / surface.video.video_height().max(1) as f32;
        let (dw, dh) = super::room::extension(ratio);
        let aspect = (0.61 + dw) / (0.467 + dh);
        let scale = 1. + self.zoom;
        let [x, y] = self.offset;
        div().size_full().relative().child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let width = f32::from(bounds.size.width);
                    let height = f32::from(bounds.size.height);
                    let projected =
                        surface.angle.cos().abs() + 0.49 / (0.61 + dw) * surface.angle.sin().abs();
                    let fit = (width.min(cabinet_width) / projected.max(1.))
                        .min(height * aspect)
                        .max(1.);
                    let size = (fit * scale).min(height * aspect).max(1.);
                    let ox = (x * width).clamp(-width * 0.4, width * 0.4);
                    let oy = (y * height).clamp(
                        -(height - size / aspect).max(0.) * 0.5,
                        (height - size / aspect).max(0.) * 0.5,
                    );
                    let mut rect = bounds;
                    rect.origin.x += px((width - size) * 0.5 + ox);
                    rect.origin.y += px(oy);
                    rect.size.width = px(size);
                    surface.submit(rect, w.scale_factor());
                    if !adjusting {
                        return;
                    }
                    let contact = move |id: Option<u64>,
                                        phase: TouchPhase,
                                        p: Point<Pixels>,
                                        w: &mut Window,
                                        cx: &mut App| {
                        if owner
                            .update(cx, |ui, cx| {
                                let used = ui.room.studio.input(id, phase, p, bounds);
                                if used {
                                    cx.notify();
                                }
                                used
                            })
                            .unwrap_or(false)
                        {
                            w.prevent_default();
                            cx.stop_propagation()
                        }
                    };
                    let finger = contact.clone();
                    w.on_mouse_event(move |e: &gpui::TouchEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture {
                            finger(Some(e.id.0), e.phase, e.position, w, cx)
                        }
                    });
                    let down = contact.clone();
                    w.on_mouse_event(move |e: &gpui::MouseDownEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            down(None, TouchPhase::Started, e.position, w, cx)
                        }
                    });
                    let up = contact.clone();
                    w.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                            up(None, TouchPhase::Ended, e.position, w, cx)
                        }
                    });
                    w.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture
                            && e.pressed_button == Some(MouseButton::Left)
                        {
                            contact(None, TouchPhase::Moved, e.position, w, cx)
                        }
                    });
                },
            )
            .absolute()
            .inset_0(),
        )
    }
    pub fn controls(&self, cx: &mut Context<Bluefin>) -> gpui::Div {
        let chip = |label: &'static str, active: bool| {
            div()
                .id(label)
                .cursor_pointer()
                .rounded_full()
                .text_sm()
                .h(px(40.))
                .min_w(px(37.))
                .px_2()
                .flex()
                .items_center()
                .justify_center()
                .bg(if active {
                    rgb(PERIWINKLE)
                } else {
                    rgba(0x131f2eee)
                })
                .text_color(if active {
                    rgb(NAVY)
                } else {
                    rgb(material::PAPER)
                })
                .child(label)
        };
        let mut row = div().flex().items_center().h(px(40.)).gap_1();
        for (i, name) in ["Turn", "Move", "−", "+", "Reset", "Done"]
            .into_iter()
            .enumerate()
        {
            row = row.child(
                chip(name, (i == 0 && !self.pan) || (i == 1 && self.pan)).on_click(cx.listener(
                    move |ui, _, _, cx| {
                        let s = &mut ui.room.studio;
                        match i {
                            0 | 1 => s.pan = i == 1,
                            2 => s.zoom = (s.zoom - 0.16).max(-0.52),
                            3 => s.zoom = (s.zoom + 0.16).min(1.24),
                            4 => s.reset(),
                            _ => {
                                s.adjusting = false;
                                s.drag = None;
                            }
                        }
                        cx.notify();
                    },
                )),
            );
        }
        row
    }
}
