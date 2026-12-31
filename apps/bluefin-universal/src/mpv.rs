//! Narrow libmpv client/render ABI adapter. GL tickets lease a live core to the
//! current-context UI owner; software fallback uses one bounded latest frame.
mod screen;
use crate::{playback::Quality, protocol::Result};
use libloading::Library;
use std::{
    ffi::{CString, c_char, c_int, c_void},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[repr(C)]
pub(crate) struct Param {
    pub kind: c_int,
    pub data: *mut c_void,
}
#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    userdata: u64,
    data: *mut c_void,
}
#[repr(C)]
struct EndFile {
    reason: c_int,
    error: c_int,
    playlist_entry_id: i64,
    playlist_insert_id: i64,
    playlist_insert_num_entries: c_int,
}
// mpv_render_frame_info from render.h. The renderer can request an
// initial clear or redraw before the first decoded frame is available.
#[derive(Default)]
#[repr(C)]
struct RenderFrameInfo {
    flags: u64,
    target_time: i64,
}
impl RenderFrameInfo {
    fn fresh(&self) -> bool {
        const PRESENT: u64 = 1;
        const REDRAW: u64 = 2;
        const REPEAT: u64 = 4;
        self.flags & (PRESENT | REDRAW | REPEAT) == PRESENT
    }
}

#[test]
fn installed_codec_module_survives_the_last_client() {
    let api = match Api::load() {
        Ok(api) => api,
        // Headless builds can omit the optional system decoder. An explicit
        // library path in the playback suite must always resolve.
        Err(_) if std::env::var_os("BLUEFIN_MPV_LIBRARY").is_none() => return,
        Err(error) => panic!("{error}"),
    };
    let module = Arc::downgrade(&api);
    drop(api);
    let retained = module.upgrade().expect("codec module was unloaded");
    let next = std::thread::spawn(Api::load).join().unwrap().unwrap();
    assert!(Arc::ptr_eq(&retained, &next));
}

#[test]
fn only_new_remote_pictures_renew_input() {
    let new_picture = |flags| RenderFrameInfo { flags, target_time: 0 }.fresh();
    assert!([0, 2, 3, 5, 7, 11, 13].into_iter().all(|flags| !new_picture(flags)));
    assert!([1, 9].into_iter().all(new_picture));
}

type Handle = *mut c_void;
pub(crate) struct Api {
    _library: Library,
    create: unsafe extern "C" fn() -> Handle,
    initialize: unsafe extern "C" fn(Handle) -> c_int,
    option: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    command: unsafe extern "C" fn(Handle, *const *const c_char) -> c_int,
    get: unsafe extern "C" fn(Handle, *const c_char, c_int, *mut c_void) -> c_int,
    free: unsafe extern "C" fn(*mut c_void),
    wait: unsafe extern "C" fn(Handle, f64) -> *const Event,
    request_log: unsafe extern "C" fn(Handle, *const c_char) -> c_int,
    destroy: unsafe extern "C" fn(Handle),
    pub render_create: unsafe extern "C" fn(*mut Handle, Handle, *mut Param) -> c_int,
    render_info: unsafe extern "C" fn(Handle, Param) -> c_int,
    pub render_update: unsafe extern "C" fn(Handle) -> u64,
    set_update_callback: unsafe extern "C" fn(
        Handle, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void,
    ),
    pub render: unsafe extern "C" fn(Handle, *mut Param) -> c_int,
    pub render_free: unsafe extern "C" fn(Handle),
}
// The update callback may run inside mpv with its internal locks held.
// Only signal the owning worker. A wake before park is retained, and a
// burst of updates needs just one render of the latest available image.
unsafe extern "C" fn signal_render(opaque: *mut c_void) {
    // SAFETY: SoftwareRenderer retains this allocation until unregister
    // and context destruction have completed, including during unwinding.
    unsafe { (&*opaque.cast::<std::thread::Thread>()).unpark() };
}

struct SoftwareRenderer<'a> {
    api: &'a Api,
    context: Handle,
    worker: Box<std::thread::Thread>,
}

impl<'a> SoftwareRenderer<'a> {
    /// The caller transfers exclusive ownership of a live software context.
    unsafe fn take(api: &'a Api, context: Handle) -> Self {
        let owner = Self { api, context, worker: Box::new(std::thread::current()) };
        let opaque = std::ptr::from_ref(&*owner.worker).cast_mut().cast();
        // SAFETY: The box is stable even if this owner moves. Register only
        // after initialization because registration itself can signal work.
        unsafe { (api.set_update_callback)(context, Some(signal_render), opaque) };
        owner
    }
}

impl Drop for SoftwareRenderer<'_> {
    fn drop(&mut self) {
        // SAFETY: This worker owns the context until its thread joins. The
        // client cannot terminate the core while this destructor runs.
        unsafe {
            (self.api.set_update_callback)(self.context, None, std::ptr::null_mut());
            (self.api.render_free)(self.context);
        }
    }
}

impl Api {
    fn load() -> Result<Arc<Self>> {
        // Codec workers and process-wide finalizers can outlive the last
        // client. Pin the first working module for probes, playback and
        // Remote alike. Decoder handles and render targets remain per client.
        static INSTALLED: std::sync::OnceLock<Arc<Api>> = std::sync::OnceLock::new();
        if let Some(api) = INSTALLED.get() {
            return Ok(Arc::clone(api));
        }
        // Failed loads must remain retryable. If another loader wins this
        // race its library reference is already pinned before ours drops.
        let api = Self::open()?;
        Ok(Arc::clone(INSTALLED.get_or_init(|| api)))
    }

    fn open() -> Result<Arc<Self>> {
        let candidates = if let Ok(path) = std::env::var("BLUEFIN_MPV_LIBRARY") {
            vec![path]
        } else {
            #[cfg(target_os = "windows")]
            let names = vec!["mpv-2.dll", "libmpv-2.dll"];
            #[cfg(target_os = "macos")]
            let names = vec!["libmpv.2.dylib", "libmpv.dylib"];
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            let names = vec!["libmpv.so.2", "libmpv.so"];
            names.into_iter().map(str::to_owned).collect()
        };
        for path in candidates {
            // SAFETY: load only an operator-installed compatible libmpv library.
            // Each symbol has its published client.h/render.h ABI signature.
            unsafe {
                let Ok(library) = Library::new(path) else {
                    continue;
                };
                macro_rules! sym {
                    ($name:literal) => {
                        *library
                            .get(concat!($name, "\0").as_bytes())
                            .map_err(|_| "Installed libmpv lacks the required client/render API")?
                    };
                }
                let api = Self {
                    create: sym!("mpv_create"),
                    initialize: sym!("mpv_initialize"),
                    option: sym!("mpv_set_option_string"),
                    command: sym!("mpv_command"),
                    get: sym!("mpv_get_property"),
                    free: sym!("mpv_free"),
                    wait: sym!("mpv_wait_event"),
                    request_log: sym!("mpv_request_log_messages"),
                    destroy: sym!("mpv_terminate_destroy"),
                    render_create: sym!("mpv_render_context_create"),
                    render_info: sym!("mpv_render_context_get_info"),
                    render_update: sym!("mpv_render_context_update"),
                    set_update_callback: sym!("mpv_render_context_set_update_callback"),
                    render: sym!("mpv_render_context_render"),
                    render_free: sym!("mpv_render_context_free"),
                    _library: library,
                };
                return Ok(Arc::new(api));
            }
        }
        Err("Embedded playback needs libmpv 0.35 or newer. Install a compatible licensed libmpv and its codec dependencies; BLUEFIN_MPV_LIBRARY can select it.".into())
    }
    fn option(&self, h: Handle, name: &str, value: &str) -> Result<()> {
        let n = CString::new(name).map_err(|_| "Invalid media option")?;
        let v = CString::new(value).map_err(|_| "Invalid media value")?;
        // SAFETY: live handle; C strings live throughout the call and mpv copies them.
        if unsafe { (self.option)(h, n.as_ptr(), v.as_ptr()) } < 0 {
            Err(format!("libmpv rejected option {name}"))
        } else {
            Ok(())
        }
    }
    fn command(&self, h: Handle, args: &[&str]) -> Result<()> {
        let strings: Vec<CString> = args
            .iter()
            .map(|s| CString::new(*s))
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| "Invalid media command")?;
        let mut pointers: Vec<_> = strings.iter().map(|s| s.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: null-terminated argument array and live handle, on control thread.
        if unsafe { (self.command)(h, pointers.as_ptr()) } < 0 {
            Err("Embedded media command failed".into())
        } else {
            Ok(())
        }
    }
    fn number(&self, h: Handle, name: &str) -> Option<f64> {
        let n = CString::new(name).ok()?;
        let mut value = 0.0f64;
        // SAFETY: MPV_FORMAT_DOUBLE=5 writes one f64 to the provided pointer.
        (unsafe { (self.get)(h, n.as_ptr(), 5, (&mut value as *mut f64).cast()) } >= 0)
            .then_some(value)
    }
    fn text(&self, h: Handle, name: &str) -> String {
        let name = CString::new(name).unwrap();
        let mut value: *mut c_char = std::ptr::null_mut();
        // SAFETY: MPV_FORMAT_STRING writes an allocated C string. Copy it and
        // release exactly once through the same loaded mpv library's allocator.
        unsafe {
            if (self.get)(h, name.as_ptr(), 1, (&mut value as *mut *mut c_char).cast()) < 0
                || value.is_null()
            {
                return String::new();
            }
            let text = std::ffi::CStr::from_ptr(value)
                .to_string_lossy()
                .into_owned();
            (self.free)(value.cast());
            text
        }
    }
    fn flag(&self, h: Handle, name: &str) -> bool {
        let n = CString::new(name).unwrap();
        let mut value = 0i32;
        // SAFETY: MPV_FORMAT_FLAG=3 writes one int to the provided pointer.
        unsafe { (self.get)(h, n.as_ptr(), 3, (&mut value as *mut i32).cast()) >= 0 && value != 0 }
    }

    fn quality(&self, h: Handle) -> Quality {
        // current-tracks follows the selected streams even when the first
        // track differs, or a transcode renumbers or replaces the source.
        let rate = |declared, measured| {
            [declared, measured].into_iter().find_map(|name| {
                self.number(h, name)
                    .filter(|v| v.is_finite() && *v >= 1.)
                    .map(|v| v.round() as u64)
            })
        };
        let mut q = Quality {
            audio_codec: self.text(h, "current-tracks/audio/codec"),
            ..Default::default()
        };
        if !q.audio_codec.is_empty() {
            q.audio_index = self
                .number(h, "current-tracks/audio/ff-index")
                .map(|n| n as i32);
            q.audio_bitrate = rate("current-tracks/audio/demux-bitrate", "audio-bitrate");
        }
        if !self.flag(h, "current-tracks/video/albumart")
            && !self.flag(h, "current-tracks/video/image")
        {
            q.video_codec = self.text(h, "current-tracks/video/codec");
            if !q.video_codec.is_empty() {
                q.video_index = self
                    .number(h, "current-tracks/video/ff-index")
                    .map(|n| n as i32);
                q.video_bitrate = rate("current-tracks/video/demux-bitrate", "video-bitrate");
            }
        }
        q
    }
}
#[derive(Clone, Default)]
pub struct Snapshot {
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub loaded: bool,
    pub eof: bool,
    pub failed: bool,
    pub stopped: bool,
    pub error: Option<String>,
    pub audio_decoded: bool,
    pub video_decoded: bool,
    pub source_size: [usize; 2],
    pub display_size: [usize; 2],
    pub audio_rate: usize,
    pub audio_channels: usize,
    pub sing_unavailable: bool,
    pub codec: String,
    pub quality: Quality,
    pub hwdec: String,
    pub source_transfer: String,
    pub output_transfer: String,
    pub render_path: String,
    pub tone_mapped: bool,
}

// Probe the installed build once, off the renderer thread. Neither a codec
// name nor the input channel count proves passthrough or HDMI support.
pub(crate) fn decoders() -> Option<&'static std::collections::HashSet<String>> {
    static CODECS: std::sync::OnceLock<Option<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    CODECS.get_or_init(|| {
        let api = Api::load().ok()?;
        // SAFETY: this private handle never loads media, opens a renderer or
        // crosses threads. The loaded library outlives its destruction.
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return None;
        }
        let codecs = (|| {
            for (key, value) in [("config", "no"), ("terminal", "no"),
                ("load-scripts", "no"), ("vo", "null"), ("ao", "null")] {
                api.option(handle, key, value).ok()?;
            }
            // SAFETY: the handle is live, configured and not initialized.
            if unsafe { (api.initialize)(handle) } < 0 {
                return None;
            }
            let entries: Vec<serde_json::Value> =
                serde_json::from_str(&api.text(handle, "decoder-list")).ok()?;
            let names: std::collections::HashSet<_> = entries.iter()
                .filter_map(|v| v["codec"].as_str().map(str::to_owned)).collect();
            (!names.is_empty()).then_some(names)
        })();
        // SAFETY: the private handle is no longer in use.
        unsafe { (api.destroy)(handle) };
        codecs
    }).as_ref()
}

/// Preserve display aspect and bound both axes and total pixel allocation (4K SDR).
pub fn render_size(width: f64, height: f64) -> Option<[usize; 2]> {
    if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0 {
        return None;
    }
    let scale = (4096.0 / width).min(2160.0 / height).min(1.0);
    Some([
        (width * scale).round().max(1.0) as usize,
        (height * scale).round().max(1.0) as usize,
    ])
}

// Keep linear-light processing in float until tone mapping and gamut conversion
// finish. Explicit BT.709 output tags prevent a later scaler treating SDR as HDR.
const SOFTWARE_HDR_FILTER: &str = "@bluefin-hdr:lavfi=[zscale=t=linear:npl=100,format=gbrpf32le,tonemap=tonemap=mobius:desat=2,zscale=p=bt709:t=iec61966-2-1:r=full,format=gbrp]";

// A ticket is a lease, not a transferable render context. The decoder owns the
// core and library until the GL owner acknowledges retirement (phase 3). Only
// render_context_create reads address; no client API is called by the GL owner.
pub(crate) struct GlTicket {
    pub address: usize,
    pub api: Arc<Api>,
    pub phase: std::sync::atomic::AtomicU8,
    pub stop: Arc<AtomicBool>,
    pub error: Mutex<Option<String>>,
}
static GL_ENABLED: AtomicBool = AtomicBool::new(false);
static GL_TICKETS: Mutex<Vec<std::sync::Weak<GlTicket>>> = Mutex::new(Vec::new());
pub(crate) fn tone_maps_hdr() -> bool {
    GL_ENABLED.load(Ordering::Acquire)
}
pub fn enable_gl(enabled: bool) {
    GL_ENABLED.store(enabled, Ordering::Release);
}
pub fn gl_active() -> bool {
    GL_TICKETS
        .lock()
        .unwrap()
        .iter()
        .filter_map(|t| t.upgrade())
        .any(|t| t.phase.load(Ordering::Acquire) == 2)
}
pub(crate) fn gl_tickets() -> Vec<Arc<GlTicket>> {
    let mut tickets = GL_TICKETS.lock().unwrap();
    tickets.retain(|t| t.strong_count() > 0);
    tickets.iter().filter_map(|t| t.upgrade()).collect()
}
pub struct Frame {
    pub rgba: Vec<u8>,
    pub size: [usize; 2],
}

// libmpv writes rgb0 into aligned words. Set alpha while copying out of
// the reusable render buffer. Flattening the byte arrays reuses their storage.
fn opaque_rgba(buffer: &[u32]) -> Vec<u8> {
    const ALPHA: u32 = u32::from_ne_bytes([0, 0, 0, 255]);
    buffer
        .iter()
        .map(|pixel| (pixel | ALPHA).to_ne_bytes())
        .collect::<Vec<_>>()
        .into_flattened()
}

#[test]
fn software_frame_preserves_rgb_and_replaces_padding() {
    let pixels = [
        u32::from_ne_bytes([7, 32, 11, 0]),
        u32::from_ne_bytes([21, 40, 19, 98]),
    ];
    assert_eq!(opaque_rgba(&pixels), [7, 32, 11, 255, 21, 40, 19, 255]);
    assert!(opaque_rgba(&[]).is_empty());
}

pub enum Command {
    Pause(bool),
    Seek(f64),
    Volume(f64),
    ReduceCenter(f64),
    Stop,
}
pub struct Decoder {
    commands: mpsc::Sender<Command>,
    state: Arc<Mutex<Snapshot>>,
    frames: Arc<Mutex<Option<Frame>>>,
    stop: Arc<AtomicBool>,
}
#[derive(Debug)]
pub struct StartupError {
    pub message: String,
    /// True only when the control thread has acknowledged core/render retirement.
    pub retired: bool,
}
impl Decoder {
    pub fn start(url: String, position: f64, headless_audio: bool, hls: bool) -> Result<Self> {
        Self::start_with_cancellation(
            url,
            position,
            headless_audio,
            hls,
            Arc::new(AtomicBool::new(false)),
        )
        .map_err(|error| error.message)
    }
    pub fn start_with_cancellation(
        url: String,
        position: f64,
        headless_audio: bool,
        hls: bool,
        stop: Arc<AtomicBool>,
    ) -> std::result::Result<Self, StartupError> {
        Self::start_configured(url, position, headless_audio, hls, false, stop)
    }
    pub(crate) fn start_configured(
        url: String,
        position: f64,
        headless_audio: bool,
        hls: bool,
        start_paused: bool,
        stop: Arc<AtomicBool>,
    ) -> std::result::Result<Self, StartupError> {
        Self::start_source(url, position, headless_audio, hls, start_paused, stop, None)
    }
    /// Decode the fixed 720p SDR screen negotiated by the desktop client.
    /// Each packet contains an in-memory Matroska header or live cluster.
    pub fn screen(input: mpsc::Receiver<Vec<u8>>) -> Result<Self> {
        Self::start_source(
            "bluefindesk://screen".into(),
            0.,
            false,
            false,
            false,
            Arc::new(AtomicBool::new(false)),
            Some(screen::Source::new(input)),
        )
        .map_err(|e| e.message)
    }
    fn start_source(
        url: String,
        position: f64,
        headless_audio: bool,
        hls: bool,
        start_paused: bool,
        stop: Arc<AtomicBool>,
        screen: Option<Box<screen::Source>>,
    ) -> std::result::Result<Self, StartupError> {
        let realtime = screen.is_some();
        // GPUI Remote consumes CPU-readable frames. Never submit a GL lease
        // to an unrelated player even if it enabled the shared GL renderer.
        let gpu_renderer = !realtime && GL_ENABLED.load(Ordering::Acquire);
        if stop.load(Ordering::Acquire) {
            return Err(StartupError {
                message: "Playback preparation canceled".into(),
                retired: true,
            });
        }
        let api = Api::load().map_err(|message| StartupError {
            message,
            retired: true,
        })?;
        let state = Arc::new(Mutex::new(Snapshot {
            paused: start_paused,
            ..Snapshot::default()
        }));
        let frames = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let shared = state.clone();
        let pixels = frames.clone();
        let end = stop.clone();
        std::thread::spawn(move || {
            // SAFETY: handle is created, initialized and destroyed on this thread.
            let handle = unsafe { (api.create)() };
            if handle.is_null() {
                let _ = ready_tx.send(Err("libmpv could not initialize".into()));
                return;
            }
            let mut gpu = None;
            let setup = (|| -> Result<Handle> {
                for (key, value) in [
                    ("config", "no"),
                    ("terminal", "no"),
                    ("msg-level", "all=no"),
                    ("load-scripts", "no"),
                    ("ytdl", "no"),
                    ("input-default-bindings", "no"),
                    ("input-vo-keyboard", "no"),
                    ("vo", "libmpv"),
                    // Apply before loadfile. A mix switch while paused must
                    // never play an audible frame before our first poll.
                    ("pause", if start_paused { "yes" } else { "no" }),
                    ("video-timing-offset", "0"),
                    // Negotiate PCM layout with the active output. Retain the
                    // system's stereo fallback if no route layout is known.
                    ("audio-channels", "auto-safe"),
                    (
                        "hwdec",
                        if gpu_renderer {
                            "auto-safe"
                        } else {
                            // The software renderer needs CPU-readable frames.
                            // Ask mpv to copy them back when a decoder supports it.
                            "auto-copy-safe"
                        },
                    ),
                    ("network-timeout", "10"),
                    ("cache", "yes"),
                    // Seconds are a ceiling, not a startup requirement. Leave
                    // enough space for bitrate peaks on high-quality originals.
                    ("demuxer-readahead-secs", "12"),
                    ("demuxer-max-bytes", "64MiB"),
                    ("demuxer-max-back-bytes", "64MiB"),
                    ("access-references", if hls { "yes" } else { "no" }),
                    (
                        "demuxer-lavf-o",
                        "protocol_whitelist=[http,tcp,crypto,data]",
                    ),
                ] {
                    api.option(handle, key, value)?;
                }
                // This handle opens one item. Give the demuxer the relative
                // bookmark before loadfile so playback never starts at zero
                // while waiting for a later FILE_LOADED event to issue a seek.
                if position.is_finite() && position > 0.0 {
                    api.option(handle, "start", &format!("{position:.6}"))?;
                }
                if realtime {
                    for (key, value) in [
                        ("cache", "no"),
                        ("stream-buffer-size", "65536"),
                        ("demuxer", "+mkv"),
                        ("demuxer-readahead-secs", "0.1"),
                        ("demuxer-max-bytes", "2MiB"),
                        ("demuxer-max-back-bytes", "0"),
                        ("vd-lavc-threads", "1"),
                        ("audio-buffer", "0.04"),
                        ("untimed", "yes"),
                        ("interpolation", "no"),
                        ("keep-open", "no"),
                    ] {
                        api.option(handle, key, value)?;
                    }
                }
                if hls {
                    api.option(handle, "demuxer-lavf-format", "hls")?;
                }
                if gpu_renderer {
                    api.option(handle, "target-prim", "bt.709")?;
                    api.option(handle, "target-trc", "srgb")?;
                    api.option(handle, "tone-mapping", "bt.2390")?;
                }
                if std::env::var_os("BLUEFIN_TEST_MPV_LOG").is_some() {
                    api.option(handle, "msg-level", "all=debug")?;
                    unsafe {
                        (api.request_log)(handle, c"debug".as_ptr());
                    }
                }
                if headless_audio {
                    api.option(handle, "ao", "null")?;
                    // The null sink otherwise emulates a 200 ms hardware queue
                    // and still subtracts it from paused audio-only seeks.
                    api.option(handle, "ao-null-buffer", "0.02")?;
                }
                // SAFETY: handle is live and not initialized yet.
                if unsafe { (api.initialize)(handle) } < 0 {
                    return Err("libmpv initialization failed".into());
                }
                if let Some(source) = &screen {
                    source.register(&api, handle)?;
                }
                if gpu_renderer {
                    let ticket = Arc::new(GlTicket {
                        address: handle as usize,
                        api: api.clone(),
                        phase: std::sync::atomic::AtomicU8::new(0),
                        stop: end.clone(),
                        error: Mutex::new(None),
                    });
                    GL_TICKETS.lock().unwrap().push(Arc::downgrade(&ticket));
                    // A GL owner normally claims on its next draw. Only the
                    // unclaimed ticket can expire, never an active GL setup.
                    let deadline = std::time::Instant::now() + Duration::from_millis(850);
                    loop {
                        let phase = ticket.phase.load(Ordering::Acquire);
                        if phase == 2 {
                            gpu = Some(ticket);
                            return Ok(std::ptr::null_mut());
                        }
                        if phase == 4 || phase == 3 {
                            break;
                        }
                        if (end.load(Ordering::Acquire) || std::time::Instant::now() > deadline)
                            && ticket
                                .phase
                                .compare_exchange(0, 4, Ordering::AcqRel, Ordering::Acquire)
                                .is_ok()
                        {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    if end.load(Ordering::Acquire) {
                        return Err("Playback preparation canceled".into());
                    }
                    api.option(handle, "hwdec", "no")?;
                }
                let mut render = std::ptr::null_mut();
                let mut params = [
                    Param {
                        kind: 1,
                        data: c"sw".as_ptr().cast_mut().cast(),
                    },
                    Param {
                        kind: 0,
                        data: std::ptr::null_mut(),
                    },
                ];
                // SAFETY: render API copies parameter values. Software backend
                // needs no platform display or GL context.
                if unsafe { (api.render_create)(&mut render, handle, params.as_mut_ptr()) } < 0 {
                    return Err("libmpv software video renderer unavailable".into());
                }
                Ok(render)
            })();
            let render = match setup {
                Ok(r) => r,
                Err(e) => {
                    unsafe { (api.destroy)(handle) };
                    shared.lock().unwrap().stopped = true;
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            let renderer_api = api.clone();
            let renderer_end = end.clone();
            let render_address = render as usize;
            let render_state = shared.clone();
            let renderer = (!render.is_null()).then(|| {
                std::thread::spawn(move || {
                    // SAFETY: only this thread uses the newly created software
                    // context and the core is retained until we join.
                    let owner = unsafe { SoftwareRenderer::take(&renderer_api, render_address as Handle) };
                    let render = owner.context;
                    // u32 allocation guarantees the required four-byte pixel alignment.
                    let mut buffer = Vec::<u32>::new();
                    let mut size = [0i32, 0i32];
                    let mut stride = 0usize;
                    let mut block = 0i32;
                    while !renderer_end.load(Ordering::Acquire) {
                        // SAFETY: exclusive render API thread, context remains live
                        // until this thread has joined; destination has exact capacity.
                        unsafe {
                            let source = if realtime {
                                [1280, 720]
                            } else {
                                render_state.lock().unwrap().display_size
                            };
                            if let Some(dimensions) =
                                render_size(source[0] as f64, source[1] as f64)
                            {
                                size = [dimensions[0] as i32, dimensions[1] as i32];
                                stride = dimensions[0] * 4;
                                buffer.resize(dimensions[0] * dimensions[1], 0);
                            } else {
                                // Reconfiguration may temporarily withdraw the
                                // surface until HDR conversion is ready.
                                buffer.clear();
                            }
                            if !buffer.is_empty() && (renderer_api.render_update)(render) & 1 != 0 {
                                // Even redraws must be rendered. Only a new picture
                                // can advance the live viewer or allow remote input.
                                let fresh = !realtime || {
                                    let mut info = RenderFrameInfo::default();
                                    let next_frame = Param {
                                        kind: 11, // MPV_RENDER_PARAM_NEXT_FRAME_INFO
                                        data: std::ptr::from_mut(&mut info).cast(),
                                    };
                                    (renderer_api.render_info)(render, next_frame) >= 0
                                        && info.fresh()
                                };
                                let mut params = [
                                    Param {
                                        kind: 17,
                                        data: size.as_mut_ptr().cast(),
                                    },
                                    Param {
                                        kind: 18,
                                        data: c"rgb0".as_ptr().cast_mut().cast(),
                                    },
                                    Param {
                                        kind: 19,
                                        data: (&mut stride as *mut usize).cast(),
                                    },
                                    Param {
                                        kind: 20,
                                        data: buffer.as_mut_ptr().cast(),
                                    },
                                    Param {
                                        kind: 12,
                                        data: (&mut block as *mut i32).cast(),
                                    },
                                    Param {
                                        kind: 0,
                                        data: std::ptr::null_mut(),
                                    },
                                ];
                                if (renderer_api.render)(render, params.as_mut_ptr()) >= 0 && fresh
                                {
                                    if realtime {
                                        render_state.lock().unwrap().video_decoded = true;
                                    }
                                    let rgba = opaque_rgba(&buffer);
                                    *pixels.lock().unwrap() = Some(Frame {
                                        rgba,
                                        size: [size[0] as usize, size[1] as usize],
                                    });
                                }
                            }
                        }
                        // Frame arrivals wake immediately. Size changes and
                        // shutdown may happen without a decoder notification.
                        std::thread::park_timeout(Duration::from_millis(20));
                    }
                })
            });
            let load = if end.load(Ordering::Acquire) {
                Err("Playback preparation canceled".into())
            } else {
                api.command(handle, &["loadfile", &url])
            };
            let startup_error = load.err();
            if startup_error.is_some() {
                end.store(true, Ordering::Release);
            } else {
                let _ = ready_tx.send(Ok(()));
            }
            let mut reducing_center = false;
            let mut next_quality = Instant::now();
            let mut software_transfer = String::new();
            let mut software_tone_mapped = false;
            while !end.load(Ordering::Acquire) {
                for command in rx.try_iter() {
                    let result = match command {
                        Command::Pause(p) => {
                            api.option(handle, "pause", if p { "yes" } else { "no" })
                        }
                        Command::Seek(s) => api
                            .command(handle, &["seek", &s.max(0.0).to_string(), "absolute+exact"]),
                        Command::Volume(v) => {
                            api.option(handle, "volume", &v.clamp(0.0, 100.0).to_string())
                        }
                        Command::ReduceCenter(amount) => {
                            // A missing libavfilter must not terminate the song. Remove only
                            // Bluefin's own named filter, preserving any other audio processing.
                            if reducing_center {
                                reducing_center = api
                                    .command(handle, &["af", "remove", "@bluefin-sing"])
                                    .is_err();
                            }
                            let stereo =
                                api.number(handle, "audio-params/channel-count") == Some(2.0);
                            if amount > 0.0 && stereo && !reducing_center {
                                let cross = amount.clamp(0.0, 1.0) * 0.5;
                                let keep = 1.0 - cross;
                                let filter = format!(
                                    "@bluefin-sing:lavfi=[pan=stereo|c0={keep:.5}*c0-{cross:.5}*c1|c1={keep:.5}*c1-{cross:.5}*c0]"
                                );
                                reducing_center =
                                    api.command(handle, &["af", "add", &filter]).is_ok();
                            }
                            shared.lock().unwrap().sing_unavailable =
                                reducing_center != (amount > 0.0);
                            Ok(())
                        }
                        Command::Stop => {
                            end.store(true, Ordering::Release);
                            Ok(())
                        }
                    };
                    if let Err(e) = result {
                        shared.lock().unwrap().error = Some(e);
                    }
                }
                loop {
                    // SAFETY: event pointer belongs to mpv until next wait call;
                    // copy fields now and never retain borrowed event memory.
                    let event = unsafe { &*(api.wait)(handle, 0.0) };
                    if event.id == 0 {
                        break;
                    }
                    if event.id == 2
                        && !event.data.is_null()
                        && std::env::var_os("BLUEFIN_TEST_MPV_LOG").is_some()
                    {
                        #[repr(C)]
                        struct Log {
                            prefix: *const c_char,
                            level: *const c_char,
                            text: *const c_char,
                        }
                        let log = unsafe { &*event.data.cast::<Log>() };
                        if !log.text.is_null() {
                            eprint!(
                                "{}",
                                unsafe { std::ffi::CStr::from_ptr(log.text) }.to_string_lossy()
                            );
                        }
                    }
                    if realtime && event.id == 21 { // MPV_EVENT_PLAYBACK_RESTART
                        let method = api.text(handle, "hwdec-current");
                        shared.lock().unwrap().hwdec = method;
                    }
                    if event.id == 8 {
                        shared.lock().unwrap().loaded = true;
                    }
                    if event.id == 7 && !event.data.is_null() {
                        let end_file = unsafe { &*event.data.cast::<EndFile>() };
                        let reason = end_file.reason;
                        let mut s = shared.lock().unwrap();
                        s.eof = reason == 0;
                        s.failed = reason == 4;
                        if s.failed {
                            s.error = Some(format!(
                                "Native decoder could not play this media, libmpv error {}",
                                end_file.error
                            ));
                        }
                    }
                }
                // Live sessions have a fixed SDR surface, with no item, track
                // selection, quality or timeline to poll on the control thread.
                if realtime {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                // Synchronous client operations may stall. Never hold a mutex
                // read by the UI/render owner across any of these calls.
                let duration = api.number(handle, "duration").unwrap_or(0.0);
                let paused = api.flag(handle, "pause");
                let audio_rate = api.number(handle, "audio-params/samplerate");
                let video_width = api.number(handle, "video-params/w");
                // Audio-only time-pos is sampled intermittently by mpv. Its
                // output PTS follows the actual audio clock between updates.
                let position = if video_width.is_none() && audio_rate.is_some() {
                    api.number(handle, "audio-pts")
                        .filter(|s| s.is_finite() && *s >= 0.)
                } else {
                    None
                }
                .or_else(|| api.number(handle, "time-pos"));
                let source_size = [
                    video_width.unwrap_or(0.0) as usize,
                    api.number(handle, "video-params/h").unwrap_or(0.0) as usize,
                ];
                // The software API only converts/scales pixels. Its RGB8
                // destination cannot carry PQ/HLG, and GPU tone-mapping options
                // do not affect it. Install a source-aware conversion before
                // publishing the first render dimensions, including GL fallback.
                let source_transfer = api.text(handle, "video-params/gamma");
                if gpu.is_none()
                    && !source_transfer.is_empty()
                    && source_transfer != software_transfer
                {
                    if software_tone_mapped {
                        let _ = api.command(handle, &["vf", "remove", "@bluefin-hdr"]);
                    }
                    software_tone_mapped = matches!(source_transfer.as_str(), "pq" | "hlg");
                    if software_tone_mapped {
                        if let Err(error) = api.command(handle, &["vf", "add", SOFTWARE_HDR_FILTER])
                        {
                            let mut s = shared.lock().unwrap();
                            s.failed = true;
                            s.error = Some(format!(
                                "HDR conversion is unavailable in this libmpv build: {error}"
                            ));
                            end.store(true, Ordering::Release);
                            continue;
                        }
                    }
                    software_transfer = source_transfer.clone();
                }
                let display_size = render_size(
                    api.number(handle, "video-out-params/dw").unwrap_or(0.0),
                    api.number(handle, "video-out-params/dh").unwrap_or(0.0),
                )
                .unwrap_or([0, 0]);
                let codec = api.text(handle, "video-codec");
                // A rolling packet rate only needs an occasional refresh. Read
                // it on the decoder thread without holding the UI mutex.
                let quality = (Instant::now() >= next_quality
                    && (audio_rate.is_some() || video_width.is_some()))
                .then(|| {
                    next_quality = Instant::now() + Duration::from_millis(500);
                    api.quality(handle)
                });
                let hwdec = api.text(handle, "hwdec-current");
                let output_transfer = api.text(handle, "video-out-params/gamma");
                let display_size = if software_tone_mapped && output_transfer != "srgb" {
                    [0, 0]
                } else {
                    display_size
                };
                let audio_channels = api
                    .number(handle, "audio-params/channel-count")
                    .unwrap_or(0.0) as usize;
                {
                    let mut s = shared.lock().unwrap();
                    s.position = position.unwrap_or(s.position);
                    s.duration = duration;
                    s.paused = paused;
                    s.audio_decoded |= audio_rate.is_some();
                    s.video_decoded |= video_width.is_some();
                    s.source_size = source_size;
                    s.display_size = display_size;
                    s.audio_rate = audio_rate.unwrap_or(0.0) as usize;
                    s.codec = codec;
                    if let Some(quality) = quality {
                        s.quality = quality;
                    }
                    s.hwdec = hwdec;
                    s.source_transfer = source_transfer;
                    s.output_transfer = output_transfer;
                    s.tone_mapped = software_tone_mapped
                        || gpu.is_some() && matches!(s.source_transfer.as_str(), "pq" | "hlg");
                    s.render_path = if gpu.is_some() {
                        "OpenGL RGBA8 SDR"
                    } else {
                        "Software RGBA8"
                    }
                    .into();
                    s.audio_channels = audio_channels;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            // Stop render thread first, then quit. Pending network operations have
            // the read-idle timeout; UI never waits for synchronous destruction.
            end.store(true, Ordering::Release);
            if let Some(renderer) = renderer {
                let _ = renderer.join();
            }
            if let Some(ticket) = gpu {
                if let Some(error) = ticket.error.lock().unwrap().clone() {
                    let mut s = shared.lock().unwrap();
                    s.failed = true;
                    s.error = Some(error);
                }
                while ticket.phase.load(Ordering::Acquire) != 3 {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            let _ = api.command(handle, &["stop"]);
            unsafe { (api.destroy)(handle) };
            shared.lock().unwrap().stopped = true;
            if let Some(error) = startup_error {
                let _ = ready_tx.send(Err(error));
            }
        });
        match ready_rx.recv_timeout(Duration::from_secs(12)) {
            Ok(Ok(())) => Ok(Self {
                commands: tx,
                state,
                frames,
                stop,
            }),
            Ok(Err(e)) => {
                stop.store(true, Ordering::Release);
                Err(StartupError {
                    message: e,
                    retired: true,
                })
            }
            Err(_) => {
                stop.store(true, Ordering::Release);
                let retired = state.lock().unwrap().stopped;
                Err(StartupError {
                    message: "Embedded decoder startup timed out; retirement must be checked"
                        .into(),
                    retired,
                })
            }
        }
    }
    pub fn command(&self, command: Command) {
        let _ = self.commands.send(command);
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().clone()
    }
    pub fn frame(&self) -> Option<Frame> {
        self.frames.lock().unwrap().take()
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Verify decoded audio from a process-owned loopback copy without an audible
/// output, scripts, provider extraction, external references or a GL context.
pub(crate) fn probe_owned_audio(url: &str, canceled: &AtomicBool) -> Result<()> {
    let source = url::Url::parse(url).map_err(|_| "Invalid owned audio probe.")?;
    if source.scheme() != "http"
        || source.host_str() != Some("127.0.0.1")
        || source.port().is_none()
        || !source.username().is_empty()
        || source.password().is_some()
        || source.query().is_some()
        || source.fragment().is_some()
    {
        return Err("The audio probe requires its owned loopback route.".into());
    }
    let api = Api::load()?;
    // SAFETY: this function owns the control thread and destroys this one
    // handle before returning. No renderer or other thread receives it.
    let handle = unsafe { (api.create)() };
    if handle.is_null() {
        return Err("The audio decoder could not initialize.".into());
    }
    struct Probe {
        api: Arc<Api>,
        handle: Handle,
    }
    impl Drop for Probe {
        fn drop(&mut self) {
            let _ = self.api.command(self.handle, &["stop"]);
            // SAFETY: the live handle is owned only by this local probe.
            unsafe {
                (self.api.destroy)(self.handle);
            }
        }
    }
    let _probe = Probe {
        api: api.clone(),
        handle,
    };
    for (name, value) in [
        ("config", "no"),
        ("terminal", "no"),
        ("msg-level", "all=no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("vo", "null"),
        ("ao", "null"),
        ("audio-display", "no"),
        ("cover-art-auto", "no"),
        ("sub-auto", "no"),
        ("audio-file-auto", "no"),
        ("network-timeout", "5"),
        ("cache", "yes"),
        ("demuxer-max-bytes", "2MiB"),
        ("demuxer-max-back-bytes", "1MiB"),
        ("access-references", "no"),
        ("demuxer-lavf-o", "protocol_whitelist=[http,tcp]"),
    ] {
        api.option(handle, name, value)?;
    }
    // SAFETY: the local handle is live and has not been initialized yet.
    if unsafe { (api.initialize)(handle) } < 0 {
        return Err("The audio decoder could not initialize.".into());
    }
    if canceled.load(Ordering::Acquire) {
        return Err("Audio preparation was canceled.".into());
    }
    api.command(handle, &["loadfile", url, "replace"])?;
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if canceled.load(Ordering::Acquire) || std::time::Instant::now() >= deadline {
            return Err("Audio preparation was canceled or the file could not be decoded.".into());
        }
        // SAFETY: mpv owns the event pointer until the next call on this same
        // control thread; no event payload is retained.
        let event = unsafe { (api.wait)(handle, 0.02).as_ref() };
        if event.is_some_and(|event| event.error < 0) {
            return Err("This file could not be decoded as unprotected audio.".into());
        }
        let audio = api
            .number(handle, "audio-params/samplerate")
            .is_some_and(|rate| rate > 0.0);
        let video = api
            .number(handle, "video-params/w")
            .is_some_and(|width| width > 0.0);
        let advanced = api
            .number(handle, "time-pos")
            .is_some_and(|position| position >= 0.01);
        if video {
            return Err("Choose an audio file without a video track.".into());
        }
        if audio && advanced {
            return Ok(());
        }
    }
}
