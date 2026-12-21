//! The crowns, vines and individual leaves share the lighting mesh with
//! their containers. The display mesh resamples the curves at full detail.
use super::*;

impl Mesh {
    fn planter(&mut self, base: V, r: f32) -> V {
        self.vessel(
            base,
            [r, 1.44 * r, r],
            [0.; 4],
            217,
            &[
                (0., 0.69),
                (0.056, 0.8),
                (0.76, 0.958),
                (0.87, 0.943),
                (0.91, 1.),
                (0.997, 1.),
                (1., 0.90),
                (0.84, 0.86),
                (0.81, 0.),
            ],
        );
        at(base, [0., 1.19 * r, 0.])
    }

    pub(super) fn fern(&mut self, base: V, radius: f32, count: usize) {
        let root = self.planter(base, radius * 0.285);
        // Older fronds hang over the lip. New growth stands upright
        // through the centre. Each pinna follows the folded blade.
        for j in 0..count {
            let angle = j as f32 * 2.399963 + base[0];
            let (x, z) = angle.sin_cos();
            let age = (j as f32 + 0.5) / count as f32;
            let reach = radius * (0.23 + 0.78 * age.sqrt()) * (0.95 + 0.14 * (4.72 * angle).sin());
            let rise = radius * (0.79 + 0.16 * (angle * 5.31).cos());
            let overhang = if base[1] > 2.3 { 2.37 } else { 1.54 };
            let droop = radius * (0.21 + age * overhang + 0.276 * (angle * 3.31).sin());
            let curl = radius * 0.066 * (3.73 * angle).sin();
            self.grid(2, 9, 252, |u, t| {
                let a = 2. * u - 1.;
                let arc = (PI * t).sin().max(0.);
                let wide = radius * (0.009 + 0.105 * arc.sqrt()) * (1.22 - 0.52 * t);
                let side = a * wide + curl * arc + 0.058 * radius * t * (7. * t + angle).sin();
                let r = reach * (1.61 * t - 0.61 * t * t);
                let h = rise * t * (2.25 - 1.25 * t) - droop * t * t + wide * 0.35 * a.abs();
                let slope = (2. * droop * t - rise * (2.25 - 2.5 * t)) / reach;
                let mut p = at(root, [x * r + side * z, h, z * r - side * x]);
                p[2] = p[2].max(-2.637);
                p[0] = p[0].min(6.99);
                (
                    p,
                    unit([
                        x * slope - a * z * 0.37,
                        1.61 - 1.22 * t,
                        z * slope + a * x * 0.37,
                    ]),
                    [u, t],
                )
            });
        }
    }

    fn vine_leaf(&mut self, origin: V, angle: f32, size: f32, hang: f32) {
        let (x, z) = angle.sin_cos();
        self.grid(2, 5, 218, |u, t| {
            let a = 2. * u - 1.;
            let wave = (t * PI).sin().max(0.);
            // Broad, asymmetric basal lobes narrowing into a drip tip.
            // Roll the margins away from the midrib, especially near
            // the tip, so side views have a real curved silhouette.
            let width = wave.powf(0.61) * (0.69 - 0.51 * t);
            let curl = 0.076 * (angle * 8.7 + t * 7.).sin();
            let across = size * width * a * (1. + a * curl);
            let fold = width * (a.abs() * 0.48 + a * a * 0.52);
            let r = size * (0.19 + (1. - hang * 0.64) * t - fold * 0.263);
            let h = size
                * (0.205 * wave - 0.505 * t * t - hang * t + fold * (0.205 + curl)
                    - 0.092 * a * wave * angle.sin());
            let slope = 1.01 * t + hang - 0.645 * (PI * t).cos();
            let bend = a * (0.28 + curl) + 0.096 * angle.sin();
            (
                at(origin, [r * x + across * z, h, r * z - across * x]),
                unit([x * slope - z * bend, 1. - hang * 0.64, z * slope + x * bend]),
                [u, t],
            )
        });
        self.grid(1, 1, 218, |u, t| {
            let d = (u - 0.5) * 0.004;
            (
                at(
                    origin,
                    [0.19 * size * t * x + d * z, 0., 0.19 * size * t * z - d * x],
                ),
                [0., 1., 0.],
                [u, t],
            )
        });
    }

    pub(super) fn trailer(&mut self, base: V, r: f32, drop: f32, yaw: f32) {
        let root = self.planter(base, r);
        for j in 0..14 {
            let a = j as f32 * 2.399963 + yaw;
            let (x, z) = a.sin_cos();
            let t = j as f32 / 14.;
            let stem = |v: f32| {
                at(
                    root,
                    [
                        r * x * v * (0.82 - t * 0.69),
                        r * v * (0.73 + t * 0.99),
                        r * z * v * (0.82 - t * 0.69),
                    ],
                )
            };
            self.grid(1, 1, 218, |u, v| {
                (
                    at(stem(v), [0., 0., 0.004 * (u - 0.5)]),
                    [0., 1., 0.],
                    [u, v],
                )
            });
            self.vine_leaf(stem(1.), a, r * (1.08 + 0.53 * t), 0.56 - 0.88 * t);
        }
        for (i, scale) in [(0, 1.), (1, 0.68), (2, 0.39)] {
            let a = yaw + [0., 0.91, -0.77][i];
            let (x, z) = a.sin_cos();
            let n = (drop * scale / (r * 0.65)).ceil() as usize;
            let path = |t: f32| {
                let turn = (t * PI * 2. + a).sin();
                let d = r * (1.95 + 0.18 * turn) * (t * 7.).min(1.);
                at(
                    root,
                    [
                        x * d + 0.32 * r * z * turn,
                        0.5 * r - drop * scale * t * t,
                        z * d - 0.32 * r * x * turn,
                    ],
                )
            };
            self.grid(1, n + 4, 218, |u, t| {
                (
                    at(path(t), [(u - 0.5) * 0.005 * z, 0., -(u - 0.5) * 0.005 * x]),
                    [x, 0., z],
                    [u, t],
                )
            });
            for j in 0..n {
                let t = ((j as f32 + 0.76) / n as f32).sqrt();
                let side = if j % 2 == 0 { 1. } else { -1. };
                self.vine_leaf(
                    path(t),
                    a + side * (0.79 + 0.47 * (j as f32 * 1.73).sin()),
                    r * (1.16 - 0.33 * t + 0.12 * (t * 19.).sin()),
                    0.51 + 0.18 * (j as f32 * 1.73).cos(),
                );
            }
        }
    }
}
