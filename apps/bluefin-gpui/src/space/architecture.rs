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
                    let uv = if material == 219 {
                        Self::binding_uv(c, u, 0.5 - (point[1] - c[1]) / d[1])
                    } else {
                        [u, v]
                    };
                    (point, normal, uv)
                });
            }
        }
    }
    // The left edge of the Loft reference is an open dining bay. The first
    // flight climbs along its far wall and turns onto a shallow landing.
    pub(super) fn loft_gallery(&mut self) {
        let blank = [0.; 4];
        for (y, z, mat) in [(0., -5.31, 57), (3.2, 5.31, 195)] {
            self.panel([-4.86, y, -0.025], [3.62, 0., 0.], [0., 0., z], blank, mat);
        }
        self.panel(
            [-6.67, 1.6, -0.025],
            [0., 0., -5.31],
            [0., 3.2, 0.],
            blank,
            196,
        );
        for (z, dx) in [(-2.68, 3.62), (2.63, -3.62)] {
            self.panel([-4.86, 1.6, z], [dx, 0., 0.], [0., 3.2, 0.], blank, 196);
        }
        for (z, w) in [(-2.146, 1.068), (1.945, 1.37)] {
            self.stock([-3.089, 1.60, z], [0.156, 3.20, w], 196);
        }
        self.stock([-3.08, 2.862, -0.177], [0.226, 0.657, 2.934], 196);
        for z in [-1.56, 1.224] {
            self.stock([-3.048, 1.311, z], [0.175, 2.622, 0.142], 197);
        }
        self.stock([-3.026, 2.571, -0.175], [0.236, 0.123, 2.906], 184);
        for j in 0..14 {
            let rise = 0.161 * (j + 1) as f32;
            let z = -2.38 + j as f32 * 0.253;
            self.stock([-6.129, rise - 0.029, z], [0.961, 0.058, 0.278], 184);
            self.stock([-6.129, rise - 0.107, z - 0.121], [0.961, 0.114, 0.02], 197);
            self.stock([-5.715, rise + 0.423, z], [0.022, 0.846, 0.022], 197);
        }
        // Follow the pitch of the treads with the continuous handrail.
        for side in [-1., 1.] {
            self.grid(10, 14, 184, |u, v| {
                let (s, c) = (u * TAU).sin_cos();
                (
                    [
                        -6.129 + side * 0.414 + s * 0.036,
                        1.007 + 2.093 * v + 0.035 * c,
                        -2.38 + 3.289 * v,
                    ],
                    unit([s, c, -0.636 * c]),
                    [u, v],
                )
            });
        }
        self.stock([-5.739, 2.178, 1.822], [1.852, 0.152, 1.582], 184);
        for i in 0..11 {
            self.stock(
                [-4.866, 2.66, 1.115 + i as f32 * 0.143],
                [0.023, 0.812, 0.023],
                197,
            );
        }
        self.stock([-4.866, 3.064, 1.822], [0.061, 0.067, 1.496], 184);
        // Walnut table and bent backs around a separate opal pendant.
        self.vessel(
            [-4.25, 0., -0.161],
            [0.265, 0.721, 0.265],
            blank,
            197,
            &[
                (0., 1.),
                (0.07, 0.97),
                (0.22, 0.253),
                (0.916, 0.199),
                (1., 0.754),
            ],
        );
        self.drum(
            [-4.25, 0.754, -0.161],
            [1.142, 0.066, 1.142],
            blank,
            blank,
            184,
        );
        for a in [0.55_f32, 2.12, 3.69, 5.26] {
            let (s, c) = a.sin_cos();
            self.chair = Some(([0.; 3], a, [-4.25 - 0.771 * s, 0., -0.161 - 0.771 * c]));
            self.stock([0., 0.447, 0.], [0.417, 0.045, 0.438], 184);
            for x in [-0.181, 0.181] {
                self.stock([x, 0.225, 0.171], [0.033, 0.45, 0.031], 197);
                self.stock([x, 0.44, -0.171], [0.033, 0.88, 0.031], 197);
            }
            self.grid(12, 3, 184, |u, v| {
                let x = u - 0.5;
                (
                    [0.46 * x, 0.94 - 0.229 * v, 0.218 * x * x - 0.201],
                    unit([-x, 0., 1.]),
                    [u, v],
                )
            });
            self.chair = None;
        }
        self.stock([-4.25, 2.697, -0.161], [0.012, 1.006, 0.012], 197);
        self.vessel(
            [-4.25, 1.926, -0.161],
            [0.245, 0.281, 0.245],
            blank,
            188,
            &[
                (0., 0.14),
                (0.04, 1.),
                (0.25, 0.954),
                (0.64, 0.629),
                (0.89, 0.247),
                (1., 0.178),
            ],
        );
    }

    // Recesses beyond the TV partition. The eye sees the far wall on
    // the diagonal, so carry each return beyond the side wall of the seat.
    pub(super) fn listening_return(&mut self, side: f32, reveal: f32) {
        let blank = [0.; 4];
        let outside = 5.55;
        let mid = side * (outside + reveal) * 0.5;
        let width = outside - reveal;
        let vertical = [0., 3.2, 0.];
        let cross = [width, 0., 0.];
        self.panel([mid, 0., -4.16], cross, [0., 0., -2.96], blank, 57);
        self.panel([mid, 3.2, -4.16], cross, [0., 0., 2.96], blank, 195);
        self.panel([mid, 1.6, -5.64], cross, vertical, blank, 196);
        self.panel(
            [4.3 * side, 1.6, -2.68],
            [-2.5, 0., 0.],
            vertical,
            blank,
            196,
        );
        for (x, direction) in [(outside, 1.), (reveal, -1.)] {
            self.panel(
                [x * side, 1.6, -4.16],
                [0., 0., 2.96 * direction * side],
                vertical,
                blank,
                196,
            );
            self.stock(
                [(x - direction * 0.024) * side, 0.071, -4.16],
                [0.048, 0.142, 2.96],
                TRIM,
            );
        }
        self.stock([mid, 0.073, -5.615], [width, 0.146, 0.05], TRIM);
        self.stock([mid, 2.968, -5.547], [width, 0.09, 0.168], TRIM);
        self.stock([mid, 2.917, -5.494], [width, 0.012, 0.036], BULB);
        self.stock([side * reveal, 1.587, -2.674], [0.072, 3.174, 0.111], 184);
        // Recessed walnut shelves with a warm lamp under the top valance.
        for x in [2.703, 4.884] {
            self.stock([side * x, 1.586, -5.478], [0.047, 2.641, 0.324], 184);
        }
        for y in [0.302, 0.886, 1.47, 2.054, 2.638] {
            self.stock([side * 3.7935, y, -5.484], [2.145, 0.038, 0.309], 184);
        }
        for row in 0..4 {
            let base = 0.321 + 0.584 * row as f32;
            let flip = if row % 2 == 0 { side } else { -side };
            for j in 0..7 {
                let h = 0.255 + 0.085 * (row as f32 * 3.8 + j as f32 * 1.97).sin().abs();
                self.stock(
                    [
                        side * 3.794 + flip * (0.523 + 0.054 * j as f32),
                        base + h * 0.5,
                        -5.48,
                    ],
                    [0.051, h, 0.207],
                    219,
                );
            }
            self.vessel(
                [side * 3.794 - flip * 0.583, base, -5.484],
                [0.111, 0.235 + 0.042 * row as f32, 0.111],
                blank,
                if row % 2 == 0 { BRASS } else { 217 },
                &[
                    (0., 0.63),
                    (0.23, 0.96),
                    (0.47, 1.),
                    (0.8, 0.418),
                    (0.96, 0.368),
                    (1., 0.433),
                ],
            );
        }
        self.ceiling_spot([side * 3.8, 3.164, -4.37], 0.134);
        if side > 0. {
            // A reading chair faces diagonally into the opening.
            self.chair = Some(([0.; 3], -0.587, [3.755, 0., -4.49]));
            self.soft([0., 0.246, 0.], [1.026, 0.412, 0.921], 0.37, blank, 105);
            self.cushion([0., 0.48, 0.045], [0.883, 0.192, 0.763], blank);
            self.soft([0., 0.706, -0.355], [1.049, 0.889, 0.311], 0.46, blank, 105);
            for k in [-1., 1.] {
                self.soft(
                    [0.468 * k, 0.538, 0.018],
                    [0.187, 0.472, 0.865],
                    0.42,
                    blank,
                    105,
                );
            }
            self.chair = None;
        } else {
            // A low console and a clear walkway back to the main seats.
            self.stock([-3.779, 0.66, -4.889], [1.72, 0.067, 0.405], 184);
            for x in [-4.51, -3.05] {
                self.stock([x, 0.314, -4.889], [0.055, 0.628, 0.381], TRIM);
            }
            self.vessel(
                [-3.392, 0.694, -4.899],
                [0.165, 0.153, 0.165],
                blank,
                BRASS,
                &[
                    (0., 0.434),
                    (0.27, 0.66),
                    (0.91, 1.),
                    (1., 0.997),
                    (0.9, 0.94),
                    (0.2, 0.53),
                ],
            );
        }
    }

    pub(super) fn listening_shelves(&mut self, side: f32) {
        // The warm side recesses are cut between the acoustic battens.
        let z = -0.481;
        for k in [-1., 1.] {
            self.stock(
                [side * 2.861, 1.841, z + k * 0.496],
                [0.219, 1.887, 0.043],
                184,
            );
        }
        for j in 0..5 {
            let y = 0.914 + 0.46 * j as f32;
            self.stock([side * 2.849, y, z], [0.248, 0.036, 1.014], 184);
            self.stock([side * 2.739, y - 0.019, z], [0.015, 0.008, 0.894], 200);
            if j == 4 {
                break;
            }
            for i in 0..9 {
                let phase = (9 * j + i) as f32;
                let h = 0.187 + 0.086 * (0.71 * phase).sin().abs();
                self.stock(
                    [
                        side * 2.857,
                        y + 0.018 + 0.5 * h,
                        z + side * (0.086 + 0.041 * i as f32),
                    ],
                    [0.186, h, 0.039],
                    219,
                );
            }
            let radius = 0.106 - 0.009 * j as f32;
            self.vessel(
                [side * 2.862, y + 0.018, z - 0.23 * side],
                [radius, 0.199 + j as f32 * 0.028, radius],
                [0.; 4],
                if j % 2 == 1 { 216 } else { 217 },
                &[
                    (0., 0.71),
                    (0.26, 0.954),
                    (0.55, 1.),
                    (0.817, 0.351),
                    (1., 0.358),
                    (1., 0.301),
                    (0.72, 0.184),
                ],
            );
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
        // Twelve quads, matching the two old backing blocks exactly. The
        // opening is now genuinely hollow: wood returns project from the wall,
        // the front rail catches light, and a gilt bevel meets recessed paper.
        // Keep this topology stable for the per-vertex illumination packs.
        let profile = [(0., 0.), (0., 0.068), (0.037, 0.068), (0.046, 0.064)];
        for side in 0..4 {
            for (band, pair) in profile.windows(2).enumerate() {
                let [(a, depth), (b, next)] = [pair[0], pair[1]];
                let [outward, front, _] = unit([next - depth, b - a, 0.]);
                let local_normal = [
                    [0., outward, front], [outward, 0., front],
                    [0., -outward, front], [-outward, 0., front],
                ][side];
                let normal = [-k * local_normal[2], local_normal[1], k * local_normal[0]];
                self.grid(1, 1, if band == 2 { BRASS } else { TRIM }, |u, v| {
                    let (inset, relief) = pair[v as usize];
                    let rx = w * 0.5 + 0.046 - inset;
                    let ry = h * 0.5 + 0.046 - inset;
                    let [along, height] = [
                        [-rx, ry], [rx, ry], [rx, -ry], [-rx, -ry],
                    ][(side + u as usize) % 4];
                    ([k * (3.048 - relief), y + height, z + k * along], normal, [u, v])
                });
            }
        }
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
                if id == 2 && side < 0. && y < 0.1 {
                    continue;
                }
                if id == 0 && side > 0. {
                    self.stock([7.02 - w * 0.5, y, mid], [w, d, length], finish);
                } else if id == 0 && side < 0. && y < 0.1 {
                    // Leave the doorway open down to the hallway runner.
                    for (a, b) in [(front, -0.2), (1.52, back)] {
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
                        self.landscape([-3.799, 1.791, -1.86], PI * 0.5, 0.535, 0.751, 0);
                        // Panelled louvred door with a separate frame and pull.
                        let z = -0.837;
                        self.stock([k * 3.759, 1.107, z], [0.057, 2.214, 1.003], TRIM);
                        for j in 0..27 {
                            self.stock(
                                [k * 3.718, 0.271 + j as f32 * 0.067, z],
                                [0.036, 0.049, 0.783],
                                TRIM,
                            );
                        }
                        for sign in [-1., 1.] {
                            self.stock(
                                [k * 3.713, 1.123, z + sign * 0.507],
                                [0.103, 2.246, 0.082],
                                TRIM,
                            );
                        }
                        self.stock([k * 3.71, 2.253, z], [0.114, 0.081, 1.13], TRIM);
                        self.stock([k * 3.667, 1.023, z - 0.43], [0.083, 0.164, 0.039], BRASS);
                    } else {
                        // The sideboard continues along the TV wall, with no dividing return.
                        self.chair = Some(([3.05, 0., 0.636], PI * 0.5, [4.361, 0., -2.68]));
                        self.print_on_wall(k, 1.724, 0.581, 1.117, 0.838, [272., 87., 318., 118.]);
                        self.sideboard();
                        self.stock([2.805, 0.737, 0.636], [0.46, 0.053, 1.52], TRIM);
                        for dz in [-0.652, 0.652] {
                            for px in [2.61, 2.956] {
                                self.stock([px, 0.36, 0.636 + dz], [0.064, 0.72, 0.064], TRIM);
                            }
                        }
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
                    if k > 0. {
                        self.print_on_wall(k, 2.031, 0.117, 1.263, 0.811, [0., 0., 630., 315.]);
                    } else {
                        self.print_on_wall(k, 2.171, 0.117, 0.912, 1.033, [0., 0., 630., 315.]);
                    }
                }
                2 => {
                    self.sconce(k, 2.84, 2.29, 1.94, 0.394);
                    for z in [-2.43, -1.611, 1.251, 2.41] {
                        self.stock([2.974 * k, 1.6, z], [0.148, 3.2, 0.132], TRIM);
                    }
                    if k > 0. {
                        // The panes sit behind the steel mullions. Separate
                        // sills and jambs cast shadows through the opening.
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
                        self.loft_gallery();
                    }
                }
                3 => {
                    self.listening_shelves(k);
                    for j in 0..24 {
                        if (5..12).contains(&j) {
                            continue;
                        }
                        self.stock(
                            [2.991 * k, 1.54, mid + (j as f32 - 11.5) * 0.216],
                            [0.087, 2.98, 0.052],
                            TRIM,
                        );
                    }
                    self.stock([k * 2.927, 3.049, mid], [0.026, 0.014, 3.72], BULB);
                    self.ceiling_spot([k * 1.38, hi - 0.042, 0.12], 0.089);
                    // Slotted reveal and amber diffuser above the acoustic
                    // panels wrap the listening area on three sides.
                    self.stock([k * 1.426, 3.037, -2.617], [2.854, 0.025, 0.041], 200);
                    self.stock([k * 1.426, 3.088, -2.589], [2.854, 0.068, 0.113], 197);
                    self.stock([k * 2.967, 3.043, -2.183], [0.028, 0.017, 0.683], 200);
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
        }
    }
}
