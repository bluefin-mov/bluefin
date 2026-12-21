//! New York waterfront elevations and room windows.
//! Local azimuthal equidistant projection at 40.69430 N, 74.03710 W.
//! -X faces bearing 36.5°, +Z faces 306.5°. The same rotation is applied
//! to the sky. All landmarks share a metric origin beneath the seat.
use super::*;
#[path = "fleet.rs"]
mod fleet;

impl Mesh {
    fn exterior(&mut self, corners: [V; 4], [a, b, c, d]: Chart, n: V) {
        let base = self.count() as u32;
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
        // slab edges. The shorter southwest return leaves the moon print intact.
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
        for row in include_bytes!("../../assets/bright-stars.bin").chunks_exact(10) {
            let ra = u16::from_le_bytes([row[0], row[1]]) as f32 * TAU / 65536.;
            let dec = i16::from_le_bytes([row[2], row[3]]) as f32 * (PI / 2.) / 32767.;
            let (s, c) = ra.sin_cos();
            let (y, r) = dec.sin_cos();
            // Hipparcos mu_alpha* already includes cos(dec). Store the
            // equatorial tangent velocity per millennium on the coincident
            // vertices, keeping them outside the room during light baking.
            let motion = |i| i16::from_le_bytes([row[i], row[i + 1]]) as f32 * (PI / 648000.);
            let (ra_rate, dec_rate) = (motion(6), motion(8));
            let drift = [
                31. - s * ra_rate - c * y * dec_rate,
                34. + c * ra_rate - s * y * dec_rate,
                62. + r * dec_rate,
            ];
            let base = self.count() as u16;
            let colour = (row[4] as u32) << 8 | (row[5] as i8 as i32 + 128) as u32;
            for uv in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
                self.point(drift, [c * r, s * r, y], uv, 57., colour);
            }
            for i in [0, 1, 2, 0, 2, 3] {
                self.indices.extend_from_slice(&(base + i).to_le_bytes());
            }
        }
    }
    // The harbour has its own outdoor lighting. Append it after the indoor
    // bake so additional buildings never consume receiver slots or require
    // a new lightmap. Both banks use the existing wide-index draw path.
    pub(in super::super) fn waterfront(&mut self, id: usize, pack: Option<&[u8]>) -> Option<()> {
        // The static loader verifies the release digest before decompression.
        // A portable player carries the same source bytes inside the module.
        let decoded;
        let [land, statue, roofs, facades, lights] = if let Some(data) = pack {
            decoded = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, 524288).ok()?;
            let mut bytes = decoded.strip_prefix(b"NYH1")?;
            let mut read = || {
                let n = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
                let (value, rest) = bytes.get(4..)?.split_at_checked(n)?;
                bytes = rest;
                Some(value)
            };
            let sections = [read()?, read()?, read()?, read()?, read()?];
            if !bytes.is_empty() {
                return None;
            }
            sections
        } else {
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            return None;
            #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
            [
                &include_bytes!("../../assets/harbor.bin")[..],
                &include_bytes!("../../assets/liberty.bin")[..],
                &include_bytes!("../../assets/rooflines.bin")[..],
                &include_bytes!("../../assets/facades.bin")[..],
                &include_bytes!("../../assets/obstacles.bin")[..],
            ]
        };
        if lights.len() % 8 != 0
            || facades.len() != include_bytes!("../../assets/skyline.bin").len() / 10 * 18
        {
            return None;
        }
        if id == 5 {
            self.harbor(land)?;
            self.liberty(statue)?;
            self.bank(-1., roofs, facades, 1.78)?;
            self.beacons(lights);
            self.fleet();
        }
        // The loft has deeper side walls than the apartment. The
        // compressed waterfront tracks the eye, so keep its first row
        // beyond even the furthest seat-to-window distance.
        self.bank(1., roofs, facades, if id == 2 { 6.25 } else { 1.78 })?;
        if id == 2 {
            self.loft_block();
        }
        Some(())
    }
    // View-dependent detail set from NYC Open Data building footprints.
    // Quarter-metre centres and roof heights, metre spans and a quarter-turn
    // bearing in 256 steps, then a facade and crown profile. World depth and height use the same scale.
    fn bank(&mut self, side: f32, mut roofs: &[u8], facades: &[u8], setback: f32) -> Option<()> {
        let sea = SEA;
        let scale = SCALE;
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
        self.river(side, setback);
        // Indexed LoD2 roof sections for the principal waterfront towers.
        // Skip planes facing away from the entire walkable room, including
        // both ends of the wider loft window. No per-frame occlusion pass.
        for (id, row) in include_bytes!("../../assets/skyline.bin")
            .chunks_exact(10)
            .enumerate()
        {
            let metres = |i: usize| i16::from_le_bytes([row[i], row[i + 1]]) as f32 * 0.25;
            let x = metres(0);
            // Seed floor lighting from position, independent of draw order.
            let profile = row[9];
            let seed = row[0].wrapping_mul(73).wrapping_add(row[2]);
            let start = self.count();
            let surface = &facades[id * 18..][..18];
            let finish = 0xf00000
                | (u32::from(surface[1]) << 16)
                | (u32::from(surface[0]) << 8)
                | u32::from(seed);
            if roofs.len() >= 3 && u16::from_le_bytes([roofs[0], roofs[1]]) as usize == id {
                let parts = roofs[2];
                roofs = &roofs[3..];
                let mut bottom = 0.;
                let mut last = 0.;
                for _ in 0..parts {
                    if roofs.len() < 3 {
                        return None;
                    }
                    let height = u16::from_le_bytes([roofs[0], roofs[1]]) as f32 * 0.5;
                    if height != last {
                        bottom = last;
                        last = height;
                    }
                    let count = roofs[2] as usize;
                    if count < 3 {
                        return None;
                    }
                    let (contour, rest) = roofs[3..].split_at_checked(count * 4)?;
                    let (indices, rest) = rest.split_at_checked((count - 2) * 3)?;
                    if indices.iter().any(|&i| usize::from(i) >= count) {
                        return None;
                    }
                    roofs = rest;
                    // Replace the flat survey steps inside the domed and
                    // pyramidal roofs with the sloped surfaces below.
                    if x * side <= 0.
                        || (profile == 8 && height > 180.5)
                        || (profile == 9 && height > 205.)
                        || (profile == 12 && height > 247.5)
                    {
                        continue;
                    }
                    let point = |i: usize, y: f32| {
                        let metres = |j: usize| {
                            i16::from_le_bytes([contour[j], contour[j + 1]]) as f32 * 0.5
                        };
                        [
                            metres(i * 4) * scale,
                            sea + y * scale,
                            ORIGIN_Z + metres(i * 4 + 2) * scale,
                        ]
                    };
                    // The eye stays near 60 metres above the water. The
                    // top of a higher roof is hidden from the entire room.
                    if height <= ROOF_LIMIT {
                        let first = self.count() as u32;
                        for i in 0..count {
                            let p = point(i, height);
                            self.point(p, [0., 1., 0.], [p[0] / scale, p[2] / scale], 53., finish);
                        }
                        for &i in indices {
                            self.indices
                                .extend_from_slice(&(first + i as u32).to_le_bytes());
                        }
                    }
                    for i in 0..count {
                        let j = (i + 1) % count;
                        let a = point(i, bottom);
                        let b = point(j, bottom);
                        let n = unit([b[2] - a[2], 0., a[0] - b[0]]);
                        if hidden(a, n) {
                            continue;
                        }
                        let first = self.count() as u32;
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
                if x * side > 0. {
                    // Centres are those of the uppermost survey contours.
                    // Retain the base and lower setbacks of each complex.
                    match profile {
                        8 => self.lantern(
                            [-2717., -271.],
                            finish,
                            10,
                            &[
                                (180.5, 22.),
                                (189., 20.),
                                (196., 14.),
                                (198.5, 8.),
                                (199., 0.),
                            ],
                        ),
                        9 => self.lantern([-2837., -235.], finish, 4, &[(205., 32.), (225.5, 1.)]),
                        12 => self.lantern(
                            [-2624.5, -1015.],
                            finish,
                            4,
                            &[(247.5, 14.), (270., 4.), (272., 1.7), (282.5, 0.3)],
                        ),
                        13 => self.lantern(
                            [-2564., -1196.],
                            finish,
                            8,
                            &[
                                (238., 12.),
                                (249., 9.),
                                (256., 5.),
                                (262., 2.1),
                                (290., 0.5),
                            ],
                        ),
                        _ => (),
                    }
                }
                self.skyline_exposure(start, metres(4), surface);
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
                        ORIGIN_Z + (z + (a * u * w + b * v * d) * s) * scale,
                    ]
                };
                let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];
                // One World Trade Center rises from a square plinth to a
                // square parapet turned 45 degrees, with eight glass faces.
                let faceted = profile == 1 && end == h;
                let top = if faceted {
                    [(0., -0.5), (0.5, 0.), (0., 0.5), (-0.5, 0.)]
                        .map(|(u, v)| corner(u, v, end, 1.))
                } else {
                    corners.map(|(u, v)| corner(u, v, end, taper))
                };
                let base = corners.map(|(u, v)| corner(u, v, start, 1.));
                let mut quad = |points: [V; 4], n: V, uv: [[f32; 2]; 4]| {
                    if n[1] == 0. && !faceted && points.iter().all(|&p| hidden(p, n)) {
                        return;
                    }
                    let first = self.count() as u32;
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
                if end <= ROOF_LIMIT {
                    quad(top, [0., 1., 0.], [[0., 0.], [w, 0.], [w, d], [0., d]]);
                }
            };
            // Taper the tallest tower at the battery and model the stepped
            // crowns and masts separately from the illuminated curtain walls.
            if profile == 1 {
                tier(0., 57., width, depth, 1.);
                tier(57., h, width, depth, 1.);
                self.lantern(
                    [x, z],
                    finish,
                    8,
                    &[
                        (h, 17.),
                        (439., 17.),
                        (442., 4.),
                        (449., 2.3),
                        (532., 1.35),
                        (541.3, 0.6),
                    ],
                );
            } else if profile == 2 {
                tier(0., 43., width, depth, 1.);
                tier(43., 242., 62., 49., 1.);
                tier(242., h, 52., 45., 1.);
            } else if profile == 3 {
                tier(0., 187., width, depth, 1.);
                tier(187., h, 60., 51., 1.);
            } else if profile == 5 {
                self.lantern([x, z], finish, 16, &[(0., 20.), (h - 8., 20.), (h, 18.)]);
            } else if profile == 6 {
                tier(0., h, width, depth, 1.);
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
                    // nearer roofs.
                    let plant = 3.1 + (id % 5) as f32;
                    tier(h, h + plant, width * 0.38, depth * 0.34, 1.);
                    if id % 5 == 0 {
                        tier(h + plant, h + plant + 7., 2.2, 2.2, 0.58);
                    }
                }
            }
            self.skyline_exposure(start, h, surface);
        }
        roofs.is_empty().then_some(())
    }
}

// Water level, public shoreline data and ferry wake coordinates share
// the same metre scale as the buildings, even when looking down.
const ORIGIN_Z: f32 = 0.13;
const SCALE: f32 = 0.0076;
const SEA: f32 = 0.82;
const ROOF_LIMIT: f32 = 66.;

// The shader scales indoor movement into harbour units. Allow six
// metres around the seat, including the walkable floor and both eyes.
fn hidden(p: V, n: V) -> bool {
    p[0] * n[0] + (p[2] - ORIGIN_Z) * n[2] > 6. * SCALE
}
impl Mesh {
    // Rings in metres, with outward sloping normals. A distant camera
    // sees only the front half of vertical drums, but both slopes of a cap.
    fn lantern(&mut self, [x, z]: [f32; 2], finish: u32, sides: usize, rings: &[(f32, f32)]) {
        let step = TAU / sides as f32;
        for layer in rings.windows(2) {
            let (low, r0) = layer[0];
            let (high, r1) = layer[1];
            let slope = (r0 - r1) * (0.5 * step).cos() / (high - low);
            for j in 0..sides {
                let a = (j as f32 - 0.5) * step - 0.13;
                let (s, c) = (a + step * 0.5).sin_cos();
                let normal = unit([c, slope, s]);
                let point = |t: f32, y: f32, r: f32| {
                    [
                        (x + r * t.cos()) * SCALE,
                        SEA + y * SCALE,
                        ORIGIN_Z + (z + r * t.sin()) * SCALE,
                    ]
                };
                let p = point(a, low, r0);
                if hidden(p, normal) {
                    continue;
                }
                let start = self.count() as u32;
                let u = j as f32 * r0 * step;
                let end = u + r0 * step;
                for (v, st) in [
                    (p, [u, low]),
                    (point(a + step, low, r0), [end, low]),
                    (point(a + step, high, r1), [end, high]),
                    (point(a, high, r1), [u, high]),
                ] {
                    self.point(v, normal, st, 53., finish);
                }
                for i in [0, 1, 2, 0, 2, 3] {
                    self.indices.extend_from_slice(&(start + i).to_le_bytes());
                }
            }
        }
    }
    fn harbor_quad(&mut self, corners: [V; 4], n: V, tag: f32, colour: u32, span: f32) {
        let first = self.count() as u32;
        for (p, st) in corners
            .into_iter()
            .zip([[0., 0.], [span, 0.], [span, 1.], [0., 1.]])
        {
            self.point(p, n, st, tag, colour);
        }
        for j in [0, 1, 2, 0, 2, 3] {
            self.indices.extend_from_slice(&(first + j).to_le_bytes());
        }
    }
    // The longer sightlines use metre coordinates for the ground,
    // bridge spans and distant towers. Heights are in decimetres.
    fn harbor(&mut self, bytes: &[u8]) -> Option<()> {
        if bytes.len() < 2 {
            return None;
        }
        let count = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
        let (vertices, indices) = bytes[2..].split_at_checked(count * 7)?;
        if indices.len() % 6 != 0 {
            return None;
        }
        let first = self.count() as u32;
        for v in vertices.chunks_exact(7) {
            let m = |i: usize| i16::from_le_bytes([v[i], v[i + 1]]) as f32;
            let height = m(2) * 0.1;
            let p = [m(0) * SCALE, SEA + height * SCALE, ORIGIN_Z + m(4) * SCALE];
            self.point(p, [0., 1., 0.], [height, v[6] as f32], 62., 0x505257);
        }
        self.triangles(first, count, indices)
    }
    fn triangles(&mut self, first: u32, count: usize, indices: &[u8]) -> Option<()> {
        for pair in indices.chunks_exact(2) {
            let index = u16::from_le_bytes([pair[0], pair[1]]);
            if usize::from(index) >= count {
                return None;
            }
            self.indices
                .extend_from_slice(&(first + u32::from(index)).to_le_bytes());
        }
        Some(())
    }
    // Indexed statue scan, Fort Wood, shoreline cap, apron, crowns and trunks.
    // Offsets in centimetres around the mapped centre of Fort Wood.
    fn liberty(&mut self, mut bytes: &[u8]) -> Option<()> {
        for (part, paint) in [0x599887, 0x967e64, 0x5e7435, 0xb59c80, 0x47652d, 0x563b25]
            .into_iter()
            .enumerate()
        {
            if bytes.len() < 4 {
                return None;
            }
            let count = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
            let faces = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
            let (points, next) = bytes[4..].split_at_checked(9 * count)?;
            let (indices, rest) = next.split_at_checked(6 * faces)?;
            bytes = rest;
            let first = self.count() as u32;
            for row in points.chunks_exact(9) {
                let offset = |i: usize| i16::from_le_bytes([row[i], row[i + 1]]) as f32 * 0.01;
                let normal = [6, 7, 8].map(|i| row[i] as i8 as f32 / 127.);
                let p = [
                    (825.593 + offset(0)) * SCALE,
                    SEA + offset(2) * SCALE,
                    ORIGIN_Z + (171.674 + offset(4)) * SCALE,
                ];
                self.point(p, normal, [offset(2), part as f32], 61., paint);
            }
            self.triangles(first, count, indices)?;
        }
        bytes.is_empty().then_some(())
    }
    // FAA obstacle position, AMSL elevation in decimetres, lighting
    // type and stable phase. Resolve the optical footprint in the shader.
    fn beacons(&mut self, bytes: &[u8]) {
        for row in bytes.chunks_exact(8) {
            let m = |i| i16::from_le_bytes([row[i], row[i + 1]]) as f32;
            let p = [
                m(0) * SCALE,
                SEA + m(4) * 0.1 * SCALE,
                ORIGIN_Z + m(2) * SCALE,
            ];
            let start = self.count() as u32;
            for uv in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
                self.point(
                    p,
                    [0., 1., 0.],
                    uv,
                    63.,
                    (u32::from(row[6]) << 8) | u32::from(row[7]),
                );
            }
            for j in [0, 1, 2, 0, 2, 3] {
                self.indices.extend_from_slice(&(start + j).to_le_bytes());
            }
        }
    }
    // Brick buildings opposite the steel corner window. These are
    // neighbouring loft blocks, separate from the surveyed harbour.
    // Keep the same facade units (metres), sky, time and occupancy shader.
    fn loft_block(&mut self) {
        self.exterior(
            [
                [-90., 100., -51.],
                [90., 100., -51.],
                [90., -90., -51.],
                [-90., -90., -51.],
            ],
            [0., 0., 1000., 118.],
            [0., 0., 1.],
        );
        for row in 0..2 {
            let mut x = -8.;
            for lot in 0..17 {
                let phase = (lot * 31 + row * 19) as f32;
                let width = 1.57 + 0.61 * (phase * 2.41).sin();
                let z = -7.51 - row as f32 * 4.81 + 0.57 * phase.cos();
                let roof = 1.61 + 1.24 * (phase * 1.63).cos() + row as f32 * 2.03;
                let finish = 0xf10000
                    | ((if row == 0 { 18 + 26 * 2 } else { 6 + 26 * 4 }) << 8)
                    | ((lot * 67 + row * 23) % 256);
                // Each setback has its own return and roof, avoiding
                // silhouettes painted into a flat background.
                for (l, r, lo, hi, front, depth) in [
                    (x, x + width, -5., roof, z, 1.6),
                    (
                        x + 0.08,
                        x + width - 0.08,
                        roof,
                        roof + 0.08,
                        z - 0.07,
                        1.49,
                    ),
                    (
                        x + width * 0.24,
                        x + width * 0.61,
                        roof + 0.08,
                        roof + 0.46,
                        z - 0.36,
                        0.67,
                    ),
                ] {
                    let start = self.count();
                    let origin = [l, lo, front];
                    for (a, b, c, n) in [
                        (origin, [r - l, 0., 0.], [0., hi - lo, 0.], [0., 0., 1.]),
                        (origin, [0., 0., -depth], [0., hi - lo, 0.], [-1., 0., 0.]),
                        (
                            [r, lo, front],
                            [0., 0., -depth],
                            [0., hi - lo, 0.],
                            [1., 0., 0.],
                        ),
                        (
                            [l, hi, front],
                            [r - l, 0., 0.],
                            [0., 0., -depth],
                            [0., 1., 0.],
                        ),
                    ] {
                        let base = self.count() as u32;
                        for (u, v) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
                            self.point(
                                at(a, at(scale(b, u), scale(c, v))),
                                n,
                                [u * (b[0] - b[2]) * 18., v * (c[1] - c[2]) * 18.],
                                53.,
                                finish,
                            );
                        }
                        for i in [0, 1, 2, 0, 2, 3] {
                            self.indices.extend_from_slice(&(base + i).to_le_bytes());
                        }
                    }
                    self.skyline_exposure(start, (hi - SEA) / SCALE, &[0; 18]);
                }
                x += width + 0.13;
            }
        }
    }

    fn river(&mut self, side: f32, setback: f32) {
        // A flared grid with a higher density near the windows. The long
        // swells displace its vertices; the shorter ripples perturb normals.
        let first = self.count() as u32;
        for j in 0..=16 {
            // Extend beyond the old 4 km cut-off, dropping towards the
            // geometric horizon instead of covering low distant islands.
            let x = match j {
                14 => 54.,
                15 => 93.,
                16 => 167.,
                _ => setback + (31. - setback) * (j as f32 / 13.).powi(2),
            };
            for i in 0..=18 {
                let z = (i as f32 - 9.) * 0.245 * x;
                self.point(
                    [
                        x * side,
                        SEA - (x * x + z * z - 31. * 31.).max(0.) / (12742000. * SCALE),
                        z + ORIGIN_Z,
                    ],
                    [0., 1., 0.],
                    [x, z],
                    53.,
                    0x770000,
                );
                if i > 0 && j > 0 {
                    let k = first + j * 19 + i;
                    for idx in [k - 20, k - 19, k, k - 20, k, k - 1] {
                        self.indices.extend_from_slice(&idx.to_le_bytes());
                    }
                }
            }
        }
        let mut line = &include_bytes!("../../assets/shoreline.bin")[..];
        let mut distance = 0.;
        while !line.is_empty() {
            let count = u16::from_le_bytes([line[0], line[1]]) as usize;
            let (points, rest) = line[2..].split_at(count * 4);
            line = rest;
            let point = |i: usize| {
                let q =
                    |j: usize| i16::from_le_bytes([points[j], points[j + 1]]) as f32 * SCALE * 0.25;
                [q(i * 4), SEA, ORIGIN_Z + q(i * 4 + 2)]
            };
            for i in 1..count {
                let a = point(i - 1);
                let b = point(i);
                if side * a[0] < 0. {
                    continue;
                }
                let len = (a[0] - b[0]).hypot(a[2] - b[2]) / SCALE;
                let lip = |[x, _, z]: V| [x, SEA + 4.3 * SCALE, z];
                let first = self.count() as u32;
                for (p, q) in [
                    (a, [distance, 0.]),
                    (b, [distance + len, 0.]),
                    (lip(b), [distance + len, 4.3]),
                    (lip(a), [distance, 4.3]),
                ] {
                    self.point(p, [-side, 0., 0.], q, 53., 0xcc0000);
                }
                for j in [0, 1, 2, 0, 2, 3] {
                    self.indices.extend_from_slice(&(first + j).to_le_bytes());
                }
                distance += len;
                let fill = |[x, _, z]: V| {
                    [
                        x + side * if side > 0. { 0.023 } else { 1.18 },
                        SEA + 0.029,
                        z,
                    ]
                };
                self.harbor_quad(
                    [lip(a), lip(b), fill(b), fill(a)],
                    [0., 1., 0.],
                    59.,
                    0x746c5c,
                    len,
                );
                if (side < 0. && len > 51. && a[2] > -11.)
                    || (side > 0. && a[0] < 6.12 && a[2] > 1.74)
                {
                    // A planted esplanade, leaving the marina entrances clear.
                    let k = [side * 0.038, 0., 0.];
                    let edge = at(lip(a), k);
                    let end = at(lip(b), k);
                    let h = [0., 0.069, 0.];
                    self.harbor_quad(
                        [edge, end, at(end, h), at(edge, h)],
                        [-side, 0., 0.],
                        59.,
                        0x284729,
                        len,
                    );
                }
            }
        }
    }
}
