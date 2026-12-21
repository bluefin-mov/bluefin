//! An early thirties listening parlor. The older hand-wound phonograph
//! and cathedral wireless share the existing 722 mm high sideboard.
use super::{Mesh, Receiver, V, WHITE, at, scale};
use std::f32::consts::{PI, TAU};
const TIMBER: f32 = 86.;
const BRASS: f32 = 93.;
const CLOTH: f32 = 94.;
const SHELLAC: f32 = 95.;
const DIAL: f32 = 96.;
const GOLD: u32 = 0xd6a454;
const OAK: u32 = 0x965630;
const EDGE: u32 = 0x502714;

impl Mesh {
    // Per-vertex normals from the actual parametric surface preserve
    // highlights as they travel along the flutes and around the rolled lip.
    pub(super) fn turned(
        &mut self,
        slices: usize,
        rows: usize,
        mat: f32,
        color: u32,
        f: impl Fn(f32, f32) -> V,
    ) {
        let mut points = Vec::with_capacity((slices + 1) * (rows + 1));
        for j in 0..=rows {
            for i in 0..=slices {
                let u = i as f32 / slices as f32;
                let v = j as f32 / rows as f32;
                let diff = |a: V, b: V| at(a, scale(b, -1.));
                let [a, b, c] = diff(f(u + 0.0005, v), f(u - 0.0005, v));
                let [x, y, z] = diff(f(u, (v + 0.0005).min(1.)), f(u, (v - 0.0005).max(0.)));
                let n = [b * z - c * y, c * x - a * z, a * y - b * x];
                let d = n[0].hypot(n[1]).hypot(n[2]).max(1.0e-13);
                points.push((f(u, v), scale(n, 1. / d), [u, v]));
            }
        }
        for j in 0..rows {
            for i in 0..slices {
                let k = j * (slices + 1) + i;
                let r = k + slices + 1;
                for p in [k, k + 1, r + 1, k, r + 1, r] {
                    let (v, n, uv) = points[p];
                    self.point(v, n, uv, mat, color);
                }
            }
        }
    }
    pub(super) fn spool(&mut self, p: V, r: f32, h: f32, mat: f32, color: u32) {
        self.turned(72, 1, mat, color, |u, v| {
            let (s, c) = (TAU * u).sin_cos();
            at(p, [s * r, h * v, c * r])
        });
        for i in 0..72 {
            for t in [Some(i), Some(i + 1), None] {
                let (x, z) = t.map_or((0., 0.), |j| (TAU * j as f32 / 72.).sin_cos());
                self.point(
                    at(p, [x * r, h, z * r]),
                    [0., 1., 0.],
                    [0.5 + 0.5 * x, 0.5 + 0.5 * z],
                    mat,
                    color,
                );
            }
        }
    }
    pub(super) fn parlor(&mut self, album: bool) {
        // Finite framing reference only. There is no video, panel material,
        // TV glow, modern stereo pair or digital display in this room.
        self.plane = [0., 0.31, 0.19, 1.35, 0.75];
        self.strip = [0.31, -0.1, 1.35, 0.75];
        let [x, _, _, w, _] = Receiver::for_room(1).unwrap().face;
        // Walnut cabinet with a rounded arch over a fabric speaker baffle.
        for (r, z, depth, color) in [
            (w * 0.5, -0.139, 0.290, EDGE),
            (0.207, 0.15, 0.009, OAK),
            (0.198, 0.159, 0.004, EDGE),
            (0.192, 0.163, 0.003, 0xb7733f),
        ] {
            self.block(
                [x, 0.165, z + depth / 2.],
                [2. * r, 0.294, depth],
                TIMBER,
                color,
            );
            self.turned(80, 1, TIMBER, color, |u, v| {
                let (s, c) = (u * PI).sin_cos();
                [x + c * r, 0.312 + s * r, z + depth * v]
            });
            for side in [0., 1.] {
                self.turned(80, 1, TIMBER, color, |u, v| {
                    let (s, c) = (PI * u).sin_cos();
                    [x + c * r * v, 0.312 + s * r * v, z + side * depth]
                });
            }
        }
        for (y, h, d, c) in [
            (0.009, 0.018, 0.457, EDGE),
            (0.023, 0.010, 0.445, OAK),
            (0.031, 0.006, 0.437, EDGE),
        ] {
            self.block([x, y, 0.012], [d, h, 0.342], TIMBER, c);
        }
        self.dial([x, 0.317, 0.166], 0.161, 0.002, TIMBER, EDGE);
        self.dial([x, 0.317, 0.168], 0.15, 0.001, CLOTH, 0x88603b);
        // Routed fan tracery over the woven speaker cloth.
        for k in -3..=3 {
            let angle = k as f32 * 0.376;
            let (s, c) = angle.sin_cos();
            let reach = 0.265 * c;
            self.quad(
                [x + s * reach / 2., 0.196 + c * reach / 2., 0.171],
                [c * 0.016, -s * 0.016, 0.],
                [s * reach, c * reach, 0.],
                [0., 0., 1.],
                TIMBER,
                0x693515,
            );
        }
        for r in [0.077, 0.147] {
            self.turned(80, 2, TIMBER, EDGE, |u, v| {
                let (s, c) = (TAU * u).sin_cos();
                [x + c * (r + v * 0.009), 0.317 + s * (r + v * 0.009), 0.173]
            });
        }
        self.imprint([x + 0.119, 0.146, 0.166], 0.095, 104., 0xb7733f);
        let p = [x, 0.146, 0.169];
        self.dial(p, 0.059, 0.010, BRASS, 0xae753c);
        self.dial(at(p, [0., 0., 0.01]), 0.047, 0.002, DIAL, GOLD);
        for i in [-1., 0., 1.] {
            let p = [x + i * 0.158, 0.095 - 0.018 * (1. - i.abs()), 0.166];
            self.dial(p, 0.026, 0.004, BRASS, 0x956733);
            self.dial(
                at(p, [0., 0., 0.004]),
                0.022,
                0.026,
                if i < 0. {
                    92.
                } else if i > 0. {
                    91.
                } else {
                    TIMBER
                },
                0x452318,
            );
        }
        // Horn gramophone with a stepped motor box, winding crank,
        // horizontal platter, pivot, reproducer and a spring-steel needle.
        let cx = -0.342;
        for (y, h, d, c) in [
            (0., 0.021, 0.426, EDGE),
            (0.021, 0.015, 0.404, OAK),
            (0.036, 0.126, 0.376, 0x87411f),
            (0.162, 0.015, 0.402, EDGE),
            (0.177, 0.012, 0.417, OAK),
        ] {
            self.block([cx, y + h / 2., 0.], [d, h, d], TIMBER, c);
        }
        for side in [-1., 1.] {
            for z in [-0.171, 0.171] {
                let x = cx + side * 0.171;
                self.spool([x, 0.036, z], 0.023, 0.126, TIMBER, 0x743819);
                for y in [0.041, 0.149] {
                    self.spool([x, y, z], 0.025, 0.008, BRASS, GOLD);
                }
            }
        }
        self.dial([cx, 0.099, 0.188], 0.036, 0.004, BRASS, 0xac7e41);
        self.dial([cx, 0.099, 0.192], 0.029, 0.002, TIMBER, EDGE);
        self.imprint([cx, 0.099, 0.194], 0.052, 104., EDGE);
        self.block(
            [cx + 0.224, 0.112, 0.087],
            [0.083, 0.009, 0.009],
            BRASS,
            GOLD,
        );
        self.block(
            [cx + 0.265, 0.072, 0.087],
            [0.009, 0.089, 0.009],
            BRASS,
            GOLD,
        );
        self.block(
            [cx + 0.298, 0.032, 0.087],
            [0.065, 0.019, 0.019],
            TIMBER,
            EDGE,
        );
        self.spool([cx, 0.189, 0.], 0.158, 0.019, BRASS, 0x916c43);
        self.spool([cx, 0.208, 0.], 0.153, 0.005, SHELLAC, 0x181516);
        self.spool([cx, 0.213, 0.], 0.042, 0.001, BRASS, 0x983b1f);
        self.spool([cx, 0.214, 0.], 0.004, 0.012, BRASS, GOLD);
        self.spool([cx, 0.189, -0.179], 0.026, 0.225, BRASS, GOLD);
        self.turned(20, 26, BRASS, 0xbba382, |u, v| {
            let (s, c) = (TAU * u).sin_cos();
            [
                cx + 0.103 * v + 0.02 * (PI * v).sin() + 0.012 * s,
                0.342 - 0.079 * v * v + 0.012 * c,
                -0.177 + 0.252 * v,
            ]
        });
        self.dial([cx + 0.103, 0.263, 0.067], 0.032, 0.014, BRASS, GOLD);
        self.block(
            [cx + 0.103, 0.222, 0.077],
            [0.002, 0.018, 0.002],
            BRASS,
            0xb8b1a0,
        );
        // Rolled, fluted brass horn. Sweep the narrow neck up and forward,
        // then flare the bell toward the listener. Separate inside/outside.
        let bell = |angle: f32, t: f32, lip: f32| {
            let (s, c) = angle.sin_cos();
            let (up, front) = (1.23 * (1. - t).powi(4) + 0.30).sin_cos();
            let r = 0.018 + 0.233 * t.powf(3.1) * (1. + 0.022 * (12. * angle).cos()) + lip;
            [
                cx + r * c,
                0.412 + 0.231 * (1. - (1. - t).powi(3)) + 0.084 * t + r * s * front,
                -0.179 + 0.36 * t * t - r * s * up,
            ]
        };
        for side in [false, true] {
            self.turned(
                120,
                29,
                BRASS,
                if side { 0xd79940 } else { 0xbd8235 },
                |u, v| {
                    bell(
                        TAU * u,
                        if side { v } else { 1. - v },
                        if side { 0. } else { 0.002 },
                    )
                },
            );
        }
        self.turned(144, 10, BRASS, 0xf2c068, |u, v| {
            let (sn, cs) = (v * TAU).sin_cos();
            at(bell(u * TAU, 1., 0.004 * cs), [0., 0.001 * sn, 0.004 * sn])
        });
        if album {
            self.block([0., 0.16, -0.159], [0.314, 0.32, 0.008], 103., EDGE);
            self.front([0., 0.16, -0.154], 0.307, 0.307, 90., WHITE);
        }
    }
}
