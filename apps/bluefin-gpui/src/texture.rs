//! Deterministic counterpart of BluefinGrain. The renderer retains the tile
//! across frames so moving focus never animates the material's grain.
use image::{Rgba, RgbaImage};

pub fn selection() -> RgbaImage {
    const SIDE: usize = 256;
    let mut seed = 0xd31f7a6bu32;
    let mut field = vec![0f32; SIDE * SIDE];
    for (block, amount) in [(1, 1.14), (4, 5.3), (8, 5.7), (32, 1.3)] {
        let n = SIDE / block;
        let grid: Vec<_> = (0..n * n)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed as f32 / u32::MAX as f32 * 2. - 1.) * amount
            })
            .collect();
        for (i, sample) in field.iter_mut().enumerate() {
            let (x, y) = (i % SIDE, i / SIDE);
            let (u, v) = (
                (x % block) as f32 / block as f32,
                (y % block) as f32 / block as f32,
            );
            let column = |j: usize| {
                let a = y / block * n + j;
                grid[a] * (1. - v) + grid[(a + n) % grid.len()] * v
            };
            *sample += column(x / block) * (1. - u) + column((x / block + 1) % n) * u;
        }
    }
    let mean = field.iter().sum::<f32>() / field.len() as f32;
    let [_, r, g, b] = super::PERIWINKLE.to_be_bytes();
    RgbaImage::from_fn(SIDE as u32, SIDE as u32, |x, y| {
        let d = field[y as usize * SIDE + x as usize] - mean;
        let channel = |base: u8, gain: f32| (base as f32 + (gain * d).round()) as u8;
        Rgba([channel(r, 1.1), channel(g, 1.), channel(b, 0.78), 255])
    })
}

#[test]
fn reference_median_and_grain() {
    let texture = selection();
    for (i, reference) in [128, 136, 165].into_iter().enumerate() {
        let mut values: Vec<_> = texture.pixels().map(|p| p.0[i]).collect();
        values.sort_unstable();
        assert_eq!(values[values.len() / 2], reference);
        let deviation = (values
            .iter()
            .map(|v| (*v as f32 - reference as f32).powi(2))
            .sum::<f32>()
            / values.len() as f32)
            .sqrt();
        assert!(
            (deviation - [3.44, 3.22, 2.49][i]).abs() < 0.25,
            "channel {i} deviates by {deviation}"
        );
    }
}
