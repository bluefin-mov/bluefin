//! Area lights shared by the offline transport solver and live reflections.
//! Keep channel zero in the same order as the individual room controls.
use super::{V, tube};
use std::f32::consts::PI;
#[allow(dead_code)]
pub(super) struct Emitter {
    pub(super) projected: bool,
    pub(super) p: V,
    pub(super) x: V,
    pub(super) y: V,
    pub(super) channel: usize,
    pub(super) power: f32,
}
pub(super) fn sources(id: usize) -> Vec<Emitter> {
    let mut all = vec![];
    let mut add = |p, x, y, channel, power| {
        all.push(Emitter {
            projected: id == 4 && channel == 2,
            p,
            x,
            y,
            channel,
            power,
        })
    };
    // Each practical has its own radiating area. Luminaire flux is
    // divided over the individual globes, stair markers and downlights.
    let mut bulb = |p: V, span: f32, power: f32| add(p, [span, 0., 0.], [0., 0., span], 0, power);
    match id {
        0 => {
            bulb([0., 3.036, -1.48], 0.255, 2.84);
            bulb([1.641, 1.627, -2.228], 0.16, 2.08);
            bulb([-3.177, 1.205, -0.78], 0.11, 1.61);
            bulb([5.35, 1.881, 1.03], 0.172, 2.29);
            bulb([-2.135, 2.91, -2.19], 0.084, 1.026);
            bulb([4.212, 1.184, -2.477], 0.145, 1.03);
            bulb([-5.27, 2.13, 0.66], 0.146, 1.49);
            bulb([-6.91, 2.13, 0.66], 0.146, 1.02);
            bulb([-7.565, 1.063, 0.432], 0.099, 0.48);
            bulb([6.56, 2.773, 1.92], 0.095, 0.79);
        }
        1 => {
            for j in 0..5 {
                let (s, c) = (2. * PI * j as f32 / 5.).sin_cos();
                bulb([s * 0.29, 2.81, 0.02 + c * 0.29], 0.069, 0.65);
            }
            bulb([-1.594, 2.707, -2.438], 0.12, 1.28);
            bulb([2.501, 1.331, 0.493], 0.158, 1.42);
        }
        2 => {
            bulb([-1.288, 2.388, -2.243], 0.24, 2.18);
            bulb([2.32, 1.728, -1.53], 0.16, 1.65);
            bulb([-1.74, 2.11, 2.12], 0.21, 1.9);
        }
        3 => {
            for side in [-1., 1.] {
                bulb(
                    [if side < 0. { -1.476 } else { 1.605 }, 2.234, -2.462],
                    0.103,
                    1.64,
                );
                bulb([side * 1.74, 1.664, 2.178], 0.22, 1.41);
                bulb([side * 1.38, 3.08, 0.12], 0.12, 0.81);
            }
        }
        4 => {
            for k in [-1., 1.] {
                bulb([k * 3.915, 1.99, -2.015], 0.124, 2.1);
                for x in [3.84, 1.39] {
                    bulb([k * x, 2.24, 3.839], 0.094, 0.92);
                }
                for j in 0..5 {
                    bulb(
                        [k * 0.238, 0.043 + j as f32 * 0.15, -0.614 + j as f32 * 1.08],
                        0.086,
                        0.018,
                    );
                }
                for z in [-1.14, 0.53, 2.1, 3.49] {
                    bulb([k * 0.92, 4.43, z], 0.076, 0.32);
                }
            }
        }
        _ => {
            for k in [-1., 1.] {
                bulb([k * 0.69, 1.977, -0.64], 0.068, 0.64);
                bulb([k * 1.44, 1.996, 0.735], 0.07, 0.23);
            }
            bulb([1.56, 1.15, -0.996], 0.088, 0.112);
            bulb([-1.485, 0.956, -0.98], 0.077, 0.119);
            // Independent candle circuit. Origin is inside the luminous
            // part of the wick flame, with a finite vertical extent.
            add(
                [0.363, 0.788, -0.762],
                [0.009, 0., 0.],
                [0., 0.018, 0.],
                4,
                0.0033,
            );
        }
    }
    if id == 0 {
        add([2.358, 1.68, -2.67], [2.21, 0., 0.], [0., 2.5, 0.], 1, 1.35);
    }
    if matches!(id, 1 | 2 | 5) {
        let (p, x, y) = match id {
            5 => ([-1.755, 1.23, -0.275], [0., 0., 2.995], [0., 1.56, 0.]),
            2 => ([2.24, 1.81, -2.61], [1.46, 0., 0.], [0., 1.62, 0.]),
            _ => ([2.13, 1.68, -2.648], [1.11, 0., 0.], [0., 2.02, 0.]),
        };
        add(p, x, y, 1, 1.85);
    }
    if id == 5 {
        add(
            [1.755, 1.23, 0.774],
            [0., 0., 0.90],
            [0., 1.56, 0.],
            1,
            0.93,
        );
    }
    // Light from the loft return glazing and the sconces along the walls.
    if id == 2 {
        add(
            [3.035, 1.80, -0.18],
            [0., 0., 2.72],
            [0., 1.75, 0.],
            1,
            1.59,
        );
    }
    for k in [-1., 1.] {
        let mut practical = |p, w, power| add(p, [0., w, 0.], [0., 0., w], 0, power);
        match id {
            0 => practical([k * 2.85, 1.97, 1.29], 0.185, 0.72),
            1 => {
                for z in [-1.31, 1.53] {
                    practical([k * 2.85, 1.99, z], 0.125, 0.53);
                }
            }
            2 => practical([k * 2.84, 2.29, 1.94], 0.147, 0.62),
            3 => {
                for z in [-1.23, 0., 1.23] {
                    practical([k * 2.92, 3.055, z], 0.38, 0.51);
                }
            }
            4 => {
                for z in [-1.425, 0.565, 2.555] {
                    practical([k * 4.307, 2.226, z], 0.34, 1.87);
                }
            }
            _ => (),
        }
    }
    // The Parlor contains a wireless and a phonograph, no screen or LEDs.
    if id == 2 {
        add(
            [-4.25, 1.959, -0.161],
            [0.228, 0., 0.],
            [0., 0., 0.228],
            0,
            2.73,
        );
    }
    if id == 3 {
        add(
            [-0.12, 0.551, -0.402],
            [0.075, 0., 0.],
            [0., 0., 0.075],
            0,
            0.147,
        );
        for side in [-1., 1.] {
            add(
                [side * 3.8, 3.11, -4.37],
                [0.137, 0., 0.],
                [0., 0., 0.137],
                0,
                2.57,
            );
            add(
                [side * 3.793, 2.903, -5.494],
                [1.405, 0., 0.],
                [0., 0., 0.046],
                0,
                1.233,
            );
        }
    }
    if id == 1 {
        add(
            [-2.666, 0.413, 0.117],
            [0., 0.193, 0.],
            [0., 0., 0.502],
            0,
            0.71,
        );
        return all;
    }
    // At its original 4:3 size the Den tube sits on the 722 mm
    // sideboard. Bake at the phosphor, not at the centre of the case.
    // Its two channels hold direct visibility and indirect return.
    if id == 0 {
        let scale = tube::UNIT;
        let (w, h) = (0.36 * scale, 0.27 * scale);
        add(
            [
                -0.065402 * scale,
                0.722 + 0.259181 * scale,
                tube::cabinet_z(0) + 0.1924 * scale,
            ],
            [w, 0., 0.],
            [0., h, 0.],
            2,
            w * h / PI,
        );
        return all;
    }
    let (y, z, w, h) = match id {
        4 => (1.79, -2.31, 4.50, 2.28),
        5 => (1.278, -1.572, 1.67, 0.94),
        _ => (1.24, -1.48, 1.37, 0.81),
    };
    add([0., y, z], [w, 0., 0.], [0., h, 0.], 2, w * h / PI);
    if id == 4 {
        // The projection fabric is reflective. The room receives only the
        // forward diffuse screen emitter, with no light behind the masking.
        return all;
    }
    // Finite emitters along the four edges on the reverse side of the display.
    for k in [-1., 1.] {
        add(
            [k * w * 0.5, y, z - 0.05],
            [0.02, 0., 0.],
            [0., h, 0.],
            3,
            h * 0.23,
        );
        add(
            [0., y + k * h * 0.5, z - 0.05],
            [w, 0., 0.],
            [0., 0.02, 0.],
            3,
            w * 0.23,
        );
    }
    all
}
