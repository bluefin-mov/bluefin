//! Metal host for Bluefin's WebGPU rooms. AVFoundation supplies a read-only
//! texture on the same GPU. No media address or authentication crosses the ABI.
#![allow(dead_code)]
use chrono::{Datelike, Timelike};
use std::{cell::Cell, path::PathBuf};
use wgpu as g;

#[path = "../src/space/ambient.rs"]
mod ambient;
#[path = "../src/space/pack.rs"]
mod cabinets;
#[path = "../src/space/camera.rs"]
mod camera;
#[path = "../src/space/catalog.rs"]
mod catalog;
#[path = "../src/space/geometry.rs"]
mod geometry;
#[path = "../src/space/gpu.rs"]
mod gpu;
#[path = "../src/receiver/instruments.rs"]
mod instruments;
mod frame_budget;
mod layout;
#[path = "../src/space/lounge.rs"]
mod lounge;
#[path = "../src/player_layout.rs"]
mod player_layout;
#[path = "../src/space/show.rs"]
mod show;
#[path = "../src/space/targets.rs"]
mod turntable;
mod party {
    pub const COUNT: usize = 5;
}
#[path = "../src/space/foot.rs"]
mod room;

#[derive(Clone)]
struct WgpuContext {
    adapter: g::Adapter,
    device: g::Device,
    queue: g::Queue,
    lost: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl WgpuContext {
    fn device_lost(&self) -> bool {
        self.lost.load(std::sync::atomic::Ordering::Relaxed)
    }
}
fn decode(bytes: &[u8]) -> Option<image::RgbaImage> {
    let r = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::WebP);
    let (w, h) = r.into_dimensions().ok()?;
    if w.max(h) > 2048 {
        return None;
    }
    Some(
        image::load_from_memory_with_format(bytes, image::ImageFormat::WebP)
            .ok()?
            .into_rgba8(),
    )
}
fn pixels(unit: usize, kit: &geometry::Kit, tv: &[u8]) -> Option<image::RgbaImage> {
    decode(match unit {
        0 => kit.texture,
        1 => kit.weave,
        7 => kit.timber,
        8 => kit.hardware,
        2 if !tv.is_empty() => {
            let n = u32::from_le_bytes(tv.get(4..8)?.try_into().ok()?) as usize;
            tv.get(n.checked_add(8)?..)?
        }
        _ => {
            return Some(image::RgbaImage::from_pixel(
                1,
                1,
                image::Rgba([5, 10, 12, 255]),
            ));
        }
    })
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Frame {
    time: f64,
    utc: f64,
    duration: f64,
    seconds: f64,
    width: u32,
    height: u32,
    video_w: u32,
    video_h: u32,
    kind: u32,
    flags: u32,
    offset: i32,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    light: f32,
    gain: f32,
    rate: f32,
    eye: Eye,
    hue: u32,
    fixtures: [u32; 30],
    display_aspect: f32,
}
impl Frame {
    fn picture_aspect(&self) -> f32 {
        if self.display_aspect.is_finite() && self.display_aspect > 0. {
            self.display_aspect
        } else {
            self.video_w as f32 / self.video_h.max(1) as f32
        }
    }
}
struct Scene {
    fixture_fades: [geometry::fixtures::FixtureFades; 6],
    manual_fade: geometry::fixtures::PowerFade,
    rendered_light: Option<[f32; 4]>,
    fading: bool,
    rendered_bulbs: Cell<geometry::fixtures::Settings>,
    bulbs: std::cell::RefCell<[geometry::fixtures::Settings; 6]>,
    frame: Frame,
    controls_changed: Cell<bool>,
    spin: Cell<f32>,
    curve: Cell<bool>,
    lines: Cell<bool>,
    manhattan: Cell<(i64, geometry::sky::Uniforms)>,
    site: Option<[f32; 2]>,
    start: f64,
    curtains: show::Curtains,
}
impl Scene {
    fn room_id(&self) -> usize {
        catalog::television_room(self.frame.kind as usize)
    }
    fn reduced(&self) -> bool {
        self.frame.flags & 4 != 0
    }
    fn theater(&self) -> bool {
        self.frame.kind == 2
    }
    fn shutdown(&self) -> f32 {
        ((self.frame.flags >> 16) & 255) as f32 / 255.
    }
    fn backlight(&self) -> bool {
        self.shutdown() < 1.
    }
    fn transport_state(&self) -> [f32; 4] {
        [
            0.,
            geometry::Receiver::for_room(self.room_id()).is_some() as u8 as f32,
            (self.frame.rate > 0.) as u8 as f32,
            0.,
        ]
    }
    fn instruments(&self) -> [f32; 4] {
        // AVPlayer video output does not expose the radio's audio taps.
        let [l, r] = if self.frame.rate > 0. && !self.reduced() {
            instruments::simulated(self.frame.time * 1000., 1.)
        } else {
            [0.; 2]
        };
        [l, r, 0.5, 0.5]
    }
    fn meter(&self) -> f32 {
        self.frame.gain * 2.
    }
    fn phase(&self) -> show::Phase {
        show::phase(
            self.frame.duration,
            self.frame.seconds,
            self.frame.flags & 16 != 0,
            None,
            self.frame.flags & 32 != 0,
        )
    }
    fn show_cues(&self) -> [f32; 4] {
        let [open, shutter] = self
            .curtains
            .position(self.frame.time * 1000., self.reduced());
        [
            open,
            shutter,
            if self.phase() == show::Phase::Feature {
                0.
            } else {
                1.
            },
            0.,
        ]
    }
    fn lighting(&self) -> [f32; 4] {
        self.rendered_light.unwrap_or_else(|| self.target_lighting())
    }
    fn target_lighting(&self) -> [f32; 4] {
        let mut level = self.frame.light;
        if level < 0. {
            let elapsed = (self.frame.time - self.start) as f32;
            level = match self.phase() {
                show::Phase::End => 1.,
                show::Phase::Credits => 0.24,
                _ if self.reduced() => 0.,
                _ => (1. - elapsed / 2.2).clamp(0., 1.),
            }
        }
        let f = self.frame;
        let rgb = if f.flags & 128 != 0 {
            let minute = (f.utc as i64 / 60 + i64::from(f.offset)).rem_euclid(1440) as u32;
            player_layout::white_at(minute)
        } else {
            player_layout::HUES[f.hue as usize % player_layout::HUES.len()]
        };
        let channel = |shift: u32| ((rgb >> shift) & 255) as f32 / 255.;
        [channel(16), channel(8), channel(0), level]
    }
    fn raster_scale(&self) -> [f32; 2] {
        if !matches!(self.room_id(), 0 | 1 | 5) {
            return [1.; 2];
        }
        use geometry::PictureFit::*;
        let fit = match (self.frame.flags >> 8) & 3 {
            1 => Zoom,
            2 => Stretch,
            _ => Original,
        };
        let picture = self.frame.picture_aspect();
        if self.room_id() == 5 {
            fit.scale_for_screen(picture, picture.max(16. / 9.))
        } else {
            fit.scale_aspect(picture)
        }
    }
    fn sky_uniforms(&self) -> geometry::sky::Uniforms {
        let f = self.frame;
        let now = chrono::DateTime::from_timestamp(f.utc as i64 + i64::from(f.offset) * 60, 0)
            .unwrap_or_default();
        let daylight = geometry::sun(
            now.ordinal(),
            if now.date_naive().leap_year() {
                366
            } else {
                365
            },
            (now.hour() * 60 + now.minute()) as i32,
            f.offset,
            self.site,
        );
        ambient::uniforms(
            self.room_id(),
            f.utc,
            daylight,
            &self.manhattan,
            self.reduced(),
            geometry::wick::burn(f.time - self.start, self.reduced()),
        )
    }
}

pub struct Player {
    #[cfg(target_vendor = "apple")]
    instance: g::Instance,
    extended: bool,
    resumed: bool,
    ctx: WgpuContext,
    pass: gpu::Pass,
    scene: Scene,
    path: PathBuf,
    source: Vec<u8>,
    current: Option<(u32, u32)>,
    plane: [f32; 5],
    budget: frame_budget::FrameBudget,
    last_camera: Option<camera::Camera>,
    last: f64,
    surface_frame: Option<g::Texture>,
    #[cfg(target_vendor = "apple")]
    lease: Option<Lease>,
}

impl Player {
    fn select(&mut self, f: Frame) -> Option<()> {
        let ratio = f.picture_aspect();
        let key = (f.kind, if f.kind == 0 { 0 } else { ratio.to_bits() });
        if std::mem::take(&mut self.resumed) {
            self.scene.start = f.time - if f.flags & 2048 != 0 { 2.2 } else { 0. };
            self.scene.curtains = show::Curtains {
                at: self.scene.start * 1000.,
                ..Default::default()
            };
        }
        if self.current == Some(key) {
            return Some(());
        }
        let id = catalog::television_room(f.kind as usize);
        let read = |name: &str| std::fs::read(self.path.join(name)).ok();
        let mut kit = geometry::Kit::read(&self.source)?;
        let profiles = read("fixtures.bin");
        kit.fixtures = profiles.as_deref();
        let tv = if id == 0 {
            read("heritage.bin")?
        } else {
            vec![]
        };
        let mesh = geometry::Mesh::build(
            &kit,
            f.kind as usize,
            true,
            if matches!(id, 4 | 5) {
                ratio
            } else {
                ratio.clamp(0.38, 3.5)
            },
            false,
            &tv,
            id,
        )?;
        if self.current.map(|v| v.0) != Some(f.kind) {
            if id == 0 {
                self.pass.replace(2, &pixels(2, &kit, &tv)?);
            }
            self.pass.replace(5, &decode(&read(catalog::PLATES[id])?)?);
            let probe = read(catalog::RADIANCE[id])
                .and_then(|data| decode(&data))
                .filter(|img| img.dimensions() == (976, 820))
                .unwrap_or_else(|| image::RgbaImage::new(1, 1));
            self.pass.replace(13, &probe);
            if matches!(id, 0 | 2 | 5) {
                let mut sky = decode(&read(if id == 0 {
                    "coast.webp"
                } else {
                    "waterfront.webp"
                })?)?;
                if id == 5 {
                    geometry::sky::install_surface(&mut sky, read("lunar.bin").as_deref());
                }
                self.pass.replace(9, &sky);
            }
            let surface = match id {
                0 => decode(&read("textiles.webp")?)?,
                5 => read("still-life.webp")
                    .and_then(|bytes| decode(&bytes))
                    .unwrap_or_else(|| image::RgbaImage::new(1, 1)),
                _ => image::RgbaImage::new(1, 1),
            };
            self.pass.replace(10, &surface);
            // Recreating the surface after docked playback must not relight
            // a dark room or replay the curtain opening.
            self.scene.start = f.time - if f.flags & 2048 != 0 { 2.2 } else { 0. };
            self.scene.curtains = show::Curtains {
                at: self.scene.start * 1000.,
                ..Default::default()
            };
        }
        self.plane = mesh.plane;
        self.pass.geometry(&mesh);
        self.current = Some(key);
        Some(())
    }

    fn present(&mut self, f: Frame) -> bool {
        if self.surface_frame.is_none() || self.select(f).is_none() {
            return false;
        }
        let s = &mut self.scene;
        s.frame = f;
        let target_bulbs = f.fixtures.map(|bits| {
            let rgb = bits & 0x8000_0000 != 0;
            geometry::fixtures::Bulb {
                dimmed: ((bits >> 24) as u8 & 127).min(100),
                kelvin: if rgb { 0 } else { bits as u16 },
                color: rgb.then_some(bits & 0x00ff_ffff),
            }
        });
        let id = catalog::television_room(f.kind as usize);
        let (lamps, fading) = s.fixture_fades[id].step(f.time * 1000., target_bulbs);
        s.fading = fading;
        s.bulbs.get_mut()[id] = lamps;
        s.rendered_bulbs.set(s.bulbs.borrow()[id]);
        let mut light = s.target_lighting();
        if f.light < 0. {
            s.manual_fade.reset(light[3]);
        } else {
            let (level, active) = s.manual_fade.step(f.time * 1000., light[3]);
            light[3] = level;
            s.fading |= active;
        }
        s.rendered_light = Some(light);
        s.curve.set(f.flags & 1 != 0);
        s.lines.set(f.flags & 2 != 0);
        s.spin.set(if f.flags & 1024 != 0 && !s.theater() {
            std::f32::consts::PI
        } else {
            0.
        });
        s.curtains = s
            .curtains
            .change(f.time * 1000., s.phase() == show::Phase::End);
        let aspect = f.width as f32 / f.height as f32;
        let seated = f.flags & 64 == 0;
        let mut camera = camera::Camera::new(
            s.room_id(),
            if seated {
                geometry::seat(s.room_id())
            } else {
                [f.eye.x, f.eye.y, f.eye.z]
            },
            [f.yaw, f.pitch],
            aspect,
            f.zoom,
            seated,
            self.plane,
        );
        if f.flags & 8192 != 0 {
            // Preserve the TV's aspect while keeping the remote below it.
            let extent = [f.width as f32, f.height as f32];
            let fraction = if aspect > 1. { 0.51 } else { 0.48 };
            camera.focus(self.plane, aspect / fraction, 1., 0.8);
            camera.viewport(
                extent,
                [0., extent[1] * 0.065, extent[0], extent[1] * fraction],
            );
        } else if seated
            && f.flags & 4096 != 0
            && let Some(seat) = camera::Camera::at_receiver(
                s.room_id(),
                [f.yaw, f.pitch],
                aspect,
                f.zoom,
                self.plane,
            )
        {
            camera = seat;
        } else if f.flags & 8 != 0 {
            camera.focus(
                self.plane,
                aspect,
                f.zoom,
                if f.kind == 0 { 0.92 } else { 0.985 },
            );
        }
        let extent = self.budget.extent(
            f.time * 1000.,
            [f.width, f.height],
            camera.eye,
            [f.yaw, f.pitch],
            f.zoom,
        );
        self.last_camera = Some(camera.clone());
        self.pass.room_extent(extent);
        self.pass.draw(
            s,
            [f.width, f.height],
            &camera,
            true,
            self.budget.moving,
            &[None; party::COUNT],
        )
    }
}

// Return an action from the same projected plane that rendered this frame.
// Keep the receiver seat shortcut distinct from opening the playing TV.
#[cfg(any(target_vendor = "apple", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum RoomTap {
    Controls = 0,
    SwitchSeat = 1,
    Movie = 2,
}

#[cfg(any(target_vendor = "apple", test))]
fn room_tap(receiver: bool, hit: Option<camera::Target>) -> RoomTap {
    match (receiver, hit) {
        (false, Some(camera::Target::Television)) => RoomTap::Movie,
        (false, Some(camera::Target::Receiver(_))) | (true, Some(camera::Target::Television)) => {
            RoomTap::SwitchSeat
        }
        _ => RoomTap::Controls,
    }
}

#[cfg(target_vendor = "apple")]
mod metal {
    use super::*;
    use objc2::rc::Retained;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use std::{
        ffi::{CStr, c_char, c_void},
        path::Path,
    };

    // Keep the Core Video wrapper alive until Metal has finished using its
    // IOSurface, including when a new picture arrives before GPU completion.
    unsafe extern "C" {
        fn CFRetain(value: *const c_void) -> *const c_void;
        fn CFRelease(value: *const c_void);
    }
    pub(super) struct Lease(*const c_void);
    // Core Foundation retain/release are thread-safe. The wrapper is immutable.
    unsafe impl Send for Lease {}
    impl Drop for Lease {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) }
        }
    }

    // One idle room across the app. No playback session, view, layer, or
    // decoder survives teardown. A different room still runs select().
    static WARM: std::sync::Mutex<Option<Box<Player>>> = std::sync::Mutex::new(None);

    #[unsafe(no_mangle)]
    pub extern "C" fn bluefin_room_trim() {
        let old = WARM.lock().ok().and_then(|mut slot| slot.take());
        drop(old);
    }

    fn new_scene(zone: &str) -> Scene {
        Scene {
            fixture_fades: Default::default(),
            manual_fade: Default::default(),
            rendered_light: None,
            fading: false,
            rendered_bulbs: Cell::new(Default::default()),
            bulbs: Default::default(),
            frame: Frame::default(),
            controls_changed: Cell::new(true),
            spin: Cell::new(0.),
            curve: Cell::new(true),
            lines: Cell::new(true),
            manhattan: Cell::new((i64::MIN, [0.; geometry::sky::WORDS])),
            site: geometry::zone(zone),
            start: 0.,
            curtains: Default::default(),
        }
    }

    async unsafe fn create(layer: *mut c_void, path: &Path, zone: &str, extended: bool) -> Option<Player> {
        let cached = WARM.lock().ok().and_then(|mut slot| slot.take());
        if let Some(mut player) = cached.filter(|p| p.extended == extended && p.path == path && !p.ctx.device_lost()) {
            // SAFETY: create's caller retains the new layer until destroy.
            let target = g::SurfaceTargetUnsafe::CoreAnimationLayer(layer);
            if let Ok(surface) = unsafe { player.instance.create_surface_unsafe(target) }
                && player.pass.attach(surface)
            {
                player.scene = new_scene(zone);
                player.budget = Default::default();
                player.resumed = true;
                return Some(*player);
            }
        }
        let source = std::fs::read(path.join("furnishings.bin")).ok()?;
        let kit = geometry::Kit::read(&source)?;
        let instance = g::Instance::new(g::InstanceDescriptor::new_without_display_handle());
        // The Swift host owns this CAMetalLayer for the entire renderer lifetime.
        let surface = unsafe {
            instance.create_surface_unsafe(g::SurfaceTargetUnsafe::CoreAnimationLayer(layer))
        }
        .ok()?;
        let adapter = instance
            .request_adapter(&g::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .ok()?;
        let (device, queue) = adapter
            .request_device(&g::DeviceDescriptor {
                // Apple family GPUs can expose 15 inter-stage locations. The
                // room packs material and batch into one flat pair on all GPUs.
                required_limits: g::Limits::downlevel_defaults()
                    .using_resolution(adapter.limits())
                    .using_alignment(adapter.limits()),
                ..Default::default()
            })
            .await
            .ok()?;
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| flag.store(true, Ordering::Relaxed));
        let ctx = WgpuContext {
            device,
            queue,
            adapter,
            lost,
        };
        let pass = gpu::Pass::build(ctx.clone(), surface, &kit, &[], extended).await?;
        let scene = new_scene(zone);
        Some(Player {
            instance,
            extended,
            resumed: false,
            ctx,
            pass,
            scene,
            path: path.into(),
            source,
            current: None,
            plane: [0.; 5],
            budget: Default::default(),
            last_camera: None,
            last: -1.,
            surface_frame: None,
            lease: None,
        })
    }

    /// # Safety
    /// Pass a live CAMetalLayer, a bundle folder and a time zone as C strings.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bluefin_room_create_with_range(
        layer: *mut c_void,
        path: *const c_char,
        zone: *const c_char,
        extended: bool,
    ) -> *mut Player {
        if layer.is_null() || path.is_null() || zone.is_null() {
            return std::ptr::null_mut();
        }
        let path = unsafe { CStr::from_ptr(path) }.to_string_lossy();
        let zone = unsafe { CStr::from_ptr(zone) }.to_string_lossy();
        pollster::block_on(unsafe { create(layer, Path::new(path.as_ref()), &zone, extended) })
            .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
    }

    /// # Safety
    /// Called on the serial render queue with a live player.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bluefin_room_tap(player: *const Player, u: f32, v: f32) -> u8 {
        let Some(player) = (unsafe { player.as_ref() }) else {
            return RoomTap::Controls as u8;
        };
        let Some(camera) = player.last_camera.as_ref() else {
            return RoomTap::Controls as u8;
        };
        let s = &player.scene;
        let close = s.frame.flags & 4096 != 0;
        let hit = camera.device(s.room_id(), [u, v], player.plane, s.spin.get(), close);
        room_tap(close, hit) as u8
    }

    /// # Safety
    /// Called on the serial render queue with a live player. A busy GPU is a
    /// retry condition, not a failed renderer or a reason to replace the player.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bluefin_room_busy(player: *mut Player, now_ms: f64) -> bool {
        let Some(player) = (unsafe { player.as_mut() }) else {
            return false;
        };
        // Completion callbacks are driven by poll on native wgpu. This never
        // waits for GPU work and never blocks the UI or the decoder clock.
        let _ = player.ctx.device.poll(g::PollType::Poll);
        if player.pass.busy() {
            player.budget.saturated(now_ms);
            true
        } else {
            false
        }
    }

    /// # Safety
    /// Called on the serial render queue with a live player. Returns an absolute
    /// host-clock deadline in seconds, or zero when no redraw is due.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bluefin_room_refine_at(player: *const Player) -> f64 {
        let Some(player) = (unsafe { player.as_ref() }) else {
            return 0.;
        };
        // Keep requesting the next display tick until we actually present
        // the endpoint, even when a paused decoder or a busy GPU skips it.
        if player.scene.fading {
            return player.scene.frame.time;
        }
        player.budget.refine_at().map_or(0., |at| at / 1000.)
    }

    /// # Safety
    /// Called once on the serial render queue before presenting a picture.
    /// Only the Den has a fixed aperture independent of the movie dimensions.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bluefin_room_prepare_den(player: *mut Player) {
        if let Some(p) = unsafe { player.as_mut() } {
            // This is only a warm-up. The first real frame still owns
            // the start of the lights and curtain animation and can retry.
            let _ = p.select(Frame { display_aspect: 4. / 3., ..Default::default() });
            p.resumed = true;
        }
    }

    /// # Safety
    /// A unique live renderer, its frame parameters, and either a matching
    /// Core Video Metal texture (BGRA8 for SDR, linear RGBA16F for EDR) and owner, or two nulls for redraw.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bluefin_room_draw(
        player: *mut Player,
        frame: *const Frame,
        texture: *mut c_void,
        owner: *const c_void,
    ) -> bool {
        let (Some(p), Some(&f)) = (unsafe { player.as_mut() }, unsafe { frame.as_ref() }) else {
            return false;
        };
        if f.kind as usize >= catalog::TELEVISIONS.len()
            || p.ctx.device_lost()
            || [f.width, f.height, f.video_w, f.video_h]
                .iter()
                .any(|v| *v == 0 || *v > p.ctx.device.limits().max_texture_dimension_2d)
        {
            return false;
        }
        if !texture.is_null() {
            if owner.is_null() {
                return false;
            }
            let format = if p.extended {
                g::TextureFormat::Rgba16Float
            } else {
                g::TextureFormat::Bgra8Unorm
            };
            let size = g::Extent3d {
                width: f.video_w,
                height: f.video_h,
                depth_or_array_layers: 1,
            };
            let Some(raw) = (unsafe { Retained::retain(texture.cast()) }) else {
                return false;
            };
            let hal = unsafe {
                g::hal::metal::Device::texture_from_raw(
                    raw,
                    format,
                    objc2_metal::MTLTextureType::Type2D,
                    1,
                    1,
                    size.into(),
                )
            };
            let video = unsafe {
                p.ctx.device.create_texture_from_hal::<g::hal::api::Metal>(
                    hal,
                    &g::TextureDescriptor {
                        label: Some("Decoded frame"),
                        size,
                        format,
                        usage: g::TextureUsages::TEXTURE_BINDING,
                        dimension: g::TextureDimension::D2,
                        mip_level_count: 1,
                        sample_count: 1,
                        view_formats: &[],
                    },
                )
            };
            let mix = show::light_mix(p.last, f.seconds, f.rate == 0., f.rate as f64);
            p.last = f.seconds;
            p.pass.movie(video.clone(), mix);
            p.surface_frame = Some(video);
            if let Some(old) = p.lease.replace(Lease(unsafe { CFRetain(owner) })) {
                p.ctx.queue.on_submitted_work_done(move || drop(old));
            }
        }
        p.present(f)
    }
    /// # Safety
    /// The host calls this once on the serial render queue, after its last draw.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn bluefin_room_destroy(player: *mut Player) {
        if !player.is_null() {
            let mut p = unsafe { Box::from_raw(player) };
            if let Some(last) = p.lease.take() {
                p.ctx.queue.on_submitted_work_done(move || drop(last));
            }
            let _ = p.ctx.device.poll(g::PollType::wait_indefinitely());
            if !p.ctx.device_lost() && p.current.is_some() {
                p.surface_frame = None;
                p.last_camera = None;
                p.last = -1.;
                p.pass.park();
                if let Ok(mut slot) = WARM.lock() {
                    *slot = Some(p);
                }
            }
        }
    }
}
#[cfg(target_vendor = "apple")]
use metal::Lease;

#[repr(C)]
#[derive(Default)]
pub struct Seat {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[unsafe(no_mangle)]
pub extern "C" fn bluefin_room_seat(kind: u32, width: f32, height: f32, enlarged: bool) -> Seat {
    if kind as usize >= catalog::TELEVISIONS.len()
        || !(width > 0. && height > 0.)
        || !width.is_finite()
        || !height.is_finite()
    {
        return Seat::default();
    }
    let ([left, top, iw, ih, s], [x, y, w, h]) =
        catalog::fixed(kind as usize, width, height, enlarged);
    Seat {
        left,
        top,
        width: iw * s,
        height: ih * s,
        x: left + x * s,
        y: top + y * s,
        w: w * s,
        h: h * s,
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Eye {
    x: f32,
    y: f32,
    z: f32,
}

#[unsafe(no_mangle)]
pub extern "C" fn bluefin_room_step(
    kind: u32,
    eye: Eye,
    yaw: f32,
    forward: f32,
    reset: bool,
) -> Eye {
    if kind as usize >= catalog::TELEVISIONS.len() {
        return Eye::default();
    }
    let room = catalog::television_room(kind as usize);
    let [x, y, z] = if reset {
        geometry::seat(room)
    } else {
        camera::step(room, [eye.x, eye.y, eye.z], yaw, forward, 0.)
    };
    Eye { x, y, z }
}

#[repr(C)]
pub struct Label {
    bytes: *const u8,
    len: usize,
}
#[unsafe(no_mangle)]
pub extern "C" fn bluefin_room_label(kind: u32) -> Label {
    let label = catalog::TELEVISIONS
        .get(kind as usize)
        .copied()
        .unwrap_or_default();
    Label {
        bytes: label.as_ptr(),
        len: label.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seated_room_taps_separate_playback_from_switching_seats() {
        use camera::Target::{Receiver, Television};
        assert_eq!(room_tap(false, Some(Television)), RoomTap::Movie);
        assert_eq!(room_tap(true, Some(Television)), RoomTap::SwitchSeat);
        assert_eq!(room_tap(false, Some(Receiver([0., 0.]))), RoomTap::SwitchSeat);
        assert_eq!(room_tap(true, Some(Receiver([0., 0.]))), RoomTap::Controls);
        assert_eq!(room_tap(false, None), RoomTap::Controls);
        assert_eq!(room_tap(true, None), RoomTap::Controls);
    }

    #[test]
    fn sd_transfers_use_presentation_aspect_without_resizing_the_metal_texture() {
        use geometry::PictureFit::Original;
        assert_eq!(std::mem::offset_of!(Frame, display_aspect), 220);
        assert_eq!(std::mem::size_of::<Frame>(), 224);
        for (width, height, sar) in [(704, 480, 10. / 11.), (720, 480, 8. / 9.), (720, 576, 16. / 15.)] {
            let mut f = Frame {
                video_w: width,
                video_h: height,
                display_aspect: width as f32 * sar / height as f32,
                ..Frame::default()
            };
            assert_eq!(Original.scale_aspect(f.picture_aspect()), [1., 1.]);
            assert_eq!(geometry::PictureFit::Zoom.scale_aspect(f.picture_aspect()), [0.94; 2]);
            f.display_aspect = 16. / 9.;
            let [u, v] = Original.scale_aspect(f.picture_aspect());
            assert_eq!(u, 1.);
            assert!((v - 4. / 3.).abs() < 1e-6);
            for missing in [0., f32::NAN, -1.] {
                f.display_aspect = missing;
                assert_eq!(f.picture_aspect(), width as f32 / height as f32);
            }
            assert_eq!((f.video_w, f.video_h), (width, height));
        }
    }
    #[test]
    fn penthouse_keeps_a_fixed_width_and_pillarboxes_narrow_pictures() {
        use geometry::PictureFit::{Original, Stretch, Zoom};
        let kit = geometry::Kit::read(include_bytes!("../assets/cabinets/furnishings.bin")).unwrap();
        for aspect in [9. / 16., 4. / 3., 16. / 9., 2.4, 3.8] {
            let mesh = geometry::Mesh::build(&kit, 10, true, aspect, false, &[], 5).unwrap();
            let [x, y, z, w, h] = mesh.plane;
            assert_eq!(w, 1.67);
            let panel = w / h;
            assert!((panel - aspect.max(16. / 9.)).abs() < 1e-5);
            let [u, v] = Original.scale_for_screen(aspect, panel);
            assert!((panel * v / u - aspect).abs() < 1e-5);
            if aspect < panel - 0.001 {
                assert!(u > 1. && v == 1.);
                let [u, v] = Zoom.scale_for_screen(aspect, panel);
                assert!(u == 1. && v < 1.);
                assert!((panel * v / u - aspect).abs() < 1e-5);
            }
            assert_eq!(Stretch.scale_for_screen(aspect, panel), [1.; 2]);
            let c = camera::Camera::new(5, geometry::seat(5), [0.; 2], 16. / 9., 1., true, mesh.plane);
            for sign in [-1., 1.] {
                let [px, py, d] = c.project(
                    [x + sign * w / 2., y + 0.722 + sign * h / 2., z + geometry::cabinet_z(5)],
                    1., 1.,
                );
                // Use the lounge lens at the sofa, including for scope films.
                // The TV stays the same width without zooming in to fill the view.
                let seated_width = w * 1.11 / (2. * (c.eye[2] - z - geometry::cabinet_z(5)));
                assert!((0.40..0.50).contains(&seated_width));
                assert!((px / d - (0.5 + sign * seated_width / 2.)).abs() < 0.001);
                assert!((0.049..0.951).contains(&(py / d)));
            }
        }
    }

    #[test]
    fn every_selection_has_an_in_bounds_screen_and_shared_name() {
        for kind in 0..catalog::TELEVISIONS.len() as u32 {
            assert!(bluefin_room_label(kind).len > 0);
            for (width, height) in [(390., 844.), (1920., 1080.), (1024., 768.)] {
                let r = bluefin_room_seat(kind, width, height, false);
                assert!(
                    r.w > 0.
                        && r.h > 0.
                        && r.x >= 0.
                        && r.y >= 0.
                        && r.x + r.w <= width
                        && r.y + r.h <= height
                );
            }
        }
    }
    #[test]
    fn moving_to_the_tv_seat_keeps_the_receiver_powered() {
        let mut scene = Scene {
            fixture_fades: Default::default(),
            manual_fade: Default::default(),
            rendered_light: None,
            fading: false,
            rendered_bulbs: Cell::new(Default::default()),
            bulbs: Default::default(),
            frame: Frame {
                time: 4.2,
                rate: 1.,
                ..Frame::default()
            },
            controls_changed: Cell::new(true),
            spin: Cell::new(0.),
            curve: Cell::new(true),
            lines: Cell::new(true),
            manhattan: Cell::new((i64::MIN, [0.; geometry::sky::WORDS])),
            site: None,
            start: 0.,
            curtains: Default::default(),
        };
        for kind in catalog::TV_ORDER {
            scene.frame.kind = kind as u32;
            scene.frame.flags = 4096;
            let power = scene.transport_state()[1];
            let levels = scene.instruments();
            assert_eq!(power, if kind == 2 { 0. } else { 1. });
            scene.frame.flags = 0;
            assert_eq!(scene.transport_state()[1], power);
            assert_eq!(scene.instruments(), levels);
            if !scene.theater() {
                assert!(levels[0] + levels[1] > 0.);
            }
            scene.frame.rate = 0.;
            assert_eq!(scene.transport_state()[1], power);
            assert_eq!(&scene.instruments()[..2], &[0., 0.]);
            scene.frame.rate = 1.;
        }
    }
    #[test]
    fn room_material_shader_parses_and_validates() {
        let source = include_str!("../src/space/interior.wgsl");
        let module = g::naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
        g::naga::valid::Validator::new(
            g::naga::valid::ValidationFlags::all(),
            g::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
    }

    #[test]
    fn room_shader_fits_apple_family_limits() {
        let shader = include_str!("../src/space/interior.wgsl");
        let outputs = shader
            .split("struct Vertex {")
            .nth(1)
            .unwrap()
            .split('}')
            .next()
            .unwrap();
        let limit = g::Limits::downlevel_defaults().max_inter_stage_shader_variables;
        for var in outputs.split("@location(").skip(1) {
            assert!(var.split(')').next().unwrap().parse::<u32>().unwrap() < limit);
        }
    }
}

/// Produce only the device triangles, in the same local frame as the GPU pass.
/// The live listener, world and reflection indices belong to different draws.
#[cfg(test)]
#[test]
#[ignore = "exports offline lighting assets to BLUEFIN_DEVICES"]
fn export_room_devices() {
    let folder = PathBuf::from(std::env::var_os("BLUEFIN_DEVICES").unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    let kit = geometry::Kit::read(include_bytes!("../assets/cabinets/furnishings.bin")).unwrap();
    let tv = include_bytes!("../assets/cabinets/heritage.bin");
    let mesh_len = u32::from_le_bytes(tv[4..8].try_into().unwrap()) as usize;
    std::fs::write(folder.join("Heritage.webp"), &tv[8 + mesh_len..]).unwrap();
    std::fs::write(folder.join("Atlas.webp"), kit.texture).unwrap();
    std::fs::write(folder.join("Hardware.webp"), kit.hardware).unwrap();
    // Export one assembled rig per interior, including the resident hi-fi.
    for (screen, kind) in catalog::TV_ORDER
        .iter()
        .map(|&k| (true, k))
        .chain([(false, 1)])
    {
        let id = geometry::era(screen, kind);
        let ratio = match id {
            0 | 1 => 4. / 3.,
            4 => 4.50 / 2.28,
            _ => 16. / 9.,
        };
        let mesh = geometry::Mesh::build(&kit, kind, screen, ratio, false, tv, id).unwrap();
        let offset = |v: i32| usize::try_from(v).unwrap() * geometry::STRIDE;
        let data = &mesh.data[offset(mesh.split)..offset(mesh.actor)];
        assert!(!data.is_empty() && data.len() % (geometry::STRIDE * 3) == 0);
        std::fs::write(
            folder.join(format!(
                "{id}-{}_{kind:02}.bfv",
                if screen { "TV" } else { "Radio" }
            )),
            data,
        )
        .unwrap();
    }
}
