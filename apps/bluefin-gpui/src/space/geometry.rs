//! Metres, Y up, viewer looking down -Z. Static room and moving cabinet
//! are separate batches, sharing the atlas and the same depth buffer.
#[path = "detail.rs"]
mod detail;
#[path = "emitters.rs"]
mod emitters;
#[path = "fixtures.rs"]
pub mod fixtures;
#[path = "interiors.rs"]
mod interiors;
#[path = "marine.rs"]
pub mod marine;
#[path = "parlor.rs"]
mod parlor;
#[path = "sky.rs"]
pub mod sky;
#[path = "stereo.rs"]
mod stereo;
pub use stereo::Receiver;
#[path = "tube.rs"]
mod tube;
pub use tube::{ASPECT as TUNR_ASPECT, cabinet_z};
#[path = "wick.rs"]
pub mod wick;
type V = [f32; 3];
pub const STRIDE: usize = 64;
const WHITE: u32 = 0xffffff;
const SOLID: f32 = 16.;

const SCREEN: f32 = 20.;
const METAL: f32 = 22.;

const TUBE: f32 = 26.;

const PLASTIC: f32 = 29.;
const HERITAGE: f32 = 30.;

#[derive(Default)]
pub struct Mesh {
    chair: Option<(V, f32, V)>,
    pub data: Vec<u8>,
    pub bank: fixtures::Bank,
    // Only the room batch reuses vertices. Other batches are lists.
    pub indices: Vec<u8>,
    pub receivers: usize,
    // Detailed rooms use 32-bit indices followed by a reduced reflection batch.
    pub mirror_start: u32,
    curved: std::ops::Range<u32>,
    cage: Vec<u8>,
    detail: Option<detail::Detail>,
    // Local foot centres, half-width and half-depth for contact shadows.
    pub feet: [f32; 4],
    pub plane: [f32; 5],
    // Six samples of the actual phosphor mesh. Consecutive vec4s hold
    // a point in cabinet space and its outward normal, in picture order.
    pub phosphor: [[f32; 4]; 12],
    // Rear strip in cabinet coordinates (centre height, depth, width,
    // height). A zero width selects the original den's calibrated collar.
    pub strip: [f32; 4],
    pub split: i32,
    pub actor: i32,
}

pub struct Kit<'a> {
    forms: interiors::Forms<'a>,
    pub texture: &'a [u8],
    pub hardware: &'a [u8],
    components: [&'a [u8]; 2],
    pub weave: &'a [u8],
    pub timber: &'a [u8],
    pub bay: Option<&'a [u8]>,
    pub fixtures: Option<&'a [u8]>,
    pub lights: [&'a [u8]; 6],
}
impl<'a> Kit<'a> {
    pub fn read(data: &'a [u8]) -> Option<Self> {
        let (_, texture, timber, hardware, _legacy_lightmap, weave, forms, lights) =
            crate::cabinets::room_pack(data)?;
        // Keep compressed components in the lazy hardware field. Only the
        // RIFF payload is passed to WebP, on every backend.
        let size = u32::from_le_bytes(hardware.get(4..8)?.try_into().ok()?) as usize;
        let (hardware, parts) = hardware.split_at_checked(size.checked_add(8)?)?;
        let parts = parts.strip_prefix(b"HIF2")?;
        let len = u32::from_le_bytes(parts.get(..4)?.try_into().ok()?) as usize;
        let (speaker, deck) = parts.get(4..)?.split_at_checked(len)?;
        Some(Self {
            components: [speaker, deck],
            forms: interiors::Forms::read(forms)?,
            bay: None,
            fixtures: None,
            texture,
            weave,
            hardware,
            timber,
            lights,
        })
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub enum PictureFit {
    #[default]
    Original,
    Zoom,
    Stretch,
}
impl PictureFit {
    pub fn next(self) -> Self {
        match self {
            Self::Original => Self::Zoom,
            Self::Zoom => Self::Stretch,
            Self::Stretch => Self::Original,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Zoom => "Zoom to fill",
            Self::Stretch => "Stretch to fit",
        }
    }
    // Inverse UV transform. Coordinates outside the active raster are
    // unexcited phosphor. The same transform drives video light sampling.
    pub fn scale(self, width: u32, height: u32) -> [f32; 2] {
        if width == 0 || height == 0 {
            return [1.; 2];
        }
        self.scale_aspect(width as f32 / height as f32)
    }
    pub fn scale_aspect(self, display_aspect: f32) -> [f32; 2] {
        self.scale_for_screen(display_aspect, TUNR_ASPECT)
    }
    pub fn scale_for_screen(self, display_aspect: f32, screen_aspect: f32) -> [f32; 2] {
        if !display_aspect.is_finite() || display_aspect <= 0.
            || !screen_aspect.is_finite() || screen_aspect <= 0.
        {
            return [1.; 2];
        }
        let ratio = display_aspect / screen_aspect;
        // Pixel-aspect metadata can round to a fractional scanline. Keep
        // an SD raster within half a line of 4:3 exactly edge to edge.
        if (ratio - 1.).abs() <= 0.5 / 480. {
            // Original already fills the glass. Give an explicit zoom the
            // small, uniform overscan of a CRT (3% off each edge).
            return [if self == Self::Zoom { 0.94 } else { 1. }; 2];
        }
        match self {
            Self::Original => [(1. / ratio).max(1.), ratio.max(1.)],
            Self::Zoom => [(1. / ratio).min(1.), ratio.min(1.)],
            Self::Stretch => [1.; 2],
        }
    }
}
pub fn seat(id: usize) -> [f32; 3] {
    match id {
        0 => [0., 1.38, 1.3],
        4 => [0., 1.54, 0.48],
        5 => super::lounge::SEAT,
        _ => [0., 1.211, 0.714],
    }
}
// IANA tzdb 2026c zone.tab (public domain) and links, rounded to 0.1°.
// These are representative cities, never the viewer's precise coordinates.
pub fn zone(name: &str) -> Option<[f32; 2]> {
    include_str!("../../assets/zone-centres.tsv")
        .lines()
        .find_map(|row| {
            let (key, rest) = row.split_once('\t')?;
            if key != name {
                return None;
            }
            let (lat, lon) = rest.split_once('\t')?;
            Some([lat.parse().ok()?, lon.parse().ok()?])
        })
}

// NOAA's fractional-year approximation, evaluated only once per minute.
// The first four components describe sky illumination. The second
// vector points at the sun in the room's right-handed east/up/south axes.
pub fn sun(
    ordinal: u32,
    year_days: u32,
    minutes: i32,
    offset: i32,
    site: Option<[f32; 2]>,
) -> [f32; 8] {
    use std::f32::consts::{PI, TAU};
    let local = minutes as f32;
    let (elevation, east, north) = if let Some([lat, lon]) = site {
        let g = TAU / year_days as f32 * (ordinal as f32 - 1.5 + local / 1440.);
        let (s, c) = g.sin_cos();
        let (s2, c2) = (2. * g).sin_cos();
        let (s3, c3) = (3. * g).sin_cos();
        let eq = 229.18 * (0.000075 + 0.001868 * c - 0.032077 * s - 0.014615 * c2 - 0.040849 * s2);
        let decl = 0.006918 - 0.399912 * c + 0.070257 * s - 0.006758 * c2 + 0.000907 * s2
            - 0.002697 * c3
            + 0.00148 * s3;
        let angle = (local + eq + 4. * lon - offset as f32) * PI / 720. - PI;
        let (sl, cl) = lat.to_radians().sin_cos();
        let (sd, cd) = decl.sin_cos();
        (
            sl * sd + cl * cd * angle.cos(),
            -cd * angle.sin(),
            cl * sd - sl * cd * angle.cos(),
        )
    } else {
        // A privacy-restricted browser may supply only the wall clock.
        let angle = local * PI / 720. - PI;
        (
            0.77 * angle.cos(),
            -angle.sin(),
            -(1.0_f32 - 0.77 * 0.77).sqrt() * angle.cos(),
        )
    };
    let mut sky = illumination(elevation, east, north);
    sky[6] = -sky[6];
    sky[7] = 0.00465;
    sky
}
fn illumination(elevation: f32, east: f32, north: f32) -> [f32; 8] {
    let altitude = elevation.clamp(-1., 1.).asin().to_degrees();
    let ramp = |lo: f32, hi: f32| {
        let t = ((altitude - lo) / (hi - lo)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let day = 0.27 * ramp(-8., 4.) + 0.73 * ramp(-1., 39.);
    let warm = ramp(-5., 2.) * (1. - ramp(4., 18.));
    let blue = ramp(-14., -6.) * (1. - ramp(-5., 1.));
    [day, warm, blue, east, east, elevation, north, 0.]
}

pub fn era(screen: bool, kind: usize) -> usize {
    if screen {
        [0, 3, 4, 3, 2, 0, 0, 0, 2, 3, 5][kind]
    } else {
        [0, 1, 2, 5, 0, 2, 0, 1, 2, 3][kind]
    }
}
fn at(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V, x: f32) -> V {
    a.map(|n| n * x)
}
fn tint(c: u32) -> V {
    [16, 8, 0].map(|k| ((c >> k) & 255u32) as f32 / 255.)
}
impl Mesh {
    fn point(&mut self, p: V, n: V, uv: [f32; 2], material: f32, color: u32) {
        let (p, n) = self.seated_furniture(p, n);
        // Centre, depth and full extents for compositor-only decoders.
        if material == SCREEN || material == TUBE {
            if p[2] > self.plane[2] {
                self.plane[2] = p[2];
            }
        }
        // Room surfaces use the colour slot for baked-light UV and finish.
        // Derive it once from the static geometry. Cropping or reusing a
        // patch of upholstery must never duplicate the light falling on it.
        let [mut r, mut g, b] = tint(color);
        if material == TUBE {
            // Match the six video sampling cells to the curved faceplate once
            // at mesh construction, including the offset on the vintage set.
            let col = ((uv[0] * 3.) as usize).min(2);
            let row = ((uv[1] * 2.) as usize).min(1);
            let a = 2 * (row * 3 + col);
            let delta =
                (uv[0] * 3. - col as f32 - 0.5).powi(2) + (uv[1] * 2. - row as f32 - 0.5).powi(2);
            if n[2] > 0. && 1. - delta > self.phosphor[a][3] {
                // The picture is traced from the outside. The emitter
                // lies on the inside of the same curved glass, one local
                // faceplate thickness behind this exact mesh sample.
                let m = scale(n, 1. / n[0].hypot(n[1]).hypot(n[2]).max(1e-6));
                let inner = at(p, scale(m, -tube::DEPTH * self.plane[3].min(self.plane[4])));
                self.phosphor[a] = [inner[0], inner[1], inner[2], 1. - delta];
                self.phosphor[a + 1] = [m[0], m[1], m[2], self.plane[3] * self.plane[4] / 6.];
            }
            // Trace from the phosphor back to the virtual deflection centre.
            // Use the depth of this vertex, including the asymmetric roll-off
            // at the edge of the scanned glass. Calibrate at the active rim.
            // The ordinary UV is retained for the uncorrected image toggle.
            let height = self.plane[4].min(self.plane[3]);
            let throw = 1.21 * height;
            let sag = (self.plane[2] - p[2]).clamp(0., 0.12 * height);
            let gain = (throw - 0.077 * height) / (throw - sag);
            [r, g] = uv.map(|v| (v - 0.5) * gain + 0.5);
        }
        for f in [
            p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1], material, r, g, b,
        ] {
            self.data.extend_from_slice(&f.to_le_bytes());
        }
        self.data.extend_from_slice(&[0; 16]);
    }
    // The city has no indoor light bake. Use the same vertex channels
    // for the sine of the obstructed elevation at eight compass bearings.
    // A facade's upper floors clear the surrounding roofs before its base.
    fn skyline_exposure(&mut self, start: i32, roof: f32, profile: &[u8]) {
        for vertex in self.data[start as usize * STRIDE..].chunks_exact_mut(STRIDE) {
            let height = (f32::from_le_bytes(vertex[4..8].try_into().unwrap()) - 0.82) / 0.0076;
            let mut total = 0.;
            for (slot, neighbour) in vertex[48..56].iter_mut().zip(profile[2..].chunks_exact(2)) {
                let dy = (2. * f32::from(neighbour[0]) - height).max(0.);
                let range = 4. * f32::from(neighbour[1]).max(1.);
                let horizon = dy / (dy * dy + range * range).sqrt();
                total += horizon;
                *slot = (horizon * 255.).round() as u8;
            }
            vertex[56] = (total * (255. / 8.)).round() as u8;
            vertex[57] = (roof * 0.5).round() as u8;
        }
    }
    pub fn count(&self) -> i32 {
        (self.data.len() / STRIDE) as i32
    }
    fn quad(&mut self, c: V, x: V, y: V, n: V, m: f32, color: u32) {
        for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]] {
            self.point(
                at(at(c, scale(x, u - 0.5)), scale(y, 0.5 - v)),
                n,
                [u, v],
                m,
                color,
            );
        }
    }
    fn front(&mut self, c: V, w: f32, h: f32, m: f32, color: u32) {
        self.quad(c, [w, 0., 0.], [0., h, 0.], [0., 0., 1.], m, color)
    }
    fn block(&mut self, c: V, [w, h, d]: V, m: f32, color: u32) {
        for k in [-1., 1.] {
            self.quad(
                at(c, [0., 0., k * d / 2.]),
                [w * k, 0., 0.],
                [0., h, 0.],
                [0., 0., k],
                m,
                color,
            );
            self.quad(
                at(c, [w * k / 2., 0., 0.]),
                [0., 0., -d * k],
                [0., h, 0.],
                [k, 0., 0.],
                m,
                color,
            );
            self.quad(
                at(c, [0., h * k / 2., 0.]),
                [w, 0., 0.],
                [0., 0., -k * d],
                [0., k, 0.],
                m,
                color,
            );
        }
    }
    fn dial(&mut self, c: V, r: f32, d: f32, material: f32, color: u32) {
        let n = 44;
        for i in 0..n {
            let sample = |j: i32| {
                let (s, t) = (std::f32::consts::TAU * j as f32 / n as f32).sin_cos();
                [s, t, 0.]
            };
            let (a, b) = (sample(i), sample(i + 1));
            for (q, z) in [(a, 0.), (a, d), (b, d), (a, 0.), (b, d), (b, 0.)] {
                self.point(
                    at(at(c, scale(q, r)), [0., 0., z]),
                    q,
                    [0., 0.],
                    material,
                    color,
                );
            }
            for q in [a, b, [0., 0., 0.]] {
                self.point(
                    at(at(c, scale(q, r)), [0., 0., d]),
                    [0., 0., 1.],
                    [q[0] * 0.5 + 0.5, q[1] * 0.5 + 0.5],
                    material,
                    color,
                );
            }
        }
    }
    fn projection(&mut self, ratio: f32) {
        // One aperture drives the masking, projection, decoder and beam.
        let width = (2.28 * ratio).min(4.50);
        let height = width / ratio;
        let cy = 1.79 - 0.722;
        self.plane = [0., cy, -0.72, width, height];
        self.strip = [cy, -0.734, width, height];
        self.front([0., cy, -0.72], width, height, SCREEN, WHITE);
        for side in [-1., 1.] {
            let edge = cy + side * height * 0.5;
            let extent = 1.55 - height * 0.5;
            self.front(
                [0., edge + side * extent * 0.5, -0.722],
                6.68,
                extent,
                55.,
                WHITE,
            );
            // Each traveller keeps the same number of pleats. Its leading
            // edge moves on the track and gathers the surplus into the wing.
            for j in 0..144 {
                for row in 0..10 {
                    for (du, dv) in [(0., 0.), (1., 0.), (1., 1.), (0., 0.), (1., 1.), (0., 1.)] {
                        let u = (j as f32 + du) / 144.;
                        let v = (row as f32 + dv) / 10.;
                        let phi = u * 10. * std::f32::consts::TAU
                            + u * (0.41 * (u * 28. + v * 2.4).sin()
                                + 0.52 * (u * 22. - v * 1.8).cos());
                        let (sn, cs) = phi.sin_cos();
                        let hang = (0.010 * sn + 0.007 * (phi * 0.31).sin()) * v.powi(3);
                        let crown = 0.047 + 0.005 * (u * 31. + v * 3.).cos();
                        self.point(
                            [
                                side * (0.0001 + 3.333 * u),
                                2.969 - v * 3.39 + hang,
                                -0.651 - crown * cs,
                            ],
                            [-side * sn, (sn * 0.04) * v, 1.],
                            [u, v],
                            54.,
                            WHITE,
                        );
                    }
                }
            }
        }
    }

    fn vintage(&mut self, model: &[u8]) -> Option<()> {
        let len = u32::from_le_bytes(model.get(4..8)?.try_into().ok()?) as usize;
        let unit = tube::UNIT;
        self.plane = [
            -0.065402 * unit,
            (0.030781 + crate::room::FOOT) * unit,
            0.1924 * unit,
            tube::WIDTH * unit,
            tube::HEIGHT * unit,
        ];
        self.feet = [0.240, -0.036, 0.032, 0.148].map(|n| n * unit);
        for v in model.get(8..8 + len)?.chunks_exact(16) {
            let (p, n, uv, glass) = tube::vertex(v, unit, crate::room::FOOT);
            self.point(p, n, uv, if glass { TUBE } else { HERITAGE }, WHITE);
        }
        Some(())
    }

    // Thin screen-printed ink, in device metres. The bezel turns with the TV,
    // while hi-fi components stay attached to their own cabinet transform.
    fn imprint(&mut self, [x, y, face]: V, width: f32, finish: f32, substrate: u32) {
        // The base colour is the actual finish under partially covered
        // pixels. Both inks share the same artwork and periwinkle waves.
        let [r, g, b] = tint(substrate);
        let origin = if 0.213 * r + 0.715 * g + 0.072 * b > 0.5 {
            780.
        } else {
            12.
        };
        for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]] {
            self.point(
                [
                    x + (u - 0.5) * width,
                    y + (0.5 - v) * width * (96. / 360.),
                    face + 0.00012,
                ],
                [0., 0., 1.],
                [(origin + u * 360.) / 1152., (144. + v * 96.) / 384.],
                finish,
                substrate,
            );
        }
    }

    fn oled(&mut self, ratio: f32) {
        // The OLED occupies the same wall span for every programme. The
        // lower edge of a 16:9 panel clears the console and its diffuser.
        let w = 1.67;
        let h = w / ratio.max(16. / 9.);
        self.block(
            [0., 0.556, 0.],
            [w + 0.024, h + 0.024, 0.032],
            METAL,
            0x292932,
        );
        self.front([0., 0.5535, 0.017], w + 0.013, h + 0.018, SOLID, 0x040506);
        self.plane = [0., 0.556, 0.018, w, h];
        self.strip = [0.556, -0.020, w - 0.032, h - 0.032];
        self.front([0., 0.556, 0.018], w, h, SCREEN, WHITE);
        // Fixed diffuser on the console top (y=.661) at the wall reveal.
        // Keep the light outside the baked mesh and independent of panel size.
        self.block(
            [0., 0.666 - 0.722, -1.669 + 1.59],
            [2.17, 0.010, 0.015],
            56.,
            WHITE,
        );
        self.imprint([0., 0.556 - h * 0.5 - 0.00575, 0.017], 0.038, 12., 0x040506);
        self.rear([0., 0.556, -0.016], w, h);
    }
    pub fn build(
        kit: &Kit,
        kind: usize,
        screen: bool,
        ratio: f32,
        record: bool,
        model: &[u8],
        id: usize,
    ) -> Option<Self> {
        let mut mesh = Self::default();
        if id == 0 {
            mesh.detail = Some(detail::Detail::default());
        }
        mesh.interior(id, &kit.forms);
        // Only inflate the selected room. Bound expansion by the actual
        // number of vertices, never by a number supplied by the download.
        if mesh.detail.is_none() {
            mesh.receivers = mesh.count() as usize;
        }
        let count = mesh.receivers;
        let target = count * 6 + 64 * 10;
        let light =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(kit.lights.get(id)?, target)
                .ok()?;
        if light.len() != target {
            return None;
        }
        // Expand one byte per receiver into six angular weights and
        // a direct fraction and RGB path reflectance. Candle light is independent.
        let (gains, directional) = light.split_at(count * 5);
        let (table, labels) = directional.split_at(64 * 10);
        let mut lights = vec![[0u8; 16]; count];
        for (i, (v, &label)) in lights.iter_mut().zip(labels).enumerate() {
            let index = usize::from(label) * 10;
            for channel in 0..4 {
                v[channel] = gains[channel * count + i];
            }
            v[11] = gains[4 * count + i];
            let profile = table.get(index..index + 10)?;
            v[4..11].copy_from_slice(&profile[..7]);
            v[12..15].copy_from_slice(&profile[7..]);
        }
        if let Some(bytes) = kit.fixtures {
            mesh.bank = fixtures::Bank::read(bytes, id, &mut lights).unwrap_or_default();
        }
        mesh.light_mesh(&lights)?;
        if matches!(id, 2 | 5) {
            // Widen the compact interior once before adding city geometry.
            mesh.indices = mesh
                .indices
                .chunks_exact(2)
                .flat_map(|p| [p[0], p[1], 0, 0])
                .collect();
            if id == 5 {
                mesh.table_detail();
            }
            let interior = mesh.indices.len();
            mesh.waterfront(id, kit.bay)?;
            mesh.mirror_start = (mesh.indices.len() / 4) as u32;
            if id == 5 {
                // Reproject the actual bouquet, vessels, books and flame.
                // Skip the two reflecting surfaces themselves and the city.
                for offset in (0..interior).step_by(12) {
                    let index =
                        u32::from_le_bytes(mesh.indices[offset..offset + 4].try_into().ok()?);
                    let vertex = &mesh.data[index as usize * STRIDE..];
                    let finish =
                        (f32::from_le_bytes(vertex[44..48].try_into().ok()?) * 255.).round() as u8;
                    if f32::from_le_bytes(vertex[32..36].try_into().ok()?) == 52.
                        && matches!(finish, 151..=158 | 161..=167 | 169..=170)
                    {
                        mesh.indices.extend_from_within(offset..offset + 12);
                    }
                }
            }
        }
        mesh.split = mesh.count();
        if era(screen, kind) != id {
            return None;
        }
        // A room owns one physical rig. Moving to the hi-fi does not swap
        // cabinets, textures, transport or lighting.
        match id {
            0 => mesh.vintage(model)?,
            1 => mesh.parlor(record),
            4 => mesh.projection(ratio),
            5 => mesh.oled(ratio),
            _ => mesh.display(id, ratio),
        }
        if let Some(receiver) = Receiver::for_room(id).filter(|_| id != 1) {
            mesh.stereo(kit, id, receiver, record)?;
        }
        if let Some(pack) = kit.fixtures {
            // A legacy light map or a topology change can use the analytic fallback.
            let _ =
                fixtures::Bank::equipment(pack, id, &mut mesh.data[mesh.split as usize * STRIDE..]);
        }
        mesh.actor = mesh.count();
        mesh.listener();
        Some(mesh)
    }
    // Shared low-poly geometry, instanced once for each remote listener.
    fn listener(&mut self) {
        let mut form = |center: V, r: V, m: f32, c: u32| {
            for j in 0..9 {
                for i in 0..14 {
                    for (dx, dy) in [(0, 0), (0, 1), (1, 0), (1, 0), (0, 1), (1, 1)] {
                        let u = (i + dx) as f32 / 14.;
                        let v = (j + dy) as f32 / 9.;
                        let (s, b) = (std::f32::consts::TAU * u).sin_cos();
                        let (z, w) = (std::f32::consts::PI * (v - 0.5)).sin_cos();
                        let n = [s * w, z, b * w];
                        let d = std::array::from_fn(|a| r[a] * n[a]);
                        self.point(at(center, d), n, [u, v], m, c);
                    }
                }
            }
        };
        form([0., 1.28, 0.], [0.116, 0.152, 0.129], 22., 0x282733);
        form([0., 1.29, -0.072], [0.115, 0.066, 0.082], 35., WHITE);
        form([0., 0.92, 0.], [0.207, 0.299, 0.14], 35., WHITE);
        for k in [-1., 1.] {
            form([k * 0.126, 1.292, 0.], [0.039, 0.076, 0.062], 35., WHITE);
            form([k * 0.201, 0.876, 0.], [0.054, 0.241, 0.066], 22., 0x42404c);
            form([k * 0.086, 0.401, 0.], [0.082, 0.39, 0.089], 22., 0x252839);
            form(
                [k * 0.088, 0.064, -0.025],
                [0.081, 0.054, 0.124],
                22.,
                0x26232b,
            );
        }
    }
}

// Retain the authored table topology alongside its subdivided close-up mesh.
// Each triangle references the original, fully lit vertex buffer. The same
// topology is used for the object and its reflection throughout a gesture.
#[derive(Default)]
pub struct DrawPlan {
    main: Vec<Chunk>,
    reflection: Vec<Chunk>,
}
struct Chunk {
    range: std::ops::Range<u32>,
    // Some batches move in the shader (ships, stars, drapes). Never reject
    // them using their undeformed positions.
    bounds: Option<[V; 2]>,
    detail: Option<bool>,
}
impl Mesh {
    pub fn draw_plan(&self) -> (DrawPlan, std::borrow::Cow<'_, [u8]>) {
        let mut plan = DrawPlan::default();
        let mut bytes = std::borrow::Cow::Borrowed(self.indices.as_slice());
        let width = if self.mirror_start == 0 { 2 } else { 4 };
        let end = (bytes.len() / width) as u32;
        let split = if width == 4 { self.mirror_start } else { end };
        let append = |chunks: &mut Vec<Chunk>,
                      region: std::ops::Range<u32>,
                      detail: Option<bool>,
                      reflected: bool| {
            for (number, part) in self.indices
                [region.start as usize * width..region.end as usize * width]
                .chunks(3 * 1024 * width)
                .enumerate()
            {
                let start = region.start + (number as u32) * 3 * 1024;
                let mut bounds = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
                let fixed = part.chunks_exact(width).all(|idx| {
                    let id = if width == 4 {
                        u32::from_le_bytes(idx.try_into().unwrap()) as usize
                    } else {
                        u16::from_le_bytes(idx.try_into().unwrap()) as usize
                    };
                    let vertex = &self.data[id * STRIDE..][..STRIDE];
                    let value = |k: usize| f32::from_le_bytes(vertex[k..k + 4].try_into().unwrap());
                    if value(32) != 52. {
                        return false;
                    }
                    for axis in 0..3 {
                        let v = value(axis * 4);
                        bounds[0][axis] = bounds[0][axis].min(v);
                        bounds[1][axis] = bounds[1][axis].max(v);
                    }
                    true
                });
                chunks.push(Chunk {
                    range: start..start + (part.len() / width) as u32,
                    // The shader reflects these positions before projection.
                    bounds: (fixed && !reflected).then_some(bounds),
                    detail,
                });
            }
        };
        if self.cage.is_empty() {
            append(&mut plan.main, 0..split, None, false);
            append(&mut plan.reflection, split..end, None, true);
        } else {
            let fine = self.curved.clone();
            // table_detail writes the refined pieces last, all reflective.
            let reflected = end - (fine.end - fine.start);
            debug_assert_eq!(
                &self.indices[fine.start as usize * 4..fine.end as usize * 4],
                &self.indices[reflected as usize * 4..]
            );
            append(&mut plan.main, 0..fine.start, None, false);
            append(&mut plan.main, fine.clone(), Some(true), false);
            append(&mut plan.reflection, split..reflected, None, true);
            append(&mut plan.reflection, reflected..end, Some(true), true);
            bytes.to_mut().extend_from_slice(&self.cage);
            for list in [&mut plan.main, &mut plan.reflection] {
                list.push(Chunk {
                    range: end..(bytes.len() / 4) as u32,
                    bounds: None,
                    detail: Some(false),
                });
            }
            append(&mut plan.main, fine.end..split, None, false);
        }
        (plan, bytes)
    }
}

impl DrawPlan {
    /// Reject a fixed batch only when all eight corners are beyond the same
    /// clip plane. Merging consecutive ranges keeps draw-call counts small.
    pub fn visible(
        &self,
        reflected: bool,
        moving: bool,
        projection: &[f32],
        view: &[f32],
        eye: V,
        mut draw: impl FnMut(std::ops::Range<u32>),
    ) {
        let chunks = if reflected {
            &self.reflection
        } else {
            &self.main
        };
        let mut run = 0..0;
        for chunk in chunks {
            if chunk.detail == Some(moving) {
                continue;
            }
            if let Some([lo, hi]) = chunk.bounds {
                let mut mask = 31u8;
                for j in 0..8 {
                    let p: V = std::array::from_fn(|k| {
                        if j & (1 << k) == 0 {
                            lo[k] - 0.04
                        } else {
                            hi[k] + 0.04
                        }
                    });
                    let coord = |i: usize| {
                        (p[0] - eye[0]) * view[i]
                            + (p[1] - eye[1]) * view[i + 4]
                            + (p[2] - eye[2]) * view[i + 8]
                            + view[i + 12]
                    };
                    let (x, y, z) = (coord(0), coord(1), coord(2));
                    let clip = |i: usize| {
                        projection[i] * x
                            + projection[i + 4] * y
                            + projection[i + 8] * z
                            + projection[i + 12]
                    };
                    let (x, y, w) = (clip(0), clip(1), clip(3));
                    mask &= (x < -w) as u8
                        | ((x > w) as u8) << 1
                        | ((y < -w) as u8) << 2
                        | ((y > w) as u8) << 3
                        | ((w <= 0.) as u8) << 4;
                    if mask == 0 {
                        break;
                    }
                }
                if mask != 0 {
                    continue;
                }
            }
            if run.end != chunk.range.start {
                if !run.is_empty() {
                    draw(run.clone());
                }
                run.start = chunk.range.start;
            }
            run.end = chunk.range.end;
        }
        if !run.is_empty() {
            draw(run.clone());
        }
    }
}
