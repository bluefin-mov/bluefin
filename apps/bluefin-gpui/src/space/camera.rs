//! One rectilinear lens and one rigid eye pose for the room, its reflections
//! and the native decoder plane. XR supplies its own per-eye poses.
use super::geometry::{cabinet_z, seat};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Receiver([f32; 2]),
    Television,
}

#[derive(Clone)]
pub struct Camera {
    cabinet: f32,
    pub eye: [f32; 3],
    pub view: [f32; 16],
    pub projection: [f32; 16],
}

impl Camera {
    pub fn new(
        room: usize,
        anchor: [f32; 3],
        [yaw, pitch]: [f32; 2],
        aspect: f32,
        zoom: f32,
        seated: bool,
        plane: [f32; 5],
    ) -> Self {
        // Choose the distance first. A short lens on tall or panoramic
        // windows used to magnify objects dramatically near both edges.
        let long = aspect.max(1.);
        let cabinet = cabinet_z(room);
        // Show the flanking slats and cove in the apartment's resting view.
        let mut focal = match room {
            5 => 1.11,
            // Pull back just enough on a wide display to keep the
            // entire frame and its space below the crown in the shot.
            0 if aspect > 1. => 1.22_f32.min((1.67 / aspect).max(1.005)),
            0 => 1.30,
            _ => 1.22,
        } * long;
        if room == 4 && aspect > 1. {
            focal = 1.068 * long;
        }
        let mut origin = anchor;
        if seated {
            let [x, _, z, width, _] = plane;
            let span = match room {
                4 => 4.55,
                5 => 1.71,
                _ => (width + 2. * x.abs() + 0.12).max(1.43),
            };
            let reach = [2.16, 1.36, 1.36, 1.36, 3.23, 0.566][room];
            let rest = [2.10, 1.23, 1.23, 1.23, 1.79, 0.53][room];
            let setback = (span * focal / (1.84 * aspect) - (seat(room)[2] - cabinet - z))
                .clamp(rest - seat(room)[2], reach - seat(room)[2]);
            origin[2] += setback;
            // The auditorium has a raked central aisle.
            if room == 4 {
                // Clear the headrests even at the back of the rake on a tall phone.
                origin[1] += 0.222 * setback;
                // Keep the aperture and its borders inside panoramic windows.
                focal = focal.min(1.78 * (origin[2] - cabinet - z) / (plane[4] + 0.16));
            }
            let fit = 1.88 * (origin[2] - cabinet - z) * aspect / span;
            focal = focal.min(if room == 4 { fit } else { fit.max(1.07 * long) });
            if room == 5 && width > 0. {
                // Stay at the seat's normal field of view. Only widen it
                // when the panel would otherwise clip on an extreme aspect.
                let limit = 1.8 * (origin[2] - cabinet - z) * aspect.min(16. / 9.) / width;
                focal = focal.min(limit);
            }
        }
        let f = if zoom < 1. {
            // Keep some zoom-out travel without ever reaching fisheye angles.
            focal + ((1.04 * long).min(focal) - focal) * ((1. - zoom) / 0.58).clamp(0., 1.)
        } else {
            focal * zoom
        };
        let (a, b) = yaw.sin_cos();
        let (c, d) = pitch.sin_cos();
        let view = [
            b,
            c * a,
            -d * a,
            0.,
            0.,
            d,
            c,
            0.,
            a,
            -c * b,
            d * b,
            0.,
            0.,
            0.,
            0.,
            1.,
        ];
        // Eyes move about the neck, slightly forward of and above its pivot.
        // Level horizon with no synthetic roll. The neutral pose is exact.
        let forward = 0.094;
        let rise = 0.076;
        let radius = forward * d + rise * c;
        let eye = [
            origin[0] + a * radius,
            origin[1] + rise * (d - 1.) - forward * c,
            origin[2] + (forward - b * radius),
        ];
        let projection = [
            f / aspect,
            0.,
            0.,
            0.,
            0.,
            f,
            0.,
            0.,
            0.,
            0.,
            -1.001,
            -1.,
            0.,
            0.,
            -0.06003,
            0.,
        ];
        Self {
            eye,
            view,
            projection,
            cabinet,
        }
    }

    // A second stationary seat in the same coordinate space. Limit the
    // field of view on wide windows and move back on narrow ones.
    pub fn at_receiver(
        room: usize,
        look: [f32; 2],
        aspect: f32,
        zoom: f32,
        plane: [f32; 5],
    ) -> Option<Self> {
        let receiver = super::geometry::Receiver::for_room(room)?;
        let [x, y, z, w, _] = receiver.face;
        let distance = match room {
            5 => 0.74,
            0 => 1.52,
            1 => 1.44,
            _ => 1.03,
        };
        let rise = match room {
            0 => 0.31,
            1 => 0.235,
            5 => 0.09,
            _ => 0.277,
        };
        // Reserve headroom for the moon print above the low receiver.
        // Keep the knobs in reach even with portrait browser insets.
        let pitch = if room == 5 && aspect < 1. {
            -0.047
        } else {
            f32::atan(rise / distance)
        };
        let (sn, cs) = receiver.angle.sin_cos();
        // Recenter the neck pivot on the actual furniture. The Parlor
        // has two adjacent instruments and a single listening position.
        let target_x = if room == 1 { 0. } else { x };
        let radius = 0.094 * pitch.cos() + 0.076 * pitch.sin();
        let origin = [
            target_x + sn * (distance + radius),
            y + rise
                + if receiver.deck {
                    0.073
                } else if matches!(room, 2 | 3) {
                    0.088
                } else {
                    0.023
                },
            z + cs * (distance + radius) - 0.094,
        ];
        let mut camera = Self::new(
            room,
            origin,
            [
                look[0] - receiver.angle,
                (look[1] + pitch).clamp(-1.44, 1.44),
            ],
            aspect,
            zoom,
            false,
            plane,
        );
        // Frame both speakers in landscape. Leave room to pan on a phone
        // without making the receiver and its controls too small to use.
        let span = if room == 1 {
            1.36
        } else if room == 5 {
            if aspect < 1. { 0.63 } else { 0.826 }
        } else if aspect < 1. {
            w * 1.31
        } else {
            receiver.span + 0.05
        };
        let f = (1.86 * distance * aspect / span).min(if receiver.deck { 3.7 } else { 4.8 }) * zoom;
        camera.projection[0] = f / aspect;
        camera.projection[5] = f;
        Some(camera)
    }

    // Invert the actual off-centre camera, including browser insets. Do
    // this only on contact. A drag or a tap behind the viewer cannot change
    // seats. The two surfaces are expressed in metres, not CSS pixels.
    pub fn device(
        &self,
        room: usize,
        uv: [f32; 2],
        plane: [f32; 5],
        theta: f32,
        close: bool,
    ) -> Option<Target> {
        // Both seats can see the screen. Some rooms have no stereo at all.
        if let Some(local) = self.receiver_hit(room, uv, close) {
            return Some(Target::Receiver(local));
        }
        if room == 1 {
            return None; // Audio-only parlor.
        }
        let [x, y, z, w, h] = plane;
        let (sn, cs) = theta.sin_cos();
        let screen = [
            cs * x + sn * z,
            0.722 + y,
            self.cabinet + cs * z - sn * x,
            w,
            h,
        ];
        self.hit(uv, screen, theta).map(|_| Target::Television)
    }

    fn receiver_hit(&self, room: usize, uv: [f32; 2], close: bool) -> Option<[f32; 2]> {
        let receiver = super::geometry::Receiver::for_room(room)?;
        let mut face = receiver.face;
        if !close {
            // A tap on either speaker or the deck also selects this rig.
            let height = if room == 5 {
                0.14
            } else if room == 0 {
                0.465
            } else {
                0.387
            };
            face[1] += (height - face[4]) * 0.5;
            face[3] = receiver.span;
            if room == 1 {
                face[0] = 0.;
            }
            face[4] = height;
        }
        self.hit(uv, face, receiver.angle)
    }
    fn hit(&self, [u, v]: [f32; 2], [x, y, z, w, h]: [f32; 5], angle: f32) -> Option<[f32; 2]> {
        let p = self.projection;
        let sx = (2. * u - 1. + p[8]) / p[0];
        let sy = (1. - 2. * v + p[9]) / p[5];
        let [dx, dy, dz] =
            [0, 4, 8].map(|i| self.view[i] * sx + self.view[i + 1] * sy - self.view[i + 2]);
        let (sn, cs) = angle.sin_cos();
        let [ox, oy, oz] = self.eye;
        let den = sn * dx + cs * dz;
        if den.abs() < 1e-5 {
            return None;
        }
        let t = ((x - ox) * sn + (z - oz) * cs) / den;
        let a = (ox + t * dx - x) * cs - (oz + t * dz - z) * sn;
        let b = oy + t * dy - y;
        (t > 0.03 && a.abs() <= w * 0.5 && b.abs() <= h * 0.5).then_some([a, b])
    }

    /// Roll around the optical axis. Use the same basis for drawing,
    /// reflections, the separate decoder plane and inverse hit testing.
    pub fn roll(&mut self, angle: f32) {
        if angle == 0. { return; }
        let (sn, cs) = angle.sin_cos();
        for column in self.view.chunks_exact_mut(4) {
            let (x, y) = (column[0], column[1]);
            column[0] = cs * x + sn * y;
            column[1] = cs * y - sn * x;
        }
    }

    // The decoder and the GPU see the same off-axis frustum. Expand the
    // scenery into the space under browser chrome without stretching the
    // picture or moving the optical centre into an obscured area.
    pub fn viewport(&mut self, [w, h]: [f32; 2], [x, y, width, height]: [f32; 4]) {
        let sx = width / w;
        let sy = height / h;
        self.projection[0] *= sx;
        self.projection[5] *= sy;
        self.projection[8] = self.projection[8] * sx + 1. - (2. * x + width) / w;
        self.projection[9] = self.projection[9] * sy + (2. * y + height) / h - 1.;
    }

    // A full-screen TV is a closer view through the same lens. The bezel,
    // curved raster, reflections and any occluders stay on their own meshes.
    pub fn focus(
        &mut self,
        [x, y, z, width, height]: [f32; 5],
        aspect: f32,
        zoom: f32,
        margin: f32,
    ) {
        let distance = (self.eye[2] - self.cabinet - z).max(0.01);
        let f = 2. * margin * zoom * distance * (aspect / width).min(1. / height);
        self.projection[0] = f / aspect;
        self.projection[5] = f;
        self.projection[8] = (x - self.eye[0]) * self.projection[0] / distance;
        self.projection[9] = (y + 0.722 - self.eye[1]) * f / distance;
    }

    pub fn project(&self, point: [f32; 3], w: f32, h: f32) -> [f32; 3] {
        let v = self.view;
        let [x, y, z] = [0, 1, 2].map(|j| point[j] - self.eye[j]);
        let axis = |j: usize| v[j] * x + v[j + 4] * y + v[j + 8] * z;
        let depth = -axis(2);
        [
            (depth * (1. - self.projection[8]) + self.projection[0] * axis(0)) * w * 0.5,
            (depth * (1. + self.projection[9]) - self.projection[5] * axis(1)) * h * 0.5,
            depth,
        ]
    }
}

// Reject the entire reflected draw when the silvered rectangle lies outside
// an eye's frustum. Test the four corners in homogeneous clip space, including
// off-centre projections for zoom, XR and the mini player.
pub fn sees_mirror(proj: &[f32], view: &[f32], eye: [f32; 3]) -> bool {
    if eye[0] <= -7.621 {
        return false;
    }
    let mut outside = 31u8;
    for y in [1.162, 1.930] {
        for z in [0.413, 0.907] {
            let d = [-7.621 - eye[0], y - eye[1], z - eye[2]];
            let coord =
                |j: usize| view[j] * d[0] + view[j + 4] * d[1] + view[j + 8] * d[2] + view[j + 12];
            let (x, y, z) = (coord(0), coord(1), coord(2));
            let clip = |j: usize| proj[j] * x + proj[j + 4] * y + proj[j + 8] * z + proj[j + 12];
            let (x, y, w) = (clip(0), clip(1), clip(3));
            outside &= (x < -w) as u8
                | ((x > w) as u8) << 1
                | ((y < -w) as u8) << 2
                | ((y > w) as u8) << 3
                | ((w <= 0.) as u8) << 4;
        }
    }
    outside == 0
}

// Floor plan of the open Den. Resolve one axis at a time to slide along
// furniture and through the hall opening when walking diagonally.
pub(super) fn den_step([mut x, mut z]: [f32; 2], [dx, dz]: [f32; 2]) -> [f32; 2] {
    let clear = |x: f32, z: f32| {
        if x < -3.58 {
            return x > -7.09 && (0.09..1.23).contains(&z);
        }
        if x > 6.41 || !(-1.84..3.12).contains(&z) {
            return false;
        }
        // The stereo sits flush to the rear wall, east of the sofa.
        if (1.93..4.33).contains(&x) && z > 2.69 {
            return false;
        }
        if x.abs() < 1.84 && z > 1.89 {
            return false;
        }
        if z < -1.405 && (x.abs() < 1.26 || (1.2..2.03).contains(&x)) {
            return false;
        }
        for (cx, cz, r) in [
            (-2.01, -1.19, 0.71),
            (2.05, -1.205, 0.83),
            (-3.04, -0.817, 0.51),
            (5.35, 1.03, 1.23),
        ] {
            if (x - cx) * (x - cx) + (z - cz) * (z - cz) < r * r {
                return false;
            }
        }
        true
    };
    let count = ((dx.abs() + dz.abs()) / 0.09).ceil().clamp(1., 32.) as usize;
    for _ in 0..count {
        let nx = x + dx / count as f32;
        let nz = z + dz / count as f32;
        if clear(nx, z) {
            x = nx
        }
        if clear(x, nz) {
            z = nz
        }
    }
    [x, z]
}

pub(super) fn aperture([x, y, z, w, h]: [f32; 5], room: usize) -> [f32; 4] {
    let [ex, ey, ez] = seat(room);
    let d = ez - cabinet_z(room) - z;
    if w <= 0. || h <= 0. {
        return [0.; 4];
    }
    [
        d / w,
        -d / h,
        0.5 + (ex - x) / w,
        0.5 + (y + 0.722 - ey) / h,
    ]
}

/// Move in the current heading, using the same furniture and wall bounds on all clients.
pub(super) fn step(
    room: usize,
    [x, y, z]: [f32; 3],
    yaw: f32,
    forward: f32,
    right: f32,
) -> [f32; 3] {
    let (a, b) = yaw.sin_cos();
    let dx = forward * a + right * b;
    let dz = right * a - forward * b;
    if room == 0 {
        let [x, z] = den_step([x, z], [dx, dz]);
        return [x, y, z];
    }
    let (side, front, rear) = match room {
        5 => (0.63, -0.48, 0.62),
        4 => (0.32, -0.52, 2.85),
        _ => (1.63, -0.76, 1.12),
    };
    [(x + dx).clamp(-side, side), y, (z + dz).clamp(front, rear)]
}

/// Limit *rendering* work during input, never the lens, decoded picture,
/// or the display clock. Both WebGPU and Metal use this controller. The
/// discrete steps prevent continuous surface reallocations while panning.
#[derive(Default)]
pub struct FrameBudget {
    pose: Option<[f32; 6]>,
    changed: f64,
    drawn: f64,
    sample: f64,
    samples: usize,
    tier: usize,
    last_pressure: f64,
    last_saturation: f64,
    waiting_since: Option<f64>,
    pressure_window: f64,
    blocked_frames: u8,
    pub moving: bool,
}

impl FrameBudget {
    // A slow GPU can fall behind even before the first touch. Observe
    // real queue pressure here, not the frame rate of the source movie.
    pub fn saturated(&mut self, now: f64) {
        // Short stalls on separate draws can lose every other refresh
        // without ever filling the queue for 48 consecutive milliseconds.
        // Count each blocked draw once, independent of the polling rate.
        if now - self.pressure_window >= 250. {
            self.pressure_window = now;
            self.blocked_frames = 0;
        }
        if self.waiting_since.is_none() {
            self.blocked_frames += 1;
        }
        let since = *self.waiting_since.get_or_insert(now);
        if now - since >= 48. || self.blocked_frames >= 4 {
            self.blocked_frames = 0;
            self.last_saturation = now;
            if now - self.last_pressure >= 300. {
                self.tier = (self.tier + 1).min(3);
                self.last_pressure = now;
            }
        }
    }
    pub fn needs_refine(&self, now: f64) -> bool {
        self.moving && now - self.changed >= 220.
    }
    pub fn extent(
        &mut self,
        now: f64,
        size: [u32; 2],
        eye: [f32; 3],
        look: [f32; 2],
        zoom: f32,
        playing: bool,
    ) -> [u32; 2] {
        self.waiting_since = None;
        let pose = [eye[0], eye[1], eye[2], look[0], look[1], zoom];
        let moved = self
            .pose
            .replace(pose)
            .is_some_and(|previous| previous != pose);
        let elapsed = now - self.drawn;
        self.drawn = now;
        if moved {
            if !self.moving || elapsed > 1000. {
                self.sample = now;
                self.samples = 0;
            } else {
                self.samples += 1;
                let period = now - self.sample;
                if period >= 240. {
                    let average = period / self.samples as f64;
                    if average > 23. && self.tier < 3 {
                        self.last_pressure = now;
                        self.tier += if average > 40. && self.tier == 0 {
                            2
                        } else {
                            1
                        };
                    } else if average < 17.5
                        && self.tier > 0
                        && period >= 900.
                        && now - self.last_pressure.max(self.last_saturation) > 4500.
                    {
                        self.tier -= 1;
                    }
                    if average >= 17.5 || period >= 900. {
                        self.sample = now;
                        self.samples = 0;
                    }
                }
            }
            self.changed = now;
            self.moving = true;
        } else if now - self.changed >= 220. {
            self.moving = false;
            // A brief queue stall or slow gesture must not leave a seated
            // playing room permanently at a smaller extent. Restore one
            // tier after a sustained quiet interval, then observe the GPU
            // again before restoring the next. Track pressure separately
            // from tier changes so an already saturated lowest tier cannot
            // qualify itself for a resize while the queue remains full.
            if self.tier > 0 && now - self.last_pressure.max(self.last_saturation) > 4500. {
                self.tier -= 1;
                self.last_pressure = now;
            }
        }
        let pixels = if self.moving {
            [640_000., 384_000., 240_000., 144_000.][self.tier]
        } else if playing {
            [4_200_000., 2_073_600., 1_440_000., 921_600.][self.tier]
        } else {
            4_200_000.
        };
        let scale = (pixels / (size[0] as f32 * size[1] as f32)).sqrt().min(1.);
        size.map(|v| ((v as f32 * scale).round() as u32).max(1))
    }
}
