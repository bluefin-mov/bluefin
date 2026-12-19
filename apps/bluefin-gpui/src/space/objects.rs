//! Small furnishings use the room's own colour charts. Dimensions are in
//! scene metres. They participate in shadow and bounce rays at bake time.
use super::*;

impl Mesh {
    // A surface of revolution with independent normals along the profile.
    // Keep the measured profile knots stable at both mesh densities.
    pub(super) fn vessel(
        &mut self,
        c: V,
        size: V,
        chart: Chart,
        finish: u32,
        profile: &[(f32, f32)],
    ) {
        self.grid(
            match finish {
                189 => 96,
                190 | 105 => 32,
                216 if size[0] > 0.15 => 32,
                _ => 16,
            },
            profile.len() - 1,
            finish,
            |u, v| {
                let last = profile.len() - 1;
                let q = v * last as f32;
                let j = q.round() as usize;
                let (a, b) = profile[j.saturating_sub(1)];
                let (d, e) = profile[(j + 1).min(last)];
                let (mut y, mut r) = profile[j];
                let mut tangent = [d - a, e - b];
                if (q - j as f32).abs() > 0.0001 {
                    // Monotone cubic through the turned sections. Limit the
                    // tangent at lips and reversals so glass never folds back
                    // across a ferrule or through the base of a vessel.
                    let i = q.floor() as usize;
                    let (p0, p1, p2, p3) = (
                        profile[i.saturating_sub(1)],
                        profile[i],
                        profile[i + 1],
                        profile[(i + 2).min(last)],
                    );
                    let slope = |a: f32, b: f32| {
                        if a * b <= 0. {
                            0.
                        } else {
                            2. * a * b / (a + b)
                        }
                    };
                    let t = q - i as f32;
                    let curve = |a: f32, b: f32, c: f32, d: f32| {
                        let left = if i == 0 { c - b } else { slope(b - a, c - b) };
                        let right = if i + 1 == last {
                            c - b
                        } else {
                            slope(c - b, d - c)
                        };
                        b + (c - b) * t * t * (3. - 2. * t) + left * t * (1. - t).powi(2)
                            - right * t * t * (1. - t)
                    };
                    y = curve(p0.0, p1.0, p2.0, p3.0);
                    r = curve(p0.1, p1.1, p2.1, p3.1);
                    tangent = [
                        (p2.0 - p0.0) * (1. - t) + (p3.0 - p1.0) * t,
                        (p2.1 - p0.1) * (1. - t) + (p3.1 - p1.1) * t,
                    ];
                }
                let lift = if finish == 189 && q < 1. {
                    0.020 * (1. - q) * (1. + (TAU * 16. * u).cos())
                } else {
                    0.
                };
                let (s, k) = (TAU * u).sin_cos();
                let n = unit([
                    s * tangent[0] / size[0],
                    -tangent[1] / size[1],
                    k * tangent[0] / size[2],
                ]);
                (
                    at(c, [s * r * size[0], (y + lift) * size[1], k * r * size[2]]),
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
                if id == 0 {
                    // Rear shelving faces into the new dining bay.
                    self.chair = Some(([x, 0., z], PI * 0.5, [7.02, 0., 1.92]));
                }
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
                if id != 0 {
                    self.plant(
                        [x - 0.13, 2.49, z - 0.192],
                        0.458,
                        [178., 114., 185., 119.],
                        [199., 97., 210., 105.],
                        13,
                    );
                }
                if id == 0 {
                    self.chair = None;
                    for z in [1.525, 2.315] {
                        self.stock([6.81, 0.348, z], [0.372, 0.682, 0.776], 255);
                        self.stock([6.618, 0.351, z], [0.022, 0.576, 0.686], 243);
                        self.stock([6.592, 0.386, z], [0.027, 0.143, 0.018], 216);
                    }
                    self.drum(
                        [5.35, 0.808, 1.03],
                        [1.16, 0.049, 1.16],
                        [250., 183., 277., 188.],
                        [270., 176., 335., 182.],
                        255,
                    );
                    self.fern([5.35, 0.833, 1.03], 0.318, 28);
                    self.fern([6.81, 2.49, 1.43], 0.316, 23);
                    self.trailer([6.81, 2.49, 2.42], 0.112, 0.49, -1.57);
                    self.case_light();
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
                let (x, z) = (-1.74, 2.12);
                if id == 2 {
                    self.vessel([x, 2.315, z], [0.068, 0.885, 0.068], brass, 216, &top);
                }
                if id == 0 {
                    // Cream hall bowl and the amber leaded pendant over the table.
                    // Patinated spun cap with a rolled edge sits on the crown.
                    self.vessel(
                        [5.35, 2.056, 1.03],
                        [0.079, 0.094, 0.079],
                        brass,
                        247,
                        &[
                            (0., 0.91),
                            (0.06, 1.),
                            (0.13, 1.),
                            (0.17, 0.92),
                            (0.31, 0.86),
                            (0.49, 0.48),
                            (0.55, 0.33),
                            (0.58, 0.42),
                            (0.67, 0.42),
                            (0.72, 0.24),
                            (0.91, 0.24),
                            (0.94, 0.33),
                            (1., 0.32),
                        ],
                    );
                    self.vessel(
                        [5.35, 2.15, 1.03],
                        [0.072, 1.05, 0.072],
                        brass,
                        247,
                        &[
                            (0., 0.078),
                            (0.92, 0.078),
                            (0.945, 0.26),
                            (0.974, 0.82),
                            (0.985, 1.),
                            (1., 1.),
                        ],
                    );
                    self.vessel(
                        [5.35, 1.821, 1.03],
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
                        [5.35, 1.947, 1.03],
                        [0.026, 0.092, 0.026],
                        brass,
                        216,
                        &[(0., 1.), (0.37, 1.), (0.42, 0.71), (1., 0.71)],
                    );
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
            [-2.01, 0., -1.193],
            [0.417, 0.076, 0.371],
            wood,
            POLISH,
            &[(0., 0.94), (0.38, 0.975), (1., 1.)],
        );
        self.chair = Some(([0.; 3], 0., [0.305, 0., 0.]));
        let shelf = 0.0375;
        for i in 0..3 {
            self.records(
                [-2.245, shelf + i as f32 * 0.587, -2.353],
                0.92,
                38,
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
        self.chair = None;
        self.fern([-1.712, 2.405, -2.415], 0.521, 43);
        self.trailer([-2.316, 2.405, -2.429], 0.116, 1.16, -0.64);
        let c = [-3.04, 0., -0.817];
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
        let lamp = [-3.177, 0.699, -0.78];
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
        self.dome_trim(lamp);
        self.parlour_light();
    }
}

impl Mesh {
    pub(super) fn shade_glass(&mut self) {
        // A shallow opal dish shields the filament when viewed from
        // below the scalloped opening. A bronze retaining ring supports it.
        self.vessel(
            [5.35, 1.767, 1.03],
            [0.317, 0.036, 0.317],
            [0.; 4],
            250,
            &[(0., 0.), (0.125, 0.46), (0.46, 0.81), (1., 1.)],
        );
        self.vessel(
            [5.35, 1.797, 1.03],
            [0.357, 0.009, 0.357],
            [0.; 4],
            247,
            &[(0., 0.88), (0.5, 0.895), (1., 0.998)],
        );
        let glass = [310., 36., 318., 44.];
        self.vessel(
            [5.35, 1.76, 1.03],
            [0.354, 0.322, 0.354],
            glass,
            189,
            &[
                (0., 1.),
                (0.085, 0.999),
                (0.17, 0.995),
                (0.38, 0.953),
                (0.58, 0.85),
                (0.78, 0.64),
                (0.93, 0.38),
                (1., 0.09),
            ],
        );
    }
}

impl Mesh {
    // Turned brass galleries and opal glass. Mounts meet the plaster;
    // only the bowl is emissive, so the finial silhouettes against it.
    fn parlour_light(&mut self) {
        let centre = [0., 3.099, -1.48];
        self.vessel(
            centre,
            [0.353, 0.101, 0.353],
            [0.; 4],
            216,
            &[
                (0., 0.82),
                (0.08, 0.91),
                (0.28, 0.914),
                (0.36, 0.869),
                (0.53, 0.875),
                (0.67, 0.98),
                (0.84, 1.),
                (1., 0.98),
            ],
        );
        self.vessel(
            [0., 2.928, -1.48],
            [0.288, 0.184, 0.288],
            [0.; 4],
            188,
            &[
                (0., 0.02),
                (0.09, 0.48),
                (0.26, 0.714),
                (0.46, 0.873),
                (0.69, 0.962),
                (0.89, 1.),
                (1., 0.993),
            ],
        );
        self.vessel(
            [0., 2.886, -1.48],
            [0.047, 0.053, 0.047],
            [0.; 4],
            216,
            &[
                (0., 0.),
                (0.24, 0.39),
                (0.48, 0.32),
                (0.58, 0.76),
                (0.83, 1.),
                (1., 0.93),
            ],
        );
    }

    pub(super) fn hall_pendant(&mut self, x: f32) {
        self.vessel(
            [x, 2.304, 0.66],
            [0.086, 0.266, 0.086],
            [0.; 4],
            216,
            &[
                (0., 0.38),
                (0.14, 0.23),
                (0.25, 0.094),
                (0.76, 0.094),
                (0.92, 1.),
                (1., 1.),
            ],
        );
        for i in 0..3 {
            let (s, c) = (TAU * i as f32 / 3.).sin_cos();
            self.grid(4, 4, 216, |u, v| {
                let (a, b) = (TAU * u).sin_cos();
                let d = 0.015 + 0.15 * v * v + 0.005 * a;
                (
                    [
                        x + d * s + 0.005 * c * b,
                        2.32 - v * 0.147,
                        0.66 + d * c - 0.005 * s * b,
                    ],
                    [a * s + b * c, 0., a * c - b * s],
                    [u, v],
                )
            });
        }
        self.vessel(
            [x, 2.035, 0.66],
            [0.165, 0.14, 0.165],
            [0.; 4],
            188,
            &[
                (0., 0.12),
                (0.14, 0.55),
                (0.52, 0.89),
                (0.93, 1.),
                (1., 0.98),
            ],
        );
        self.vessel(
            [x, 2.164, 0.66],
            [0.171, 0.016, 0.171],
            [0.; 4],
            216,
            &[(0., 0.94), (0.44, 1.), (1., 0.99)],
        );
        self.vessel(
            [x, 1.998, 0.66],
            [0.03, 0.043, 0.03],
            [0.; 4],
            216,
            &[(0., 0.), (0.48, 0.44), (1., 1.)],
        );
    }

    fn dome_trim(&mut self, lamp: V) {
        self.vessel(
            at(lamp, [0., 0.03, 0.]),
            [0.065, 0.252, 0.065],
            [0.; 4],
            216,
            &[
                (0., 1.),
                (0.059, 0.96),
                (0.086, 0.84),
                (0.88, 0.84),
                (0.937, 0.966),
                (1., 0.78),
            ],
        );
        self.vessel(
            at(lamp, [0., 0.501, 0.]),
            [0.224, 0.018, 0.224],
            [0.; 4],
            216,
            &[(0., 0.92), (0.41, 1.), (1., 0.967)],
        );
        self.vessel(
            at(lamp, [0., 0.685, 0.]),
            [0.022, 0.069, 0.022],
            [0.; 4],
            216,
            &[(0., 0.97), (0.33, 0.69), (0.91, 0.74), (1., 0.)],
        );
    }

    fn case_light(&mut self) {
        self.vessel(
            [6.56, 2.784, 1.92],
            [0.125, 0.416, 0.125],
            [0.; 4],
            216,
            &[
                (0., 1.),
                (0.06, 1.),
                (0.16, 0.33),
                (0.23, 0.04),
                (0.96, 0.04),
                (1., 0.31),
            ],
        );
        self.vessel(
            [6.56, 2.752, 1.92],
            [0.084, 0.032, 0.084],
            [0.; 4],
            188,
            &[(0., 0.), (0.74, 0.957), (1., 1.)],
        );
    }
}
