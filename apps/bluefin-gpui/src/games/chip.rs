//! Classic 64 × 32 CHIP-8. No system calls, executable mapping or host memory.
use super::boards::draw;

pub const KEYS: [u8; 16] = [1, 2, 3, 12, 4, 5, 6, 13, 7, 8, 9, 14, 10, 0, 11, 15];
pub const LIMIT: usize = 4096 - 512;
const FONT: [u8; 80] = [
    0xf0, 0x90, 0x90, 0x90, 0xf0, 0x20, 0x60, 0x20, 0x20, 0x70, 0xf0, 0x10, 0xf0, 0x80, 0xf0, 0xf0,
    0x10, 0xf0, 0x10, 0xf0, 0x90, 0x90, 0xf0, 0x10, 0x10, 0xf0, 0x80, 0xf0, 0x10, 0xf0, 0xf0, 0x80,
    0xf0, 0x90, 0xf0, 0xf0, 0x10, 0x20, 0x40, 0x40, 0xf0, 0x90, 0xf0, 0x90, 0xf0, 0xf0, 0x90, 0xf0,
    0x10, 0xf0, 0xf0, 0x90, 0xf0, 0x90, 0x90, 0xe0, 0x90, 0xe0, 0x90, 0xe0, 0xf0, 0x80, 0x80, 0x80,
    0xf0, 0xe0, 0x90, 0x90, 0x90, 0xe0, 0xf0, 0x80, 0xf0, 0x80, 0xf0, 0xf0, 0x80, 0xf0, 0x80, 0x80,
];

pub struct Machine {
    ram: [u8; 4096],
    v: [u8; 16],
    stack: [usize; 16],
    sp: usize,
    pc: usize,
    index: usize,
    delay: u8,
    pub sound: u8,
    pub screen: [u64; 32],
    pub dirty: bool,
    time: f64,
    keys: [u8; 16],
    random: u32,
    pub stopped: bool,
    instructions: u16,
    shift_vx: bool,
    increment_i: bool,
    reset_vf: bool,
    clip: bool,
    vblank: bool,
    drew: bool,
}
impl Machine {
    pub fn new(bytes: &[u8]) -> Option<Self> {
        if !(2..=LIMIT).contains(&bytes.len()) {
            return None;
        }
        let mut ram = [0; 4096];
        ram[..80].copy_from_slice(&FONT);
        ram[512..512 + bytes.len()].copy_from_slice(bytes);
        Some(Self {
            ram,
            v: [0; 16],
            stack: [0; 16],
            sp: 0,
            pc: 512,
            index: 0,
            delay: 0,
            sound: 0,
            screen: [0; 32],
            dirty: true,
            time: 0.,
            keys: [0; 16],
            random: super::boards::seed(),
            stopped: false,
            instructions: 12,
            shift_vx: false,
            increment_i: true,
            reset_vf: true,
            clip: true,
            vblank: false,
            drew: false,
        })
    }
    /// Archive profiles are opt-in. User imports retain the classic defaults.
    pub fn configure(
        &mut self,
        instructions: u16,
        shift_vx: bool,
        increment_i: bool,
        reset_vf: bool,
        clip: bool,
        vblank: bool,
    ) {
        self.instructions = instructions.clamp(1, 1000);
        self.shift_vx = shift_vx;
        self.increment_i = increment_i;
        self.reset_vf = reset_vf;
        self.clip = clip;
        self.vblank = vblank;
    }
    pub fn press(&mut self, key: u8) {
        if let Some(t) = self.keys.get_mut(key as usize) {
            *t = 8
        }
    }
    pub fn tick(&mut self, ms: f64) {
        self.time += ms.clamp(0., 100.);
        while self.time >= 1000. / 60. && !self.stopped {
            self.time -= 1000. / 60.;
            self.delay = self.delay.saturating_sub(1);
            self.sound = self.sound.saturating_sub(1);
            self.drew = false;
            for _ in 0..self.instructions {
                if self.op().is_none() {
                    self.stopped = true;
                    break;
                }
                if self.vblank && self.drew {
                    break;
                }
            }
            for k in &mut self.keys {
                *k = k.saturating_sub(1)
            }
        }
    }
    fn op(&mut self) -> Option<()> {
        let [a, b] = *self.ram.get(self.pc..self.pc + 2)?.first_chunk::<2>()?;
        self.pc += 2;
        let x = (a & 15) as usize;
        let y = (b >> 4) as usize;
        let n = (b & 15) as usize;
        let addr = (x << 8) + b as usize;
        let (vx, vy) = (self.v[x], self.v[y]);
        let i = self.index;
        match (a >> 4, b) {
            (0, 0xe0) if x == 0 => {
                self.screen = [0; 32];
                self.dirty = true
            }
            (0, 0xee) if x == 0 => {
                self.sp = self.sp.checked_sub(1)?;
                self.pc = self.stack[self.sp]
            }
            (1, _) => self.pc = addr,
            (2, _) => {
                *self.stack.get_mut(self.sp)? = self.pc;
                self.sp += 1;
                self.pc = addr
            }
            (3, _) => self.pc += 2 * usize::from(vx == b),
            (4, _) => self.pc += 2 * usize::from(vx != b),
            (5, _) if n == 0 => self.pc += 2 * usize::from(vx == vy),
            (6, _) => self.v[x] = b,
            (7, _) => self.v[x] = vx.wrapping_add(b),
            (8, _) => {
                let (value, flag) = match n {
                    0 => (vy, None),
                    1 => (vx | vy, self.reset_vf.then_some(false)),
                    2 => (vx & vy, self.reset_vf.then_some(false)),
                    3 => (vx ^ vy, self.reset_vf.then_some(false)),
                    4 => (vx.wrapping_add(vy), Some(vx.checked_add(vy).is_none())),
                    5 => (vx.wrapping_sub(vy), Some(vx >= vy)),
                    6 => {
                        let value = if self.shift_vx { vx } else { vy };
                        (value >> 1, Some(value & 1 != 0))
                    }
                    7 => (vy.wrapping_sub(vx), Some(vy >= vx)),
                    14 => {
                        let value = if self.shift_vx { vx } else { vy };
                        (value << 1, Some(value & 128 != 0))
                    }
                    _ => return None,
                };
                self.v[x] = value;
                if let Some(f) = flag {
                    self.v[15] = f as u8
                }
            }
            (9, _) if n == 0 => self.pc += 2 * usize::from(vx != vy),
            (10, _) => self.index = addr,
            (11, _) => self.pc = addr + self.v[0] as usize,
            (12, _) => self.v[x] = draw(&mut self.random, 256) as u8 & b,
            (13, _) if n != 0 => {
                self.v[15] = 0;
                for (dy, &bits) in self.ram.get(i..i + n)?.iter().enumerate() {
                    let y = (vy & 31) as usize + dy;
                    if self.clip && y >= 32 {
                        continue;
                    }
                    let row = &mut self.screen[y % 32];
                    for dx in 0..8 {
                        let x = (vx & 63) as usize + dx;
                        if self.clip && x >= 64 {
                            continue;
                        }
                        if bits & (128 >> dx) != 0 {
                            let mask = 1u64 << (63 - x % 64);
                            self.v[15] |= u8::from(*row & mask != 0);
                            *row ^= mask;
                        }
                    }
                }
                self.drew = true;
                self.dirty = true;
            }
            (14, 0x9e | 0xa1) => {
                self.pc += 2 * usize::from((self.keys[(vx & 15) as usize] != 0) == (b == 0x9e))
            }
            (15, 7) => self.v[x] = self.delay,
            (15, 10) => {
                if let Some(k) = self.keys.iter().position(|&t| t > 0) {
                    self.v[x] = k as u8;
                    self.keys[k] = 0;
                } else {
                    self.pc -= 2
                }
            }
            (15, 0x15) => self.delay = vx,
            (15, 0x18) => self.sound = vx,
            (15, 0x1e) => self.index = (i + vx as usize) & 4095,
            (15, 0x29) => self.index = 5 * (vx & 15) as usize,
            (15, 0x33) => {
                self.ram
                    .get_mut(i..i + 3)?
                    .copy_from_slice(&[vx / 100, vx / 10 % 10, vx % 10])
            }
            (15, 0x55) => {
                self.ram.get_mut(i..=i + x)?.copy_from_slice(&self.v[..=x]);
                if self.increment_i {
                    self.index = (i + x + 1) & 4095
                }
            }
            (15, 0x65) => {
                self.v[..=x].copy_from_slice(self.ram.get(i..=i + x)?);
                if self.increment_i {
                    self.index = (i + x + 1) & 4095
                }
            }
            _ => return None,
        }
        Some(())
    }
    pub fn frame(&self) -> [u8; 256] {
        let mut pixels = [0; 256];
        for (out, row) in pixels.chunks_exact_mut(8).zip(self.screen) {
            out.copy_from_slice(&row.to_be_bytes());
        }
        pixels
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn instructions_wait_draw_collision() {
        let mut m = Machine::new(&[0xf0, 10, 0xf0, 0x29, 0xd1, 0x25, 0xd1, 0x25]).unwrap();
        m.op().unwrap();
        assert_eq!(m.pc, 512);
        m.press(3);
        for _ in 0..3 {
            m.op().unwrap()
        }
        assert_eq!(m.screen[0], 0xf000000000000000);
        m.op().unwrap();
        assert_eq!(m.v[15], 1);
        assert_eq!(m.screen, [0; 32]);
    }
    #[test]
    fn archive_profile_controls_shift_logic_and_load_without_changing_defaults() {
        let bytes = [0x60, 6, 0x61, 2, 0x80, 0x16, 0xaf, 0, 0xf1, 0x55];
        let mut classic = Machine::new(&bytes).unwrap();
        let mut modern = Machine::new(&bytes).unwrap();
        modern.configure(15, true, false, false, false, false);
        for _ in 0..5 {
            classic.op().unwrap();
            modern.op().unwrap();
        }
        assert_eq!(classic.v[0], 1);
        assert_eq!(modern.v[0], 3);
        assert_eq!(classic.index, 0xf02);
        assert_eq!(modern.index, 0xf00);
        classic.v[15] = 1;
        modern.v[15] = 1;
        classic.ram[522..524].copy_from_slice(&[0x80, 0x11]);
        modern.ram[522..524].copy_from_slice(&[0x80, 0x11]);
        classic.op().unwrap();
        modern.op().unwrap();
        assert_eq!(classic.v[15], 0);
        assert_eq!(modern.v[15], 1);
    }
    #[test]
    fn archive_profile_wraps_sprites_and_limits_vblank() {
        let bytes = [0x60, 63, 0x61, 31, 0xa0, 0, 0xd0, 0x11, 0xd0, 0x11, 0x12, 6];
        let mut wrapped = Machine::new(&bytes).unwrap();
        wrapped.configure(20, false, true, false, false, true);
        wrapped.tick(1000. / 60.);
        assert_eq!(wrapped.pc, 520);
        assert_eq!(wrapped.screen[31], 0xe000000000000001);
        wrapped.tick(1000. / 60.);
        assert_eq!(wrapped.screen, [0; 32]);
    }
    #[test]
    fn untrusted_input_is_bounded() {
        assert!(Machine::new(&vec![0; LIMIT + 1]).is_none());
        for bytes in [
            &[0x22, 0, 0, 0],
            [0, 0xee, 0, 0].as_ref(),
            &[0xaf, 255, 0xf0, 0x33],
            &[0x1f, 255, 0, 0],
        ] {
            let mut m = Machine::new(bytes).unwrap();
            m.tick(1e9);
            assert!(m.stopped);
        }
        let mut m = Machine::new(&[0x12, 0]).unwrap();
        m.tick(f64::INFINITY);
        assert!(!m.stopped);
    }
}

// An invited phone can lend the display a running game. Only a packed
// framebuffer crosses the connection. Programs stay in this browser's memory.
#[cfg(all(target_family = "wasm", feature = "static-site"))]
#[wasm_bindgen::prelude::wasm_bindgen]
pub struct PocketGame(Machine);
#[cfg(all(target_family = "wasm", feature = "static-site"))]
#[wasm_bindgen::prelude::wasm_bindgen]
impl PocketGame {
    #[wasm_bindgen::prelude::wasm_bindgen(constructor)]
    pub fn open(bytes: &[u8]) -> Result<Self, wasm_bindgen::JsValue> {
        Machine::new(bytes)
            .map(Self)
            .ok_or_else(|| "Invalid CHIP-8 file".into())
    }
    pub fn step(&mut self, elapsed: f64, mask: u16) -> Vec<u8> {
        for i in 0..16 {
            if mask & (1 << i) != 0 {
                self.0.press(i)
            }
        }
        self.0.tick(elapsed);
        if self.0.stopped {
            return Vec::new();
        }
        let mut packet = vec![3];
        packet.extend_from_slice(&self.0.frame());
        packet
    }
}
