// Original HuC6280 machine code and pixel art. No BIOS, firmware, or third-party
// game data is used. The 8 KiB HuCard boots directly from its own reset vector.
pub(crate) const NAME: &str = "Signal Gate";
pub(crate) const TIP: &str = "Press A as the white marker passes through the gold gate. Catch five signals to win. Green is a catch, red is a miss. Press Start to restart.";

pub(crate) fn cartridge() -> Vec<u8> {
    struct Program {
        bytes: Vec<u8>,
        labels: std::collections::BTreeMap<&'static str, u16>,
        refs: Vec<(usize, &'static str, bool)>,
    }
    impl Program {
        fn emit(&mut self, bytes: &[u8]) {
            self.bytes.extend_from_slice(bytes);
        }
        fn label(&mut self, name: &'static str) {
            assert!(
                self.labels
                    .insert(name, 0xe000 + self.bytes.len() as u16)
                    .is_none()
            );
        }
        fn jump(&mut self, opcode: u8, name: &'static str) {
            self.emit(&[opcode, 0, 0]);
            self.refs.push((self.bytes.len() - 2, name, false));
        }
        fn branch(&mut self, opcode: u8, name: &'static str) {
            self.emit(&[opcode, 0]);
            self.refs.push((self.bytes.len() - 1, name, true));
        }
        fn reg(&mut self, register: u8, value: u16) {
            self.emit(&[0x03, register, 0x13, value as u8, 0x23, (value >> 8) as u8]);
        }
        fn word(&mut self, value: u16) {
            self.emit(&[0x13, value as u8, 0x23, (value >> 8) as u8]);
        }
        fn address(&mut self, address: u16) {
            self.reg(0, address);
            self.emit(&[0x03, 2]);
        }
        fn cell(&mut self, x: u16, y: u16, tile: u16) {
            self.address(y * 32 + x);
            self.word(tile);
        }
        fn palette(&mut self, index: u16, color: u16) {
            for (address, value) in [
                (0x0402u16, index as u8),
                (0x0403, (index >> 8) as u8),
                (0x0404, color as u8),
                (0x0405, (color >> 8) as u8),
            ] {
                self.emit(&[0xa9, value, 0x8d, address as u8, (address >> 8) as u8]);
            }
        }
        fn marker(&mut self, clear: bool) {
            self.emit(&[
                0x03,
                0,
                0xa5,
                0,
                0x18,
                0x69,
                0xa0,
                0x8d,
                2,
                0,
                0x23,
                1,
                0x03,
                2,
                0x13,
                if clear { 0 } else { 1 },
            ]);
            if clear {
                self.emit(&[0x23, 1]);
            } else {
                self.emit(&[0xa5, 6, 0x8d, 3, 0]);
            }
        }
    }
    let mut p = Program {
        bytes: vec![],
        labels: Default::default(),
        refs: vec![],
    };
    p.emit(&[
        0x78, 0xd8, 0xd4, 0xa9, 0xff, 0x53, 1, 0xa9, 0xf8, 0x53, 2, 0xa2, 0xff, 0x9a,
    ]);
    // Map IO at $0000, RAM at $2000, and keep the cartridge at $E000.
    p.emit(&[0xa9, 0, 0x8d, 0, 4, 0x8d, 0, 12, 0xa9, 7, 0x8d, 2, 20]);
    for (r, v) in [
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 0),
        (10, 0x0202),
        (11, 0x041f),
        (12, 0x1702),
        (13, 223),
        (14, 12),
        (15, 0),
    ] {
        p.reg(r, v);
    }
    p.address(0);
    p.emit(&[0xa2, 0, 0xa0, 4]);
    p.label("clear_bat");
    p.word(0x100);
    p.emit(&[0xe8]);
    p.branch(0xd0, "clear_bat");
    p.emit(&[0x88]);
    p.branch(0xd0, "clear_bat");
    p.address(0x1000);
    for _ in 0..16 {
        p.word(0);
    }
    for _ in 0..8 {
        p.word(0x00ff);
    }
    for _ in 0..8 {
        p.word(0);
    }
    // The small font is hand drawn for this game. Each row is five pixels wide.
    let glyphs: &[(u8, [u8; 7])] = &[
        (b'A', [14, 17, 17, 31, 17, 17, 17]),
        (b'C', [14, 17, 16, 16, 16, 17, 14]),
        (b'E', [31, 16, 16, 30, 16, 16, 31]),
        (b'F', [31, 16, 16, 30, 16, 16, 16]),
        (b'G', [14, 17, 16, 23, 17, 17, 15]),
        (b'H', [17, 17, 17, 31, 17, 17, 17]),
        (b'I', [14, 4, 4, 4, 4, 4, 14]),
        (b'L', [16, 16, 16, 16, 16, 16, 31]),
        (b'N', [17, 25, 21, 19, 17, 17, 17]),
        (b'O', [14, 17, 17, 17, 17, 17, 14]),
        (b'P', [30, 17, 17, 30, 16, 16, 16]),
        (b'R', [30, 17, 17, 30, 20, 18, 17]),
        (b'S', [15, 16, 16, 14, 1, 1, 30]),
        (b'T', [31, 4, 4, 4, 4, 4, 4]),
        (b'U', [17, 17, 17, 17, 17, 17, 14]),
        (b'V', [17, 17, 17, 17, 17, 10, 4]),
        (b'W', [17, 17, 17, 21, 21, 21, 10]),
        (b'Y', [17, 17, 10, 4, 4, 4, 4]),
    ];
    for (_, rows) in glyphs {
        for row in rows {
            p.word(u16::from(*row << 2));
        }
        p.word(0);
        for _ in 0..8 {
            p.word(0);
        }
    }
    for (i, color) in [0x14c, 0x1b9, 0x1ff, 0x079, 0x1ca, 0x052]
        .into_iter()
        .enumerate()
    {
        p.palette((i * 16) as u16, 1);
        p.palette((i * 16 + 1) as u16, color);
    }
    p.palette(256, 1);
    for (text, x, y) in [
        ("SIGNAL GATE", 10, 3),
        ("CATCH FIVE", 11, 6),
        ("PRESS A IN GATE", 9, 21),
        ("START TO REPLAY", 9, 24),
    ] {
        for (offset, ch) in text.bytes().enumerate() {
            if let Some(i) = glyphs.iter().position(|(c, _)| *c == ch) {
                p.cell(x + offset as u16, y, 0x2102 + i as u16);
            }
        }
    }
    for x in 15..=17 {
        p.cell(x, 11, 0x1101);
        p.cell(x, 15, 0x1101);
    }
    for y in [12, 14] {
        p.cell(15, y, 0x1101);
        p.cell(17, y, 0x1101);
    }
    for x in 2..30 {
        p.cell(x, 17, 0x5101);
    }
    p.reg(5, 0x0088);
    p.label("reset");
    p.emit(&[
        0xa9, 2, 0x85, 0, 0xa9, 0, 0x85, 1, 0x85, 2, 0x85, 3, 0x85, 4, 0x85, 5, 0xa9, 0x21, 0x85, 6,
    ]);
    p.label("frame");
    p.emit(&[0xad, 0, 0, 0x29, 0x20]);
    p.branch(0xf0, "frame");
    p.marker(true);
    // Latch the physical controller and read I / Run. Bits are active low.
    p.emit(&[
        0xa9, 3, 0x8d, 0, 16, 0xa9, 1, 0x8d, 0, 16, 0xa9, 0, 0x8d, 0, 16, 0xad, 0, 16, 0x49, 0xff,
        0x29, 9, 0x85, 7,
    ]);
    p.emit(&[0x29, 8]);
    p.branch(0xf0, "no_restart");
    p.jump(0x4c, "reset");
    p.label("no_restart");
    p.emit(&[0xa5, 7, 0x29, 1, 0xc5, 4]);
    p.branch(0xf0, "input_done");
    p.emit(&[0x85, 4]);
    p.branch(0xf0, "input_done");
    p.emit(&[0xa5, 3, 0xc9, 5]);
    p.branch(0xf0, "input_done");
    p.emit(&[0xa9, 24, 0x85, 5, 0xa9, 0x31, 0x85, 6, 0xa5, 0, 0xc9, 15]);
    p.branch(0x90, "input_done");
    p.emit(&[0xc9, 18]);
    p.branch(0xb0, "input_done");
    p.emit(&[
        0xe6, 3, 0xa9, 0x41, 0x85, 6, 0xa9, 2, 0x85, 0, 0xa9, 0, 0x85, 1, 0x85, 2,
    ]);
    p.label("input_done");
    p.emit(&[0xa5, 5]);
    p.branch(0xf0, "move");
    p.emit(&[0xc6, 5]);
    p.branch(0xd0, "draw");
    p.emit(&[0xa9, 0x21, 0x85, 6]);
    p.label("move");
    p.emit(&[0xa5, 3, 0xc9, 5]);
    p.branch(0xf0, "won");
    p.emit(&[0xe6, 2, 0xa5, 2, 0xc9, 6]);
    p.branch(0x90, "draw");
    p.emit(&[0xa9, 0, 0x85, 2, 0xa5, 1]);
    p.branch(0xd0, "left");
    p.emit(&[0xe6, 0, 0xa5, 0, 0xc9, 29]);
    p.branch(0x90, "draw");
    p.emit(&[0xa9, 1, 0x85, 1]);
    p.jump(0x4c, "draw");
    p.label("left");
    p.emit(&[0xc6, 0, 0xa5, 0, 0xc9, 3]);
    p.branch(0xb0, "draw");
    p.emit(&[0xa9, 0, 0x85, 1]);
    p.jump(0x4c, "draw");
    p.label("won");
    p.emit(&[0xa9, 16, 0x85, 0, 0xa9, 0x41, 0x85, 6]);
    p.label("draw");
    p.marker(false);
    // Five score lamps light from left to right.
    for (i, x) in [12u16, 14, 16, 18, 20].into_iter().enumerate() {
        p.address(8 * 32 + x);
        p.emit(&[
            0x13,
            1,
            0xa5,
            3,
            0xc9,
            (i + 1) as u8,
            0xa9,
            0x51,
            0x90,
            2,
            0xa9,
            0x41,
            0x8d,
            3,
            0,
        ]);
    }
    p.jump(0x4c, "frame");
    assert!(p.bytes.len() < 0x1ff6);
    for (offset, name, relative) in p.refs {
        let target = p.labels[name];
        if relative {
            let distance = i32::from(target) - (0xe000 + offset as i32 + 1);
            p.bytes[offset] = i8::try_from(distance).expect("HuC6280 branch span") as u8;
        } else {
            p.bytes[offset..offset + 2].copy_from_slice(&target.to_le_bytes());
        }
    }
    p.bytes.resize(8192, 0xea);
    for vector in (0x1ff6..0x2000).step_by(2) {
        p.bytes[vector..vector + 2].copy_from_slice(&0xe000u16.to_le_bytes());
    }
    p.bytes
}

#[cfg(test)]
mod tests {
    #[test]
    fn original_hucard_is_deterministic_and_bootable() {
        let rom = super::cartridge();
        assert_eq!(rom.len(), 8192);
        assert_eq!(&rom[8190..], &[0, 0xe0]);
        assert_eq!(&rom[..3], &[0x78, 0xd8, 0xd4]);
        assert_eq!(rom, super::cartridge());
    }
}
