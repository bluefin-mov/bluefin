//! Geometry shared by the offline shadow rays and the runtime cabinet.
//! Glass depth is proportional to the shorter active raster dimension.
pub(super) const DEPTH: f32 = 0.031;
// The receiver has a 4:3 face in model coordinates. Keep its feet,
// phosphor and walnut shell rigid as the decoded format changes.
pub const ASPECT: f32 = 4. / 3.;
pub const WIDTH: f32 = 0.36;
pub const HEIGHT: f32 = WIDTH / ASPECT;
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

pub(super) fn vertex(v: &[u8], unit: f32, foot: f32) -> ([f32; 3], [f32; 3], [f32; 2], bool) {
    let [x, y, z] = [0, 2, 4].map(|i| short(v, i) / 10000.);
    let glass = word(v, 6) == 1;
    let a = x + 0.065402;
    let b = z - 0.030781;
    let p = [x * unit, (z + foot) * unit, -y * unit];
    let uv = if glass {
        [a / WIDTH + 0.5, 0.5 - b / HEIGHT]
    } else {
        [word(v, 8) as f32 / 65535., word(v, 10) as f32 / 65535.]
    };
    let n = [normal(v, 12), normal(v, 14), -normal(v, 13)];
    (p, n, uv, glass)
}
