//! Offline light-transfer proxies and the calibration used by the material shader.
use std::f32::consts::PI;
type V = [f32; 3];
pub const SEAT: V = [0., 1.278, 0.13];

#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy)]
enum Shape {
    Box,
    Oval,
    Drum,
}
#[cfg(not(target_family = "wasm"))]
struct Solid {
    center: V,
    inv: V,
    shape: Shape,
    reflectance: f32,
}
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Copy)]
struct Hit {
    t: f32,
    normal: V,
    reflectance: f32,
}
#[cfg(not(target_family = "wasm"))]
pub struct Room(Vec<Solid>);
#[cfg(not(target_family = "wasm"))]
fn scaled(a: V, b: V) -> V {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}
#[cfg(not(target_family = "wasm"))]
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[cfg(not(target_family = "wasm"))]
fn add(o: V, d: V, t: f32) -> V {
    [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t]
}
#[cfg(not(target_family = "wasm"))]
pub fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[cfg(not(target_family = "wasm"))]
pub fn unit(v: V) -> V {
    let q = 1. / dot(v, v).max(1e-16).sqrt();
    v.map(|s| s * q)
}
#[cfg(not(target_family = "wasm"))]
impl Room {
    pub fn new() -> Self {
        use Shape::*;
        let mut solids = Vec::new();
        let mut put = |shape, center, size: V, reflectance| {
            solids.push(Solid {
                shape,
                center,
                inv: size.map(|s| 2. / s),
                reflectance,
            })
        };
        // Plaster shell, recessed panel, console and the wool rug.
        put(Box, [0., 1.19, -1.81], [3.68, 1.7, 0.12], 0.43);
        put(Box, [0., 1.19, -1.72], [2.29, 1.6, 0.08], 0.49);
        put(Box, [0., 1.99, -0.21], [3.72, 0.084, 3.24], 0.65);
        put(Box, [0., 0.395, -0.21], [3.72, 0.09, 3.24], 0.21);
        put(Box, [0., 0.44, -0.47], [2.98, 0.026, 1.87], 0.35);
        put(Box, [0., 0.578, -1.548], [2.18, 0.189, 0.256], 0.085);
        put(Box, [0., 1.19, 1.22], [3.74, 1.7, 0.15], 0.3);
        for sign in [-1., 1.] {
            put(Box, [sign * 1.79, 1.19, -0.21], [0.12, 1.69, 3.26], 0.18);
            put(Box, [sign * 1.434, 1.19, -1.713], [0.58, 1.64, 0.104], 0.15);
            // Floorstanding speakers, plinth, drivers and tweeters.
            put(
                Box,
                [sign * 1.246, 0.94, -1.497],
                [0.231, 0.812, 0.298],
                0.064,
            );
            put(
                Box,
                [sign * 1.246, 0.493, -1.497],
                [0.28, 0.07, 0.34],
                0.094,
            );
            put(
                Oval,
                [sign * 1.246, 1.372, -1.42],
                [0.09, 0.085, 0.16],
                0.14,
            );
            for y in [0.735, 0.942, 1.106, 1.218] {
                let diameter = if y > 1.2 {
                    0.054
                } else if y > 1.1 {
                    0.115
                } else {
                    0.178
                };
                put(
                    Oval,
                    [sign * 1.246, y, -1.346],
                    [diameter, diameter, 0.024],
                    0.06,
                );
            }
            put(Box, [sign * 1.19, 0.607, 0.198], [0.87, 0.323, 1.64], 0.075);
            put(Oval, [sign * 1.54, 0.884, 0.22], [0.48, 0.59, 1.97], 0.095);
            for z in [-0.318, 0.22, 0.758] {
                put(Oval, [sign * 1.12, 0.76, z], [0.851, 0.23, 0.69], 0.14);
            }
        }
        // Sectional, side tables, lamp shades and framed moon print.
        put(Box, [0., 0.61, 0.85], [2.65, 0.35, 0.72], 0.09);
        for x in [-0.85, 0., 0.85] {
            put(Oval, [x, 0.77, 0.806], [1.04, 0.254, 0.8], 0.115);
            put(Oval, [x, 0.908, 1.024], [1.09, 0.504, 0.335], 0.105);
        }
        put(Box, [1.671, 1.32, -0.437], [0.088, 0.61, 0.62], 0.22);
        for x in [-1.433, 1.433] {
            put(Drum, [x, 0.773, -0.68], [0.409, 0.055, 0.39], 0.18);
            put(Drum, [x, 0.942, -0.68], [0.031, 0.284, 0.031], 0.27);
            put(Oval, [x, 1.082, -0.68], [0.26, 0.159, 0.26], 0.29);
        }
        // Elliptical marble slab, separate pedestal, books, vase, blooms
        // and cut glass. These occlude both primary and secondary rays.
        put(Drum, [0., 0.594, -0.776], [0.848, 0.241, 0.37], 0.085);
        put(Drum, [0., 0.707, -0.776], [0.992, 0.048, 0.406], 0.215);
        put(Box, [-0.286, 0.753, -0.717], [0.21, 0.044, 0.11], 0.36);
        put(Drum, [-0.094, 0.774, -0.767], [0.127, 0.09, 0.127], 0.34);
        for (x, y) in [(-0.17, 0.848), (-0.09, 0.883), (-0.024, 0.856)] {
            put(Oval, [x, y, -0.768], [0.131, 0.116, 0.131], 0.58);
        }
        put(Drum, [0.247, 0.787, -0.802], [0.098, 0.112, 0.098], 0.28);
        put(Drum, [0.247, 0.862, -0.802], [0.044, 0.052, 0.044], 0.27);
        put(Drum, [0.35, 0.766, -0.802], [0.067, 0.069, 0.067], 0.42);
        Self(solids)
    }
    fn hit(&self, o: V, d: V, limit: f32) -> Hit {
        let mut hit = Hit {
            t: limit,
            normal: [0.; 3],
            reflectance: 0.,
        };
        let inv = d.map(|v| if v.abs() < 1e-8 { 1e12 } else { v.recip() });
        for body in &self.0 {
            let a = scaled(sub(o, body.center), body.inv);
            let b = scaled(d, body.inv);
            let mut axis = 3;
            let t = match body.shape {
                Shape::Box => {
                    let mut near = 0.0001f32;
                    let mut far = hit.t;
                    for i in 0..3 {
                        let scale = inv[i] / body.inv[i];
                        let c = -a[i] * scale;
                        if c - scale.abs() > near {
                            near = c - scale.abs();
                            axis = i;
                        }
                        far = far.min(c + scale.abs());
                        if near >= far {
                            break;
                        }
                    }
                    if near >= far || axis == 3 {
                        continue;
                    }
                    near
                }
                shape => {
                    let cylinder = matches!(shape, Shape::Drum);
                    let mut x = a;
                    let mut v = b;
                    if cylinder {
                        x[1] = 0.;
                        v[1] = 0.;
                    }
                    let k = dot(v, v).max(1e-12);
                    let h = dot(x, v);
                    let delta = h * h - k * (dot(x, x) - 1.);
                    if delta < 0. {
                        continue;
                    }
                    let root = delta.sqrt();
                    let mut t = (-h - root) / k;
                    if cylinder {
                        let span = inv[1] / body.inv[1];
                        let near = -a[1] * span - span.abs();
                        let far = near + 2. * span.abs();
                        if t > far || (-h + root) / k < near {
                            continue;
                        }
                        if near > t {
                            axis = 1;
                            t = near;
                        } else {
                            axis = 4;
                        }
                    }
                    if t <= 0.0001 || t >= hit.t {
                        continue;
                    }
                    t
                }
            };
            let mut n = [0.; 3];
            if axis < 3 {
                n[axis] = -d[axis].signum();
            } else {
                let mut gradient = scaled(add(a, b, t), body.inv);
                if axis == 4 {
                    gradient[1] = 0.;
                }
                n = unit(gradient);
            }
            hit = Hit {
                t,
                normal: n,
                reflectance: body.reflectance,
            };
        }
        hit
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn visible(&self, o: V, d: V) -> bool {
        self.hit(o, d, 1.).t >= 1.
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn bounce(&self, o: V, d: V) -> (V, V, f32) {
        let h = self.hit(o, d, 6.);
        (add(o, d, h.t), h.normal, h.reflectance)
    }
    pub fn surface(&self, d: V) -> (V, V, f32) {
        let hit = self.hit(SEAT, d, 5.);
        (add(SEAT, d, hit.t), hit.normal, hit.reflectance)
    }
}
// Lens used by both the bake and the room. Straight lines through the
// television and loudspeakers, smooth wrap through the couch behind us.
pub fn project(yaw: f32, lat: f32) -> [f32; 2] {
    let edge = 0.75f32;
    let width = 0.238 * edge.tan();
    let u = if yaw.abs() < edge {
        0.238 * yaw.tan()
    } else {
        let w = (1. - (-1.6 * (yaw.abs() - edge)).exp()) / (1. - (-1.6 * (PI - edge)).exp());
        yaw.signum() * (width + (0.5 - width) * w)
    };
    let rect = 0.476 / yaw.cos().max(edge.cos());
    let slope = rect + (0.32 - rect) * ((yaw.abs() - edge) / 0.72).clamp(0., 1.);
    let h = if lat < 0. { 0.42 } else { 0.58 };
    let t = slope * lat.abs().min(1.57).tan();
    let range = h * 0.34;
    let knee = h - range;
    let v = if t < knee {
        t
    } else {
        h - range * (-(t - knee) / range).exp()
    };
    [0.5 + u, 0.42 + lat.signum() * v]
}

// Opaque flowers and the partially transmitting bottle interrupt the
// recessed light on the wall behind them. Rasterize their contours once
// into the spare material channel. Do not change the source RGB or infer
// transmission from brightness (dark leaves and the wall have similar RGB).
pub fn transmission(texels: &mut [u8]) {
    const WIDTH: usize = 1712;
    if texels.len() != WIDTH * 919 * 4 {
        return;
    }
    const BLOOMS: &[(i32, i32)] = &[
        (542, 317),
        (549, 310),
        (544, 305),
        (548, 296),
        (558, 289),
        (558, 283),
        (571, 276),
        (589, 273),
        (598, 270),
        (623, 274),
        (611, 278),
        (614, 295),
        (634, 294),
        (627, 274),
        (624, 261),
        (611, 263),
        (601, 256),
        (583, 258),
        (564, 268),
        (557, 280),
        (558, 272),
        (571, 260),
        (590, 254),
        (573, 244),
        (561, 245),
        (575, 241),
        (604, 253),
        (604, 239),
        (610, 228),
        (630, 216),
        (634, 226),
        (644, 237),
        (644, 249),
        (635, 259),
        (652, 258),
        (682, 266),
        (675, 250),
        (682, 241),
        (702, 245),
        (706, 229),
        (718, 224),
        (726, 231),
        (733, 220),
        (741, 216),
        (754, 219),
        (761, 212),
        (771, 210),
        (783, 220),
        (797, 217),
        (807, 225),
        (816, 222),
        (826, 231),
        (829, 247),
        (843, 246),
        (845, 258),
        (841, 269),
        (857, 266),
        (868, 270),
        (875, 277),
        (865, 289),
        (849, 299),
        (864, 301),
        (873, 288),
        (883, 282),
        (887, 294),
        (898, 286),
        (916, 284),
        (908, 298),
        (929, 299),
        (932, 306),
        (926, 309),
        (932, 318),
        (932, 332),
        (949, 330),
        (951, 342),
        (941, 355),
        (949, 358),
        (944, 363),
        (950, 368),
        (944, 373),
        (917, 374),
        (928, 387),
        (917, 385),
        (923, 398),
        (918, 400),
        (890, 375),
        (881, 360),
        (870, 393),
        (854, 373),
        (836, 362),
        (844, 379),
        (831, 397),
        (806, 405),
        (805, 432),
        (790, 409),
        (785, 395),
        (768, 395),
        (743, 389),
        (706, 393),
        (694, 423),
        (661, 461),
        (658, 431),
        (668, 406),
        (687, 391),
        (666, 382),
        (639, 396),
        (623, 388),
        (603, 420),
        (594, 406),
        (595, 387),
        (606, 375),
        (593, 369),
        (589, 350),
        (596, 337),
        (579, 327),
        (563, 345),
        (556, 375),
        (548, 357),
        (555, 340),
        (577, 327),
    ];
    // Console showing through the gap to the right of the ivory peony.
    const GAP: &[(i32, i32)] = &[
        (807, 326),
        (845, 316),
        (863, 306),
        (850, 338),
        (860, 348),
        (837, 358),
        (818, 350),
    ];
    const CRYSTAL: &[(i32, i32)] = &[
        (1146, 338),
        (1149, 313),
        (1163, 309),
        (1218, 312),
        (1216, 338),
        (1195, 343),
        (1195, 351),
        (1204, 355),
        (1196, 363),
        (1196, 373),
        (1236, 387),
        (1222, 494),
        (1100, 491),
        (1104, 386),
        (1155, 371),
        (1156, 361),
        (1150, 354),
        (1162, 351),
        (1161, 343),
    ];
    let mut intersections = Vec::with_capacity(20);
    for (polygon, value) in [(BLOOMS, 0u8), (GAP, 255), (CRYSTAL, 106)] {
        for y in 209..496 {
            intersections.clear();
            let mut prev = polygon[polygon.len() - 1];
            for &(x1, y1) in polygon {
                let (x0, y0) = prev;
                if (y0 > y) != (y1 > y) {
                    intersections.push(x0 + (y - y0) * (x1 - x0) / (y1 - y0));
                }
                prev = (x1, y1);
            }
            intersections.sort_unstable();
            for pair in intersections.chunks_exact(2) {
                for x in pair[0]..pair[1] {
                    texels[4 * (y as usize * WIDTH + x as usize) + 3] = value;
                }
            }
        }
    }
}
