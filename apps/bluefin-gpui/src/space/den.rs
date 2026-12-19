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
        self.chair = Some(([2.315, 0., -1.352], -0.955, [1.74, 0., -1.36]));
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
        // Silvered face at x = -6.871. The brass fillet and the two
        // stepped walnut returns sit in front of its optical plane.
        self.stock([-6.915, 1.546, 0.66], [0.057, 0.894, 0.620], 243);
        self.stock([-6.88, 1.546, 0.66], [0.018, 0.768, 0.494], 251);
        for sign in [-1., 1.] {
            for (depth, width, offset, paint) in [
                (-6.865, 0.009, 0.0045, 244),
                (-6.864, 0.031, 0.0245, 243),
                (-6.875, 0.017, 0.05, 255),
                (-6.872, 0.006, 0.061, 244),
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
        self.landscape([-3.433, 1.55, 0.146], 0., 0.205, 0.326, 1);
        self.stock([-6.816, 0.802, 0.66], [0.248, 0.063, 0.852], 255);
        self.stock([-6.826, 0.727, 0.66], [0.225, 0.102, 0.819], 243);
        for sign in [-1., 1.] {
            for x in [-6.895, -6.745] {
                self.stock([x, 0.346, 0.66 + 0.368 * sign], [0.038, 0.692, 0.038], 255);
            }
        }
        for z in [0.472, 0.848] {
            self.stock([-6.709, 0.722, z], [0.015, 0.087, 0.362], 255);
            self.soft([-6.684, 0.722, z], [0.045, 0.029, 0.029], 1., [0.; 4], 216);
        }
        self.plant([-6.815, 0.834, 0.868], 0.321, [0.; 4], [0.; 4], 9);
        self.vessel(
            [-6.815, 0.834, 0.432],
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
            [-6.815, 1.003, 0.432],
            [0.122, 0.145, 0.122],
            [0.; 4],
            188,
            &[(0., 1.), (1., 0.67)],
        );
        // Flared brass ferrules on the small console lamp.
        for y in [0.848, 0.999] {
            self.vessel(
                [-6.815, y, 0.432],
                [0.054, 0.016, 0.054],
                [0.; 4],
                216,
                &[(0., 0.91), (0.31, 1.), (0.72, 0.98), (1., 0.53)],
            );
        }
        // Doorway and wall returns.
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
        self.stock([-5.015, 0.007, 0.66], [3.30, 0.014, 0.681], 241);
    }
    // Continue the room out to the right of the credenza. The floor
    // and ceiling share a common edge with the lounge, without a sill.
    pub(super) fn dining_bay(&mut self) {
        let chart = [0.; 4];
        self.panel(
            [3.05, 1.6, -1.065],
            [0., 0., 3.23],
            [0., 3.2, 0.],
            chart,
            240,
        );
        for (y, k, m) in [(0., -1., 57), (3.2, 1., 195)] {
            self.panel(
                [4.43, y, 1.59],
                [2.76, 0., 0.],
                [0., 0., k * 2.08],
                chart,
                m,
            );
        }
        for sign in [-1., 1.] {
            self.panel(
                [4.43, 1.6, 1.59 + 1.04 * sign],
                [-2.76 * sign, 0., 0.],
                [0., 3.2, 0.],
                chart,
                240,
            );
            self.stock([4.43, 0.068, 1.59 + 1.02 * sign], [2.76, 0.136, 0.04], 243);
        }
        self.panel([5.81, 1.6, 1.59], [0., 0., 2.08], [0., 3.2, 0.], chart, 240);
        // The flush door between the console and the china cabinet.
        self.stock([3.77, 1.072, 0.567], [0.887, 2.144, 0.03], 255);
        for k in [-1., 1.] {
            self.stock([3.77 + k * 0.461, 1.096, 0.602], [0.069, 2.192, 0.078], 243);
        }
        self.stock([3.77, 2.158, 0.602], [0.969, 0.071, 0.078], 243);
        self.soft([4.089, 1.027, 0.633], [0.065, 0.065, 0.081], 1., chart, 216);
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
        self.plant([2.723, 0.764, 0.086], 0.509, blank, blank, 16);
        self.fronds([2.723, 0.871, 0.086], 0.37, 0.78);
        for j in 0..3 {
            let y = 0.764 + j as f32 * 0.036;
            self.stock([2.756, y + 0.017, 1.129], [0.202, 0.031, 0.277], 246);
            self.stock([2.756, y + 0.034, 1.129], [0.213, 0.006, 0.293], 243);
            self.stock([2.652, y + 0.016, 1.129], [0.009, 0.034, 0.29], 217);
        }
    }

    // A crown of arching compound fronds. Alternating pinnae grow from
    // the midrib, taper toward the tips and droop past the shelf edge.
    fn fronds(&mut self, root: V, span: f32, facing: f32) {
        for j in 0..21 {
            let a = j as f32 * 2.399963 + facing;
            let (x, z) = a.sin_cos();
            let reach = span * (0.75 + 0.249 * (a * 4.1).sin());
            let rise = span * (0.405 + 0.164 * (a * 1.32).cos());
            let drop = span * (0.63 + 0.31 * (a * 3.7).sin());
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
            // The curved rachis carries two rows of pinnae. Fold the
            // blade either side of the midrib and resolve the notches
            // in leaf coordinates, down to the pixel footprint.
            self.grid(2, 16, 252, |u, t| {
                let side = 2. * u - 1.;
                let w = side * span * (0.008 + 0.125 * (PI * t.sqrt()).sin());
                let slope = 4. * rise * (1. - 2. * t) - 2. * drop * t;
                let q = at(path(t), [z * w, -0.352 * w.abs(), -x * w]);
                let k = slope / reach;
                (
                    q,
                    unit([-x * k + z * side * 0.39, 1., -z * k - x * side * 0.39]),
                    [u, t],
                )
            });
        }
    }
    fn pothos(&mut self, root: V, height: f32) {
        for i in 0..12 {
            let angle = 2.399963 * i as f32;
            let (x, z) = angle.sin_cos();
            let long = height * (0.44 + 0.25 * (angle * 0.72).cos());
            let up = height * (0.21 + 0.038 * i as f32);
            // One arched petiole and a folded heart-shaped blade.
            let stem = |t: f32| {
                at(
                    root,
                    [x * long * t, up * (1.29 * t - 0.29 * t * t), z * long * t],
                )
            };
            self.grid(1, 2, 218, |u, t| {
                let d = 0.002 * (u - 0.5);
                (
                    at(stem(t), [d * z, 0., -d * x]),
                    unit([-x, 0.34, -z]),
                    [u, t],
                )
            });
            self.grid(4, 6, 218, |u, t| {
                let a = 2. * u - 1.;
                let w = height * 0.146 * (PI * t).sin().max(0.).sqrt() * (1.27 - 0.79 * t);
                let r = height * (0.383 * t - 0.129 * (PI * t).sin() * a.abs());
                let y = height * (0.089 * (PI * t).sin() - 0.268 * t * t) + w * a.abs() * 0.27;
                let p = at(stem(1.), [x * r + z * a * w, y, z * r - x * a * w]);
                let slope = 1.27 * t - 0.24;
                (
                    p,
                    unit([x * slope - z * a * 0.47, 1., z * slope + x * a * 0.47]),
                    [u, t],
                )
            });
        }
    }
    pub(super) fn reading_corner(&mut self) {
        let blank = [0.; 4];
        self.fronds([-1.586, 2.561, -2.41], 0.532, 0.);
        self.fronds([-2.499, 0.803, -0.799], 0.267, 1.37);
        // A low ash-glaze bowl and two coasters under the dome.
        for (x, z) in [(-2.366, -0.478), (-2.346, -0.68)] {
            self.vessel(
                [x, 0.699, z],
                [0.071, 0.009, 0.071],
                blank,
                243,
                &[(0., 1.), (1., 1.), (1., 0.)],
            );
        }
        self.vessel(
            [-2.366, 0.708, -0.478],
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
        // Leaves fan out from the central rosette on the dining table.
        self.pothos([4.39, 0.928, 1.59], 0.315);
        self.pothos([2.723, 0.875, -0.859], 0.244);
        self.pothos([-2.499, 0.795, -0.799], 0.175);
        // Suspended shelf light, with the emitter below its brass bell.
        self.vessel(
            [-1.957, 2.744, -2.174],
            [0.024, 0.456, 0.024],
            blank,
            216,
            &[(0., 1.), (0.13, 0.173), (0.96, 0.173), (1., 1.)],
        );
        self.vessel(
            [-1.957, 2.667, -2.174],
            [0.117, 0.089, 0.117],
            blank,
            216,
            &[(0., 1.), (0.14, 1.), (0.72, 0.42), (1., 0.144)],
        );
        self.vessel(
            [-1.957, 2.644, -2.174],
            [0.065, 0.032, 0.065],
            blank,
            188,
            &[(0., 0.), (0.66, 0.97), (1., 1.)],
        );
        self.vessel(
            [1.463, 0., -2.224],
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
        self.plant([1.218, 0.9425, -2.159], 0.348, blank, blank, 19);
        for (y, r) in [(1.467, 0.27), (1.905, 0.184)] {
            self.vessel(
                [1.463, y, -2.224],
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
            [4.39, 0., 1.59],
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
            let table = [4.39, 0., 1.59];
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
                [1.154 * x, h, -0.191 + z],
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
                    1.154 * s * r,
                    (0.036 + 0.47 * fringe(a)) * (1. - v),
                    -0.191 + c * r,
                ],
                unit([s, 1.4 - 1.9 * v, c]),
                [u, v],
            )
        });
        let pivot = [-2.295, 0., -1.524];
        self.chair = Some((pivot, 0.51, [-1.717, 0., -1.49]));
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
        self.throw_pillow([-2.299, 0.828, -1.676], [0.458, 0.452, 0.19], -0.13, -0.205);
        self.reading_chair();
        self.cushion([2.315, 0.272, -1.352], [0.947, 0.437, 0.867], rib);
        self.cushion([2.315, 0.501, -1.316], [0.894, 0.216, 0.762], rib);
        self.cushion([2.315, 0.906, -1.681], [0.916, 0.89, 0.301], rib);
        for x in [1.907, 2.723] {
            self.cushion([x, 0.541, -1.312], [0.167, 0.413, 0.824], rib);
        }
        self.throw_pillow([2.199, 0.842, -1.305], [0.491, 0.421, 0.209], 0.09, -0.245);
        self.afghan(true);
        self.chair = None;
        self.afghan(false);
        self.throw_pillow([-1.05, 0.887, 1.65], [0.575, 0.542, 0.25], 2.75, -0.294);
        // The curled corduroy edges cast a narrow shadow on the end cushions.
        self.cushion([-1.493, 0.586, 1.682], [0.205, 0.511, 0.96], rib);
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

    // Trace the cloth over the crown, back, cushion and skirt. Coordinates
    // are in metres in the furniture frame, before turning the armchair.
    fn afghan(&mut self, chair: bool) {
        let path: &[[f32; 2]] = if chair {
            &[
                [0.44, -1.86],
                [1.24, -1.854],
                [1.329, -1.819],
                [1.367, -1.753],
                [1.372, -1.655],
                [1.351, -1.572],
                [1.293, -1.523],
                [1.191, -1.506],
                [0.812, -1.489],
                [0.691, -1.467],
                [0.648, -1.424],
                [0.629, -1.32],
                [0.63, -1.126],
                [0.623, -1.014],
                [0.607, -0.949],
                [0.556, -0.904],
                [0.445, -0.893],
                [0.278, -0.89],
                [0.135, -0.854],
            ]
        } else {
            &[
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
            ]
        };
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
            let side = if chair { 1. } else { -1. };
            let fold = 0.011 * (u * 35. + v * 6.).sin()
                + 0.006 * (u * 68. - v * 7.).cos()
                + 0.003 * (u * 115. + v * 9.).sin();
            let mut x = if chair {
                2.198 + 0.915 * u + 0.189 * ease((t - 7.) / 6.) + 0.029 * (t * 0.42).sin()
            } else {
                0.59 + 1.41 * u + 0.089 * (v * 8.2).sin()
            };
            let skirt = ease((t - 13.) / 4.);
            let cross = if chair { 2.82 } else { 1.607 };
            let mut drop = (x - cross).max(0.);
            if chair {
                // Carry the fabric over the top of the 748 mm armrest.
                let over =
                    ease((x - 2.49) / 0.163) * ease((t - 6.) / 3.) * (1. - ease((t - 14.) / 2.));
                // Round the end outside the front cap of the arm. Do not
                // start the vertical fall until the farthest stitch is clear.
                let across = ease((x - 2.49) / 0.148);
                let advance = ease((t - 11.) / 3.) * (1. - ease((t - 15.) / 3.));
                z += across * advance * 0.109;
                let rolled = 0.776 - 0.037 * ease((t - 13.55) / 0.69) - 0.607 * skirt;
                y += over * (rolled - y).max(0.);
                let skirt_over = ease((t - 14.) / 2.);
                z = z.max(-0.951 + 0.114 * skirt_over - 1.5 * (1. - ease((t - 13.) / 1.))) * across
                    + z * (1. - across);
            }
            // Fullness goes into the side fall, with a rolled turn at the edge.
            let wrap = ease(drop / 0.084);
            x += wrap * (0.04 - drop);
            drop *= wrap;
            let edge = (2. * u - 1.).powi(14);
            x += 0.0035 * edge * (t * 5.7).sin() + wrap * fold;
            // The fabric cannot continue down through the carpet.
            y -= drop * (1. - 0.89 * skirt);
            if chair {
                z += 0.019 * (u * 19.3 + t * 0.44).sin() * wrap;
            }
            y += fold * (1. - wrap) + skirt * (0.034 * (u * 14.).cos() + 0.017 * (u * 26.).sin());
            z += side
                * (fold * (2. * ease((t - 2.) / 4.) - 1.)
                    + 0.016 * (u * 15. + v * 6.).cos() * skirt);
            [x, y.max(0.026), z]
        };
        let (cols, rows) = if chair { (72, 60) } else { (48, 48) };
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
            let sign = if chair { -1. } else { 1. };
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
