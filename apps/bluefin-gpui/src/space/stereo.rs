//! Device coordinates use the TV's origin, but the stereo is fastened to
//! the furniture. Finishes 84+ bypass panel rotation in both vertex shaders.
use super::{Kit, METAL, Mesh, PLASTIC, SCREEN, V, WHITE, at, cabinet_z, scale};

const IMPORT: f32 = 84.;
const BRUSH: f32 = 85.;
const WALNUT: f32 = 86.;
const VU: f32 = 87.;

const DIGITAL: f32 = 89.;
const JACKET: f32 = 90.;
const VOLUME: f32 = 91.;
const SELECTOR: f32 = 92.;
const BLACK: u32 = 0x161617;

#[derive(Clone, Copy)]
pub struct Receiver {
    // Front centre, width and height in world metres.
    pub face: [f32; 5],
    pub deck: bool,
    pub angle: f32,
    pub span: f32,
}
impl Receiver {
    pub fn for_room(id: usize) -> Option<Self> {
        use std::f32::consts::{FRAC_PI_2, PI};
        // Front planes in world space. The Den uses the rear wall return,
        // clear of both the sofa and the dining bay. The apartment hi-fi
        // floats below the centre of the moon canvas on the east wall.
        let (x, top, z, w, h, angle, span) = match id {
            0 => (3.128, 0.784, 2.982, 0.492, 0.124, PI, 1.939),
            1 => (0.349, 0.722, -1.424, 0.427, 0.527, 0., 1.348),
            2 => (2.431, 0.887, 2.146, 0.444, 0.112, PI, 0.939),
            3 => (-2.402, 0.866, 2.146, 0.422, 0.106, PI, 0.978),
            5 => (1.524, 0.895, -0.52, 0.392, 0.098, -FRAC_PI_2, 0.464),
            _ => return None,
        };
        Some(Self {
            face: [x, top + 0.009 + h * 0.5, z, w, h],
            deck: id == 0,
            angle,
            span,
        })
    }

    pub fn pose(&self) -> [f32; 4] {
        let [x, y, z, _, h] = self.face;
        [x, y - h * 0.5 - 0.009, z, self.span]
    }
}

impl Mesh {
    pub(super) fn rear(&mut self, [x, y, z]: V, w: f32, h: f32) {
        let w = (w * 0.62).min(0.82);
        let h = (h * 0.58).min(0.42);
        self.block([x, y, z - 0.006], [w, h, 0.012], PLASTIC, 0x27282a);
        for side in [-1., 1.] {
            for row in [-1., 1.] {
                self.block(
                    [x + side * w * 0.31, y + row * h * 0.311, z - 0.013],
                    [0.009, 0.009, 0.003],
                    METAL,
                    0x101112,
                );
            }
            for j in 0..23 {
                self.block(
                    [
                        x + side * w * (0.07 + 0.016 * j as f32),
                        y + h * 0.407,
                        z - 0.0125,
                    ],
                    [0.008 * w, 0.092 * h, 0.001],
                    PLASTIC,
                    0x090a0b,
                );
            }
        }
        // Use the TUNR plate, with the UV direction reversed on the rear face.
        let label = 0.133_f32.min(w * 0.72).min(h * 1.2);
        self.quad(
            [x, y, z - 0.013],
            [-label, 0., 0.],
            [0., label * 0.446, 0.],
            [0., 0., -1.],
            13.,
            WHITE,
        );
    }

    pub(super) fn display(&mut self, id: usize, ratio: f32) {
        // The loft has a broadcast monitor, the listening room a pedestal panel.
        let (limit, depth, rim, lift, finish, color) = match id {
            2 => (1.212, 0.164, 0.033, 0.078, PLASTIC, 0x303234),
            _ => (1.522, 0.048, 0.012, 0.104, METAL, 0x26272a),
        };
        let r = ratio;
        let h = (limit / r).min(0.808);
        let w = h * r;
        let y = lift + rim + 0.5 * h;
        let z = depth * 0.5;
        let x = 0.;
        let width = w + 2. * rim - 2. * x;
        self.block([0., y, 0.], [width, h + 2. * rim, depth], finish, color);
        self.rear([0., y, -z], width, h);
        self.block(
            [x, y, z + 0.003],
            [w + rim * 1.33, h + rim * 1.33, 0.007],
            METAL,
            0x111214,
        );
        self.block(
            [x, y - rim * 0.21, z + 0.008],
            [w + rim * 0.92, h + rim * 1.34, 0.006],
            PLASTIC,
            0x09090a,
        );
        self.strip = [y, -z - 0.014, width - 0.05, h];
        self.plane = [x, y, z + 0.012, w, h];
        self.front([x, y, z + 0.012], w, h, SCREEN, WHITE);
        if id == 3 {
            self.block([0., lift * 0.5, 0.], [0.19, lift, 0.051], METAL, 0x38393b);
            self.block([0., 0.008, 0.], [0.54, 0.016, 0.27], METAL, 0x38393b);
        } else {
            for sign in [-1., 1.] {
                let edge = sign * width * 0.366;
                self.block(
                    [edge, lift * 0.5, 0.],
                    [0.055, lift, depth.max(0.24) * 0.85],
                    METAL,
                    BLACK,
                );
                if id == 2 {
                    for i in 0..12 {
                        self.block(
                            [sign * (width * 0.5 + 0.002), y, 0.011 * i as f32 - 0.072],
                            [0.006, h * 0.84, 0.004],
                            METAL,
                            BLACK,
                        );
                    }
                }
            }
        }
        self.imprint([x, lift + rim * 0.56, z + 0.011], rim * 2.8, 12., 0x09090a);
    }

    fn component(&mut self, data: &[u8], origin: V, width: f32, mirror: bool) -> Option<()> {
        let buf = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, 256 * 1024).ok()?;
        let count = u16::from_le_bytes(buf.get(..2)?.try_into().ok()?) as usize;
        let (streams, indices) = buf[2..].split_at_checked(13 * count)?;
        if count == 0 || indices.is_empty() || indices.len() % 6 != 0 || indices.len() > 65536 {
            return None;
        }
        let mut points = vec![[0u8; 13]; count];
        for (field, stream) in streams.chunks_exact(count).enumerate() {
            let mut last = 0u8;
            for (point, &delta) in points.iter_mut().zip(stream) {
                last = last.wrapping_add(delta);
                point[field] = last;
            }
        }
        let mut index = 0u16;
        for t in indices.chunks_exact(6) {
            let triangle: [u16; 3] = std::array::from_fn(|k| {
                index = index.wrapping_add(u16::from_le_bytes([t[2 * k], t[2 * k + 1]]));
                index
            });
            for k in if mirror { [0, 2, 1] } else { [0, 1, 2] } {
                let v = points.get(triangle[k] as usize)?;
                let word = |i: usize| u16::from_le_bytes([v[i], v[i + 1]]);
                let mut p = [0, 2, 4].map(|i| word(i) as i16 as f32 / 30000.);
                let mut n = [6, 7, 8].map(|i| v[i] as i8 as f32 / 127.);
                let uv = [9, 11].map(|i| word(i) as f32 / 65535.);
                if mirror {
                    p[0] = -p[0];
                    n[0] = -n[0];
                }
                self.point(at(origin, scale(p, width)), n, uv, IMPORT, WHITE);
            }
        }
        Some(())
    }

    pub(super) fn stereo(
        &mut self,
        kit: &Kit,
        id: usize,
        receiver: Receiver,
        album: bool,
    ) -> Option<()> {
        let [x, y, z, w, h] = receiver.face;
        let modern = id == 5;
        let depth = if modern {
            0.219
        } else if receiver.deck {
            0.385
        } else {
            0.337
        };
        // Use the same rigid transform as the reading chair. It turns both
        // positions and normals, including the imported turntable and cones.
        let centre = [x, y - 0.722, z - cabinet_z(id)];
        self.chair = Some(([0.; 3], receiver.angle, centre));
        let top = -h * 0.5 - 0.009;
        let shelf = receiver.span;
        let pos = |dx, dy, dz| [dx, dy, dz];
        let oak = [0x995d33, 0x6e3922, 0x81563b, 0x58361f, 0, 0x252329][id];
        let brass = 0xb38b53;
        if modern {
            let d = 0.297;
            self.block(
                [0., top - 0.015, 0.041 - d * 0.5],
                [shelf, 0.030, d],
                BRUSH,
                oak,
            );
            for side in [-1., 1.] {
                self.block(
                    [side * shelf * 0.345, top - 0.098, 0.055 - d],
                    [0.038, 0.157, 0.046],
                    BRUSH,
                    BLACK,
                );
                self.block(
                    [side * shelf * 0.345, top - 0.04, 0.049 - d * 0.6],
                    [0.038, 0.02, d * 0.78],
                    BRUSH,
                    BLACK,
                );
            }
        } else {
            let bottom = -y + 0.182;
            let inside = top - bottom;
            // Slab, recessed back, four feet and book-matched cabinet doors.
            for level in [top - 0.019, bottom + 0.019] {
                self.block([0., level, -0.169], [shelf, 0.038, 0.444], WALNUT, oak);
            }
            self.block(
                [0., top - inside * 0.5, -0.375],
                [shelf - 0.023, inside - 0.074, 0.029],
                WALNUT,
                0x4a2a18,
            );
            let opening = if id == 0 { 0.346 } else { 0.208 };
            for side in [-1., 1.] {
                for dz in [-0.315, -0.021] {
                    let dx = side * (shelf * 0.5 - 0.085);
                    self.block(
                        [dx, -y + 0.101, dz],
                        [0.042, 0.162, 0.042],
                        WALNUT,
                        0x4b2b1a,
                    );
                    self.block([dx, -y + 0.012, dz], [0.043, 0.024, 0.043], BRUSH, brass);
                }
                for dx in [shelf * 0.5 - 0.021, opening + 0.012] {
                    self.block(
                        [side * dx, top - inside * 0.5, -0.169],
                        [0.024, inside - 0.076, 0.416],
                        WALNUT,
                        oak,
                    );
                }
                let door = shelf * 0.5 - opening - 0.064;
                let mid = side * (opening + 0.026 + door * 0.5);
                self.block(
                    [mid, top - inside * 0.5, 0.021],
                    [door, inside - 0.085, 0.029],
                    WALNUT,
                    0x704021,
                );
                for i in 0..24 {
                    self.block(
                        [
                            mid + door * ((i as f32 + 0.5) / 24. - 0.5),
                            top - inside * 0.5,
                            0.038,
                        ],
                        [door / 34., inside - 0.10, 0.008],
                        WALNUT,
                        oak,
                    );
                }
                self.block(
                    [mid - side * door * 0.31, top - inside * 0.27, 0.046],
                    [0.013, 0.095, 0.018],
                    BRUSH,
                    brass,
                );
            }
            // A shelf of LPs with individual sleeves and staggered paper spines.
            let row = bottom + 0.038;
            let count = (2. * opening / 0.009) as usize;
            for j in 0..count {
                let hue = [
                    0x593729, 0x835134, 0xc3a574, 0x392825, 0x9d4627, 0x2b3432, 0x9b7550,
                ][(j * 17 + j * j / 3) % 7];
                self.block(
                    [
                        (j as f32 + 0.5) * 0.009 - opening,
                        row + 0.155,
                        -0.155 + (j * 23 % 11) as f32 * 0.002,
                    ],
                    [0.0084, 0.31, 0.313],
                    BRUSH,
                    hue,
                );
            }
            self.block(
                [0., row + 0.324, -0.152],
                [2. * opening, 0.027, 0.39],
                WALNUT,
                oak,
            );
            if album {
                self.block([0., row + 0.157, 0.032], [0.312, 0.312, 0.01], 103., BLACK);
                self.front([0., row + 0.157, 0.038], 0.31, 0.31, JACKET, WHITE);
            }
        }
        // Opposed baffles, not two copies of the same hand. Reflect both
        // geometry and normals and reverse winding on the Den right channel.
        for side in [-1., 1.] {
            if id == 0 {
                let width = 0.314;
                let sx = side * (shelf * 0.5 - width * 0.5 - 0.075);
                self.component(
                    kit.components[0],
                    [sx, top + width * 0.79126, -0.103],
                    width,
                    side < 0.,
                )?;
            } else if !modern {
                self.monitor(side, top, shelf, id == 2);
            }
        }
        if album && modern {
            // The current sleeve rests on the lower shelf, in front of
            // the spines. Leave the moon painting unobstructed.
            self.block([0., -0.346, 0.103], [0.312, 0.312, 0.012], 103., BLACK);
            self.front([0., -0.346, 0.1095], 0.31, 0.31, JACKET, WHITE);
        }
        let rail = if matches!(id, 0 | 1) { WALNUT } else { BRUSH };
        let edge = [0x64351e, 0x4e2416, 0x1d2022, 0x191a1e, 0, 0x27292c][id];
        for sign in [-1., 1.] {
            for d in [0.13, 0.87] {
                self.block(
                    pos(sign * w * 0.409, -h * 0.5 - 0.0045, -depth * d),
                    [0.037, 0.009, 0.035],
                    BRUSH,
                    BLACK,
                );
            }
        }
        self.block(pos(0., 0., -depth * 0.5), [w, h, depth], rail, edge);
        let row = match id {
            0 => 0,
            5 => 1,
            2 => 2,
            _ => 3,
        };
        let (y0, y1, dx, dy, r, display, centre, height) = [
            (1., 317., 0.397, 0.067, 0.068, 0.612, 0.083, 0.46),
            (323., 625., 0.394, 0., 0.077, 0.596, 0., 0.499),
            (632., 937., 0.372, 0.031, 0.061, 0.562, 0.122, 0.352),
            (945., 1252., 0.395, 0.018, 0.07, 0.593, 0.08, 0.381),
        ][row];
        let face = |u: f32, v: f32| [(0.003 + u * 0.994) * 2. / 3., (y0 + (y1 - y0) * v) / 2508.];
        for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]] {
            self.point(
                [(u - 0.5) * w, (0.5 - v) * h, 0.001],
                [0., 0., 1.],
                face(u, v),
                97.,
                WHITE,
            );
        }
        // Align to the blank printing bays above the display aperture. These
        // coordinates are in the actual face plane, before rotating the rack.
        let (cx, cy, span, substrate) = [
            (318., 15., 84., 0xd6d1d0),
            (349., 25., 118., 0x3e3e46),
            (188., 18., 94., 0x46546b),
            (105., 21., 85., 0xc9b199),
        ][row];
        let u = (cx / 768. - 0.003) / 0.994;
        let v = ((row as f32 * 192. + cy) * (2508. / 1536.) - y0) / (y1 - y0);
        self.imprint(
            [(u - 0.5) * w, (0.5 - v) * h, 0.001],
            w * span / 768.,
            104.,
            substrate,
        );
        let mid = centre * h;
        let aperture = height * h;
        let bay = display * w;
        self.block([0., mid, 0.0014], [bay, aperture, 0.0007], BRUSH, 0x090909);
        if modern || id == 2 {
            self.front(
                [0., mid, 0.002],
                bay * 0.96,
                aperture * 0.89,
                DIGITAL,
                WHITE,
            );
        } else {
            self.front([0., mid, 0.002], 0.598 * bay, 0.945 * aperture, VU, WHITE);
            self.block([0., mid, 0.0025], [0.002, aperture, 0.0008], BRUSH, BLACK);
            for side in [-1., 1.] {
                self.front(
                    [side * 0.396 * bay, mid, 0.002],
                    0.18 * bay,
                    aperture * 0.74,
                    if side < 0. { 98. } else { 99. },
                    WHITE,
                );
            }
        }
        for side in [-1., 1.] {
            let kind = if side > 0. { VOLUME } else { SELECTOR };
            let rim = if id == 0 {
                0xc9c3ba
            } else if id == 3 {
                0xe8d4ad
            } else {
                0x252528
            };
            let (cx, cy, radius) = (side * dx * w, dy * h, r * w);
            self.dial([cx, cy, 0.001], radius * 1.025, 0.002, BRUSH, 0x101011);
            self.dial([cx, cy, 0.003], radius, 0.020, kind, rim);
            for i in 0..80 {
                let (sn, cs) = (i as f32 * std::f32::consts::TAU / 80.).sin_cos();
                self.quad(
                    [cx + radius * sn, cy + radius * cs, 0.013],
                    [0.001 * cs, -0.001 * sn, 0.],
                    [0., 0., 0.019],
                    [sn, cs, 0.],
                    BRUSH,
                    rim,
                );
            }
            if modern {
                // The streaming amplifier has an integral stereo soundbar.
                // Separate perforated grilles and recessed transducers.
                let x = side * w * 0.249;
                self.block(
                    [x, top - 0.052, -0.104],
                    [w * 0.497, 0.072, 0.218],
                    BRUSH,
                    0x161719,
                );
                for offset in [-0.047, 0.047] {
                    self.dial(
                        [x + offset, top - 0.052, 0.004],
                        0.03,
                        0.005,
                        BRUSH,
                        0x212326,
                    );
                }
                self.front([x, top - 0.052, 0.010], w * 0.492, 0.065, 100., 0x25262a);
            }
        }
        if id == 2 {
            for side in [-1., 1.] {
                self.block(
                    [side * (w * 0.5 - 0.008), 0., 0.008],
                    [0.006, h * 0.79, 0.015],
                    BRUSH,
                    0x171921,
                );
            }
        }
        if id == 3 {
            // Valve rectifier and two pairs of output valves with a
            // transformer cover behind the glass envelopes.
            self.block(
                [0., h / 2. + 0.052, -0.245],
                [0.384, 0.104, 0.14],
                BRUSH,
                0x353434,
            );
            for j in -2..=2 {
                let x = j as f32 * 0.073;
                self.spool([x, h / 2., -0.082], 0.028, 0.026, BRUSH, 0x22201b);
                self.turned(32, 12, 101., 0x554339, |u, v| {
                    let (sn, cs) = (u * std::f32::consts::TAU).sin_cos();
                    let r = 0.024 * (1. - v.powi(10)).sqrt();
                    [x + r * sn, h / 2. + 0.026 + v * 0.098, -0.082 + r * cs]
                });
            }
        }
        for slot in -15..=15 {
            self.block(
                pos(slot as f32 * 0.009, h * 0.5 + 0.0003, -depth * 0.741),
                [0.004, 0.0006, 0.055],
                BRUSH,
                0x101010,
            );
        }
        if receiver.deck {
            // Fit the plinth on the actual lid. A 68 mm lip used to hide
            // the printed top rail from the elevated listening position.
            let span = w * 0.757;
            self.component(
                kit.components[1],
                pos(0., h * 0.5 + 0.0006 + span * 0.10906, -depth * 0.5),
                span,
                false,
            )?;
        }
        self.chair = None;
        Some(())
    }
}

impl Mesh {
    fn monitor(&mut self, side: f32, top: f32, shelf: f32, studio: bool) {
        let (w, h, d) = if studio {
            (0.203, 0.318, 0.235)
        } else {
            (0.211, 0.391, 0.268)
        };
        let cx = side * (shelf * 0.5 - w * 0.5 - 0.026);
        let front = 0.008;
        let ebony = 0x181a1c;
        let body = if studio { 0x26272a } else { 0x94512e };
        let finish = if studio { BRUSH } else { WALNUT };
        self.block(
            [cx, top + 0.004, front - d * 0.5],
            [w * 0.90, 0.008, d * 0.86],
            BRUSH,
            ebony,
        );
        self.block(
            [cx, top + 0.008 + h * 0.5, front - d * 0.5],
            [w, h, d],
            finish,
            body,
        );
        self.block(
            [cx, top + 0.008 + h * 0.5, front],
            [w - 0.012, h - 0.012, 0.005],
            BRUSH,
            ebony,
        );
        // Mirror the horn and reflex ports around the central woofer.
        let tx = cx - side * 0.029;
        let ty = top + h - 0.052;
        let z = front + 0.003;
        if studio {
            self.dial([tx, ty, z], 0.046, 0.004, BRUSH, 0x383737);
            self.dial([tx, ty, z + 0.004], 0.029, 0.002, BRUSH, 0x131418);
            self.dial([tx, ty, z + 0.006], 0.014, 0.004, BRUSH, 0xd6b989);
            self.block([cx, top + 0.041, z], [0.148, 0.021, 0.006], BRUSH, 0x0b0a0a);
        } else {
            self.block([tx, ty, z], [0.088, 0.09, 0.008], BRUSH, 0x57473a);
            self.dial([tx, ty, z + 0.004], 0.034, 0.003, BRUSH, 0x17191b);
            self.dial([tx, ty, z + 0.007], 0.018, 0.002, BRUSH, 0xbda68b);
            self.dial([cx + side * 0.055, ty, z], 0.021, 0.003, BRUSH, 0x080808);
        }
        for driver in 0..if studio { 1 } else { 2 } {
            let cy = top
                + if studio {
                    0.15
                } else if driver == 0 {
                    0.117
                } else {
                    0.248
                };
            let r = if driver == 0 { 0.082 } else { 0.043 };
            let cap = if studio { 0x272629 } else { 0x504235 };
            self.dial(
                [cx, cy, z],
                r + 0.01,
                0.003,
                BRUSH,
                if studio { 0x35353a } else { 0x988772 },
            );
            // A cone recessed behind a rubber half-roll and a domed dust cap.
            for (ri, ro, a, b, bulge, col) in [
                (0., 0.24, 0.23, 0.085, 0.037, cap),
                (
                    0.24,
                    0.82,
                    0.085,
                    0.234,
                    -0.011,
                    if studio { 0xb49a56 } else { 0xb4ab93 },
                ),
                (0.82, 0.959, 0.234, 0.205, 0.075, 0x232224),
                (0.959, 1., 0.205, 0.04, 0., 0x171616),
            ] {
                self.turned(48, 5, 102., col, |u, v| {
                    let (sn, cs) = (std::f32::consts::TAU * u).sin_cos();
                    let radius = r * (ri + (ro - ri) * v);
                    [
                        cx + sn * radius,
                        cy + cs * radius,
                        z + 0.003
                            + r * (a + (b - a) * v + bulge * (std::f32::consts::PI * v).sin()),
                    ]
                });
            }
            for j in 0..6 {
                let (sn, cs) = (j as f32 * std::f32::consts::TAU / 6.).sin_cos();
                self.dial(
                    [cx + sn * (r + 0.005), cy + cs * (r + 0.005), z + 0.003],
                    0.002,
                    0.001,
                    BRUSH,
                    0x101010,
                );
            }
        }
    }
}
