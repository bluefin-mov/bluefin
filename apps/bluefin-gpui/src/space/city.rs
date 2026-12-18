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
        // Slender thermally broken mullions run all the way between the
        // slab edges. The shorter east return leaves the moon print intact.
        for (x, left, right, panes) in [(-1.755, -1.786, 1.236, 5), (1.755, 0.312, 1.236, 2)] {
            for i in 0..=panes {
                let z = left + (right - left) * i as f32 / panes as f32;
                self.joinery([x, 1.23, z], [0.058, 1.61, 0.028], oak, edge, edge, 220);
            }
            for y in [0.437, 2.023] {
                self.joinery(
                    [x, y, (left + right) * 0.5],
                    [0.067, 0.024, right - left],
                    edge,
                    edge,
                    oak,
                    220,
                );
            }
        }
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

        // The normal slot stores an equatorial J2000 unit vector. Draw
        // one tiny billboard per star, without a full-screen star lookup.
        // The vertices coincide outside the scenery during light baking.
        for row in include_bytes!("../../assets/bright-stars.bin").chunks_exact(6) {
            let ra = u16::from_le_bytes([row[0], row[1]]) as f32 * TAU / 65536.;
            let dec = i16::from_le_bytes([row[2], row[3]]) as f32 * (PI / 2.) / 32767.;
            let (s, c) = ra.sin_cos();
            let (y, r) = dec.sin_cos();
            let base = self.count() as u16;
            let colour = (row[4] as u32) << 8 | (row[5] as i8 as i32 + 128) as u32;
            for uv in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
                self.point([31., 34., 62.], [c * r, s * r, y], uv, 57., colour);
            }
            for i in [0, 1, 2, 0, 2, 3] {
                self.indices.extend_from_slice(&(base + i).to_le_bytes());
            }
        }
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
                [side * 31., 260., -280.],
                [side * 31., 260., 280.],
                [side * 31., -110., 280.],
                [side * 31., -110., -280.],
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
        // Trace the near edge of the two groups of footprints. The top
        // of the quay and the reflected lamps share a metre-based chart.
        let bank = if side < 0. {
            [
                1290., 1100., 920., 829., 853., 886., 905., 952., 967., 990., 1080., 1150., 1310.,
                1350., 1450.,
            ]
        } else {
            [
                1500., 1280., 1100., 986., 1000., 994., 999., 1020., 1210., 1270., 1350., 1400.,
                1435., 1560., 1720.,
            ]
        };
        for (j, span) in bank.windows(2).enumerate() {
            let first = self.count() as u16;
            for (i, y) in [(0, 0.), (1, 0.), (1, 5.), (0, 5.)] {
                let z = (j + i) as f32 * 200. - 1400.;
                self.point(
                    [side * span[i] * scale, sea + y * scale, 0.53 + z * scale],
                    [-side, 0., 0.],
                    [z, y],
                    53.,
                    0xcc0000,
                );
            }
            for offset in [0, 1, 2, 0, 2, 3] {
                self.indices
                    .extend_from_slice(&(first + offset).to_le_bytes());
            }
        }
        // Indexed LoD2 roof sections for the principal waterfront towers.
        // Skip planes facing away from the entire walkable room, including
        // both ends of the wider loft window. No per-frame occlusion pass.
        let mut roofs = &include_bytes!("../../assets/rooflines.bin")[..];
        for (id, row) in include_bytes!("../../assets/skyline.bin")
            .chunks_exact(9)
            .enumerate()
        {
            let metres = |i: usize| i16::from_le_bytes([row[i], row[i + 1]]) as f32 * 0.25;
            let x = metres(0);
            let finish = 0xff0000 | (((id as u32 * 73) % 251) << 8) | (id as u32 % 239);
            if roofs.len() >= 3 && u16::from_le_bytes([roofs[0], roofs[1]]) as usize == id {
                let parts = roofs[2];
                roofs = &roofs[3..];
                let mut bottom = 0.;
                let mut last = 0.;
                for _ in 0..parts {
                    let height = u16::from_le_bytes([roofs[0], roofs[1]]) as f32 * 0.5;
                    if height != last {
                        bottom = last;
                        last = height;
                    }
                    let count = roofs[2] as usize;
                    let (contour, rest) = roofs[3..].split_at(count * 4);
                    let (indices, rest) = rest.split_at((count - 2) * 3);
                    roofs = rest;
                    if x * side <= 0. {
                        continue;
                    }
                    let point = |i: usize, y: f32| {
                        let metres = |j: usize| {
                            i16::from_le_bytes([contour[j], contour[j + 1]]) as f32 * 0.5
                        };
                        [
                            metres(i * 4) * scale,
                            sea + y * scale,
                            0.53 + metres(i * 4 + 2) * scale,
                        ]
                    };
                    let first = self.count() as u16;
                    for i in 0..count {
                        let p = point(i, height);
                        self.point(p, [0., 1., 0.], [p[0] / scale, p[2] / scale], 53., finish);
                    }
                    for &i in indices {
                        self.indices
                            .extend_from_slice(&(first + i as u16).to_le_bytes());
                    }
                    for i in 0..count {
                        let j = (i + 1) % count;
                        let a = point(i, bottom);
                        let b = point(j, bottom);
                        let n = unit([b[2] - a[2], 0., a[0] - b[0]]);
                        if a[0] * n[0] + a[2] * n[2] > 4.2 {
                            continue;
                        }
                        let first = self.count() as u16;
                        let span = (b[2] - a[2]).hypot(b[0] - a[0]) / scale;
                        for (p, q) in [
                            (a, [0., bottom]),
                            (b, [span, bottom]),
                            (point(j, height), [span, height]),
                            (point(i, height), [0., height]),
                        ] {
                            self.point(p, n, q, 53., finish);
                        }
                        for k in [0, 1, 2, 0, 2, 3] {
                            self.indices.extend_from_slice(&(first + k).to_le_bytes());
                        }
                    }
                }
                continue;
            }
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
                // One World Trade Center rises from a square plinth to a
                // square parapet turned 45 degrees, with eight glass faces.
                let faceted = side < 0. && h > 420. && end == h;
                let top = if faceted {
                    [(0., -0.5), (0.5, 0.), (0., 0.5), (-0.5, 0.)]
                        .map(|(u, v)| corner(u, v, end, 1.))
                } else {
                    corners.map(|(u, v)| corner(u, v, end, taper))
                };
                let base = corners.map(|(u, v)| corner(u, v, start, 1.));
                let mut quad = |points: [V; 4], n: V, uv: [[f32; 2]; 4]| {
                    if n[1] == 0.
                        && !faceted
                        && points.iter().all(|p| p[0] * n[0] + p[2] * n[2] > 4.2)
                    {
                        return;
                    }
                    let first = self.count() as u16;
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
                    if faceted {
                        let m = [[a, 0., -b], [b, 0., a], [-a, 0., b], [-b, 0., -a]][k];
                        let slope = unit([n[0] + m[0], span * 0.5 / (end - start), n[2] + m[2]]);
                        let tip = [span * 0.5, end];
                        quad(
                            [base[j], base[k], top[j], top[j]],
                            n,
                            [[0., start], [span, start], tip, tip],
                        );
                        let edge = span * std::f32::consts::FRAC_1_SQRT_2;
                        let foot = [edge * 0.5, start];
                        quad(
                            [base[k], base[k], top[k], top[j]],
                            slope,
                            [foot, foot, [edge, end], [0., end]],
                        );
                        continue;
                    }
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
                tier(0., 57., width, depth, 1.);
                tier(57., h, width, depth, 1.);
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
                if x.abs() < 1475. && h > 31.25 && width.min(depth) > 16. {
                    // Mechanical floors and lift over-runs only on the
                    // nearer roofs. Keep the scene in 16-bit indices.
                    let plant = 3.1 + (id % 5) as f32;
                    tier(h, h + plant, width * 0.38, depth * 0.34, 1.);
                    if id % 5 == 0 {
                        tier(h + plant, h + plant + 7., 2.2, 2.2, 0.58);
                    }
                }
            }
        }
    }
}
