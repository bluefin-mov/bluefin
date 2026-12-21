//! Blender templates. Validate the complete library before appending anything
//! to the u16 index buffer, including every referenced vertex.
use super::*;
use std::borrow::Cow;
const RAW_SIZE: usize = 77_037;
pub(in super::super) struct Forms<'a> {
    bytes: Cow<'a, [u8]>,
    ranges: [[usize; 3]; 7],
}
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
    pub(in super::super) fn read(input: &'a [u8]) -> Option<Self> {
        // Decode the shared Blender models once. Keep the raw form
        // readable for the authoring tools and previously cached packs.
        let bytes = if let Some(encoded) = input.strip_prefix(b"ZFR1") {
            Cow::Owned(
                miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(encoded, RAW_SIZE).ok()?,
            )
        } else {
            Cow::Borrowed(input)
        };
        if bytes.len() != RAW_SIZE {
            return None;
        }
        let mut offset = 0;
        let mut ranges = [[0; 3]; 7];
        for (id, (points, faces)) in COUNTS.into_iter().enumerate() {
            let head = bytes.get(offset..offset + 4)?;
            if index(head) as usize != points || index(&head[2..]) as usize != faces {
                return None;
            }
            let start = offset + 4;
            let triangles = start + points * if id == 5 { 11 } else { 9 };
            offset = triangles + 6 * faces;
            if bytes
                .get(triangles..offset)?
                .chunks_exact(2)
                .any(|v| index(v) as usize >= points)
            {
                return None;
            }
            ranges[id] = [start, triangles, offset];
        }
        (offset == bytes.len()).then_some(Self { bytes, ranges })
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
        let [begin, faces, end] = self.ranges[id];
        let (points, indices) = (&self.bytes[begin..faces], &self.bytes[faces..end]);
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
