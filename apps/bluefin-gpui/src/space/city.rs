//! Waterfront elevations. All chart boundaries refer to the original waterfront.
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
    pub(super) fn bank(&mut self, side: f32) {
        let z = |u: f32, d: f32| {
            if side < 0. {
                0.13 + (495. - u) * 0.00236 * d
            } else {
                0.13 + (u - 323.) * 0.00275 * d
            }
        };
        let y = |v: f32, d: f32| 1.278 + (252. - v) * 0.00246 * d;
        let front = |s: &mut Mesh, d: f32, l: f32, t: f32, r: f32, b: f32, chart: Chart| {
            s.exterior(
                [
                    [side * d, y(t, d), z(l, d)],
                    [side * d, y(t, d), z(r, d)],
                    [side * d, y(b, d), z(r, d)],
                    [side * d, y(b, d), z(l, d)],
                ],
                chart,
                [-side, 0., 0.],
            );
        };
        front(self, 12.5, -160., -70., 1160., 356., [0., 0., 1000., 118.]);
        front(
            self,
            11.55,
            -100.,
            262.,
            1100.,
            397.,
            [0., 277., 1000., 340.],
        );
        // Individual tower limits, parapet heights and setbacks, in image order.
        // The lit faces, side returns, roof caps and antennae are depth tested.
        for (l, t, r, d) in [
            (7., 232., 39., 9.8),
            (46., 206., 78., 8.7),
            (78., 173., 108., 8.2),
            (124., 226., 157., 9.4),
            (156., 205., 175., 10.6),
            (185., 237., 221., 8.6),
            (234., 163., 263., 7.4),
            (271., 274., 294., 9.1),
            (306., 176., 347., 8.5),
            (351., 255., 373., 10.4),
            (379., 158., 417., 7.8),
            (432., 217., 457., 9.2),
            (466., 278., 492., 9.6),
            (490., 220., 513., 10.3),
            (522., 238., 549., 8.2),
            (569., 209., 585., 9.4),
            (616., 211., 655., 8.7),
            (688., 190., 718., 7.5),
            (721., 235., 736., 9.4),
            (740., 243., 758., 8.7),
            (765., 202., 793., 8.3),
            (820., 242., 849., 9.4),
            (848., 190., 885., 8.1),
            (909., 247., 934., 9.2),
            (949., 217., 975., 8.6),
            (980., 255., 999., 10.5),
        ] {
            front(self, d, l, t, r, 332., [l, t, r, 332.]);
            let back = d + (r - l) * 0.002 * d;
            let (h, b) = (y(t, d), y(332., d));
            for (u, k) in [(l, 1.), (r, -1.)] {
                let p = z(u, d);
                self.exterior(
                    [
                        [side * d, h, p],
                        [side * back, h, p],
                        [side * back, b, p],
                        [side * d, b, p],
                    ],
                    [u, t, u + 6. * k, 332.],
                    [0., 0., -side * k],
                );
            }
            self.exterior(
                [
                    [side * back, h, z(l, d)],
                    [side * back, h, z(r, d)],
                    [side * d, h, z(r, d)],
                    [side * d, h, z(l, d)],
                ],
                [l, t, r, t + 2.],
                [0., 1., 0.],
            );
            if l == 234. || l == 688. {
                let mid = (l + r) * 0.5;
                front(
                    self,
                    d,
                    mid - 7.,
                    t - 10.,
                    mid + 7.,
                    t,
                    [mid - 7., t - 10., mid + 7., t],
                );
                front(
                    self,
                    d,
                    mid - 1.,
                    119.,
                    mid + 1.,
                    t - 9.,
                    [mid - 1., 119., mid + 1., t - 9.],
                );
            }
        }
        // A horizontal reflecting surface meets the bank below the towers.
        self.exterior(
            [
                [side * 10., -0.08, 12.],
                [side * 10., -0.08, -12.],
                [side * 1.8, -0.08, -2.16],
                [side * 1.8, -0.08, 2.16],
            ],
            [0., 330., 1000., 500.],
            [0., 1., 0.],
        );
    }
}
