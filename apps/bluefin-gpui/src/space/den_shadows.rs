//! Additional receivers for broad surfaces, where a fine vertex grid would
//! waste mobile GPU bandwidth. The charts contain scalar irradiance only.
//! Furniture, sunlight and the movie still have independent light paths.
use super::*;

fn surface(x: usize, y: usize) -> (V, V) {
    let u = ((x % 256) as f32 + 0.5) / 256.;
    let v = |top: usize, height: f32| ((y - top) as f32 + 0.5) / height;
    let up = [0., 1., 0.];
    match (x / 256, y) {
        (k, 0..224) => {
            let z = 6.12 * v(0, 224.) - 2.68;
            let x = u * 7.6 - 3.8;
            // Start immediately above the cut pile, including the binding.
            let h = if ((x / 1.36).hypot(z - 0.16)) < 1.32 {
                0.045
            } else {
                0.004
            };
            if k == 0 {
                ([x, h, z], up)
            } else {
                ([x, 3.196, z], scale(up, -1.))
            }
        }
        (k, 224..352) => {
            let front = k == 0;
            (
                [
                    10.82 * u - 3.8,
                    3.20 * v(224, 128.),
                    if front { -2.674 } else { 3.434 },
                ],
                [0., 0., if front { 1. } else { -1. }],
            )
        }
        (k, 352..480) => {
            let sign = if k == 0 { -1. } else { 1. };
            (
                [
                    if k == 0 { -3.794 } else { 7.014 },
                    3.20 * v(352, 128.),
                    6.12 * u - 2.68,
                ],
                [-sign, 0., 0.],
            )
        }
        (0, _) => ([3.8 + u * 3.22, 0.005, -2.68 + 6.12 * v(480, 160.)], up),
        _ => ([-7.70 + u * 3.9, 0.027, -0.2 + v(480, 160.) * 1.72], up),
    }
}

// The ceiling fixture, lined shades and leaded glass enclose their bulbs.
// Account for both the diffuser and intervening objects on each path.
fn path(world: &World, tv: &World, p: V, d: V) -> f32 {
    if p[2] < -1.59 && p[0].abs() < 1.95 && tv.trace(p, d, 0.997).is_some() {
        return 0.;
    }
    let mut t = 0.;
    let mut transmission = 1.;
    while t < 0.998 {
        let Some((distance, _, _, pass)) = world.trace(at(p, scale(d, t)), d, 0.998 - t) else {
            break;
        };
        transmission *= pass;
        if transmission < 0.01 {
            return 0.;
        }
        t += distance + 0.00025;
    }
    transmission
}

fn field(world: &World, tv: &World, lights: &[Emitter], x: usize, y: usize) -> u8 {
    let (p, n) = surface(x, y);
    let mut direct = 0.;
    for light in lights {
        let d = sub(light.p, p);
        let r2 = dot(d, d);
        let q = dot(n, d);
        if q <= 0. || r2 > 81. {
            continue;
        }
        let f = light.power * q / (r2.sqrt() * (r2 + 0.07));
        if f < 0.001 {
            continue;
        }
        let mut t = 0.;
        let count = if f > 0.18 { 72 } else { 16 };
        for i in 0..count {
            // Stratified phyllotaxis over each finite source.
            let (a, b) = (i as f32 * 2.3999631).sin_cos();
            let r = ((i as f32 + 0.5) / count as f32).sqrt();
            let ray = at(d, at(scale(light.x, a * r), scale(light.y, b * r)));
            t += path(world, tv, p, ray);
        }
        direct += f * t / count as f32;
    }
    let right = if n[1] == 0. {
        [0., 1., 0.]
    } else {
        [1., 0., 0.]
    };
    let tangent = cross(n, right);
    let mut occlusion = 0.;
    for i in 0..64 {
        let f = (i as f32 + 0.5) / 64.;
        let (a, b) = (i as f32 * 2.3999631).sin_cos();
        let ray = at(
            scale(n, (1. - f).sqrt()),
            scale(at(scale(right, a), scale(tangent, b)), f.sqrt()),
        );
        if let Some((r, _, _, pass)) = world.trace(p, ray, 0.66) {
            occlusion += (1. - pass) * (1. - r / 0.66).powi(2);
        }
    }
    let visibility = 1. - occlusion / 64.;
    let energy = (0.087 + direct) * visibility * visibility;
    (255. * (energy / (energy + 1.23)).sqrt()).round() as u8
}

pub(super) fn bake(mesh: &Mesh) -> io::Result<()> {
    let world = World::scene(mesh);
    let tv = den_cabinet();
    let mut lights = sources(0);
    lights.retain(|l| l.channel == 0);
    let mut buf = vec![0; 512 * 640];
    std::thread::scope(|s| {
        let jobs = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(12);
        for (partition, chunk) in buf.chunks_mut(512 * 640usize.div_ceil(jobs)).enumerate() {
            let offset = partition * 640usize.div_ceil(jobs);
            let (world, tv, lights) = (&world, &tv, &lights);
            s.spawn(move || {
                for (i, cell) in chunk.iter_mut().enumerate() {
                    *cell = field(world, tv, lights, i % 512, offset + i / 512);
                }
            });
        }
    });
    let mut out = io::stdout().lock();
    out.write_all(b"P5\n512 640\n255\n")?;
    out.write_all(&buf)
}

// Directional radiance at the convex faceplate. Reflecting the live eye
// vector into this probe needs one filtered lookup, even in the mini view.
// Only the practicals are baked here. Their dimmer and tint stay live.
pub(super) fn glass(mesh: &Mesh) -> io::Result<()> {
    let world = World::scene(mesh);
    let tv = den_cabinet();
    let lamps: Vec<_> = sources(0).into_iter().filter(|l| l.channel == 0).collect();
    let centre = [
        -0.065402 * tube::UNIT,
        0.722 + 0.259181 * tube::UNIT,
        tube::DEN_Z + 0.1924 * tube::UNIT,
    ];
    let mut out = io::BufWriter::new(io::stdout().lock());
    out.write_all(b"P5\n248 56\n255\n")?;
    for y in 0..56 {
        for x in 0..248 {
            let mut sum = 0.;
            for k in 0..16 {
                let u = (x as f32 + (k % 4) as f32 * 0.25 + 0.125 - 1.) / 246.;
                let v = (y as f32 + (k / 4) as f32 * 0.25 + 0.125) / 56.;
                let (s, c) = ((u - 0.5) * 2. * PI).sin_cos();
                let (h, r) = ((0.5 - v) * PI).sin_cos();
                let d = [s * r, h, c * r];
                let Some((t, n, a, pass)) = world.trace(centre, d, 20.) else {
                    continue;
                };
                let p = at(at(centre, scale(d, t)), scale(n, 0.001));
                let mut light = 0.075;
                for lamp in &lamps {
                    let ray = sub(lamp.p, p);
                    let r2 = dot(ray, ray);
                    // See the luminous side of a shade, even where its
                    // outward normal points away from the enclosed bulb.
                    if pass > 0. && r2 < 0.135 {
                        light += lamp.power * pass / (0.07 + r2);
                    } else if dot(n, ray) > 0. {
                        light += lamp.power * dot(n, norm(ray)) * path(&world, &tv, p, ray)
                            / (0.07 + r2);
                    }
                }
                sum += light * a.mean;
            }
            // Compress hot shades and leave precision for the dark sofa.
            let e = sum / 16.;
            out.write_all(&[(255. * (e / (e + 0.22)).sqrt()).round() as u8])?;
        }
    }
    out.flush()
}
