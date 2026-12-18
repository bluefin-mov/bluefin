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
        self.grid(16, profile.len() - 1, finish, |u, v| {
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
                map(chart, 0.5 + 0.5 * s, 1. - y),
            )
        });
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
