//! Cane console and throw shared by the Den's television and receivers.
use super::*;

impl Mesh {
    // Move the entire assembly together, including the feet and the
    // crochet mesh. Its front axis aims between the sofa and the rug.
    pub(super) fn reading_chair(&mut self) {
        self.chair = Some(([2.315, 0., -1.352], -0.955, [1.955, 0., -0.94]));
    }
    // The same local poses apply to the real-time mesh and the light bake.
    pub(crate) fn seated_furniture(&self, p: V, n: V) -> (V, V) {
        let Some((pivot, angle, centre)) = self.chair else {
            return (p, n);
        };
        let (s, c) = angle.sin_cos();
        let turn = |[x, y, z]: V| [c * x + s * z, y, c * z - s * x];
        (at(centre, turn(at(p, scale(pivot, -1.)))), turn(n))
    }
    pub(super) fn passage(&mut self) {
        // Opening into the actual corridor, beyond the left armchair.
        for (a, b, y, h) in [
            (-2.68, 0.145, 1.6, 3.2),
            (1.175, 2.63, 1.6, 3.2),
            (0.145, 1.175, 2.74, 0.92),
        ] {
            self.panel(
                [-3.05, y, (a + b) * 0.5],
                [0., 0., a - b],
                [0., h, 0.],
                [0.; 4],
                240,
            );
        }
        for sign in [-1., 1.] {
            let z = 0.66 + sign * 0.515;
            self.panel(
                [-5., 1.14, z],
                [-3.9 * sign, 0., 0.],
                [0., 2.28, 0.],
                [0.; 4],
                240,
            );
            self.stock([-3.019, 1.16, z], [0.094, 2.32, 0.079], 197);
            self.stock([-5., 0.069, z - sign * 0.022], [3.91, 0.138, 0.044], 197);
            for x in [-4.27, -5.99] {
                self.stock([x, 1.02, z - sign * 0.025], [0.85, 2.04, 0.046], 197);
                for offset in [-0.424, 0.424] {
                    self.stock(
                        [x + offset, 1.074, z - sign * 0.06],
                        [0.058, 2.148, 0.084],
                        197,
                    );
                }
                self.stock([x, 2.105, z - sign * 0.06], [0.899, 0.089, 0.084], 197);
                self.stock(
                    [x + 0.29, 1.035, z - sign * 0.105],
                    [0.061, 0.067, 0.109],
                    198,
                );
            }
        }
        self.stock([-3.019, 2.284, 0.66], [0.094, 0.092, 1.12], 197);
        self.panel(
            [-6.95, 1.14, 0.66],
            [0., 0., -1.03],
            [0., 2.28, 0.],
            [0.; 4],
            240,
        );
        self.panel([-5., 0., 0.66], [3.9, 0., 0.], [0., 0., -1.03], [0.; 4], 57);
        self.panel(
            [-5., 2.28, 0.66],
            [3.9, 0., 0.],
            [0., 0., 1.03],
            [0.; 4],
            195,
        );
        for x in [-4.52, -6.16] {
            self.vessel(
                [x, 2.146, 0.66],
                [0.153, 0.134, 0.153],
                [0.; 4],
                188,
                &[(0., 0.23), (0.29, 0.85), (0.7, 1.), (1., 0.72)],
            );
        }
        self.stock([-5.015, 0.007, 0.66], [3.43, 0.014, 0.681], 241);
    }
    pub(super) fn sideboard(&mut self) {
        // Sliding veneer doors recessed just behind the lip of the top.
        let blank = [0.; 4];
        self.stock([2.814, 0.446, 0.636], [0.386, 0.527, 1.477], 197);
        for k in [-1., 1.] {
            let z = 0.636 + k * 0.362;
            self.stock([2.59, 0.446, z], [0.046, 0.478, 0.712], 255);
            for dz in [-0.327, 0.327] {
                self.stock([2.56, 0.446, z + dz], [0.021, 0.465, 0.033], 197);
            }
            for y in [0.224, 0.668] {
                self.stock([2.56, y, z], [0.021, 0.03, 0.632], 197);
            }
            self.stock(
                [2.549, 0.492, 0.636 + k * 0.093],
                [0.031, 0.101, 0.012],
                216,
            );
        }
        // The lamp under the print has a brass reflector over an opal tube.
        self.vessel(
            [2.847, 0.764, 0.487],
            [0.102, 0.487, 0.102],
            blank,
            216,
            &[(0., 1.), (0.045, 0.94), (0.096, 0.107), (1., 0.107)],
        );
        self.stock([2.833, 1.246, 0.487], [0.117, 0.051, 0.426], 216);
        self.stock([2.832, 1.211, 0.487], [0.086, 0.027, 0.394], 188);
        for (z, h, r) in [
            (0.334, 0.142, 0.046),
            (0.548, 0.178, 0.052),
            (0.657, 0.115, 0.041),
        ] {
            self.vessel(
                [2.681, 0.764, z],
                [r, h, r],
                blank,
                217,
                &[
                    (0., 0.76),
                    (0.076, 0.93),
                    (0.53, 1.),
                    (0.82, 0.49),
                    (1., 0.42),
                    (1., 0.32),
                    (0.86, 0.31),
                ],
            );
        }
        self.plant([2.723, 0.764, 0.086], 0.509, blank, blank, 16);
        self.fronds([2.723, 0.871, 0.086], 0.30, 0.78);
    }

    // A crown of arching compound fronds. Alternating pinnae grow from
    // the midrib, taper toward the tips and droop past the shelf edge.
    fn fronds(&mut self, root: V, span: f32, facing: f32) {
        for j in 0..14 {
            let a = j as f32 * 2.399963 + facing;
            let (x, z) = a.sin_cos();
            let reach = span * (0.75 + 0.249 * (a * 4.1).sin());
            let rise = span * (0.32 + 0.173 * (a * 1.32).cos());
            let drop = span * (0.36 + 0.30 * (a * 3.7).sin());
            let path = |t: f32| {
                let at_leaf = at(
                    root,
                    [
                        x * reach * t,
                        4. * rise * t * (1. - t) - drop * t * t,
                        z * reach * t,
                    ],
                );
                [at_leaf[0].min(2.97), at_leaf[1], at_leaf[2].max(-2.61)]
            };
            self.grid(1, 12, 218, |u, t| {
                (
                    at(path(t), [z * (u - 0.5) * 0.006, 0., -x * (u - 0.5) * 0.006]),
                    [0., 1., 0.],
                    [u, t],
                )
            });
            for k in 0..21 {
                let t = 0.079 + 0.043 * k as f32;
                let sign = if k % 2 == 0 { 1. } else { -1. };
                let width = span * (0.046 + 0.134 * (PI * t).sin());
                self.grid(1, 2, 218, |u, v| {
                    let w = sign * width * v;
                    let f = 0.024 * (2. * u - 1.) * (1. - v * v);
                    (
                        at(
                            path(t + 0.067 * v + f),
                            [z * w, -0.58 * w.abs() * v, -x * w],
                        ),
                        unit([z * sign * 0.43, 0.73 + 0.24 * u, -x * sign * 0.43]),
                        [u, v],
                    )
                });
            }
        }
    }
    pub(super) fn reading_corner(&mut self) {
        let blank = [0.; 4];
        self.fronds([-2.116, 2.552, -2.463], 0.476, 0.);
        // Suspended shelf light, with the emitter below its brass bell.
        self.vessel(
            [-2.19, 2.744, -2.174],
            [0.024, 0.456, 0.024],
            blank,
            216,
            &[(0., 1.), (0.13, 0.173), (0.96, 0.173), (1., 1.)],
        );
        self.vessel(
            [-2.19, 2.667, -2.174],
            [0.117, 0.089, 0.117],
            blank,
            216,
            &[(0., 1.), (0.14, 1.), (0.72, 0.42), (1., 0.144)],
        );
        self.vessel(
            [-2.19, 2.644, -2.174],
            [0.065, 0.032, 0.065],
            blank,
            188,
            &[(0., 0.), (0.66, 0.97), (1., 1.)],
        );
        self.vessel(
            [1.955, 0., -2.048],
            [0.276, 0.885, 0.276],
            blank,
            255,
            &[
                (0., 0.877),
                (0.028, 1.),
                (0.058, 0.95),
                (0.12, 0.37),
                (0.19, 0.282),
                (0.255, 0.311),
                (0.30, 0.207),
                (0.808, 0.197),
                (0.924, 0.423),
                (1., 0.817),
            ],
        );
        self.plant([1.746, 0.9425, -2.015], 0.348, blank, blank, 19);
        for (y, r) in [(1.467, 0.27), (1.905, 0.184)] {
            self.vessel(
                [1.955, y, -2.048],
                [r, 0.01, r],
                blank,
                216,
                &[(0., 0.963), (0.5, 1.), (1., 0.963)],
            );
        }
    }

    pub(super) fn den(&mut self, forms: &Forms) {
        let wood = [249., 188., 283., 190.];
        let edge = [245., 191., 248., 224.];
        for x in [-0.676, 0., 0.676] {
            // Recessed cane below the rails. The chart is in repeats per metre.
            self.panel(
                [x, 0.353, -1.242],
                [0.573, 0., 0.],
                [0., 0.531, 0.],
                [0., 0., 630. * 8., 315. * 7.5],
                0x000032,
            );
            for k in [-1., 1.] {
                self.joinery(
                    [x + 0.306 * k, 0.351, -1.238],
                    [0.039, 0.589, 0.039],
                    edge,
                    wood,
                    edge,
                    POLISH,
                );
                self.joinery(
                    [x, 0.351 + 0.283 * k, -1.238],
                    [0.587, 0.037, 0.042],
                    wood,
                    wood,
                    edge,
                    POLISH,
                );
            }
        }
        let brass = [286., 203., 287., 214.];
        for x in [-0.371, -0.301, 0.301, 0.371] {
            self.joinery(
                [x, 0.353, -1.197],
                [0.016, 0.164, 0.021],
                brass,
                brass,
                brass,
                216,
            );
        }
        let rib = [224., 285., 321., 302.];
        // The dining nook occupies the corner under the leaded pendant.
        // The tapered pedestal leaves space for the chair legs.
        let blank = [0.; 4];
        self.vessel(
            [2.12, 0., 1.79],
            [0.351, 0.79, 0.351],
            blank,
            255,
            &[
                (0., 1.),
                (0.052, 0.94),
                (0.13, 0.36),
                (0.79, 0.257),
                (0.93, 0.54),
                (1., 0.73),
            ],
        );
        for angle in [-0.32_f32, 1.18, 3.01] {
            let table = [2.12, 0., 1.79];
            self.chair = Some((table, angle, table));
            self.cushion([2.12, 0.471, 1.242], [0.443, 0.109, 0.418], blank);
            for sign in [-1., 1.] {
                self.stock(
                    [2.12 + sign * 0.188, 0.525, 1.055],
                    [0.034, 1.05, 0.037],
                    255,
                );
                self.stock(
                    [2.12 + sign * 0.188, 0.226, 1.399],
                    [0.036, 0.452, 0.036],
                    255,
                );
                self.stock(
                    [2.12 + sign * 0.188, 0.41, 1.232],
                    [0.033, 0.052, 0.362],
                    255,
                );
            }
            self.stock([2.12, 1.04, 1.055], [0.46, 0.067, 0.055], 255);
            for i in -2..=2 {
                self.stock(
                    [2.12 + i as f32 * 0.066, 0.731, 1.055],
                    [0.033, 0.55, 0.024],
                    197,
                );
            }
        }
        self.chair = None;
        // A bound circular rug sits proud of the wall-to-wall carpet.
        self.drum(
            [0., 0.018, 0.067],
            [2.39, 0.036, 2.39],
            [0.; 4],
            [0.; 4],
            241,
        );
        let pivot = [-2.295, 0., -1.524];
        self.chair = Some((pivot, 0.46, pivot));
        // The low round chair across from the reading lamp.
        self.drum(
            [-2.295, 0.285, -1.524],
            [0.983, 0.495, 0.877],
            rib,
            rib,
            MATTE,
        );
        self.cushion([-2.295, 0.54, -1.517], [0.944, 0.193, 0.845], rib);
        self.cushion([-2.295, 0.817, -1.835], [0.992, 0.647, 0.227], rib);
        for x in [-2.702, -1.888] {
            self.cushion([x, 0.685, -1.541], [0.177, 0.423, 0.713], rib);
        }
        forms.place(
            self,
            4,
            [-2.298, 0.836, -1.602],
            [0.482, 0.471, 0.203],
            [-0.18, -0.21],
            [148., 186., 169., 202.],
            0x490069,
        );
        self.reading_chair();
        self.cushion([2.315, 0.272, -1.352], [0.947, 0.437, 0.867], rib);
        self.cushion([2.315, 0.501, -1.316], [0.894, 0.216, 0.762], rib);
        self.cushion([2.315, 0.906, -1.681], [0.916, 0.89, 0.301], rib);
        for x in [1.907, 2.723] {
            self.cushion([x, 0.541, -1.312], [0.167, 0.413, 0.824], rib);
        }
        forms.place(
            self,
            4,
            [2.171, 0.81, -1.358],
            [0.451, 0.459, 0.212],
            [0.21, -0.293],
            [436., 190., 452., 201.],
            0x490069,
        );
        // Distances along the back, seat, arm and skirt maintain stitch size
        // over the folds. The right selvage falls outside the arm.
        const PATH: &[[f32; 2]] = &[
            [0.125, -1.91],
            [0.85, -1.914],
            [1.252, -1.864],
            [1.332, -1.811],
            [1.368, -1.72],
            [1.362, -1.618],
            [1.283, -1.524],
            [0.954, -1.504],
            [0.711, -1.483],
            [0.656, -1.453],
            [0.641, -1.334],
            [0.648, -1.061],
            [0.639, -0.943],
            [0.592, -0.892],
            [0.482, -0.881],
            [0.174, -0.866],
        ];
        let mut distance = [0.; PATH.len()];
        for (i, pair) in PATH.windows(2).enumerate() {
            distance[i + 1] =
                distance[i] + (pair[0][0] - pair[1][0]).hypot(pair[0][1] - pair[1][1]);
        }
        let point = |u: f32, v: f32| {
            let r = (v * (PATH.len() - 1) as f32).clamp(0., (PATH.len() - 1) as f32);
            let i = (r as usize).min(PATH.len() - 2);
            let blend = |a: f32, b: f32| a + (b - a) * (r - i as f32);
            let s = blend(distance[i], distance[i + 1]);
            let mut y = blend(PATH[i][0], PATH[i + 1][0]);
            let mut z = blend(PATH[i][1], PATH[i + 1][1]);
            // Keep a layer of yarn over the rounded crown and in front
            // of the upholstery even at a trough in the fabric.
            y += 0.042 * ((y - 1.19) / 0.16).clamp(0., 1.);
            z += 0.046 * ((z + 1.63) / 0.10).clamp(0., 1.) * ((y - 0.62) / 0.16).clamp(0., 1.);
            let push = (s - 1.9).clamp(0., 0.45);
            let arm = (1. - ((s - 2.59) * 1.87).powi(2)).max(0.);
            let mut x = 2.025 + 0.742 * u + 0.288 * push;
            let side = (x - 2.791).max(0.) * ((s - 1.41) / 0.59).clamp(0., 1.);
            x -= side * 0.77;
            y += arm * ((u - 0.22) * 1.93).clamp(0., 1.) * 0.245 - side * 1.26;
            y += 0.042 * (u * 7. + 1.).sin() * ((s - 2.7) * 3.).clamp(0., 1.);
            // Scalloped selvage and the low ridges where colour rows meet.
            // The individual plies are in the Cycles bake, below pixel scale
            // at the normal viewing distance.
            let ridge = 0.0022 * (u * TAU * 16. + 0.39 * (s * 43.).sin()).cos();
            x += 0.004 * (s * 119.).sin() * (2. * u - 1.).powi(12);
            let fold =
                ridge + 0.011 * (u * 29. + s * 1.7).sin() + 0.008 * (u * 53. - s * 3.1).cos();
            y += fold + 0.021 * (TAU * u * 2.).sin();
            z += fold * (if s > 1.4 { 1. } else { -1. });
            ([x, y, z], [s * 6.7, u * 4.96])
        };
        self.grid(72, 60, 0x00003c, |u, v| {
            let (p, uv) = point(u, v);
            let diff = |x: V, y: V| at(x, scale(y, -1.));
            let a = diff(point(u + 0.0004, v).0, point(u - 0.0004, v).0);
            let b = diff(point(u, v - 0.0004).0, point(u, v + 0.0004).0);
            let n = unit([
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]);
            (p, n, uv)
        });
        self.chair = None;
        // A second throw lies over the couch back and pools on the seat.
        let point = |u: f32, v: f32| {
            let path = [
                [2.34, 0.63],
                [2.297, 1.156],
                [2.237, 1.266],
                [2.113, 1.299],
                [1.914, 1.297],
                [1.811, 1.237],
                [1.79, 0.811],
                [1.775, 0.662],
                [1.734, 0.639],
                [1.496, 0.637],
                [1.251, 0.638],
                [1.153, 0.597],
                [1.109, 0.398],
            ];
            let t = v.clamp(0., 1.) * (path.len() - 1) as f32;
            let i = (t as usize).min(path.len() - 2);
            let mut s = 0.;
            for (j, pair) in path.windows(2).take(i + 1).enumerate() {
                let dz: f32 = pair[0][0] - pair[1][0];
                s += dz.hypot(pair[0][1] - pair[1][1]) * (t - j as f32).min(1.);
            }
            let lerp = |k: usize| path[i][k] + (t - i as f32) * (path[i + 1][k] - path[i][k]);
            let fold = 0.014 * (u * 27. + s * 1.1).sin() + 0.009 * (u * 51. + s * 3.1).cos();
            let p = [
                0.412 + u * 1.112 + 0.045 * (2.4 * s).sin(),
                lerp(1) - 0.10 * ((lerp(1) - 0.7) / 0.4).clamp(0., 1.) + fold,
                lerp(0) - fold,
            ];
            (p, [s * 6.7, u * 5.84])
        };
        self.grid(48, 48, 60, |u, v| {
            let (p, uv) = point(u, v);
            let a = at(point(u + 0.001, v).0, scale(p, -1.));
            let b = at(point(u, v + 0.001).0, scale(point(u, v - 0.001).0, -1.));
            (
                p,
                unit([
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ]),
                uv,
            )
        });
    }
}
