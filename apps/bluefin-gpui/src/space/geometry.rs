//! Metres, Y up, viewer looking down -Z. Static room and moving cabinet
//! are separate batches, sharing the atlas and the same depth buffer.
#[path = "interiors.rs"]
mod interiors;
type V = [f32; 3];
pub const STRIDE: usize = 52;
const WHITE: u32 = 0xffffff;
const SOLID: f32 = 16.;
const WOOD: f32 = 17.;

const SCREEN: f32 = 20.;
const ALBUM: f32 = 21.;
const METAL: f32 = 22.;

const GRILLE: f32 = 24.;

const TUBE: f32 = 26.;
const SCALE: f32 = 27.;

const PLASTIC: f32 = 29.;
const HERITAGE: f32 = 30.;
const RECORD: f32 = 31.;

const METER: f32 = 33.;
const PRINT: f32 = 34.;

#[derive(Default)]
pub struct Mesh {
    pub data: Vec<u8>,
    // Only the room batch reuses vertices. Other batches are lists.
    pub indices: Vec<u8>,
    apartment_lighting: bool,
    // Local foot centres, half-width and half-depth for contact shadows.
    pub feet: [f32; 4],
    pub plane: [f32; 5],
    // Rear strip in cabinet coordinates (centre height, depth, width,
    // height). A zero width selects the original den's calibrated collar.
    pub strip: [f32; 4],
    pub split: i32,
    pub actor: i32,
}

pub struct Kit<'a> {
    forms: interiors::Forms<'a>,
    pub texture: &'a [u8],
    pub hardware: &'a [u8],
    pub weave: &'a [u8],
    pub irradiance: &'a [u8],
    pub transfer: &'a [u8],
    pub timber: &'a [u8],
    pub lights: [&'a [u8]; 6],
}
impl<'a> Kit<'a> {
    pub fn read(data: &'a [u8]) -> Option<Self> {
        let (_, texture, timber, hardware, transfer, irradiance, weave, forms, lights) =
            crate::cabinets::room_pack(data)?;
        Some(Self {
            forms: interiors::Forms::read(forms)?,
            texture,
            weave,
            hardware,
            irradiance,
            transfer,
            timber,
            lights,
        })
    }
}
pub fn seat(id: usize) -> [f32; 3] {
    match id {
        4 => [0., 1.54, 0.48],
        5 => super::lounge::SEAT,
        _ => [0., 1.211, 0.714],
    }
}
// IANA tzdb 2026c zone.tab (public domain) and links, rounded to 0.1°.
// These are representative cities, never the viewer's precise coordinates.
pub fn zone(name: &str) -> Option<[f32; 2]> {
    include_str!("../../assets/zone-centres.tsv")
        .lines()
        .find_map(|row| {
            let (key, rest) = row.split_once('\t')?;
            if key != name {
                return None;
            }
            let (lat, lon) = rest.split_once('\t')?;
            Some([lat.parse().ok()?, lon.parse().ok()?])
        })
}

// NOAA's fractional-year approximation, evaluated only once per minute.
// Output: daylight, low-sun warmth, blue twilight, eastward component.
pub fn sun(
    ordinal: u32,
    year_days: u32,
    minutes: i32,
    offset: i32,
    site: Option<[f32; 2]>,
) -> [f32; 4] {
    use std::f32::consts::{PI, TAU};
    let local = minutes as f32;
    let (elevation, east) = if let Some([lat, lon]) = site {
        let g = TAU / year_days as f32 * (ordinal as f32 - 1.5 + local / 1440.);
        let (s, c) = g.sin_cos();
        let (s2, c2) = (2. * g).sin_cos();
        let (s3, c3) = (3. * g).sin_cos();
        let eq = 229.18 * (0.000075 + 0.001868 * c - 0.032077 * s - 0.014615 * c2 - 0.040849 * s2);
        let decl = 0.006918 - 0.399912 * c + 0.070257 * s - 0.006758 * c2 + 0.000907 * s2
            - 0.002697 * c3
            + 0.00148 * s3;
        let angle = (local + eq + 4. * lon - offset as f32) * PI / 720. - PI;
        let (sl, cl) = lat.to_radians().sin_cos();
        let (sd, cd) = decl.sin_cos();
        (sl * sd + cl * cd * angle.cos(), -cd * angle.sin())
    } else {
        // A privacy-restricted browser may supply only the wall clock.
        let angle = local * PI / 720. - PI;
        (0.77 * angle.cos(), -angle.sin())
    };
    let altitude = elevation.clamp(-1., 1.).asin().to_degrees();
    let ramp = |lo: f32, hi: f32| {
        let t = ((altitude - lo) / (hi - lo)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let day = 0.27 * ramp(-8., 4.) + 0.73 * ramp(-1., 39.);
    let warm = ramp(-5., 2.) * (1. - ramp(4., 18.));
    let blue = ramp(-14., -6.) * (1. - ramp(-5., 1.));
    [day, warm, blue, east]
}

pub fn era(screen: bool, kind: usize) -> usize {
    if screen {
        [0, 3, 4, 3, 2, 1, 0, 1, 2, 3, 3][kind]
    } else {
        [0, 1, 2, 2, 0, 2, 0, 1, 2, 3][kind]
    }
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
        // Room surfaces use the colour slot for baked-light UV and finish.
        // Derive it once from the static geometry. Cropping or reusing a
        // patch of upholstery must never duplicate the light falling on it.
        let [mut r, mut g, b] = tint(color);
        if material == TUBE {
            // Trace from the phosphor back to the virtual deflection centre.
            // Use the depth of this vertex, including the asymmetric roll-off
            // at the edge of the scanned glass. Calibrate at the active rim.
            // The ordinary UV is retained for the uncorrected image toggle.
            let height = self.plane[4].min(self.plane[3]);
            let throw = 1.21 * height;
            let sag = (self.plane[2] - p[2]).clamp(0., 0.12 * height);
            let gain = (throw - 0.077 * height) / (throw - sag);
            [r, g] = uv.map(|v| (v - 0.5) * gain + 0.5);
        }
        if self.apartment_lighting && material == 52. {
            let [x, y, z] = at(p, scale(super::lounge::SEAT, -1.));
            [r, g] = super::lounge::project(x.atan2(-z), (-y).atan2(x.hypot(z)));
        }
        for f in [
            p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1], material, r, g, b,
        ] {
            self.data.extend_from_slice(&f.to_le_bytes());
        }
        self.data.extend_from_slice(&[0; 4]);
    }
    pub fn count(&self) -> i32 {
        (self.data.len() / STRIDE) as i32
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
    fn projection(&mut self, ratio: f32) {
        let width = (2.20 * ratio).min(4.4);
        // The shared media batch uses a local origin at the counter pivot.
        self.plane = [0., 0.818, -0.72, width, width / ratio];
        // Recessed strip in the 7 mm reveal between cloth and masking.
        self.strip = [0.818, -0.722, width, width / ratio];
        self.front([0., 0.818, -0.72], width, width / ratio, SCREEN, WHITE);
    }

    fn vintage(&mut self, model: &[u8], ratio: f32) -> Option<()> {
        let len = u32::from_le_bytes(model.get(4..8)?.try_into().ok()?) as usize;
        let (dw, dh) = crate::room::extension(ratio);
        let unit = (1.37 / (0.61 + dw)).min(0.91 / (0.467 + dh));
        self.plane = [
            -0.065402 * unit,
            (0.030781 + crate::room::FOOT + dh * 0.5) * unit,
            0.1924 * unit,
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
            let mut n = [normal(v, 12), normal(v, 14), -normal(v, 13)];
            if glass {
                n[0] *= 0.36 / (0.36 + dw);
                n[1] *= 0.27 / (0.27 + dh);
            }
            self.point(p, n, uv, if glass { TUBE } else { HERITAGE }, WHITE);
        }
        Some(())
    }

    fn faceplate(&mut self, tube: bool) {
        let [x, y, z, w, h] = self.plane;
        if !tube {
            self.front([x, y, z], w, h, SCREEN, WHITE);
            return;
        }
        // A pressed faceplate returns to the casting on all four sides.
        // Derivatives of the same surface supply the optical normals.
        let depth = w.min(h) * 0.077;
        self.plane[2] = z + depth;
        for row in 0..18 {
            for col in 0..24 {
                for (i, j) in [(0, 0), (0, 1), (1, 0), (1, 0), (0, 1), (1, 1)] {
                    let u = (col + i) as f32 / 24.;
                    let v = (row + j) as f32 / 18.;
                    let a = 2. * u - 1.;
                    let b = 1. - 2. * v;
                    let ax = 1. - a * a;
                    let ay = 1. - b * b;
                    let point = [x + w * a * 0.5, y + h * b * 0.5, z + depth * ax * ay];
                    let n = [4. * depth * a * ay / w, 4. * depth * b * ax / h, 1.];
                    self.point(point, n, [u, v], TUBE, 0);
                }
            }
        }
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
        if screen {
            self.strip = [y, -z - 0.009, width * 0.92, height * 0.85];
        }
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
                self.faceplate(i < 3);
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
            self.faceplate(kind == 5);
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
        self.strip = [0.556, -0.020, w - 0.032, h - 0.032];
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
        id: usize,
    ) -> Option<Self> {
        let mut mesh = Self {
            apartment_lighting: id == 5,
            ..Self::default()
        };
        mesh.interior(id, &kit.forms);
        // Only inflate the selected room. Bound expansion by the actual
        // number of vertices, never by a number supplied by the download.
        let target = mesh.count() as usize * 4;
        let light =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(kit.lights.get(id)?, target)
                .ok()?;
        if light.len() != target {
            return None;
        }
        for (v, s) in mesh
            .data
            .chunks_exact_mut(STRIDE)
            .zip(light.chunks_exact(4))
        {
            v[48..].copy_from_slice(s);
        }
        mesh.split = mesh.count();
        if screen && kind == 2 {
            mesh.projection(ratio);
        } else if screen && kind == 10 {
            mesh.oled(ratio);
        } else if !screen || kind != 0 || mesh.vintage(model, ratio).is_none() {
            mesh.cabinet(kind, screen, ratio, record);
        }
        mesh.actor = mesh.count();
        mesh.listener();
        Some(mesh)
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
