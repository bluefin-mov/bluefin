//! Shared local console player. TetaNES owns NES CPU, PPU,
//! APU and mapper behavior. No path, external save or device goes to the core.
#[cfg(target_os = "tvos")]
use super::tv_console::GameAudio;
use super::*;
#[cfg(not(any(target_os = "tvos", target_family = "wasm")))]
use bluefin_universal::gamepad::GameAudio;
#[cfg(target_family = "wasm")]
use bluefin_vibe_web as vibe_emu_core;
use vibe_emu_core::{
    Cartridge, GameBoy, Model,
    audio_queue::AudioConsumer,
    gameboy::{Button, Buttons, FrameSource, RunStop},
};
#[cfg(target_family = "wasm")]
struct GameAudio;
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/game-controls.js")]
extern "C" {
    fn consoleAudio() -> bool;
    fn consoleSamples(samples: &[f32]);
    fn silenceConsole();
}
#[cfg(target_family = "wasm")]
impl GameAudio {
    fn new() -> Option<Self> {
        consoleAudio().then_some(Self)
    }
    fn queue(&self, samples: &[f32]) {
        consoleSamples(samples)
    }
    fn clear(&self) {
        silenceConsole()
    }
}

use tetanes_core::{input::JoypadBtn, prelude::*, video::VideoFilter};

pub fn handheld_supported(data: &[u8]) -> bool {
    (32768..=8388608).contains(&data.len())
        && data[0x148] <= 8
        && data.len() == (32768usize << data[0x148])
        && data[0x149] <= 5
        && matches!(data[0x147],0..=3|5|6|8|9|0x0f..=0x13|0x19..=0x1e)
}

pub fn supported(bytes: &[u8]) -> bool {
    let Some(h) = bytes.get(..16) else {
        return false;
    };
    // Reject trainers, NES 2.0 exponent sizes, special consoles and extra data.
    if &h[..4] != b"NES\x1a"
        || h[6] & 4 != 0
        || h[7] & 15 != 0
        || h[8] > 1
        || h[9] > 1
        || h[10..].iter().any(|b| *b != 0)
    {
        return false;
    }
    let (prg, chr) = (h[4], h[5]);
    let valid = match (h[6] >> 4) | (h[7] & 0xf0) {
        0 => matches!(prg, 1 | 2) && chr <= 1,
        1 => prg.is_power_of_two() && (2..=16).contains(&prg) && chr <= 16,
        2 => prg.is_power_of_two() && (2..=16).contains(&prg) && chr == 0,
        3 => matches!(prg, 1 | 2) && matches!(chr, 1 | 2 | 4),
        4 => prg.is_power_of_two() && (2..=32).contains(&prg) && chr <= 32,
        7 => matches!(prg, 2 | 4 | 8 | 16) && chr == 0,
        // Conventional iNES boards implemented by the pinned TetaNES core.
        // Keep each board's bank sizes bounded independently. No NES2 submappers.
        9 => matches!(prg, 2 | 4 | 8) && (1..=16).contains(&chr),
        10 => matches!(prg, 2 | 4 | 8 | 16) && (1..=16).contains(&chr),
        11 => matches!(prg, 2 | 4 | 8) && (1..=16).contains(&chr),
        34 => matches!(prg, 2 | 4 | 8 | 16) && matches!(chr, 0 | 2 | 4),
        66 => matches!(prg, 2 | 4 | 8) && matches!(chr, 1 | 2 | 4),
        71 => matches!(prg, 2 | 4 | 8 | 16) && chr == 0,
        79 => matches!(prg, 2 | 4) && (1..=8).contains(&chr),
        87 => matches!(prg, 1 | 2) && matches!(chr, 1 | 2 | 4),
        94 => matches!(prg, 2 | 4 | 8) && chr == 0,
        180 => matches!(prg, 2 | 4 | 8 | 16) && chr == 0,
        206 => matches!(prg, 2 | 4 | 8 | 16 | 32) && chr <= 32,
        _ => false,
    };
    valid
        && (chr == 0 || chr.is_power_of_two())
        && bytes.len() == 16 + usize::from(prg) * 16384 + usize::from(chr) * 8192
}

// SDL directions, south, east, select, start. The north button opens the menu.
const BUTTONS: [(u32, JoypadBtn); 8] = [
    (1, JoypadBtn::Up),
    (2, JoypadBtn::Down),
    (4, JoypadBtn::Left),
    (8, JoypadBtn::Right),
    (16, JoypadBtn::A),
    (4096, JoypadBtn::B),
    (2048, JoypadBtn::Select),
    (1024, JoypadBtn::Start),
];
enum Hardware {
    Cartridge(Box<cartridge::Player>),
    Nes(Box<ControlDeck>),
    Handheld(Box<GameBoy>, AudioConsumer, bool),
}
pub struct Console {
    hardware: Hardware,
    rewind: Rewind,
    portable: bool,
    portable_save: Option<Vec<u8>>,
    save_key: String,
    last_save: Option<Vec<u8>>,
    save_age: f64,
    save_failed: bool,
    save_blocked: bool,
    second_pad: u32,
    audio: Option<GameAudio>,
    step: f64,
    elapsed: f64,
    keyboard: u32,
    pulses: u32,
    blocked: u32,
    pub stopped: bool,
    pub scanlines: bool,
    running: bool,
}

// Rewind is opt-in. Capture at most twice per emulated second, retaining at
// most 16 seconds. No imported state or cartridge can enter this queue.
#[derive(Default)]
struct Rewind {
    enabled: bool,
    frames: u8,
    bytes: usize,
    states: std::collections::VecDeque<Vec<u8>>,
}
impl Rewind {
    fn push(&mut self, bytes: Vec<u8>) {
        const LIMIT: usize = 16 * 1024 * 1024;
        if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
            return;
        }
        while self.bytes + bytes.len() > LIMIT || self.states.len() >= 32 {
            let Some(old) = self.states.pop_front() else {
                break;
            };
            self.bytes -= old.len();
        }
        self.bytes += bytes.len();
        self.states.push_back(bytes);
    }
    fn pop(&mut self) -> Option<Vec<u8>> {
        let bytes = self.states.pop_back()?;
        self.bytes -= bytes.len();
        Some(bytes)
    }
}

fn crt_pixel(pixel: &mut [u8; 4], x: usize, dark_row: bool) {
    let phosphor = x % 3;
    for (channel, value) in pixel[..3].iter_mut().enumerate() {
        if channel != phosphor {
            *value -= *value / 8;
        }
        if dark_row {
            *value -= *value / 4;
        }
    }
    pixel.swap(0, 2);
}

impl Drop for Console {
    fn drop(&mut self) {
        if self.running {
            self.suspend()
        }
    }
}
impl Console {
    pub fn new(data: &[u8]) -> Option<Box<Self>> {
        if !supported(data) {
            return None;
        }
        let mut deck = ControlDeck::with_config(
            Config::default()
                .with_sram_dir(None)
                .with_filter(VideoFilter::Pixellate),
        );
        deck.load_rom("local", &mut &data[..]).ok()?;
        deck.set_sample_rate(48000.);
        let step = if deck.region().is_ntsc() {
            1000. / 60.0988
        } else {
            1000. / 50.007
        };
        let key = saves::identity("nes", data);
        let loaded = saves::load(&key);
        let blocked = loaded
            .as_ref()
            .is_some_and(|bytes| deck.sram().len() != bytes.len());
        if !blocked && let Some(bytes) = &loaded {
            deck.set_sram(bytes);
        }
        Some(Self::from_hardware(
            Hardware::Nes(Box::new(deck)),
            step,
            key,
            loaded,
            blocked,
        ))
    }
    pub fn handheld(data: Vec<u8>) -> Option<Box<Self>> {
        Self::handheld_inner(data, None)
    }
    pub fn portable(data: Vec<u8>, save: Vec<u8>) -> Option<Box<Self>> {
        if save.len() > 256 * 1024 {
            return None;
        }
        Self::handheld_inner(data, Some(save))
    }
    pub fn is_portable(&self) -> bool {
        self.portable
    }
    pub fn take_portable_save(&mut self) -> Option<Vec<u8>> {
        self.portable_save.take()
    }
    fn handheld_inner(data: Vec<u8>, portable: Option<Vec<u8>>) -> Option<Box<Self>> {
        if !handheld_supported(&data) {
            return None;
        }
        let key = saves::identity("gb", &data);
        let cart = Cartridge::try_from_bytes(data).ok()?;
        let color = cart.supports_cgb();
        let model = if color {
            Model::Cgb(Default::default())
        } else {
            Model::default()
        };
        let mut gb = Box::new(GameBoy::with_cartridge(model, cart, None).ok()?);
        let is_portable = portable.is_some();
        let loaded = if let Some(save) = portable {
            (!save.is_empty()).then_some(save)
        } else {
            saves::load(&key)
        };
        let blocked = loaded.as_ref().is_some_and(|bytes| {
            gb.import_sav(bytes, vibe_emu_core::cartridge::BatteryClock::Emulated)
                .is_err()
        });
        if is_portable && blocked {
            return None;
        }
        let audio = gb.enable_audio(48000);
        let mut console = Self::from_hardware(
            Hardware::Handheld(gb, audio, color),
            1000. * 70224. / 4194304.,
            key,
            loaded,
            blocked,
        );
        console.portable = is_portable;
        Some(console)
    }
    pub fn cartridge(kind: cartridge::Kind, data: Vec<u8>) -> Option<Box<Self>> {
        let key = cartridge::save_identity(kind, &data);
        let player = cartridge::Player::new(kind, data)?;
        Some(Self::from_hardware(
            Hardware::Cartridge(Box::new(player)),
            1000. / 60.,
            key,
            None,
            false,
        ))
    }
    pub fn aspect(&self) -> f32 {
        match &self.hardware {
            Hardware::Nes(_) => 256. / 240.,
            Hardware::Handheld(..) => 160. / 144.,
            Hardware::Cartridge(cart) => cart.video.aspect,
        }
    }
    pub fn engine(&self) -> &'static str {
        match &self.hardware {
            Hardware::Nes(_) => "TetaNES 1.0.0 · Battery saves on this device",
            Hardware::Handheld(..) => "vibe-emu-core 0.1.0 · Battery saves on this device",
            Hardware::Cartridge(_) => "jgenesis 0.15.1 · Battery saves on this device",
        }
    }
    pub fn controls(&self) -> &'static str {
        match &self.hardware {
            Hardware::Cartridge(cart) => cart.kind.controls(),
            _ => "Start begins the game",
        }
    }
    pub fn system(&self) -> &'static str {
        match &self.hardware {
            Hardware::Nes(_) => "NES",
            Hardware::Cartridge(cart) => cart.kind.name(),
            Hardware::Handheld(_, _, color) => {
                if *color {
                    "Game Boy Color"
                } else {
                    "Game Boy"
                }
            }
        }
    }
    pub fn notices(&self) -> &'static str {
        #[cfg(not(target_family = "wasm"))]
        {
            include_str!("../../../bluefin-universal/assets/legal/game-runtime-notices.txt")
        }
        #[cfg(target_family = "wasm")]
        match &self.hardware {
            Hardware::Cartridge(_) => include_str!("../../vendor/jgenesis/LICENSE"),
            Hardware::Nes(_) => include_str!("TETANES-LICENSE-MIT"),
            Hardware::Handheld(..) => concat!(
                "vibe-emu-core 0.1.0\n",
                include_str!("VIBE-LICENSE-MIT"),
                "\nSameBoy\n",
                include_str!("SAMEBOY-LICENSE")
            ),
        }
    }
    fn from_hardware(
        hardware: Hardware,
        step: f64,
        save_key: String,
        last_save: Option<Vec<u8>>,
        save_blocked: bool,
    ) -> Box<Self> {
        Box::new(Self {
            hardware,
            rewind: Rewind::default(),
            last_save,
            portable: false,
            portable_save: None,
            save_blocked,
            save_key,
            save_age: 0.,
            save_failed: false,
            second_pad: 0,
            audio: None,
            step,
            elapsed: step,
            keyboard: 0,
            pulses: 0,
            blocked: 0,
            stopped: false,
            scanlines: false,
            running: false,
        })
    }
    pub fn supports_run_ahead(&self) -> bool {
        matches!(self.hardware, Hardware::Nes(_))
    }
    pub fn run_ahead(&self) -> bool {
        matches!(&self.hardware, Hardware::Nes(deck) if deck.run_ahead() == 1)
    }
    /// One speculative frame. This doubles NES simulation work and is opt-in.
    pub fn set_run_ahead(&mut self, enabled: bool) {
        if let Hardware::Nes(deck) = &mut self.hardware {
            deck.set_run_ahead(usize::from(enabled));
        }
    }
    pub fn rewind_enabled(&self) -> bool {
        self.rewind.enabled
    }
    pub fn can_rewind(&self) -> bool {
        !self.rewind.states.is_empty()
    }
    pub fn set_rewind(&mut self, enabled: bool) {
        self.rewind = Rewind {
            enabled,
            ..Default::default()
        };
        if enabled {
            self.capture_rewind();
        }
    }
    fn snapshot(&mut self) -> Option<Vec<u8>> {
        match &mut self.hardware {
            Hardware::Cartridge(cart) => cart.snapshot(),
            Hardware::Nes(deck) => {
                if deck.serialized_state_len().ok()? > 2 * 1024 * 1024 {
                    return None;
                }
                let mut bytes = Vec::new();
                deck.serialize_state(&mut bytes).ok()?;
                Some(bytes)
            }
            Hardware::Handheld(gb, ..) => gb.save_state_at(std::time::SystemTime::UNIX_EPOCH).ok(),
        }
    }
    fn capture_rewind(&mut self) {
        if let Some(bytes) = self
            .snapshot()
            .filter(|b| !b.is_empty() && b.len() <= 2 * 1024 * 1024)
        {
            self.rewind.push(bytes);
        } else {
            // Unsupported or oversized states must not repeatedly serialize
            // every half second on the gameplay thread.
            self.rewind = Rewind::default();
        }
    }
    /// Return about five emulated seconds, or to the earliest retained state.
    /// This keeps the battery journal's expected revision so stale writers
    /// cannot replace a newer save after a rewind.
    pub fn rewind(&mut self) -> bool {
        if !self.rewind.enabled || !self.can_rewind() {
            return false;
        }
        let mut selected = None;
        for _ in 0..10 {
            if let Some(bytes) = self.rewind.pop() {
                selected = Some(bytes);
            } else {
                break;
            }
        }
        let Some(bytes) = selected else {
            return false;
        };
        let restored = match &mut self.hardware {
            Hardware::Cartridge(cart) => cart.restore(&bytes),
            Hardware::Nes(deck) => deck.deserialize_state(&bytes).is_ok(),
            Hardware::Handheld(gb, samples, _) => {
                let ok = gb.load_state(&bytes).is_ok();
                while samples.pop_stereo().is_some() {}
                ok
            }
        };
        if !restored {
            self.set_rewind(false);
            return false;
        }
        self.keyboard = 0;
        self.pulses = 0;
        self.second_pad(0);
        self.blocked = u32::MAX;
        self.elapsed = self.step;
        self.rewind.frames = 0;
        self.save_age = 0.;
        self.stopped = false;
        if let Some(audio) = &self.audio {
            audio.clear();
        }
        true
    }
    /// Battery RAM is saved separately from the cartridge and machine state.
    /// A failed write preserves the prior two versions and is retried later.
    pub fn checkpoint(&mut self) -> bool {
        self.save_age = 0.;
        if self.save_blocked {
            self.save_failed = true;
            return false;
        }
        let data = match &mut self.hardware {
            Hardware::Nes(deck) => Some(deck.sram().to_vec()),
            Hardware::Handheld(gb, ..) => gb.export_sav(std::time::SystemTime::UNIX_EPOCH),
            Hardware::Cartridge(cart) => {
                self.save_failed = !cart.checkpoint();
                return !self.save_failed;
            }
        };
        if self.portable {
            self.save_failed = data.as_ref().is_some_and(|d| d.len() > 256 * 1024);
            if !self.save_failed {
                if let Some(data) = data.filter(|d| !d.is_empty()) {
                    if self.last_save.as_ref() != Some(&data) {
                        self.last_save = Some(data.clone());
                        self.portable_save = Some(data);
                    }
                }
            }
            return !self.save_failed;
        }
        self.save_failed = data
            .filter(|d| !d.is_empty())
            .is_some_and(|d| !saves::save(&self.save_key, &d, &mut self.last_save));
        !self.save_failed
    }
    pub fn save_failed(&self) -> bool {
        self.save_failed
    }
    pub fn layout(&self) -> room::Layout {
        use cartridge::Kind;
        match &self.hardware {
            Hardware::Cartridge(c) => match c.kind {
                Kind::MasterSystem => room::Layout::MasterSystem,
                Kind::GameGear => room::Layout::GameGear,
                Kind::Sg1000 => room::Layout::Sg1000,
                Kind::PcEngine => room::Layout::PcEngine,
            },
            _ => room::Layout::Classic,
        }
    }
    pub fn supports_second_pad(&self) -> bool {
        match &self.hardware {
            Hardware::Nes(_) => true,
            Hardware::Cartridge(cart) => cart.supports_second_pad(),
            Hardware::Handheld(..) => false,
        }
    }
    pub fn second_pad(&mut self, state: u32) {
        self.second_pad = if self.supports_second_pad() { state } else { 0 };
        if let Hardware::Cartridge(cart) = &mut self.hardware {
            cart.second_pad(self.second_pad);
        }
    }
    pub fn resume(&mut self, pad: u32) {
        self.running = true;
        #[cfg(target_os = "tvos")]
        super::tv_console::active(true);
        self.blocked = pad;
        if self.audio.is_none() && !cfg!(test) {
            self.audio = GameAudio::new();
        }
    }
    pub fn silence(&mut self) {
        self.checkpoint();
        self.second_pad(0);
        self.running = false;
        #[cfg(target_os = "tvos")]
        super::tv_console::active(false);
        self.keyboard = 0;
        self.pulses = 0;
        if let Some(audio) = &self.audio {
            audio.clear()
        }
    }
    pub fn suspend(&mut self) {
        self.silence();
        self.audio = None;
    }
    pub fn sound(&self) -> bool {
        self.audio.is_some()
    }
    pub fn key(&mut self, key: &str, pressed: bool) {
        let bit = match key {
            "up" => 1,
            "down" => 2,
            "left" => 4,
            "right" => 8,
            "x" => 16,
            "z" => 4096,
            "space" => 2048,
            "enter" => 1024,
            _ => return,
        };
        if pressed {
            self.keyboard |= bit;
            self.pulses |= bit;
        } else {
            self.keyboard &= !bit;
        }
    }
    pub fn frame_due(&self, delta: f64) -> bool {
        !self.stopped && self.elapsed + delta >= self.step
    }
    pub fn tick(&mut self, delta: f64, pad: u32) -> Option<Arc<RenderImage>> {
        self.save_age += delta.max(0.).min(1000.);
        if self.save_age >= 10000. {
            self.checkpoint();
        }
        self.blocked &= pad;
        self.elapsed += delta;
        if self.elapsed < self.step || self.stopped {
            return None;
        }
        let frames = (self.elapsed / self.step).floor().min(2.) as usize;
        self.elapsed %= self.step;
        for _ in 0..frames {
            let held = (pad & !self.blocked) | self.keyboard | std::mem::take(&mut self.pulses);
            match &mut self.hardware {
                Hardware::Cartridge(cart) => {
                    if cart.frame(held).is_none() {
                        self.stopped = true;
                        self.silence();
                        return None;
                    }
                    self.step = cart.video.step_ms;
                    if let Some(audio) = &self.audio {
                        audio.queue(&cart.sound.0)
                    }
                }
                Hardware::Nes(deck) => {
                    let input = deck.joypad_mut(Player::One);
                    for (bit, button) in BUTTONS {
                        input.set_button(button, held & bit != 0)
                    }
                    let input = deck.joypad_mut(Player::Two);
                    for (bit, button) in BUTTONS {
                        input.set_button(button, self.second_pad & bit != 0);
                    }
                    if deck.clock_frame().is_err() {
                        self.stopped = true;
                        self.silence();
                        return None;
                    }
                    if let Some(audio) = &self.audio {
                        audio.queue(deck.audio_samples())
                    }
                }
                Hardware::Handheld(gb, samples, _) => {
                    let mut buttons = Buttons::default();
                    for ((bit, _), button) in BUTTONS.into_iter().zip([
                        Button::Up,
                        Button::Down,
                        Button::Left,
                        Button::Right,
                        Button::A,
                        Button::B,
                        Button::Select,
                        Button::Start,
                    ]) {
                        buttons = buttons.with(button, held & bit != 0);
                    }
                    gb.set_buttons(vibe_emu_core::gameboy::Player::One, buttons);
                    if gb.run_until_frame(70224).stop == RunStop::Fault {
                        self.stopped = true;
                        self.silence();
                        return None;
                    }
                    let mut mono = [0f32; 1024];
                    let mut n = 0;
                    while n < mono.len() {
                        let Some((l, r)) = samples.pop_stereo() else {
                            break;
                        };
                        mono[n] = (l as f32 + r as f32) / 65536.;
                        n += 1;
                    }
                    if let Some(audio) = &self.audio {
                        audio.queue(&mono[..n])
                    }
                }
            }
        }
        if self.rewind.enabled {
            self.rewind.frames = self.rewind.frames.saturating_add(frames as u8);
            if self.rewind.frames >= 30 {
                self.rewind.frames = 0;
                self.capture_rewind();
            }
        }
        let frame = match &mut self.hardware {
            Hardware::Cartridge(cart) => {
                let v = &mut cart.video;
                image::RgbaImage::from_raw(v.width, v.height, std::mem::take(&mut v.pixels))?
            }
            Hardware::Nes(deck) => {
                image::RgbaImage::from_raw(256, 240, deck.frame_buffer().to_vec())?
            }
            Hardware::Handheld(gb, ..) => {
                let mut bytes = Vec::with_capacity(160 * 144 * 4);
                for &p in gb.frame(FrameSource::Lcd).rows().flatten() {
                    bytes.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255])
                }
                image::RgbaImage::from_raw(160, 144, bytes)?
            }
        };
        if !self.scanlines {
            return Some(image_for(frame));
        }
        // RGB phosphor mask and alternating beam rows share the required
        // RGBA to BGRA pass. No extra image, GPU readback or history buffer.
        let mut frame = frame;
        for (y, row) in frame.rows_mut().enumerate() {
            for (x, pixel) in row.enumerate() {
                crt_pixel(&mut pixel.0, x, y % 2 != 0);
            }
        }
        Some(Arc::new(RenderImage::new([image::Frame::new(frame)])))
    }
}
#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    impl super::Console {
        fn deck(&self) -> &super::ControlDeck {
            let super::Hardware::Nes(deck) = &self.hardware else {
                panic!()
            };
            deck
        }
    }
    #[test]
    fn crt_phosphors_preserve_alpha_black_and_channel_order() {
        let mut red = [255, 0, 0, 123];
        crt_pixel(&mut red, 0, false);
        assert_eq!(red, [0, 0, 255, 123]);
        let mut black = [0, 0, 0, 255];
        crt_pixel(&mut black, 2, true);
        assert_eq!(black, [0, 0, 0, 255]);
        for x in 0..3 {
            let mut bright = [255, 255, 255, 211];
            let mut dark = bright;
            crt_pixel(&mut bright, x, false);
            crt_pixel(&mut dark, x, true);
            assert_eq!(bright[3], 211);
            assert_eq!(dark[3], 211);
            assert_eq!(bright[2 - x], 255);
            assert_eq!(dark[2 - x], 192);
            assert!(dark[..3].iter().zip(&bright[..3]).all(|(d, b)| d < b));
        }
    }
    #[test]
    fn portable_handheld_battery_is_checked_and_drained_only_at_checkpoints() {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let mut rom = vec![0; 32768];
                rom[0x100..0x102].copy_from_slice(&[0x18, 0xfe]);
                rom[0x147] = 9;
                rom[0x149] = 2;
                assert!(Console::portable(rom.clone(), vec![0; 1]).is_none());
                assert!(Console::portable(rom.clone(), vec![0; 256 * 1024 + 1]).is_none());
                let initial = vec![7; 8192];
                let mut console = Console::portable(rom.clone(), initial.clone()).unwrap();
                assert!(console.is_portable());
                assert_eq!(console.last_save, Some(initial));
                assert!(console.take_portable_save().is_none());
                assert!(console.checkpoint());
                assert!(console.take_portable_save().is_none());
                let Hardware::Handheld(gb, ..) = &mut console.hardware else {
                    panic!();
                };
                let changed = vec![8; 8192];
                gb.import_sav(&changed, vibe_emu_core::cartridge::BatteryClock::Emulated)
                    .unwrap();
                assert!(console.take_portable_save().is_none());
                console.silence();
                assert_eq!(console.take_portable_save(), Some(changed));
                assert!(console.take_portable_save().is_none());
                assert!(console.checkpoint());
                assert!(console.take_portable_save().is_none());
                let mut blank = Console::portable(rom, vec![]).unwrap();
                assert!(blank.checkpoint());
                assert_eq!(blank.take_portable_save().unwrap().len(), 8192);
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn rewind_releases_memory_and_returns_to_an_earlier_frame() {
        let mut queue = Rewind::default();
        for _ in 0..50 {
            queue.push(vec![1; 1024 * 1024]);
        }
        assert_eq!(queue.states.len(), 16);
        assert_eq!(queue.bytes, 16 * 1024 * 1024);
        queue.push(vec![2; 2 * 1024 * 1024 + 1]);
        assert_eq!(queue.states.len(), 16);
        while queue.pop().is_some() {}
        assert_eq!(queue.bytes, 0);
        assert!(queue.states.is_empty());

        let mut game = Console::new(&fixture()).unwrap();
        assert!(!game.rewind_enabled());
        game.set_rewind(true);
        assert!(game.can_rewind());
        let start = game.deck().frame_number();
        for _ in 0..65 {
            game.tick(17., 16);
        }
        assert!(game.deck().frame_number() > start + 60);
        assert!(game.rewind());
        assert_eq!(game.deck().frame_number(), start);
        assert_eq!(game.keyboard, 0);
        assert_eq!(game.pulses, 0);
        assert_eq!(game.second_pad, 0);
        assert!(!game.can_rewind());
        game.set_rewind(false);
        assert_eq!(game.rewind.bytes, 0);
        assert!(!game.rewind());
    }
    #[test]
    fn nes_run_ahead_preserves_authoritative_frame_count() {
        let mut regular = Console::new(&fixture()).unwrap();
        let mut speculative = Console::new(&fixture()).unwrap();
        speculative.set_run_ahead(true);
        assert!(speculative.run_ahead());
        for _ in 0..6 {
            regular.tick(17., 16);
            speculative.tick(17., 16);
        }
        assert_eq!(
            regular.deck().frame_number(),
            speculative.deck().frame_number()
        );
        speculative.set_run_ahead(false);
        assert!(!speculative.run_ahead());
    }
    #[test]
    fn handheld_rewind_restores_same_machine_cycle() {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                let mut rom = vec![0; 32768];
                rom[0x100..0x102].copy_from_slice(&[0x18, 0xfe]);
                let mut game = Console::handheld(rom).unwrap();
                game.set_rewind(true);
                let before = game.snapshot().unwrap();
                for _ in 0..4 {
                    game.tick(17., 0);
                }
                assert_ne!(game.snapshot().unwrap(), before);
                assert!(game.rewind());
                assert_eq!(game.snapshot().unwrap(), before);
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn sega_and_hucard_rewind_replays_the_same_pixels() {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                for kind in [
                    cartridge::Kind::MasterSystem,
                    cartridge::Kind::GameGear,
                    cartridge::Kind::Sg1000,
                    cartridge::Kind::PcEngine,
                ] {
                    let mut games = Games::default();
                    games.play_example(System::Cart(kind));
                    let Some(Play::Nes(console)) = &mut games.play else {
                        panic!();
                    };
                    let Hardware::Cartridge(player) = &mut console.hardware else {
                        panic!();
                    };
                    for _ in 0..3 {
                        player.frame(0).unwrap();
                    }
                    let state = player.snapshot().unwrap();
                    player.frame(16).unwrap();
                    let expected = player.video.pixels.clone();
                    for _ in 0..3 {
                        player.frame(0).unwrap();
                    }
                    assert!(player.restore(&state));
                    player.frame(16).unwrap();
                    assert_eq!(player.video.pixels, expected);
                    assert!(!player.restore(&[]));
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn battery_ram_restores_without_a_machine_snapshot_or_rom() {
        let mut rom = input_sample::cartridge();
        rom[6] |= 2;
        let mut one = Console::new(&rom).unwrap();
        let Hardware::Nes(deck) = &mut one.hardware else {
            panic!()
        };
        let size = deck.sram().len();
        assert!(size > 0);
        let ram = vec![0x5a; size];
        deck.set_sram(&ram);
        let saved = deck.sram().to_vec();
        let mut two = Console::new(&rom).unwrap();
        let Hardware::Nes(deck) = &mut two.hardware else {
            panic!()
        };
        deck.set_sram(&saved);
        assert_eq!(deck.sram(), ram);
        assert!(two.supports_second_pad());
        two.second_pad(16 | 4);
        two.silence();
        assert_eq!(two.second_pad, 0);

        let mut rom = vec![0; 32768];
        rom[0x100..0x102].copy_from_slice(&[0x18, 0xfe]);
        rom[0x147] = 9; // ROM + RAM + battery
        rom[0x149] = 2; // 8 KiB
        let mut one = Console::handheld(rom.clone()).unwrap();
        let Hardware::Handheld(gb, ..) = &mut one.hardware else {
            panic!()
        };
        let initial = gb.export_sav(std::time::SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(initial.len(), 8192);
        let ram = vec![0x3c; initial.len()];
        gb.import_sav(&ram, vibe_emu_core::cartridge::BatteryClock::Emulated)
            .unwrap();
        let saved = gb.export_sav(std::time::SystemTime::UNIX_EPOCH).unwrap();
        let mut two = Console::handheld(rom).unwrap();
        assert!(!two.supports_second_pad());
        let Hardware::Handheld(gb, ..) = &mut two.hardware else {
            panic!()
        };
        gb.import_sav(&saved, vibe_emu_core::cartridge::BatteryClock::Emulated)
            .unwrap();
        assert_eq!(
            gb.export_sav(std::time::SystemTime::UNIX_EPOCH).unwrap(),
            ram
        );
    }
    #[test]
    fn homebrew_handheld_frames_without_boot_firmware() {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                for flag in [0, 0x80] {
                    let mut rom = vec![0; 32768];
                    rom[0x100..0x102].copy_from_slice(&[0x18, 0xfe]);
                    rom[0x143] = flag;
                    let mut game = Console::handheld(rom.clone()).unwrap();
                    assert_eq!(
                        game.system(),
                        if flag == 0 {
                            "Game Boy"
                        } else {
                            "Game Boy Color"
                        }
                    );
                    assert_eq!(
                        game.tick(0., 0).unwrap().as_bytes(0).unwrap().len(),
                        160 * 144 * 4
                    );
                    assert!(game.tick(17., 16 | 4).is_some());
                    assert!(game.notices().contains("Lior Halphon"));
                    rom[0x148] = 255;
                    assert!(Console::handheld(rom).is_none());
                }
            })
            .unwrap()
            .join()
            .unwrap()
    }
    use super::*;
    // Original NROM test. Strobe the joypad and store the A button in zero-page RAM.
    fn fixture() -> Vec<u8> {
        let mut program = vec![0; 16 + 16384 + 8192];
        program[..6].copy_from_slice(b"NES\x1a\x01\x01");
        program[16..35].copy_from_slice(&[
            0xa9, 1, 0x8d, 0x16, 0x40, 0xa9, 0, 0x8d, 0x16, 0x40, 0xad, 0x16, 0x40, 0x85, 0, 0x4c,
            0, 0x80, 0xea,
        ]);
        program[16 + 16384 - 4..16 + 16384 - 2].copy_from_slice(&[0, 128]);
        program
    }
    #[test]
    fn suspend_resume_and_explicit_handoff() {
        let mut g = Games::default();
        let path = std::env::temp_dir().join(format!("{}.nes", uuid::Uuid::new_v4()));
        std::fs::write(&path, fixture()).unwrap();
        g.personal.push(Personal::Nes(path.clone()));
        g.start(BUILTINS, false);
        std::fs::remove_file(path).unwrap();
        g.tick(1.);
        assert!(g.image.is_some());
        g.pause();
        g.leave();
        assert!(g.personal_status(BUILTINS).contains("Resume"));
        g.start(BUILTINS, false);
        assert!(matches!(g.play, Some(Play::Nes(_))));
        g.pause();
        g.pause_action(
            g.options()
                .iter()
                .position(|l| *l == "Open in emulator")
                .unwrap(),
        );
        assert!(matches!(g.play, Some(Play::External)));
        g.leave();
        assert!(g.suspended.is_some());
    }
    #[test]
    fn validates_sizes_and_headers_before_loading() {
        let rom = fixture();
        assert!(supported(&rom));
        assert!(!supported(&rom[1..]));
        assert!(!supported(&rom[..rom.len() - 1]));
        for (i, value) in [(4, 0), (5, 255), (6, 4), (7, 8), (7, 0xf0), (8, 255)] {
            let mut invalid = rom.clone();
            invalid[i] = value;
            assert!(!supported(&invalid))
        }
    }
    // Original program copied into each 8K PRG bank so every reset/bank layout
    // runs the same input loop. This checks the adapter boundary, not commercial
    // cartridge accuracy or a complete board compatibility matrix.
    fn mapped_fixture(mapper: u8, prg: u8, chr: u8) -> Vec<u8> {
        let basic = fixture();
        // Exercise board registers with ordinary CPU stores before sampling.
        // Every PRG bank has the same program, so switching keeps executing it.
        let writes: &[(u16, u8)] = match mapper {
            9 | 10 => &[
                (0xa000, 1),
                (0xb000, 0),
                (0xc000, 1),
                (0xd000, 2),
                (0xe000, 3),
                (0xf000, 1),
            ],
            11 | 66 => &[(0x8000, 0x11)],
            34 if chr == 0 => &[(0x8000, 1)],
            34 => &[(0x7ffd, 1), (0x7ffe, 1), (0x7fff, 2)],
            71 => &[(0xc000, 1)],
            79 => &[(0x4100, 9)],
            87 => &[(0x6000, 1)],
            94 => &[(0x8000, 4)],
            180 => &[(0x8000, 1)],
            206 => &[(0x8000, 6), (0x8001, 1)],
            _ => &[],
        };
        let mut code = Vec::new();
        for &(address, value) in writes {
            code.extend([0xa9, value, 0x8d, address as u8, (address >> 8) as u8]);
        }
        let loop_address = 0x8000u16 + code.len() as u16;
        code.extend_from_slice(&basic[16..35]);
        let size = code.len();
        code[size - 3..size - 1].copy_from_slice(&loop_address.to_le_bytes());
        let mut rom = vec![0; 16 + usize::from(prg) * 16384 + usize::from(chr) * 8192];
        rom[..4].copy_from_slice(b"NES\x1a");
        rom[4] = prg;
        rom[5] = chr;
        rom[6] = mapper << 4;
        rom[7] = mapper & 0xf0;
        for bank in rom[16..16 + usize::from(prg) * 16384].chunks_exact_mut(8192) {
            bank[..code.len()].copy_from_slice(&code);
            for vector in [8192 - 6, 8192 - 4, 8192 - 2] {
                bank[vector..vector + 2].copy_from_slice(&[0, 0x80]);
            }
        }
        rom
    }
    #[test]
    fn additional_mapper_admission_runs_original_input_programs() {
        for (mapper, prg, chr) in [
            (9, 8, 16),
            (10, 16, 16),
            (11, 8, 16),
            (34, 16, 0),
            (34, 2, 4),
            (66, 8, 4),
            (71, 16, 0),
            (79, 4, 8),
            (87, 2, 4),
            (94, 8, 0),
            (180, 16, 0),
            (206, 32, 32),
        ] {
            let rom = mapped_fixture(mapper, prg, chr);
            assert!(supported(&rom), "mapper {mapper} header");
            let mut game = Console::new(&rom).unwrap_or_else(|| panic!("mapper {mapper} load"));
            game.resume(0);
            for (frame, pad) in [0, 16, 0, 16, 16, 0].into_iter().enumerate() {
                let image = game
                    .tick(if frame == 0 { 0. } else { 17. }, pad)
                    .unwrap_or_else(|| panic!("mapper {mapper} frame {frame}"));
                assert_eq!(image.as_bytes(0).unwrap().len(), 256 * 240 * 4);
                assert_eq!(
                    game.deck().wram()[0] & 1,
                    u8::from(pad != 0),
                    "mapper {mapper} input {frame}"
                );
                assert!(!game.stopped, "mapper {mapper} stopped");
            }
            game.suspend();
            assert!(
                !supported(&mapped_fixture(mapper, 3, chr)),
                "mapper {mapper} non-power PRG"
            );
            assert!(
                !supported(&mapped_fixture(mapper, prg, 3)),
                "mapper {mapper} non-power CHR"
            );
            assert!(
                !supported(&rom[..rom.len() - 1]),
                "mapper {mapper} truncation"
            );
            let mut extra = rom.clone();
            extra.push(0);
            assert!(!supported(&extra));
            for (offset, value) in [(4, 0), (4, 255), (5, 255), (6, rom[6] | 4), (7, rom[7] | 8)] {
                let mut invalid = rom.clone();
                invalid[offset] = value;
                assert!(
                    !supported(&invalid),
                    "mapper {mapper} invalid header {offset}"
                );
            }
        }
    }
    mod input_sample {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/games/samples/nes.rs"
        ));
    }
    #[test]
    fn signal_lane_sample_wins_misses_and_restarts_with_real_joypad_input() {
        let bytes = input_sample::cartridge();
        assert!(supported(&bytes));
        assert!(!input_sample::NAME.is_empty() && input_sample::TIP.contains("Start"));
        let mut game = Console::new(&bytes).unwrap();
        // Power-on RAM is random until the cartridge clears it after two
        // vblanks. Exercise the case where it already looks like a win.
        let super::Hardware::Nes(deck) = &mut game.hardware else {
            panic!("expected a NES cartridge");
        };
        deck.wram_mut()[0] = 16;
        game.resume(0);
        let mut previous = game.deck().wram()[0];
        let reached_target = (0..200).any(|_| {
            game.tick(17., 0).expect("sample frame");
            let current = game.deck().wram()[0];
            let moved_to_target = previous == 15 && current == 16;
            previous = current;
            moved_to_target
        });
        assert!(reached_target, "marker must move to target");
        game.tick(17., 16).unwrap();
        assert_eq!(game.deck().wram()[2], 1, "green win");
        game.tick(17., 0).unwrap();
        game.tick(17., 1024).unwrap();
        assert_eq!(game.deck().wram()[2], 0, "Start clears result");
        assert_eq!(game.deck().wram()[0], 0, "Start resets marker");
        game.tick(17., 0).unwrap();
        game.tick(17., 16).unwrap();
        assert_eq!(game.deck().wram()[2], 2, "early press misses");
        game.tick(17., 0).unwrap();
        game.tick(17., 1024).unwrap();
        assert_eq!(game.deck().wram()[2], 0);
        assert!(!game.stopped);
    }
    #[test]
    fn real_cartridge_samples_held_released_and_short_inputs() {
        let mut game = Console::new(&fixture()).unwrap();
        game.resume(16);
        let frame = game.tick(0., 16).unwrap();
        assert_eq!(frame.as_bytes(0).unwrap().len(), 256 * 240 * 4);
        assert_eq!(game.deck().wram()[0] & 1, 0);
        assert!(!game.deck().audio_samples().is_empty());
        assert!(game.tick(0., 0).is_none());
        for pad in [16, 16, 0] {
            game.tick(17., pad).unwrap();
            assert_eq!(game.deck().wram()[0] & 1, u8::from(pad != 0));
        }
        game.key("x", true);
        game.key("x", false);
        game.tick(17., 0).unwrap();
        assert_eq!(game.deck().wram()[0] & 1, 1);
        game.tick(17., 0).unwrap();
        assert_eq!(game.deck().wram()[0] & 1, 0);
    }
}
