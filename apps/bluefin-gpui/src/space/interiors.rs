//! Textured sets in metres. Each rectangle is an independent UV chart in
//! the original room artwork, measured on a 630 by 315 reference grid.
//! Shared vertex positions close the corners. No lens transform is applied
//! to either the triangles or the view when the listener moves.
use super::*;
#[path = "architecture.rs"]
mod architecture;
#[path = "auditorium.rs"]
mod auditorium;
#[path = "forms.rs"]
mod forms;
pub(super) use forms::Forms;
#[path = "chair.rs"]
mod chair;
#[path = "city.rs"]
mod city;
#[path = "den.rs"]
mod den;
#[path = "greenery.rs"]
mod greenery;
#[path = "objects.rs"]
mod objects;

use std::f32::consts::{PI, TAU};
type Chart = [f32; 4];
const MATTE: u32 = 0x570000;
const POLISH: u32 = 0x4500ff;
fn map([l, t, r, b]: Chart, u: f32, v: f32) -> [f32; 2] {
    [(l + (r - l) * u) / 630., (t + (b - t) * v) / 315.]
}
fn unit(p: V) -> V {
    scale(p, 1. / p[0].hypot(p[1]).hypot(p[2]).max(1e-7))
}
impl Mesh {
    fn grid(
        &mut self,
        cols: usize,
        rows: usize,
        finish: u32,
        sample: impl Fn(f32, f32) -> (V, V, [f32; 2]),
    ) {
        if self.refine_grid(cols, rows, finish, &sample) {
            return;
        }
        let first = self.count() as usize;
        assert!(first + (cols + 1) * (rows + 1) <= 65536);
        for j in 0..=rows {
            for i in 0..=cols {
                let (p, n, uv) = sample(i as f32 / cols as f32, j as f32 / rows as f32);
                self.point(p, n, uv, 52., finish);
                if i > 0 && j > 0 {
                    let k = first + j * (cols + 1) + i;
                    for idx in [k - cols - 2, k - cols - 1, k, k - cols - 2, k, k - 1] {
                        self.indices.extend_from_slice(&(idx as u16).to_le_bytes());
                    }
                }
            }
        }
    }
    fn panel(&mut self, c: V, x: V, y: V, uv: Chart, finish: u32) {
        let n = unit([
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ]);
        let steps = |v: V| {
            (v[0].abs().max(v[1].abs()).max(v[2].abs()) * 6.)
                .ceil()
                .clamp(1., 36.) as usize
        };
        // Save the fine sampling for mouldings, seats and pools of light.
        let steps = |v| {
            if finish == 240 {
                (steps(v) * 2).div_ceil(3)
            } else if finish == 192 {
                steps(v).div_ceil(5)
            } else if c[2] > 2.6 || c[1] > 3.19 {
                steps(v).div_ceil(2)
            } else {
                steps(v)
            }
        };
        self.grid(steps(x), steps(y), finish, |u, v| {
            (
                at(at(c, scale(x, u - 0.5)), scale(y, 0.5 - v)),
                n,
                map(uv, u, v),
            )
        });
    }
    fn joinery(&mut self, c: V, [w, h, d]: V, face: Chart, top: Chart, edge: Chart, finish: u32) {
        let x = [w, 0., 0.];
        let y = [0., h, 0.];
        let z = [0., 0., d];
        for k in [-1., 1.] {
            self.panel(
                at(c, scale(z, 0.5 * k)),
                scale(x, k),
                y,
                if k > 0. { face } else { edge },
                finish,
            );
            self.panel(at(c, scale(x, 0.5 * k)), scale(z, -k), y, edge, finish);
            self.panel(
                at(c, scale(y, 0.5 * k)),
                x,
                scale(z, -k),
                if k > 0. { top } else { edge },
                finish,
            );
        }
    }
    // Six charts meet on the bevel. The sample density increases at
    // each edge so the cloth and its normal stay smooth around corners.
    fn cushion(&mut self, c: V, d: V, chart: Chart) {
        let r = (d[0].min(d[1]).min(d[2]) * 0.38).min(0.152);
        for axis in 0..3 {
            let a = if axis == 0 { 2 } else { 0 };
            let b = 3 - axis - a;
            for sign in [-1., 1.] {
                self.grid(6, 6, 0x490069, |u, v| {
                    let param = |t: f32| -(PI * t).cos();
                    let mut q = [0.; 3];
                    q[axis] = sign * d[axis] * 0.5;
                    q[a] = param(u) * d[a] * 0.5;
                    q[b] = -param(v) * d[b] * 0.5;
                    let core: V =
                        std::array::from_fn(|j| q[j].clamp(r - d[j] * 0.5, d[j] * 0.5 - r));
                    let n = unit(at(q, scale(core, -1.)));
                    // Avoid flat upholstery. A shallow crown with a gathered welt
                    // tapers to the same position along every shared face edge.
                    let uvw: V = std::array::from_fn(|j| 2. * q[j] / d[j]);
                    let crown = (1. - uvw[a] * uvw[a]) * (1. - uvw[b] * uvw[b]);
                    let loft = if d[1] < 0.29 { 0.008 } else { 0.012 };
                    let seam = 0.0028 * (-(crown - 0.16).powi(2) * 188.).exp();
                    let p = at(at(c, core), scale(n, r + loft * crown - seam));
                    let mut slope = n;
                    for j in [a, b] {
                        let other = if j == a { b } else { a };
                        slope[j] +=
                            4. * loft * uvw[j] * (1. - uvw[other] * uvw[other]) * crown / d[j];
                    }
                    let n = unit(slope);
                    let uv = map(
                        chart,
                        0.5 + (p[a] - c[a]) / d[a],
                        0.5 - (p[b] - c[b]) / d[b],
                    );
                    (p, n, uv)
                });
            }
        }
    }
    // Curved drivers and glassware use planar labels across their faces.
    fn soft(&mut self, c: V, d: V, power: f32, chart: Chart, finish: u32) {
        if power < 0.6 && !matches!(finish, 224 | 238) {
            self.cushion(c, d, chart);
            return;
        }
        let size = d.map(|r| r * 0.5);
        let signed = |a: f32, b: f32| a.signum() * a.abs().powf(b);
        let (cols, rows) = match finish {
            224 if d[1] < 0.3 => (16, 8),
            238 => (12, 6),
            _ => (24, 12),
        };
        self.grid(cols, rows, finish, |u, v| {
            let (s, b) = ((u - 0.5) * TAU).sin_cos();
            let (t, a) = ((0.5 - v) * PI).sin_cos();
            let dir = [a * s, t, a * b];
            let p = std::array::from_fn(|i| c[i] + size[i] * signed(dir[i], power));
            let n = unit(std::array::from_fn(|i| {
                signed(dir[i], 2. - power) / size[i]
            }));
            let uv = map(
                chart,
                0.5 + 0.5 * signed(dir[0], power),
                0.5 - 0.5 * signed(t, power),
            );
            (p, n, uv)
        })
    }
    fn drum(&mut self, c: V, [w, h, d]: V, face: Chart, top: Chart, finish: u32) {
        self.grid(40, 3, finish, |u, v| {
            let (s, b) = ((u - 0.5) * TAU).sin_cos();
            (
                at(c, [w * s * 0.5, h * (0.5 - v), d * b * 0.5]),
                unit([s / w, 0., b / d]),
                map(face, 0.5 + s * 0.5, v),
            )
        });
        for k in [-1., 1.] {
            self.grid(40, 5, finish, |u, r| {
                let (s, b) = (u * TAU).sin_cos();
                (
                    at(c, [w * s * r * 0.5, h * k * 0.5, d * b * r * 0.5]),
                    [0., k, 0.],
                    map(top, 0.5 + s * r * 0.5, 0.5 + b * r * 0.5),
                )
            })
        }
    }
    pub(super) fn interior(&mut self, id: usize, forms: &Forms) {
        if id == 4 {
            return self.movie_house();
        }
        let oled = id == 5;
        let (x, z, front, back, lo, hi) = if oled {
            (1.78, 1.8, -1.8, 1.25, 0.425, 2.035)
        } else if id == 0 {
            (3.8, 2.68, -2.68, 3.44, 0., 3.2)
        } else {
            (3.05, 2.68, -2.68, 2.63, 0., 3.2)
        };
        let [left, top, right, bottom] = [
            [155., 70., 475., 227.],
            [173., 86., 457., 232.],
            [150., 61., 480., 225.],
            [160., 89., 470., 214.],
            [222., 116., 408., 193.],
            [157., 77., 473., 203.],
        ][id];
        let (h, mid, deep) = (hi - lo, (lo + hi) * 0.5, (back - front) * 0.5);
        let facing = [0., h, 0.];
        let floor = [
            [185., 245., 445., 268.],
            [110., 249., 526., 272.],
            [146., 251., 494., 274.],
            [131., 224., 234., 253.],
            [278., 263., 357., 296.],
            [170., 216., 227., 250.],
        ][id];
        self.panel(
            [0., lo, front + deep],
            [2. * x, 0., 0.],
            [0., 0., -2. * deep],
            floor,
            0x510039,
        );
        self.panel(
            [0., hi, front + deep],
            [2. * x, 0., 0.],
            [0., 0., 2. * deep],
            [0.; 4],
            195,
        );
        self.architecture(id, x, front, back, hi);
        for k in [-1., 1.] {
            let corner = 315. + k * 267.;
            // The moon canvas is a separate object, perpendicular to the TV.
            if oled && k < 0. {
                self.window(forms);
            } else if oled && k > 0. {
                for (a, b, u, v) in [
                    (front, -0.835, 473., 510.),
                    (-0.835, -0.205, 504., 510.),
                    (-0.205, 0.298, 564., 579.),
                ] {
                    self.panel(
                        [x, mid, (a + b) * 0.5],
                        [0., 0., b - a],
                        facing,
                        [u, top, v, bottom],
                        221,
                    );
                }
            } else if id == 2 && k > 0. {
                // Leave the return window open to the actual exterior.
                for (a, b, y, height) in [
                    (front, -1.56, mid, h),
                    (1.20, back, mid, h),
                    (-1.56, 1.20, 0.464, 0.928),
                    (-1.56, 1.20, 2.933, 0.534),
                ] {
                    self.panel(
                        [x, y, 0.5 * (a + b)],
                        [0., 0., b - a],
                        [0., height, 0.],
                        [0.; 4],
                        196,
                    );
                }
            } else if id == 0 && k < 0. {
                self.passage();
            } else if id == 0 {
                self.dining_bay();
            } else {
                self.panel(
                    [x * k, mid, front + deep],
                    [0., 0., (back - front) * k],
                    facing,
                    [0.; 4],
                    196,
                );
            }
            self.panel(
                [x * 0.5 * k, mid, back],
                [-x, 0., 0.],
                facing,
                [
                    if k < 0. { 0. } else { corner },
                    top,
                    if k < 0. { corner } else { 630. },
                    bottom,
                ],
                if oled { 221 } else { 191 },
            );
        }
        self.rear_fixtures(id);
        if !oled {
            self.rear_finish(id, back, hi, x);
        }
        if oled {
            self.apartment(forms);
            return;
        }

        // Use separate UV islands behind the console so the cupboard does
        // not also appear painted on the plaster when viewed from the side.
        let [l, t, r, b] = [
            [244., 186., 386., 236.],
            [237., 194., 393., 246.],
            [233., 189., 397., 243.],
            [218., 190., 298., 218.],
        ][id];
        let lip = [176., 185., 175., 182.][id];
        let w = [2.12, 2.1, 2.27, 2.69][id];
        let reveal = if id == 3 {
            1.947
        } else {
            (r - l) * x / (right - left)
        };
        let cut = hi - h * (lip - top) / (bottom - top);
        self.panel(
            [0., (hi + cut) * 0.5, -z],
            [2. * x, 0., 0.],
            [0., hi - cut, 0.],
            [left, top, right, lip],
            if id == 0 { 240 } else { MATTE },
        );
        self.panel(
            [0., cut * 0.5, -z],
            [2. * reveal, 0., 0.],
            [0., cut, 0.],
            [l, lip - 12., r, lip],
            if id == 0 { 240 } else { MATTE },
        );
        for k in [-1., 1.] {
            self.panel(
                [k * (reveal + x) * 0.5, cut * 0.5, -z],
                [x - reveal, 0., 0.],
                [0., cut, 0.],
                if k < 0. {
                    [left, lip, l - 0.5, bottom]
                } else {
                    [if id == 3 { 413. } else { r + 0.5 }, lip, right, bottom]
                },
                if id == 0 { 240 } else { MATTE },
            );
        }
        // Fill the wall behind each free-standing light with the adjacent
        // wall material. Keep the pendant out of the record chart, too.
        let patch = match id {
            1 => Some(([229., 88., 253., 131.], [289., 93., 312., 133.])),
            2 => Some(([218., 65., 266., 114.], [219., 114., 265., 162.])),
            _ => None,
        };
        if let Some(([u, v, r, b], chart)) = patch {
            self.panel(
                [
                    x * ((u + r - 2. * left) / (right - left) - 1.),
                    hi - h * ((v + b) * 0.5 - top) / (bottom - top),
                    front + 0.002,
                ],
                [2. * x * (r - u) / (right - left), 0., 0.],
                [0., h * (b - v) / (bottom - top), 0.],
                chart,
                0x0000ab,
            );
        }
        let edge = [l + 3., t + 4., l + 9., b - 5.];
        // Allow 30 mm at the skirting, with the loaded feet on the slab.
        let (centre, depth) = if id == 0 {
            (-2.15, 1.)
        } else {
            (-1.623, 0.804)
        };
        self.joinery(
            [0., 0.342, centre],
            [w, 0.676, depth - 0.054],
            [l, t, r, b],
            [l, lip, r, t],
            edge,
            MATTE,
        );
        self.joinery(
            [0., 0.701, centre],
            [w + 0.044, 0.042, depth],
            [l, t - 2., r, t + 1.],
            [l + 16., lip + 2., r - 16., t - 1.],
            edge,
            POLISH,
        );
        // The den's moon print, gallery moulding, LP shelves and alcoves.
        let frame = [
            [272., 76., 359., 134.],
            [256., 101., 289., 149.],
            [343., 77., 386., 125.],
            [217., 118., 245., 185.],
        ][id];
        let centre = |a: f32, b: f32| {
            [
                x * (2. * (a - left) / (right - left) - 1.),
                hi - h * (b - top) / (bottom - top),
                front + 0.027,
            ]
        };
        let [a, b, c, d] = frame;
        let pos = centre((a + c) * 0.5, (b + d) * 0.5);
        if id == 0 {
            // A single rebated frame. No second backing from the old wall chart.
            self.moon_frame(front);
        } else {
            self.joinery(
                pos,
                [
                    2. * x * (c - a) / (right - left),
                    h * (d - b) / (bottom - top),
                    0.052,
                ],
                frame,
                edge,
                edge,
                MATTE,
            );
        }
        self.millwork(id, forms);
        match id {
            1 => {
                // Five opal shades on the drawing room chandelier.
                let brass = [311., 62., 313., 69.];
                self.joinery(
                    [0., 2.97, 0.02],
                    [0.036, 0.46, 0.036],
                    brass,
                    brass,
                    brass,
                    216,
                );
                for j in 0..5 {
                    let (s, c) = (TAU * j as f32 / 5.).sin_cos();
                    self.vessel(
                        [s * 0.29, 2.72, 0.02 + c * 0.29],
                        [0.093, 0.18, 0.093],
                        [310., 36., 318., 44.],
                        189,
                        &[(0., 0.24), (0.22, 0.85), (0.55, 1.), (0.89, 0.63), (1., 0.)],
                    );
                    self.panel(
                        [s * 0.145, 2.731, 0.02 + c * 0.145],
                        [s * 0.29, 0., c * 0.29],
                        [0., 0.027, 0.],
                        brass,
                        216,
                    );
                }
            }
            2 => {
                // A separate floor lamp next to the corner glazing.
                self.reading_light([2.32, 0., -1.53], 1.68, [493., 137., 505., 143.]);
            }
            3 => {
                for k in [-1., 1.] {
                    self.vessel(
                        [1.66 * k, 2.08, -2.254],
                        [0.102, 0.227, 0.102],
                        [392., 121., 396., 131.],
                        188,
                        &[(0., 0.), (0.025, 1.), (0.96, 1.), (1., 0.)],
                    );
                }
            }
            _ => {}
        }
        if id == 0 {
            self.den();
            self.den_objects();
        }
        let cloth = [
            [223., 284., 344., 302.],
            [240., 283., 332., 298.],
            [253., 283., 293., 302.],
            [156., 248., 174., 270.],
        ][id];
        let accent = [
            [44., 245., 62., 264.],
            [107., 262., 124., 285.],
            [21., 246., 45., 268.],
            [74., 215., 98., 239.],
        ][id];
        for k in [-1., 1.] {
            if id == 0 {
                continue;
            }
            let side = k * 2.34;
            let sofa = cloth;
            forms.place(
                self,
                4,
                [side + 0.096 * k, 0.875, -0.338],
                [0.664, 0.611, 0.254],
                [-1.27 * k, -0.33],
                accent,
                0x490069,
            );
            self.soft([side, 0.35, 0.18], [1.12, 0.57, 2.06], 0.32, cloth, MATTE);
            self.soft(
                [side + 0.37 * k, 0.76, 0.18],
                [0.34, 0.96, 2.12],
                0.41,
                sofa,
                MATTE,
            );
            self.soft([side, 0.6, -0.77], [1.12, 0.73, 0.23], 0.42, cloth, MATTE);
            self.soft([side, 0.6, 1.13], [1.12, 0.73, 0.23], 0.42, cloth, MATTE);
        }
        if id == 0 {
            self.chair = Some(([0.; 3], 0., [0., 0., 0.83]));
        }
        for i in -1..=1 {
            let x = i as f32 * 1.04;
            self.soft([x, 0.34, 1.67], [1.11, 0.56, 1.03], 0.3, cloth, MATTE);
            let (centre, height) = if id == 0 { (0.72, 0.9) } else { (0.77, 1.) };
            self.soft([x, centre, 2.05], [1.08, height, 0.38], 0.4, cloth, MATTE);
        }
        self.chair = None;
        if id == 3 {
            self.drum(
                [0., 0.217, -0.458],
                [1.03, 0.43, 0.57],
                [254., 253., 376., 267.],
                [254., 235., 376., 252.],
                POLISH,
            );
        }
        if id == 0 {
            self.shade_glass();
        }
    }
    fn drape(&mut self, c: V, w: f32, h: f32, folds: usize) {
        // Paired gathers at the header open into deeper, softer folds.
        // Measure the *unfolded* cloth once, so the print continues across
        // pleats and stays on the same yarn from the heading to the hem.
        let cols = folds * 8;
        let cloth = |u: f32, v: f32| {
            let phase =
                TAU * u * folds as f32 + v * (0.39 * (u * 17.).sin() + 0.13 * (u * 39.).cos());
            let (s, b) = phase.sin_cos();
            let gather = 0.27 * (1. - v).powi(3);
            let depth = 0.043 * (1. + 0.27 * v + 0.07 * (u * 28.).sin());
            // Carry the heading into the soffit so the valleys don't leave
            // gaps against the ceiling when seen from below.
            at(
                c,
                [
                    (u - 0.5) * w,
                    (0.5 - v) * h
                        + 0.035 * (1. - v)
                        + v * v * (0.009 * b + 0.003 * (u * 33.).sin()),
                    depth * (s + gather * (2. * s * b)),
                ],
            )
        };
        let mut length = vec![0.0; cols + 1];
        for j in 1..=cols {
            let a = cloth((j - 1) as f32 / cols as f32, 0.5);
            let b = cloth(j as f32 / cols as f32, 0.5);
            length[j] = length[j - 1] + (a[0] - b[0]).hypot(a[2] - b[2]);
        }
        self.grid(cols, 10, 0x00007e, |u, v| {
            let dzdu = (cloth(u + 0.0001, v)[2] - cloth(u - 0.0001, v)[2]) / 0.0002;
            let dzdv = (cloth(u, v + 0.001)[2] - cloth(u, v - 0.001)[2]) / 0.002;
            (cloth(u, v), unit([-dzdu / w, dzdv / h, 1.]), {
                let at = u * cols as f32;
                let i = (at as usize).min(cols - 1);
                [
                    length[i] + (at - i as f32) * (length[i + 1] - length[i]),
                    v * h,
                ]
            })
        });
    }
    fn millwork(&mut self, id: usize, forms: &Forms) {
        // Shelf cheeks, lips and inset records have distinct silhouettes.
        let cases: &[(f32, f32, f32, f32, Chart, Chart, usize)] = match id {
            0 => &[(
                -1.94,
                1.211,
                1.025,
                2.348,
                [200., 111., 218., 219.],
                [227., 139., 234., 169.],
                4,
            )],
            2 => &[
                (
                    -2.31,
                    1.587,
                    1.01,
                    2.41,
                    [164., 83., 214., 208.],
                    [159., 98., 164., 174.],
                    4,
                ),
                (
                    0.952,
                    2.324,
                    0.936,
                    1.09,
                    [341., 76., 390., 130.],
                    [341., 96., 343., 127.],
                    2,
                ),
            ],
            3 => &[
                (
                    -1.667,
                    1.46,
                    0.57,
                    1.28,
                    [219., 136., 242., 182.],
                    [215., 136., 216., 176.],
                    2,
                ),
                (
                    1.605,
                    1.46,
                    0.55,
                    1.28,
                    [385., 136., 406., 182.],
                    [406., 130., 409., 180.],
                    2,
                ),
            ],
            _ => &[],
        };
        for &(x, y, w, h, uv, wood, count) in cases {
            let z = -2.51;
            if id == 0 || id == 2 {
                self.joinery([x, y, z - 0.16], [w, h, 0.022], wood, wood, wood, MATTE);
            } else {
                self.joinery([x, y, z - 0.04], [w, h, 0.29], uv, wood, wood, MATTE);
            }
            if id == 2 {
                for j in 0..count {
                    self.records(
                        [
                            x,
                            y - h * 0.5 + 0.0205 + j as f32 * h / count as f32,
                            z + 0.15,
                        ],
                        w - 0.112,
                        25,
                        [169., 110., 211., 128.],
                    );
                }
            }
            for side in [-1., 1.] {
                self.joinery(
                    [x + side * (w - 0.045) * 0.5, y, z],
                    [0.045, h, 0.335],
                    wood,
                    wood,
                    wood,
                    POLISH,
                );
            }
            for j in 0..=count {
                if id == 3 && j == 1 {
                    continue;
                }
                self.joinery(
                    [x, y + h * (j as f32 / count as f32 - 0.5), z],
                    [w, 0.041, 0.355],
                    wood,
                    wood,
                    wood,
                    POLISH,
                );
            }
        }
        match id {
            0 => {
                self.drape([2.358, 1.605, -2.601], 2.29, 3.19, 22);
                let wood = [401., 185., 421., 191.];
                self.drum(
                    [1.641, 0.907, -2.228],
                    [0.642, 0.071, 0.642],
                    wood,
                    wood,
                    POLISH,
                );
                self.reading_corner();
                forms.place(
                    self,
                    1,
                    [1.641, 1.226, -2.228],
                    [0.266, 0.558, 0.266],
                    [0.; 2],
                    [409., 151., 418., 175.],
                    217,
                );
                forms.place(
                    self,
                    0,
                    [1.641, 1.687, -2.228],
                    [0.54, 0.446, 0.54],
                    [0.; 2],
                    [403., 123., 425., 147.],
                    0x0000bc,
                );
            }
            1 => {
                self.plant(
                    [-1.979, 0., -2.223],
                    1.916,
                    [202., 203., 213., 212.],
                    [209., 155., 219., 169.],
                    39,
                );
                self.drape([1.64, 1.607, -2.572], 0.655, 3.19, 5);
                self.soft(
                    [-1.594, 2.707, -2.438],
                    [0.303, 0.303, 0.303],
                    1.,
                    [233., 96., 249., 111.],
                    0x0000bc,
                );
                self.joinery(
                    [-1.59, 2.402, -2.493],
                    [0.091, 0.379, 0.136],
                    [239., 111., 246., 126.],
                    [238., 120., 243., 124.],
                    [238., 120., 243., 124.],
                    216,
                );
            }
            2 => {
                self.plant(
                    [2.518, 0., -1.566],
                    1.328,
                    [524., 198., 537., 211.],
                    [513., 157., 527., 175.],
                    21,
                );
                self.plant(
                    [-1.928, 2.8125, -2.515],
                    0.367,
                    [246., 121., 253., 128.],
                    [267., 85., 273., 101.],
                    17,
                );
                let metal = [238., 56., 240., 71.];
                self.joinery(
                    [-1.288, 2.909, -2.243],
                    [0.014, 0.575, 0.014],
                    metal,
                    metal,
                    metal,
                    216,
                );
                self.soft(
                    [-1.288, 2.388, -2.243],
                    [0.59, 0.55, 0.59],
                    1.,
                    [220., 76., 261., 109.],
                    0x0000bc,
                );
                let timber = [391., 101., 395., 152.];
                for x in [1.48, 2.006, 2.63, 3.004] {
                    self.joinery(
                        [x, 2.108, -2.601],
                        [0.047, 2.17, 0.138],
                        timber,
                        timber,
                        timber,
                        POLISH,
                    );
                }
                for y in [1.048, 1.807, 2.558] {
                    self.joinery(
                        [2.265, y, -2.608],
                        [1.57, 0.042, 0.105],
                        timber,
                        timber,
                        timber,
                        POLISH,
                    );
                }
            }
            _ => {
                self.plant(
                    [-2.515, 0., -1.17],
                    1.654,
                    [90., 185., 103., 201.],
                    [85., 129., 96., 167.],
                    23,
                );
                self.plant(
                    [2.583, 0., -1.54],
                    1.46,
                    [554., 186., 568., 203.],
                    [553., 138., 562., 161.],
                    29,
                );
                let lip = [187., 145., 190., 203.];
                for k in [-1., 1.] {
                    for j in 0..15 {
                        let x = 2.044 + j as f32 * 0.064;
                        self.joinery(
                            [k * x, 1.601, -2.596],
                            [0.035, 3.191, 0.127],
                            lip,
                            lip,
                            lip,
                            MATTE,
                        );
                    }
                }
            }
        }
    }
    // The photograph has specular highlights baked into the loudspeaker.
    // Turn each driver from a radial profile instead. The flared cone sits
    // behind the rubber roll, so it also occludes correctly from the side.
    fn loudspeaker(&mut self, x: f32) {
        const CASE: u32 = 208;
        const CONE: u32 = 209;
        const RUBBER: u32 = 210;
        const ALLOY: u32 = 211;
        const CAP: u32 = 212;
        let plain = [0.; 4];
        self.joinery(
            [x, 0.493, -1.497],
            [0.28, 0.07, 0.34],
            plain,
            plain,
            plain,
            CASE,
        );
        self.joinery(
            [x, 0.493, -1.497],
            [0.282, 0.008, 0.342],
            plain,
            plain,
            plain,
            ALLOY,
        );
        self.joinery(
            [x, 0.94, -1.517],
            [0.231, 0.812, 0.258],
            plain,
            plain,
            plain,
            CASE,
        );
        self.soft([x, 1.38, -1.42], [0.09, 0.085, 0.16], 0.87, plain, CASE);
        self.soft([x, 1.38, -1.347], [0.056, 0.056, 0.018], 1., plain, ALLOY);
        self.soft([x, 1.38, -1.341], [0.043, 0.043, 0.022], 1., plain, CAP);
        let front = -1.348;
        let half = 0.1155;
        for k in [-1., 1.] {
            self.panel(
                [x + k * half, 0.94, front - 0.02],
                [0., 0., -k * 0.04],
                [0., 0.812, 0.],
                plain,
                CASE,
            );
            self.panel(
                [x, 0.94 + k * 0.406, front - 0.02],
                [0.231, 0., 0.],
                [0., 0., -k * 0.04],
                plain,
                CASE,
            );
        }
        self.panel(
            [x, 0.5935, front],
            [0.231, 0., 0.],
            [0., 0.119, 0.],
            plain,
            CASE,
        );
        for (index, radius) in [0.098, 0.098, 0.075].into_iter().enumerate() {
            let y = 0.7685 + index as f32 * 0.231;
            self.grid(48, 1, CASE, |u, v| {
                let (s, c) = (u * TAU).sin_cos();
                let r = radius + v * (half / s.abs().max(c.abs()) - radius);
                ([x + c * r, y + s * r, front], [0., 0., 1.], [0.; 2])
            });
            // Radius, axial position and radial slope of the normal.
            for (finish, profile) in [
                (
                    CAP,
                    &[(0., -0.09, 0.), (0.13, -0.12, 0.48), (0.22, -0.22, 1.5)][..],
                ),
                (
                    CONE,
                    &[
                        (0.22, -0.22, -0.53),
                        (0.51, -0.088, -0.42),
                        (0.755, -0.009, -0.21),
                    ][..],
                ),
                (
                    RUBBER,
                    &[
                        (0.755, -0.009, -1.6),
                        (0.79, 0.051, -0.86),
                        (0.832, 0.066, 0.),
                        (0.875, 0.049, 0.88),
                        (0.901, 0., 1.65),
                    ][..],
                ),
                (
                    ALLOY,
                    &[
                        (0.901, 0., -1.8),
                        (0.929, 0.029, -0.26),
                        (0.98, 0.029, 0.),
                        (1., 0., 1.9),
                    ][..],
                ),
            ] {
                self.grid(48, profile.len() - 1, finish, |u, v| {
                    let (s, c) = (u * TAU).sin_cos();
                    let (r, d, slope) = profile[(v * (profile.len() - 1) as f32).round() as usize];
                    (
                        [x + c * r * radius, y + s * r * radius, front + d * radius],
                        unit([c * slope, s * slope, 1.]),
                        [r, 0.],
                    )
                });
            }
        }
    }
    fn apartment(&mut self, forms: &Forms) {
        let walnut = [164., 104., 172., 193.];
        let trim = [220., 190., 266., 201.];
        // Match the rear wall and window reveals. Never stretch the reference
        // photograph (including its baked-in shadow) over the TV surround.
        self.panel(
            [0., 1.23, -1.8],
            [3.56, 0., 0.],
            [0., 1.61, 0.],
            [157., 77., 473., 203.],
            221,
        );
        self.joinery(
            [0., 1.235, -1.728],
            [2.29, 1.6, 0.088],
            [219., 77., 411., 187.],
            trim,
            walnut,
            221,
        );
        self.joinery(
            [0., 0.569, -1.565],
            [2.21, 0.184, 0.299],
            [220., 187., 269., 202.],
            trim,
            trim,
            POLISH,
        );
        for k in [-1., 1.] {
            let wood = if k < 0. {
                walnut
            } else {
                [455., 104., 464., 193.]
            };
            self.joinery(
                [1.464 * k, 1.23, -1.733],
                [0.628, 1.61, 0.129],
                wood,
                wood,
                wood,
                235,
            );
            for j in 0..13 {
                // The slatted wall is solid walnut. The recessed backing and
                // the projecting battens must not inherit the photo's glow.
                let x = 1.17 + 0.048 * j as f32;
                self.joinery(
                    [x * k, 1.23, -1.656],
                    [0.03, 1.607, 0.042],
                    [0.; 4],
                    [0.; 4],
                    [0.; 4],
                    234,
                );
            }
            self.loudspeaker(k * 1.246);
            let leather = if k < 0. {
                [230., 277., 299., 291.]
            } else {
                [343., 278., 393., 290.]
            };
            self.soft(
                [k * 1.52, 0.806, 0.22],
                [0.48, 0.52, 1.97],
                0.39,
                leather,
                MATTE,
            );
            forms.place(
                self,
                4,
                [1.35 * k, 0.995, 0.06],
                [0.511, 0.419, 0.181],
                [-1.378 * k, -0.334],
                if k > 0. {
                    [557., 259., 591., 274.]
                } else {
                    [71., 193., 90., 207.]
                },
                223,
            );
            for z in [-0.318, 0.22, 0.758] {
                self.soft(
                    [k * 1.12, 0.729, z],
                    [0.851, 0.267, 0.539],
                    0.44,
                    leather,
                    MATTE,
                );
            }
        }
        for x in [-0.85, 0., 0.85] {
            self.soft(
                [x, 0.737, 0.806],
                [0.852, 0.254, 0.8],
                0.3,
                [229., 279., 362., 307.],
                MATTE,
            );
            self.soft(
                [x, 0.908, 1.024],
                [0.854, 0.504, 0.335],
                0.41,
                [271., 266., 402., 289.],
                MATTE,
            );
        }
        self.joinery(
            [1.741, 1.38, -0.52],
            [0.069, 0.553, 0.58],
            trim,
            trim,
            [511., 115., 562., 165.],
            222,
        );
        for side in [-1., 1.] {
            self.vessel(
                [side * 0.69, 2.017, -0.64],
                [0.034, 0.017, 0.034],
                [455., 37., 459., 40.],
                188,
                &[(0., 0.), (0.19, 0.68), (1., 1.)],
            );
        }
        self.reading_light([1.56, 0.425, -0.996], 0.685, [517., 171., 526., 174.]);
        self.plant(
            [1.54, 0.425, -1.179],
            0.703,
            [483., 169., 489., 178.],
            [478., 144., 487., 153.],
            24,
        );
        self.plant(
            [-1.575, 0.425, -1.331],
            0.66,
            [141., 162., 148., 173.],
            [143., 146., 154., 158.],
            19,
        );
        // One stack of physical support planes. All heights are in metres.
        let blank = [0.; 4];
        let floor = 0.425;
        let underside = floor + 0.258;
        let slab = underside + 0.048;
        let plate = slab + 0.004;
        let lower_book = 0.023;
        self.drum(
            [0., (floor + underside) * 0.5, -0.765],
            [0.802, underside - floor, 0.386],
            blank,
            blank,
            160,
        );
        self.drum(
            [0., (underside + slab) * 0.5, -0.765],
            [0.992, slab - underside, 0.547],
            blank,
            blank,
            159,
        );
        // Stack two clothbound folios with the fore edges facing the seat.
        for (x, y, z, w, d, h, yaw, binding) in [
            (
                -0.263, slab, -0.707, 0.238, 0.148, lower_book, 0.50_f32, 161,
            ),
            (
                -0.275,
                slab + lower_book,
                -0.717,
                0.203,
                0.134,
                0.022,
                0.52_f32,
                162,
            ),
        ] {
            let (sn, cs) = yaw.sin_cos();
            let width = [cs, 0., sn];
            let depth = [-sn, 0., cs];
            let mut cover = |c: V, w: f32, h: f32, d: f32, finish| {
                let (u, v, t) = (scale(width, w), [0., h, 0.], scale(depth, d));
                for k in [-1., 1.] {
                    self.panel(at(c, scale(t, k * 0.5)), scale(u, k), v, blank, finish);
                    self.panel(at(c, scale(u, k * 0.5)), scale(t, -k), v, blank, finish);
                    self.panel(at(c, scale(v, k * 0.5)), u, scale(t, -k), blank, finish);
                }
            };
            for dy in [0.001, h - 0.001] {
                cover([x, y + dy, z], w, 0.002, d, binding);
            }
            let c = [x, y + h * 0.5, z];
            cover(c, w - 0.005, h - 0.004, d - 0.006, 164);
            cover(
                at(c, scale(depth, d * 0.5 - 0.0015)),
                w,
                h - 0.004,
                0.003,
                binding,
            );
        }
        let vase = [-0.100, slab, -0.781];
        self.table_vessel(
            vase,
            &[
                (0.0007, 0.),
                (0., 0.033),
                (0., 0.038),
                (0.006, 0.046),
                (0.048, 0.041),
                (0.062, 0.04),
                (0.066, 0.041),
                (0.066, 0.038),
                (0.062, 0.037),
                (0.009, 0.04),
            ],
            32,
            156,
        );
        for (i, (x, y, z, w, h, yaw, tilt)) in [
            (-0.161, 0.851, -0.731, 0.097, 0.087, -0.58, 1.06),
            (-0.067, 0.897, -0.806, 0.171, 0.079, 0.26, 0.194),
            (0.040, 0.854, -0.796, 0.089, 0.069, 1.39, 1.12),
        ]
        .into_iter()
        .enumerate()
        {
            forms.place(
                self,
                5,
                [x, y, z],
                [w, h, w * 0.968],
                [yaw, tilt],
                blank,
                151 + i as u32,
            );
            self.cut_stem(vase, [x, y, z], i as f32, 0.0024);
        }
        for k in 0..9 {
            let angle = k as f32 * 2.39996 + 0.51;
            let (sn, cs) = angle.sin_cos();
            self.grid(4, 6, 154, |u, v| {
                let t = u * 2. - 1.;
                let l = 0.11 + 0.017 * cs + 0.021 * (angle * 0.86).sin();
                let r = l * v;
                let dx = (t * 0.012 + 0.019 * v * sn) * (PI * v).sin();
                let pos = [
                    vase[0] + sn * r + cs * dx,
                    0.831 + 0.036 * (PI * v * 0.83).sin()
                        - 0.006 * t.abs()
                        - (0.015 + 0.026 * sn) * v * v,
                    -0.781 + cs * r - sn * dx,
                ];
                (pos, unit([cs * t * 0.52, 1., -sn * t * 0.52]), [u, v])
            });
        }
        // Arching leaflets at the upper bud and below the two guard blooms.
        for (x, y, z, w, h, d) in [
            (-0.185, 0.897, -0.823, -0.051, 0.013, 0.013),
            (-0.185, 0.897, -0.823, 0.046, 0.009, 0.039),
            (-0.181, 0.886, -0.825, -0.061, -0.019, 0.018),
            (-0.114, 0.82, -0.765, -0.046, -0.025, 0.064),
            (-0.097, 0.811, -0.762, 0.019, 0.003, 0.06),
            (-0.082, 0.834, -0.797, 0.08, -0.038, 0.009),
        ] {
            self.grid(3, 5, 154, |u, v| {
                let t = 2. * u - 1.;
                let spread = 0.011 * t * (PI * v).sin();
                let arch = 0.023 * (PI * v).sin();
                let p = [
                    x + w * v + d * spread * 16.,
                    y + h * v + arch - 0.018 * v * v - 0.003 * t.abs(),
                    z + d * v - w * spread * 16.,
                ];
                (p, unit([t * d * 12., 1., -w * t * 12.]), [u, v])
            });
        }
        // Three smaller, still folded heads between the open peonies.
        for (j, (x, y, z, r, tag)) in [
            (-0.231, 0.853, -0.853, 0.029, 153),
            (-0.191, 0.910, -0.831, 0.018, 151),
            (-0.037, 0.834, -0.691, 0.025, 151),
        ]
        .into_iter()
        .enumerate()
        {
            self.cut_stem(vase, [x, y, z], j as f32 + 3., 0.0018);
            for j in 0..5 {
                let a = j as f32 * 1.256637;
                let (sn, cs) = a.sin_cos();
                self.grid(2, 4, 154, |u, v| {
                    let t = u * 2. - 1.;
                    let w = r * (PI * v).sin() * 0.51 * t;
                    let d = r * (0.12 + v + 0.48 * v * v);
                    let p = [
                        x + sn * d + cs * w,
                        y + r * (-0.81 + 0.54 * (v * 3.6).sin() - 0.15 * t * t),
                        z + cs * d - sn * w,
                    ];
                    (p, unit([sn, 1., cs]), [u, v])
                });
            }
            for j in 0..9 {
                self.grid(4, 4, tag, |u, v| {
                    let t = u * 2. - 1.;
                    let a = j as f32 * 2.40 + t * (0.5 + 0.56 * v);
                    let (sn, cs) = a.sin_cos();
                    let b = v * 2.18 - 1.18;
                    let l = 1.07 - j as f32 * 0.069;
                    let radius = r * l * (b.cos() + 0.18 * t * t * v);
                    let p = [
                        x + sn * radius,
                        y + r * (b.sin() - 0.39 * t * t * v + 0.10 * (a * 8.).sin() * v),
                        z + cs * radius,
                    ];
                    (p, unit([sn, b.sin(), cs]), [0.98, 0.25 + v * 0.70])
                });
            }
        }
        // Spun brass drinks tray. A raised rolled edge encloses the
        // decanter and candle. The rocks glass stands on the marble.
        self.table_vessel(
            [0.268, slab, -0.757],
            &[
                (0.0006, 0.),
                (0., 0.143),
                (0., 0.152),
                (0.002, 0.158),
                (0.015, 0.158),
                (0.016, 0.157),
                (0.015, 0.155),
                (0.004, 0.154),
                (0.004, 0.10),
                (0.004, 0.052),
                (0.004, 0.),
            ],
            44,
            168,
        );
        self.table_vessel(vase, &[(0.04, 0.039), (0.038, 0.037), (0.038, 0.)], 24, 169);
        self.table_vessel(
            [0.242, plate, -0.728],
            &[(0.061, 0.050), (0.059, 0.046), (0.059, 0.)],
            24,
            170,
        );
        forms.place(
            self,
            2,
            [0.242, plate + 0.0695, -0.728],
            [0.104, 0.139, 0.104],
            [0.; 2],
            blank,
            155,
        );
        // Rolled rim, inner wall, thick foot and liquid meniscus.
        let glass = [0.014, slab, -0.596];
        self.table_vessel(
            glass,
            &[
                (0.0005, 0.),
                (0., 0.025),
                (0., 0.03),
                (0.002, 0.033),
                (0.010, 0.034),
                (0.012, 0.033),
                (0.054, 0.034),
                (0.060, 0.035),
                (0.062, 0.034),
                (0.062, 0.032),
                (0.060, 0.032),
                (0.013, 0.031),
                (0.011, 0.028),
                (0.011, 0.),
            ],
            36,
            157,
        );
        self.table_vessel(
            glass,
            &[(0.03, 0.031), (0.028, 0.030), (0.028, 0.)],
            32,
            158,
        );
        // The wax and thick glass come from the open jar. A separate
        // cotton wick and flame sit at its centre, in front of the lip.
        forms.place(
            self,
            6,
            [0.362, plate + 0.029, -0.762],
            [0.070, 0.058, 0.070],
            [0.; 2],
            blank,
            165,
        );
        self.table_vessel(
            [0.362, 0.773, -0.762],
            &[(0., 0.0012), (0.016, 0.0008)],
            8,
            166,
        );
        self.grid(14, 9, 167, |u, t| {
            let (sn, cs) = (u * TAU).sin_cos();
            let r = 0.0041 * (PI * t).sin().max(0.).powf(0.72) * (1.37 - 1.01 * t);
            (
                [
                    0.362 + sn * r + 0.0024 * t * t,
                    0.781 + t * 0.0155,
                    -0.762 + cs * r,
                ],
                [sn, 0., cs],
                [u, t],
            )
        });
    }

    fn cut_stem(&mut self, vase: V, end: V, i: f32, radius: f32) {
        let (sn, cs) = (i * 2.39996).sin_cos();
        // Cross under the water, then fan out above the neck.
        let path = [
            at(vase, [sn * 0.031, 0.010, cs * 0.031]),
            at(vase, [sn * 0.013, 0.046, cs * 0.013]),
            at(vase, [-sn * 0.010, 0.06, -cs * 0.010]),
            at(vase, [-sn * 0.021, 0.073, -cs * 0.021]),
            at(scale(end, 0.53), scale(at(vase, [0., 0.107, 0.]), 0.47)),
            end,
        ];
        self.grid(6, 5, 154, |u, v| {
            let j = (v * 5.).round() as usize;
            let dir = at(path[(j + 1).min(5)], scale(path[j.saturating_sub(1)], -1.));
            let (a, b) = (u * TAU).sin_cos();
            let len = dir[0].hypot(dir[1]).max(1e-7);
            let e = unit(dir);
            let side = [-dir[1] / len, dir[0] / len, 0.];
            let up = [
                -e[2] * side[1],
                e[2] * side[0],
                e[0] * side[1] - e[1] * side[0],
            ];
            let n = at(scale(side, a), scale(up, b));
            (at(path[j], scale(n, radius)), n, [u, v])
        });
    }

    fn table_vessel(&mut self, base: V, profile: &[(f32, f32)], sides: usize, finish: u32) {
        let count = profile.len() - 1;
        self.grid(sides, count, finish, |u, v| {
            let j = (v * count as f32).round() as usize;
            let (h, r) = profile[j];
            let (y0, r0) = profile[j.saturating_sub(1)];
            let (y1, r1) = profile[(j + 1).min(count)];
            let (sn, cs) = (u * TAU).sin_cos();
            (
                at(base, [r * sn, h, r * cs]),
                unit([sn * (y1 - y0), r0 - r1, cs * (y1 - y0)]),
                [u, v],
            )
        });
    }
}
