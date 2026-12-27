// Original NROM game generated from a small symbolic 6502 assembler.
// All machine code, graphics and palette data are part of this source.
pub(crate) const NAME: &str = "Signal Lane";
pub(crate) const TIP: &str = "Press A when the white marker is below the gold bar. Green wins, red misses. Press Start to try again.";

pub(crate) fn cartridge() -> Vec<u8> {
    struct Program {
        bytes: Vec<u8>,
        labels: std::collections::BTreeMap<&'static str, u16>,
        refs: Vec<(usize, &'static str, bool)>,
    }
    impl Program {
        fn emit(&mut self, bytes: &[u8]) {
            self.bytes.extend(bytes);
        }
        fn label(&mut self, name: &'static str) {
            assert!(
                self.labels
                    .insert(name, 0x8000 + self.bytes.len() as u16)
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
        fn address(&mut self, address: u16) {
            self.emit(&[
                0xa9,
                (address >> 8) as u8,
                0x8d,
                6,
                0x20,
                0xa9,
                address as u8,
                0x8d,
                6,
                0x20,
            ]);
        }
        fn tile(&mut self, tile: u8) {
            self.emit(&[0xa9, tile, 0x8d, 7, 0x20]);
        }
        fn cursor(&mut self, tile: u8) {
            self.emit(&[
                0xa9, 0x21, 0x8d, 6, 0x20, 0xa5, 0, 0x18, 0x69, 0xe0, 0x8d, 6, 0x20,
            ]);
            self.tile(tile);
        }
    }
    let mut p = Program {
        bytes: Vec::new(),
        labels: Default::default(),
        refs: Vec::new(),
    };
    p.emit(&[
        0x78, 0xd8, 0xa2, 0xff, 0x9a, 0xe8, 0x8e, 0, 0x20, 0x8e, 1, 0x20, 0x8e, 0x10, 0x40,
    ]);
    p.label("warmup1");
    p.emit(&[0x2c, 2, 0x20]);
    p.branch(0x10, "warmup1");
    p.label("warmup2");
    p.emit(&[0x2c, 2, 0x20]);
    p.branch(0x10, "warmup2");
    p.emit(&[0xa2, 9, 0xa9, 0]);
    p.label("clear-ram");
    p.emit(&[0x95, 0, 0xca]);
    p.branch(0x10, "clear-ram");
    p.address(0x2000);
    p.emit(&[0xa2, 0, 0xa0, 4, 0xa9, 0]);
    p.label("clear-map");
    p.emit(&[0x8d, 7, 0x20, 0xe8]);
    p.branch(0xd0, "clear-map");
    p.emit(&[0x88]);
    p.branch(0xd0, "clear-map");
    p.address(0x3f00);
    p.emit(&[0xa2, 0]);
    p.label("palette-loop");
    p.jump(0xbd, "palette");
    p.emit(&[0x8d, 7, 0x20, 0xe8, 0xe0, 32]);
    p.branch(0xd0, "palette-loop");
    p.address(0x21ce);
    for _ in 0..5 {
        p.tile(2);
    }
    p.cursor(1);
    p.emit(&[
        0xa9, 0, 0x8d, 5, 0x20, 0x8d, 5, 0x20, 0xa9, 0x80, 0x8d, 0, 0x20, 0xa9, 0x0a, 0x8d, 1, 0x20,
    ]);
    // NMI announces each vblank. Polling PPUSTATUS can suppress a vblank
    // at its boundary and lose a one-frame button pulse.
    p.label("frame");
    p.emit(&[0xa5, 8, 0xc5, 9]);
    p.branch(0xf0, "frame");
    p.emit(&[0x85, 9]);
    p.emit(&[
        0xa9, 1, 0x8d, 0x16, 0x40, 0xa9, 0, 0x8d, 0x16, 0x40, 0x85, 4, 0xa2, 8,
    ]);
    p.label("input");
    p.emit(&[0xad, 0x16, 0x40, 0x4a, 0x66, 4, 0xca]);
    p.branch(0xd0, "input");
    p.emit(&[
        0xa5, 3, 0x49, 0xff, 0x25, 4, 0x85, 6, 0xa5, 4, 0x85, 3, 0xa5, 6, 0x29, 8,
    ]);
    p.branch(0xf0, "check-result");
    p.cursor(0);
    p.emit(&[0xa9, 0, 0x85, 0, 0x85, 1, 0x85, 2]);
    p.cursor(1);
    p.address(0x3f01);
    p.tile(0x30);
    p.jump(0x4c, "present");
    p.label("check-result");
    p.emit(&[0xa5, 2]);
    p.branch(0xf0, "check-a");
    p.jump(0x4c, "present");
    p.label("check-a");
    p.emit(&[0xa5, 6, 0x29, 1]);
    p.branch(0xf0, "move");
    p.emit(&[0xa5, 0, 0xc9, 14]);
    p.branch(0x90, "miss");
    p.emit(&[0xc9, 19]);
    p.branch(0xb0, "miss");
    p.emit(&[0xa9, 1, 0x85, 2, 0xa9, 0x2a]);
    p.jump(0x4c, "result-color");
    p.label("miss");
    p.emit(&[0xa9, 2, 0x85, 2, 0xa9, 0x16]);
    p.label("result-color");
    p.emit(&[0x85, 5]);
    p.address(0x3f01);
    p.emit(&[0xa5, 5, 0x8d, 7, 0x20]);
    p.jump(0x4c, "present");
    p.label("move");
    p.emit(&[0xe6, 1, 0xa5, 1, 0xc9, 6]);
    p.branch(0x90, "present");
    p.emit(&[0xa9, 0, 0x85, 1]);
    p.cursor(0);
    p.emit(&[0xe6, 0, 0xa5, 0, 0x29, 31, 0x85, 0]);
    p.cursor(1);
    p.label("present");
    p.emit(&[
        0xa9, 0x80, 0x8d, 0, 0x20, 0xa9, 0, 0x8d, 5, 0x20, 0x8d, 5, 0x20,
    ]);
    p.jump(0x4c, "frame");
    p.label("nmi");
    p.emit(&[0x48, 0xe6, 8, 0x68, 0x40]);
    p.label("palette");
    for _ in 0..8 {
        p.emit(&[0x0f, 0x30, 0x28, 0x16]);
    }
    for (at, name, relative) in &p.refs {
        let dest = p.labels[name];
        if *relative {
            let offset = i32::from(dest) - (0x8000 + *at as i32 + 1);
            assert!((-128..=127).contains(&offset), "branch {name}");
            p.bytes[*at] = offset as i8 as u8;
        } else {
            p.bytes[*at..*at + 2].copy_from_slice(&dest.to_le_bytes());
        }
    }
    assert!(p.bytes.len() < 16378);
    let mut rom = vec![0; 16 + 16384 + 8192];
    rom[..6].copy_from_slice(b"NES\x1a\x01\x01");
    rom[16..16 + p.bytes.len()].copy_from_slice(&p.bytes);
    for vector in [16384 - 6, 16384 - 2] {
        rom[16 + vector..18 + vector].copy_from_slice(&p.labels["nmi"].to_le_bytes());
    }
    rom[16 + 16384 - 4..16 + 16384 - 2].copy_from_slice(&[0, 0x80]);
    let chr = 16 + 16384;
    rom[chr + 16..chr + 24].fill(0xff);
    rom[chr + 32 + 8..chr + 32 + 16].fill(0xff);
    rom
}
