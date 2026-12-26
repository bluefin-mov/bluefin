//! Cane console and throw shared by the Den's television and receivers.
use super::*;

impl Mesh {
    // Four mitred lengths of moulding, with a shadow gap, a brass slip
    // and a bevel-cut linen mat. Profile coordinates are inset and relief
    // from the wall in metres. The last edge touches the paper.
    pub(super) fn moon_frame(&mut self, wall: f32) {
        let (w, h, y) = (0.738, 0.455, 2.41);
        let profile = [
            (0., 0.002, 243),
            (0., 0.045, 243),
            (0.004, 0.052, 243),
            (0.011, 0.054, 243),
            (0.015, 0.051, 243),
            (0.034, 0.045, 243),
            (0.038, 0.047, 243),
            (0.043, 0.048, 244),
            (0.046, 0.045, 244),
            (0.046, 0.030, 243),
            (0.111, 0.030, 245),
            (0.115, 0.026, 246),
        ];
        for side in 0..4 {
            let sign = if side < 2 { 1. } else { -1. };
            let horizontal = side % 2 == 0;
            let axes = |t, r, z| {
                if horizontal {
                    [t, sign * r, z]
                } else {
                    [sign * r, t, z]
                }
            };
            let (along, across) = if horizontal { (w, h) } else { (h, w) };
            for pair in profile.windows(2) {
                let [(in0, z0, _), (in1, z1, code)] = [pair[0], pair[1]];
                let n = unit(axes(0., z1 - z0, in1 - in0));
                self.grid(12, 1, code, |u, v| {
                    let inset = in0 + v * (in1 - in0);
                    let t = (u * 2. - 1.) * (along - inset);
                    let p = axes(t, across - inset, z0 + v * (z1 - z0));
                    (at([0., y, wall], p), n, [t, inset])
                });
            }
        }
        self.panel(
            [0., y, wall + 0.026],
            [1.246, 0., 0.],
            [0., 0.68, 0.],
            [0., 0., 630., 315.],
            242,
        );
    }

    // Move the entire assembly together, including the feet and the
    // crochet mesh. Its front axis aims between the sofa and the rug.
    pub(super) fn reading_chair(&mut self) {
        self.chair = Some(([2.315, 0., -1.352], -0.655, [2.05, 0., -1.205]));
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
    // Mount the two smaller prints upright. Texture coordinates
    // address the individual openings in the Den gallery sheet, with a
    // separate bevel, mat and outside return on each side.
    pub(super) fn landscape(&mut self, centre: V, yaw: f32, w: f32, h: f32, id: usize) {
        self.chair = Some(([0.; 3], yaw, centre));
        let size = w.min(h);
        let rail = 0.041 * size;
        let border = 0.082 * size;
        for k in [-1., 1.] {
            let outer = rail + border;
            self.stock(
                [k * (0.5 * w + border + 0.5 * rail), 0., 0.026],
                [rail, h + 2. * outer, 0.052],
                243,
            );
            self.stock(
                [0., k * (0.5 * h + border + 0.5 * rail), 0.026],
                [w + 2. * border, rail, 0.052],
                243,
            );
            self.stock(
                [k * (w * 0.5 + border), 0., 0.042],
                [0.007, h + 2. * border, 0.006],
                244,
            );
            self.stock(
                [0., k * (h * 0.5 + border), 0.042],
                [w + 2. * border, 0.007, 0.006],
                244,
            );
        }
        self.panel(
            [0., 0., 0.023],
            [w + 2. * border, 0., 0.],
            [0., h + 2. * border, 0.],
            [0.; 4],
            246,
        );
        let (x, y, w0, h0) = [(258., 2., 50., 96.), (320., 2., 10., 18.)][id];
        self.grid(4, 4, 248, |a, b| {
            (
                [(a - 0.5) * w, (0.5 - b) * h, 0.024],
                [0., 0., 1.],
                [(x + w0 * a) / 512., (y + h0 * b) / 384.],
            )
        });
        self.chair = None;
    }
    pub(super) fn passage(&mut self) {
        // The entry has an open sightline down the runner to a narrow
        // console. Doors sit on either side of the runner, not across it.
        // Silvered face at x = -7.621. The brass fillet and the two
        // stepped walnut returns sit in front of its optical plane.
        self.stock([-7.665, 1.546, 0.66], [0.057, 0.894, 0.620], 243);
        self.stock([-7.63, 1.546, 0.66], [0.018, 0.768, 0.494], 251);
        for sign in [-1., 1.] {
            for (depth, width, offset, paint) in [
                (-7.615, 0.009, 0.0045, 244),
                (-7.614, 0.031, 0.0245, 243),
                (-7.625, 0.017, 0.05, 255),
                (-7.622, 0.006, 0.061, 244),
            ] {
                self.stock(
                    [depth, 1.546, 0.66 + sign * (0.247 + offset)],
                    [0.023, 0.768 + 2. * offset, width],
                    paint,
                );
                self.stock(
                    [depth, 1.546 + sign * (0.384 + offset), 0.66],
                    [0.023, width, 0.494 + 2. * offset + width],
                    paint,
                );
            }
        }
        self.landscape([-4.183, 1.55, -0.199], 0., 0.205, 0.326, 1);
        self.stock([-7.566, 0.802, 0.66], [0.248, 0.063, 0.852], 255);
        self.stock([-7.576, 0.727, 0.66], [0.225, 0.102, 0.819], 243);
        for sign in [-1., 1.] {
            for x in [-7.645, -7.495] {
                self.stock([x, 0.346, 0.66 + 0.368 * sign], [0.038, 0.692, 0.038], 255);
            }
        }
        for z in [0.472, 0.848] {
            self.stock([-7.459, 0.722, z], [0.015, 0.087, 0.362], 255);
            self.soft([-7.434, 0.722, z], [0.045, 0.029, 0.029], 1., [0.; 4], 216);
        }
        self.fern([-7.565, 0.834, 0.868], 0.167, 13);
        self.vessel(
            [-7.565, 0.834, 0.432],
            [0.096, 0.302, 0.096],
            [0.; 4],
            216,
            &[
                (0., 0.74),
                (0.07, 0.71),
                (0.12, 0.13),
                (0.57, 0.14),
                (0.59, 0.68),
                (1., 0.42),
            ],
        );
        self.vessel(
            [-7.565, 1.003, 0.432],
            [0.122, 0.145, 0.122],
            [0.; 4],
            188,
            &[(0., 1.), (1., 0.67)],
        );
        // Flared brass ferrules on the small console lamp.
        for y in [0.848, 0.999] {
            self.vessel(
                [-7.565, y, 0.432],
                [0.054, 0.016, 0.054],
                [0.; 4],
                216,
                &[(0., 0.91), (0.31, 1.), (0.72, 0.98), (1., 0.53)],
            );
        }
        // Doorway and wall returns.
        for (a, b, y, h) in [
            (-2.68, -0.2, 1.6, 3.2),
            (1.52, 3.44, 1.6, 3.2),
            (-0.2, 1.52, 2.885, 0.63),
        ] {
            self.panel(
                [-3.8, y, (a + b) * 0.5],
                [0., 0., a - b],
                [0., h, 0.],
                [0.; 4],
                240,
            );
        }
        for sign in [-1., 1.] {
            let z = 0.66 + sign * 0.86;
            self.panel(
                [-5.75, 1.285, z],
                [-3.9 * sign, 0., 0.],
                [0., 2.57, 0.],
                [0.; 4],
                240,
            );
            self.stock([-3.769, 1.30, z], [0.094, 2.60, 0.079], 197);
            self.stock([-5.75, 0.069, z - sign * 0.022], [3.91, 0.138, 0.044], 197);
            for x in [-5.02, -6.74] {
                self.stock([x, 1.02, z - sign * 0.025], [0.85, 2.04, 0.046], 255);
                for y in [0.547, 1.519] {
                    for dx in [-0.313, 0.313] {
                        self.stock([x + dx, y, z - sign * 0.055], [0.024, 0.772, 0.017], 243);
                    }
                    for dy in [-0.375, 0.375] {
                        self.stock([x, y + dy, z - sign * 0.055], [0.602, 0.021, 0.017], 243);
                    }
                }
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
                    [0.035, 0.109, 0.049],
                    216,
                );
                self.soft(
                    [x + 0.29, 1.035, z - sign * 0.141],
                    [0.062, 0.061, 0.074],
                    1.,
                    [0.; 4],
                    216,
                );
            }
        }
        self.stock([-3.769, 2.574, 0.66], [0.094, 0.092, 1.81], 197);
        self.panel(
            [-7.7, 1.285, 0.66],
            [0., 0., -1.72],
            [0., 2.57, 0.],
            [0.; 4],
            240,
        );
        self.panel(
            [-5.75, 0., 0.66],
            [3.9, 0., 0.],
            [0., 0., -1.72],
            [0.; 4],
            57,
        );
        self.panel(
            [-5.75, 2.57, 0.66],
            [3.9, 0., 0.],
            [0., 0., 1.72],
            [0.; 4],
            195,
        );
        for x in [-5.27, -6.91] {
            self.hall_pendant(x);
        }
        self.stock([-5.765, 0.007, 0.66], [3.30, 0.014, 0.92], 241);
    }
    // Continue the room out to the right of the credenza. The floor
    // and ceiling share a common edge with the lounge, without a sill.
    pub(super) fn dining_bay(&mut self) {
        let chart = [0.; 4];
        for (y, k, m) in [(0., -1., 57), (3.2, 1., 195)] {
            self.panel(
                [5.41, y, 0.38],
                [3.22, 0., 0.],
                [0., 0., k * 6.12],
                chart,
                m,
            );
        }
        for sign in [-1., 1.] {
            self.panel(
                [5.41, 1.6, 0.38 + 3.06 * sign],
                [-3.22 * sign, 0., 0.],
                [0., 3.2, 0.],
                chart,
                240,
            );
            self.stock([5.41, 0.068, 0.38 + 3.04 * sign], [3.22, 0.136, 0.04], 243);
        }
        self.panel([7.02, 1.6, 0.38], [0., 0., 6.12], [0., 3.2, 0.], chart, 240);
        // The flush door between the console and the china cabinet.
        self.stock([5.875, 1.072, -2.663], [0.887, 2.144, 0.03], 255);
        for k in [-1., 1.] {
            self.stock(
                [5.875 + k * 0.461, 1.096, -2.628],
                [0.069, 2.192, 0.078],
                243,
            );
        }
        self.stock([5.875, 2.158, -2.628], [0.969, 0.071, 0.078], 243);
        self.soft(
            [6.194, 1.027, -2.597],
            [0.065, 0.065, 0.081],
            1.,
            chart,
            216,
        );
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
        self.vessel(
            [2.847, 1.201, 0.487],
            [0.18, 0.149, 0.18],
            blank,
            216,
            &[
                (0., 1.),
                (0.07, 1.),
                (0.39, 0.914),
                (0.7, 0.68),
                (0.94, 0.35),
                (1., 0.),
            ],
        );
        self.vessel(
            [2.847, 1.175, 0.487],
            [0.081, 0.032, 0.081],
            blank,
            188,
            &[(0., 0.), (0.42, 1.), (1., 1.)],
        );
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
        self.trailer([2.713, 0.764, 0.086], 0.128, 0.54, -1.57);
        for j in 0..3 {
            let y = 0.764 + j as f32 * 0.036;
            self.stock([2.756, y + 0.017, 1.129], [0.202, 0.031, 0.277], 246);
            self.stock([2.756, y + 0.034, 1.129], [0.213, 0.006, 0.293], 243);
            self.stock([2.652, y + 0.016, 1.129], [0.009, 0.034, 0.29], 217);
        }
    }

    pub(super) fn reading_corner(&mut self) {
        let blank = [0.; 4];
        self.fern([-2.884, 0.699, -0.959], 0.289, 23);
        // A low ash-glaze bowl and two coasters under the dome.
        for (x, z) in [(-2.90, -0.646), (-2.813, -0.807)] {
            self.vessel(
                [x, 0.699, z],
                [0.071, 0.009, 0.071],
                blank,
                243,
                &[(0., 1.), (1., 1.), (1., 0.)],
            );
        }
        self.vessel(
            [-2.90, 0.708, -0.646],
            [0.066, 0.046, 0.066],
            blank,
            217,
            &[
                (0., 0.68),
                (0.16, 0.71),
                (0.8, 1.),
                (1., 1.),
                (1., 0.89),
                (0.27, 0.56),
                (0.27, 0.),
            ],
        );
        // Suspended shelf light, with the emitter below its brass bell.
        self.vessel(
            [-2.135, 2.994, -2.19],
            [0.024, 0.206, 0.024],
            blank,
            216,
            &[(0., 1.), (0.13, 0.173), (0.96, 0.173), (1., 1.)],
        );
        self.vessel(
            [-2.135, 2.917, -2.19],
            [0.117, 0.089, 0.117],
            blank,
            216,
            &[(0., 1.), (0.14, 1.), (0.72, 0.42), (1., 0.144)],
        );
        self.vessel(
            [-2.135, 2.894, -2.19],
            [0.065, 0.032, 0.065],
            blank,
            188,
            &[(0., 0.), (0.66, 0.97), (1., 1.)],
        );
        self.vessel(
            [1.641, 0., -2.228],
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
        self.trailer([1.433, 0.9425, -2.106], 0.093, 0.132, 0.);
        // Folded shade outside the translucent diffuser. The two wire
        // rings sandwich the shade at its top and bottom openings.
        self.grid(144, 3, 188, |u, v| {
            let a = u * TAU;
            let (s, c) = a.sin_cos();
            let r = 0.272 - 0.086 * v + 0.005 * (36. * a).cos();
            let d = 0.54 * (36. * a).sin();
            (
                [1.641 + s * r, 1.472 + 0.433 * v, -2.228 + c * r],
                unit([s + c * d, 0.199, c - s * d]),
                [u, 1. - v],
            )
        });
        for (y, r) in [
            (0.945, 0.102),
            (1.396, 0.057),
            (1.435, 0.055),
            (1.503, 0.061),
        ] {
            self.vessel(
                [1.641, y, -2.228],
                [r, 0.021, r],
                blank,
                216,
                &[(0., 0.82), (0.24, 1.), (0.72, 0.975), (1., 0.79)],
            );
        }
        self.vessel(
            [1.641, 1.902, -2.228],
            [0.024, 0.063, 0.024],
            blank,
            216,
            &[(0., 0.46), (0.37, 0.76), (0.75, 0.851), (1., 0.)],
        );
        for (y, r) in [(1.467, 0.27), (1.905, 0.184)] {
            self.vessel(
                [1.641, y, -2.228],
                [r, 0.01, r],
                blank,
                216,
                &[(0., 0.963), (0.5, 1.), (1., 0.963)],
            );
        }
    }

    pub(super) fn den(&mut self) {
        let wood = [249., 188., 283., 190.];
        let edge = [245., 191., 248., 224.];
        for x in [-0.676, 0., 0.676] {
            // Recessed cane below the rails. The chart is in repeats per metre.
            self.panel(
                [x, 0.353, -1.671],
                [0.573, 0., 0.],
                [0., 0.531, 0.],
                [0., 0., 630. * 8., 315. * 7.5],
                0x000032,
            );
            for k in [-1., 1.] {
                self.joinery(
                    [x + 0.306 * k, 0.351, -1.667],
                    [0.039, 0.589, 0.039],
                    edge,
                    wood,
                    edge,
                    POLISH,
                );
                self.joinery(
                    [x, 0.351 + 0.283 * k, -1.667],
                    [0.587, 0.037, 0.042],
                    wood,
                    wood,
                    edge,
                    POLISH,
                );
            }
        }
        // The original has a shadow line below the overhanging lid,
        // three framed cane fronts, and a continuous recessed plinth.
        self.stock([0., 0.042, -1.703], [2.093, 0.077, 0.102], 243);
        self.stock([0., 0.658, -1.662], [2.121, 0.035, 0.059], 255);
        for side in [-1., 1.] {
            self.stock([side * 1.033, 0.359, -1.672], [0.048, 0.603, 0.082], 255);
        }
        for x in [-0.676, 0., 0.676] {
            for side in [-1., 1.] {
                self.stock(
                    [x + side * 0.281, 0.352, -1.656],
                    [0.011, 0.528, 0.026],
                    243,
                );
                self.stock(
                    [x, 0.352 + side * 0.259, -1.656],
                    [0.566, 0.012, 0.026],
                    243,
                );
            }
        }
        let brass = [286., 203., 287., 214.];
        for x in [-0.371, -0.301, 0.301, 0.371] {
            self.joinery(
                [x, 0.353, -1.626],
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
            [5.35, 0., 1.03],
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
        for angle in [-0.732_f32, 0.837, 2.303, 3.991] {
            let table = [5.35, 0., 1.03];
            self.chair = Some(([0.; 3], angle, table));
            for k in [-1., 1.] {
                for edge in [-1., 1.] {
                    self.stock(
                        [k * 0.197, 0.22, -0.621 + edge * 0.179],
                        [0.034, 0.44, 0.035],
                        243,
                    );
                }
                self.stock([k * 0.199, 0.594, -0.814], [0.032, 0.43, 0.039], 255);
            }
            self.soft(
                [0., 0.456, -0.625],
                [0.489, 0.116, 0.474],
                0.64,
                [0.; 4],
                249,
            );
            self.soft(
                [0., 0.853, -0.824],
                [0.514, 0.379, 0.105],
                0.61,
                [0.; 4],
                249,
            );
        }
        self.chair = None;
        // The binding sits below the cut ends. Carry the height field
        // around the lip so the silhouette and its shadow follow the pile.
        let fringe = |angle: f32| {
            0.003 * (angle * 37.).cos()
                + 0.002 * (angle * 113.).sin()
                + 0.0021 * (angle * 67.).cos()
        };
        self.grid(152, 12, 241, |u, v| {
            let a = TAU * u;
            let (s, c) = a.sin_cos();
            let r = 1.315 * v + v * v * fringe(a);
            let (x, z) = (s * r, c * r);
            let wave = (x * 41. + z * 28.).sin() * (z * 35. - x * 19.).cos();
            let h = 0.036 + 0.0021 * wave + v * v * fringe(a) * 0.47;
            (
                [1.36 * x, h, 0.16 + z],
                unit([-0.043 * wave, 1., 0.06 * (z * 33. + x * 18.).sin()]),
                [u, v],
            )
        });
        self.grid(272, 3, 241, |u, v| {
            let a = TAU * u;
            let (s, c) = a.sin_cos();
            let r = 1.315 + fringe(a) * (1. - v) + 0.003 * (v * PI).sin() - 0.006 * v;
            (
                [
                    1.36 * s * r,
                    (0.036 + 0.47 * fringe(a)) * (1. - v),
                    0.16 + c * r,
                ],
                unit([s, 1.4 - 1.9 * v, c]),
                [u, v],
            )
        });
        let pivot = [-2.295, 0., -1.524];
        self.chair = Some((pivot, 0.51, [-2.01, 0., -1.193]));
        // The reference swivel chair has a continuous horseshoe back.
        // Carry its corduroy around the roll and down to the swivel base.
        self.vessel(
            [-2.295, 0.042, -1.524],
            [0.46, 0.418, 0.439],
            rib,
            105,
            &[
                (0., 0.89),
                (0.08, 0.98),
                (0.17, 1.),
                (0.82, 1.),
                (0.96, 0.99),
                (1., 0.96),
            ],
        );
        self.vessel(
            [-2.295, 0.437, -1.496],
            [0.456, 0.164, 0.425],
            rib,
            105,
            &[
                (0., 0.91),
                (0.09, 0.99),
                (0.13, 0.977),
                (0.22, 1.),
                (0.76, 1.),
                (0.86, 0.99),
                (0.91, 0.972),
                (0.962, 0.84),
                (1., 0.),
            ],
        );
        self.grid(42, 14, 105, |u, v| {
            let a = (u - 0.5) * 4.25;
            let (sn, cs) = a.sin_cos();
            let (sy, cy) = (TAU * v).sin_cos();
            let round = |x: f32| x.signum() * x.abs().powf(0.53);
            let cap = (u.min(1. - u) * 16.).min(1.);
            let r = 0.426 + 0.081 * round(cy) * cap;
            let top = 0.733 + 0.406 * (0.5 + 0.5 * cs).powi(2);
            let y = 0.097 + (top - 0.097) * (0.50 + 0.5 * round(sy));
            (
                [-2.295 + sn * r, y, -1.524 - cs * r * 0.948],
                unit([sn * cy, sy * 0.34, -cs * cy]),
                [u, v],
            )
        });
        // Twin rolled welts round the swivel seat, following the actual
        // ellipse rather than a stripe in the upholstery texture.
        for y in [0.464, 0.579] {
            self.grid(48, 5, 105, |u, v| {
                let (s, c) = (u * TAU).sin_cos();
                let (a, b) = (v * TAU).sin_cos();
                (
                    [
                        -2.295 + s * (0.449 + 0.006 * b),
                        y + 0.006 * a,
                        -1.496 + c * (0.421 + 0.006 * b),
                    ],
                    [s * b, a, c * b],
                    [u, v],
                )
            });
        }
        self.throw_pillow([-2.299, 0.828, -1.676], [0.458, 0.452, 0.19], -0.13, -0.205);
        self.reading_chair();
        for (centre, size) in chair::CUSHIONS {
            self.cushion(centre, size, rib);
        }
        self.throw_pillow(
            [2.222, 0.821, -1.213],
            [0.477, 0.434, 0.221],
            -0.172,
            -0.563,
        );
        self.chair_throw();
        self.chair = Some(([0.; 3], 0., [0., 0., 0.83]));
        self.sofa_throw();
        self.throw_pillow([-1.05, 0.887, 1.65], [0.575, 0.542, 0.25], 2.75, -0.294);
        // The curled corduroy edges cast a narrow shadow on the end cushions.
        self.cushion([-1.493, 0.586, 1.682], [0.205, 0.511, 0.96], rib);
        self.chair = None;
    }

    // Two sewn panels share a pinched perimeter. Short tucks run
    // inward from the seams and the filling rounds the centre.
    fn throw_pillow(&mut self, centre: V, size: V, yaw: f32, tilt: f32) {
        let (sy, cy) = yaw.sin_cos();
        let (sx, cx) = tilt.sin_cos();
        let rotate = |[x, y, z]: V| {
            let (y, z) = (y * cx - z * sx, z * cx + y * sx);
            [x * cy + z * sy, y, z * cy - x * sy]
        };
        for k in [-1., 1.] {
            let surface = |a: f32, b: f32| {
                let shell = ((1. - a * a) * (1. - b * b)).max(0.);
                let fold = (a * 19. + b * 4.).sin() * (b * 13. + a * 4.).cos();
                let loft = shell.powf(0.446) * (1. + 0.108 * fold * (1. - shell));
                let x = a * (1. - 0.112 * (1. - b * b));
                let y = b * (1. - 0.125 * (1. - a * a)) + 0.034 * a;
                rotate([
                    size[0] * x * 0.5,
                    size[1] * y * 0.5,
                    size[2] * k * loft * 0.5,
                ])
            };
            self.grid(16, 16, 253, |u, v| {
                let (a, b) = ((2. * u - 1.) * k, 2. * v - 1.);
                let da = at(surface(a + 0.012, b), scale(surface(a - 0.012, b), -1.));
                let db = at(surface(a, b + 0.012), scale(surface(a, b - 0.012), -1.));
                let normal = scale(
                    [
                        da[1] * db[2] - da[2] * db[1],
                        da[2] * db[0] - da[0] * db[2],
                        da[0] * db[1] - da[1] * db[0],
                    ],
                    k,
                );
                (at(centre, surface(a, b)), unit(normal), [u, v])
            });
        }
    }

    // The whole throw is one continuous sheet. The solver runs offline,
    // retaining the flat yarn coordinates as the fabric settles and folds.
    fn chair_throw(&mut self) {
        use chair::{COLS, ROWS, STEP};
        const W: usize = COLS + 1;
        const DATA: &[u8; 3 * W * (ROWS + 1) + 3] =
            include_bytes!("../../assets/cabinets/throw.bin");
        let mut points = vec![[0.; 3]; W * (ROWS + 1)];
        let mut p = [0, 2, 4].map(|i| i16::from_le_bytes([DATA[i], DATA[i + 1]]));
        for j in 0..=ROWS {
            for i in 0..=COLS {
                let k = j * W + i;
                if k > 0 {
                    for axis in 0..3 {
                        p[axis] += DATA[3 + k * 3 + axis] as i8 as i16;
                    }
                }
                let col = if j % 2 == 0 { i } else { COLS - i };
                points[j * W + col] = p.map(|q| q as f32 * 0.0005);
            }
        }
        // Centre the cubic interpolant at the physical knots, including
        // the free edges. Its derivatives also define the shading normal.
        let cubic = |[a, b, c, d]: [V; 4], t: f32| -> (V, V) {
            let m = scale(at(c, scale(a, -1.)), 0.5);
            let n = scale(at(d, scale(b, -1.)), 0.5);
            let e = at(c, scale(b, -1.));
            let u = at(scale(e, 3.), scale(at(scale(m, 2.), n), -1.));
            let v = at(at(m, n), scale(e, -2.));
            (
                at(b, scale(at(m, scale(at(u, scale(v, t)), t)), t)),
                at(m, scale(at(scale(u, 2.), scale(v, 3. * t)), t)),
            )
        };
        let sample = |u: f32, v: f32| {
            let x = u * COLS as f32;
            let y = v * ROWS as f32;
            let col = (x as usize).min(COLS - 1);
            let row = (y as usize).min(ROWS - 1);
            let rows: [(V, V); 4] = std::array::from_fn(|j| {
                let base = (row + j).saturating_sub(1).min(ROWS) * W;
                cubic(
                    std::array::from_fn(|i| points[base + (col + i).saturating_sub(1).min(COLS)]),
                    x - col as f32,
                )
            });
            let (point, dv) = cubic(rows.map(|p| p.0), y - row as f32);
            let (du, _) = cubic(rows.map(|p| p.1), y - row as f32);
            let normal = unit([
                dv[1] * du[2] - dv[2] * du[1],
                dv[2] * du[0] - dv[0] * du[2],
                dv[0] * du[1] - dv[1] * du[0],
            ]);
            (point, normal, [y * STEP / 0.096, x * STEP / 0.096])
        };
        self.grid(COLS, ROWS, 60, sample);
        // Round the binding over all four edges. Its width is independent
        // of the spacing between light probes and the viewing angle.
        for edge in 0..4 {
            let along = edge < 2;
            let side = (edge % 2) as f32;
            let sign = 2. * side - 1.;
            self.grid(4, if along { ROWS } else { COLS }, 60, |u, t| {
                let eval = |s| if along { sample(s, t) } else { sample(t, s) };
                let (p, n, uv) = eval(side);
                let inward = eval(side - sign * 0.003).0;
                let outward = unit(at(p, scale(inward, -1.)));
                let (s, c) = (u * PI).sin_cos();
                let dir = unit(at(scale(n, c), scale(outward, s)));
                (at(p, scale(dir, 0.0045)), dir, uv)
            });
        }
    }

    fn sofa_throw(&mut self) {
        let path: &[[f32; 2]] = &[
            [0.57, 2.274],
            [1.034, 2.251],
            [1.133, 2.222],
            [1.179, 2.152],
            [1.19, 2.048],
            [1.182, 1.956],
            [1.147, 1.883],
            [1.059, 1.842],
            [0.836, 1.818],
            [0.713, 1.787],
            [0.659, 1.727],
            [0.642, 1.639],
            [0.641, 1.386],
            [0.631, 1.252],
            [0.591, 1.171],
            [0.538, 1.135],
            [0.432, 1.12],
            [0.265, 1.099],
            [0.173, 1.087],
        ];
        let ease = |x: f32| {
            let x = x.clamp(0., 1.);
            x * x * (3. - 2. * x)
        };
        let drape = |u: f32, v: f32| {
            let t = v.clamp(0., 1.) * (path.len() - 1) as f32;
            let j = (t as usize).min(path.len() - 2);
            let a = t - j as f32;
            let coord = |k: usize| {
                // Local monotone tangents keep the bends within the anchors.
                let slope = |i: usize| {
                    let l = path[i][k] - path[i.saturating_sub(1)][k];
                    let r = path[(i + 1).min(path.len() - 1)][k] - path[i][k];
                    if l * r > 0. { 2. * l * r / (l + r) } else { 0. }
                };
                path[j][k]
                    + (path[j + 1][k] - path[j][k]) * ease(a)
                    + a * (1. - a) * ((1. - a) * slope(j) - a * slope(j + 1))
            };
            let (mut y, mut z) = (coord(0), coord(1));
            let side = -1.;
            let fold = 0.011 * (u * 35. + v * 6.).sin()
                + 0.006 * (u * 68. - v * 7.).cos()
                + 0.003 * (u * 115. + v * 9.).sin();
            let mut x = 0.59 + 1.41 * u + 0.089 * (v * 8.2).sin();
            let skirt = ease((t - 13.) / 4.);
            let cross = 1.607;
            let mut drop = (x - cross).max(0.);
            // Fullness goes into the side fall, with a rolled turn at the edge.
            let wrap = ease(drop / 0.084);
            x += wrap * (0.04 - drop);
            drop *= wrap;
            let edge = (2. * u - 1.).powi(14);
            x += 0.0035 * edge * (t * 5.7).sin() + wrap * fold;
            // The fabric cannot continue down through the carpet.
            y -= drop * (1. - 0.89 * skirt);
            y += fold * (1. - wrap) + skirt * (0.034 * (u * 14.).cos() + 0.017 * (u * 26.).sin());
            z += side
                * (fold * (2. * ease((t - 2.) / 4.) - 1.)
                    + 0.016 * (u * 15. + v * 6.).cos() * skirt);
            // Keep the valleys of each fold above the sofa's rounded core,
            // including its 12 mm crown. Ease into contact over the last
            // centimetre so that yarn highlights follow a continuous normal.
            let mut point = [x, y.max(0.026), z];
            for (centre, size) in [
                ([1.04, 0.34, 1.67], [1.11, 0.56, 1.03]),
                ([1.04, 0.72, 2.05], [1.08, 0.90, 0.38]),
            ] {
                let radius = (size[2] * 0.38_f32).min(0.152);
                let offset = [0, 1, 2].map(|i| {
                    let d = point[i] - centre[i];
                    let half = size[i] * 0.5 - radius;
                    d - d.clamp(-half, half)
                });
                let dist = (offset[0].powi(2) + offset[1].powi(2) + offset[2].powi(2)).sqrt();
                let lift = radius + 0.018 - dist;
                if lift > -0.010 && dist > 0. {
                    let blend = (0.010 - lift.abs()).max(0.);
                    let push = lift.max(0.) + blend * blend / 0.040;
                    point = at(point, scale(offset, push / dist));
                }
            }
            point
        };
        let (cols, rows) = (48, 48);
        // Accumulate arc length on each warp and weft. The swatch has
        // 4 groups of 3 double crochets by 6 courses in 96 mm.
        let mut chart = vec![[0.; 2]; (cols + 1) * (rows + 1)];
        let step = |a: V, b: V| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]) / 0.096;
        let (du, dv) = (1. / cols as f32, 1. / rows as f32);
        for j in 0..=rows {
            for i in 0..=cols {
                let k = j * (cols + 1) + i;
                let (u, v) = (i as f32 * du, j as f32 * dv);
                let p = drape(u, v);
                if j > 0 {
                    chart[k][0] = chart[k - cols - 1][0] + step(p, drape(u, v - dv));
                }
                if i > 0 {
                    chart[k][1] = chart[k - 1][1] + step(p, drape(u - du, v));
                }
            }
        }
        self.grid(cols, rows, 60, |u, v| {
            let a = at(drape(u + du * 0.5, v), scale(drape(u - du * 0.5, v), -1.));
            let b = at(drape(u, v + dv * 0.5), scale(drape(u, v - dv * 0.5), -1.));
            let sign = 1.;
            let normal = unit(scale(
                [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ],
                sign,
            ));
            (drape(u, v), normal, {
                // Even spacing along the folds keeps the knit attached to the drape.
                let x = u * cols as f32;
                let y = v * rows as f32;
                let ix = (x as usize).min(cols - 1);
                let iy = (y as usize).min(rows - 1);
                let k = iy * (cols + 1) + ix;
                std::array::from_fn(|axis| {
                    let row = |i: usize| {
                        chart[i][axis] + (x - ix as f32) * (chart[i + 1][axis] - chart[i][axis])
                    };
                    let near = row(k);
                    near + (row(k + cols + 1) - near) * (y - iy as f32)
                })
            })
        });
    }
}
