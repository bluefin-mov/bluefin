//! Build the lighting coefficients for the six reference sets. Run offline.
//! Trace against the same indexed triangles used for playback. No camera,
//! machine paths or platform-specific data are embedded in the output.
use std::f32::consts::PI;
use std::io::{self, Write};
type V = [f32; 3];
#[derive(Default)]
struct Mesh {
    vertices: Vec<(V, V)>,
    indices: Vec<u8>,
}
impl Mesh {
    fn count(&self) -> i32 {
        self.vertices.len() as i32
    }
    fn point(&mut self, p: V, n: V, _: [f32; 2], _: f32, _: u32) {
        self.vertices.push((p, n));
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
                    a,
                    ab,
                    ac,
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
    fn trace(&self, p: V, d: V, limit: f32) -> Option<(f32, V)> {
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
                    hit = Some((r, scale(norm(cross(f.ab, f.ac)), det.signum())));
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
    // Ceiling lights and practicals sit inside their respective shades.
    let lights: &[V] = match id {
        0 => &[
            [0., 3.02, -0.33],
            [1.955, 1.627, -2.048],
            [-2.46, 1.24, -0.44],
        ],
        1 => &[[0., 2.81, 0.02], [-1.59, 2.73, -2.23], [-2.76, 0.49, -1.26]],
        2 => &[
            [-1.28, 2.265, -1.911],
            [2.32, 1.68, -1.53],
            [-2.56, 2.08, 0.49],
        ],
        3 => &[[-1.66, 2.12, -2.25], [1.66, 2.12, -2.25], [0., 2.98, 0.12]],
        4 => &[[-3.99, 2.5, -1.99], [3.99, 2.5, -1.99], [0., 4.21, 0.51]],
        _ => &[
            [-0.69, 1.977, -0.64],
            [0.69, 1.977, -0.64],
            [1.56, 1.11, -0.996],
            [-1.485, 0.956, -0.98],
            [0.35, 0.821, -0.802],
        ],
    };
    for &p in lights {
        add(
            p,
            [0.17, 0., 0.],
            [0., 0., 0.17],
            0,
            if id == 5 {
                if p[1] < 0.9 {
                    0.008
                } else if p[1] < 1.1 {
                    0.101
                } else {
                    0.67
                }
            } else {
                1.83
            },
        );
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
    let (y, z, w, h) = match id {
        4 => (1.54, -2.31, 4.4, 2.2),
        5 => (1.278, -1.572, 1.67, 0.94),
        _ => (1.24, -1.48, 1.37, 0.81),
    };
    add([0., y, z], [w, 0., 0.], [0., h, 0.], 2, w * h / PI);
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
        if world.trace(p, d, 0.998).is_some() {
            return 0.;
        }
        let cosine = if s.channel == 2 {
            (-d[2] / r2.sqrt()).max(0.)
        } else {
            1.
        };
        s.power * cosine * cos / (r2.sqrt() * (0.056 + r2))
    };
    for s in lights {
        for i in 0..8 {
            let q = at(
                s.p,
                at(
                    scale(s.x, (i as f32 + 0.5) / 8. - 0.5),
                    scale(s.y, ((i * 5) % 8) as f32 / 8. - 0.4375),
                ),
            );
            e[s.channel] += direct(p, n, q, s) / 8.;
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
    for i in 0..12 {
        let u = (i as f32 + 0.5) / 12.;
        let (s, c) = (i as f32 * 2.3999631 + (seed % 13) as f32 * 0.015).sin_cos();
        let d = at(
            scale(n, (1. - u).sqrt()),
            scale(at(scale(t, c), scale(b, s)), u.sqrt()),
        );
        if let Some((r, m)) = world.trace(p, d, 12.) {
            let q = at(at(p, scale(d, r)), scale(m, 0.002));
            for light in lights {
                e[light.channel] += direct(q, m, light.p, light) * 0.31 / 12.;
            }
        }
    }
    e.map(|v| ((v / (1. + v)).sqrt() * 255.).round() as u8)
}
fn main() -> io::Result<()> {
    let pack = include_bytes!("../../assets/cabinets/furnishings.bin");
    assert_eq!(&pack[..4], b"BFK5");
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
    io::stdout().write_all(&pack[..original])?;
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
            for &(p, n) in &mesh.vertices {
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
                        let (p, n) = mesh.vertices[start + i];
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
        writer.write_all(&(result.len() as u32).to_le_bytes())?;
        let mut output = Vec::with_capacity(result.len() * 3);
        for channels in result {
            let mut bits = 0u32;
            for (i, v) in channels.into_iter().enumerate() {
                bits |= ((v as u32 * 63 + 127) / 255) << (i * 6);
            }
            output.extend_from_slice(&bits.to_le_bytes()[..3]);
        }
        writer.write_all(&output)?;
    }
    Ok(())
}
