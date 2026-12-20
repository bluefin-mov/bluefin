//! Metres, Y up, viewer looking down -Z. Static room and moving cabinet
//! are separate batches, sharing the atlas and the same depth buffer.
#[path = "detail.rs"]
mod detail;
#[path = "interiors.rs"]
mod interiors;
#[path = "marine.rs"]
pub mod marine;
#[path = "sky.rs"]
pub mod sky;
#[path = "tube.rs"]
mod tube;
pub use tube::cabinet_z;
#[path = "wick.rs"]
pub mod wick;
type V = [f32; 3];
pub const STRIDE: usize = 64;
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
    chair: Option<(V, f32, V)>,
    pub data: Vec<u8>,
    // Only the room batch reuses vertices. Other batches are lists.
    pub indices: Vec<u8>,
    pub receivers: usize,
    // Detailed rooms use 32-bit indices followed by a reduced reflection batch.
    pub mirror_start: u32,
    detail: Option<detail::Detail>,
    // Local foot centres, half-width and half-depth for contact shadows.
    pub feet: [f32; 4],
    pub plane: [f32; 5],
    // Six samples of the actual phosphor mesh. Consecutive vec4s hold
    // a point in cabinet space and its outward normal, in picture order.
    pub phosphor: [[f32; 4]; 12],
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
    pub timber: &'a [u8],
    pub bay: Option<&'a [u8]>,
    pub lights: [&'a [u8]; 6],
}
impl<'a> Kit<'a> {
    pub fn read(data: &'a [u8]) -> Option<Self> {
        let (_, texture, timber, hardware, irradiance, weave, forms, lights) =
            crate::cabinets::room_pack(data)?;
        Some(Self {
            forms: interiors::Forms::read(forms)?,
            bay: None,
            texture,
            weave,
            hardware,
            irradiance,
            timber,
            lights,
        })
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub enum PictureFit {
    #[default]
    Original,
    Zoom,
    Stretch,
}
impl PictureFit {
    pub fn next(self) -> Self {
        match self {
            Self::Original => Self::Zoom,
            Self::Zoom => Self::Stretch,
            Self::Stretch => Self::Original,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Zoom => "Zoom to fill",
            Self::Stretch => "Stretch to fit",
        }
    }
    // Inverse UV transform. Coordinates outside the active raster are
    // unexcited phosphor. The same transform drives video light sampling.
    pub fn scale(self, width: u32, height: u32) -> [f32; 2] {
        if width == 0 || height == 0 {
            return [1.; 2];
        }
        let ratio = width as f32 * 0.75 / height as f32;
        match self {
            Self::Original => [(1. / ratio).max(1.), ratio.max(1.)],
            Self::Zoom => [(1. / ratio).min(1.), ratio.min(1.)],
            Self::Stretch => [1.; 2],
        }
    }
}
pub fn seat(id: usize) -> [f32; 3] {
    match id {
        0 => [0., 1.38, 1.3],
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
// The first four components describe sky illumination. The second
// vector points at the sun in the room's right-handed east/up/south axes.
pub fn sun(
    ordinal: u32,
    year_days: u32,
    minutes: i32,
    offset: i32,
    site: Option<[f32; 2]>,
) -> [f32; 8] {
    use std::f32::consts::{PI, TAU};
    let local = minutes as f32;
    let (elevation, east, north) = if let Some([lat, lon]) = site {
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
        (
            sl * sd + cl * cd * angle.cos(),
            -cd * angle.sin(),
            cl * sd - sl * cd * angle.cos(),
        )
    } else {
        // A privacy-restricted browser may supply only the wall clock.
        let angle = local * PI / 720. - PI;
        (
            0.77 * angle.cos(),
            -angle.sin(),
            -(1.0_f32 - 0.77 * 0.77).sqrt() * angle.cos(),
        )
    };
    let mut sky = illumination(elevation, east, north);
    sky[6] = -sky[6];
    sky[7] = 0.00465;
    sky
}
fn illumination(elevation: f32, east: f32, north: f32) -> [f32; 8] {
    let altitude = elevation.clamp(-1., 1.).asin().to_degrees();
    let ramp = |lo: f32, hi: f32| {
        let t = ((altitude - lo) / (hi - lo)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let day = 0.27 * ramp(-8., 4.) + 0.73 * ramp(-1., 39.);
    let warm = ramp(-5., 2.) * (1. - ramp(4., 18.));
    let blue = ramp(-14., -6.) * (1. - ramp(-5., 1.));
    [day, warm, blue, east, east, elevation, north, 0.]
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
impl Mesh {
    fn point(&mut self, p: V, n: V, uv: [f32; 2], material: f32, color: u32) {
        let (p, n) = self.seated_furniture(p, n);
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
            // Match the six video sampling cells to the curved faceplate once
            // at mesh construction, including the offset on the vintage set.
            let col = ((uv[0] * 3.) as usize).min(2);
            let row = ((uv[1] * 2.) as usize).min(1);
            let a = 2 * (row * 3 + col);
            let delta =
                (uv[0] * 3. - col as f32 - 0.5).powi(2) + (uv[1] * 2. - row as f32 - 0.5).powi(2);
            if n[2] > 0. && 1. - delta > self.phosphor[a][3] {
                // The picture is traced from the outside. The emitter
                // lies on the inside of the same curved glass, one local
                // faceplate thickness behind this exact mesh sample.
                let m = scale(n, 1. / n[0].hypot(n[1]).hypot(n[2]).max(1e-6));
                let inner = at(p, scale(m, -tube::DEPTH * self.plane[3].min(self.plane[4])));
                self.phosphor[a] = [inner[0], inner[1], inner[2], 1. - delta];
                self.phosphor[a + 1] = [m[0], m[1], m[2], self.plane[3] * self.plane[4] / 6.];
            }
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
        for f in [
            p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1], material, r, g, b,
        ] {
            self.data.extend_from_slice(&f.to_le_bytes());
        }
        self.data.extend_from_slice(&[0; 16]);
    }
    // The city has no indoor light bake. Use the same vertex channels
    // for the sine of the obstructed elevation at eight compass bearings.
    // A facade's upper floors clear the surrounding roofs before its base.
    fn skyline_exposure(&mut self, start: i32, roof: f32, profile: &[u8]) {
        for vertex in self.data[start as usize * STRIDE..].chunks_exact_mut(STRIDE) {
            let height = (f32::from_le_bytes(vertex[4..8].try_into().unwrap()) - 0.82) / 0.0076;
            let mut total = 0.;
            for (slot, neighbour) in vertex[48..56].iter_mut().zip(profile[2..].chunks_exact(2)) {
                let dy = (2. * f32::from(neighbour[0]) - height).max(0.);
                let range = 4. * f32::from(neighbour[1]).max(1.);
                let horizon = dy / (dy * dy + range * range).sqrt();
                total += horizon;
                *slot = (horizon * 255.).round() as u8;
            }
            vertex[56] = (total * (255. / 8.)).round() as u8;
            vertex[57] = (roof * 0.5).round() as u8;
        }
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
        // One aperture drives the masking, projection, decoder and beam.
        let width = (2.28 * ratio).min(4.50);
        let height = width / ratio;
        let cy = 1.79 - 0.722;
        self.plane = [0., cy, -0.72, width, height];
        self.strip = [cy, -0.734, width, height];
        self.front([0., cy, -0.72], width, height, SCREEN, WHITE);
        for side in [-1., 1.] {
            let edge = cy + side * height * 0.5;
            let extent = 1.55 - height * 0.5;
            self.front(
                [0., edge + side * extent * 0.5, -0.722],
                6.68,
                extent,
                55.,
                WHITE,
            );
            // Each traveller keeps the same number of pleats. Its leading
            // edge moves on the track and gathers the surplus into the wing.
            for j in 0..144 {
                for row in 0..10 {
                    for (du, dv) in [(0., 0.), (1., 0.), (1., 1.), (0., 0.), (1., 1.), (0., 1.)] {
                        let u = (j as f32 + du) / 144.;
                        let v = (row as f32 + dv) / 10.;
                        let phi = u * 10. * std::f32::consts::TAU
                            + u * (0.41 * (u * 28. + v * 2.4).sin()
                                + 0.52 * (u * 22. - v * 1.8).cos());
                        let (sn, cs) = phi.sin_cos();
                        let hang = (0.010 * sn + 0.007 * (phi * 0.31).sin()) * v.powi(3);
                        let crown = 0.047 + 0.005 * (u * 31. + v * 3.).cos();
                        self.point(
                            [
                                side * (0.0001 + 3.333 * u),
                                2.969 - v * 3.39 + hang,
                                -0.651 - crown * cs,
                            ],
                            [-side * sn, (sn * 0.04) * v, 1.],
                            [u, v],
                            54.,
                            WHITE,
                        );
                    }
                }
            }
        }
    }

    fn vintage(&mut self, model: &[u8]) -> Option<()> {
        let len = u32::from_le_bytes(model.get(4..8)?.try_into().ok()?) as usize;
        let unit = tube::UNIT;
        self.plane = [
            -0.065402 * unit,
            (0.030781 + crate::room::FOOT) * unit,
            0.1924 * unit,
            0.36 * unit,
            0.27 * unit,
        ];
        self.feet = [0.240, -0.036, 0.032, 0.148].map(|n| n * unit);
        for v in model.get(8..8 + len)?.chunks_exact(16) {
            let (p, n, uv, glass) = tube::vertex(v, 0., 0., unit, crate::room::FOOT);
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

    // Physical frames share the exact screen aperture, including after a
    // rendition switch. Rail widths, dials and grille spacing are in metres.
    fn fascia(&mut self, kind: usize, [width, height, depth]: V) {
        let deluxe = kind >= 6;
        let crt = matches!(kind, 0 | 5..=8);
        let (w, h, offset) = if deluxe {
            (width - 0.164, height - 0.34, 0.077)
        } else {
            (width - 0.08, height - 0.11, 0.015)
        };
        let y = height * 0.5 + 0.035 + offset;
        let z = depth * 0.5;
        let trim = match kind {
            4 | 8 => 0xb3b5b3,
            5 | 7 => 0xc2985e,
            6 => 0x928576,
            9 => 0x958066,
            _ => 0x454953,
        };
        self.plane = [0., y, z + 0.013, w, h];
        self.faceplate(crt);
        // Stepped brass or anodized rails enclose the black glazing gasket.
        for (edge, thick, d, material, colour) in [
            (0., 0.012, 0.012, PLASTIC, 0x0b0d12),
            (0.012, if crt { 0.009 } else { 0.003 }, 0.016, METAL, trim),
        ] {
            for k in [-1., 1.] {
                let gap = edge + thick * 0.5;
                self.block(
                    [k * (w * 0.5 + gap), y, z + d * 0.5],
                    [thick, h + edge * 2., d],
                    material,
                    colour,
                );
                self.block(
                    [0., y + k * (h * 0.5 + gap), z + d * 0.5],
                    [w + (edge + thick) * 2., thick, d],
                    material,
                    colour,
                );
            }
        }
        let badge_y = if deluxe { 0.078 } else { 0.063 };
        if matches!(kind, 6..=8) {
            let veneer = match kind {
                6 => 0x59321d,
                7 => 0x472313,
                _ => 0xd94a20,
            };
            let material = if kind == 8 { PLASTIC } else { WOOD };
            self.block(
                [0., 0.156, z + 0.008],
                [width - 0.034, 0.193, 0.016],
                material,
                veneer,
            );
            let grille = w * 0.63;
            self.block(
                [0., 0.174, z + 0.018],
                [grille, 0.101, 0.01],
                GRILLE,
                0x32281f,
            );
            let count = (grille / 0.024) as usize;
            for i in 0..count {
                let x = grille * ((i as f32 + 0.5) / count as f32 - 0.5);
                self.block(
                    [x, 0.174, z + 0.026],
                    [0.008, 0.103, 0.012],
                    if kind == 7 { WOOD } else { METAL },
                    trim,
                );
            }
            for side in [-1., 1.] {
                let x = side * width * 0.401;
                for (r, d, col) in [
                    (0.067, 0.017, 0x201b17),
                    (0.055, 0.024, trim),
                    (0.043, 0.046, 0x32302b),
                    (0.038, 0.048, trim),
                ] {
                    self.dial([x, 0.166, z + 0.016], r, d, col);
                }
                self.block(
                    [x, 0.189, z + 0.065],
                    [0.004, 0.018, 0.002],
                    SOLID,
                    0x181616,
                );
                if kind == 7 {
                    for j in 0..4 {
                        self.block(
                            [side * (w * 0.5 + 0.031 + 0.012 * j as f32), y, z + 0.004],
                            [0.006, h + 0.115, 0.018],
                            WOOD,
                            0x99522a,
                        );
                    }
                }
            }
            if kind == 8 {
                self.block(
                    [0., height + 0.085, 0.],
                    [width * 0.45, 0.019, 0.04],
                    PLASTIC,
                    0x261d1d,
                );
                for s in [-1., 1.] {
                    self.block(
                        [s * width * 0.214, height + 0.058, 0.],
                        [0.018, 0.056, 0.042],
                        METAL,
                        trim,
                    );
                }
            }
        } else if kind == 9 {
            // Full-width fabric soundbar with vertical grille ribs and
            // inset end caps on the late-model hi-fi console.
            self.block(
                [0., 0.175, z + 0.014],
                [width - 0.05, 0.133, 0.03],
                GRILLE,
                0x262831,
            );
            for k in [-1., 1.] {
                self.block(
                    [k * (width * 0.5 - 0.049), 0.175, z + 0.033],
                    [0.048, 0.133, 0.009],
                    METAL,
                    trim,
                );
                self.block(
                    [k * (width * 0.5 - 0.025), y, z + 0.008],
                    [0.026, h + 0.136, 0.02],
                    METAL,
                    trim,
                );
            }
        } else {
            for k in [-1., 1.] {
                if kind == 5 {
                    self.dial([k * width * 0.427, 0.061, z], 0.021, 0.021, trim);
                }
                if matches!(kind, 3 | 5) {
                    self.block(
                        [k * width * 0.246, 0.062, z + 0.006],
                        [width * 0.294, 0.033, 0.013],
                        GRILLE,
                        0x17181a,
                    );
                }
                if kind == 4 {
                    self.block(
                        [k * (width * 0.5 - 0.012), y, z + 0.008],
                        [0.018, h + 0.056, 0.019],
                        METAL,
                        trim,
                    );
                }
                if !crt {
                    self.block(
                        [k * width * 0.348, 0.008, 0.],
                        [0.138, 0.016, 0.213],
                        METAL,
                        trim,
                    );
                }
            }
            if kind == 4 {
                self.block(
                    [0., 0.062, z + 0.004],
                    [width, 0.054, 0.01],
                    METAL,
                    0x939599,
                );
            }
        }
        let badge = 0.098_f32.min(width * 0.22);
        self.front([0., badge_y, z + 0.019], badge, badge * 0.258, 12., WHITE);
        self.front([0.069, badge_y, z + 0.019], 0.006, 0.006, 39., 0xff9251);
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
        let finish = match (screen, edition, kind) {
            (true, Some(2), _) => PLASTIC,
            (true, Some(3), _) | (true, None, 1 | 3 | 4) => METAL,
            _ => WOOD,
        };
        self.block([0., y, 0.], [width, height, depth], finish, shell);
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
        if screen {
            self.fascia(edition.map_or(kind, |i| i + 6), [width, height, depth]);
            return;
        }
        if let Some(i) = edition {
            let mat = 44. + i as f32;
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
            return;
        }
        let badge = 0.110;
        {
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
        // Fixed diffuser on the console top (y=.661) at the wall reveal.
        // Keep the light outside the baked mesh and independent of panel size.
        self.block(
            [0., 0.666 - 0.722, -1.669 + 1.59],
            [2.17, 0.010, 0.015],
            56.,
            WHITE,
        );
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
        let mut mesh = Self::default();
        if id == 0 {
            mesh.detail = Some(detail::Detail::default());
        }
        mesh.interior(id, &kit.forms);
        // Only inflate the selected room. Bound expansion by the actual
        // number of vertices, never by a number supplied by the download.
        if mesh.detail.is_none() {
            mesh.receivers = mesh.count() as usize;
        }
        let count = mesh.receivers;
        let target = count * 6 + 64 * 10;
        let light =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(kit.lights.get(id)?, target)
                .ok()?;
        if light.len() != target {
            return None;
        }
        // Expand one byte per receiver into six angular weights and
        // a direct fraction and RGB path reflectance. Candle light is independent.
        let (gains, directional) = light.split_at(count * 5);
        let (table, labels) = directional.split_at(64 * 10);
        let mut lights = vec![[0u8; 16]; count];
        for (i, (v, &label)) in lights.iter_mut().zip(labels).enumerate() {
            let index = usize::from(label) * 10;
            for channel in 0..4 {
                v[channel] = gains[channel * count + i];
            }
            v[11] = gains[4 * count + i];
            let profile = table.get(index..index + 10)?;
            v[4..11].copy_from_slice(&profile[..7]);
            v[12..15].copy_from_slice(&profile[7..]);
        }
        mesh.light_mesh(&lights)?;
        if matches!(id, 2 | 5) {
            // Widen the compact interior once. No second pass is needed
            // for these rooms, so the reflection range is empty.
            mesh.indices = mesh
                .indices
                .chunks_exact(2)
                .flat_map(|p| [p[0], p[1], 0, 0])
                .collect();
            mesh.waterfront(id, kit.bay)?;
            mesh.mirror_start = (mesh.indices.len() / 4) as u32;
        }
        mesh.split = mesh.count();
        if screen && kind == 2 {
            mesh.projection(ratio);
        } else if screen && kind == 10 {
            mesh.oled(ratio);
        } else if !screen || kind != 0 || mesh.vintage(model).is_none() {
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
