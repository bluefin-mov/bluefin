//! Cartridge-only jgenesis frontend. No disc, firmware, network or filesystem
//! handles cross this boundary. One owned core per active/suspended game.
use jgenesis_common::frontend::{
    AudioOutput, Color, ConstantInputPoller, EmulatorTrait, FrameSize, FrameTiming,
    RenderFrameOptions, Renderer, SaveWriter, TickEffect,
};
use pce_core::api::{PcEngineEmulator, PceEmulatorConfig};
use smsgg_core::{SmsGgEmulator, SmsGgEmulatorConfig, SmsGgHardware};

pub const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    MasterSystem,
    GameGear,
    Sg1000,
    PcEngine,
}
impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "sms" => Self::MasterSystem,
            "gg" | "gamegear" => Self::GameGear,
            "sg" | "sg1000" => Self::Sg1000,
            "pce" => Self::PcEngine,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::MasterSystem => "Master System",
            Self::GameGear => "Game Gear",
            Self::Sg1000 => "SG-1000",
            Self::PcEngine => "PC Engine / TurboGrafx-16",
        }
    }
    pub fn files(self) -> &'static str {
        match self {
            Self::MasterSystem => "Master System cartridges (.sms)",
            Self::GameGear => "Game Gear cartridges (.gg)",
            Self::Sg1000 => "SG-1000 cartridges (.sg or .sg1000)",
            Self::PcEngine => "HuCard cartridges (.pce)",
        }
    }
    pub fn controls(self) -> &'static str {
        match self {
            Self::MasterSystem => "A and B are buttons 1 and 2. Start pauses the console.",
            Self::GameGear => "A and B are buttons 1 and 2. Press Start to begin.",
            Self::Sg1000 => "Move with the D-pad. A and B are buttons 1 and 2.",
            Self::PcEngine => "A and B are I and II. Start is Run. Select changes options.",
        }
    }
    // These machines can run headerless homebrew. Do not require a vendor
    // signature. Check bank geometry and remove a copier prefix only at boot.
    pub fn accepts(self, len: usize) -> bool {
        let bank = if self == Self::Sg1000 { 1024 } else { 8192 };
        (bank..=LIMIT).contains(&len) && matches!(len % bank, 0 | 512)
    }
}

enum Core {
    Sega(Box<SmsGgEmulator>),
    HuCard(Box<PcEngineEmulator>),
}

pub struct Player {
    pub kind: Kind,
    core: Core,
    pub video: Video,
    pub sound: Sound,
    save: Session,
    second_pad: u32,
}

#[derive(Default)]
pub struct Video {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub aspect: f32,
    pub step_ms: f64,
}
impl Renderer for Video {
    type Err = &'static str;
    fn render_frame(
        &mut self,
        buffer: &[Color],
        size: FrameSize,
        timing: FrameTiming,
        opts: RenderFrameOptions,
    ) -> Result<(), Self::Err> {
        let FrameSize { width, height } = size;
        if !(1..=2048).contains(&width)
            || !(1..=512).contains(&height)
            || !(30.0..=75.0).contains(&timing.average_fps)
        {
            return Err("Unsupported frame timing or dimensions");
        }
        let colors = buffer
            .get(..(width * height) as usize)
            .ok_or("Incomplete frame")?;
        self.width = width;
        self.height = height;
        self.step_ms = 1000.0 / timing.average_fps;
        self.aspect =
            width as f32 / height as f32 * opts.pixel_aspect_ratio.map_or(1., |a| a.get() as f32);
        self.pixels.clear();
        self.pixels.reserve(colors.len() * 4);
        for c in colors {
            self.pixels.extend_from_slice(&[c.r, c.g, c.b, 255]);
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Sound(pub Vec<f32>);
impl AudioOutput for Sound {
    type Err = &'static str;
    fn push_sample(&mut self, l: f64, r: f64) -> Result<(), Self::Err> {
        if self.0.len() >= 4096 {
            return Err("Audio overrun");
        }
        self.0.push(((l + r) * 0.5).clamp(-1., 1.) as f32);
        Ok(())
    }
}

// Core save callbacks update a bounded memory buffer. Persistence happens on
// checkpoints rather than on the emulation thread for each SRAM write.
struct Session {
    key: String,
    data: Option<Vec<u8>>,
    saved: Option<Vec<u8>>,
    dirty: bool,
}
impl SaveWriter for Session {
    type Err = &'static str;
    fn load_bytes(&mut self, ext: &str) -> Result<Vec<u8>, Self::Err> {
        if ext != "sav" {
            return Err("Unsupported save kind");
        }
        self.data.clone().ok_or("No saved battery")
    }
    fn persist_bytes(&mut self, ext: &str, data: &[u8]) -> Result<(), Self::Err> {
        if ext != "sav" || data.len() > 256 * 1024 {
            return Err("Unsupported save kind or size");
        }
        if self.data.as_deref() != Some(data) {
            self.data = Some(data.to_vec());
            self.dirty = true;
        }
        Ok(())
    }
    fn load_serialized<D: bincode::Decode<()>>(&mut self, _: &str) -> Result<D, Self::Err> {
        Err("No serialized saves")
    }
    fn persist_serialized<E: bincode::Encode>(&mut self, _: &str, _: E) -> Result<(), Self::Err> {
        Err("No serialized saves")
    }
}
pub(super) fn save_identity(kind: Kind, rom: &[u8]) -> String {
    let rom = if rom.len() % 1024 == 512 {
        &rom[512..]
    } else {
        rom
    };
    super::saves::identity(kind.name(), rom)
}

fn advance<E: EmulatorTrait>(
    core: &mut E,
    inputs: E::Inputs,
    video: &mut Video,
    sound: &mut Sound,
    save: &mut Session,
) -> Option<()> {
    let mut poller = ConstantInputPoller(&inputs);
    sound.0.clear();
    // A tick advances at least one CPU cycle. Cap runaway frames, including
    // programs that reconfigure display timing before vertical blank.
    for _ in 0..160_000 {
        match core.tick(video, sound, &mut poller, save).ok()? {
            TickEffect::FrameRendered => return Some(()),
            TickEffect::None => {}
        }
    }
    None
}

impl Player {
    pub fn new(kind: Kind, mut rom: Vec<u8>) -> Option<Self> {
        if !kind.accepts(rom.len()) {
            return None;
        }
        let key = save_identity(kind, &rom);
        let data = super::saves::load(&key);
        let mut save = Session {
            saved: data.clone(),
            data,
            key,
            dirty: false,
        };
        if rom.len() % 1024 == 512 {
            rom.drain(..512);
        }
        let core = match kind {
            Kind::PcEngine => {
                let config = PceEmulatorConfig {
                    load_disc_into_ram: false,
                    always_emulate_cd_rom: false,
                    region: Default::default(),
                    system_card_model: Default::default(),
                    cpu_fast_clock_divider: pce_config::NATIVE_FAST_CPU_DIVIDER.try_into().ok()?,
                    aspect_ratio: Default::default(),
                    palette: Default::default(),
                    crop_overscan: true,
                    remove_sprite_limits: false,
                    quantize_adpcm_output: true,
                    psg_audio_resampler: Default::default(),
                    psg_channels_enabled: [true; 6],
                    psg_enabled: true,
                    cd_da_enabled: false,
                    adpcm_enabled: false,
                    psg_volume_adjustment_db: 0.,
                    cd_da_volume_adjustment_db: 0.,
                    adpcm_volume_adjustment_db: 0.,
                    input_device: Default::default(),
                    turbo_tap_connected: [false; 5],
                    turbo_tap_gamepad_types: Default::default(),
                    allow_opposing_joypad_directions: false,
                    allow_simultaneous_run_select: false,
                };
                Core::HuCard(Box::new(PcEngineEmulator::create(
                    rom, None, config, &mut save,
                )))
            }
            _ => {
                let hardware = match kind {
                    Kind::MasterSystem => SmsGgHardware::MasterSystem,
                    Kind::Sg1000 => SmsGgHardware::Sg1000,
                    Kind::GameGear => SmsGgHardware::GameGear,
                    Kind::PcEngine => unreachable!(),
                };
                let config = SmsGgEmulatorConfig {
                    sms_timing_mode: Default::default(),
                    sms_model: Default::default(),
                    forced_psg_version: None,
                    sms_aspect_ratio: Default::default(),
                    gg_aspect_ratio: Default::default(),
                    remove_sprite_limit: false,
                    forced_region: None,
                    sms_crop_vertical_border: true,
                    sms_crop_left_border: false,
                    gg_frame_blending: false,
                    gg_use_sms_resolution: false,
                    psg_channels_enabled: [true; 4],
                    fm_sound_unit_enabled: kind == Kind::MasterSystem,
                    z80_divider: smsgg_config::NATIVE_Z80_DIVIDER.try_into().ok()?,
                    allow_opposing_joypad_directions: false,
                    cheat_codes: vec![],
                };
                let mut sega = SmsGgEmulator::create(Some(rom), None, hardware, config, &mut save);
                sega.update_audio_output_frequency(48_000);
                Core::Sega(Box::new(sega))
            }
        };
        Some(Self {
            kind,
            core,
            video: Video {
                aspect: 4. / 3.,
                ..Default::default()
            },
            sound: Sound::default(),
            save,
            second_pad: 0,
        })
    }

    /// Internal checkpoints stay with this player and never accept imported state.
    pub(super) fn snapshot(&self) -> Option<Vec<u8>> {
        let bytes = match &self.core {
            Core::Sega(core) => bincode::encode_to_vec(
                (core.to_save_state(), &self.save.data),
                bincode::config::standard(),
            )
            .ok()?,
            Core::HuCard(core) => bincode::encode_to_vec(
                (core.to_save_state(), &self.save.data),
                bincode::config::standard(),
            )
            .ok()?,
        };
        (bytes.len() <= 2 * 1024 * 1024).then_some(bytes)
    }
    pub(super) fn restore(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() > 2 * 1024 * 1024 {
            return false;
        }
        let config = bincode::config::standard().with_limit::<2097152>();
        let data = match &mut self.core {
            Core::Sega(core) => {
                let Ok(((state, data), used)) = bincode::decode_from_slice::<
                    (<SmsGgEmulator as EmulatorTrait>::SaveState, Option<Vec<u8>>),
                    _,
                >(bytes, config) else {
                    return false;
                };
                if used != bytes.len() {
                    return false;
                }
                core.load_state(state);
                if core.force_render(&mut self.video).is_err() {
                    return false;
                }
                data
            }
            Core::HuCard(core) => {
                let Ok(((state, data), used)) = bincode::decode_from_slice::<
                    (
                        <PcEngineEmulator as EmulatorTrait>::SaveState,
                        Option<Vec<u8>>,
                    ),
                    _,
                >(bytes, config) else {
                    return false;
                };
                if used != bytes.len() {
                    return false;
                }
                core.load_state(state);
                if core.force_render(&mut self.video).is_err() {
                    return false;
                }
                data
            }
        };
        // Preserve the persisted revision as the expected write generation.
        // Only the emulated timeline and its pending battery bytes rewind.
        self.save.dirty = self.save.data != data;
        self.save.data = data;
        self.sound.0.clear();
        self.second_pad = 0;
        true
    }
    pub fn checkpoint(&mut self) -> bool {
        if !self.save.dirty {
            return true;
        }
        let Some(data) = &self.save.data else {
            return true;
        };
        if data.is_empty() {
            self.save.dirty = false;
            return true;
        }
        if !super::saves::save(&self.save.key, data, &mut self.save.saved) {
            return false;
        }
        self.save.dirty = false;
        true
    }
    pub fn supports_second_pad(&self) -> bool {
        matches!(self.kind, Kind::MasterSystem | Kind::Sg1000)
    }
    pub fn second_pad(&mut self, state: u32) {
        self.second_pad = if self.supports_second_pad() { state } else { 0 };
    }
    pub fn frame(&mut self, held: u32) -> Option<()> {
        let down = |bit: u32| held & bit != 0;
        match &mut self.core {
            Core::Sega(core) => {
                let mut input = smsgg_config::SmsGgInputs::default();
                input.p1.up = down(1);
                input.p1.down = down(2);
                input.p1.left = down(4);
                input.p1.right = down(8);
                input.p1.button1 = down(16);
                input.p1.button2 = down(4096);
                input.pause = down(1024);
                input.p2.up = self.second_pad & 1 != 0;
                input.p2.down = self.second_pad & 2 != 0;
                input.p2.left = self.second_pad & 4 != 0;
                input.p2.right = self.second_pad & 8 != 0;
                input.p2.button1 = self.second_pad & 16 != 0;
                input.p2.button2 = self.second_pad & 4096 != 0;
                advance(
                    core.as_mut(),
                    input,
                    &mut self.video,
                    &mut self.sound,
                    &mut self.save,
                )
            }
            Core::HuCard(core) => {
                let mut input = pce_config::PceInputs::default();
                input.p1.up = down(1);
                input.p1.down = down(2);
                input.p1.left = down(4);
                input.p1.right = down(8);
                input.p1.button1 = down(16);
                input.p1.button2 = down(4096);
                input.p1.run = down(1024);
                input.p1.select = down(2048);
                advance(
                    core.as_mut(),
                    input,
                    &mut self.video,
                    &mut self.sound,
                    &mut self.save,
                )
            }
        }
    }
}
