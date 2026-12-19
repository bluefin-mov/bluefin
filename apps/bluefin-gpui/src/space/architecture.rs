//! The side walls and ceiling are built from solid returns and millwork.
//! Photographs are reserved for framed prints and individual material
//! swatches. A reflected ceiling plan is shared with the illumination bake.
use super::*;
const TRIM: u32 = 197;
const BRASS: u32 = 198;
const COVE: u32 = 233;
const BULB: u32 = 200;

impl Mesh {
    // Closed, hard-edged rectangular stock for rails, battens and reveals.
    // Each face has its own normal, including the hidden shadow casters.
    pub(super) fn stock(&mut self, c: V, d: V, material: u32) {
        for axis in 0..3 {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            for sign in [-1., 1.] {
                self.grid(1, 1, material, |u, v| {
                    let mut normal = [0.; 3];
                    normal[axis] = sign;
                    let mut point = c;
                    point[axis] += sign * d[axis] * 0.5;
                    point[a] += (u - 0.5) * d[a];
                    point[b] += (0.5 - v) * sign * d[b];
                    (point, normal, [u, v])
                });
            }
        }
    }
    fn sconce(&mut self, side: f32, x: f32, y: f32, z: f32, h: f32) {
        let b = [0.; 4];
        self.stock([side * (x + 0.115), y, z], [0.083, h + 0.218, 0.19], TRIM);
        self.stock(
            [side * (x + 0.063), y - h * 0.51, z],
            [0.173, 0.035, 0.062],
            BRASS,
        );
        self.vessel(
            [side * x, y - h * 0.5, z],
            [0.077, h, 0.077],
            b,
            BULB,
            &[
                (0., 0.42),
                (0.09, 0.89),
                (0.22, 1.),
                (0.83, 1.),
                (0.97, 0.75),
                (1., 0.),
            ],
        );
        for k in [-1., 1.] {
            self.stock(
                [side * x, y + h * k * 0.462, z],
                [0.151, 0.024, 0.151],
                BRASS,
            );
            self.stock(
                [side * (x - 0.065), y, z + 0.048 * k],
                [0.013, h * 0.95, 0.013],
                BRASS,
            );
        }
    }
    fn print_on_wall(&mut self, k: f32, y: f32, z: f32, w: f32, h: f32, chart: Chart) {
        self.stock([k * 3.022, y, z], [0.052, h + 0.092, w + 0.092], TRIM);
        self.stock([k * 2.996, y, z], [0.012, h + 0.023, w + 0.023], BRASS);
        self.panel([k * 2.984, y, z], [0., 0., k * w], [0., h, 0.], chart, 145);
    }
    fn ceiling_spot(&mut self, pos: V, r: f32) {
        self.vessel(
            pos,
            [r, 0.044, r],
            [0.; 4],
            BRASS,
            &[(0., 0.72), (0.42, 1.), (1., 1.)],
        );
        self.grid(16, 1, BULB, |u, v| {
            let (s, c) = (u * TAU).sin_cos();
            (
                at(pos, [v * r * 0.708 * c, -0.002, v * r * 0.708 * s]),
                [0., -1., 0.],
                [u, v],
            )
        });
    }
    pub(super) fn architecture(&mut self, id: usize, x: f32, front: f32, back: f32, hi: f32) {
        let length = back - front;
        let mid = (front + back) * 0.5;
        if id == 5 {
            // The header is flush with the inside of the window jambs.
            // A single opal diffuser spans five mitred runs, ending over
            // the two walnut panels. The centre above the TV stays clear.
            let jamb = 1.72;
            let wall = -1.634;
            let end = 1.144;
            for k in [-1., 1.] {
                self.stock(
                    [k * (jamb + x) * 0.5, hi - 0.013, mid],
                    [x - jamb, 0.026, length],
                    TRIM,
                );
                self.ceiling_spot([k * 1.44, hi - 0.041, 0.735], 0.046);
            }
            let route = |i: usize, t: f32| {
                let inset = t * 0.014;
                let side = jamb - inset;
                let (x, z) = [
                    (-end, wall + inset),
                    (-side, wall + inset),
                    (-side, back - inset),
                    (side, back - inset),
                    (side, wall + inset),
                    (end, wall + inset),
                ][i];
                [x, hi - 0.015 + inset, z]
            };
            for (i, normal) in [
                [0., -1., 1.],
                [1., -1., 0.],
                [0., -1., -1.],
                [-1., -1., 0.],
                [0., -1., 1.],
            ]
            .into_iter()
            .enumerate()
            {
                self.grid(1, 1, COVE, |u, v| {
                    (route(i + u as usize, v), unit(normal), [i as f32 + u, v])
                });
            }
            self.stock([0., 1.444, 1.221], [2.26, 0.422, 0.04], TRIM);
            for j in -18..=18 {
                self.stock([j as f32 * 0.06, 1.444, 1.189], [0.037, 0.414, 0.026], TRIM);
            }
            return;
        }
        for side in [-1., 1.] {
            for (y, d, w, finish) in [
                (0.078, 0.146, 0.057, TRIM),
                (hi - 0.066, 0.13, 0.11, TRIM),
                (hi - 0.15, 0.04, 0.067, TRIM),
                (hi - 0.123, 0.014, 0.12, BRASS),
            ] {
                if id == 0 && side > 0. {
                    self.stock(
                        [x - w * 0.5, y, (front + 0.55) * 0.5],
                        [w, d, 0.55 - front],
                        finish,
                    );
                } else if id == 0 && side < 0. && y < 0.1 {
                    // Leave the doorway open down to the hallway runner.
                    for (a, b) in [(front, 0.145), (1.175, back)] {
                        self.stock([-x + w * 0.5, y, (a + b) * 0.5], [w, d, b - a], finish);
                    }
                } else {
                    self.stock([side * (x - w * 0.5), y, mid], [w, d, length], finish);
                }
            }
            let k = side;
            match id {
                0 => {
                    if k < 0. {
                        self.landscape([-3.049, 1.791, -1.538], PI * 0.5, 0.535, 0.751, 0);
                        // Panelled louvred door with a separate frame and pull.
                        let z = -0.509;
                        self.stock([k * 3.009, 1.107, z], [0.057, 2.214, 1.003], TRIM);
                        for j in 0..27 {
                            self.stock(
                                [k * 2.968, 0.271 + j as f32 * 0.067, z],
                                [0.036, 0.049, 0.783],
                                TRIM,
                            );
                        }
                        for sign in [-1., 1.] {
                            self.stock(
                                [k * 2.963, 1.123, z + sign * 0.507],
                                [0.103, 2.246, 0.082],
                                TRIM,
                            );
                        }
                        self.stock([k * 2.96, 2.253, z], [0.114, 0.081, 1.13], TRIM);
                        self.stock([k * 2.917, 1.023, z - 0.43], [0.083, 0.164, 0.039], BRASS);
                    } else {
                        self.chair = Some(([0.; 3], 0., [0., 0., -0.945]));
                        self.print_on_wall(k, 1.941, -0.142, 1.224, 0.918, [272., 87., 318., 118.]);
                        self.sideboard();
                        self.stock([2.805, 0.737, 0.636], [0.46, 0.053, 1.52], TRIM);
                        for dz in [-0.652, 0.652] {
                            for px in [2.61, 2.956] {
                                self.stock([px, 0.36, 0.636 + dz], [0.064, 0.72, 0.064], TRIM);
                            }
                        }
                        self.plant(
                            [2.732, 0.767, 0.928],
                            0.41,
                            [241., 125., 250., 131.],
                            [192., 87., 213., 101.],
                            13,
                        );
                        self.chair = None;
                    }
                }
                1 => {
                    for z in [-1.31, 1.53] {
                        self.sconce(k, 2.85, 1.99, z, 0.31);
                    }
                    self.stock([k * 2.989, 1.06, mid], [0.08, 0.084, length], TRIM);
                    for j in 0..8 {
                        self.stock(
                            [k * 3.014, 0.561, -2.49 + j as f32 * 0.711],
                            [0.052, 0.932, 0.061],
                            TRIM,
                        );
                    }
                    self.print_on_wall(
                        k,
                        2.031,
                        0.117,
                        1.263,
                        0.811,
                        if k < 0. {
                            [551.8, 116., 582.7, 141.]
                        } else {
                            [261., 106., 283., 123.]
                        },
                    );
                }
                2 => {
                    self.sconce(k, 2.84, 2.29, 1.94, 0.394);
                    for z in [-2.43, -1.611, 1.251, 2.41] {
                        self.stock([2.974 * k, 1.6, z], [0.148, 3.2, 0.132], TRIM);
                    }
                    if k > 0. {
                        // The panes sit behind the steel mullions. Separate
                        // sills and jambs cast shadows through the opening.
                        self.bank(1.);
                        for i in 0..6 {
                            self.stock(
                                [2.991, 1.81, -1.56 + 0.552 * i as f32],
                                [0.095, 1.81, 0.032],
                                TRIM,
                            );
                        }
                        for y in [0.934, 2.21, 2.67] {
                            self.stock([2.987, y, -0.18], [0.102, 0.054, 2.794], TRIM);
                        }
                        self.stock([2.922, 0.891, -0.18], [0.238, 0.061, 2.94], TRIM);
                    } else {
                        self.print_on_wall(k, 1.932, -0.189, 1.887, 1.02, [402., 106., 451., 130.]);
                    }
                }
                3 => {
                    for j in 0..24 {
                        self.stock(
                            [2.991 * k, 1.54, mid + (j as f32 - 11.5) * 0.216],
                            [0.087, 2.98, 0.052],
                            TRIM,
                        );
                    }
                    self.stock([k * 2.927, 3.049, mid], [0.026, 0.014, 3.72], BULB);
                    self.ceiling_spot([k * 1.38, hi - 0.042, 0.12], 0.089);
                    self.plant(
                        [k * 2.216, 0., 1.856],
                        1.842,
                        [301., 208., 330., 228.],
                        [553., 117., 560., 138.],
                        18,
                    );
                }
                4 => {
                    for z in [-1.425, 0.565, 2.555] {
                        self.sconce(k, 4.307, 2.226, z, 0.77);
                        for side in [-1., 1.] {
                            self.stock(
                                [4.467 * k, 2.113, z + side * 0.163],
                                [0.166, 4.226, 0.047],
                                TRIM,
                            );
                            self.stock(
                                [4.37 * k, 2.113, z + side * 0.163],
                                [0.031, 4.226, 0.019],
                                BRASS,
                            );
                        }
                        for n in 0..3 {
                            let width = 0.246 - 0.064 * n as f32;
                            let height = 2.056 + 0.144 * n as f32;
                            for sign in [-1., 1.] {
                                self.stock(
                                    [k * 4.486, 2.11, z - 0.916 + sign * width],
                                    [0.035, height, 0.024],
                                    BRASS,
                                );
                                self.stock(
                                    [k * 4.486, 2.11 + sign * height * 0.5, z - 0.916],
                                    [0.035, 0.024, 2. * width],
                                    BRASS,
                                );
                            }
                        }
                    }
                    for z in [-1.14, 0.53, 2.1, 3.49] {
                        self.ceiling_spot([k * 0.92, hi - 0.046, z], 0.09);
                    }
                }
                _ => (),
            }
        }
        if id == 4 {
            // Stepped acoustic soffits and bronze reveals follow the auditorium.
            for j in 0..3 {
                let offset = 0.46 + j as f32 * 0.236;
                let y = hi - 0.368 + j as f32 * 0.115;
                for k in [-1., 1.] {
                    self.stock(
                        [k * (x - offset), y + 0.035, mid],
                        [0.347, 0.17, length - offset * 2.],
                        TRIM,
                    );
                    self.stock(
                        [k * (x - offset), y - 0.057, mid],
                        [0.031, 0.021, length - offset * 2.],
                        BRASS,
                    );
                    self.stock(
                        [0., y + 0.035, mid + k * (length * 0.5 - offset)],
                        [2. * (x - offset) + 0.344, 0.17, 0.339],
                        TRIM,
                    );
                    self.stock(
                        [0., y - 0.057, mid + k * (length * 0.5 - offset)],
                        [2. * (x - offset), 0.021, 0.031],
                        BRASS,
                    );
                }
            }
        } else if id == 2 {
            for i in -2..=2 {
                self.stock([0., 3.098, i as f32 * 1.102], [6.084, 0.185, 0.12], TRIM);
            }
        } else if id == 1 {
            for (r, h) in [(0.44, 0.029), (0.385, 0.043), (0.195, 0.055)] {
                self.vessel(
                    [0., hi - h, 0.02],
                    [r, h, r],
                    [0.; 4],
                    TRIM,
                    &[(0., 0.), (0., 0.96), (0.72, 1.), (1., 1.)],
                );
            }
        } else if id == 0 {
            self.ceiling_spot([0., hi - 0.051, -0.33], 0.163);
        }
    }
}
