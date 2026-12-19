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
        // The binding sits below the cut ends. Carry the height field
        // around the lip so the silhouette and its shadow follow the pile.
        let fringe = |angle: f32| {
            0.003 * (angle * 37.).cos()
                + 0.002 * (angle * 113.).sin()
                + 0.0021 * (angle * 67.).cos()
        };
        self.grid(184, 12, 241, |u, v| {
            let a = TAU * u;
            let (s, c) = a.sin_cos();
            let r = 1.195 * v + v * v * fringe(a);
            let (x, z) = (s * r, c * r);
            let wave = (x * 41. + z * 28.).sin() * (z * 35. - x * 19.).cos();
            let h = 0.036 + 0.0021 * wave + v * v * fringe(a) * 0.47;
            (
                [x, h, 0.067 + z],
                unit([-0.043 * wave, 1., 0.06 * (z * 33. + x * 18.).sin()]),
                [u, v],
            )
        });
        self.grid(368, 3, 241, |u, v| {
            let a = TAU * u;
            let (s, c) = a.sin_cos();
            let r = 1.195 + fringe(a) * (1. - v) + 0.003 * (v * PI).sin() - 0.006 * v;
            (
                [s * r, (0.036 + 0.47 * fringe(a)) * (1. - v), 0.067 + c * r],
                unit([s, 1.4 - 1.9 * v, c]),
                [u, v],
            )
        });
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
        self.afghan(true);
        self.chair = None;
        self.afghan(false);
    }

    // Trace the cloth over the crown, back, cushion and skirt. Coordinates
    // are in metres in the furniture frame, before turning the armchair.
    fn afghan(&mut self, chair: bool) {
        let path: &[[f32; 2]] = if chair {
            &[
                [0.29, -1.86],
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
                2.126 + 0.97 * u + 0.045 * ease((t - 7.) / 6.)
            } else {
                0.64 + 1.35 * u + 0.048 * (v * 11.).sin()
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
            y -= drop * (1. - 0.89 * skirt);
            y += fold * (1. - wrap) + skirt * (0.034 * (u * 14.).cos() + 0.017 * (u * 26.).sin());
            z += side
                * (fold * (2. * ease((t - 2.) / 4.) - 1.)
                    + 0.016 * (u * 15. + v * 6.).cos() * skirt);
            [x, y, z]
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
            (
                drape(u, v),
                normal,
                chart[(v / dv).round() as usize * (cols + 1) + (u / du).round() as usize],
            )
        });
    }
}
