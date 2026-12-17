//! Offline, deterministic diffuse transfer for the OLED room. Compile with
//! rustc --edition=2024 -O src/space/bake.rs and redirect stdout to a PPM.
//! No renderer dependencies, filesystem paths, or camera data in the bake.
mod lounge;
use lounge::*;
use std::{
    f32::consts::{PI, TAU},
    io::Write,
};
type V = [f32; 3];
fn offset(p: V, v: V, s: f32) -> V {
    std::array::from_fn(|i| p[i] + v[i] * s)
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn direction(u: f32, v: f32) -> V {
    let inverse = |start: f32, end: f32, target: f32, f: &dyn Fn(f32) -> f32| {
        let (mut l, mut h) = (start, end);
        for _ in 0..23 {
            let mid = 0.5 * (l + h);
            if f(mid) < target {
                l = mid;
            } else {
                h = mid;
            }
        }
        (l + h) * 0.5
    };
    let yaw = inverse(-PI, PI, u, &|a| project(a, 0.)[0]);
    let (a, b) = yaw.sin_cos();
    let (s, c) = inverse(-PI * 0.5, PI * 0.5, v, &|lat| project(yaw, lat)[1]).sin_cos();
    [a * c, -s, -b * c]
}

// Integrate cos(theta_surface) cos(theta_emitter) dA / (pi r^2)
// over six independent patches of the display, with visibility tests.
fn illuminate(room: &Room, p: V, n: V, s: f32, t: f32, weight: f32, out: &mut [f32; 6]) {
    let dz = -1.572 - p[2];
    if dz >= 0. {
        return;
    }
    for (i, k) in out.iter_mut().enumerate() {
        let dx = 1.67 * ((i % 3) as f32 + s) / 3. - 0.835 - p[0];
        let dy = 1.748 - 0.47 * ((i / 3) as f32 + t) - p[1];
        let d = [dx, dy, dz];
        let cosine = dot(n, d);
        if cosine <= 0. {
            continue;
        }
        let r2 = dot(d, d);
        if room.visible(p, d) {
            *k += weight * (1.67 * 0.94 / (6. * PI)) * cosine * (-dz) / (r2 * r2);
        }
    }
}

fn irradiance(room: &Room, d: V) -> [f32; 6] {
    let (p, n, _) = room.surface(d);
    let p = offset(p, n, 0.0007);
    let mut out = [0.; 6];
    let tangent = unit(cross(
        n,
        if n[1].abs() > 0.95 {
            [1., 0., 0.]
        } else {
            [0., 1., 0.]
        },
    ));
    let bitangent = cross(n, tangent);
    // Cosine-weighted hemisphere. Each visible surface receives the TV
    // directly and via a second diffuse surface. Occlusion is per path.
    const RAYS: usize = 256;
    for j in 0..RAYS {
        let r = (j as f32 + 0.5) / RAYS as f32;
        let s = (0.5 + ((j as u32).reverse_bits() >> 24) as f32) / RAYS as f32;
        let weight = 1. / RAYS as f32;
        if j % 8 == 0 {
            illuminate(room, p, n, r, (s * 8.).fract(), weight * 8., &mut out);
        }
        let (a, b) = (TAU * s).sin_cos();
        let v = offset(
            offset(n.map(|x| x * (1. - r).sqrt()), tangent, r.sqrt() * a),
            bitangent,
            r.sqrt() * b,
        );
        let (q, m, albedo) = room.bounce(p, v);
        if albedo > 0. {
            illuminate(
                room,
                offset(q, m, 0.0007),
                m,
                (r * 11.).fract(),
                (s * 7.).fract(),
                weight * albedo,
                &mut out,
            );
        }
    }
    out
}

fn main() {
    const W: usize = 512;
    const H: usize = 256;
    let room = Room::new();
    let mut data = vec![[0u8; 6]; W * H];
    std::thread::scope(|scope| {
        for (block, slice) in data.chunks_mut(W * 16).enumerate() {
            let room = &room;
            scope.spawn(move || {
                for (i, rgb) in slice.iter_mut().enumerate() {
                    let u = (i % W) as f32 + 0.5;
                    let v = (block * 16 + i / W) as f32 + 0.5;
                    *rgb = irradiance(room, direction(u / W as f32, v / H as f32))
                        .map(|f| ((f * 3.).sqrt() * 255.).round() as u8);
                }
            });
        }
    });
    // Filter the transfer coefficients before quantization to the delivery
    // format. The photograph retains full-frequency surface detail.
    for horizontal in [true, false] {
        let input = data.clone();
        let sigma = if horizontal { 3.2f32 } else { 2.3 };
        let weights: [f32; 21] =
            std::array::from_fn(|i| (-0.5 * ((i as f32 - 10.) / sigma).powi(2)).exp());
        let total = weights.iter().sum::<f32>();
        for (pos, cell) in data.iter_mut().enumerate() {
            let (x, y) = (pos % W, pos / W);
            let mut accum = [0.; 6];
            for (i, w) in weights.iter().enumerate() {
                let q = if horizontal {
                    y * W + (x + W + i - 10) % W
                } else {
                    (y + i).saturating_sub(10).min(H - 1) * W + x
                };
                for (v, b) in accum.iter_mut().zip(input[q]) {
                    *v += w * f32::from(b);
                }
            }
            *cell = accum.map(|v| (v / total).round() as u8);
        }
    }
    let mut file = std::io::BufWriter::new(std::io::stdout().lock());
    writeln!(file, "P6\n{} {}\n255", W, H * 2).unwrap();
    for j in [0, 3] {
        for sample in &data {
            file.write_all(&sample[j..j + 3]).unwrap();
        }
    }
}
#[test]
fn ceiling_and_floor_receive_different_halves_of_the_picture() {
    let room = Room::new();

    let top = irradiance(&room, direction(0.5, 0.18));
    assert!(top[0] + top[1] + top[2] > top[3] + top[4] + top[5]);
    let floor = irradiance(&room, direction(0.34, 0.74));
    assert!(floor[3] + floor[4] + floor[5] > floor[0] + floor[1] + floor[2]);
    let shadow = irradiance(&room, direction(0.34, 0.66));
    assert!(shadow.iter().sum::<f32>() * 3. < floor.iter().sum::<f32>());
    assert!(irradiance(&room, direction(0.38, 0.42)).iter().sum::<f32>() > 0.);
}

#[test]
fn seat_rays_land_on_solid_surfaces_and_round_trip_the_projection() {
    let room = Room::new();
    for j in 1..48 {
        for i in 1..96 {
            let (u, v) = (i as f32 / 96., j as f32 / 48.);
            let d = direction(u, v);
            let (p, n, r) = room.surface(d);
            let delta = offset(p, SEAT, -1.);
            let [x, y] = project(d[0].atan2(-d[2]), (-d[1]).asin());
            assert!((x - u).abs() < 0.0002 && (y - v).abs() < 0.0002);
            assert!((0.025..16.).contains(&dot(delta, delta)));
            assert!(dot(d, n) < 0. && (0.0..=1.).contains(&r));
        }
    }
}

#[test]
fn recessed_light_is_visible_between_the_blooms_and_through_glass() {
    let mut pixels = vec![255; 1712 * 919 * 4];
    transmission(&mut pixels);
    let t = |x: usize, y: usize| pixels[(y * 1712 + x) * 4 + 3];
    assert_eq!(t(767, 279), 0);
    assert_eq!(t(579, 252), 255);
    assert_eq!(t(837, 339), 255);
    assert_eq!(t(1103, 312), 255);
    assert_eq!(t(1183, 326), 106);
    assert_eq!(t(1183, 297), 255);
    assert!(pixels.chunks_exact(4).all(|p| p[..3] == [255; 3]));
}
