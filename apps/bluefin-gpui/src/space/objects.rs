//! Small furnishings use the room's own colour charts. Dimensions are in
//! scene metres. They participate in shadow and bounce rays at bake time.
use super::*;

impl Mesh {
    // A surface of revolution with independent normals along the profile.
    // A low segment count is sufficient for the small ceramic and brass parts.
    pub(super) fn vessel(
        &mut self,
        c: V,
        size: V,
        chart: Chart,
        finish: u32,
        profile: &[(f32, f32)],
    ) {
        self.grid(
            if matches!(finish, 189 | 190) { 32 } else { 16 },
            profile.len() - 1,
            finish,
            |u, v| {
                let j = (v * (profile.len() - 1) as f32).round() as usize;
                let (y, r) = profile[j];
                let (a, b) = profile[j.saturating_sub(1)];
                let (d, e) = profile[(j + 1).min(profile.len() - 1)];
                let (s, k) = (TAU * u).sin_cos();
                let n = unit([
                    s * (d - a) / size[0],
                    (b - e) / size[1],
                    k * (d - a) / size[2],
                ]);
                (
                    at(c, [s * r * size[0], y * size[1], k * r * size[2]]),
                    n,
                    if finish == 189 || finish == 190 {
                        [u, y]
                    } else {
                        map(chart, 0.5 + 0.5 * s, 1. - y)
                    },
                )
            },
        );
    }

    fn rear_rail(&mut self, c: V, size: V) {
        let cut = [247., 185., 254., 213.];
        self.joinery(c, size, cut, cut, cut, 192);
    }
    // Build the rear wall in the correct plane. Reuse the original prints
    // and shelves as isolated charts, without the pendant baked into them.
    pub(super) fn rear_finish(&mut self, id: usize, z: f32, h: f32, width: f32) {
        for (y, d) in [(h - 0.053, 0.087), (h - 0.117, 0.041), (0.088, 0.137)] {
            self.rear_rail([0., y, z - 0.042], [2. * width, d, d]);
        }
        let frame = |room: &mut Self, x: f32, y: f32, w: f32, h: f32, chart: Chart| {
            room.panel([x, y, z - 0.041], [-w, 0., 0.], [0., h, 0.], chart, 145);
            for sign in [-1., 1.] {
                room.rear_rail(
                    [x + sign * w * 0.5, y, z - 0.044],
                    [0.045, h + 0.045, 0.054],
                );
                room.rear_rail([x, y + sign * h * 0.5, z - 0.044], [w, 0.045, 0.054]);
            }
        };
        match id {
            0 | 2 => {
                let x = if id == 0 { 0.96 } else { 0.59 };
                let w = if id == 0 { 1.37 } else { 2.61 };
                for side in [-1., 0., 1.] {
                    self.rear_rail([x + side * w * 0.5, 1.24, z - 0.152], [0.056, 2.48, 0.29]);
                }
                for j in 0..=4 {
                    let y = 0.68 + 0.446 * j as f32;
                    self.rear_rail([x, y, z - 0.152], [w + 0.076, 0.045, 0.315]);
                    if j == 4 {
                        break;
                    }
                    for sign in [-1., 1.] {
                        // Rounded bindings jut out from the shelf by different
                        // amounts. Each has its own head, shoulders and spine.
                        let count = if id == 0 { 10 } else { 12 };
                        let width = (w * 0.5 - 0.069) / count as f32;
                        for book in 0..count {
                            let seed = (book as f32 + 19. * j as f32 + 53. * sign) * 2.381;
                            let center = x
                                + sign * w * 0.25
                                + width * (book as f32 + 0.5 - count as f32 * 0.5);
                            let depth = z - 0.277 + 0.033 * seed.sin();
                            let height = 0.314 + 0.052 * (seed * 5.).cos() + 0.022 * seed.sin();
                            self.grid(3, 1, 193, |u, v| {
                                let angle = (u - 0.5) * 2.69;
                                let (sx, sz) = angle.sin_cos();
                                (
                                    [
                                        center + sx * width * 0.504,
                                        y + 0.022 + (1. - v) * height,
                                        depth - 0.016 * sz,
                                    ],
                                    unit([sx * 0.36, 0., -sz]),
                                    [u + seed.floor() * 2., v],
                                )
                            });
                        }
                    }
                }
                self.plant(
                    [x - 0.13, 2.49, z - 0.192],
                    0.458,
                    [178., 114., 185., 119.],
                    [199., 97., 210., 105.],
                    13,
                );
                if id == 0 {
                    frame(self, -1.59, 1.629, 0.62, 1.024, [117., 114., 138., 151.]);
                    self.drum(
                        [2.12, 0.808, 1.79],
                        [1.16, 0.049, 1.16],
                        [250., 183., 277., 188.],
                        [270., 176., 335., 182.],
                        255,
                    );
                    self.plant(
                        [2.12, 0.838, 1.79],
                        0.417,
                        [174., 116., 180., 120.],
                        [205., 90., 211., 105.],
                        10,
                    );
                }
            }
            1 => {
                frame(self, -0.62, 2.271, 0.924, 0.66, [261., 106., 286., 131.]);
                frame(self, 0.62, 2.271, 0.924, 0.66, [345., 114., 368., 131.]);
                self.rear_rail([0., 0.886, z - 0.238], [2.354, 0.069, 0.46]);
                self.plant(
                    [0., 0.93, z - 0.26],
                    0.711,
                    [204., 201., 213., 211.],
                    [208., 155., 218., 167.],
                    17,
                );
            }
            3 => {
                for j in -3..=3 {
                    self.rear_rail([j as f32 * 0.813, 1.563, z - 0.017], [0.018, 3.09, 0.032]);
                }
            }
            4 => {
                for k in [-1., 1.] {
                    self.rear_rail([k * 0.515, 1.56, z - 0.045], [1.016, 3.12, 0.068]);
                    for x in [0.08, 0.98, 1.72, 3.39, 4.13] {
                        self.rear_rail([k * x, 2.172, z - 0.094], [0.045, 4.34, 0.056]);
                    }
                    for y in [2.78, 3.09, 3.68, 4.16] {
                        self.rear_rail([k * 2.252, y, z - 0.112], [4.51, 0.059, 0.086]);
                    }
                }
            }
            _ => {}
        }
    }

    // The rear fixtures sit in front of the wall finish. The angular UV
    // follows the glass around the whole bowl, including its underside.
    pub(super) fn rear_fixtures(&mut self, id: usize) {
        let brass = [311., 62., 313., 69.];
        let glass = [310., 36., 318., 44.];
        let top = [
            (0., 1.),
            (0.12, 0.88),
            (0.21, 0.12),
            (0.95, 0.12),
            (1., 0.53),
        ];
        match id {
            0 | 2 => {
                let (x, z) = if id == 0 {
                    (-1.44, 2.08)
                } else {
                    (-1.74, 2.12)
                };
                self.vessel([x, 2.315, z], [0.068, 0.885, 0.068], brass, 216, &top);
                if id == 0 {
                    // Cream hall bowl and the amber leaded pendant over the table.
                    self.vessel([2.12, 2., 1.79], [0.053, 1.2, 0.053], brass, 216, &top);
                    self.vessel(
                        [2.12, 1.821, 1.79],
                        [0.055, 0.135, 0.055],
                        glass,
                        194,
                        &[
                            (0., 0.),
                            (0.09, 0.63),
                            (0.28, 0.96),
                            (0.45, 1.),
                            (0.63, 0.875),
                            (0.84, 0.41),
                            (1., 0.31),
                        ],
                    );
                    self.vessel(
                        [2.12, 1.947, 1.79],
                        [0.026, 0.092, 0.026],
                        brass,
                        216,
                        &[(0., 1.), (0.37, 1.), (0.42, 0.71), (1., 0.71)],
                    );
                    self.vessel(
                        [2.12, 1.76, 1.79],
                        [0.354, 0.322, 0.354],
                        glass,
                        189,
                        &[
                            (0., 1.),
                            (0.17, 0.995),
                            (0.38, 0.953),
                            (0.58, 0.85),
                            (0.78, 0.64),
                            (0.93, 0.38),
                            (1., 0.09),
                        ],
                    );
                    for (y, r) in [(1.769, 0.357), (1.847, 0.353), (2.078, 0.089)] {
                        self.vessel(
                            [2.12, y, 1.79],
                            [r, 0.009, r],
                            brass,
                            216,
                            &[(0., 0.96), (0.5, 1.), (1., 0.96)],
                        );
                    }
                    self.vessel(
                        [x, 2.09, z],
                        [0.343, 0.233, 0.343],
                        glass,
                        190,
                        &[
                            (0., 0.09),
                            (0.13, 0.47),
                            (0.42, 0.83),
                            (0.81, 1.),
                            (0.88, 0.98),
                            (1., 0.6),
                        ],
                    );
                    for (y, r) in [(2.092, 0.082), (2.274, 0.345)] {
                        self.vessel(
                            [x, y, z],
                            [r, 0.012, r],
                            brass,
                            216,
                            &[(0., 0.96), (0.5, 1.), (1., 0.96)],
                        );
                    }
                } else {
                    for j in 0..3 {
                        let r = 0.177 + j as f32 * 0.072;
                        self.vessel(
                            [x, 2.02 + j as f32 * 0.113, z],
                            [r, 0.12, r],
                            glass,
                            190,
                            &[(0., 1.), (0.19, 0.88), (0.79, 0.49), (1., 0.1)],
                        );
                    }
                }
            }
            1 => {
                self.vessel([1.46, 0., 2.16], [0.187, 1.555, 0.187], brass, 216, &top);
                self.vessel(
                    [1.46, 1.452, 2.16],
                    [0.281, 0.365, 0.281],
                    glass,
                    190,
                    &[
                        (0., 1.),
                        (0.08, 0.976),
                        (0.59, 0.72),
                        (0.97, 0.62),
                        (1., 0.61),
                    ],
                );
            }
            3 => {
                for x in [-1.74, 1.74] {
                    self.vessel([x, 0., 2.178], [0.157, 1.88, 0.157], brass, 216, &top);
                    self.vessel(
                        [x, 1.662, 2.178],
                        [0.237, 0.222, 0.237],
                        brass,
                        216,
                        &[(0., 1.), (0.44, 0.91), (0.86, 0.58), (1., 0.13)],
                    );
                    self.vessel(
                        [x, 1.65, 2.178],
                        [0.223, 0.034, 0.223],
                        glass,
                        190,
                        &[(0., 0.), (0.44, 0.86), (1., 1.)],
                    );
                }
            }
            4 => {
                for x in [-3.84, -1.39, 1.39, 3.84] {
                    self.vessel(
                        [x, 1.965, 3.839],
                        [0.109, 0.542, 0.109],
                        glass,
                        190,
                        &[(0., 0.21), (0.18, 0.77), (0.91, 1.), (1., 0.65)],
                    );
                    self.vessel(
                        [x, 1.793, 3.839],
                        [0.074, 0.185, 0.074],
                        brass,
                        216,
                        &[(0., 0.15), (0.74, 0.64), (1., 1.)],
                    );
                }
            }
            _ => {}
        }
    }

    // Separate curved blades with a centre fold. The azimuth advances by
    // the golden angle. Varying the droop leaves gaps for transmitted light.
    pub(super) fn plant(&mut self, base: V, height: f32, pot: Chart, green: Chart, count: usize) {
        let w = 0.12 * height;
        self.vessel(
            base,
            [w, height * 0.247, w],
            pot,
            217,
            &[
                (0., 0.68),
                (0.07, 0.8),
                (0.86, 0.975),
                (0.92, 1.04),
                (1., 1.),
                (0.98, 0.86),
                (0.82, 0.84),
                (0.82, 0.),
            ],
        );
        for j in 0..count {
            let phase = j as f32 * 2.399963;
            let (sx, sz) = phase.sin_cos();
            let crown = j as f32 / count as f32;
            let palm = height > 1.85;
            let reach = 0.44 - 0.29 * crown + 0.04 * (phase * 3.).sin();
            let rise = if palm {
                0.51 + 0.27 * crown
            } else {
                0.29 + 0.52 * crown
            };
            let drop = 0.41 * (1. - crown);
            self.grid(2, 6, 218, |u, t| {
                let across = u * 2. - 1.;
                let tip = (t * PI).sin().max(0.);
                let blade = if palm { 0.032 * t.sqrt() } else { 0.062 };
                let width = 0.002 + blade * tip * (0.95 + 0.13 * (phase + t * 12.).cos());
                let side = across * width + 0.062 * t * t * phase.sin();
                let r = 0.042 + reach * t * t;
                let y = 0.21
                    + rise * t
                    + drop * (tip * 0.62 - t * t * 0.46)
                    + across.abs() * width * 0.32;
                let slope = rise + drop * (0.62 * PI * (t * PI).cos() - 0.92 * t);
                let n = unit([
                    -sx * slope + 0.17 * across * sz,
                    2. * reach * t,
                    -sz * slope - 0.17 * across * sx,
                ]);
                let p = at(
                    base,
                    scale([sx * r + sz * side, y, sz * r - sx * side], height),
                );
                (p, n, map(green, u, 1. - t))
            });
        }
    }

    // A pair of covers, spine, page block and top edge. Split the faces at
    // corners so the creases are sharp but the jacket can lean as a unit.
    fn sleeve(&mut self, origin: V, size: V, tilt: f32, spine: Chart, cover: Chart) {
        let [w, h, d] = size;
        let x = [w, 0., 0.];
        let y = [tilt, h, 0.];
        let z = [0., 0., d];
        for (offset, a, b, uv) in [
            ([0., 0., 0.], x, y, spine),
            ([0., 0., -d], scale(x, -1.), y, cover),
            ([w * 0.5, 0., -d * 0.5], scale(z, -1.), y, cover),
            ([-w * 0.5, 0., -d * 0.5], z, y, cover),
            (
                at(scale(y, 0.5), scale(z, -0.5)),
                x,
                scale(z, -1.),
                [176., 142., 178., 143.],
            ),
            (at(scale(y, -0.5), scale(z, -0.5)), x, z, cover),
        ] {
            let n = unit([
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]);
            self.grid(1, 1, 219, |u, v| {
                (
                    at(at(at(origin, offset), scale(a, u - 0.5)), scale(b, 0.5 - v)),
                    n,
                    map(uv, u, v),
                )
            });
        }
    }

    pub(super) fn records(&mut self, c: V, width: f32, count: usize, chart: Chart) {
        let [x, y, z] = c;
        let mut cursor = x - width * 0.5;
        let step = width / (count as f32 + 4.);
        for j in 0..count {
            let phase = 1.71 * j as f32 + y * 37.;
            let w = step * (0.95 + 0.22 * phase.sin());
            let height = 0.45 + phase.cos() * 0.009;
            let rake = step * (3.55 - j as f32 * 2.9 / count as f32);
            let u = (j as f32 / count as f32) * (chart[2] - chart[0]) + chart[0];
            let spine = [u, chart[1], u + 0.46, chart[3]];
            self.sleeve(
                [
                    cursor + 0.5 * (w + rake),
                    y + height * 0.5,
                    z + 0.009 * (1.7 * phase).sin(),
                ],
                [w, height, 0.31],
                rake,
                spine,
                [u, chart[1], u + 0.7, chart[1] + 1.5],
            );
            cursor += w + 0.05 * step;
        }
    }

    pub(super) fn reading_light(&mut self, c: V, h: f32, chart: Chart) {
        self.vessel(
            c,
            [0.129, h, 0.129],
            chart,
            216,
            &[(0., 1.), (0.014, 1.), (0.04, 0.093), (1., 0.093)],
        );
        self.vessel(
            at(c, [0., h, 0.]),
            [0.15, 0.102, 0.15],
            chart,
            188,
            &[(0., 0.), (0.09, 1.), (0.42, 0.93), (0.81, 0.64), (1., 0.)],
        );
    }
    pub(super) fn den_objects(&mut self) {
        let wood = [245., 193., 247., 221.];
        let gold = [98., 172., 100., 189.];
        let clay = [202., 126., 209., 132.];
        let leaf = [205., 94., 211., 101.];
        self.reading_chair();
        // Turned feet under the chair and the round swivel plinth.
        for x in [1.936, 2.694] {
            for z in [-1.677, -1.024] {
                self.joinery(
                    [x, 0.052, z],
                    [0.078, 0.104, 0.081],
                    wood,
                    wood,
                    wood,
                    POLISH,
                );
            }
        }
        self.chair = None;
        self.vessel(
            [-2.295, 0., -1.524],
            [0.417, 0.076, 0.371],
            wood,
            POLISH,
            &[(0., 0.94), (0.38, 0.975), (1., 1.)],
        );
        let shelf = 0.0375;
        for i in 0..3 {
            self.records(
                [-2.245, shelf + i as f32 * 0.587, -2.353],
                0.92,
                52,
                [176., 141., 217., 163.],
            );
        }
        for j in 0..5 {
            let h = 0.393 - 0.026 * (j % 3) as f32;
            let u = 172. + 2.45 * j as f32;
            self.sleeve(
                [-2.662 + 0.052 * j as f32, 1.7985 + h * 0.5, -2.374],
                [0.049, h, 0.227],
                0.,
                [u, 117., u + 2.3, 132.],
                [u, 120., u + 1., 126.],
            );
        }
        for (x, w, h) in [(-2.329, 0.104, 0.223), (-2.028, 0.148, 0.31)] {
            self.vessel(
                [x, 1.7985, -2.496],
                [w, h, w],
                clay,
                217,
                &[
                    (0., 0.6),
                    (0.18, 0.87),
                    (0.47, 1.),
                    (0.72, 0.87),
                    (0.9, 0.48),
                    (1., 0.54),
                    (0.98, 0.41),
                    (0.92, 0.),
                ],
            );
        }
        self.plant([-2.116, 2.405, -2.463], 0.706, clay, leaf, 26);
        // Two trails of pothos on the record case, each leaf cupped
        // along a midrib and positioned on its own node of the stem.
        for (root, len, dir) in [(-2.61, 0.697, 1.), (-1.81, 0.513, -1.)] {
            let pos = |t: f32| {
                [
                    root + dir * (0.037 * (t * 11.).sin() + 0.17 * (1. - t).powi(6)),
                    2.624 - t * len,
                    -2.291 - 0.12 * (1. - t).powi(8),
                ]
            };
            self.grid(1, 25, 218, |u, t| {
                (
                    at(pos(t), [(u - 0.5) * 0.009, 0., 0.]),
                    [0., 0., 1.],
                    [u, t],
                )
            });
            for j in 0..15 {
                let o = pos(j as f32 / 15.);
                let sign = if j % 2 == 0 { 1. } else { -1. };
                self.grid(2, 5, 218, |u, t| {
                    let r = (t * PI).sin().max(0.).sqrt() * (1. - 0.59 * t);
                    let a = (u - 0.5) * r;
                    (
                        at(
                            o,
                            [
                                sign * (t * 0.079 + a * 0.093),
                                -t * 0.104 + a * 0.073,
                                t * 0.062 + r * 0.047 - a.abs() * 0.056,
                            ],
                        ),
                        unit([sign * (u - 0.5), 0.49, 0.78]),
                        [u, t],
                    )
                });
            }
        }
        // Lamp pedestal and planter stand on the left of the reading chair.
        let c = [-2.581, 0., -0.573];
        for (a, b) in [(-0.201, -0.147), (0.201, -0.147), (0., 0.264)] {
            self.joinery(
                at(c, [a, 0.336, b]),
                [0.042, 0.672, 0.042],
                wood,
                wood,
                wood,
                POLISH,
            );
        }
        self.vessel(
            at(c, [0., 0.65, 0.]),
            [0.339, 0.049, 0.339],
            wood,
            POLISH,
            &[(0., 1.), (0.93, 1.), (1., 0.)],
        );
        let lamp = [-2.46, 0.699, -0.44];
        self.vessel(
            lamp,
            [0.154, 0.524, 0.154],
            gold,
            216,
            &[
                (0., 0.82),
                (0.04, 0.81),
                (0.08, 0.12),
                (0.13, 0.07),
                (1., 0.07),
            ],
        );
        self.vessel(
            at(lamp, [0., 0.51, 0.]),
            [0.217, 0.191, 0.217],
            gold,
            216,
            &[
                (0., 1.),
                (0.23, 0.974),
                (0.62, 0.83),
                (0.89, 0.51),
                (1., 0.),
            ],
        );
        self.vessel(
            at(lamp, [0., 0.494, 0.]),
            [0.077, 0.035, 0.077],
            [405., 137., 411., 143.],
            188,
            &[(0., 0.), (0.36, 0.97), (1., 1.)],
        );
        self.plant([-2.684, 0.699, -0.683], 0.452, clay, leaf, 19);
        self.vessel(
            [0., 2.96, -0.33],
            [0.265, 0.18, 0.265],
            [307., 34., 319., 44.],
            188,
            &[(0., 0.), (0.22, 0.62), (0.59, 0.91), (1., 1.)],
        );
        self.vessel(
            [0., 3.12, -0.33],
            [0.278, 0.08, 0.278],
            gold,
            216,
            &[(0., 1.), (0.46, 1.), (1., 0.75)],
        );
    }
}
