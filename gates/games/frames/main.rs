#![allow(dead_code)]
mod cartridge;
mod hucard;
mod sega;
use cartridge::{Kind::*, Player};
fn main() {
    for k in [MasterSystem, GameGear, Sg1000, PcEngine] {
        let rom = if k == PcEngine {
            hucard::cartridge()
        } else {
            sega::cartridge(k == GameGear, k == Sg1000)
        };
        let mut p = Player::new(k, rom).unwrap();
        let mut timings = Vec::with_capacity(900);
        let mut input = 0;
        let mut samples = 0;
        let mut presses = 0;
        for n in 1..=920 {
            // Exclude sample-image analysis and the scripted player from timing.
            let start = std::time::Instant::now();
            p.frame(input).unwrap();
            let pixels = std::mem::take(&mut p.video.pixels);
            if n > 20 {
                timings.push(start.elapsed().as_micros());
            }
            samples += p.sound.0.len();
            let w = p.video.width as usize;
            if k == PcEngine {
                let white = (120..144).any(|x| pixels[4 * (108 * w + x)..][..3] == [255, 255, 255]);
                input = if n == 10 || (white && input == 0) {
                    16
                } else {
                    0
                };
                if input == 16 {
                    presses += 1;
                }
                if n == 20 {
                    assert!(
                        pixels
                            .chunks_exact(4)
                            .any(|c| c[0] > 180 && c[1] < 100 && c[2] < 100)
                    );
                }
                if n == 900 {
                    assert_eq!(presses, 6);
                    input = 1024;
                }
                if n == 900 || n == 920 {
                    let green = pixels
                        .chunks_exact(4)
                        .filter(|c| c[1] > 180 && c[0] < 100 && c[2] < 150)
                        .count();
                    assert_eq!(green, if n == 900 { 384 } else { 0 });
                }
            } else {
                let (cyan, gold, green) = if k == Sg1000 {
                    ([66, 235, 245], [230, 206, 128], [94, 220, 120])
                } else {
                    ([0, 255, 255], [255, 255, 0], [0, 255, 0])
                };
                let (mut px, mut sx, mut pc, mut sc, mut count) = (0, 0, 0, 0, 0);
                for (i, c) in pixels.chunks_exact(4).enumerate() {
                    if c[..3] == cyan {
                        px += i % w;
                        pc += 1;
                    }
                    if c[..3] == gold && i / w >= if k == GameGear { 40 } else { 64 } {
                        sx += i % w;
                        sc += 1;
                    }
                    if c[..3] == green {
                        count += 1;
                    }
                }
                if pc > 0 && sc > 0 {
                    let a = px / pc;
                    let b = sx / sc;
                    input = if a > b + 2 {
                        4
                    } else if b > a + 2 {
                        8
                    } else {
                        0
                    };
                }
                if n == 340 {
                    assert!(count > 100);
                    input = 16;
                }
                if n > 340 {
                    input = 0;
                }
                if n == 343 {
                    assert_eq!(count, 0);
                }
            }
        }
        timings.sort_unstable();
        let over = timings
            .iter()
            .filter(|&&t| t as f64 > p.video.step_ms * 1000.)
            .count();
        let (w, h) = (p.video.width, p.video.height);
        println!(
            "{k:?} {w}x{h} n=900 core + RGBA (us) p50={} p95={} p99={} max={} over frame budget={over}",
            timings[449], timings[854], timings[890], timings[899]
        );
        assert!(samples > 600000);
    }
}
// These four fixtures have no battery. Never read or write a real profile.
mod saves {
    pub fn identity(_: &str, _: &[u8]) -> String {
        String::new()
    }
    pub fn load(_: &str) -> Option<Vec<u8>> {
        None
    }
    pub fn save(_: &str, _: &[u8], _: &mut Option<Vec<u8>>) -> bool {
        panic!("this test doesn't write saves")
    }
}
