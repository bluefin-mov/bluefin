//! Cane console and throw shared by the Den's television and receivers.
use super::*;

impl Mesh {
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
            let push = (s - 1.9).clamp(0., 0.45);
            let arm = (1. - ((s - 2.59) * 1.87).powi(2)).max(0.);
            let mut x = 2.025 + 0.802 * u + 0.204 * push;
            let side = (x - 2.791).max(0.);
            x -= side * 0.77;
            y += arm * ((u - 0.14) * 1.71).clamp(0., 1.) * 0.29 - side * 1.5;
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
        // A second folded end lies across the arm of the couch.
        self.grid(28, 24, 0x00003c, |u, v| {
            let angle = (u - 0.5) * PI;
            let rise = 0.13 * angle.cos() + 0.008 * (44. * u + 4. * v).cos();
            (
                [
                    1.434 - v * 0.74,
                    1.189 + rise - 0.505 * (v * v * v * v),
                    2.051 - 0.239 * angle.sin(),
                ],
                unit([-2.02 * v.powi(3), angle.cos(), -angle.sin()]),
                [v * 7., u * 4.5],
            )
        });
    }
}
