//! One rectilinear lens and one rigid eye pose for the room, its reflections
//! and the native decoder plane. XR supplies its own per-eye poses.
use super::geometry::{cabinet_z, seat};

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
