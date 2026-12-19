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
            let reach = [1.36, 1.36, 1.36, 1.36, 3.23, 0.566][room];
            let rest = [1.23, 1.23, 1.23, 1.23, 1.79, 0.53][room];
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
