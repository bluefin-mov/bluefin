//! Convert NASA LROC/WAC RGB24 and LOLA little-endian unsigned 16-bit
//! grid samples to an elevation/relative reflectance pyramid for the GPU.
//! See assets/cabinets/README.md for the datasets and conversion commands.
use std::{
    env, fs,
    io::{self, Write},
};

fn main() -> io::Result<()> {
    let mut files = env::args().skip(1);
    let rgb = fs::read(files.next().expect("LROC RGB24"))?;
    let dem = fs::read(files.next().expect("LOLA u16le"))?;
    assert_eq!(rgb.len(), 2048 * 1024 * 3);
    assert_eq!(dem.len(), 1440 * 720 * 2);
    // LROC's presentation product is sRGB. Keep spatial contrast only.
    // Absolute disc-integrated reflectance comes from the phase law.
    let linear = |x: u8| ((x as f64 / 255. + 0.055) / 1.055).powf(2.4);
    let mut cells = vec![[0.; 2]; 128 * 64];
    for (i, p) in rgb.chunks_exact(3).enumerate() {
        let v = linear(p[0]) * 0.2126 + linear(p[1]) * 0.7152 + linear(p[2]) * 0.0722;
        cells[i / 2048 / 16 * 128 + i % 2048 / 16][0] += v / 256.;
    }
    // Area-average the nonintegral 11.25:1 DEM reduction. Each source
    // cell spans exactly four subcells along each axis.
    for (i, p) in dem.chunks_exact(2).enumerate() {
        let h = (u16::from_le_bytes([p[0], p[1]]) as f64 - 20000.) * 0.5;
        for y in 0..4 {
            for x in 0..4 {
                cells[((i / 1440 * 4 + y) / 45) * 128 + (i % 1440 * 4 + x) / 45][1] +=
                    h / (45. * 45.);
            }
        }
    }
    let (mut area, mut sum) = (0., 0.);
    for (i, cell) in cells.iter().enumerate() {
        let lat = ((i / 128) as f64 + 0.5) / 64. * std::f64::consts::PI;
        let lon = ((i % 128) as f64 + 0.5) / 128. * std::f64::consts::TAU;
        let weight = lat.sin().powi(2) * (-lon.cos()).max(0.);
        area += weight;
        sum += weight * cell[0];
    }
    let mut bytes = Vec::new();
    for width in [128, 64, 32, 16] {
        for [v, h] in &cells {
            bytes.push((v * area / sum * 128.).round() as u8);
            bytes.push((h / 80. + 128.).round() as u8);
        }
        cells = (0..width * width / 8)
            .map(|i| {
                let k = i / (width / 2) * 2 * width + i % (width / 2) * 2;
                std::array::from_fn(|j| {
                    (cells[k][j] + cells[k + 1][j] + cells[k + width][j] + cells[k + width + 1][j])
                        / 4.
                })
            })
            .collect();
    }
    io::stdout().write_all(&bytes)
}
