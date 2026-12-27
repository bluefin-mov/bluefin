//! Original boot-firmware-free cartridge built from a small LR35902 program.
//! No third-party program, logo, font, art or audio is embedded.
pub(crate) const NAME: &str = "Harbor Catch";
pub(crate) const TIP: &str =
    "Move Left or Right under the gem, then press A. Catch five. A restarts after winning.";

struct Program {
    bytes: Vec<u8>,
    labels: std::collections::BTreeMap<&'static str, usize>,
    jumps: Vec<(usize, &'static str)>,
}
impl Program {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            labels: Default::default(),
            jumps: Vec::new(),
        }
    }
    fn op(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }
    fn label(&mut self, name: &'static str) {
        assert!(self.labels.insert(name, self.bytes.len() + 0x150).is_none());
    }
    fn jump(&mut self, opcode: u8, name: &'static str) {
        self.op(&[opcode, 0, 0]);
        self.jumps.push((self.bytes.len() - 2, name));
    }
    fn finish(mut self) -> Vec<u8> {
        for (position, name) in self.jumps {
            let address = self.labels[&name] as u16;
            self.bytes[position..position + 2].copy_from_slice(&address.to_le_bytes());
        }
        self.bytes
    }
}

/// ROM-only, no battery/save data and no embedded vendor boot firmware.
/// Color mode changes the palette while keeping identical game rules.
pub(crate) fn cartridge(color: bool) -> Vec<u8> {
    let mut p = Program::new();
    p.op(&[
        0xf3, 0x31, 0xfe, 0xdf, 0xaf, 0xe0, 0x40, 0xe0, 0x42, 0xe0, 0x43, 0xe0, 0x4f,
    ]);
    // Clear the complete background map while LCD is disabled.
    p.op(&[0x21, 0x00, 0x98, 0x01, 0x00, 0x04]);
    p.label("clear");
    p.op(&[0xaf, 0x22, 0x0b, 0x78, 0xb1]);
    p.jump(0xc2, "clear");
    // Own monochrome shapes. Color mode uses the same color index with a sea palette.
    let shapes: [[u8; 8]; 4] = [
        [0; 8],
        [0x10, 0x10, 0x38, 0x7c, 0xfe, 0xfe, 0x7c, 0x38],
        [0x10, 0x38, 0x7c, 0xfe, 0x7c, 0x38, 0x10, 0],
        [0xff, 0xdb, 0xdb, 0x7e, 0x3c, 0x18, 0x18, 0x7e],
    ];
    p.op(&[0x21, 0, 0x80]);
    for tile in shapes {
        for row in tile {
            p.op(&[0x3e, row, 0x22, 0xaf, 0x22]);
        }
    }
    p.op(&[0x3e, 0xe4, 0xe0, 0x47]);
    if color {
        p.op(&[0x3e, 0x80, 0xe0, 0x68]);
        for byte in [0x21, 0x04, 0x7f, 0x77, 0x00, 0x56, 0xff, 0x7f] {
            p.op(&[0x3e, byte, 0xe0, 0x69]);
        }
    }
    // Position, previous input, score and target live in private cartridge RAM.
    p.op(&[
        0xaf, 0xea, 0x00, 0xc0, 0xea, 0x01, 0xc0, 0xea, 0x02, 0xc0, 0x3e, 9, 0xea, 0x03, 0xc0,
        0x3e, 0x91, 0xe0, 0x40,
    ]);
    p.jump(0xc3, "render");
    p.label("frame");
    p.label("visible");
    p.op(&[0xf0, 0x44, 0xfe, 144]);
    p.jump(0xd2, "visible");
    p.label("blank");
    p.op(&[0xf0, 0x44, 0xfe, 144]);
    p.jump(0xda, "blank");
    // P1 direction bits plus A at bit 4, then rising edges only.
    p.op(&[
        0x3e, 0x20, 0xe0, 0, 0xf0, 0, 0xf0, 0, 0x2f, 0xe6, 3, 0x47, 0x3e, 0x10, 0xe0, 0, 0xf0, 0,
        0xf0, 0, 0x2f, 0xe6, 1, 0xcb, 0x37, 0xb0, 0x4f, 0xfa, 1, 0xc0, 0xa9, 0xa1, 0x47, 0x79,
        0xea, 1, 0xc0,
    ]);
    p.op(&[0xfa, 2, 0xc0, 0xfe, 5]);
    p.jump(0xc2, "left");
    p.op(&[0xcb, 0x60]);
    p.jump(0xca, "frame");
    p.op(&[0xaf, 0xea, 0, 0xc0, 0xea, 2, 0xc0, 0x3e, 9, 0xea, 3, 0xc0]);
    p.jump(0xc3, "render");
    p.label("left");
    p.op(&[0xcb, 0x48]);
    p.jump(0xca, "right");
    p.op(&[0xfa, 0, 0xc0, 0xb7]);
    p.jump(0xca, "right");
    p.op(&[0x3d, 0xea, 0, 0xc0]);
    p.label("right");
    p.op(&[0xcb, 0x40]);
    p.jump(0xca, "catch");
    p.op(&[0xfa, 0, 0xc0, 0xfe, 19]);
    p.jump(0xca, "catch");
    p.op(&[0x3c, 0xea, 0, 0xc0]);
    p.label("catch");
    p.op(&[0xcb, 0x60]);
    p.jump(0xca, "render");
    p.op(&[0xfa, 3, 0xc0, 0x4f, 0xfa, 0, 0xc0, 0xb9]);
    p.jump(0xc2, "render");
    p.op(&[
        0xfa, 2, 0xc0, 0x3c, 0xea, 2, 0xc0, 0xfa, 3, 0xc0, 0xc6, 7, 0xfe, 20,
    ]);
    p.jump(0xda, "target");
    p.op(&[0xd6, 20]);
    p.label("target");
    p.op(&[0xea, 3, 0xc0]);
    p.label("render");
    p.op(&[0x21, 0x60, 0x99, 0x06, 52]);
    p.label("clearrows");
    p.op(&[0xaf, 0x22, 0x05]);
    p.jump(0xc2, "clearrows");
    p.op(&[0x21, 0x80, 0x99, 0xfa, 0, 0xc0, 0xc6, 0x80, 0x6f, 0x36, 1]);
    p.op(&[0x21, 0x60, 0x99, 0xfa, 3, 0xc0, 0xc6, 0x60, 0x6f, 0x36, 2]);
    p.op(&[0x21, 0x21, 0x98, 0x06, 5]);
    p.label("clearscore");
    p.op(&[0xaf, 0x22, 0x05]);
    p.jump(0xc2, "clearscore");
    p.op(&[0x21, 0x21, 0x98, 0xfa, 2, 0xc0, 0xb7]);
    p.jump(0xca, "frame");
    p.op(&[0x47]);
    p.label("score");
    p.op(&[0x3e, 2, 0x22, 0x05]);
    p.jump(0xc2, "score");
    p.op(&[0xfa, 2, 0xc0, 0xfe, 5]);
    p.jump(0xc2, "frame");
    p.op(&[0x21, 0x68, 0x99, 0x36, 3, 0x23, 0x36, 3, 0x23, 0x36, 3]);
    p.jump(0xc3, "frame");
    let mut rom = vec![0; 32768];
    rom[0x100..0x103].copy_from_slice(&[0xc3, 0x50, 1]);
    rom[0x134..0x13f].copy_from_slice(b"HARBORCATCH");
    rom[0x143] = if color { 0x80 } else { 0 };
    // ROM-only 32 KiB header. Logo bytes deliberately remain empty.
    rom[0x147] = 0;
    rom[0x148] = 0;
    rom[0x149] = 0;
    let code = p.finish();
    assert!(0x150 + code.len() < rom.len());
    rom[0x150..0x150 + code.len()].copy_from_slice(&code);
    rom[0x14d] = rom[0x134..=0x14c]
        .iter()
        .fold(0u8, |sum, b| sum.wrapping_sub(*b).wrapping_sub(1));
    let checksum = rom
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 0x14e && *i != 0x14f)
        .fold(0u16, |sum, (_, b)| sum.wrapping_add(*b as u16));
    rom[0x14e..=0x14f].copy_from_slice(&checksum.to_be_bytes());
    rom
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use crate::games::nes::Console;
    #[test]
    fn original_handheld_game_plays_five_catches_and_restarts_on_both_models() {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(|| {
                for color in [false, true] {
                    let mut game = Console::handheld(cartridge(color)).unwrap();
                    assert_eq!(
                        game.system(),
                        if color { "Game Boy Color" } else { "Game Boy" }
                    );
                    let frame = |game: &mut Console, pad| {
                        let mut image = None;
                        for _ in 0..3 {
                            image = game.tick(17., pad);
                            assert!(!game.stopped);
                        }
                        image.unwrap().as_bytes(0).unwrap().to_vec()
                    };
                    let initial = frame(&mut game, 0);
                    let tap = |game: &mut Console, pad| {
                        frame(game, pad);
                        frame(game, 0)
                    };
                    assert_eq!(
                        tap(&mut game, 16),
                        initial,
                        "A away from the gem must not score"
                    );
                    let mut position = 0;
                    let mut latest = initial.clone();
                    for (score, target) in [9, 16, 3, 10, 17].into_iter().enumerate() {
                        while position != target {
                            let (pad, delta) = if position < target { (8, 1) } else { (4, -1) };
                            latest = tap(&mut game, pad);
                            position += delta;
                        }
                        let after = tap(&mut game, 16);
                        assert_ne!(
                            after,
                            latest,
                            "Catch {} must change the progress display",
                            score + 1
                        );
                        latest = after;
                    }
                    let won = latest;
                    assert_eq!(tap(&mut game, 8), won, "Win waits for A to restart");
                    assert_eq!(
                        tap(&mut game, 16),
                        initial,
                        "A must restart the game after five catches"
                    );
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
