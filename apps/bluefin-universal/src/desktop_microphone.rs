//! Optional local headphone monitor for the native Linux and Windows players.
//! The audio thread owns both devices. No samples go to the player, network or disk.
#[cfg(feature = "ui")]
use eframe::egui;
use libloading::Library;
use std::{
    ffi::{c_char, c_int, c_void},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub struct Monitor {
    pulse: Option<mpsc::SyncSender<Instant>>,
    unavailable: bool,
    phase: Arc<AtomicU8>,
    gain: Arc<AtomicU8>,
}
impl Default for Monitor {
    fn default() -> Self {
        Self {
            pulse: None,
            unavailable: false,
            phase: Arc::new(AtomicU8::new(0)),
            gain: Arc::new(AtomicU8::new(12)),
        }
    }
}

impl Monitor {
    /// Stop capture immediately when leaving Sing. A stalled foreground
    /// thread also stops capture via the independent audio-thread watchdog.
    pub fn stop(&mut self) {
        self.pulse = None;
        self.phase.store(0, Ordering::Release);
    }

    pub fn active(&self) -> bool {
        self.pulse.is_some() && self.phase.load(Ordering::Acquire) == 2
    }

    pub fn unavailable(&self) -> bool {
        self.unavailable || self.phase.load(Ordering::Acquire) == 3
    }
    pub fn starting(&self) -> bool {
        self.pulse.is_some() && self.phase.load(Ordering::Acquire) == 1
    }
    pub fn level(&self) -> u8 {
        self.gain.load(Ordering::Acquire)
    }
    pub fn set_level(&self, level: u8) -> bool {
        if level > 100 {
            return false;
        }
        self.gain.store(level, Ordering::Release);
        true
    }

    pub fn pulse(&mut self, allowed: bool) {
        if !allowed {
            self.stop();
        } else if let Some(tx) = &self.pulse
            && matches!(
                tx.try_send(Instant::now()),
                Err(mpsc::TrySendError::Disconnected(_))
            )
        {
            self.stop();
            self.unavailable = true;
        }
    }

    pub fn start(&mut self) {
        if self.active() || self.starting() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.phase = Arc::new(AtomicU8::new(1));
        let phase = self.phase.clone();
        let gain = self.gain.clone();
        self.unavailable = std::thread::Builder::new()
            .name("bluefin-headphones".into())
            .spawn(move || {
                run_with_gain(
                    &rx,
                    |_| {
                        let _ = phase.compare_exchange(1, 2, Ordering::AcqRel, Ordering::Acquire);
                    },
                    &gain,
                );
                let _ = phase.compare_exchange(1, 3, Ordering::AcqRel, Ordering::Acquire);
                let _ = phase.compare_exchange(2, 3, Ordering::AcqRel, Ordering::Acquire);
            })
            .is_err();
        self.pulse = (!self.unavailable).then_some(tx);
        if self.unavailable {
            self.phase.store(3, Ordering::Release);
        }
    }

    #[cfg(feature = "ui")]
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, playing: bool) {
        let allowed = playing && ui.input(|i| i.focused && i.viewport().minimized != Some(true));
        self.pulse(allowed);
        if self.starting() {
            ui.small("Starting microphone…");
            if ui.button("Cancel microphone").clicked() {
                self.stop();
            }
            return;
        }
        if self.active() {
            let mut level = self.level();
            if ui
                .add(egui::Slider::new(&mut level, 0..=100).text("Microphone volume"))
                .changed()
            {
                self.set_level(level);
            }
            if ui.button("Turn off microphone").clicked() {
                self.stop();
            } else {
                ui.small("Microphone on · Local monitoring only");
            }
            return;
        }
        if ui
            .add_enabled(allowed, egui::Button::new("Hear my voice in headphones"))
            .clicked()
        {
            self.start();
        }
        if self.unavailable() {
            ui.small("Microphone unavailable. Check your audio devices, microphone permission and SDL2 installation.");
        } else {
            ui.small("Use headphones and select them as your audio output before turning on the microphone.");
        }
    }
}

// SDL2 SDL_audio.h. Both streams use the same mono signed 16-bit format.
// A null callback selects queued audio. SDL owns all backend format conversion.
#[repr(C)]
#[derive(Default)]
struct Spec {
    frequency: c_int,
    format: u16,
    channels: u8,
    silence: u8,
    samples: u16,
    padding: u16,
    size: u32,
    callback: Option<unsafe extern "C" fn(*mut c_void, *mut u8, c_int)>,
    userdata: *mut c_void,
}

const AUDIO: u32 = 0x10;
const PLAYING: c_int = 1;
const BLOCK: usize = 256;
const MAX_BYTES: u32 = (BLOCK * 2 * 4) as u32;
static OWNER: Mutex<()> = Mutex::new(());

struct Devices {
    output: u32,
    input: u32,
    close: unsafe extern "C" fn(u32),
    quit: unsafe extern "C" fn(u32),
}

impl Drop for Devices {
    fn drop(&mut self) {
        // SAFETY: These are owned IDs. The library outlives this guard.
        unsafe {
            if self.input != 0 {
                (self.close)(self.input);
            }
            if self.output != 0 {
                (self.close)(self.output);
            }
            (self.quit)(AUDIO);
        }
    }
}

#[cfg(test)]
fn run(pulse: &mpsc::Receiver<Instant>, transferred: impl FnMut(usize)) -> Option<()> {
    run_with_gain(pulse, transferred, &AtomicU8::new(12))
}
fn scale_samples(samples: &mut [i16], percent: u8) {
    let level = i32::from(percent.min(100));
    for sample in samples {
        *sample = (i32::from(*sample) * level / 100) as i16;
    }
}

fn run_with_gain(
    pulse: &mpsc::Receiver<Instant>,
    mut transferred: impl FnMut(usize),
    gain: &AtomicU8,
) -> Option<()> {
    let _owner = OWNER.try_lock().ok()?;
    #[cfg(target_os = "linux")]
    let path = "libSDL2-2.0.so.0";
    #[cfg(target_os = "windows")]
    let path = std::env::current_exe().ok()?.parent()?.join("SDL2.dll");
    // SAFETY: Resolve the SDL2 C ABI from the platform runtime. Never unload
    // while a function pointer, device, or audio thread can still be in use.
    let lib = unsafe { Library::new(path).ok()? };
    macro_rules! symbol {
        ($name:literal, ($($arg:ty),*) $(-> $result:ty)?) => {
            // SAFETY: Signatures match the public SDL2 headers, including Uint32 IDs.
            unsafe { *lib.get::<unsafe extern "C" fn($($arg),*) $(-> $result)?>(concat!($name, "\0").as_bytes()).ok()? }
        }
    }
    let driver_name = symbol!("SDL_GetCurrentAudioDriver", () -> *const c_char);
    let init = symbol!("SDL_InitSubSystem", (u32) -> c_int);
    let quit = symbol!("SDL_QuitSubSystem", (u32));
    let open = symbol!("SDL_OpenAudioDevice", (*const c_char, c_int, *const Spec, *mut Spec, c_int) -> u32);
    let close = symbol!("SDL_CloseAudioDevice", (u32));
    let pause = symbol!("SDL_PauseAudioDevice", (u32, c_int));
    let status = symbol!("SDL_GetAudioDeviceStatus", (u32) -> c_int);
    let queued = symbol!("SDL_GetQueuedAudioSize", (u32) -> u32);
    let clear = symbol!("SDL_ClearQueuedAudio", (u32));
    let read = symbol!("SDL_DequeueAudio", (u32, *mut c_void, u32) -> u32);
    let write = symbol!("SDL_QueueAudio", (u32, *const c_void, u32) -> c_int);
    let desired = Spec {
        frequency: 48_000,
        format: if cfg!(target_endian = "little") {
            0x8010
        } else {
            0x9010
        },
        channels: 1,
        samples: BLOCK as u16,
        ..Spec::default()
    };
    let mut actual = Spec::default();
    let mut buffer = [0_i16; BLOCK];
    // SAFETY: All operations are synchronous with respect to our buffers.
    // Devices start paused and are closed before unloading SDL on every exit.
    unsafe {
        if init(AUDIO) != 0 {
            return None;
        }
        let mut devices = Devices {
            input: 0,
            output: 0,
            close,
            quit,
        };
        let driver = driver_name();
        if driver.is_null() {
            return None;
        }
        let driver = std::ffi::CStr::from_ptr(driver);
        if driver == c"disk" || (cfg!(test) && driver != c"dummy") {
            return None;
        }
        let mut heartbeat = Instant::now();
        let mut live = || {
            match pulse.try_recv() {
                Ok(instant) => heartbeat = instant,
                Err(mpsc::TryRecvError::Disconnected) => return false,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            heartbeat.elapsed() < Duration::from_millis(500)
        };
        if !live() {
            return None;
        }
        devices.output = open(std::ptr::null(), 0, &desired, &mut actual, 0);
        if devices.output == 0 || !live() {
            return None;
        }
        devices.input = open(std::ptr::null(), 1, &desired, &mut actual, 0);
        if devices.input == 0 || !live() {
            return None;
        }
        let (mic, out) = (devices.input, devices.output);
        pause(out, 0);
        pause(mic, 0);
        let mut last_input = Instant::now();
        while live() {
            if status(mic) != PLAYING
                || status(out) != PLAYING
                || last_input.elapsed() > Duration::from_secs(1)
            {
                return None;
            }
            // Discard stale samples after a scheduling hiccup or clock drift.
            if queued(mic) > MAX_BYTES {
                clear(mic);
            }
            if queued(out) > MAX_BYTES {
                clear(out);
            }
            let n = read(
                mic,
                buffer.as_mut_ptr().cast(),
                std::mem::size_of_val(&buffer) as u32,
            ) as usize;
            if n > std::mem::size_of_val(&buffer) || n % 2 != 0 {
                return None;
            }
            if n == 0 {
                std::thread::sleep(Duration::from_millis(3));
                continue;
            }
            last_input = Instant::now();
            scale_samples(&mut buffer[..n / 2], gain.load(Ordering::Acquire));
            if write(out, buffer.as_ptr().cast(), n as u32) != 0 {
                return None;
            }
            transferred(n);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_devices_is_not_yet_an_active_monitor_and_gain_is_bounded() {
        let mut monitor = Monitor::default();
        assert!(!monitor.active());
        assert!(!monitor.starting());
        assert_eq!(monitor.level(), 12);
        let (tx, _rx) = mpsc::sync_channel(1);
        monitor.pulse = Some(tx);
        monitor.phase.store(1, Ordering::Release);
        assert!(monitor.starting());
        assert!(!monitor.active());
        monitor.phase.store(2, Ordering::Release);
        assert!(monitor.active());
        monitor.stop();
        assert!(!monitor.active());
        assert!(!monitor.starting());
        assert!(monitor.set_level(0));
        assert_eq!(monitor.level(), 0);
        assert!(monitor.set_level(100));
        assert!(!monitor.set_level(101));
        assert_eq!(monitor.level(), 100);
    }

    #[test]
    fn microphone_gain_mutes_and_scales_without_clipping() {
        let source = [i16::MIN, -10000, 0, 10000, i16::MAX];
        let mut values = source;
        scale_samples(&mut values, 100);
        assert_eq!(values, source);
        scale_samples(&mut values, 0);
        assert_eq!(values, [0; 5]);
        let mut values = [-10000, 10000];
        scale_samples(&mut values, 12);
        assert_eq!(values, [-1200, 1200]);
    }

    #[test]
    #[ignore = "requires SDL2 with SDL_AUDIODRIVER=dummy"]
    fn dummy_headphone_stream_releases_devices_on_close_and_lost_heartbeat() {
        assert_eq!(std::env::var("SDL_AUDIODRIVER").as_deref(), Ok("dummy"));
        for close in [true, false] {
            let (tx, rx) = mpsc::sync_channel(1);
            let mut sender = Some(tx);
            let mut count = 0;
            let start = Instant::now();
            assert_eq!(
                run(&rx, |bytes| {
                    count += bytes;
                    if close {
                        sender.take();
                    }
                }),
                Some(())
            );
            assert!(count > 0);
            assert!(start.elapsed() < Duration::from_secs(3));
            if !close {
                assert!(start.elapsed() >= Duration::from_millis(500));
            }
        }
    }
}
