//! Offline position-based cloth drape. Build with rustc -O --edition 2024
//! and redirect stdout to assets/cabinets/throw.bin. No solver runs in the player.
mod chair;
use chair::*;
use std::io::{self, Write};
type V = [f32; 3];
const W: usize = COLS + 1;

fn add(a: V, b: V, k: f32) -> V {
    std::array::from_fn(|i| a[i] + b[i] * k)
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn place(u: f32, v: f32) -> V {
    // Begin with a loose, slightly skewed sheet lowered over the crest.
    // Both hems and the outer selvedge are free to fall.
    let length = v * ROWS as f32 * STEP;
    let across = (u - 0.5) * COLS as f32 * STEP;
    let x = 2.593 + 0.938 * across + 0.093 * length;
    let t = length - 0.104 * across - 0.128;
    let fold = 0.018 * (31. * u + 3. * v).sin() + 0.006 * (57. * u - 6. * v).sin();
    let (y, z) = if t < 0.50 {
        (0.935 + t, -1.887 - fold)
    } else if t < 0.945 {
        (1.435 + fold, -1.887 + t - 0.50)
    } else if t < 1.465 {
        (1.435 - (t - 0.945), -1.442 + fold)
    } else if t < 2.105 {
        (0.915 + fold, -1.442 + t - 1.465)
    } else {
        (0.915 - t + 2.105, -0.802 + fold)
    };
    [x, y, z]
}

fn collide(p: &mut V, previous: V) {
    p[1] = p[1].max(0.009);
    for (c, d) in CUSHIONS {
        let r = (d[0].min(d[1]).min(d[2]) * 0.38).min(0.152);
        let q = add(*p, c, -1.);
        let span = [0, 1, 2].map(|i| d[i] * 0.5 - r);
        let out = [0, 1, 2].map(|i| q[i] - q[i].clamp(-span[i], span[i]));
        let rr = dot(out, out);
        let contact = r + if d[1] < 0.29 { 0.016 } else { 0.021 };
        if rr >= contact * contact || rr < 1e-12 {
            continue;
        }
        let distance = rr.sqrt();
        let n = out.map(|v| v / distance);
        *p = add(*p, n, contact - distance);
        let displacement = add(*p, previous, -1.);
        let tangent = add(displacement, n, -dot(displacement, n));
        let slip = dot(tangent, tangent).sqrt().max(1e-8);
        let friction = if c[1] > 0.9 && n[1] > 0.6 { 0.98 } else { 0.38 };
        *p = add(
            *p,
            tangent,
            -(friction * (contact - distance) / slip).min(1.),
        );
    }
}

struct Link(usize, usize, f32, f32);
fn main() -> io::Result<()> {
    let mut p = Vec::new();
    let mut links = Vec::new();
    for j in 0..=ROWS {
        for i in 0..=COLS {
            let k = p.len();
            p.push(place(i as f32 / COLS as f32, j as f32 / ROWS as f32));
            // Structural, shear and compliant bend constraints in the
            // rest coordinates of one rectangular piece of crochet.
            for (a, b, c) in [
                (1, 0, 0.94),
                (0, 1, 0.97),
                (1, 1, 0.32),
                (-1, 1, 0.32),
                (2, 0, 0.21),
                (0, 2, 0.24),
                (3, 0, 0.066),
                (0, 3, 0.075),
            ] {
                let x = i as i32 - a;
                let y = j as i32 - b;
                if x >= 0 && x <= COLS as i32 && y >= 0 {
                    links.push(Link(
                        k,
                        x as usize + y as usize * W,
                        STEP * ((a * a + b * b) as f32).sqrt(),
                        c,
                    ));
                }
            }
        }
    }
    let mut previous = p.clone();
    for frame in 0..512 {
        for (point, old) in p.iter_mut().zip(&mut previous) {
            let v = add(*point, *old, -1.);
            *old = *point;
            *point = add(*point, v, if frame < 340 { 0.989 } else { 0.92 });
            point[1] -= 9.80665 * (1. / 180.) * (1. / 180.);
        }
        for pass in 0..9 {
            for offset in 0..links.len() {
                let Link(i, j, rest, s) = links[if (pass + frame) % 2 == 0 {
                    offset
                } else {
                    links.len() - 1 - offset
                }];
                let d = add(p[j], p[i], -1.);
                let k = s * 0.5 * (1. - rest / dot(d, d).max(1e-12).sqrt());
                p[i] = add(p[i], d, k);
                p[j] = add(p[j], d, -k);
            }
            for (point, old) in p.iter_mut().zip(&previous) {
                collide(point, *old);
            }
        }
    }
    // Delta-code a continuous serpentine scan at half-millimetre precision.
    let mut bytes = Vec::new();
    let mut last = [0i16; 3];
    for j in 0..=ROWS {
        for i in 0..=COLS {
            let k = j * W + if j % 2 == 0 { i } else { COLS - i };
            let q = p[k].map(|v| (v * 2000.).round() as i16);
            for a in 0..3 {
                if k == 0 {
                    bytes.extend(q[a].to_le_bytes());
                } else {
                    bytes.push(i8::try_from(q[a] - last[a]).unwrap() as u8);
                }
            }
            last = q;
        }
    }
    io::stdout().lock().write_all(&bytes)
}
