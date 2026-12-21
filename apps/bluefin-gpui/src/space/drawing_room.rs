//! Drawing room in metres. Only the textile, timber, prints and upholstery
//! have image coordinates. No viewing angle is baked into the architecture.
use super::*;

const PAPER: u32 = 171;
const PARQUET: u32 = 172;
const RUG: u32 = 173;
const CARVED: u32 = 174;
const LANDSCAPE: u32 = 175;
const HARVEST: u32 = 176;
const DRAPE: u32 = 177;
const LACE: u32 = 178;
const MOULDING: u32 = 179;
const PANEL: u32 = 180;
const LEATHER: u32 = 181;
const SASH: u32 = 182;
const PAINT: u32 = 195;
const OAK: u32 = 197;
const BRASS: u32 = 216;
const TOP: u32 = 255;
const LOCAL: Chart = [0., 0., 630., 315.];

impl Mesh {
    fn reading_pair(&mut self) {
        const N: usize = 3758;
        const SIZE: usize = 13 * N + 16878 * 2;
        let data = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
            include_bytes!("parlor-chair.bin"),
            SIZE,
        )
        .expect("bundled carved chair");
        assert_eq!(data.len(), SIZE);
        let word = |k| u16::from_le_bytes([data[k], data[k + 1]]);
        for sign in [-1., 1.] {
            let first = self.count() as u16;
            self.chair = Some((
                [0.; 3],
                -sign * 1.16,
                if sign < 0. {
                    [-1.848, 0., 0.339]
                } else {
                    [2.33, 0., -0.44]
                },
            ));
            for i in 0..N {
                let p = [0, 2, 4].map(|j| word(6 * i + j) as i16 as f32 / 20000.);
                let n = [0, 1, 2].map(|j| data[6 * N + 3 * i + j] as i8 as f32 / 127.);
                let uv = [0, 2].map(|j| word(9 * N + 4 * i + j) as f32 / 32768.);
                self.point(p, unit(n), uv, 52., CARVED);
            }
            for k in (N * 13..SIZE).step_by(2) {
                self.indices
                    .extend_from_slice(&(first + word(k)).to_le_bytes());
            }
            self.chair = None;
        }
    }

    fn picture_rail(&mut self, c: V, w: f32, art: u32) {
        let h = w * if art == LANDSCAPE { 0.683 } else { 0.633 };
        // Four-sided mitred moulding, inner gilt bead and recessed canvas.
        let profile = [
            (0., 0.002),
            (0., 0.039),
            (0.006, 0.047),
            (0.014, 0.049),
            (0.023, 0.037),
            (0.038, 0.031),
            (0.044, 0.04),
            (0.051, 0.039),
            (0.051, 0.02),
        ];
        for side in 0..4 {
            let corner = |j, trim: f32, depth| {
                let x = w * 0.5 + 0.051 - trim;
                let y = h * 0.5 + 0.051 - trim;
                at(
                    c,
                    [
                        [-x, y, depth],
                        [x, y, depth],
                        [x, -y, depth],
                        [-x, -y, depth],
                    ][j % 4],
                )
            };
            for (i, pair) in profile.windows(2).enumerate() {
                let [(a, z), (b, d)] = [pair[0], pair[1]];
                let [u, v, _] = unit([d - z, b - a, 0.]);
                let normal = [[0., u, v], [u, 0., v], [0., -u, v], [-u, 0., v]][side];
                self.grid(
                    1,
                    1,
                    if matches!(i, 2 | 5 | 6) { BRASS } else { OAK },
                    |s, t| {
                        let (r, l) = pair[t as usize];
                        (corner(side + s as usize, r, l), normal, [s, t])
                    },
                );
            }
        }
        self.panel(at(c, [0., 0., 0.021]), [w, 0., 0.], [0., h, 0.], LOCAL, art);
    }

    fn music_case(&mut self) {
        // Bow-front credenza. The two plinths and centre leaf sit on a
        // continuous level top, with room for the crank and reproducer.
        for (lo, hi, w, d, finish) in [
            (0.034, 0.092, 1.063, 0.441, OAK),
            (0.092, 0.118, 1.051, 0.428, BRASS),
            (0.118, 0.661, 1.039, 0.415, PANEL),
            (0.661, 0.682, 1.066, 0.432, OAK),
            (0.682, 0.69, 1.071, 0.439, BRASS),
            (0.69, 0.722, 1.076, 0.446, TOP),
        ] {
            let arc = |u: f32| {
                let a = (u - 0.5) * 0.61;
                let slope = w / 0.305_f32.sin();
                (slope * a.sin(), d - (1. - a.cos()) * slope, a)
            };
            self.grid(32, if finish == PANEL { 4 } else { 1 }, finish, |u, v| {
                let (x, z, a) = arc(u);
                (
                    [x, lo + (hi - lo) * v, z - 1.753],
                    [a.sin(), 0., a.cos()],
                    [u, v],
                )
            });
            self.grid(32, if finish == TOP { 10 } else { 1 }, finish, |u, v| {
                let (x, z, _) = arc(u);
                ([x, hi, -1.753 - d + v * (d + z)], [0., 1., 0.], [u, v])
            });
            for k in [-1., 1.] {
                let depth = arc(1.).1 + d;
                self.panel(
                    [k * w, (lo + hi) * 0.5, -1.753 - d + depth * 0.5],
                    [0., 0., -k * depth],
                    [0., hi - lo, 0.],
                    LOCAL,
                    finish,
                );
            }
            self.panel(
                [0., (lo + hi) * 0.5, -1.753 - d],
                [-2. * w, 0., 0.],
                [0., hi - lo, 0.],
                LOCAL,
                finish,
            );
        }
        for k in [-1., 1.] {
            for z in [-1.584, -2.075] {
                self.vessel(
                    [k * 0.911, 0., z],
                    [0.056, 0.065, 0.056],
                    LOCAL,
                    OAK,
                    &[(0., 0.76), (0.4, 0.94), (0.77, 1.), (1., 0.79)],
                );
            }
            for x in [0.55_f32, 0.996] {
                let r = 1.039 / 0.305_f32.sin();
                let a = (x / r).asin();
                self.stock(
                    [k * x, 0.39, -1.338 - r * (1. - a.cos())],
                    [0.024, 0.54, 0.02],
                    OAK,
                );
            }
            for row in 0..2 {
                let a = k * 0.228_f32;
                let y = 0.248 + 0.27 * row as f32;
                self.chair = Some(([0.; 3], a, [k * 0.777, y, -1.424]));
                self.stock([0., 0., 0.], [0.415, 0.243, 0.021], PANEL);
                for s in [-1., 1.] {
                    self.stock([0., s * 0.106, 0.013], [0.38, 0.009, 0.006], OAK);
                    self.stock([s * 0.188, 0., 0.013], [0.009, 0.21, 0.006], OAK);
                }
                self.soft([0., 0., 0.02], [0.084, 0.053, 0.022], 0.8, LOCAL, BRASS);
                self.soft([0., 0., 0.042], [0.041, 0.027, 0.036], 0.9, LOCAL, BRASS);
                self.chair = None;
            }
        }
        self.soft(
            [0., 0.587, -1.339],
            [0.029, 0.045, 0.014],
            0.8,
            LOCAL,
            BRASS,
        );
    }

    fn parlour_window(&mut self) {
        self.panel(
            [2.13, 1.68, -2.663],
            [1.33, 0., 0.],
            [0., 2.59, 0.],
            LOCAL,
            SASH,
        );
        for i in -2_i32..=2 {
            self.stock(
                [2.13 + i as f32 * 0.329, 1.68, -2.628],
                [0.028, 2.6, 0.038],
                OAK,
            );
        }
        for i in -2_i32..=2 {
            self.stock(
                [2.13, 1.68 + 0.636 * i as f32, -2.606],
                [1.35, 0.031, 0.04],
                OAK,
            );
        }
        self.stock([2.13, 0.38, -2.557], [1.51, 0.058, 0.198], PANEL);
        self.stock([2.13, 3.013, -2.412], [1.785, 0.038, 0.038], BRASS);
        self.grid(96, 9, LACE, |u, v| {
            let a = u * TAU * 16.;
            (
                [
                    1.415 + 1.435 * u,
                    2.99 - 2.933 * v,
                    -2.481 + 0.029 * a.cos(),
                ],
                unit([1.94 * a.sin(), 0., 1.]),
                [u, v],
            )
        });
        for sign in [-1., 1.] {
            self.grid(48, 20, DRAPE, |u, v| {
                let gather = (-((v - 0.61) * 5.1).powi(2)).exp();
                let a = (u + 0.007 * (7. * v + u * 11.).sin()) * TAU * 6.;
                let width = 0.477 - 0.264 * gather + 0.043 * v;
                let z = -2.352 + 0.054 * a.cos() * (1. - 0.44 * gather) + 0.053 * v * v;
                let x = 2.13 + sign * (0.878 - u * width);
                (
                    [x, 3.009 - 2.993 * v + 0.01 * v * a.cos(), z],
                    unit([-sign * 3.9 * a.sin(), 0.03, 1.]),
                    [u, v],
                )
            });
            self.soft(
                [2.13 + sign * 0.774, 1.184, -2.344],
                [0.276, 0.054, 0.146],
                0.75,
                LOCAL,
                BRASS,
            );
            self.vessel(
                [2.13 + sign * 0.694, 0.956, -2.247],
                [0.031, 0.207, 0.031],
                LOCAL,
                BRASS,
                &[(0., 1.), (0.53, 0.49), (0.8, 0.24), (0.92, 0.54), (1., 0.)],
            );
        }
    }

    fn library_wall(&mut self) {
        // A recessed rear case with individually bound books.
        let centre = -1.913;
        for side in [-1., 1.] {
            self.stock(
                [centre + side * 0.657, 1.25, 2.407],
                [0.063, 2.5, 0.379],
                OAK,
            );
        }
        self.stock([centre, 1.25, 2.576], [1.31, 2.5, 0.047], PANEL);
        for j in 0..7 {
            let y = 0.143 + j as f32 * 0.383;
            self.stock([centre, y, 2.38], [1.397, 0.045, 0.389], PANEL);
            if j == 6 {
                break;
            }
            for i in 0..20 {
                let phase = (i * 41 + j * 13) as f32;
                let height = 0.276 + 0.041 * phase.sin();
                let x = centre + (i as f32 - 9.5) * 0.061;
                let z = 2.228 + 0.013 * (phase * 3.).cos();
                self.grid(4, 1, 193, |u, v| {
                    let (s, c) = ((u - 0.5) * 2.77).sin_cos();
                    (
                        [x + 0.03 * s, y + 0.024 + height * (1. - v), z - 0.021 * c],
                        [s, 0., -c],
                        [u + phase * 2., v],
                    )
                });
            }
        }
        // Six-panel walnut door. Recessed fields, stiles and casing.
        self.stock([0.28, 1.117, 2.586], [1.134, 2.234, 0.078], PANEL);
        for side in [-1., 1.] {
            self.stock(
                [0.28 + side * 0.58, 1.141, 2.529],
                [0.088, 2.282, 0.126],
                OAK,
            );
            self.stock(
                [0.28 + side * 0.529, 1.125, 2.502],
                [0.013, 2.247, 0.06],
                BRASS,
            );
            for (y, h) in [(0.398, 0.52), (1.168, 0.798), (1.934, 0.454)] {
                let x = 0.28 + side * 0.238;
                self.stock([x, y, 2.542], [0.401, h, 0.027], OAK);
                self.stock([x, y, 2.526], [0.354, h - 0.055, 0.021], PANEL);
            }
        }
        self.stock([0.28, 2.271, 2.526], [1.269, 0.119, 0.132], OAK);
        self.soft(
            [0.708, 1.078, 2.46],
            [0.072, 0.075, 0.095],
            1.,
            LOCAL,
            BRASS,
        );
    }

    fn hearth(&mut self) {
        // An iron fire basket recessed behind a stepped stone surround.
        // Keep the sconce wiring and a clear strip behind the armchair.
        let z = 0.117;
        self.stock([-2.769, 0.036, z], [0.558, 0.072, 1.696], 179);
        self.stock([-2.982, 0.516, z], [0.125, 0.89, 1.053], 186);
        self.stock([-2.853, 1.017, z], [0.391, 0.216, 1.492], 179);
        self.stock([-2.831, 1.152, z], [0.434, 0.064, 1.671], OAK);
        for k in [-1., 1.] {
            self.stock([-2.858, 0.513, z + k * 0.613], [0.381, 0.882, 0.243], 179);
            for (y, h, w, d) in [
                (0.134, 0.126, 0.287, 0.422),
                (0.871, 0.092, 0.295, 0.431),
                (0.8, 0.054, 0.257, 0.401),
            ] {
                self.stock([-2.849, y, z + k * 0.613], [d, h, w], 179);
            }
            for i in -2_i32..=2 {
                self.stock(
                    [-2.663, 0.486, z + k * 0.613 + i as f32 * 0.037],
                    [0.018, 0.58, 0.014],
                    179,
                );
            }
            self.stock([-2.858, 0.5, z + k * 0.463], [0.28, 0.858, 0.055], 186);
            self.vessel(
                [-2.705, 0.072, z + k * 0.344],
                [0.036, 0.381, 0.036],
                LOCAL,
                BRASS,
                &[
                    (0., 1.),
                    (0.09, 0.97),
                    (0.13, 0.39),
                    (0.76, 0.38),
                    (0.86, 0.9),
                    (0.95, 0.84),
                    (1., 0.),
                ],
            );
            self.stock([-2.83, 1.126, z + k * 0.017], [0.426, 0.024, 1.569], BRASS);
        }
        for i in -2_i32..=2 {
            self.stock(
                [-2.775, 0.298 + i as f32 * 0.047, z],
                [0.14, 0.044, 0.653 - i.abs() as f32 * 0.05],
                186,
            );
            self.stock(
                [-2.702, 0.222 + i as f32 * 0.057, z],
                [0.023, 0.018, 0.706],
                186,
            );
        }
        // Each flame bends independently with tapered tips and a narrow foot.
        for j in 0..11 {
            let a = j as f32 * 2.4;
            self.grid(5, 6, 187, |u, v| {
                let (s, c) = (u * TAU).sin_cos();
                let r = 0.063 * (1. - v) * (0.8 + 0.4 * (v * PI).sin());
                (
                    [
                        -2.726 + 0.049 * a.cos() + s * r - v * 0.041,
                        0.317 + v * (0.227 + 0.129 * a.sin()),
                        z + (j as f32 - 5.) * 0.052 + c * r + v * 0.038 * (a + 5. * v).cos(),
                    ],
                    unit([s, 0.13, c]),
                    [u, v],
                )
            });
        }
        // Mantel clock with a pendulum case, dial and radial hour marks.
        self.stock([-2.837, 1.224, z], [0.204, 0.08, 0.526], PANEL);
        self.chair = Some(([0.; 3], PI * 0.5, [-2.822, 1.379, z]));
        self.soft([0., 0., 0.], [0.352, 0.34, 0.149], 0.73, LOCAL, OAK);
        self.grid(32, 1, 179, |u, v| {
            let (s, c) = (u * TAU).sin_cos();
            ([s * 0.123 * v, c * 0.123 * v, 0.074], [0., 0., 1.], [u, v])
        });
        for j in 0..12 {
            let (s, c) = (j as f32 * PI / 6.).sin_cos();
            self.stock([s * 0.105, c * 0.105, 0.075], [0.012, 0.015, 0.005], BRASS);
        }
        self.stock([0., 0.046, 0.078], [0.006, 0.092, 0.006], 186);
        self.stock([-0.033, 0., 0.078], [0.066, 0.009, 0.006], 186);
        self.chair = None;
    }

    fn globe(&mut self) {
        let centre = [2.597, 1.089, -1.806];
        self.vessel(
            [centre[0], 0., centre[2]],
            [0.249, 0.753, 0.249],
            LOCAL,
            OAK,
            &[
                (0., 0.93),
                (0.048, 1.),
                (0.105, 0.69),
                (0.154, 0.29),
                (0.233, 0.32),
                (0.297, 0.18),
                (0.81, 0.13),
                (0.864, 0.26),
                (0.928, 0.21),
                (1., 0.56),
            ],
        );
        let earth = include_bytes!("globe.bin");
        self.grid(96, 48, 185, |u, v| {
            let (s, c) = ((u - 0.5) * TAU).sin_cos();
            let (a, b) = ((v - 0.5) * PI).sin_cos();
            let n = [b * s, a, b * c];
            let i = (u * 128.) as usize % 128;
            let j = ((v * 64.) as usize).min(63);
            let land = (earth[j * 16 + i / 8] >> (i % 8)) & 1;
            (at(centre, scale(n, 0.262)), n, [land as f32, v])
        });
        for axis in [0, 1] {
            self.grid(64, 4, BRASS, |u, v| {
                let (s, c) = (u * TAU).sin_cos();
                let (a, b) = (v * TAU).sin_cos();
                let r = if axis == 0 { 0.292 } else { 0.322 };
                let normal = if axis == 0 {
                    [s * b, a, c * b]
                } else {
                    [s * b, c * b, a]
                };
                let p = if axis == 0 {
                    [s * r, 0., c * r]
                } else {
                    [s * r, c * r, 0.]
                };
                (at(centre, at(p, scale(normal, 0.014))), normal, [u, v])
            });
        }
    }

    fn chandelier(&mut self) {
        self.vessel(
            [0., 2.56, 0.02],
            [0.064, 0.591, 0.064],
            LOCAL,
            BRASS,
            &[
                (0., 0.),
                (0.08, 0.48),
                (0.139, 1.),
                (0.218, 0.82),
                (0.302, 0.361),
                (0.39, 0.205),
                (0.9, 0.21),
                (1., 0.86),
            ],
        );
        for i in 0..5 {
            let (s, c) = (i as f32 * TAU / 5.).sin_cos();
            self.vessel(
                [s * 0.29, 2.714, 0.02 + c * 0.29],
                [0.097, 0.195, 0.097],
                LOCAL,
                190,
                &[
                    (0., 0.12),
                    (0.12, 0.64),
                    (0.265, 0.88),
                    (0.41, 0.98),
                    (0.5, 1.),
                    (0.64, 0.954),
                    (0.78, 0.829),
                    (0.915, 0.557),
                    (1., 0.),
                ],
            );
            self.vessel(
                [s * 0.29, 2.656, 0.02 + c * 0.29],
                [0.058, 0.067, 0.058],
                LOCAL,
                BRASS,
                &[(0., 0.2), (0.51, 0.5), (0.62, 0.9), (0.9, 1.), (1., 0.93)],
            );
            self.grid(10, 8, BRASS, |u, v| {
                let (a, b) = (TAU * v).sin_cos();
                let (dx, dy) = (PI * u).sin_cos();
                let radial = 0.022 + 0.268 * u - 0.008 * b * dy;
                let y = 2.664 - 0.094 * dx + 0.008 * b * dx;
                (
                    [
                        s * radial + 0.008 * a * c,
                        y,
                        0.02 + c * radial - 0.008 * a * s,
                    ],
                    unit([s * dy * b + c * a, b * dx, c * dy * b - s * a]),
                    [u, v],
                )
            });
        }
    }

    fn palm(&mut self) {
        let base = [-1.937, 0., -2.036];
        for angle in [0., TAU / 3., TAU * 2. / 3.] {
            self.vessel(
                at(base, [0.154 * angle.sin(), 0., 0.154 * angle.cos()]),
                [0.031, 0.174, 0.031],
                LOCAL,
                BRASS,
                &[(0., 0.68), (0.125, 1.), (0.28, 0.56), (0.9, 0.57), (1., 1.)],
            );
        }
        self.vessel(
            at(base, [0., 0.141, 0.]),
            [0.241, 0.383, 0.241],
            LOCAL,
            217,
            &[
                (0., 0.61),
                (0.08, 0.8),
                (0.57, 1.),
                (0.79, 0.89),
                (0.92, 0.85),
                (0.96, 0.93),
                (1., 0.92),
                (0.99, 0.83),
                (0.81, 0.75),
                (0.8, 0.),
            ],
        );
        for j in 0..17 {
            let theta = 2.399963 * j as f32;
            let (x, z) = theta.sin_cos();
            let age = j as f32 / 17.;
            let reach = 0.297 + 0.377 * age;
            let rise = 1.44 - 0.59 * age + 0.077 * (3.7 * theta).cos();
            let frond = |t: f32| {
                at(
                    base,
                    [
                        reach * t * t * x,
                        0.448 + rise * t + (0.23 + 0.35 * age) * (PI * t).sin(),
                        reach * t * t * z,
                    ],
                )
            };
            self.grid(1, 14, 218, |u, t| {
                (
                    at(frond(t), scale([z, 0., -x], (u - 0.5) * 0.012)),
                    [x, 0., z],
                    [u, t],
                )
            });
            for i in 0..13 {
                for side in [-1., 1.] {
                    let t = 0.352 + i as f32 * 0.048 + side * 0.009;
                    let extent = (0.103 + 0.11 * age) * (1. - t * t) + 0.026;
                    self.grid(2, 2, 218, |u, v| {
                        let a = 2. * u - 1.;
                        let w = 0.014 * a * (1. - v.powi(3));
                        let q = frond(t + 0.074 * v);
                        let d = side * extent * v;
                        (
                            at(
                                q,
                                [
                                    x * w + z * d,
                                    -1.48 * d * d + 0.005 * a.abs(),
                                    z * w - x * d,
                                ],
                            ),
                            unit([x * a + z * 2. * d, 1., z * a - x * 2. * d]),
                            [u, v],
                        )
                    });
                }
            }
        }
    }

    pub(super) fn drawing_room(&mut self) {
        self.panel(
            [0., 0., -0.025],
            [6.10, 0., 0.],
            [0., 0., -5.31],
            LOCAL,
            PARQUET,
        );
        self.panel(
            [0., 3.2, -0.025],
            [6.10, 0., 0.],
            [0., 0., 5.31],
            LOCAL,
            PAINT,
        );
        self.architecture(1, 3.05, -2.68, 2.63, 3.2);
        for k in [-1., 1.] {
            for (y, h, f) in [(0.532, 1.064, PANEL), (2.132, 2.136, PAPER)] {
                self.panel(
                    [k * 3.05, y, -0.025],
                    [0., 0., k * 5.31],
                    [0., h, 0.],
                    LOCAL,
                    f,
                );
                self.panel(
                    [0., y, if k < 0. { -2.68 } else { 2.63 }],
                    [-k * 6.10, 0., 0.],
                    [0., h, 0.],
                    LOCAL,
                    f,
                );
            }
            let back = if k < 0. { -2.68 } else { 2.63 };
            for (y, h, d, finish) in [
                (0.081, 0.162, 0.062, OAK),
                (1.036, 0.098, 0.074, OAK),
                (1.091, 0.016, 0.086, BRASS),
                (3.066, 0.083, 0.075, MOULDING),
                (3.119, 0.037, 0.113, MOULDING),
                (3.165, 0.07, 0.143, MOULDING),
            ] {
                self.stock([0., y, back - k * d * 0.5], [6.074, h, d], finish);
            }
            for j in -4..=4 {
                self.stock(
                    [j as f32 * 0.682, 0.563, back - k * 0.022],
                    [0.051, 0.887, 0.044],
                    OAK,
                );
            }
            self.stock([k * 2.986, 3.155, -0.025], [0.132, 0.091, 5.289], MOULDING);
        }
        self.stock([0., 0.006, 0.065], [3.43, 0.012, 2.323], LEATHER);
        self.panel(
            [0., 0.0125, 0.065],
            [3.42, 0., 0.],
            [0., 0., -2.312],
            LOCAL,
            RUG,
        );
        self.music_case();
        self.reading_pair();
        self.parlour_window();
        self.library_wall();
        self.chandelier();
        self.hearth();
        self.globe();
        // Small portrait table on the far side of the wing chair.
        self.vessel(
            [2.501, 0., 0.493],
            [0.21, 0.719, 0.21],
            LOCAL,
            OAK,
            &[
                (0., 1.),
                (0.072, 0.921),
                (0.159, 0.361),
                (0.26, 0.431),
                (0.409, 0.143),
                (0.79, 0.135),
                (0.95, 0.624),
                (1., 0.697),
            ],
        );
        self.vessel(
            [2.501, 0.719, 0.493],
            [0.331, 0.056, 0.331],
            LOCAL,
            TOP,
            &[
                (0., 0.762),
                (0.43, 0.939),
                (0.51, 1.),
                (1., 0.981),
                (1., 0.),
            ],
        );
        self.vessel(
            [2.501, 0.775, 0.493],
            [0.11, 0.426, 0.11],
            LOCAL,
            BRASS,
            &[
                (0., 1.),
                (0.093, 0.751),
                (0.17, 0.349),
                (0.32, 0.662),
                (0.48, 0.761),
                (0.71, 0.27),
                (0.81, 0.164),
                (1., 0.148),
            ],
        );
        self.grid(72, 9, 188, |u, v| {
            let a = u * TAU;
            let (s, c) = a.sin_cos();
            let r = 0.12 + 0.09 * v * v + 0.009 * (12. * a).cos();
            (
                [
                    2.501 + s * r,
                    1.505 - 0.324 * v + 0.023 * v * (12. * a).cos(),
                    0.493 + c * r,
                ],
                unit([s, 0.52 * v, c]),
                [u, v],
            )
        });
        self.rear_fixtures(1);
        self.picture_rail([-0.94, 2.144, -2.68], 0.783, LANDSCAPE);
        self.picture_rail([-0.959, 1.597, -2.68], 0.41, HARVEST);
        self.picture_rail([0.852, 1.957, -2.68], 0.621, HARVEST);
        self.vessel(
            [-1.594, 2.562, -2.438],
            [0.143, 0.289, 0.143],
            LOCAL,
            190,
            &[
                (0., 0.),
                (0.098, 0.55),
                (0.25, 0.867),
                (0.5, 1.),
                (0.75, 0.867),
                (0.902, 0.55),
                (1., 0.),
            ],
        );
        self.stock([-1.594, 2.425, -2.534], [0.063, 0.053, 0.246], BRASS);
        self.vessel(
            [-1.594, 2.227, -2.438],
            [0.061, 0.356, 0.061],
            LOCAL,
            BRASS,
            &[
                (0., 0.),
                (0.22, 0.731),
                (0.44, 0.32),
                (0.59, 0.65),
                (0.84, 0.27),
                (1., 1.),
            ],
        );
        self.palm();
        self.fern([1.827, 0., 1.924], 0.177, 13);
        // A split, upholstered settee behind the listener. The chair arms
        // leave the aisle to the door and bookcase clear.
        for k in [-1., 1.] {
            self.soft(
                [k * 0.506, 0.323, 1.309],
                [1.011, 0.412, 0.75],
                0.232,
                LOCAL,
                LEATHER,
            );
            self.soft(
                [k * 0.501, 0.711, 1.579],
                [1., 0.639, 0.28],
                0.296,
                LOCAL,
                LEATHER,
            );
            self.soft(
                [k * 0.996, 0.519, 1.322],
                [0.221, 0.673, 0.869],
                0.422,
                LOCAL,
                LEATHER,
            );
            self.soft(
                [k * 0.689, 0.736, 1.333],
                [0.464, 0.469, 0.209],
                0.481,
                LOCAL,
                DRAPE,
            );
            for z in [1.075, 1.559] {
                self.vessel(
                    [k * 0.837, 0., z],
                    [0.062, 0.195, 0.062],
                    LOCAL,
                    OAK,
                    &[(0., 0.61), (0.241, 0.8), (0.669, 1.), (1., 0.786)],
                );
            }
        }
    }
}
