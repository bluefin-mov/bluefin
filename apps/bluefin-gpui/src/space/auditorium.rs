//! A small, raked picture house. Static solids participate in the offline
//! light bake. The screen, travelling legs and masking are in the media batch.
use super::*;

const VELVET: u32 = 224;
const BRASS: u32 = 225;
const CARPET: u32 = 226;
const BLACK: u32 = 227;
const WALL: u32 = 228;
const OPAL: u32 = 229;
const STEP: u32 = 230;
const LENS: u32 = 231;
const TRIM: u32 = 232;
const CORNICE: u32 = 236;
const SWAG: u32 = 237;
const ARM: u32 = 238;
const SEAM: u32 = 239;
const SEAT: Chart = [0., 0., 630., 315.];

impl Mesh {
    // Turned brass retaining rings, glass lens and stepped barrel, seen
    // looking back up the aisle. The last surface is optically active.
    fn port(&mut self) {
        self.stock([0., 3.27, 3.933], [1.64, 0.79, 0.13], BRASS);
        self.stock([0., 3.27, 3.849], [1.58, 0.73, 0.06], BLACK);
        let profile = [
            (0.30, 3.81, TRIM),
            (0.265, 3.74, BLACK),
            (0.204, 3.73, BRASS),
            (0.197, 3.61, TRIM),
            (0.17, 3.60, BRASS),
            (0.154, 3.63, BLACK),
            (0.001, 3.596, LENS),
        ];
        for pair in profile.windows(2) {
            let (r, z, _) = pair[0];
            let (r1, z1, finish) = pair[1];
            self.grid(56, 2, finish, |u, v| {
                let (a, b) = (TAU * u).sin_cos();
                let radius = r + (r1 - r) * v;
                let n = unit([a * (z - z1), b * (z - z1), r1 - r]);
                ([radius * a, 3.27 + radius * b, z + (z1 - z) * v], n, [u, v])
            });
        }
    }

    fn cinema_lamp(&mut self, c: V) {
        // Fluted opal cylinder, stepped bronze caps and four ribs.
        self.grid(32, 3, OPAL, |u, v| {
            let a = TAU * u;
            let (s, t) = a.sin_cos();
            let r = 0.076 + 0.004 * (8. * a).cos();
            (at(c, [s * r, 0.405 * (v - 0.5), t * r]), [s, 0., t], [u, v])
        });
        for (x, z) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)] {
            self.stock(
                at(c, [x * 0.082, 0., z * 0.082]),
                [0.009, 0.421, 0.009],
                BRASS,
            );
        }
        for k in [-1., 1.] {
            self.vessel(
                at(c, [0., k * 0.211 - 0.019, 0.]),
                [0.096, 0.038, 0.096],
                [0.; 4],
                BRASS,
                &[
                    (0., 0.),
                    (0., 0.81),
                    (0.31, 1.),
                    (0.7, 1.),
                    (1., 0.81),
                    (1., 0.),
                ],
            );
        }
    }

    // Five gathered fabric swags, each with its own stitched gold cord.
    // Depth changes at every fold and the scallop never masks the picture.
    fn valance(&mut self) {
        for span in -2..=2 {
            let at = |u: f32, v: f32| {
                let a = u * PI;
                let drop = a.sin().max(0.).powf(0.72);
                let fold = TAU * (v * 4.35 + 0.45 * drop + 0.1 * (a * 2.).sin());
                [
                    1.365 * (span as f32 + u - 0.5),
                    3.526 - v * (0.218 + 0.272 * drop),
                    -2.012 + 0.053 * drop + 0.021 * fold.cos(),
                ]
            };
            for (material, rows) in [(SWAG, 24), (BRASS, 2)] {
                self.grid(36, rows, material, |u, v| {
                    let t = if material == SWAG { v } else { 1. + v * 0.039 };
                    let a = at(u, t);
                    let b = at(u, t + 0.003);
                    let n = unit([0., b[2] - a[2], a[1] - b[1]]);
                    (a, n, [u, v])
                });
            }
        }
    }

    fn piping(&mut self, x: f32, y: f32, z: f32) {
        // Welt follows the radiused shoulder of the seat, with a small
        // bevel to catch the light spilling across from the screen.
        self.grid(32, 2, SEAM, |u, v| {
            let (s, c) = ((u - 0.5) * PI).sin_cos();
            let r = 0.005 * (v - 0.5);
            let x = x + (0.384 + r) * s.signum() * s.abs().powf(0.42);
            let y = y + (0.336 + r) * c.max(0.).powf(0.38);
            (
                [x, y, z + 0.053 + 0.004 * (v * PI).sin()],
                unit([s, c, 1.]),
                [u, v],
            )
        });
    }

    pub(super) fn movie_house(&mut self) {
        self.panel([0., 4.55, 0.6], [9.1, 0., 0.], [0., 0., 6.8], [0.; 4], TRIM);
        self.panel(
            [0., 0., 0.6],
            [9.1, 0., 0.],
            [0., 0., -6.8],
            [0.; 4],
            CARPET,
        );
        self.panel(
            [0., 2.275, 4.],
            [-9.1, 0., 0.],
            [0., 4.55, 0.],
            [0.; 4],
            WALL,
        );
        self.panel(
            [0., 2.275, -2.48],
            [9.1, 0., 0.],
            [0., 4.55, 0.],
            [0.; 4],
            BLACK,
        );
        // The cornice artwork repeats a raised fan above fluted black
        // timber. Model the fan and the shadowed recess on each side bay.
        for sign in [-1., 1.] {
            for z in [-0.43, 1.56, 3.26] {
                self.stock([sign * 4.508, 0.86, z], [0.073, 0.46, 1.314], TRIM);
                for y in [0.649, 1.073] {
                    self.stock([sign * 4.46, y, z], [0.034, 0.022, 1.342], BRASS);
                }
                for offset in [-0.37, 0., 0.37] {
                    self.grid(24, 2, BRASS, |u, v| {
                        let (s, c) = ((u - 0.5) * 2.37).sin_cos();
                        let r = 0.032 + v * (0.312 - 0.119 * s.abs());
                        let ridge = (TAU * 8. * u).cos();
                        (
                            [
                                sign * (4.462 - ridge * 0.009),
                                0.697 + r * c,
                                z + offset + r * s,
                            ],
                            unit([-sign, 0.27 * s * ridge, 0.67 * c * ridge]),
                            [u, v],
                        )
                    });
                }
            }
        }
        self.port();
        self.valance();
        for side in [-1., 1.] {
            // A ventilated projection booth with a pair of observation ports.
            self.stock([side * 1.05, 3.27, 3.932], [0.405, 0.49, 0.123], BRASS);
            self.stock([side * 1.05, 3.27, 3.864], [0.371, 0.456, 0.023], BLACK);
            for j in 0..8 {
                self.stock(
                    [side * 0.536, 3.095 + 0.042 * j as f32, 3.808],
                    [0.34, 0.014, 0.022],
                    TRIM,
                );
            }
        }
        // Stepped stage, a brass nosing and a bowed deco proscenium.
        for (y, h, z, d, mat) in [
            (0.084, 0.168, -2.15, 0.66, TRIM),
            (0.223, 0.126, -2.22, 0.51, TRIM),
            (0.157, 0.013, -1.81, 0.02, BRASS),
            (0.28, 0.012, -1.958, 0.02, BRASS),
        ] {
            self.stock([0., y, z], [9.08, h, d], mat);
        }
        for (bottom, height, depth, mat) in [
            (3.19, 0.42, -2.067, BLACK),
            (3.49, 0.036, -2.059, BRASS),
            (3.47, 0.81, -2.09, CORNICE),
            (3.58, 0.018, -2.07, BRASS),
            (3.68, 0.048, -2.07, BRASS),
            (3.78, 0.87, -2.13, WALL),
        ] {
            self.grid(96, 4, mat, |u, v| {
                let x = (u - 0.5) * 9.1;
                let sag = 1. - x * x / 20.71;
                (
                    [x, bottom + sag * 0.286 + height * v, depth + 0.043 * sag],
                    unit([0.004 * x, 0., 1.]),
                    [u, v],
                )
            });
        }
        for side in [-1., 1.] {
            self.panel(
                [side * 4.55, 2.275, 0.6],
                [0., 0., side * 6.8],
                [0., 4.55, 0.],
                [0.; 4],
                WALL,
            );
            self.stock([side * 3.93, 1.86, -2.31], [1.20, 3.2, 0.32], WALL);
            self.cinema_lamp([side * 3.915, 1.99, -2.07]);
            for j in 0..7 {
                self.stock(
                    [side * (3.21 + 0.048 * j as f32), 1.83, -2.069],
                    [0.016, 3.1, 0.054],
                    BRASS,
                );
            }
            for x in [3.84, 1.39] {
                self.cinema_lamp([side * x, 2.24, 3.89]);
            }
            for z in [-1.425, 0.565, 2.555] {
                self.stock([side * 4.485, 2.19, z], [0.12, 3.88, 0.55], TRIM);
                for k in [-1., 1.] {
                    self.stock(
                        [side * 4.414, 2.19, z + 0.247 * k],
                        [0.026, 3.86, 0.022],
                        BRASS,
                    );
                }
                self.cinema_lamp([side * 4.34, 2.226, z]);
            }
            for z in [-1.14, 0.53, 2.1, 3.49] {
                self.stock([side * 0.92, 4.53, z], [0.228, 0.066, 0.228], BRASS);
                self.stock([side * 0.92, 4.48, z], [0.16, 0.038, 0.16], OPAL);
                self.stock([side * 2.3, 4.525, z - 0.58], [4.58, 0.048, 0.024], BRASS);
            }
            for h in [1.14, 1.19, 3.66, 3.84, 3.90] {
                self.stock([4.4 * side, h, 0.72], [0.06, 0.019, 6.5], BRASS);
            }
        }
        for row in 0..5 {
            let z = -1.04 + row as f32 * 1.08;
            let rise = 0.026 + row as f32 * 0.15;
            self.stock([0., rise * 0.5, z], [8.77, rise, 1.08], CARPET);
            for k in [-1., 1.] {
                self.stock([k * 0.369, rise + 0.002, z], [0.014, 0.005, 1.079], BRASS);
            }
            for side in [-1., 1.] {
                self.stock(
                    [side * 0.238, rise + 0.006, z + 0.426],
                    [0.142, 0.012, 0.029],
                    STEP,
                );
                self.stock(
                    [side * 0.272, rise + 0.019, z - 0.519],
                    [0.124, 0.033, 0.032],
                    STEP,
                );
                for col in 0..4 {
                    let x = side * (0.89 + 0.86 * col as f32);
                    let y = rise + 0.31;
                    self.stock([x, rise + 0.167, z], [0.53, 0.334, 0.46], BLACK);
                    self.piping(x, y + 0.25, z + 0.30);
                    // Rounded, upholstered seat, backrest and head support.
                    self.soft([x, y, z], [0.79, 0.204, 0.68], 0.38, SEAT, VELVET);
                    self.soft(
                        [x, y + 0.25, z + 0.30],
                        [0.795, 0.684, 0.212],
                        0.36,
                        SEAT,
                        VELVET,
                    );
                    self.soft(
                        [x, y + 0.486, z + 0.272],
                        [0.696, 0.207, 0.215],
                        0.45,
                        SEAT,
                        VELVET,
                    );
                    self.stock([x - 0.421 * side, y - 0.07, z], [0.079, 0.434, 0.575], TRIM);
                    self.soft(
                        [x - 0.421 * side, y + 0.159, z],
                        [0.108, 0.063, 0.614],
                        0.47,
                        SEAT,
                        ARM,
                    );
                    if col == 0 {
                        self.stock(
                            [x - side * 0.465, y - 0.09, z + 0.148],
                            [0.015, 0.038, 0.076],
                            STEP,
                        );
                    }
                }
            }
        }
    }
}
