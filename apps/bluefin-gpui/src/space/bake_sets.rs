//! Build the lighting coefficients for the six reference sets. Run offline.
//! cargo run --release --example bake-sets > furnishings.new.bin
//! Replace assets/cabinets/furnishings.bin only after the bake succeeds.
//! Trace against the same indexed triangles used for playback. No camera,
//! machine paths or platform-specific data are embedded in the output.
use std::f32::consts::PI;
use std::io::{self, Write};
type V = [f32; 3];
#[derive(Default)]
struct Mesh {
    chair: Option<(V, f32, V)>,
    vertices: Vec<(V, V, f32, f32)>,
    indices: Vec<u8>,
}
impl Mesh {
    fn count(&self) -> i32 {
        self.vertices.len() as i32
    }
    fn point(&mut self, p: V, n: V, _: [f32; 2], _: f32, finish: u32) {
        let (p, n) = self.seated_furniture(p, n);
        // Approximate diffuse hemispherical reflectances in linear light.
        // Specular energy is evaluated from the actual eye ray at playback.
        let albedo = match finish & 255 {
            224 | 226 | 228 => 0.08, // velour, carpet and acoustic wall fabric
            225 => 0.39,             // brass
            227 => 0.025,            // stage masking
            195 => 0.62,
            221 => 0.42,             // smooth plaster
            223 | 105 => 0.11,       // upholstery
            234 | 235 | 240 => 0.17, // walnut
            241 => 0.20,             // dense pile
            196 => 0.24,
            197 => 0.19,
            198 => 0.11,
            126 => 0.16,        // dense drapery
            209..=212 => 0.055, // loudspeaker surrounds and grille
            216 | 217 => 0.09,  // brass or glazed surfaces
            218 => 0.14,        // foliage
            219 => 0.34,        // printed sleeve
            188 => 0.51,        // fabric lampshade
            255 => 0.22,        // finished timber
            _ => 0.31,
        };
        let transmission = match finish & 255 {
            200 | 201 => 0.91,
            126 => 0.18,
            188 => 0.62,
            189 => 0.49,
            190 => 0.73,
            194 => 0.98,
            218 => 0.17,
            _ => 0.,
        };
        self.vertices.push((p, n, albedo, transmission));
    }
}
mod interiors;
fn at(a: V, b: V) -> V {
    std::array::from_fn(|j| a[j] + b[j])
}
fn scale(a: V, s: f32) -> V {
    a.map(|v| v * s)
}
fn sub(a: V, b: V) -> V {
    at(a, scale(b, -1.))
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: V) -> V {
    scale(a, dot(a, a).max(1e-14).sqrt().recip())
}
#[derive(Clone)]
struct Triangle {
    a: V,
    ab: V,
    ac: V,
    centroid: V,
    albedo: f32,
    transmission: f32,
}
struct Node {
    lo: V,
    hi: V,
    start: usize,
    end: usize,
    right: usize,
}
struct World {
    faces: Vec<Triangle>,
    nodes: Vec<Node>,
}
impl World {
    fn build(&mut self, a: usize, b: usize) -> usize {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for t in &self.faces[a..b] {
            for p in [t.a, at(t.a, t.ab), at(t.a, t.ac)] {
                for j in 0..3 {
                    lo[j] = lo[j].min(p[j]);
                    hi[j] = hi[j].max(p[j]);
                }
            }
        }
        let index = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            start: a,
            end: b,
            right: 0,
        });
        if b - a > 6 {
            let extent = sub(hi, lo);
            let k = (0..3)
                .max_by(|i, j| extent[*i].total_cmp(&extent[*j]))
                .unwrap();
            let mid = (a + b) / 2;
            self.faces[a..b]
                .select_nth_unstable_by(mid - a, |p, q| p.centroid[k].total_cmp(&q.centroid[k]));
            self.build(a, mid);
            self.nodes[index].right = self.build(mid, b);
        }
        index
    }
    fn scene(mesh: &Mesh) -> Self {
        let mut faces = vec![];
        for tri in mesh.indices.chunks_exact(6) {
            let [a, b, c] = [0, 2, 4]
                .map(|j| mesh.vertices[u16::from_le_bytes([tri[j], tri[j + 1]]) as usize].0);
            let (ab, ac) = (sub(b, a), sub(c, a));
            let n = cross(ab, ac);
            if dot(n, n) > 1e-16 {
                faces.push(Triangle {
                    transmission: mesh.vertices[u16::from_le_bytes([tri[0], tri[1]]) as usize].3,
                    a,
                    ab,
                    ac,
                    albedo: mesh.vertices[u16::from_le_bytes([tri[0], tri[1]]) as usize].2,
                    centroid: scale(at(a, at(b, c)), 1. / 3.),
                });
            }
        }
        let mut scene = Self {
            faces,
            nodes: vec![],
        };
        scene.build(0, scene.faces.len());
        scene
    }
    fn trace(&self, p: V, d: V, limit: f32) -> Option<(f32, V, f32, f32)> {
        let inv = d.map(|x| if x.abs() < 1e-10 { 1e10 } else { x.recip() });
        let mut count = 1;
        let mut stack = [0; 48];
        let mut dist = limit;
        let mut hit = None;
        'node: while count > 0 {
            count -= 1;
            let id = stack[count];
            let node = &self.nodes[id];
            let mut near = 0f32;
            let mut far = dist;
            for k in 0..3 {
                let a = (node.lo[k] - p[k]) * inv[k];
                let b = (node.hi[k] - p[k]) * inv[k];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
                if near > far + 1e-6 {
                    continue 'node;
                }
            }
            if node.right > 0 {
                stack[count] = node.right;
                stack[count + 1] = id + 1;
                count += 2;
                continue;
            }
            for f in &self.faces[node.start..node.end] {
                let h = cross(d, f.ac);
                let det = dot(f.ab, h);
                if det.abs() < 1e-9 {
                    continue;
                }
                let q = sub(p, f.a);
                let u = dot(q, h) / det;
                if !(0.0..=1.0).contains(&u) {
                    continue;
                }
                let t = cross(q, f.ab);
                let v = dot(d, t) / det;
                if v < 0. || u + v > 1. {
                    continue;
                }
                let r = dot(f.ac, t) / det;
                if r > 0.0002 && r < dist {
                    dist = r;
                    hit = Some((
                        r,
                        scale(norm(cross(f.ab, f.ac)), det.signum()),
                        f.albedo,
                        f.transmission,
                    ));
                }
            }
        }
        hit
    }
}
struct Emitter {
    p: V,
    x: V,
    y: V,
    channel: usize,
    power: f32,
}
fn sources(id: usize) -> Vec<Emitter> {
    let mut all = vec![];
    let mut add = |p, x, y, channel, power| {
        all.push(Emitter {
            p,
            x,
            y,
            channel,
            power,
        })
    };
    // Each practical has its own radiating area. Luminaire flux is
    // divided over the individual globes, stair markers and downlights.
    let mut bulb = |p: V, span: f32, power: f32| add(p, [span, 0., 0.], [0., 0., span], 0, power);
    match id {
        0 => {
            bulb([0., 3.035, -0.33], 0.24, 1.76);
            bulb([1.955, 1.627, -2.048], 0.16, 1.78);
            bulb([-2.46, 1.205, -0.44], 0.11, 1.28);
            bulb([-1.44, 2.239, 2.08], 0.24, 1.8);
            bulb([2.12, 1.876, 1.79], 0.172, 1.74);
            bulb([-2.19, 2.65, -2.174], 0.084, 0.37);
            bulb([2.832, 1.184, 0.487], 0.145, 0.73);
            bulb([-4.52, 2.16, 0.66], 0.18, 1.44);
            bulb([-6.16, 2.16, 0.66], 0.18, 0.87);
            bulb([0.92, 2.8, 2.21], 0.084, 0.31);
        }
        1 => {
            for j in 0..5 {
                let (s, c) = (2. * PI * j as f32 / 5.).sin_cos();
                bulb([s * 0.29, 2.81, 0.02 + c * 0.29], 0.069, 0.65);
            }
            bulb([-1.594, 2.707, -2.438], 0.12, 1.28);
            bulb([1.46, 1.601, 2.16], 0.158, 1.42);
        }
        2 => {
            bulb([-1.288, 2.388, -2.243], 0.24, 2.18);
            bulb([2.32, 1.728, -1.53], 0.16, 1.65);
            bulb([-1.74, 2.11, 2.12], 0.21, 1.9);
        }
        3 => {
            for side in [-1., 1.] {
                bulb([side * 1.66, 2.19, -2.254], 0.103, 1.64);
                bulb([side * 1.74, 1.664, 2.178], 0.22, 1.41);
                bulb([side * 1.38, 3.08, 0.12], 0.12, 0.81);
            }
        }
        4 => {
            for k in [-1., 1.] {
                bulb([k * 3.915, 1.99, -2.015], 0.124, 2.1);
                for x in [3.84, 1.39] {
                    bulb([k * x, 2.24, 3.839], 0.094, 0.92);
                }
                for j in 0..5 {
                    bulb(
                        [k * 0.238, 0.043 + j as f32 * 0.15, -0.614 + j as f32 * 1.08],
                        0.086,
                        0.018,
                    );
                }
                for z in [-1.14, 0.53, 2.1, 3.49] {
                    bulb([k * 0.92, 4.43, z], 0.076, 0.32);
                }
            }
        }
        _ => {
            for k in [-1., 1.] {
                bulb([k * 0.69, 1.977, -0.64], 0.068, 0.64);
                bulb([k * 1.44, 1.996, 0.735], 0.07, 0.23);
            }
            bulb([1.56, 1.15, -0.996], 0.088, 0.112);
            bulb([-1.485, 0.956, -0.98], 0.077, 0.119);
            bulb([0.35, 0.821, -0.802], 0.022, 0.008);
        }
    }
    if id == 0 {
        add([2.09, 1.68, -2.67], [1.83, 0., 0.], [0., 2.5, 0.], 1, 1.35);
    }
    if matches!(id, 1 | 2 | 5) {
        let (p, x, y) = match id {
            5 => ([-1.755, 1.29, -0.44], [0., 0., 1.8], [0., 1.26, 0.]),
            2 => ([2.24, 1.81, -2.61], [1.46, 0., 0.], [0., 1.62, 0.]),
            _ => ([2.48, 1.68, -2.6], [0.87, 0., 0.], [0., 2.02, 0.]),
        };
        add(p, x, y, 1, 1.85);
    }
    if id == 5 {
        add(
            [1.755, 1.29, 0.774],
            [0., 0., 0.90],
            [0., 1.26, 0.],
            1,
            0.93,
        );
    }
    // Light from the loft return glazing and the sconces along the walls.
    if id == 2 {
        add(
            [3.035, 1.80, -0.18],
            [0., 0., 2.72],
            [0., 1.75, 0.],
            1,
            1.59,
        );
    }
    for k in [-1., 1.] {
        let mut practical = |p, w, power| add(p, [0., w, 0.], [0., 0., w], 0, power);
        match id {
            0 => practical([k * 2.85, 1.97, 1.29], 0.185, 0.72),
            1 => {
                for z in [-1.31, 1.53] {
                    practical([k * 2.85, 1.99, z], 0.125, 0.53);
                }
            }
            2 => practical([k * 2.84, 2.29, 1.94], 0.147, 0.62),
            3 => {
                for z in [-1.23, 0., 1.23] {
                    practical([k * 2.92, 3.055, z], 0.38, 0.51);
                }
            }
            4 => {
                for z in [-1.425, 0.565, 2.555] {
                    practical([k * 4.307, 2.226, z], 0.34, 1.87);
                }
            }
            _ => (),
        }
    }
    let (y, z, w, h) = match id {
        4 => (1.79, -2.31, 4.50, 2.28),
        5 => (1.278, -1.572, 1.67, 0.94),
        _ => (1.24, -1.48, 1.37, 0.81),
    };
    add([0., y, z], [w, 0., 0.], [0., h, 0.], 2, w * h / PI);
    if id == 4 {
        // The projection fabric is reflective. The room receives only the
        // forward diffuse screen emitter, with no light behind the masking.
        return all;
    }
    // Finite emitters along the four edges on the reverse side of the display.
    for k in [-1., 1.] {
        add(
            [k * w * 0.5, y, z - 0.05],
            [0.02, 0., 0.],
            [0., h, 0.],
            3,
            h * 0.23,
        );
        add(
            [0., y + k * h * 0.5, z - 0.05],
            [w, 0., 0.],
            [0., 0.02, 0.],
            3,
            w * 0.23,
        );
    }
    all
}
fn integrate(world: &World, lights: &[Emitter], p: V, n: V, seed: usize) -> [u8; 4] {
    let p = at(p, scale(n, 0.002));
    let mut e = [0.; 4];
    let direct = |p: V, n: V, q: V, s: &Emitter| {
        let d = sub(q, p);
        let r2 = dot(d, d);
        let cos = dot(n, d);
        if cos <= 0. || (s.channel == 2 && d[2] >= 0.) || (s.channel == 3 && d[2] <= 0.) {
            return 0.;
        }
        // Continue shadow rays through the shade and sheer weave. Avoid
        // accumulating transmission through two faces of the same triangle.
        let mut transmission = 1.;
        let mut t = 0.;
        while t < 0.998 {
            let Some((r, _, _, pass)) = world.trace(at(p, scale(d, t)), d, 0.998 - t) else {
                break;
            };
            transmission *= pass;
            if transmission < 0.01 {
                return 0.;
            }
            t += r + 0.00025;
        }
        let cosine = if s.channel == 1 {
            dot(norm(cross(s.x, s.y)), d).abs() / r2.sqrt()
        } else if s.channel == 3 {
            (d[2] / r2.sqrt()).max(0.)
        } else if s.channel == 2 {
            (-d[2] / r2.sqrt()).max(0.)
        } else {
            1.
        };
        s.power * transmission * cosine * cos / (r2.sqrt() * (0.056 + r2))
    };
    // Stratify both emitter dimensions. Use the same samples on adjacent
    // vertices so the penumbra remains coherent on fine joinery.
    const SAMPLES: u32 = 16;
    const BOUNCES: usize = 32;
    for s in lights {
        for i in 0..SAMPLES {
            let q = at(
                s.p,
                at(
                    scale(s.x, (i as f32 + 0.5) / SAMPLES as f32 - 0.5),
                    scale(
                        s.y,
                        (i.reverse_bits() as f32 / 4294967296.) + 0.5 / SAMPLES as f32 - 0.5,
                    ),
                ),
            );
            e[s.channel] += direct(p, n, q, s) / SAMPLES as f32;
        }
    }
    // Cosine-weighted diffuse bounce paths from a deterministic hemisphere.
    let t = norm(cross(
        n,
        if n[1].abs() < 0.95 {
            [0., 1., 0.]
        } else {
            [1., 0., 0.]
        },
    ));
    let b = cross(n, t);
    for i in 0..BOUNCES {
        let u = (i as f32 + 0.5) / BOUNCES as f32;
        let (s, c) = (i as f32 * 2.3999631 + (seed % 13) as f32 * 0.015).sin_cos();
        let d = at(
            scale(n, (1. - u).sqrt()),
            scale(at(scale(t, c), scale(b, s)), u.sqrt()),
        );
        if let Some((r, m, albedo, _)) = world.trace(p, d, 12.) {
            let q = at(at(p, scale(d, r)), scale(m, 0.002));
            for light in lights {
                e[light.channel] += direct(q, m, light.p, light) * albedo / BOUNCES as f32;
            }
        }
    }
    e.map(|v| ((v / (1. + v)).sqrt() * 255.).round() as u8)
}
fn main() -> io::Result<()> {
    let pack = include_bytes!("../../assets/cabinets/furnishings.bin");
    assert!(matches!(&pack[..4], b"BFK5" | b"BFK6"));
    let mut end = 4;
    for _ in 0..5 {
        end += 4 + u32::from_le_bytes(pack[end..end + 4].try_into().unwrap()) as usize;
    }
    let original = end;
    end += 4 + u32::from_le_bytes(pack[end..end + 4].try_into().unwrap()) as usize;
    let atlas = std::env::args_os().nth(2).map(std::fs::read).transpose()?;
    let irradiance = atlas.as_deref().unwrap_or(&pack[original + 4..end]);
    assert!(irradiance.starts_with(b"RIFF") && &irradiance[8..12] == b"WEBP");
    let start = end;
    end += 4 + u32::from_le_bytes(pack[end..end + 4].try_into().unwrap()) as usize;
    let textile = std::env::args_os().nth(3).map(std::fs::read).transpose()?;
    let weave = textile.as_deref().unwrap_or(&pack[start + 4..end]);
    assert!(weave.starts_with(b"RIFF") && &weave[8..12] == b"WEBP");
    let size = u32::from_le_bytes(pack[end..end + 4].try_into().unwrap()) as usize;
    let import = std::env::args_os().nth(1).map(std::fs::read).transpose()?;
    let library = import.as_deref().unwrap_or(&pack[end + 4..end + 4 + size]);
    let forms = interiors::Forms::read(library).expect("invalid Blender library");
    io::stdout().write_all(b"BFK6")?;
    io::stdout().write_all(&pack[4..original])?;
    io::stdout().write_all(&(irradiance.len() as u32).to_le_bytes())?;
    io::stdout().write_all(irradiance)?;
    io::stdout().write_all(&(weave.len() as u32).to_le_bytes())?;
    io::stdout().write_all(weave)?;
    io::stdout().write_all(&(library.len() as u32).to_le_bytes())?;
    io::stdout().write_all(library)?;
    for id in 0..6 {
        let mut mesh = Mesh::default();
        mesh.interior(id, &forms);
        let scene = World::scene(&mesh);
        let lights = sources(id);
        if let Some(dir) = std::env::var_os("BLUEFIN_CYCLES") {
            let mut file = io::BufWriter::new(std::fs::File::create(
                std::path::Path::new(&dir).join(format!("{id}.mesh")),
            )?);
            for count in [mesh.vertices.len(), mesh.indices.len() / 6, lights.len()] {
                file.write_all(&(count as u32).to_le_bytes())?;
            }
            for &(p, n, _, _) in &mesh.vertices {
                for v in p.into_iter().chain(n) {
                    file.write_all(&v.to_le_bytes())?
                }
            }
            file.write_all(&mesh.indices)?;
            for light in &lights {
                for v in light
                    .p
                    .into_iter()
                    .chain(light.x)
                    .chain(light.y)
                    .chain([light.channel as f32, light.power])
                {
                    file.write_all(&v.to_le_bytes())?
                }
            }
        }
        let mut result = vec![[0u8; 4]; mesh.vertices.len()];
        std::thread::scope(|pool| {
            for (j, chunk) in result
                .chunks_mut(mesh.vertices.len().div_ceil(6))
                .enumerate()
            {
                let mesh = &mesh;
                let lights = &lights;
                let scene = &scene;
                let start = j * mesh.vertices.len().div_ceil(6);
                pool.spawn(move || {
                    for (i, out) in chunk.iter_mut().enumerate() {
                        let (p, n, _, _) = mesh.vertices[start + i];
                        *out = integrate(scene, lights, p, n, start + i);
                    }
                });
            }
        });
        eprintln!(
            "{id}  {} vertices  {} triangles",
            result.len(),
            scene.faces.len()
        );
        let mut writer = io::stdout().lock();
        let output = miniz_oxide::deflate::compress_to_vec_zlib(result.as_flattened(), 9);
        writer.write_all(&(output.len() as u32).to_le_bytes())?;
        writer.write_all(&output)?;
    }
    Ok(())
}
