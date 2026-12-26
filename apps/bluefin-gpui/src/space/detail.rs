//! The bake and the display use the same surface functions. Only the
//! low-frequency light field travels over the wire. Sample the actual
//! parametric shape again between light probes for the visible silhouette.
use super::{Mesh, STRIDE, V};

#[derive(Default)]
pub(super) struct Detail {
    patches: Vec<Patch>,
    reflection: Vec<u8>,
    binding: Option<(usize, usize, usize)>,
}
struct Patch {
    cols: usize,
    rows: usize,
    du: usize,
    dv: usize,
}

fn density(cols: usize, rows: usize, finish: u32) -> (usize, usize) {
    match (finish & 255, cols, rows) {
        (167, 14, 9) => (2, 3), // flame envelope
        (105, 6, 6) => (4, 4),  // crowned upholstery, including the welt
        (105, 42, _) => (3, 3), // continuous rolled arms
        (253, _, _) => (3, 3),  // pillows
        (249, 24, 12) => (2, 2),
        (60, 38, 94) => (3, 3),
        (240, _, _) => (2, 2),
        (60, _, _) => (2, 2),     // both throws
        (241, 152, 12) => (2, 5), // raised shag
        (241, 272, 3) => (2, 1),
        (126, _, 10) => (3, 2),    // pinch pleats
        (252, 2, 9) => (2, 5),     // fern
        (218, 2..=6, _) => (2, 2), // heart-shaped trailing leaves
        (250, 16, _) => (12, 2),  // rolled edge follows all sixteen scallops
        (189, 96, _) => (3, 1),    // scalloped glass
        (188 | 216 | 217 | 105 | 190 | 255, 16 | 32, 2..=16) => (3, 2),
        (_, 16 | 32 | 40, _) => (3, 1),
        _ => (1, 1),
    }
}

fn cell(out: &mut Vec<u8>, k: usize, x: usize, y: usize) {
    for j in [k - x - y, k - y, k, k - x - y, k, k - x] {
        out.extend_from_slice(&(j as u32).to_le_bytes());
    }
}

impl Mesh {
    pub(super) fn refine_form(&mut self, first: i32, indices: &[u8]) -> bool {
        let count = (self.count() - first) as usize;
        let Some(detail) = self.detail.as_mut() else {
            return false;
        };
        self.receivers += count;
        detail.patches.push(Patch {
            cols: count - 1,
            rows: 0,
            du: 1,
            dv: 1,
        });
        for i in indices.chunks_exact(2) {
            let k = (first as u32 + u16::from_le_bytes([i[0], i[1]]) as u32).to_le_bytes();
            self.indices.extend_from_slice(&k);
            detail.reflection.extend_from_slice(&k);
        }
        true
    }
    pub(super) fn refine_grid(
        &mut self,
        cols: usize,
        rows: usize,
        finish: u32,
        sample: &impl Fn(f32, f32) -> (V, V, [f32; 2]),
    ) -> bool {
        if self.detail.is_none() {
            return false;
        }
        let (du, dv) = density(cols, rows, finish);
        let (w, h) = (cols * du, rows * dv);
        self.receivers += (cols + 1) * (rows + 1);
        let first = self.count() as usize;
        self.data.reserve((w + 1) * (h + 1) * STRIDE);
        for j in 0..=h {
            for i in 0..=w {
                let (p, n, uv) = sample(i as f32 / w as f32, j as f32 / h as f32);
                self.point(p, n, uv, 52., finish);
            }
        }
        let detail = self.detail.as_mut().unwrap();
        detail.patches.push(Patch { cols, rows, du, dv });
        if finish == 241 && (cols, rows) == (152, 12) {
            detail.binding = Some((first, w, h));
        }
        self.indices.reserve(w * h * 24);
        for j in 1..=h {
            for i in 1..=w {
                cell(&mut self.indices, first + j * (w + 1) + i, 1, w + 1);
            }
        }
        // The distant mirror uses only original knots, sharing the vertex
        // buffer. Omit the silver itself so it cannot reflect recursively.
        if finish != 251 {
            for j in 1..=rows {
                for i in 1..=cols {
                    cell(
                        &mut detail.reflection,
                        first + j * dv * (w + 1) + i * du,
                        du,
                        dv * (w + 1),
                    );
                }
            }
        }
        true
    }

    // Bent locks above the continuous pile. Stratify by equal *area* so
    // the centre stays as open as the rim. Keep these on the display side
    // of the radiosity mesh and inherit the nearest lit receiver.
    fn shag(&mut self, first: usize, cols: usize, rows: usize) {
        use std::f32::consts::TAU;
        const LOCKS: usize = 18_432;
        self.data.reserve(LOCKS * 4 * STRIDE);
        self.indices.reserve(LOCKS * 6 * 4);
        let mut seed = 0x45afbc5u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16777216.
        };
        for i in 0..LOCKS {
            let u = random();
            let v = ((i as f32 + random()) / LOCKS as f32).sqrt() * 0.994;
            let (s, c) = (TAU * u).sin_cos();
            let x = 1.315 * 1.36 * s * v;
            let z = 0.16 + 1.315 * c * v;
            let k = first
                + (v * rows as f32).round() as usize * (cols + 1)
                + (u * cols as f32).round() as usize;
            let knot = &self.data[k * STRIDE..(k + 1) * STRIDE];
            let light: [u8; 16] = knot[48..].try_into().unwrap();
            let h = f32::from_le_bytes(knot[4..8].try_into().unwrap());
            let (dx, dz) = (2.8 * (x * 6. + z * 3.).sin() + 3.8 * random()).sin_cos();
            let len = 0.005 + 0.011 * random();
            let width = 0.002 + 0.004 * random();
            let lift = 0.003 + 0.010 * random();
            let base = self.count() as usize;
            for (lean, height, w) in [(0., h - 0.006, width), (len, h + lift, 0.31 * width)] {
                for sign in [-1., 1.] {
                    let p = [
                        x + dx * lean + sign * dz * w,
                        height,
                        z + dz * lean - sign * dx * w,
                    ];
                    let n = [
                        -dx * 0.41 + sign * dz * 0.33,
                        0.85,
                        -dz * 0.41 - sign * dx * 0.33,
                    ];
                    self.point(p, n, [u, v], 52., 241);
                    let end = self.data.len();
                    self.data[end - 16..].copy_from_slice(&light);
                }
            }
            cell(&mut self.indices, base + 3, 1, 2);
        }
    }

    // The binding is several centimetres below the cut pile. Curl small
    // locks out over it, inheriting the light at the nearest knot.
    fn fringe(&mut self, rim: usize, segments: usize) {
        use std::f32::consts::TAU;
        let mut seed = 318924u32;
        let mut sample = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16777216.
        };
        for t in 0..segments * 7 {
            let k = rim + t / 7;
            let vertex = &self.data[k * STRIDE..(k + 1) * STRIDE];
            let light: [u8; 16] = vertex[48..].try_into().unwrap();
            let theta = TAU * (t as f32 + sample()) / (segments * 7) as f32;
            let (s, c) = theta.sin_cos();
            let roots = 1.306 + sample() * 0.005;
            let bent = 0.009 + sample() * 0.024;
            let lean = (sample() - 0.5) * 0.022;
            let width = 0.0028 + 0.0037 * sample();
            let high = 0.035 + 0.008 * sample();
            let tip = high - 0.021 * sample();
            let base = self.count() as usize;
            for (ring, r, h, w) in [
                (0, roots, 0.016, width),
                (1, roots + 0.65 * bent, high, width * 0.78),
                (2, roots + bent, tip, width * 0.19),
            ] {
                for side in [-1., 1.] {
                    let q = side * w + lean * ring as f32 * 0.5;
                    let p = [1.36 * (s * r + c * q), h, c * r - s * q + 0.16];
                    let n = [
                        s * 0.38 + c * side * 0.24,
                        0.862,
                        c * 0.38 - s * side * 0.24,
                    ];
                    self.point(p, n, [theta / TAU, 1.], 52., 241);
                    let end = self.data.len();
                    self.data[end - 16..].copy_from_slice(&light);
                }
            }
            cell(&mut self.indices, base + 3, 1, 2);
            cell(&mut self.indices, base + 5, 1, 2);
        }
    }

    pub(super) fn light_mesh(&mut self, lights: &[[u8; 16]]) -> Option<()> {
        let mut vertices = self.data.chunks_exact_mut(STRIDE);
        let Some(detail) = self.detail.take() else {
            for (v, g) in vertices.zip(lights) {
                v[48..].copy_from_slice(g);
            }
            return Some(());
        };

        let mut start = 0;
        for Patch { cols, rows, du, dv } in detail.patches {
            for j in 0..=rows * dv {
                let y = (j / dv).min(rows.saturating_sub(1));
                let b = j - y * dv;
                for i in 0..=cols * du {
                    let x = (i / du).min(cols.saturating_sub(1));
                    let a = i - x * du;
                    let k = start + y * (cols + 1) + x;
                    let dst = &mut vertices.next()?[48..];
                    if du == 1 && dv == 1 {
                        dst.copy_from_slice(&lights[start + j * (cols + 1) + i]);
                        continue;
                    }
                    let indices = [k, k + 1, k + cols + 1, k + cols + 2];
                    let weights = [(du - a) * (dv - b), a * (dv - b), (du - a) * b, a * b];
                    let lerp = |channel: usize| -> usize {
                        let mut value = 0;
                        for c in 0..4 {
                            value += weights[c] * lights[indices[c]][channel] as usize;
                        }
                        (value + du * dv / 2) / (du * dv)
                    };
                    for (channel, value) in dst.iter_mut().enumerate() {
                        *value = lerp(channel) as u8;
                    }
                    // Fixture IDs are categorical. Never interpolate their
                    // numeric values into an unrelated lighting profile.
                    let closest = usize::from(2 * a > du) + 2 * usize::from(2 * b > dv);
                    dst[15] = lights[indices[closest]][15];
                    // Orient the interpolated lobe toward lit corners.
                    // A dark corner has no direction and must not tint white.
                    let mut lobes = [0usize; 6];
                    let mut spectrum = [0u64; 3];
                    let mut exposure = 0u64;
                    for c in 0..4 {
                        let light = &lights[indices[c]];
                        let strength = weights[c] * (light[3] as usize).pow(2);
                        exposure += strength as u64;
                        for l in 0..3 {
                            spectrum[l] += strength as u64 * u64::from(light[12 + l]);
                        }
                        for l in 0..6 {
                            lobes[l] += strength * light[4 + l] as usize;
                        }
                    }
                    if exposure != 0 {
                        for (channel, sum) in dst[12..15].iter_mut().zip(spectrum) {
                            *channel = ((sum + exposure / 2) / exposure) as u8;
                        }
                    }
                    let total: usize = lobes.iter().sum();
                    if total > 0 {
                        let mut sum = 0;
                        let mut quantized = 0;
                        for (t, f) in dst[4..10].iter_mut().zip(lobes) {
                            sum += f;
                            let next =
                                ((sum as u64 * 255 + total as u64 / 2) / total as u64) as usize;
                            *t = (next - quantized) as u8;
                            quantized = next;
                        }
                    }
                }
            }
            start += (cols + 1) * (rows + 1);
        }
        if vertices.next().is_some() || start != lights.len() {
            return None;
        }
        if let Some((first, w, h)) = detail.binding {
            self.shag(first, w, h);
            self.fringe(first + h * (w + 1), w);
        }
        self.mirror_start = (self.indices.len() / 4) as u32;
        self.indices.extend_from_slice(&detail.reflection);
        Some(())
    }
}

// The compact Blender cages are the transport sample locations. Refine only
// the foreground pieces, after attaching the light field, so both the actual
// object and its planar reflection see the same curved silhouette. Shared
// edge indices keep adjacent curved triangles watertight.
impl Mesh {
    pub(super) fn table_detail(&mut self) {
        use std::collections::HashMap;
        let mut curves = Vec::new();
        let mut coarse = Vec::with_capacity(self.indices.len());
        for f in self.indices.chunks_exact(12) {
            let tri: [u32; 3] = std::array::from_fn(|j| {
                u32::from_le_bytes(f[4 * j..4 * j + 4].try_into().unwrap())
            });
            let start = tri[0] as usize * STRIDE + 44;
            let tag = (get_float(&self.data, start) * 255.).round() as u8;
            if get_float(&self.data, start - 12) == 52.
                && matches!(tag, 151..=153 | 155..=157 | 165 | 167)
            {
                curves.push((tri, tag));
                self.cage.extend_from_slice(f);
            } else {
                coarse.extend_from_slice(f);
            }
        }
        let mut cache = HashMap::with_capacity(curves.len() * 2);
        for round in 0..2 {
            let mut next = Vec::with_capacity(4 * curves.len());
            for ([a, b, c], tag) in curves {
                if round == 1 && !matches!(tag, 151..=153 | 155) {
                    next.push(([a, b, c], tag));
                    continue;
                }
                let mut edge = |i: u32, j: u32| {
                    *cache
                        .entry((i.min(j), i.max(j)))
                        .or_insert_with(|| self.curve_edge(i, j, tag))
                };
                let (ab, bc, ca) = (edge(a, b), edge(b, c), edge(c, a));
                for t in [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]] {
                    next.push((t, tag));
                }
            }
            curves = next;
            cache.clear();
        }
        self.curved = (coarse.len() / 4) as u32..(coarse.len() / 4 + curves.len() * 3) as u32;
        for (t, _) in curves {
            for i in t {
                coarse.extend_from_slice(&i.to_le_bytes());
            }
        }
        self.indices = coarse;
    }

    fn curve_edge(&mut self, i: u32, j: u32, finish: u8) -> u32 {
        let a = &self.data[i as usize * STRIDE..][..STRIDE];
        let b = &self.data[j as usize * STRIDE..][..STRIDE];
        let triple = |v: &[u8], k: usize| -> V { std::array::from_fn(|j| get_float(v, k + 4 * j)) };
        let dot = |x: V, y: V| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
        let (p, q, na, nb) = (triple(a, 0), triple(b, 0), triple(a, 12), triple(b, 12));
        let edge: V = std::array::from_fn(|k| q[k] - p[k]);
        let mut n = super::at(na, nb);
        let len = dot(n, n).sqrt();
        n = if len > 0.00001 {
            super::scale(n, 1. / len)
        } else {
            na
        };
        // Project the midpoint toward the tangent plane at each endpoint.
        // Leave support planes and sharp mitres intact.
        let smooth = dot(na, nb).clamp(0., 1.);
        let mut out = [0u8; STRIDE];
        for k in 0..3 {
            let correction = 0.125 * smooth * (nb[k] * dot(edge, nb) - na[k] * dot(edge, na));
            let mut value = (p[k] + q[k]) * 0.5 + correction;
            if k == 1 && finish > 153 {
                value = value.clamp(p[k].min(q[k]), p[k].max(q[k]));
            }
            out[4 * k..4 * k + 4].copy_from_slice(&value.to_le_bytes());
            out[12 + 4 * k..16 + 4 * k].copy_from_slice(&n[k].to_le_bytes());
        }
        for k in (24..48).step_by(4) {
            out[k..k + 4]
                .copy_from_slice(&((get_float(a, k) + get_float(b, k)) * 0.5).to_le_bytes());
        }
        for k in 48..63 {
            out[k] = u8::midpoint(a[k], b[k]);
        }
        // Mix angular profiles in linear energy. An occluded neighbour
        // contributes no direction. Quantise cumulative weights to preserve
        // the white point and keep categorical lamp IDs discrete.
        let wa = u32::from(a[50]).pow(2);
        let wb = u32::from(b[50]).pow(2);
        let power = |j: usize| wa * u32::from(a[j]) + wb * u32::from(b[j]);
        let sum: u32 = (52..58).map(power).sum();
        if sum > 0 {
            let mut acc = 0;
            let mut prev = 0;
            for j in 52..58 {
                acc += power(j);
                let next = ((u64::from(acc) * 255 + u64::from(sum / 2)) / u64::from(sum)) as u8;
                out[j] = next - prev;
                prev = next;
            }
            for j in [58, 60, 61, 62] {
                out[j] = ((power(j) + (wa + wb) / 2) / (wa + wb)) as u8;
            }
        }
        out[63] = if a[48] >= b[48] { a[63] } else { b[63] };
        let index = self.count() as u32;
        self.data.extend_from_slice(&out);
        index
    }
}
fn get_float(v: &[u8], k: usize) -> f32 {
    f32::from_le_bytes(v[k..k + 4].try_into().unwrap())
}
