//! Classic CHIP-8 and opt-in SUPER-CHIP 1.1 instructions. No system calls, executable mapping or host memory.
use super::boards::draw;

pub const KEYS: [u8; 16] = [1, 2, 3, 12, 4, 5, 6, 13, 7, 8, 9, 14, 10, 0, 11, 15];
/// Gate Dash is original Bluefin homebrew. Press 5 to begin and catch the
/// moving square inside the frame five times. A miss ends the round. Press 5
/// to retry. No external program, graphics, soundtrack or BIOS is required.
pub const SUPER_GAME: &[u8] = &[
    0x00, 0xff, 0x00, 0xe0, 0x60, 0x05, 0xf0, 0x30, 0x61, 0x3c, 0x62, 0x18, 0xd1, 0x2a, 0xf0, 0x0a,
    0x30, 0x05, 0x12, 0x0e, 0x63, 0x00, 0x66, 0x05, 0x68, 0x02, 0x00, 0xe0, 0x60, 0x00, 0x61, 0x1e,
    0x64, 0x38, 0x65, 0x18, 0xa2, 0x86, 0xd4, 0x50, 0x64, 0x04, 0x65, 0x02, 0xf3, 0x30, 0xd4, 0x5a,
    0xe6, 0xa1, 0x12, 0x30, 0xa2, 0x82, 0xd0, 0x14, 0xf8, 0x15, 0xe6, 0xa1, 0x12, 0x50, 0xf9, 0x07,
    0x39, 0x00, 0x12, 0x3a, 0xa2, 0x82, 0xd0, 0x14, 0x70, 0x02, 0x40, 0x78, 0x60, 0x00, 0x12, 0x34,
    0x8a, 0x00, 0x6b, 0x3a, 0x8a, 0xb5, 0x3f, 0x01, 0x12, 0x6a, 0x6a, 0x42, 0x8a, 0x05, 0x3f, 0x01,
    0x12, 0x6a, 0x73, 0x01, 0x33, 0x05, 0x12, 0x1a, 0x12, 0x6c, 0x63, 0x00, 0x00, 0xe0, 0xf3, 0x30,
    0x64, 0x3c, 0x65, 0x18, 0xd4, 0x5a, 0xe6, 0xa1, 0x12, 0x76, 0xf0, 0x0a, 0x30, 0x05, 0x12, 0x7a,
    0x12, 0x14, 0xf0, 0xf0, 0xf0, 0xf0, 0xff, 0xff, 0x80, 0x01, 0x80, 0x01, 0x80, 0x01, 0x80, 0x01,
    0x80, 0x01, 0x80, 0x01, 0x80, 0x01, 0x80, 0x01, 0x80, 0x01, 0x80, 0x01, 0x80, 0x01, 0x80, 0x01,
    0x80, 0x01, 0x80, 0x01, 0xff, 0xff,
];
pub const LIMIT: usize = 4096 - 512;
pub(super) const FONT: [u8; 80] = [
    0xf0, 0x90, 0x90, 0x90, 0xf0, 0x20, 0x60, 0x20, 0x20, 0x70, 0xf0, 0x10, 0xf0, 0x80, 0xf0, 0xf0,
    0x10, 0xf0, 0x10, 0xf0, 0x90, 0x90, 0xf0, 0x10, 0x10, 0xf0, 0x80, 0xf0, 0x10, 0xf0, 0xf0, 0x80,
    0xf0, 0x90, 0xf0, 0xf0, 0x10, 0x20, 0x40, 0x40, 0xf0, 0x90, 0xf0, 0x90, 0xf0, 0xf0, 0x90, 0xf0,
    0x10, 0xf0, 0xf0, 0x90, 0xf0, 0x90, 0x90, 0xe0, 0x90, 0xe0, 0x90, 0xe0, 0xf0, 0x80, 0x80, 0x80,
    0xf0, 0xe0, 0x90, 0x90, 0x90, 0xe0, 0xf0, 0x80, 0xf0, 0x80, 0xf0, 0xf0, 0x80, 0xf0, 0x80, 0x80,
];

#[derive(Clone)]
pub struct Machine {
    pressed: u16,
    ram: [u8; 4096],
    v: [u8; 16],
    stack: [usize; 16],
    sp: usize,
    pc: usize,
    index: usize,
    delay: u8,
    pub sound: u8,
    pub screen: [u64; 32],
    physical: [u128; 64],
    super_chip: bool,
    high: bool,
    // RPL flags live for this VM session, with no filesystem persistence.
    flags: [u8; 8],
    pub exited: bool,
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
            physical: [0; 64],
            super_chip: false,
            high: false,
            flags: [0; 8],
            exited: false,
            dirty: true,
            time: 0.,
            keys: [0; 16],
            pressed: 0,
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
    /// Explicit opt-in preserves the classic and curated archive profiles.
    pub fn new_super(bytes: &[u8]) -> Option<Self> {
        let mut machine = Self::new(bytes)?;
        machine.super_chip = true;
        machine.configure(30, true, false, false, true, false);
        // Original Bluefin high font, expanded from the existing five-row
        // digit shapes. It occupies interpreter memory below the program.
        for digit in 0..16 {
            for y in 0..5 {
                let nibble = FONT[digit * 5 + y] >> 4;
                let mut row = 0;
                for x in 0..4 {
                    if nibble & (8 >> x) != 0 {
                        row |= 0xc0 >> (x * 2);
                    }
                }
                machine.ram[80 + digit * 10 + y * 2] = row;
                machine.ram[81 + digit * 10 + y * 2] = row;
            }
        }
        Some(machine)
    }
    pub fn is_super(&self) -> bool {
        self.super_chip
    }
    /// Physical resolution retains half-pixel scrolling in low-resolution mode.
    pub fn dimensions(&self) -> (usize, usize) {
        if self.super_chip { (128, 64) } else { (64, 32) }
    }
    pub fn pixel(&self, x: usize, y: usize) -> bool {
        if self.super_chip {
            x < 128 && y < 64 && self.physical[y] & (1u128 << (127 - x)) != 0
        } else {
            x < 64 && y < 32 && self.screen[y] & (1u64 << (63 - x)) != 0
        }
    }
    fn super_draw(&mut self, vx: u8, vy: u8, height: usize) -> Option<()> {
        let wide = height == 0 && self.high;
        let height = if height == 0 { 16 } else { height };
        let stride = if wide { 2 } else { 1 };
        let bytes = self.ram.get(self.index..self.index + height * stride)?;
        let scale = if self.high { 1 } else { 2 };
        let width = if wide { 16 } else { 8 };
        let origin_x = (vx as usize % (128 / scale)) * scale;
        let origin_y = (vy as usize % (64 / scale)) * scale;
        let mut collided_rows = 0u8;
        for y in 0..height {
            let py = origin_y + y * scale;
            if py >= 64 {
                if self.high {
                    collided_rows += 1;
                }
                continue;
            }
            let bits = if wide {
                u16::from_be_bytes([bytes[y * 2], bytes[y * 2 + 1]])
            } else {
                (bytes[y] as u16) << 8
            };
            let mut collision = false;
            for x in 0..width {
                let px = origin_x + x * scale;
                if px >= 128 || bits & (0x8000 >> x) == 0 {
                    continue;
                }
                for dx in 0..scale {
                    let mask = 1u128 << (127 - px - dx);
                    collision |= self.physical[py] & mask != 0;
                    self.physical[py] ^= mask;
                }
            }
            // The original low-resolution routine draws into the even row,
            // then duplicates that row, including after a half-pixel scroll.
            if scale == 2 {
                self.physical[py + 1] = self.physical[py];
            }
            collided_rows += u8::from(collision);
        }
        self.v[15] = if self.high {
            collided_rows
        } else {
            u8::from(collided_rows != 0)
        };
        self.dirty = true;
        self.drew = true;
        Some(())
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
    pub(super) fn release_keys(&mut self) {
        self.keys.fill(0);
    }
    pub fn press(&mut self, key: u8) {
        if let Some(t) = self.keys.get_mut(key as usize) {
            self.pressed |= 1 << key;
            *t = 8
        }
    }
    pub fn tick(&mut self, ms: f64) {
        self.pressed = 0;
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
                if self.stopped || ((self.vblank || self.super_chip && !self.high) && self.drew) {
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
            (0, 0xc0..=0xcf) if x == 0 && self.super_chip => {
                self.physical.copy_within(0..64 - n, n);
                self.physical[..n].fill(0);
                self.dirty = true;
            }
            (0, 0xfb | 0xfc) if x == 0 && self.super_chip => {
                for row in &mut self.physical {
                    *row = if b == 0xfb { *row >> 4 } else { *row << 4 };
                }
                self.dirty = true;
            }
            (0, 0xfd) if x == 0 && self.super_chip => {
                self.exited = true;
                self.stopped = true;
                self.sound = 0;
            }
            (0, 0xfe | 0xff) if x == 0 && self.super_chip => {
                self.high = b == 0xff;
                self.dirty = true;
            }
            (0, 0xe0) if x == 0 => {
                self.screen = [0; 32];
                self.physical = [0; 64];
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
            (11, _) => self.pc = addr + self.v[if self.super_chip { x } else { 0 }] as usize,
            (12, _) => self.v[x] = draw(&mut self.random, 256) as u8 & b,
            (13, _) if self.super_chip => self.super_draw(vx, vy, n)?,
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
            (15, 0x30) if self.super_chip => self.index = 80 + 10 * (vx & 15) as usize,
            (15, 0x75) if self.super_chip && x <= 7 => {
                self.flags[..=x].copy_from_slice(&self.v[..=x])
            }
            (15, 0x85) if self.super_chip && x <= 7 => {
                self.v[..=x].copy_from_slice(&self.flags[..=x])
            }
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
        // The existing phone-screen protocol remains 64x32. A SCHIP guest
        // receives a 2x2 OR-reduced preview. Local rendering uses pixel().
        if self.super_chip {
            for y in 0..32 {
                for x in 0..64 {
                    if (0..2).any(|dy| (0..2).any(|dx| self.pixel(x * 2 + dx, y * 2 + dy))) {
                        pixels[y * 8 + x / 8] |= 128 >> (x % 8);
                    }
                }
            }
            return pixels;
        }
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
    #[test]
    fn super_mode_is_explicit_and_classic_rejects_extensions() {
        let mut classic = Machine::new(&[0x00, 0xff]).unwrap();
        assert!(classic.op().is_none());
        let mut m = Machine::new_super(&[0x00, 0xff, 0x00, 0xfe, 0x00, 0xfd]).unwrap();
        assert!(!m.high);
        assert!(m.is_super());
        assert_eq!(m.dimensions(), (128, 64));
        m.physical[0] = 1;
        m.op().unwrap();
        assert!(m.high);
        assert_eq!(m.physical[0], 1);
        m.op().unwrap();
        assert!(!m.high);
        assert_eq!(m.physical[0], 1);
        m.sound = 8;
        m.op().unwrap();
        assert!(m.exited && m.stopped);
        assert_eq!(m.sound, 0);
    }
    #[test]
    fn super_scrolls_physical_pixels_and_clips_vacated_edges() {
        let mut m =
            Machine::new_super(&[0x00, 0xfb, 0x00, 0xfc, 0x00, 0xc1, 0x00, 0xc0, 0x00, 0xe0])
                .unwrap();
        m.physical[0] = 1 << 127;
        m.physical[63] = 1;
        m.op().unwrap();
        assert_eq!(m.physical[0], 1 << 123);
        assert_eq!(m.physical[63], 0);
        m.op().unwrap();
        assert_eq!(m.physical[0], 1 << 127);
        m.op().unwrap();
        assert_eq!(m.physical[1], 1 << 127);
        assert_eq!(m.physical[0], 0);
        m.op().unwrap();
        assert_eq!(m.physical[1], 1 << 127);
        m.op().unwrap();
        assert_eq!(m.physical, [0; 64]);
    }
    #[test]
    fn super_sprite_sizes_collision_and_bounds() {
        let mut m = Machine::new_super(&[0x00, 0xff, 0xd0, 0x10, 0xd0, 0x10]).unwrap();
        m.index = 0x300;
        m.ram[0x300..0x320].fill(0xff);
        m.op().unwrap();
        m.op().unwrap();
        assert_eq!(m.physical[0], 0xffffu128 << 112);
        assert_eq!(m.physical[15], 0xffffu128 << 112);
        m.op().unwrap();
        assert_eq!(m.v[15], 16);
        assert_eq!(m.physical, [0; 64]);
        m.pc = 514;
        m.v[0] = 127;
        m.v[1] = 63;
        m.op().unwrap();
        assert_eq!(m.physical[63], 1);
        assert_eq!(m.v[15], 15);
        m.pc = 514;
        m.index = 4090;
        assert!(m.op().is_none());
        let mut low = Machine::new_super(&[0xd0, 0x10]).unwrap();
        low.index = 0x300;
        low.ram[0x300..0x310].fill(0x80);
        low.op().unwrap();
        assert_eq!(low.physical[0], 3u128 << 126);
        assert_eq!(low.physical[31], 3u128 << 126);
        assert_eq!(low.physical[32], 0);
        assert_eq!(low.frame()[0], 128);
    }
    #[test]
    fn super_low_draw_duplicates_even_rows_after_a_half_pixel_scroll() {
        let mut m = Machine::new_super(&[0x00, 0xc1, 0xd0, 0x11]).unwrap();
        m.physical[0] = 1 << 127;
        m.index = 0x300;
        m.ram[0x300] = 0;
        m.op().unwrap();
        assert_eq!(m.physical[1], 1 << 127);
        m.op().unwrap();
        assert_eq!(m.physical[0], 0);
        assert_eq!(m.physical[1], 0);
    }
    #[test]
    fn super_high_font_flags_and_register_quirks() {
        let mut m = Machine::new_super(&[
            0x60, 9, 0xf0, 0x30, 0xf7, 0x75, 0x60, 0, 0xf7, 0x85, 0xaf, 0, 0xf7, 0x55, 0xf7, 0x65,
            0xb1, 0x20,
        ])
        .unwrap();
        m.op().unwrap();
        m.op().unwrap();
        assert_eq!(m.index, 170);
        assert!(m.ram[170..180].iter().any(|b| *b != 0));
        m.op().unwrap();
        m.op().unwrap();
        assert_eq!(m.v[0], 0);
        m.op().unwrap();
        assert_eq!(m.v[0], 9);
        m.op().unwrap();
        m.op().unwrap();
        m.op().unwrap();
        assert_eq!(m.index, 0xf00);
        m.v[1] = 4;
        m.op().unwrap();
        assert_eq!(m.pc, 0x124);
        m.pc = 512;
        m.ram[512..514].copy_from_slice(&[0xff, 0x75]);
        assert!(m.op().is_none());
    }
    #[test]
    fn super_preview_keeps_remote_packet_size_and_local_detail() {
        let mut m = Machine::new_super(&[0x12, 0]).unwrap();
        m.physical[63] = 1;
        assert!(m.pixel(127, 63));
        assert!(!m.pixel(126, 63));
        assert!(!m.pixel(128, 64));
        assert_eq!(m.frame().len(), 256);
        assert_eq!(m.frame()[255], 1);
    }
    #[test]
    fn original_super_game_reaches_win_loss_and_replay() {
        fn until(m: &mut Machine, f: impl Fn(&Machine) -> bool) {
            for _ in 0..20000 {
                if f(m) {
                    return;
                }
                m.tick(1000. / 60. + 0.001);
                assert!(!m.stopped);
            }
            panic!("synthetic game state not reached");
        }
        let mut m = Machine::new_super(SUPER_GAME).unwrap();
        until(&mut m, |m| m.pc == 526);
        m.press(5);
        until(&mut m, |m| m.v[6] == 5 && m.v[0] == 60);
        m.press(5);
        until(&mut m, |m| m.v[3] == 1);
        // Complete the remaining four catches through actual button input.
        for score in 2..=5 {
            until(&mut m, |m| m.v[0] == 60 && m.v[3] == score - 1);
            m.press(5);
            until(&mut m, |m| m.v[3] == score);
        }
        until(&mut m, |m| m.pc == 634); // waiting for replay
        m.press(5);
        until(&mut m, |m| m.v[3] == 0 && m.v[0] == 4);
        m.press(5);
        until(&mut m, |m| m.pc == 634);
        assert_eq!(m.v[3], 0);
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
    pub fn release(&mut self) {
        self.0.release_keys();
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

// The host is authoritative. An invited keypad can refer only to a frame
// already shown. Never deserialize a machine snapshot supplied by a peer.
#[derive(Default)]
pub(super) struct Timeline {
    history: std::collections::VecDeque<Step>,
    frame: u16,
}
struct Step {
    before: Machine,
    frame: u16,
    keys: u16,
    delta: f64,
}
impl Timeline {
    pub fn clear(&mut self) {
        self.history.clear();
        self.frame = self.frame.wrapping_add(1);
    }
    pub fn advance(&mut self, m: &mut Machine, delta: f64, at: Option<u16>, mut keys: u16) -> u16 {
        const LIMIT: usize = 8;
        if self.history.capacity() < LIMIT {
            self.history.reserve(LIMIT);
        }
        let local = std::mem::take(&mut m.pressed);
        if keys != 0
            && let Some(at) = at
            && let Some(index) = self.history.iter().position(|s| s.frame == at)
        {
            // Limit both re-simulation work and wall-clock correction. A late
            // press beyond the window still works as ordinary immediate input.
            if self.history.range(index..).map(|s| s.delta).sum::<f64>() <= 100. {
                *m = self.history[index].before.clone();
                self.history[index].keys |= keys;
                for step in self.history.range_mut(index..) {
                    step.before = m.clone();
                    Self::apply(m, step.keys, step.delta);
                }
                m.dirty = true;
                keys = 0;
            }
        }
        if self.history.len() == LIMIT {
            self.history.pop_front();
        }
        keys |= local;
        self.history.push_back(Step {
            before: m.clone(),
            frame: self.frame,
            keys,
            delta,
        });
        Self::apply(m, keys, delta);
        self.frame = self.frame.wrapping_add(1);
        self.frame
    }
    fn apply(m: &mut Machine, keys: u16, delta: f64) {
        for k in 0..16 {
            if keys & (1 << k) != 0 {
                m.press(k);
            }
        }
        m.tick(delta)
    }
}
#[test]
fn late_key_replays_only_the_correct_interval() {
    // Increment V1 each step while key 3 is held.
    let init = || {
        let mut m = Machine::new(&[0x60, 3, 0xe0, 0xa1, 0x71, 1, 0x12, 2]).unwrap();
        m.instructions = 3;
        m
    };
    let (mut on_time, mut late) = (init(), init());
    let (mut a, mut b) = (Timeline::default(), Timeline::default());
    for n in 0..6 {
        a.advance(&mut on_time, 17., Some(1), if n == 1 { 8 } else { 0 });
        b.advance(&mut late, 17., Some(1), if n == 4 { 8 } else { 0 });
    }
    assert!(late.v[1] > 0);
    assert_eq!(
        (on_time.v, on_time.keys, on_time.pc),
        (late.v, late.keys, late.pc)
    );
    b.clear();
    assert!(b.history.is_empty());
    for _ in 0..25 {
        b.advance(&mut late, 17., None, 0);
    }
    assert_eq!(b.history.len(), 8);
}
