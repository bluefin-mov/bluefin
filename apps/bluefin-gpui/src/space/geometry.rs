//! Metres, Y up, viewer looking down -Z. Static room and moving cabinet
//! are separate batches, sharing the atlas and the same depth buffer.
type V = [f32; 3];
const WHITE: u32 = 0xffffff;
const SOLID: f32 = 16.;
const WOOD: f32 = 17.;
const FABRIC: f32 = 18.;
const ART: f32 = 19.;
const SCREEN: f32 = 20.;
const ALBUM: f32 = 21.;
const METAL: f32 = 22.;

const GRILLE: f32 = 24.;
const FLOOR: f32 = 25.;
const TUBE: f32 = 26.;
const SCALE: f32 = 27.;

const PLASTIC: f32 = 29.;
const HERITAGE: f32 = 30.;
const RECORD: f32 = 31.;
const WALL: f32 = 32.;
const METER: f32 = 33.;
const PRINT: f32 = 34.;

#[derive(Default)]
pub struct Mesh {
    pub data: Vec<u8>,
    // Only the panorama batch reuses vertices. Other batches are lists.
    pub indices: Vec<u8>,
    // Local foot centres, half-width and half-depth for contact shadows.
    pub feet: [f32; 4],
    pub plane: [f32; 5],
    pub split: i32,
    pub actor: i32,
}

pub struct Kit<'a> {
    props: Vec<(&'a [u8], &'a [u8])>,
    pub texture: &'a [u8],
    pub lighting: &'a [u8],
    pub hardware: &'a [u8],
    pub transfer: &'a [u8],
    pub timber: &'a [u8],
}

fn take<'a>(data: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    let (a, b) = data.split_at_checked(len)?;
    *data = b;
    Some(a)
}
impl<'a> Kit<'a> {
    pub fn read(mut data: &'a [u8]) -> Option<Self> {
        let (_, lighting, timber, _, hardware, transfer, mesh) = crate::cabinets::room_pack(data)?;
        data = mesh;
        let mut props = vec![];
        for _ in 0..10 {
            let n = u32::from_le_bytes(take(&mut data, 4)?.try_into().ok()?) as usize;
            let count = u32::from_le_bytes(take(&mut data, 4)?.try_into().ok()?) as usize;
            if n == 0 || n > 8000 || count > 18000 || count % 3 != 0 {
                return None;
            }
            props.push((take(&mut data, n * 14)?, take(&mut data, count * 2)?));
        }
        Some(Self {
            props,
            texture: data,
            lighting,
            timber,
            transfer,
            hardware,
        })
    }
}

pub fn era(screen: bool, kind: usize) -> usize {
    if screen {
        [0, 3, 4, 3, 2, 1, 0, 1, 2, 3, 3][kind]
    } else {
        [0, 1, 2, 2, 0, 2, 0, 1, 2, 3][kind]
    }
}
fn rotate([x, y, z]: V, (s, c): (f32, f32)) -> V {
    [x * c + z * s, y, z * c - x * s]
}
fn at(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V, x: f32) -> V {
    a.map(|n| n * x)
}
fn tint(c: u32) -> V {
    [16, 8, 0].map(|k| ((c >> k) & 255u32) as f32 / 255.)
}
fn word(v: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([v[i], v[i + 1]])
}
fn short(v: &[u8], i: usize) -> f32 {
    word(v, i) as i16 as f32
}
fn normal(v: &[u8], i: usize) -> f32 {
    v[i] as i8 as f32 / 127.
}
impl Mesh {
    fn point(&mut self, p: V, n: V, uv: [f32; 2], material: f32, color: u32) {
        // Centre, depth and full extents for compositor-only decoders.
        if material == SCREEN || material == TUBE {
            if p[2] > self.plane[2] {
                self.plane[2] = p[2];
            }
        }
        let [r, g, b] = tint(color);
        for f in [
            p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1], material, r, g, b,
        ] {
            self.data.extend_from_slice(&f.to_le_bytes());
        }
    }
    pub fn count(&self) -> i32 {
        (self.data.len() / 48) as i32
    }
    fn quad(&mut self, c: V, x: V, y: V, n: V, m: f32, color: u32) {
        for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]] {
            self.point(
                at(at(c, scale(x, u - 0.5)), scale(y, 0.5 - v)),
                n,
                [u, v],
                m,
                color,
            );
        }
    }
    fn front(&mut self, c: V, w: f32, h: f32, m: f32, color: u32) {
        self.quad(c, [w, 0., 0.], [0., h, 0.], [0., 0., 1.], m, color)
    }
    fn block(&mut self, c: V, [w, h, d]: V, m: f32, color: u32) {
        for k in [-1., 1.] {
            self.quad(
                at(c, [0., 0., k * d / 2.]),
                [w * k, 0., 0.],
                [0., h, 0.],
                [0., 0., k],
                m,
                color,
            );
            self.quad(
                at(c, [w * k / 2., 0., 0.]),
                [0., 0., -d * k],
                [0., h, 0.],
                [k, 0., 0.],
                m,
                color,
            );
            self.quad(
                at(c, [0., h * k / 2., 0.]),
                [w, 0., 0.],
                [0., 0., -k * d],
                [0., k, 0.],
                m,
                color,
            );
        }
    }
    fn dial(&mut self, c: V, r: f32, d: f32, color: u32) {
        let n = 44;
        for i in 0..n {
            let sample = |j: i32| {
                let (s, t) = (std::f32::consts::TAU * j as f32 / n as f32).sin_cos();
                [s, t, 0.]
            };
            let (a, b) = (sample(i), sample(i + 1));
            for (q, z) in [(a, 0.), (a, d), (b, d), (a, 0.), (b, d), (b, 0.)] {
                self.point(
                    at(at(c, scale(q, r)), [0., 0., z]),
                    q,
                    [0., 0.],
                    METAL,
                    color,
                );
            }
            for q in [a, b, [0., 0., 0.]] {
                self.point(
                    at(at(c, scale(q, r)), [0., 0., d]),
                    [0., 0., 1.],
                    [q[0] * 0.5 + 0.5, q[1] * 0.5 + 0.5],
                    METAL,
                    color,
                );
            }
        }
    }
    fn prop(&mut self, kit: &Kit, i: usize, center: V, yaw: f32, s: f32) {
        let (verts, indices) = kit.props[i];
        let a = yaw.sin_cos();
        let pos = |v: &[u8]| [short(v, 0), short(v, 2), short(v, 4)];
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in verts.chunks_exact(14) {
            for (k, p) in pos(v).iter().enumerate() {
                lo[k] = lo[k].min(*p);
                hi[k] = hi[k].max(*p);
            }
        }
        let offset = [-(lo[0] + hi[0]) * 0.5, -lo[1], -(lo[2] + hi[2]) * 0.5];
        for index in indices.chunks_exact(2) {
            let i = word(index, 0) as usize * 14;
            let Some(v) = verts.get(i..i + 14) else {
                return;
            };
            let p = rotate(scale(at(pos(v), offset), s / 5000.), a);
            let n = rotate([normal(v, 6), normal(v, 7), normal(v, 8)], a);
            self.point(
                at(center, p),
                n,
                [word(v, 10) as f32 / 65535., word(v, 12) as f32 / 65535.],
                v[9] as f32,
                WHITE,
            );
        }
    }

    fn architecture(&mut self, kit: &Kit, era: usize) {
        let wood = [0x895537, 0x593326, 0x643727, 0x392e29][era];
        let wall = [0x886349, 0x344e41, 0x786f66, 0x253349][era];
        let frame = [0xac7748, 0xb99358, 0x31221e, 0x918875][era];
        let fabric = [0x995032, 0x60332b, 0x434858, 0x373a44][era];
        self.block([0., -0.041, 0.], [6., 0.08, 5.], FLOOR, wood);
        self.block([0., 3.22, 0.], [6., 0.04, 5.], SOLID, 0xb0a293);
        self.block([0., 0.009, 0.16], [3.6, 0.016, 2.28], FABRIC, fabric);
        for k in [-1., 1.] {
            self.block([0., 1.6, k * 2.54], [6., 3.2, 0.08], WALL, wall);
            self.block([k * 3.04, 1.6, 0.], [0.08, 3.2, 5.], WALL, wall);
            for (y, h) in [(0.08, 0.16), (3.11, 0.16), (2.99, 0.026)] {
                self.block([0., y, k * 2.476], [6., h, 0.052], WOOD, wood);
                self.block([k * 2.97, y, 0.], [0.06, h, 5.], WOOD, wood);
            }
            self.prop(kit, 8, [k * 1.25, 1.88, -2.41], 0., 1.);
            self.prop(kit, 6, [k * 2.25, 0., -1.94], 0.83 * k, 1.41);
            self.prop(kit, [1, 5, 3, 0][era], [k * 2.02, 0., 0.17], -k * 1.11, 1.);
            // Recessed shelving and record spines on each side.
            self.block([k * 2.93, 1.32, -0.4], [0.14, 2.64, 2.75], WOOD, wood);
            for j in 0..6 {
                let height = 0.36 + 0.41 * j as f32;
                self.block([k * 2.77, height, -0.4], [0.45, 0.04, 2.78], WOOD, wood);
                for index in 0..38 {
                    let hash = ((index * 51 + j * 97) * 191) % 149;
                    if (hash < 3 && j % 2 == 1) || (index > 22 && j % 3 == 1) {
                        continue;
                    }
                    let h = 0.235 + hash as f32 * 0.00085;
                    let z = -1.66 + index as f32 * 0.068;
                    let c = [
                        0xa99a7c, 0x903b27, 0x38221a, 0x203844, 0xb2884c, 0x38422e, 0x222431,
                    ][hash % 7];
                    self.block(
                        [k * 2.74, height + 0.021 + h * 0.5, z],
                        [0.267, h, 0.064],
                        SOLID,
                        c,
                    );
                    self.block(
                        [k * 2.604, height + h * 0.74, z],
                        [0.005, 0.009, 0.058],
                        METAL,
                        0xaa9765,
                    );
                }
            }
        }
        self.prop(kit, 2, [0., 0., 1.89], std::f32::consts::PI, 1.18);
        self.prop(kit, 4, [-1.64, 0., 1.93], 0.2, 1.);
        self.prop(kit, 7, [-1.64, 0.55, 1.93], 1.6, 0.75);
        self.prop(kit, 9, [1.74, 0., 1.8], 0.3, 0.62);
        // Framed print, linen mat and bevelled lip.
        for (i, (w, h, c)) in [
            (1.78, 0.996, wood),
            (1.73, 0.95, frame),
            (1.704, 0.924, 0x483022),
            (1.68, 0.90, 0xc5b293),
        ]
        .into_iter()
        .enumerate()
        {
            self.block(
                [0., 2.434, -2.468 + i as f32 * 0.009],
                [w, h, 0.042],
                METAL,
                c,
            );
        }
        self.front([0., 2.434, -2.416], 1.602, 0.801, ART, WHITE);
        // Centre the slab on the turntable and support the full swept
        // radius of the cabinet feet even halfway through a reversal.
        self.block([0., 0.403, -1.59], [2.76, 0.566, 1.28], WOOD, wood);
        self.block([0., 0.696, -1.59], [2.83, 0.052, 1.38], WOOD, wood);
        for i in -1..=1 {
            let x = i as f32 * 0.913;
            self.block([x, 0.389, -0.94], [0.88, 0.479, 0.032], WOOD, wood);
            self.front([x, 0.389, -0.922], 0.797, 0.41, GRILLE, frame);
            self.block([x, 0.561, -0.90], [0.106, 0.018, 0.034], METAL, frame);
        }
        for k in [-1., 1.] {
            for z in [-1.23, -2.] {
                self.block([k * 1.24, 0.07, z], [0.085, 0.14, 0.085], WOOD, wood);
            }
            let x = k * 1.11;
            self.block([x, 1.04, -1.64], [0.32, 0.64, 0.42], WOOD, wood);
            self.front([x, 1.04, -1.427], 0.286, 0.603, GRILLE, 0x241f1b);
            for (y, r) in [(0.932, 0.12), (1.207, 0.059)] {
                self.dial([x, y, -1.425], r, 0.014, 0x514839);
                self.dial([x, y, -1.411], r * 0.91, 0.015, 0x19181a);
                self.dial([x, y, -1.396], r * 0.43, 0.019, 0x383835);
            }
        }
        for k in [-1., 1.] {
            self.block([k * 1.6, 2.29, 2.468], [1.68, 0.052, 0.065], METAL, frame);
            for j in -6..=6 {
                self.block(
                    [k * 1.6 + 0.123 * j as f32, 1.61, 2.432],
                    [0.117, 1.3, 0.072],
                    WOOD,
                    wood,
                );
            }
        }
    }

    // A padded, gently reclined seat with a rounded silhouette. Normals
    // follow the same bevel as the upholstery, including the top corners.
    fn upholstery(&mut self, x: f32, y: f32, z: f32) {
        let point = |i: usize, j: usize| {
            let a = std::f32::consts::TAU * i as f32 / 16.;
            let b = std::f32::consts::PI * (j as f32 / 8. - 0.5);
            let power = |v: f32| v.signum() * v.abs().powf(0.38);
            let [u, v, w] = [
                power(a.cos()) * power(b.cos().max(0.)),
                power(b.sin()),
                power(a.sin()) * power(b.cos().max(0.)),
            ];
            let normal = |t: f32| t.signum() * t.abs().powf(4.26);
            (
                [x + u * 0.264, y + v * 0.324, z + w * 0.088 + v * 0.048],
                [normal(u), 0.82 * normal(v), 3. * normal(w)],
                [i as f32 / 16., j as f32 / 8.],
            )
        };
        for i in 0..16 {
            for j in 0..8 {
                for (a, b) in [
                    (i, j),
                    (i, j + 1),
                    (i + 1, j + 1),
                    (i, j),
                    (i + 1, j + 1),
                    (i + 1, j),
                ] {
                    let (p, n, uv) = point(a, b);
                    self.point(p, n, uv, 36., if j == 5 { 0x80202b } else { 0x60141b });
                }
            }
        }
    }
    // An auditorium is a fixed stage. Its screen and seating stay in world
    // space as the viewer walks, with a clear central aisle at the origin.
    fn auditorium(&mut self, ratio: f32) {
        const VELVET: f32 = 36.;
        const BULB: f32 = 37.;
        const TRIM: f32 = 38.;
        self.block([0., -0.025, 0.], [6., 0.05, 5.], VELVET, 0x24121b);
        self.block([0., 3.22, 0.], [6., 0.04, 5.], SOLID, 0x170f14);
        self.block([0., 1.6, -2.53], [6., 3.2, 0.06], VELVET, 0x140d10);
        self.block([0., 1.6, 2.53], [6., 3.2, 0.06], VELVET, 0x38121b);
        self.front([0., 1.86, 2.47], -1.64, 0.82, ART, WHITE);
        for i in 0..6 {
            let z = -2.04 + i as f32 * 0.854;
            self.block([0., 3.06, z], [6., 0.18, 0.16], TRIM, 0x532719);
            self.block([0., 3.04, z + 0.081], [6., 0.012, 0.01], BULB, 0xe39845);
        }
        for side in [-1., 1.] {
            self.block([side * 3.02, 1.6, 0.], [0.04, 3.2, 5.], VELVET, 0x49121c);
            // Pleated drapes along the sides of the proscenium.
            for i in 0..34 {
                let u = i as f32 / 34.;
                let v = (i + 1) as f32 / 34.;
                let x = side * (2.29 + 0.71 * u);
                let z = -2.21 + 0.049 * (u * 47.).cos();
                let dz = -2.21 + 0.049 * (v * 47.).cos() - z;
                self.quad(
                    [x + side * 0.71 / 68., 1.59, z + dz * 0.5],
                    [side * 0.71 / 34., 0., dz],
                    [0., 2.84, 0.],
                    [-dz * side * 34. / 0.71, 0., 1.],
                    VELVET,
                    0x891326,
                );
            }
            for j in 0..5 {
                let z = -1.98 + j as f32 * 1.02;
                self.block([side * 2.976, 1.6, z], [0.055, 2.94, 0.94], TRIM, 0x76502b);
                self.block([side * 2.943, 1.6, z], [0.035, 2.9, 0.91], VELVET, 0x541522);
                self.block([side * 2.909, 1.78, z], [0.055, 0.27, 0.76], TRIM, 0x9e6123);
                for k in -2..=2 {
                    self.block(
                        [side * 2.87, 1.78, z + k as f32 * 0.047],
                        [0.066, 0.032, 0.68 - (k as f32).abs() * 0.117],
                        BULB,
                        0xffc07a,
                    );
                }
            }
            for row in 0..4 {
                let z = -1.24 + row as f32 * 0.80;
                let base = 0.072 * row as f32;
                self.block(
                    [side * 1.57, base - 0.04, z],
                    [2.84, 0.078, 0.80],
                    VELVET,
                    0x281925,
                );
                self.block(
                    [side * 0.25, base + 0.006, z + 0.39],
                    [0.171, 0.012, 0.015],
                    BULB,
                    0xff9c3e,
                );
                for j in 0..4 {
                    let x = side * (0.78 + 0.595 * j as f32);
                    let z = z - 0.013 * x * x;
                    self.block(
                        [x, base + 0.281, z - 0.17],
                        [0.49, 0.24, 0.413],
                        VELVET,
                        0x620e1a,
                    );
                    self.upholstery(x, base + 0.368, z);
                    self.block(
                        [x, base + 0.50, z + 0.111],
                        [0.058, 0.024, 0.007],
                        TRIM,
                        0xba8550,
                    );
                    self.block(
                        [x + side * 0.26, base + 0.391, z - 0.14],
                        [0.082, 0.09, 0.42],
                        TRIM,
                        0x2f1b1a,
                    );
                }
            }
        }
        self.block([0., 0.087, -2.2], [6., 0.174, 0.598], TRIM, 0x47201c);
        self.block([0., 0.127, -1.894], [6., 0.012, 0.016], BULB, 0xd98639);
        self.block([0., 1.54, -2.393], [4.587, 2.395, 0.055], TRIM, 0xa6733c);
        self.block([0., 1.54, -2.35], [4.536, 2.334, 0.04], SOLID, 0x0a0b10);
        self.front([0., 1.54, -2.321], 4.43, 2.215, SOLID, 0x020205);
        self.split = self.count();
        self.projection(ratio);
    }
    fn projection(&mut self, ratio: f32) {
        let width = (2.20 * ratio).min(4.4);
        // The shared media batch uses a local origin at the counter pivot.
        self.plane = [0., 0.818, -0.72, width, width / ratio];
        self.front([0., 0.818, -0.72], width, width / ratio, SCREEN, WHITE);
    }

    fn vintage(&mut self, model: &[u8], ratio: f32) -> Option<()> {
        let len = u32::from_le_bytes(model.get(4..8)?.try_into().ok()?) as usize;
        let (dw, dh) = crate::room::extension(ratio);
        let unit = (1.37 / (0.61 + dw)).min(0.91 / (0.467 + dh));
        self.plane = [
            -0.065402 * unit,
            (0.030781 + crate::room::FOOT + dh * 0.5) * unit,
            0.,
            (0.36 + dw) * unit,
            (0.27 + dh) * unit,
        ];
        self.feet = [0.240 + dw * 0.5, -0.036, 0.032, 0.148].map(|n| n * unit);
        for v in model.get(8..8 + len)?.chunks_exact(16) {
            let [x, y, z] = [0, 2, 4].map(|i| short(v, i) / 10000.);
            let glass = word(v, 6) == 1;
            let a = x + 0.065402;
            let b = z - 0.030781;
            let sx = if glass {
                a / 0.36
            } else {
                (a / 0.18).clamp(-0.5, 0.5)
            };
            let sy = if glass {
                b / 0.27
            } else {
                ((z + 0.057) / 0.026).clamp(-0.5, 0.5)
            };
            let p = [
                (x + dw * sx) * unit,
                (z + crate::room::FOOT + dh * (sy + 0.5)) * unit,
                -y * unit,
            ];
            let uv = if glass {
                [a / 0.36 + 0.5, 0.5 - b / 0.27]
            } else {
                [word(v, 8) as f32 / 65535., word(v, 10) as f32 / 65535.]
            };
            self.point(
                p,
                [normal(v, 12), normal(v, 14), -normal(v, 13)],
                uv,
                if glass { TUBE } else { HERITAGE },
                WHITE,
            );
        }
        Some(())
    }

    fn cabinet(&mut self, kind: usize, screen: bool, ratio: f32, record: bool) {
        let edition = kind.checked_sub(6);
        let kind = edition.map_or(kind, |i| [0, 1, 2, 3][i]);
        let wood = [0x7d4931, 0x74442e, 0x323238, 0x3d251d, 0x87482b, 0x33221b][kind];
        let face = [0xc8a772, 0x9b7149, 0xa3a09a, 0xad8e74, 0xb5986f, 0xcaaf86][kind];
        let (width, height, depth) = if screen {
            let w = (ratio * 0.85).min(1.55);
            (
                w + 0.08,
                w / ratio + 0.11,
                if kind == 5 { 0.54 } else { 0.115 },
            )
        } else {
            [
                (0.53, 0.64, 0.30),
                (0.91, 0.54, 0.36),
                (1.21, 0.394, 0.39),
                (1.26, 0.41, 0.42),
                (0.56, 0.692, 0.31),
                (1.24, 0.408, 0.41),
            ][kind]
        };
        let (width, height, depth) = match edition {
            Some(i) if screen => {
                // Resize the picture opening only. Fixed bottom rail and
                // moulding dimensions keep the controls round at any ratio.
                let h = (1.37 / ratio).min(0.762);
                (h * ratio + 0.164, h + 0.34, [0.51, 0.46, 0.38, 0.094][i])
            }
            Some(i) => [
                (0.658, 0.688, 0.326),
                (0.775, 0.561, 0.286),
                (1.03, 0.609, 0.301),
                (1.132, 0.628, 0.196),
            ][i],
            None => (width, height, depth),
        };
        let height = if edition.is_none() && !screen && (kind == 0 || kind == 4) {
            height * 0.87
        } else {
            height
        };
        let z = depth * 0.5;
        let y = height * 0.5 + 0.035;
        self.feet = [width * 0.348, 0., 0.037, depth * 0.455];
        let shell = edition.map_or(if screen && kind != 5 { 0x22252b } else { wood }, |i| {
            [0x744421, 0x54261b, 0xba3914, 0x141f2c][i]
        });
        for k in [-1., 1.] {
            self.block(
                [k * self.feet[0], 0.021, 0.],
                [2. * self.feet[2], 0.042, 2. * self.feet[3]],
                PLASTIC,
                0x18181b,
            );
        }
        self.block([0., y, 0.], [width, height, depth], WOOD, shell);
        self.block(
            [0., y, -z],
            [width * 0.942, height * 0.87, 0.012],
            PLASTIC,
            0x232226,
        );
        let plate = 0.17_f32.min(width * 0.29);
        self.quad(
            [width * 0.24, y + height * 0.199, -z - 0.007],
            [-plate, 0., 0.],
            [0., plate * 0.446, 0.],
            [0., 0., -1.],
            13.,
            WHITE,
        );
        for i in 0..12 {
            self.block(
                [
                    -width * 0.187,
                    y - height * 0.23 + height * 0.042 * i as f32,
                    -z - 0.007,
                ],
                [width * 0.4, 0.008, 0.008],
                SOLID,
                0x09090a,
            );
        }
        for k in [-1., 1.] {
            for j in [-1., 1.] {
                self.block(
                    [k * width * 0.442, y + j * height * 0.388, -z - 0.007],
                    [0.014, 0.014, 0.004],
                    METAL,
                    0x85817a,
                );
            }
        }
        if let Some(i) = edition {
            let mat = 40. + i as f32 + if screen { 0. } else { 4. };
            if screen {
                let (sw, sh) = (width - 0.164, height - 0.34);
                let sy = y + 0.077;
                let xs = [
                    (-width * 0.5, 0.),
                    (-sw * 0.5, 0.082),
                    (sw * 0.5, 0.918),
                    (width * 0.5, 1.),
                ];
                let ys = [
                    (y + height * 0.5, 0.),
                    (sy + sh * 0.5, 0.093),
                    (sy - sh * 0.5, 0.752),
                    (y - height * 0.5, 1.),
                ];
                for col in xs.windows(2) {
                    for row in ys.windows(2) {
                        for (u, v) in [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)] {
                            self.point(
                                [col[u].0, row[v].0, z + 0.001],
                                [0., 0., 1.],
                                [col[u].1, row[v].1],
                                mat,
                                WHITE,
                            );
                        }
                    }
                }
                self.plane = [0., sy, z + 0.003, sw, sh];
                self.front(
                    [0., sy, z + 0.003],
                    sw,
                    sh,
                    if i < 3 { TUBE } else { SCREEN },
                    WHITE,
                );
                if i < 3 {
                    for sign in [-1., 1.] {
                        self.dial(
                            [sign * width * 0.364, 0.132, z + 0.002],
                            0.047,
                            0.029,
                            if i == 0 { 0xb68546 } else { 0xc6c4bd },
                        );
                    }
                }
            } else {
                self.front([0., y, z + 0.001], width, height, mat, WHITE);
                self.front(
                    [0., y - height * 0.11, z + 0.003],
                    width * 0.825,
                    height * 0.136,
                    SCALE,
                    WHITE,
                );
                self.front(
                    [0., y - height * 0.262, z + 0.003],
                    width * 0.399,
                    height * 0.092,
                    METER,
                    WHITE,
                );
                for sign in [-1., 1.] {
                    self.dial(
                        [sign * width * 0.332, y - height * 0.322, z + 0.004],
                        height * 0.063,
                        0.017,
                        if i == 0 { 0xc49255 } else { 0xc0c2c7 },
                    );
                }
                if record {
                    let x = -0.29 - width * 0.5;
                    self.block([x, 0.226, 0.], [0.452, 0.452, 0.015], PRINT, 0x393428);
                    self.front([x, 0.226, 0.009], 0.45, 0.45, ALBUM, WHITE);
                    self.front([x - 0.08, 0.226, -0.009], 0.44, 0.44, RECORD, WHITE);
                }
            }
            return;
        }
        let badge = if screen { 0.139 } else { 0.110 };
        if screen {
            self.plane = [0., y + 0.015, z + 0.002, width - 0.08, height - 0.11];
            self.front(
                [0., y + 0.015, z + 0.002],
                width - 0.08,
                height - 0.11,
                if kind == 5 { TUBE } else { SCREEN },
                WHITE,
            );
        } else {
            let upright = kind == 0 || kind == 4;
            let wide = kind == 2 || kind == 3 || kind == 5;
            if upright {
                self.block(
                    [0., height + 0.112, 0.],
                    [width * 0.7, 0.035, 0.05],
                    METAL,
                    face,
                );
                self.block(
                    [0., height + 0.112, 0.],
                    [width * 0.59, 0.041, 0.058],
                    WOOD,
                    wood,
                );
                for k in [-1., 1.] {
                    self.block(
                        [width * k * 0.33, height + 0.073, 0.],
                        [0.021, 0.073, 0.04],
                        METAL,
                        0xafa398,
                    );
                    self.block(
                        [width * k * 0.33, height + 0.037, 0.],
                        [0.044, 0.017, 0.066],
                        METAL,
                        face,
                    );
                }
            }
            if upright || kind == 5 {
                self.front(
                    [0., y, z + 0.001],
                    width,
                    height,
                    if upright { 14. } else { 15. },
                    WHITE,
                );
            } else {
                self.block(
                    [0., y, z],
                    [width * 0.967, height * 0.91, 0.018],
                    METAL,
                    face,
                );
                self.front(
                    [0., y + height * 0.17, z + 0.01],
                    width * 0.87,
                    height * 0.405,
                    GRILLE,
                    0x33251a,
                );
            }
            let dial_y = y + if wide {
                0.128
            } else if upright {
                -0.109
            } else {
                -0.071
            };
            self.front([0., dial_y, z + 0.023], width * 0.85, 0.055, SCALE, WHITE);
            self.front(
                [
                    0.,
                    y + if wide {
                        -0.024
                    } else if upright {
                        0.071
                    } else {
                        0.092
                    },
                    z + 0.024,
                ],
                width * if upright { 0.567 } else { 0.49 },
                width * if upright { 0.236 } else { 0.135 },
                METER,
                WHITE,
            );
            for k in [-1., 1.] {
                let x = k * width * if upright { 0.293 } else { 0.364 };
                let ny = if wide { y - 0.034 } else { y - height * 0.326 };
                let r = if wide { 0.09 } else { 0.061 };
                self.dial([x, ny, z + 0.017], r, 0.037, face);
                self.dial([x, ny, z + 0.054], r * 0.83, 0.005, 0xb4a589);
                self.block(
                    [x + 0.014, ny + r * 0.591, z + 0.06],
                    [0.006, 0.019, 0.004],
                    SOLID,
                    0x411f1a,
                );
            }
            if record {
                // Stand the LP alongside a portable, or on the receiver's top.
                let (x, bottom, z) = if upright {
                    (-0.595, 0., 0.)
                } else {
                    (-0.213, height + 0.035, -0.05)
                };
                self.block(
                    [x + 0.065, bottom + 0.014, z],
                    [0.492, 0.028, 0.127],
                    WOOD,
                    0x4a3026,
                );
                self.block(
                    [x, bottom + 0.245, z],
                    [0.439, 0.439, 0.014],
                    PRINT,
                    0x382a20,
                );
                self.front([x, bottom + 0.245, z + 0.008], 0.438, 0.438, ALBUM, WHITE);
                self.front(
                    [x + 0.10, bottom + 0.245, z - 0.011],
                    0.423,
                    0.423,
                    RECORD,
                    WHITE,
                );
            }
        }
        self.front([0., 0.07, z + 0.024], badge, badge * 0.258, 12., WHITE);
    }
    // The camera stays at the centre of the sphere. Give the photographed
    // console a rectilinear centre so the feet stay on its tabletop at any
    // zoom. Interpolate the remaining field all the way around to the sofa.
    fn surround(&mut self, id: usize) {
        use std::f32::consts::{FRAC_PI_2, PI};
        let cinema = id == 4;
        let eye = if cinema {
            [0., 1.54, 0.48]
        } else {
            [0., 1.278, 0.13]
        };
        let (fx, fy, horizon) = [
            (0.168, 0.35, 0.456),
            (0.188, 0.385, 0.476),
            (0.19, 0.35, 0.459),
            (0.208, 0.38, 0.464),
            (0.101, 0.201, 0.513),
            (0.238, 0.476, 0.42),
        ][id];
        let lounge = (id == 5).then(super::lounge::Room::new);
        let vertex = |i: usize, j: usize| {
            let yaw = (i as f32 / 112. - 0.5) * 2. * PI;
            let lat = (j as f32 / 56. - 0.5) * PI;
            let (sy, cy) = yaw.sin_cos();
            let (sl, cl) = lat.sin_cos();
            let d = [sy * cl, -sl, -cy * cl];
            if let Some(ref room) = lounge {
                let (p, n, r) = room.surface(d);
                return (
                    p,
                    n,
                    super::lounge::project(yaw, lat),
                    0x010101 * ((r * 255.).round() as u32),
                );
            }
            let edge = if cinema { 0.71f32 } else { 0.61 };
            let width = fx * edge.tan();
            let u = if yaw.abs() < edge {
                fx * yaw.tan()
            } else {
                yaw.signum() * (width + (0.5 - width) * (yaw.abs() - edge) / (PI - edge))
            };
            let h = if lat < 0. { horizon } else { 1. - horizon };
            let rect = fy / cy.max(edge.cos());
            let slope = rect + (0.32 - rect) * ((yaw.abs() - edge) / 0.72).clamp(0., 1.);
            let line = 0.54f32;
            let v = if lat.abs() < line {
                slope * lat.tan()
            } else {
                let inner = slope * line.tan();
                lat.signum() * (inner + (h - inner) * (lat.abs() - line) / (FRAC_PI_2 - line))
            };
            (
                at(eye, scale(d, 6.)),
                [0., 0., 1.],
                [0.5 + u, horizon + v],
                WHITE,
            )
        };
        // A rectangular grid shares 6,441 vertices between 12,544
        // triangles, including the expensive screen-light samples.
        for j in 0..=56 {
            for i in 0..=112 {
                let (p, n, uv, color) = vertex(i, j);
                self.point(p, n, uv, 52., color);
                if j > 0 && i > 0 {
                    let k = (j * 113 + i) as u16;
                    for index in [k - 114, k - 113, k, k - 114, k, k - 1] {
                        self.indices.extend_from_slice(&index.to_le_bytes());
                    }
                }
            }
        }
    }
    // The outdoor panorama occupies a separate arc well behind the room.
    // Only the panes cut through to it. The wall and furniture depth-test
    // in front of it, including when the viewer looks back past the sofa.
    fn waterfront(&mut self) {
        use std::f32::consts::PI;
        for j in 0..88 {
            let corner = |i: i32, v: f32| {
                let angle = (i as f32 / 88. - 0.5) * 2. * PI;
                let (s, c) = angle.sin_cos();
                let pos = [s * 8., 1.278 + 8. * (0.506 - v) / 0.702, 0.13 - c * 8.];
                // Place the texture seam on an opaque pier between windows.
                let u = if j < 23 {
                    0.5 + (angle + PI) * 0.314
                } else if j < 44 {
                    0.334 + (angle + 1.26) * 0.351
                } else {
                    0.5 + (angle - PI) * 0.314
                };
                (pos, [u, v])
            };
            let a = corner(j, -0.09);
            let b = corner(j + 1, -0.09);
            let c = corner(j + 1, 1.15);
            let d = corner(j, 1.15);
            for (pos, uv) in [a, b, c, a, c, d] {
                let index = self.count() as u16;
                self.indices.extend_from_slice(&index.to_le_bytes());
                self.point(pos, [0., 0., 1.], uv, 53., WHITE);
            }
        }
    }
    fn oled(&mut self, ratio: f32) {
        let h = (1.67 / ratio).min(0.97);
        let w = ratio * h;
        self.block(
            [0., 0.556, 0.],
            [w + 0.024, h + 0.024, 0.032],
            METAL,
            0x292932,
        );
        self.front([0., 0.556, 0.017], w + 0.013, h + 0.013, SOLID, 0x040506);
        self.plane = [0., 0.556, 0.018, w, h];
        self.front([0., 0.556, 0.018], w, h, SCREEN, WHITE);
        self.front(
            [0., 0.556 - h * 0.5 - 0.006, 0.019],
            0.042,
            0.010,
            12.,
            WHITE,
        );
        self.front([0., 0.56, -0.017], -0.235, 0.14, 14., WHITE);
    }
    pub fn build(
        kit: &Kit,
        kind: usize,
        screen: bool,
        ratio: f32,
        record: bool,
        model: &[u8],
        surround: Option<usize>,
    ) -> Self {
        let mut mesh = Self::default();
        let era = era(screen, kind);
        if let Some(id) = surround {
            mesh.surround(id);
            if id == 5 {
                mesh.waterfront();
            }
            mesh.split = mesh.count();
            if screen && kind == 2 {
                mesh.projection(ratio);
            } else if screen && kind == 10 {
                mesh.oled(ratio);
            } else if !screen || kind != 0 || mesh.vintage(model, ratio).is_none() {
                mesh.cabinet(kind, screen, ratio, record);
            }
        } else if screen && kind == 2 {
            mesh.auditorium(ratio);
        } else {
            mesh.architecture(kit, era);
            if let Some(i) = kind.checked_sub(6).filter(|i| *i < 4) {
                // A rear inset with actual projecting trim. The original
                // framed moonprint remains in front of this wall.
                mesh.front([0., 1.60, -2.485], 5.97, 3.19, 48. + i as f32, WHITE);
                for side in [-1., 1.] {
                    if i >= 2 {
                        for k in 0..5 {
                            let x = side * (1.46 + 0.29 * k as f32);
                            mesh.block([x, 1.57, -2.36], [0.074, 2.92, 0.11], METAL, 0x192331);
                            mesh.block(
                                [x, 1.57, -2.30],
                                [0.012, 2.73, 0.012],
                                39.,
                                if i == 2 { 0xff8348 } else { 0x3bdfed },
                            );
                        }
                        for k in 0..6 {
                            let z = -2.28 + 0.88 * k as f32;
                            mesh.block([0., 3.088, z], [5.94, 0.059, 0.098], METAL, 0x243248);
                            mesh.block(
                                [0., 3.05, z],
                                [5.64, 0.014, 0.025],
                                39.,
                                if i == 2 { 0xff902c } else { 0x72a1f3 },
                            );
                        }
                    } else {
                        for k in 0..3 {
                            mesh.block(
                                [side * 1.94, 0.48 + 0.963 * k as f32, -2.405],
                                [1.55, 0.034, 0.18],
                                WOOD,
                                0x763617,
                            );
                        }
                    }
                }
            }
            mesh.split = mesh.count();
            if screen && kind == 10 {
                mesh.oled(ratio);
            } else if !screen || kind != 0 || mesh.vintage(model, ratio).is_none() {
                mesh.cabinet(kind, screen, ratio, record);
            }
        }
        mesh.actor = mesh.count();
        mesh.listener();
        mesh
    }
    // Shared low-poly geometry, instanced once for each remote listener.
    fn listener(&mut self) {
        let mut form = |center: V, r: V, m: f32, c: u32| {
            for j in 0..9 {
                for i in 0..14 {
                    for (dx, dy) in [(0, 0), (0, 1), (1, 0), (1, 0), (0, 1), (1, 1)] {
                        let u = (i + dx) as f32 / 14.;
                        let v = (j + dy) as f32 / 9.;
                        let (s, b) = (std::f32::consts::TAU * u).sin_cos();
                        let (z, w) = (std::f32::consts::PI * (v - 0.5)).sin_cos();
                        let n = [s * w, z, b * w];
                        let d = std::array::from_fn(|a| r[a] * n[a]);
                        self.point(at(center, d), n, [u, v], m, c);
                    }
                }
            }
        };
        form([0., 1.28, 0.], [0.116, 0.152, 0.129], 22., 0x282733);
        form([0., 1.29, -0.072], [0.115, 0.066, 0.082], 35., WHITE);
        form([0., 0.92, 0.], [0.207, 0.299, 0.14], 35., WHITE);
        for k in [-1., 1.] {
            form([k * 0.126, 1.292, 0.], [0.039, 0.076, 0.062], 35., WHITE);
            form([k * 0.201, 0.876, 0.], [0.054, 0.241, 0.066], 22., 0x42404c);
            form([k * 0.086, 0.401, 0.], [0.082, 0.39, 0.089], 22., 0x252839);
            form(
                [k * 0.088, 0.064, -0.025],
                [0.081, 0.054, 0.124],
                22.,
                0x26232b,
            );
        }
    }
}
