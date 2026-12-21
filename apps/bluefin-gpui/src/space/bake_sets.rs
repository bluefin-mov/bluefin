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
    exterior: Vec<bool>,
    surface: Vec<(f32, u32)>,
    charts: Vec<[f32; 2]>,
    vertices: Vec<(V, V, f32, f32)>,
    indices: Vec<u8>,
}
impl Mesh {
    // Offline visibility is evaluated at the original surface knots.
    fn refine_form(&mut self, _: i32, _: &[u8]) -> bool {
        false
    }
    fn refine_grid(
        &mut self,
        _: usize,
        _: usize,
        _: u32,
        _: &impl Fn(f32, f32) -> (V, V, [f32; 2]),
    ) -> bool {
        false
    }
    // The river atlas stores static surfaces only.
    fn skyline_exposure(&mut self, _: i32, _: f32, _: &[u8]) {}
    fn count(&self) -> i32 {
        self.vertices.len() as i32
    }
    fn point(&mut self, p: V, n: V, uv: [f32; 2], material: f32, finish: u32) {
        self.surface.push((material, finish));
        self.charts.push(uv);
        self.exterior
            .push(material == 53. || (57.0..=83.0).contains(&material));
        let (p, n) = self.seated_furniture(p, n);
        // Approximate diffuse hemispherical reflectances in linear light.
        // Specular energy is evaluated from the actual eye ray at playback.
        let albedo = match finish & 255 {
            171 => 0.19,              // damask paper
            172 => 0.22,              // satin parquet
            173 | 177 | 181 => 0.075, // wool, drapery and leather
            174 | 180 => 0.13,        // carved and panelled timber
            175 | 176 => 0.23,
            178 => 0.46,
            179 => 0.48,
            182 => 0.045,
            183 => 0.135, // acoustic wall and loft plaster
            184 => 0.118, // cabinetry
            185 => 0.32,  // printed paper globe
            186 => 0.024, // blackened iron
            187 => 0.045, // flame envelope, light sampled separately
            151..=153 => 0.57,
            155..=158 | 165 | 169 | 170 => 0.038,
            159 | 160 => 0.05,
            168 => 0.16,
            224 | 226 | 228 => 0.08, // velour, carpet and acoustic wall fabric
            225 => 0.39,             // brass
            227 => 0.025,            // stage masking
            195 => 0.62,
            221 => 0.42,             // smooth plaster
            223 | 105 => 0.11,       // upholstery
            234 | 235 | 240 => 0.17, // walnut
            57 => 0.16,              // short loop carpet
            241 => 0.098,            // long cut pile with deeper inter-fibre shadow
            196 => 0.24,
            197 => 0.19,
            198 => 0.11,
            126 => 0.16,        // dense drapery
            209..=212 => 0.055, // loudspeaker surrounds and grille
            216 | 217 => 0.09,  // brass or glazed surfaces
            218 => 0.14,        // foliage
            219 => 0.34,        // printed sleeve
            243 | 247 => 0.095, // dark moulding and oxidised brass
            249 | 253 => 0.14,  // terracotta pillow
            245 | 246 => 0.65,  // linen mat and cut edge
            189 => 0.23,        // opalescent shade
            190 | 250 => 0.14,
            194 | 200 | 201 => 0.012, // clear surfaces, specular handled separately
            188 => 0.32,              // fabric lampshade
            255 => 0.22,              // finished timber
            _ => 0.31,
        };
        let transmission = match finish & 255 {
            178 => 0.57,
            182 => 0.88,
            151..=153 => 0.29,       // thin petals
            154 => 0.15,             // leaves
            155 => 0.75,             // filled decanter
            156 | 157 | 165 => 0.88, // cut crystal and jar
            169 => 0.96,
            158 | 170 => 0.67, // liquor
            167 => 1.,         // emission volume
            200 | 201 => 0.91,
            126 => 0.18,
            188 => 0.62,
            189 => 0.49,
            250 => 0.79, // opal bottom diffuser
            190 => 0.73,
            194 => 0.98,
            218 => 0.17,
            252 => 0.56, // thin compound frond with gaps between leaflets
            _ => 0.,
        };
        self.vertices.push((p, n, albedo, transmission));
    }
}
mod interiors;
#[path = "marine.rs"]
pub mod marine;
mod metal;
mod tube;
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
// RGB diffuse reflectance relative to the hemispherical estimates
// above. These are material estimates, not measured spectra. Preserve
// luminance and reserve transmitted energy before tracing the next hit.
#[derive(Clone, Copy)]
struct Reflectance {
    finish: u8,
    mean: f32,
    rgb: V,
}
fn reflectance(finish: u32, mean: f32, transmission: f32) -> Reflectance {
    let tint = match finish & 255 {
        50 | 60 | 188 | 219 | 245 | 246 => [1., 0.83, 0.62], // cane, yarn, linen
        241 | 249 | 253 => [1., 0.42, 0.16],                 // terracotta and shag
        57 | 105 => [1., 0.74, 0.39],                        // corduroy and carpet
        126 => [1., 0.63, 0.28],                             // curtains
        171 => [1., 0.84, 0.43],
        172 | 174 | 180 | 181 | 184 => [1., 0.51, 0.23],
        173 | 177 => [1., 0.34, 0.18],
        178 | 179 => [1., 0.88, 0.73],
        151 => [1., 0.83, 0.65],
        152 => [1., 0.55, 0.48],
        153 => [1., 0.66, 0.42],
        154 | 218 | 252 => [0.38, 1., 0.23], // foliage
        155 | 158 | 170 => [1., 0.36, 0.07], // amber liquid
        159 | 160 | 168 | 223 => [0.65, 0.76, 1.],
        216 | 225 | 247 => [1., 0.62, 0.24],       // brass
        224 | 226 | 228 => [1., 0.22, 0.14],       // auditorium textiles
        234 | 235 | 240 | 255 => [1., 0.52, 0.26], // walnut
        _ => [1.; 3],
    };
    let luma = dot(tint, [0.2126, 0.7152, 0.0722]);
    let rgb = tint.map(|c| (c * mean / luma).min(1. - transmission));
    Reflectance {
        mean,
        rgb,
        finish: finish as u8,
    }
}

#[derive(Clone)]
struct Triangle {
    indices: [u16; 3],
    a: V,
    ab: V,
    ac: V,
    centroid: V,
    albedo: Reflectance,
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
            let idx = u16::from_le_bytes([tri[0], tri[1]]) as usize;
            if mesh.exterior.get(idx) == Some(&true) {
                continue;
            }
            let [a, b, c] = [0, 2, 4]
                .map(|j| mesh.vertices[u16::from_le_bytes([tri[j], tri[j + 1]]) as usize].0);
            let (ab, ac) = (sub(b, a), sub(c, a));
            let n = cross(ab, ac);
            if dot(n, n) > 1e-16 {
                faces.push(Triangle {
                    indices: [0, 2, 4].map(|j| u16::from_le_bytes([tri[j], tri[j + 1]])),
                    transmission: mesh.vertices[u16::from_le_bytes([tri[0], tri[1]]) as usize].3,
                    a,
                    ab,
                    ac,
                    albedo: {
                        let index = u16::from_le_bytes([tri[0], tri[1]]) as usize;
                        let (_, _, mean, transmission) = mesh.vertices[index];
                        let finish = mesh.surface.get(index).map_or(0, |&(_, finish)| finish);
                        reflectance(finish, mean, transmission)
                    },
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
    fn trace(&self, p: V, d: V, limit: f32) -> Option<(f32, V, Reflectance, f32)> {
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
// Trace the same vintage cabinet used by playback. A ray leaving
// the phosphor must exit through glass, never through the wooden case.
fn den_cabinet() -> World {
    let data = include_bytes!("../../assets/cabinets/heritage.bin");
    let len = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    let mut mesh = Mesh::default();
    for v in data[8..8 + len].chunks_exact(16) {
        let (p, n, _, glass) = tube::vertex(v, tube::UNIT, 0.2284);
        mesh.indices
            .extend_from_slice(&(mesh.vertices.len() as u16).to_le_bytes());
        mesh.vertices.push((
            at(p, [0., 0.722, tube::cabinet_z(0)]),
            n,
            0.,
            if glass { 1. } else { 0. },
        ));
    }
    World::scene(&mesh)
}

#[path = "emitters.rs"]
mod emitters;
use emitters::{Emitter, sources};
// The light buffer measures six linear radiances. Trace each patch
// separately, including paths whose last segment is in shadow.
#[derive(Clone, Copy, Default)]
struct Transport {
    gains: [u8; 5],
    profile: [f32; 10],
}
fn patch(u: f32, v: f32) -> usize {
    (u * 3.) as usize + if v < 0.5 { 3 } else { 0 }
}
fn integrate(
    world: &World,
    lights: &[Emitter],
    p: V,
    n: V,
    seed: usize,
    cabinet: Option<&World>,
) -> Transport {
    let mut profile = [0.; 10];
    let den = cabinet.is_some();
    let p = at(p, scale(n, 0.002));
    let mut e = [0.; 5];
    let direct = |p: V, n: V, mut q: V, s: &Emitter| {
        if s.channel == 2
            && let Some(case) = cabinet
        {
            // Each sample has its own depth on the crowned faceplate.
            let probe = at(q, [0., 0., 0.12]);
            let Some((r, normal, _, pass)) = case.trace(probe, [0., 0., -1.], 0.29) else {
                return 0.;
            };
            if pass == 0. {
                return 0.;
            }
            q = at(
                [q[0], q[1], probe[2] - r],
                scale(normal, -tube::DEPTH * s.y[1]),
            );
            let to_receiver = sub(p, q);
            let Some((exit, _, _, pass)) = case.trace(q, to_receiver, 1.) else {
                return 0.;
            };
            if pass == 0. {
                return 0.;
            }
            let epsilon = 0.0005 / dot(to_receiver, to_receiver).sqrt().max(0.001);
            if let Some((_, _, _, 0.)) = case.trace(
                at(q, scale(to_receiver, exit + epsilon)),
                to_receiver,
                1. - exit - epsilon,
            ) {
                return 0.;
            }
        }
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
        if s.projected {
            // Lens to projection fabric, followed by the ordinary area
            // emitter integral from the fabric into the auditorium. Aim the
            // lens down the optical axis, normalizing at the image centre.
            let lens = [0., 3.27, 3.596];
            let axis = sub(s.p, lens);
            let beam = sub(q, lens);
            let axial = dot(norm(axis), norm(beam)).max(0.);
            let incidence = -norm(beam)[2];
            let throw = dot(axis, axis) / dot(beam, beam);
            transmission *= 0.86 * incidence * throw * axial.powi(4);
        }
        let softening = if s.channel == 4 { 0.00013 } else { 0.056 };
        s.power * transmission * cosine * cos / (r2.sqrt() * (softening + r2))
    };
    // Stratify both emitter dimensions. Use the same samples on adjacent
    // vertices so the penumbra remains coherent on fine joinery.
    const SAMPLES: u32 = 16;
    const BOUNCES: usize = 32;
    let mut unobstructed = 0.;
    for s in lights {
        let samples = if s.channel == 2 { 48 } else { SAMPLES };
        for i in 0..samples {
            let u = (i as f32 + 0.5) / samples as f32;
            let v = i.reverse_bits() as f32 / 4294967296. + 0.5 / samples as f32;
            let q = at(s.p, at(scale(s.x, u - 0.5), scale(s.y, v - 0.5)));
            if den && s.channel == 2 {
                let d = sub(q, p);
                let r2 = dot(d, d).max(0.000001);
                unobstructed += s.power * (-d[2]).max(0.) * dot(n, d).max(0.)
                    / (r2 * (0.056 + r2) * samples as f32);
            }
            let power = direct(p, n, q, s) / samples as f32;
            e[s.channel] += power;
            // The tube evaluates direct exit rays at playback for its
            // fixed aperture and current angle. Only bake its return.
            if !den && s.channel == 2 {
                profile[patch(u, v)] += power;
                profile[6] += power;
                // Identity colour transfer for a direct path.
                for c in &mut profile[7..] {
                    *c += power;
                }
            }
        }
    }
    if den {
        e[2] = (e[2] / unobstructed.max(1e-7)).clamp(0., 1.);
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
            let mut q = at(at(p, scale(d, r)), scale(m, 0.002));
            let mut normal = m;
            let mut fraction = albedo.mean / BOUNCES as f32;
            let mut throughput = scale(albedo.rgb, 1. / BOUNCES as f32);
            // A second diffuse reflection carries light around occluding
            // furniture and onto walls behind the screen. Sampling only
            // alternate rays at depth two keeps the estimator unbiased.
            for depth in 0..2 {
                for light in lights {
                    let channel = if den && light.channel == 2 {
                        3
                    } else {
                        light.channel
                    };
                    let source = if light.channel == 2 {
                        // Decorrelate the screen sample from the outgoing
                        // hemisphere. A fixed sequence can couple a sector
                        // of the phosphor to a single wall or chair.
                        let offset = if den {
                            seed.wrapping_mul(0x9e3779b1)
                        } else {
                            0
                        };
                        let a = ((i * 13 + depth * 7 + (offset >> 8) % BOUNCES) % BOUNCES) as f32;
                        let b = ((i * 7 + depth * 13 + (offset >> 16) % BOUNCES) % BOUNCES) as f32;
                        at(
                            light.p,
                            at(
                                scale(light.x, (a + 0.5) / BOUNCES as f32 - 0.5),
                                scale(light.y, (b + 0.5) / BOUNCES as f32 - 0.5),
                            ),
                        )
                    } else {
                        light.p
                    };
                    let radiance = direct(q, normal, source, light);
                    let power = radiance * fraction;
                    e[channel] += power;
                    if light.channel == 2 {
                        let u = (source[0] - light.p[0]) / light.x[0] + 0.5;
                        let v = (source[1] - light.p[1]) / light.y[1] + 0.5;
                        profile[patch(u, v)] += power;
                        for k in 0..3 {
                            profile[7 + k] += radiance * throughput[k];
                        }
                    }
                }
                if depth == 1 || i % 2 != 0 {
                    break;
                }
                let (sin, cos) = (i as f32 * 1.748 + seed as f32 * 0.718).sin_cos();
                let y = ((i * 17 + seed * 7) % 127) as f32 / 63.5 - 0.992;
                let h = (1. - y * y).sqrt();
                let ray = norm(at(normal, [cos * h, y, sin * h]));
                let Some((r2, n2, reflectance, _)) = world.trace(q, ray, 12.) else {
                    break;
                };
                q = at(at(q, scale(ray, r2)), scale(n2, 0.002));
                fraction *= 2. * reflectance.mean;
                for k in 0..3 {
                    throughput[k] *= 2. * reflectance.rgb[k];
                }
                normal = n2;
            }
        }
    }
    let total = e[if den { 3 } else { 2 }];
    Transport {
        gains: e.map(|v| ((v / (1. + v)).sqrt() * 255.).round() as u8),
        profile: if total > 0.000004 {
            // Encode deviations from neutral at a lower weight so
            // sharp shadow boundaries still get distinct angular lobes.
            for c in &mut profile[7..] {
                *c = (*c - total) * 0.20;
            }
            profile.map(|v| v / total)
        } else {
            [0.; 10]
        },
    }
}

// Vector quantize the angular distribution per set. Absolute energy remains
// independent of the dictionary so a compressed shadow stays a shadow.
fn encode(result: &[Transport], den: bool) -> Vec<u8> {
    // In the Den the GPU evaluates the direct tube term separately. Noise
    // in almost-black indirect paths can otherwise take most of the table.
    // Gains are square-root encoded. Weight by gain cubed, between absolute
    // and squared radiance error. Keep one vote even in the darkest shadows.
    let weight = |t: &Transport| {
        if den {
            u64::from(t.gains[3]).max(1).pow(3)
        } else {
            1
        }
    };

    const COUNT: usize = 64;
    let mut table = [[0f32; 10]; COUNT];
    let mut label = vec![0u8; result.len()];
    let dist =
        |a: &[f32; 10], b: &[f32; 10]| -> f32 { (0..10).map(|j| (a[j] - b[j]).powi(2)).sum() };
    // Farthest point initialization keeps narrow openings represented.
    let mut nearest = vec![f32::MAX; result.len()];
    for k in 1..COUNT {
        let mut best = 0;
        for (i, t) in result.iter().enumerate() {
            nearest[i] = nearest[i].min(dist(&t.profile, &table[k - 1]));
            if nearest[i] * weight(t) as f32 > nearest[best] * weight(&result[best]) as f32 {
                best = i;
            }
        }
        table[k] = result[best].profile;
    }
    for _ in 0..12 {
        let mut sums = [[0.; 10]; COUNT];
        let mut sizes = [0u64; COUNT];
        for (t, index) in result.iter().zip(label.iter_mut()) {
            if t.profile == [0.; 10] {
                continue;
            }
            let mut best = 1;
            let mut score = f32::MAX;
            for (k, entry) in table.iter().enumerate().skip(1) {
                let error = dist(&t.profile, entry);
                if error < score {
                    best = k;
                    score = error;
                }
            }
            *index = best as u8;
            for (x, y) in sums[best].iter_mut().zip(t.profile) {
                *x += y * weight(t) as f32;
            }
            sizes[best] += weight(t);
        }
        for k in 1..COUNT {
            if sizes[k] > 0 {
                table[k] = sums[k].map(|x| x / sizes[k] as f32);
            }
        }
    }
    // Store channels in planes so broad areas of complete occlusion
    // compress even where another emitter illuminates fine details.
    let mut data = Vec::with_capacity(6 * result.len() + COUNT * 10);
    for channel in 0..4 {
        data.extend(result.iter().map(|t| t.gains[channel]));
    }
    // The flame is much dimmer than the display. Quantize the square
    // root to six bits so distant areas compress into uniform runs.
    data.extend(result.iter().map(|t| t.gains[4] & 0xfc));
    for row in table {
        data.extend(row[..7].iter().map(|v| (255. * v).round() as u8));
        // One byte per colour per dictionary entry, no extra bytes per vertex.
        data.extend(row[7..].iter().map(|v| ((1. + v * 5.) * 96.).round() as u8));
    }
    data.extend(label);
    miniz_oxide::deflate::compress_to_vec_zlib(&data, 9)
}
// Orthogonal slices of an angular reflection map. Project actual city
// triangles from the river at water level, keeping facade light, window
// emission and distance independent so the shader can change the hour.
fn river(mesh: &Mesh) -> io::Result<()> {
    let mut pixels = vec![[0u8; 3]; 2048 * 256];
    let mut depth = vec![0f32; 2048 * 256];
    for triangle in mesh.indices.chunks_exact(12) {
        let ids =
            [0, 4, 8].map(|i| u32::from_le_bytes(triangle[i..i + 4].try_into().unwrap()) as usize);
        let (tag, paint) = mesh.surface[ids[0]];
        if !(tag == 53. && paint >= 0xcc0000 || tag == 59. || tag == 61. || tag == 62.) {
            continue;
        }
        let ps = ids.map(|i| mesh.vertices[i].0);
        // A triangle crossing the projection plane must not smear the far
        // shore across either bank of the reflection map.
        if ps.iter().any(|p| p[0] * ps[0][0] <= 0.) {
            continue;
        }
        let east = if ps[0][0] < 0. { 0 } else { 1024 };
        let [a, b, c] = ps.map(|[x, y, z]| {
            let r = 1. / x.abs().max(0.01);
            [512. + (z - 0.13) * r * 256., (y - 0.82) * r * 610., r]
        });
        let (u, v) = (sub(b, a), sub(c, a));
        let det = u[0] * v[1] - v[0] * u[1];
        if det.abs() < 0.0001 {
            continue;
        }
        let range = |i: usize, n: f32| {
            a[i].min(b[i]).min(c[i]).max(0.) as usize
                ..a[i].max(b[i]).max(c[i]).ceil().min(n) as usize
        };
        let normal = mesh.vertices[ids[0]].1;
        for y in range(1, 256.) {
            for x in range(0, 1024.) {
                let (dx, dy) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
                let m = (dx * v[1] - dy * v[0]) / det;
                let n = (dy * u[0] - dx * u[1]) / det;
                if m < 0. || n < 0. || m + n > 1. {
                    continue;
                }
                let r = a[2] + m * u[2] + n * v[2];
                let i = y * 2048 + x + east;
                if r <= depth[i] {
                    continue;
                }
                depth[i] = r;
                let hash = ((paint as usize % 251) * 733 + x * 337 + y * 121 + 17 * x * y) % 283;
                // One texel covers several floors. Integrate whole suites
                // by facade use, retaining brighter crowns and piers.
                let profile = ((paint >> 8) & 255) % 26;
                let height = (y as f32 + 0.5) / (r * 610. * 0.0076);
                let windows = if tag == 61. {
                    140
                } else if tag == 59. {
                    0
                } else if tag == 62. {
                    32 + hash % 42
                } else if paint == 0xcc0000 {
                    if x % 11 == 0 { 255 } else { 48 }
                } else {
                    match profile {
                        1 if height > 410. => 231,
                        1..=4 | 7..=11 | 19 => 79 + hash % 104,
                        12 | 13 if height > 233. => 141,
                        5 | 6 | 17 | 18 | 23 => 14 + hash % 56,
                        _ => 27 + hash % 75,
                    }
                };
                pixels[i] = [
                    (46. + normal[0].abs() * 76. + (paint & 63) as f32) as u8,
                    windows as u8,
                    (r * 1290.).min(255.) as u8,
                ];
            }
        }
    }
    let mut out = io::stdout().lock();
    out.write_all(b"P6\n2048 256\n255\n")?;
    out.write_all(pixels.as_flattened())
}
#[path = "den_shadows.rs"]
mod den_shadows;
fn main() -> io::Result<()> {
    let pack = include_bytes!("../../assets/cabinets/furnishings.bin");
    assert!(matches!(&pack[..4], b"BFK6" | b"BFK7" | b"BFK8" | b"BFK9"));
    let mut end = 4;
    for _ in 0..4 {
        end += 4 + u32::from_le_bytes(pack[end..end + 4].try_into().unwrap()) as usize;
    }
    let original = end;
    if &pack[..4] == b"BFK6" {
        end += 4 + u32::from_le_bytes(pack[end..end + 4].try_into().unwrap()) as usize;
    }
    let atlas_start = end;
    end += 4 + u32::from_le_bytes(pack[end..end + 4].try_into().unwrap()) as usize;
    let atlas = std::env::args_os().nth(2).map(std::fs::read).transpose()?;
    let irradiance = atlas.as_deref().unwrap_or(&pack[atlas_start + 4..end]);
    assert!(irradiance.starts_with(b"RIFF") && &irradiance[8..12] == b"WEBP");
    let start = end;
    end += 4 + u32::from_le_bytes(pack[end..end + 4].try_into().unwrap()) as usize;
    let textile = std::env::args_os().nth(3).map(std::fs::read).transpose()?;
    let weave = textile.as_deref().unwrap_or(&pack[start + 4..end]);
    assert!(weave.starts_with(b"RIFF") && &weave[8..12] == b"WEBP");
    let size = u32::from_le_bytes(pack[end..end + 4].try_into().unwrap()) as usize;
    let import = std::env::args_os()
        .nth(1)
        .filter(|name| name != "--river" && name != "--den-shadows" && name != "--den-glass")
        .map(std::fs::read)
        .transpose()?;
    let library = import.as_deref().unwrap_or(&pack[end + 4..end + 4 + size]);
    let forms = interiors::Forms::read(library).expect("invalid Blender library");
    if std::env::args().nth(1).as_deref() == Some("--den-glass") {
        let mut mesh = Mesh::default();
        mesh.interior(0, &forms);
        return den_shadows::glass(&mesh);
    }
    if std::env::args().nth(1).as_deref() == Some("--den-shadows") {
        let mut mesh = Mesh::default();
        mesh.interior(0, &forms);
        return den_shadows::bake(&mesh);
    }
    if std::env::args().nth(1).as_deref() == Some("--river") {
        let mut mesh = Mesh::default();
        mesh.waterfront(5, None).expect("harbour asset");
        eprintln!("Harbour geometry uses {} vertices", mesh.vertices.len());
        return river(&mesh);
    }
    // The harbour has 32-bit indices and its own coordinate scale. Export
    // separately so offline editors can restore full metres at the same eye.
    if let Some(path) = std::env::var_os("BLUEFIN_WATERFRONT") {
        let mut mesh = Mesh::default();
        mesh.waterfront(5, None).expect("harbour asset");
        let mut out = io::BufWriter::new(std::fs::File::create(path)?);
        out.write_all(b"BFH2")?;
        out.write_all(&(mesh.vertices.len() as u32).to_le_bytes())?;
        for ship in marine::PASSAGES {
            for v in ship.pose(0.) {
                out.write_all(&v.to_le_bytes())?;
            }
        }
        for ((&(p, n, _, _), &(material, finish)), &uv) in
            mesh.vertices.iter().zip(&mesh.surface).zip(&mesh.charts)
        {
            for v in p.into_iter().chain(n).chain([material]).chain(uv) {
                out.write_all(&v.to_le_bytes())?;
            }
            out.write_all(&finish.to_le_bytes())?;
        }
        out.write_all(&mesh.indices)?;
        return out.flush();
    }
    // Export exactly the same indexed surfaces to Cycles as the web player.
    if let Some(path) = std::env::var_os("BLUEFIN_TABLE") {
        let mut mesh = Mesh::default();
        mesh.interior(5, &forms);
        let mut out = io::BufWriter::new(std::fs::File::create(path)?);
        out.write_all(&(mesh.vertices.len() as u32).to_le_bytes())?;
        for (&(p, n, _, _), &(material, finish)) in mesh.vertices.iter().zip(&mesh.surface) {
            for v in p.into_iter().chain(n) {
                out.write_all(&v.to_le_bytes())?;
            }
            out.write_all(&(if material == 52. { finish } else { 0 }).to_le_bytes())?;
        }
        return out.write_all(&mesh.indices);
    }
    // A stand-alone export is useful for checking these same lighting
    // meshes and emitter coordinates in external scene editors.
    let export = std::env::var_os("BLUEFIN_LIGHT_SCENES");
    if export.is_none() {
        io::stdout().write_all(b"BFK9")?;
        io::stdout().write_all(&pack[4..original])?;
        io::stdout().write_all(&(irradiance.len() as u32).to_le_bytes())?;
        io::stdout().write_all(irradiance)?;
        io::stdout().write_all(&(weave.len() as u32).to_le_bytes())?;
        io::stdout().write_all(weave)?;
        io::stdout().write_all(&(library.len() as u32).to_le_bytes())?;
        io::stdout().write_all(library)?;
    }
    // Re-trace selected rooms without requantising the other five.
    let selection = std::env::var("BLUEFIN_REBAKE_ROOMS").ok();
    let mut previous = end + 4 + size;
    for id in 0..6 {
        if let Some(ids) = selection.as_deref().filter(|_| export.is_none()) {
            assert_eq!(&pack[..4], b"BFK9");
            let start = previous;
            previous += 4 + u32::from_le_bytes(pack[start..start + 4].try_into().unwrap()) as usize;
            if !ids.split(',').any(|s| s.parse::<usize>() == Ok(id)) {
                io::stdout().write_all(&pack[start..previous])?;
                continue;
            }
        }
        let mut mesh = Mesh::default();
        mesh.interior(id, &forms);
        let scene = World::scene(&mesh);
        let cabinet = (id == 0).then(den_cabinet);
        let lights = sources(id);
        if let Some(dir) = &export {
            let path = std::path::Path::new(dir).join(format!("{id}.bfm"));
            let file = io::BufWriter::new(std::fs::File::create(path)?);
            metal::input(file, &mesh, &scene, cabinet.as_ref(), &lights)?;
            // Face-varying UVs in exactly the same BVH order as the
            // triangles. A position can belong to more than one UV island.
            let mut charts = io::BufWriter::new(std::fs::File::create(
                std::path::Path::new(dir).join(format!("{id}.uv")),
            )?);
            // Preserve the authored crease on each side of a shared position.
            let mut normals = io::BufWriter::new(std::fs::File::create(
                std::path::Path::new(dir).join(format!("{id}.nrm")),
            )?);
            for face in &scene.faces {
                for index in face.indices {
                    for component in mesh.vertices[index as usize].1 {
                        normals.write_all(&component.to_le_bytes())?;
                    }
                    for component in mesh.charts[index as usize] {
                        charts.write_all(&component.to_le_bytes())?;
                    }
                }
            }
            continue;
        }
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
        let result = if let Some(helper) = std::env::var_os("BLUEFIN_METAL_BAKER") {
            metal::bake(&helper, &mesh, &scene, cabinet.as_ref(), &lights)?
        } else {
            let mut result = vec![Transport::default(); mesh.vertices.len()];
            std::thread::scope(|pool| {
                for (j, chunk) in result
                    .chunks_mut(mesh.vertices.len().div_ceil(6))
                    .enumerate()
                {
                    let mesh = &mesh;
                    let lights = &lights;
                    let scene = &scene;
                    let cabinet = cabinet.as_ref();
                    let start = j * mesh.vertices.len().div_ceil(6);
                    pool.spawn(move || {
                        for (i, out) in chunk.iter_mut().enumerate() {
                            let (p, n, _, _) = mesh.vertices[start + i];
                            // Skyline and celestial emitters shade themselves. Their
                            // slots stay zero and compress to a few bytes.
                            if !mesh.exterior[start + i] {
                                *out = integrate(scene, lights, p, n, start + i, cabinet);
                            }
                        }
                    });
                }
            });
            result
        };
        eprintln!(
            "{id}  {} vertices  {} triangles",
            result.len(),
            scene.faces.len()
        );
        let mut writer = io::stdout().lock();
        let output = encode(&result, id == 0);
        writer.write_all(&(output.len() as u32).to_le_bytes())?;
        writer.write_all(&output)?;
    }
    Ok(())
}
