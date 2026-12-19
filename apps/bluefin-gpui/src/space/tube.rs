//! Geometry shared by the offline shadow rays and the runtime cabinet.
//! Glass depth is proportional to the shorter active raster dimension.
pub(super) const DEPTH: f32 = 0.031;
// The receiver has a 4:3 face in model coordinates. Keep its feet,
// phosphor and walnut shell rigid as the decoded format changes.
pub const UNIT: f32 = 0.91 / 0.467;
pub const DEN_Z: f32 = -2.118;
pub fn cabinet_z(room: usize) -> f32 {
    if room == 0 { DEN_Z } else { -1.59 }
}
fn word(v: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([v[i], v[i + 1]])
}
fn short(v: &[u8], i: usize) -> f32 {
    word(v, i) as i16 as f32
}
fn normal(v: &[u8], i: usize) -> f32 {
    v[i] as i8 as f32 / 127.
}

pub(super) fn vertex(
    v: &[u8],
    dw: f32,
    dh: f32,
    unit: f32,
    foot: f32,
) -> ([f32; 3], [f32; 3], [f32; 2], bool) {
    let [x, y, z] = [0, 2, 4].map(|i| short(v, i) / 10000.);
    let glass = word(v, 6) == 1;
    let a = x + 0.065402;
    let b = z - 0.030781;
    let sx = if glass {
        a / 0.36
    } else {
        (a / 0.18).clamp(-0.5, 0.5)
    };
    let sy = if glass {
        b / 0.27
    } else {
        ((z + 0.057) / 0.026).clamp(-0.5, 0.5)
    };
    let p = [
        (x + dw * sx) * unit,
        (z + foot + dh * (sy + 0.5)) * unit,
        -y * unit,
    ];
    let uv = if glass {
        [a / 0.36 + 0.5, 0.5 - b / 0.27]
    } else {
        [word(v, 8) as f32 / 65535., word(v, 10) as f32 / 65535.]
    };
    let mut n = [normal(v, 12), normal(v, 14), -normal(v, 13)];
    if glass {
        n[0] *= 0.36 / (0.36 + dw);
        n[1] *= 0.27 / (0.27 + dh);
    }

    (p, n, uv, glass)
}
