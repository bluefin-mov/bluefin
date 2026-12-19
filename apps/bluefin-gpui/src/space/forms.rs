//! Blender templates. Validate the complete library before appending anything
//! to the u16 index buffer, including every referenced vertex.
use super::*;
pub(in super::super) struct Forms<'a>([(&'a [u8], &'a [u8]); 7]);
const COUNTS: [(usize, usize); 7] = [
    (448, 768),
    (240, 432),
    (864, 1664),
    (264, 480),
    (410, 816),
    (1360, 1632),
    (347, 690),
];
fn index(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}
impl<'a> Forms<'a> {
    pub(in super::super) fn read(mut data: &'a [u8]) -> Option<Self> {
        let mut library: [(&[u8], &[u8]); 7] = [(&[], &[]); 7];
        for (id, ((v, i), (points, faces))) in library.iter_mut().zip(COUNTS).enumerate() {
            let (head, rest) = data.split_at_checked(4)?;
            if index(head) as usize != points || index(&head[2..]) as usize != faces {
                return None;
            }
            (*v, data) = rest.split_at_checked(if id == 5 { 11 * points } else { 9 * points })?;
            (*i, data) = data.split_at_checked(6 * faces)?;
            if i.chunks_exact(2).any(|s| index(s) as usize >= points) {
                return None;
            }
        }
        data.is_empty().then_some(Self(library))
    }

    pub(super) fn place(
        &self,
        mesh: &mut Mesh,
        id: usize,
        c: V,
        d: V,
        angles: [f32; 2],
        chart: Chart,
        finish: u32,
    ) {
        let (points, indices) = self.0[id];
        let first = mesh.count();
        let (sy, cy) = angles[0].sin_cos();
        let (sx, cx) = angles[1].sin_cos();
        let rotate = |[x, y, z]: V| {
            let (y, z) = (y * cx - z * sx, y * sx + z * cx);
            [x * cy + z * sy, y, z * cy - x * sy]
        };
        for v in points.chunks_exact(if id == 5 { 11 } else { 9 }) {
            let q: V = std::array::from_fn(|i| index(&v[i * 2..]) as i16 as f32 / 65534.);
            let n = unit(rotate(std::array::from_fn(|i| {
                v[i + 6] as i8 as f32 / d[i]
            })));
            let offset = rotate(std::array::from_fn(|i| q[i] * d[i]));
            let p = at(c, offset);
            let uv = if id == 5 {
                [v[9] as f32 / 255., v[10] as f32 / 255.]
            } else {
                map(chart, q[0] + 0.5, 0.5 - q[1])
            };
            mesh.point(p, n, uv, 52., finish);
        }
        if mesh.refine_form(first, indices) {
            return;
        }
        let base = first as u16;
        for i in indices.chunks_exact(2) {
            mesh.indices
                .extend_from_slice(&(base + index(i)).to_le_bytes());
        }
    }
}
