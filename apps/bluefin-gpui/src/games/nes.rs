//! Desktop player for a bounded subset of iNES. TetaNES owns CPU, PPU,
//! APU and mapper behavior. No path, external save or device goes to the core.
use super::*;
use bluefin_universal::gamepad::GameAudio;
use tetanes_core::{input::JoypadBtn, prelude::*, video::VideoFilter};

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
pub struct Console {
    deck: ControlDeck,
    audio: Option<GameAudio>,
    step: f64,
    elapsed: f64,
    keyboard: u32,
    pulses: u32,
    blocked: u32,
    pub stopped: bool,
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
        Some(Box::new(Self {
            deck,
            audio: None,
            step,
            elapsed: step,
            keyboard: 0,
            pulses: 0,
            blocked: 0,
            stopped: false,
        }))
    }
    pub fn resume(&mut self, pad: u32) {
        self.blocked = pad;
        if self.audio.is_none() && !cfg!(test) {
            self.audio = GameAudio::new();
        }
    }
    pub fn silence(&mut self) {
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
    pub fn tick(&mut self, delta: f64, pad: u32) -> Option<Arc<RenderImage>> {
        self.blocked &= pad;
        self.elapsed += delta;
        if self.elapsed < self.step || self.stopped {
            return None;
        }
        let frames = (self.elapsed / self.step).floor().min(2.) as usize;
        self.elapsed %= self.step;
        for _ in 0..frames {
            let held = (pad & !self.blocked) | self.keyboard | std::mem::take(&mut self.pulses);
            let input = self.deck.joypad_mut(Player::One);
            for (bit, button) in BUTTONS {
                input.set_button(button, held & bit != 0)
            }
            if self.deck.clock_frame().is_err() {
                self.stopped = true;
                self.silence();
                return None;
            }
            if let Some(audio) = &self.audio {
                audio.queue(self.deck.audio_samples())
            }
        }
        let frame = image::RgbaImage::from_raw(256, 240, self.deck.frame_buffer().to_vec())?;
        Some(image_for(frame))
    }
}
#[cfg(test)]
mod tests {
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
    #[test]
    fn real_cartridge_samples_held_released_and_short_inputs() {
        let mut game = Console::new(&fixture()).unwrap();
        game.resume(16);
        let frame = game.tick(0., 16).unwrap();
        assert_eq!(frame.as_bytes(0).unwrap().len(), 256 * 240 * 4);
        assert_eq!(game.deck.wram()[0] & 1, 0);
        assert!(!game.deck.audio_samples().is_empty());
        assert!(game.tick(0., 0).is_none());
        for pad in [16, 16, 0] {
            game.tick(17., pad).unwrap();
            assert_eq!(game.deck.wram()[0] & 1, u8::from(pad != 0));
        }
        game.key("x", true);
        game.key("x", false);
        game.tick(17., 0).unwrap();
        assert_eq!(game.deck.wram()[0] & 1, 1);
        game.tick(17., 0).unwrap();
        assert_eq!(game.deck.wram()[0] & 1, 0);
    }
}
