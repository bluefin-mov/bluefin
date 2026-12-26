//! Optional SDL2 game controller polling on the GPUI thread. No background
//! keyboard emulation or interception of another application's input.
use libloading::Library;
use std::ffi::{c_int, c_void};
type Pad = *mut c_void;
const GAME_CONTROLLER: u32 = 0x2000;

pub struct Gamepad {
    initialized: bool,
    pad: Pad,
    count: unsafe extern "C" fn() -> c_int,
    open: unsafe extern "C" fn(c_int) -> Pad,
    update: unsafe extern "C" fn(),
    pump: unsafe extern "C" fn(),
    flush: unsafe extern "C" fn(u32, u32),
    mapped: unsafe extern "C" fn(c_int) -> c_int,
    connected: unsafe extern "C" fn(Pad) -> c_int,
    button: unsafe extern "C" fn(Pad, c_int) -> u8,
    axis: unsafe extern "C" fn(Pad, c_int) -> i16,
    close: unsafe extern "C" fn(Pad),
    quit: unsafe extern "C" fn(u32),
    _lib: Library,
}
fn library() -> Option<Library> {
    #[cfg(target_os = "linux")]
    let path = "libSDL2-2.0.so.0";
    #[cfg(target_os = "windows")]
    let path = std::env::current_exe().ok()?.parent()?.join("SDL2.dll");
    #[cfg(target_os = "macos")]
    let path = [
        "/Library/Frameworks/SDL2.framework/SDL2",
        "/opt/homebrew/lib/libSDL2.dylib",
        "/usr/local/lib/libSDL2.dylib",
    ]
    .into_iter()
    .find(|p| std::path::Path::new(p).exists())?;
    // SAFETY: only platform SDL runtime locations are loaded.
    unsafe { Library::new(path).ok() }
}

impl Gamepad {
    pub fn new() -> Option<Self> {
        // SAFETY: Signatures follow SDL_gamecontroller.h and SDL.h. All
        // symbols are resolved before init, and retained until after quit.
        unsafe {
            let lib = library()?;
            let init = *lib
                .get::<unsafe extern "C" fn(u32) -> c_int>(b"SDL_InitSubSystem")
                .ok()?;
            let mut controller = Self {
                initialized: false,
                pad: std::ptr::null_mut(),
                count: *lib.get(b"SDL_NumJoysticks").ok()?,
                open: *lib.get(b"SDL_GameControllerOpen").ok()?,
                update: *lib.get(b"SDL_GameControllerUpdate").ok()?,
                pump: *lib.get(b"SDL_PumpEvents").ok()?,
                flush: *lib.get(b"SDL_FlushEvents").ok()?,
                mapped: *lib.get(b"SDL_IsGameController").ok()?,
                connected: *lib.get(b"SDL_GameControllerGetAttached").ok()?,
                button: *lib.get(b"SDL_GameControllerGetButton").ok()?,
                axis: *lib.get(b"SDL_GameControllerGetAxis").ok()?,
                close: *lib.get(b"SDL_GameControllerClose").ok()?,
                quit: *lib.get(b"SDL_QuitSubSystem").ok()?,
                _lib: lib,
            };
            if init(GAME_CONTROLLER) != 0 {
                return None;
            }
            controller.initialized = true;
            Some(controller)
        }
    }
    pub fn poll(&mut self) -> u32 {
        // SAFETY: Only handles returned by SDL are used, always on the
        // creating thread and closed at most once.
        unsafe {
            // GPUI owns the main loop. Pump OS input here for hotplug and
            // backends that need event pumping, then read the latest state.
            (self.pump)();
            (self.update)();
            // Polling consumes current state, never historical input events.
            // Bound SDL's unused queue without touching audio/window events.
            (self.flush)(0x600, 0x6ff);
            if !self.pad.is_null() && (self.connected)(self.pad) == 0 {
                (self.close)(self.pad);
                self.pad = std::ptr::null_mut();
            }
            if self.pad.is_null() {
                for i in 0..(self.count)().min(16) {
                    if (self.mapped)(i) == 0 {
                        continue;
                    }
                    self.pad = (self.open)(i);
                    if !self.pad.is_null() {
                        break;
                    }
                }
            }
            if self.pad.is_null() {
                return 0;
            }
            let pressed = |button| (self.button)(self.pad, button) != 0;
            let x = (self.axis)(self.pad, 0);
            let y = (self.axis)(self.pad, 1);
            [
                pressed(11) || y < -19000,
                pressed(12) || y > 19000,
                pressed(13) || x < -19000,
                pressed(14) || x > 19000,
                pressed(0),
                pressed(1) || pressed(6),
            ]
            .into_iter()
            .enumerate()
            .fold(128, |v, (i, p)| v | ((p as u32) << i))
                | (u32::from(pressed(6)) << 10)
                | (u32::from(pressed(4)) << 11)
                | (u32::from(pressed(1)) << 12)
                | (u32::from(pressed(3)) << 13)
        }
    }
}
impl Drop for Gamepad {
    fn drop(&mut self) {
        // SAFETY: This instance owns one init reference and at most one pad.
        unsafe {
            if !self.pad.is_null() {
                (self.close)(self.pad)
            }
            if self.initialized {
                (self.quit)(GAME_CONTROLLER)
            }
        }
    }
}

// SDL_AudioSpec from SDL_audio.h. SDL owns the queued samples after queue().
#[repr(C)]
struct AudioSpec {
    freq: c_int,
    format: u16,
    channels: u8,
    silence: u8,
    samples: u16,
    padding: u16,
    size: u32,
    callback: Option<unsafe extern "C" fn(*mut c_void, *mut u8, c_int)>,
    userdata: *mut c_void,
}

/// Optional local mono 48 kHz output. Queue depth stays within two 60 Hz frames.
/// Calls belong to the creating GPUI thread, alongside controller input.
pub struct GameAudio {
    device: u32,
    queue: unsafe extern "C" fn(u32, *const c_void, u32) -> c_int,
    queued: unsafe extern "C" fn(u32) -> u32,
    clear: unsafe extern "C" fn(u32),
    close: unsafe extern "C" fn(u32),
    quit: unsafe extern "C" fn(u32),
    _lib: Library,
}
impl GameAudio {
    pub fn new() -> Option<Self> {
        const AUDIO: u32 = 0x10;
        #[cfg(target_endian = "little")]
        const FLOAT: u16 = 0x8120;
        #[cfg(target_endian = "big")]
        const FLOAT: u16 = 0x9120;
        // SAFETY: ABI from SDL_audio.h, device and symbols retained together.
        unsafe {
            let lib = library()?;
            let init = *lib
                .get::<unsafe extern "C" fn(u32) -> c_int>(b"SDL_InitSubSystem")
                .ok()?;
            let open = *lib
                .get::<unsafe extern "C" fn(
                    *const u8,
                    c_int,
                    *const AudioSpec,
                    *mut AudioSpec,
                    c_int,
                ) -> u32>(b"SDL_OpenAudioDevice")
                .ok()?;
            let pause = *lib
                .get::<unsafe extern "C" fn(u32, c_int)>(b"SDL_PauseAudioDevice")
                .ok()?;
            let mut audio = Self {
                device: 0,
                queue: *lib.get(b"SDL_QueueAudio").ok()?,
                queued: *lib.get(b"SDL_GetQueuedAudioSize").ok()?,
                clear: *lib.get(b"SDL_ClearQueuedAudio").ok()?,
                close: *lib.get(b"SDL_CloseAudioDevice").ok()?,
                quit: *lib.get(b"SDL_QuitSubSystem").ok()?,
                _lib: lib,
            };
            if init(AUDIO) != 0 {
                return None;
            }
            let spec = AudioSpec {
                freq: 48000,
                format: FLOAT,
                channels: 1,
                silence: 0,
                samples: 512,
                padding: 0,
                size: 0,
                callback: None,
                userdata: std::ptr::null_mut(),
            };
            audio.device = open(std::ptr::null(), 0, &spec, std::ptr::null_mut(), 0);
            if audio.device == 0 {
                (audio.quit)(AUDIO);
                // Drop only quits the subsystem when the device is nonzero.
                return None;
            }
            pause(audio.device, 0);
            Some(audio)
        }
    }
    pub fn queue(&self, samples: &[f32]) {
        // Following a stall, retain fresh sound without replaying old frames.
        let samples = &samples[samples.len().saturating_sub(1600)..];
        if samples.is_empty() {
            return;
        }
        let bytes = std::mem::size_of_val(samples) as u32;
        // SAFETY: SDL copies this slice before returning. The device is live.
        unsafe {
            if (self.queued)(self.device).saturating_add(bytes) > 6400 {
                (self.clear)(self.device);
            }
            (self.queue)(self.device, samples.as_ptr().cast(), bytes);
        }
    }
    pub fn clear(&self) {
        // SAFETY: owned live device.
        unsafe { (self.clear)(self.device) }
    }
}
impl Drop for GameAudio {
    fn drop(&mut self) {
        if self.device != 0 {
            // SAFETY: exactly one open device and init reference are owned.
            unsafe {
                (self.close)(self.device);
                (self.quit)(0x10);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires SDL2 2.0.14+ with virtual joystick support"]
    fn virtual_controller_hotplug_buttons_axes_and_disconnect() {
        let mut pad = Gamepad::new().expect("SDL2 runtime");
        // SAFETY: SDL virtual joystick ABI, owned live library and main thread.
        unsafe {
            let attach = *pad
                ._lib
                .get::<unsafe extern "C" fn(c_int, c_int, c_int, c_int) -> c_int>(
                    b"SDL_JoystickAttachVirtual",
                )
                .unwrap();
            let detach = *pad
                ._lib
                .get::<unsafe extern "C" fn(c_int) -> c_int>(b"SDL_JoystickDetachVirtual")
                .unwrap();
            let joystick = *pad
                ._lib
                .get::<unsafe extern "C" fn(Pad) -> Pad>(b"SDL_GameControllerGetJoystick")
                .unwrap();
            let set_button = *pad
                ._lib
                .get::<unsafe extern "C" fn(Pad, c_int, u8) -> c_int>(
                    b"SDL_JoystickSetVirtualButton",
                )
                .unwrap();
            let set_axis = *pad
                ._lib
                .get::<unsafe extern "C" fn(Pad, c_int, i16) -> c_int>(
                    b"SDL_JoystickSetVirtualAxis",
                )
                .unwrap();
            let queued = *pad
                ._lib
                .get::<unsafe extern "C" fn(u32, u32) -> c_int>(b"SDL_HasEvents")
                .unwrap();
            let index = attach(1, 6, 21, 0);
            assert!(index >= 0);
            assert_eq!(pad.poll(), 128);
            let handle = joystick(pad.pad);
            assert!(!handle.is_null());
            for button in [0, 1, 3, 4, 6] {
                assert_eq!(set_button(handle, button, 1), 0);
            }
            assert_eq!(set_axis(handle, 0, 25000), 0);
            assert_eq!(set_axis(handle, 1, -25000), 0);
            assert_eq!(
                pad.poll(),
                128 | 1 | 8 | 16 | 32 | 1024 | 2048 | 4096 | 8192
            );
            assert_eq!(queued(0x600, 0x6ff), 0);
            for button in [0, 1, 3, 4, 6] {
                assert_eq!(set_button(handle, button, 0), 0);
            }
            assert_eq!(set_axis(handle, 0, 0), 0);
            assert_eq!(set_axis(handle, 1, 0), 0);
            assert_eq!(pad.poll(), 128);
            assert_eq!(detach(index), 0);
            assert_eq!(pad.poll(), 0);
        }
    }

    #[test]
    #[ignore = "requires SDL_AUDIODRIVER=dummy and SDL2 runtime"]
    fn queued_audio_is_bounded_and_clearable() {
        assert_eq!(std::env::var("SDL_AUDIODRIVER").as_deref(), Ok("dummy"));
        let audio = GameAudio::new().expect("SDL dummy audio");
        for _ in 0..60 {
            audio.queue(&[0.1; 800]);
        }
        audio.queue(&[0.; 48000]);
        // SAFETY: library and live owned audio device.
        unsafe {
            assert!((audio.queued)(audio.device) <= 6400);
        }
        audio.clear();
        unsafe {
            assert_eq!((audio.queued)(audio.device), 0);
        }
    }
}
