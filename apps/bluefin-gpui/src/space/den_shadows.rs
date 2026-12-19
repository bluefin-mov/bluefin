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
            let z = 5.31 * v(0, 224.) - 2.68;
            let x = u * 6.1 - 3.05;
            // Start immediately above the cut pile, including the binding.
            let h = if ((x / 1.154).hypot(z + 0.191)) < 1.32 {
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
                    6.10 * u - 3.05,
                    3.20 * v(224, 128.),
                    if front { -2.674 } else { 2.624 },
                ],
                [0., 0., if front { 1. } else { -1. }],
            )
        }
        (k, 352..480) => {
            let sign = if k == 0 { -1. } else { 1. };
            (
                [sign * 3.044, 3.20 * v(352, 128.), 5.31 * u - 2.68],
                [-sign, 0., 0.],
            )
        }
        (0, _) => ([3.05 + u * 2.76, 0.005, 0.55 + 2.08 * v(480, 160.)], up),
        _ => ([-6.95 + u * 3.9, 0.027, 0.145 + v(480, 160.) * 1.03], up),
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
