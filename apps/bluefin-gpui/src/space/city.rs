//! New York waterfront elevations and room windows.
//! Set back the far bank in forced perspective to fit the camera's depth range.
use super::*;

impl Mesh {
    fn exterior(&mut self, corners: [V; 4], [a, b, c, d]: Chart, n: V) {
        let base = self.count() as u16;
        // The red component tags the sky, the water and the building
        // faces so that sunlight does not brighten night-time window lights.
        let surface = if d < 119. {
            0x000000
        } else if d == 500. {
            0x770000
        } else {
            0xff0000
        };
        for (p, uv) in corners.into_iter().zip([[a, b], [c, b], [c, d], [a, d]]) {
            self.point(p, n, [uv[0] / 1000., uv[1] / 500.], 53., surface);
        }
        for i in [0, 1, 2, 0, 2, 3] {
            self.indices.extend_from_slice(&(base + i).to_le_bytes());
        }
    }
    pub(super) fn window(&mut self, forms: &Forms) {
        let oak = [51., 101., 55., 160.];
        let edge = [58., 107., 60., 157.];
        // The space between the jambs is open. Mullions occlude the skyline
        // in both eyes and cast shadows when integrating the window light.
        for (z, w) in [(-1.66, 0.28), (1.077, 0.346)] {
            self.joinery([-1.757, 1.23, z], [0.046, 1.61, w], oak, edge, oak, 221);
        }
        for (y, h, uv) in [
            (1.952, 0.166, [63., 74., 147., 84.]),
            (0.538, 0.226, [61., 195., 142., 208.]),
        ] {
            self.joinery([-1.748, y, -0.31], [0.082, h, 2.43], oak, oak, uv, 221);
        }
        for z in [-1.493, -0.902, -0.309, 0.282, 0.873] {
            self.joinery(
                [-1.755, 1.26, z],
                [0.084, 1.23, 0.043],
                oak,
                edge,
                edge,
                220,
            );
        }
        self.joinery(
            [-1.733, 0.673, -0.31],
            [0.13, 0.042, 2.43],
            edge,
            edge,
            oak,
            220,
        );
        // Narrow brass reading light and turned ceramic foot beside the sofa.
        let brass = [110., 149., 112., 156.];
        let c = [-1.485, 0.698, -0.98];
        self.drum(
            c,
            [0.385, 0.027, 0.385],
            [108., 190., 117., 193.],
            oak,
            POLISH,
        );
        self.drum([c[0], 0.556, c[2]], [0.06, 0.27, 0.06], oak, oak, MATTE);
        forms.place(
            self,
            1,
            [-1.485, 0.83, -0.98],
            [0.105, 0.235, 0.105],
            [0.; 2],
            brass,
            216,
        );
        forms.place(
            self,
            0,
            [-1.485, 0.976, -0.98],
            [0.176, 0.13, 0.176],
            [0.; 2],
            [103., 146., 118., 155.],
            0x0000bc,
        );

        // The shorter return window is beyond the moon print. The second
        // sightline looks downriver, past a different part of the skyline.
        for (y, h) in [(1.952, 0.166), (0.538, 0.226)] {
            self.joinery([1.748, y, 0.774], [0.082, h, 0.952], oak, oak, edge, 221);
        }
        for z in [0.32, 0.771, 1.228] {
            self.joinery([1.755, 1.26, z], [0.084, 1.23, 0.043], oak, edge, edge, 220);
        }
        self.joinery(
            [1.73, 0.673, 0.774],
            [0.13, 0.042, 0.952],
            edge,
            edge,
            oak,
            220,
        );
        self.bank(-1.);
        self.bank(1.);
    }
    // View-dependent detail set from NYC Open Data building footprints.
    // Quarter-metre centres and roof heights, metre spans and a quarter-turn
    // bearing in 256 steps. World depth and height use the same scale.
    pub(super) fn bank(&mut self, side: f32) {
        let sea = 0.82;
        let scale = 0.0076;
        self.exterior(
            [
                [side * 31., 35., -68.],
                [side * 31., 35., 68.],
                [side * 31., -8., 68.],
                [side * 31., -8., -68.],
            ],
            [0., 0., 1000., 118.],
            [-side, 0., 0.],
        );
        self.exterior(
            [
                [side * 31., sea, 62.],
                [side * 31., sea, -62.],
                [side * 1.79, sea, -3.6],
                [side * 1.79, sea, 3.6],
            ],
            [0., 330., 1000., 500.],
            [0., 1., 0.],
        );
        for (id, row) in include_bytes!("../../assets/skyline.bin")
            .chunks_exact(9)
            .enumerate()
        {
            let metres = |i: usize| i16::from_le_bytes([row[i], row[i + 1]]) as f32 * 0.25;
            let x = metres(0);
            if x * side <= 0. {
                continue;
            }
            let z = metres(2);
            let h = metres(4);
            let (a, b) = (f32::from(row[8]) * PI / 512.).sin_cos();
            let width = f32::from(row[6]);
            let depth = f32::from(row[7]);
            let mut tier = |start: f32, end: f32, w: f32, d: f32, taper: f32| {
                let corner = |u: f32, v: f32, y: f32, s: f32| {
                    [
                        (x + (b * u * w - a * v * d) * s) * scale,
                        sea + y * scale,
                        0.53 + (z + (a * u * w + b * v * d) * s) * scale,
                    ]
                };
                let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];
                let top = corners.map(|(u, v)| corner(u, v, end, taper));
                let base = corners.map(|(u, v)| corner(u, v, start, 1.));
                let mut quad = |points: [V; 4], n: V, uv: [[f32; 2]; 4]| {
                    let first = self.count() as u16;
                    let finish = 0xff0000 | (((id as u32 * 73) % 251) << 8) | (id as u32 % 239);
                    for (p, q) in points.into_iter().zip(uv) {
                        self.point(p, n, q, 53., finish);
                    }
                    for j in [0, 1, 2, 0, 2, 3] {
                        self.indices.extend_from_slice(&(first + j).to_le_bytes());
                    }
                };
                for j in 0..4 {
                    let k = (j + 1) % 4;
                    let n = [[a, 0., -b], [b, 0., a], [-a, 0., b], [-b, 0., -a]][j];
                    let span = if j % 2 == 0 { w } else { d };
                    quad(
                        [base[j], base[k], top[k], top[j]],
                        n,
                        [[0., start], [span, start], [span, end], [0., end]],
                    );
                }
                quad(top, [0., 1., 0.], [[0., 0.], [w, 0.], [w, d], [0., d]]);
            };
            // Taper the tallest tower at the battery and model the stepped
            // crowns and masts separately from the illuminated curtain walls.
            if side < 0. && h > 420. {
                tier(0., h, width, depth, 0.64);
                tier(h, h + 12., 26., 26., 0.85);
                tier(h + 12., 541., 3., 3., 0.28);
            } else if h > 175. {
                tier(0., h * 0.74, width, depth, 1.);
                tier(h * 0.74, h * 0.94, width * 0.78, depth * 0.78, 1.);
                tier(h * 0.94, h, width * 0.52, depth * 0.52, 0.8);
                if h > 355. {
                    tier(h, h + 57., 4., 4., 0.26);
                }
            } else {
                tier(0., h, width, depth, 1.);
            }
        }
    }
}
