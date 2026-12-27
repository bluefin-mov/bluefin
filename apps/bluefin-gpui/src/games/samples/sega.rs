// Original Z80 homebrew. Every instruction, tile and glyph is generated here.
// The SG-1000 uses Graphics I. SMS and Game Gear use their native mode 4.
pub(crate) const NAME: &str = "Star Quay";
pub(crate) const TIP: &str = "Move left and right to catch five falling gold stars. Three misses ends the round. Press A to play again.";

pub(crate) fn cartridge(game_gear: bool, sg1000: bool) -> Vec<u8> {
    struct Program {
        bytes: Vec<u8>,
        labels: std::collections::BTreeMap<&'static str, u16>,
        refs: Vec<(usize, &'static str)>,
        modern: bool,
    }
    impl Program {
        fn emit(&mut self, b: &[u8]) {
            self.bytes.extend_from_slice(b);
        }
        fn label(&mut self, label: &'static str) {
            assert!(self.labels.insert(label, self.bytes.len() as u16).is_none());
        }
        fn jump(&mut self, opcode: u8, label: &'static str) {
            self.emit(&[opcode, 0, 0]);
            self.refs.push((self.bytes.len() - 2, label));
        }
        fn load(&mut self, offset: u8) {
            self.emit(&[0x3a, offset, 0xc0]);
        }
        fn store(&mut self, offset: u8) {
            self.emit(&[0x32, offset, 0xc0]);
        }
        fn reg(&mut self, reg: u8, value: u8) {
            self.emit(&[0x3e, value, 0xd3, 0xbf, 0x3e, 0x80 | reg, 0xd3, 0xbf]);
        }
        fn address(&mut self, address: u16) {
            self.emit(&[0x21, address as u8, (address >> 8) as u8]);
            self.jump(0xcd, "address");
        }
        fn tile(&mut self, row: u8, col: u8, tile: u8) {
            let address = if self.modern {
                0x3800 + u16::from(row) * 64 + u16::from(col) * 2
            } else {
                0x1800 + u16::from(row) * 32 + u16::from(col)
            };
            self.address(address);
            self.emit(&[0x3e, tile, 0xd3, 0xbe]);
            if self.modern {
                self.emit(&[0xaf, 0xd3, 0xbe]);
            }
        }
        fn actor(&mut self, star: bool, tile: u8) {
            self.load(if star { 1 } else { 0 });
            self.emit(&[0x5f]); // E = column
            if star {
                self.load(2);
                self.emit(&[0x57]);
            } else {
                self.emit(&[0x16, 18]);
            }
            self.emit(&[0x3e, tile]);
            self.jump(0xcd, "draw");
        }
        fn text(&mut self, row: u8, col: u8, text: &str) {
            for (i, c) in text.bytes().enumerate() {
                self.tile(
                    row,
                    col + i as u8,
                    if c == b' ' { 0 } else { 40 + c - b'A' },
                );
            }
        }
    }
    let mut p = Program {
        bytes: vec![0; 0x100],
        labels: Default::default(),
        refs: Vec::new(),
        modern: !sg1000,
    };
    p.bytes[..3].copy_from_slice(&[0xc3, 0, 1]);
    p.bytes[0x38..0x3a].copy_from_slice(&[0xed, 0x4d]); // RETI
    p.bytes[0x66..0x68].copy_from_slice(&[0xed, 0x45]); // SMS Pause NMI
    p.emit(&[0xf3, 0x31, 0xf0, 0xc3]); // DI; stack fits SG-1000's 1 KiB RAM
    p.emit(&[0x21, 0, 0xc0, 0x01, 0xe0, 3]);
    p.label("clear-ram");
    p.emit(&[0xaf, 0x77, 0x23, 0x0b, 0x78, 0xb1]);
    p.jump(0xc2, "clear-ram");
    // Silence all four PSG channels. The demo contains no music.
    for value in [0x9f, 0xbf, 0xdf, 0xff] {
        p.emit(&[0x3e, value, 0xd3, 0x7f]);
    }
    for (reg, value) in [
        (0, if sg1000 { 0 } else { 4 }),
        (1, 0x80),
        (2, if sg1000 { 6 } else { 0x0e }),
        (3, 0x80),
        (4, 0),
        (5, if sg1000 { 0x36 } else { 0x7e }),
        (6, 0),
        (7, 1),
    ] {
        p.reg(reg, value);
    }
    p.address(0);
    p.emit(&[0x01, 0, 0x40]);
    p.label("clear");
    p.emit(&[0xaf, 0xd3, 0xbe, 0x0b, 0x78, 0xb1]);
    p.jump(0xc2, "clear");
    // Hide all sprites via the terminator in the sprite attribute table.
    p.address(if sg1000 { 0x1b00 } else { 0x3f00 });
    p.emit(&[0x3e, 0xd0, 0xd3, 0xbe]);
    p.address(0);
    p.jump(0x21, "patterns"); // LD HL, patterns
    let pattern_len: u16 = if sg1000 { 66 * 8 } else { 66 * 32 };
    p.emit(&[0x01, pattern_len as u8, (pattern_len >> 8) as u8]);
    p.label("patterns-copy");
    p.emit(&[0x7e, 0xd3, 0xbe, 0x23, 0x0b, 0x78, 0xb1]);
    p.jump(0xc2, "patterns-copy");
    p.address(0x2000);
    for group in 0..32 {
        let color = match group {
            1 => 0x71,
            2 => 0xb1,
            3 => 0x31,
            4 => 0x91,
            _ => 0xf1,
        };
        p.emit(&[0x3e, color, 0xd3, 0xbe]);
    }
    if !sg1000 {
        p.address(0x8000); // CRAM write command
        let colors = [0u16, 0xfff, 0xff0, 0x0ff, 0x0f0, 0x00f];
        for index in 0..32 {
            let rgb = colors.get(index).copied().unwrap_or(0);
            if game_gear {
                p.emit(&[
                    0x3e,
                    rgb as u8,
                    0xd3,
                    0xbe,
                    0x3e,
                    (rgb >> 8) as u8,
                    0xd3,
                    0xbe,
                ]);
            } else {
                let color = ((rgb & 15) / 5)
                    | ((((rgb >> 4) & 15) / 5) << 2)
                    | ((((rgb >> 8) & 15) / 5) << 4);
                p.emit(&[0x3e, color as u8, 0xd3, 0xbe]);
            }
        }
    }
    p.text(3, 11, "STAR QUAY");
    p.text(20, 12, "A RETRY");
    for col in 7..25 {
        p.tile(7, col, 1);
        p.tile(19, col, 1);
    }
    for row in 8..19 {
        p.tile(row, 7, 2);
        p.tile(row, 24, 2);
    }
    p.reg(1, 0xc0); // Display enabled, interrupts disabled
    p.jump(0xc3, "restart");
    p.label("frame");
    p.emit(&[0xdb, 0xbf, 0xe6, 0x80]);
    p.jump(0xca, "frame");
    p.emit(&[0xdb, 0xdc, 0x2f, 0xe6, 0x3f]);
    p.store(8);
    // Any primary-button rising edge restarts a finished round.
    p.load(7);
    p.emit(&[0x2f, 0x47]);
    p.load(8);
    p.emit(&[0xa0, 0xe6, 0x30, 0x47]);
    p.load(8);
    p.store(7);
    p.load(6);
    p.emit(&[0xb7]);
    p.jump(0xca, "running");
    p.emit(&[0x78, 0xb7]);
    p.jump(0xc2, "restart");
    p.jump(0xc3, "frame");
    p.label("running");
    p.actor(false, 0);
    // At most one tile per three frames, with a hard limit at each wall.
    p.load(3);
    p.emit(&[0x3c]);
    p.store(3);
    p.emit(&[0xfe, 3]);
    p.jump(0xda, "fall");
    p.emit(&[0xaf]);
    p.store(3);
    p.load(8);
    p.emit(&[0xe6, 0x04]);
    p.jump(0xca, "right");
    p.load(0);
    p.emit(&[0xfe, 8]);
    p.jump(0xca, "right");
    p.emit(&[0x3d]);
    p.store(0);
    p.label("right");
    p.load(8);
    p.emit(&[0xe6, 0x08]);
    p.jump(0xca, "fall");
    p.load(0);
    p.emit(&[0xfe, 23]);
    p.jump(0xca, "fall");
    p.emit(&[0x3c]);
    p.store(0);
    p.label("fall");
    p.load(9);
    p.emit(&[0x3c]);
    p.store(9);
    p.emit(&[0xfe, 6]);
    p.jump(0xda, "present");
    p.emit(&[0xaf]);
    p.store(9);
    p.actor(true, 0);
    p.load(2);
    p.emit(&[0x3c]);
    p.store(2);
    p.emit(&[0xfe, 18]);
    p.jump(0xda, "present");
    p.load(0);
    p.emit(&[0x47]);
    p.load(1);
    p.emit(&[0xb8]);
    p.jump(0xc2, "miss");
    p.load(4);
    p.emit(&[0x3c]);
    p.store(4);
    p.emit(&[0xc6, 9, 0x5f, 0x16, 5, 0x3e, 16]);
    p.jump(0xcd, "draw");
    p.load(4);
    p.emit(&[0xfe, 5]);
    p.jump(0xc2, "next-star");
    p.emit(&[0x3e, 1]);
    p.store(6);
    p.reg(7, 3);
    for col in 10..22 {
        p.tile(10, col, 24);
    }
    p.jump(0xc3, "present");
    p.label("miss");
    p.load(5);
    p.emit(&[0x3c]);
    p.store(5);
    p.emit(&[0xc6, 17, 0x5f, 0x16, 5, 0x3e, 32]);
    p.jump(0xcd, "draw");
    p.load(5);
    p.emit(&[0xfe, 3]);
    p.jump(0xc2, "next-star");
    p.emit(&[0x3e, 2]);
    p.store(6);
    p.reg(7, 9);
    for col in 10..22 {
        p.tile(10, col, 32);
    }
    p.jump(0xc3, "present");
    p.label("next-star");
    // A coprime step visits every lane before repeating.
    p.load(1);
    p.emit(&[0xd6, 8, 0xc6, 5, 0xe6, 15, 0xc6, 8]);
    p.store(1);
    p.emit(&[0x3e, 8]);
    p.store(2);
    p.label("present");
    p.actor(true, 16);
    p.actor(false, 8);
    p.jump(0xc3, "frame");
    p.label("restart");
    p.actor(false, 0);
    p.actor(true, 0);
    // Initial values are deterministic, including all timing and edge state.
    for (offset, value) in [15, 15, 8, 0, 0, 0, 0, 0, 0, 0].into_iter().enumerate() {
        p.emit(&[0x3e, value]);
        p.store(offset as u8);
    }
    for col in 10..22 {
        p.tile(10, col, 0);
    }
    for col in 10..15 {
        p.tile(5, col, 3);
    }
    for col in 18..21 {
        p.tile(5, col, 3);
    }
    p.reg(7, 1);
    p.jump(0xc3, "present");
    p.label("draw"); // A = tile, D = row, E = column
    p.emit(&[0xf5, 0x6a, 0x26, 0]);
    for _ in 0..5 {
        p.emit(&[0x29]);
    }
    p.emit(&[0x16, 0, 0x19]);
    if !sg1000 {
        p.emit(&[0x29]);
    }
    p.emit(&[0x11, 0, if sg1000 { 0x18 } else { 0x38 }, 0x19]);
    p.jump(0xcd, "address");
    p.emit(&[0xf1, 0xd3, 0xbe]);
    if !sg1000 {
        p.emit(&[0xaf, 0xd3, 0xbe]);
    }
    p.emit(&[0xc9]);
    p.label("address");
    p.emit(&[0x7d, 0xd3, 0xbf, 0x7c, 0xf6, 0x40, 0xd3, 0xbf, 0xc9]);
    p.label("patterns");
    let mut patterns = vec![0; 66 * 8];
    patterns[8..16].copy_from_slice(&[0xff, 0, 0, 0, 0, 0, 0, 0]);
    patterns[16..24].fill(0x80);
    patterns[24..32].copy_from_slice(&[0x7e, 0x42, 0x42, 0x42, 0x42, 0x42, 0x7e, 0]);
    patterns[64..72].copy_from_slice(&[0, 0, 0x81, 0xc3, 0x7e, 0x3c, 0x18, 0]);
    patterns[128..136].copy_from_slice(&[0x10, 0x38, 0x10, 0xfe, 0x7c, 0x28, 0x44, 0]);
    patterns[192..200].copy_from_slice(&[0, 1, 3, 0x86, 0xcc, 0x78, 0x30, 0]);
    patterns[256..264].copy_from_slice(&[0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81]);
    let glyphs = [
        (b'A', [14, 17, 17, 31, 17, 17, 17]),
        (b'B', [30, 17, 17, 30, 17, 17, 30]),
        (b'C', [15, 16, 16, 16, 16, 16, 15]),
        (b'E', [31, 16, 16, 30, 16, 16, 31]),
        (b'H', [17, 17, 17, 31, 17, 17, 17]),
        (b'O', [14, 17, 17, 17, 17, 17, 14]),
        (b'R', [30, 17, 17, 30, 20, 18, 17]),
        (b'T', [31, 4, 4, 4, 4, 4, 4]),
        (b'Y', [17, 17, 10, 4, 4, 4, 4]),
        (b'Q', [14, 17, 17, 17, 21, 18, 13]),
        (b'S', [15, 16, 16, 14, 1, 1, 30]),
        (b'U', [17, 17, 17, 17, 17, 17, 14]),
    ];
    for (letter, rows) in glyphs {
        let at = (40 + usize::from(letter - b'A')) * 8;
        for (dy, bits) in rows.into_iter().enumerate() {
            patterns[at + dy] = bits << 2;
        }
    }
    if sg1000 {
        p.emit(&patterns);
    } else {
        for tile in 0..66 {
            let color: u8 = match tile / 8 {
                1 => 2,
                2 => 3,
                3 => 4,
                4 => 5,
                _ => 1,
            };
            for row in 0..8 {
                for plane in 0..4 {
                    p.emit(&[if color & (1 << plane) != 0 {
                        patterns[tile * 8 + row]
                    } else {
                        0
                    }]);
                }
            }
        }
    }
    for (at, label) in p.refs {
        p.bytes[at..at + 2].copy_from_slice(&p.labels[label].to_le_bytes());
    }
    assert!(p.bytes.len() < 0x1ff0);
    let mut rom = vec![0; 32768];
    rom[..p.bytes.len()].copy_from_slice(&p.bytes);
    // Required hardware signature for ROM type detection and region metadata.
    if !sg1000 {
        rom[0x7ff0..0x7ff8].copy_from_slice(b"TMR SEGA");
        rom[0x7fff] = if game_gear { 0x6c } else { 0x4c };
        let checksum: u16 = rom[..0x7ff0]
            .iter()
            .fold(0u16, |sum, byte| sum.wrapping_add(u16::from(*byte)));
        rom[0x7ffa..0x7ffc].copy_from_slice(&checksum.to_le_bytes());
    }
    rom
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_cartridges_have_valid_vectors_and_distinct_platform_headers() {
        for (gg, sg) in [(false, false), (true, false), (false, true)] {
            let rom = cartridge(gg, sg);
            assert_eq!(rom.len(), 32768);
            assert_eq!(&rom[..3], &[0xc3, 0, 1]);
            assert_eq!(&rom[0x66..0x68], &[0xed, 0x45]);
            assert_eq!(rom[0x100], 0xf3);
            if !sg {
                assert_eq!(&rom[0x7ff0..0x7ff8], b"TMR SEGA");
            }
        }
    }
}
