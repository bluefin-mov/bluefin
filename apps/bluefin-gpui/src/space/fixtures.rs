//! Linear mixture of individually traced room lights. Slot zero is the
//! house dimmer alone (moving case, guests, or an older asset pack).
pub const PROFILES: usize = 96;
pub const COUNTS: [usize; 6] = [12, 12, 6, 17, 30, 6];
pub type Palette = [[f32; 4]; PROFILES + 1];

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Bulb {
    pub color: Option<u32>,
    pub kelvin: u16,
    // Zero-initialised defaults follow the main room controls.
    pub dimmed: u8,
}
pub type Settings = [Bulb; 30];

impl Bulb {
    pub fn rgb(self, master: [f32; 4]) -> [f32; 3] {
        if self.kelvin != 0 {
            // Approximate black-body chromaticity, converted to display RGB.
            let t = f32::from(self.kelvin.clamp(1800, 9000)) / 100.;
            let r = if t <= 66. {
                255.
            } else {
                329.69873 * (t - 60.).powf(-0.133205)
            };
            let g = if t <= 66. {
                99.4708 * t.ln() - 161.11957
            } else {
                288.12216 * (t - 60.).powf(-0.075515)
            };
            let b = if t >= 66. {
                255.
            } else if t <= 19. {
                0.
            } else {
                138.51773 * (t - 10.).ln() - 305.0448
            };
            [r, g, b].map(|v| (v / 255.).clamp(0., 1.))
        } else if let Some(rgb) = self.color {
            [16, 8, 0].map(|s| ((rgb >> s) & 255) as f32 / 255.)
        } else {
            [master[0], master[1], master[2]]
        }
    }
}

#[path = "power.rs"]
mod power;
pub use power::PowerFade;

#[derive(Default)]
pub struct FixtureFades {
    bulbs: [PowerFade; 30],
}
impl FixtureFades {
    pub fn step(&mut self, now: f64, target: Settings) -> (Settings, bool) {
        let mut active = false;
        let mut output = target;
        for (index, bulb) in output.iter_mut().enumerate() {
            let (level, moving) = self.bulbs[index].step(now, f32::from(bulb.dimmed.min(100)));
            bulb.dimmed = level.round().clamp(0., 100.) as u8;
            active |= moving;
        }
        (output, active)
    }
}

#[derive(Clone, Default)]
pub struct Bank {
    weights: Vec<u8>,
    count: usize,
}
impl Bank {
    // BFL1 carries room receivers. BFL2 appends an independently compressed
    // equipment field per room. BFL3 includes the rigid television housing,
    // dials and mounting hardware in the exported receiver order.
    fn fields(pack: &[u8], room: usize) -> Option<(&[u8], &[u8])> {
        let stereo = pack.starts_with(b"BFL2") || pack.starts_with(b"BFL3");
        let mut rest = if stereo {
            &pack[4..]
        } else {
            pack.strip_prefix(b"BFL1")?
        };
        let mut audio = &[][..];
        let mut chunk = None;
        for i in 0..COUNTS.len() * if stereo { 2 } else { 1 } {
            let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
            let (block, tail) = rest.get(4..)?.split_at_checked(n)?;
            rest = tail;
            if i == room {
                chunk = Some(block);
            } else if i == COUNTS.len() + room {
                audio = block;
            }
        }
        rest.is_empty().then_some((chunk?, audio))
    }

    pub(super) fn equipment(pack: &[u8], room: usize, vertices: &mut [u8]) -> Option<()> {
        let (_, field) = Self::fields(pack, room)?;
        if field.is_empty() {
            return None;
        }
        let cases = pack.starts_with(b"BFL3");
        let fixed = |v: &[u8]| {
            let finish = f32::from_le_bytes(v[32..36].try_into().unwrap()) as usize;
            matches!(finish, 84..=89 | 91..=102 | 104)
                || (cases && matches!(finish, 12..=16 | 22 | 29 | 30 | 56))
        };
        let len = vertices
            .chunks_exact(super::STRIDE)
            .filter(|v| fixed(v))
            .count();
        let size = 256 * 6 + len;
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(field, size).ok()?;
        if raw.len() != size {
            return None;
        }
        let (rows, ids) = raw.split_at(256 * 6);
        if rows
            .chunks_exact(6)
            .any(|v| !(1..=PROFILES as u8).contains(&v[5]))
        {
            return None;
        }
        for (v, &id) in vertices
            .chunks_exact_mut(super::STRIDE)
            .filter(|v| fixed(v))
            .zip(ids)
        {
            let entry = &rows[usize::from(id) * 6..];
            v[48..52].copy_from_slice(&entry[..4]);
            v[59] = entry[4];
            v[63] = entry[5];
        }
        Some(())
    }

    pub fn read(pack: &[u8], room: usize, points: &mut [[u8; 16]]) -> Option<Self> {
        let count = *COUNTS.get(room)?;
        let (&bulbs, data) = Self::fields(pack, room)?.0.split_first()?;
        if bulbs as usize != count {
            return None;
        }
        let len = points.len() + PROFILES * count;
        let mut weights =
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, len).ok()?;
        if weights.len() != len {
            return None;
        }
        let ids = &weights[PROFILES * count..];
        if ids.iter().any(|&id| id as usize >= PROFILES) {
            return None;
        }
        for (v, id) in points.iter_mut().zip(ids) {
            v[15] = id + 1;
        }
        weights.truncate(PROFILES * count);
        Some(Self { weights, count })
    }
    // The fourth fixture in the Den has a patterned shade. Keep its traced
    // fraction separate so its filter cannot darken a neighbouring light.
    pub fn pendant_shares(&self) -> [f32; PROFILES] {
        let mut shares = [0.; PROFILES];
        if self.count >= 4 {
            for (share, row) in shares.iter_mut().zip(self.weights.chunks_exact(self.count)) {
                let total = row.iter().map(|&w| u32::from(w)).sum::<u32>();
                *share = f32::from(row[3]) / total.max(1) as f32;
            }
        }
        shares
    }

    pub fn palette(&self, master: [f32; 4], bulbs: &Settings) -> Palette {
        let mut palette = [master; PROFILES + 1];
        if self.count == 0 || bulbs[..self.count].iter().all(|b| *b == Bulb::default()) {
            return palette;
        }
        let mut sources = [[0.; 4]; 30];
        for (b, src) in bulbs.iter().zip(&mut sources).take(self.count) {
            let power = 1. - f32::from(b.dimmed.min(100)) / 100.;
            let [r, g, b] = b.rgb(master).map(|v| v * v * power);
            *src = [r, g, b, power];
        }
        for (out, row) in palette[1..]
            .iter_mut()
            .zip(self.weights.chunks_exact(self.count))
        {
            let mut energy = [0.; 4];
            let mut total = 0.;
            for (&w, src) in row.iter().zip(&sources) {
                let weight = f32::from(w);
                total += weight;
                for j in 0..4 {
                    energy[j] += weight * src[j];
                }
            }
            // Preserve radiant power in the blend. The original shader
            // expects a display colour with brightness stored separately.
            if total > 0. {
                let intensity = energy[3];
                for j in 0..3 {
                    out[j] = (energy[j] / intensity.max(1e-8)).sqrt();
                }
                out[3] = master[3] * intensity / total;
            }
        }
        palette
    }
}

pub fn names(id: usize) -> &'static [&'static str] {
    match id {
        0 => &[
            "Ceiling globe",
            "Reading lamp",
            "Brass dome",
            "Stained glass pendant",
            "Record shelf",
            "Sideboard lamp",
            "Hall pendant",
            "Mirror pendant",
            "Hall console",
            "Dining shelves",
            "Left sconce",
            "Right sconce",
        ],
        1 => &[
            "Pendant 1",
            "Pendant 2",
            "Pendant 3",
            "Pendant 4",
            "Pendant 5",
            "Front lamp",
            "Rear lamp",
            "Front left",
            "Rear left",
            "Front right",
            "Rear right",
            "Fireplace",
        ],
        2 => &[
            "Ceiling",
            "Floor lamp",
            "Reading lamp",
            "Left wall",
            "Right wall",
            "Dining pendant",
        ],
        3 => &[
            "Front left",
            "Rear left",
            "Ceiling left",
            "Front right",
            "Rear right",
            "Ceiling right",
            "Left wall 1",
            "Left wall 2",
            "Left wall 3",
            "Right wall 1",
            "Right wall 2",
            "Right wall 3",
            "Table votive",
            "Gallery downlight",
            "Gallery shelves",
            "Reading downlight",
            "Reading shelves",
        ],
        4 => &[
            "Front left",
            "Rear left outer",
            "Rear left inner",
            "Left step 1",
            "Left step 2",
            "Left step 3",
            "Left step 4",
            "Left step 5",
            "Left ceiling 1",
            "Left ceiling 2",
            "Left ceiling 3",
            "Left ceiling 4",
            "Front right",
            "Rear right outer",
            "Rear right inner",
            "Right step 1",
            "Right step 2",
            "Right step 3",
            "Right step 4",
            "Right step 5",
            "Right ceiling 1",
            "Right ceiling 2",
            "Right ceiling 3",
            "Right ceiling 4",
            "Left sconce 1",
            "Left sconce 2",
            "Left sconce 3",
            "Right sconce 1",
            "Right sconce 2",
            "Right sconce 3",
        ],
        _ => &[
            "Front left",
            "Rear left",
            "Front right",
            "Rear right",
            "Reading lamp",
            "Plant uplight",
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PACK: &[u8] = include_bytes!("../../assets/cabinets/fixtures.bin");
    #[test]
    fn every_control_has_a_traced_path_in_the_shipped_room() {
        let kit = super::super::Kit::read(include_bytes!("../../assets/cabinets/furnishings.bin"))
            .unwrap();
        for (room, count) in COUNTS.into_iter().enumerate() {
            assert_eq!(names(room).len(), count);
            let size = miniz_oxide::inflate::decompress_to_vec_zlib(kit.lights[room])
                .unwrap()
                .len();
            let mut points = vec![[0; 16]; (size - 640) / 6];
            let bank = Bank::read(PACK, room, &mut points).unwrap();
            let mut bulbs = Settings::default();
            if room == 0 {
                let shares = bank.pendant_shares();
                assert_eq!(shares[3], 1.);
                assert_eq!(shares[0], 0.);
                let mut only_pendant = Settings::default();
                for (j, bulb) in only_pendant.iter_mut().enumerate() {
                    bulb.dimmed = if j == 3 { 0 } else { 100 };
                }
                let isolated = bank.palette([1.; 4], &only_pendant);
                for (i, fraction) in shares.iter().enumerate() {
                    assert!((isolated[i + 1][3] - fraction).abs() < 1e-5);
                }
            }
            let base = [1., 0.85, 0.6, 0.7];
            assert_eq!(bank.palette(base, &bulbs), [base; PROFILES + 1]);
            for bulb in &mut bulbs {
                bulb.dimmed = 100;
            }
            assert!(bank.palette(base, &bulbs)[1..].iter().all(|c| c[3] == 0.));
            for i in 0..count {
                bulbs[i] = Bulb {
                    color: Some(0x00ff00),
                    ..Default::default()
                };
                let colors = bank.palette(base, &bulbs);
                assert_eq!(colors[0], base);
                assert_eq!(&colors[i + 1][..3], &[0., 1., 0.]);
                assert!((colors[i + 1][3] - 0.7).abs() < 1e-6);
                assert!(points.iter().any(|p| colors[p[15] as usize][3] > 0.));
                bulbs[i].dimmed = 100;
            }
            assert!(Bank::read(&PACK[..PACK.len() - 1], room, &mut points).is_none());
            assert!(Bank::read(PACK, room, &mut points[1..]).is_none());
        }
    }

    #[test]
    fn color_mixtures_conserve_power_and_respect_the_master_dimmer() {
        let mut bank = Bank {
            weights: vec![1, 1],
            count: 2,
        };
        let mut lamps = Settings::default();
        lamps[0].color = Some(0xff0000);
        lamps[1].color = Some(0x0000ff);
        let mixed = bank.palette([1., 1., 1., 0.5], &lamps)[1];
        assert!((mixed[0].powi(2) + mixed[2].powi(2) - 1.).abs() < 0.00001);
        assert_eq!(mixed[3], 0.5);
        lamps[0].dimmed = 100;
        assert_eq!(
            bank.palette([1., 1., 1., 0.5], &lamps)[1],
            [0., 0., 1., 0.25]
        );
        bank.weights = vec![0, 1];
        assert_eq!(bank.palette([1., 1., 1., 0.], &lamps)[1][3], 0.);
    }
}

// Preserve individual light directions for the glossy BRDF. The weighted
// vertex palette alone cannot locate a reflection or reproduce a coloured
// highlight. Cache immutable positions and radii once per visited room.
pub const GLOSS_LIGHTS: usize = 30;
type SourceList = [[f32; 4]; GLOSS_LIGHTS];
pub fn specular(
    room: usize,
    master: [f32; 4],
    controls: &Settings,
) -> (&'static SourceList, SourceList) {
    use std::sync::OnceLock;
    static SETS: [OnceLock<(SourceList, [f32; GLOSS_LIGHTS])>; 6] = [const { OnceLock::new() }; 6];
    let (positions, weights) = SETS[room].get_or_init(|| {
        let mut positions = [[0.; 4]; GLOSS_LIGHTS];
        let mut weights = [0.; GLOSS_LIGHTS];
        let mut count = 0;
        let length = |v: [f32; 3]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
        for e in super::emitters::sources(room)
            .into_iter()
            .filter(|e| e.channel == 0)
        {
            // Equal projected area disk. glint() integrates the apparent
            // solid angle, so convert flux to radiance per unit area here.
            let area = length(e.x) * length(e.y);
            let [x, y, z] = e.p;
            positions[count] = [x, y, z, (area / std::f32::consts::PI).sqrt()];
            weights[count] = e.power / (area * std::f32::consts::PI);
            count += 1;
        }
        assert_eq!(count, COUNTS[room]);
        (positions, weights)
    });
    let mut energy = [[0.; 4]; GLOSS_LIGHTS];
    if master[3] > 0. {
        for j in 0..COUNTS[room] {
            let bulb = controls[j];
            let power = master[3] * (1. - f32::from(bulb.dimmed.min(100)) / 100.) * weights[j];
            let [r, g, b] = bulb.rgb(master).map(|x| x * x * power);
            energy[j] = [r, g, b, 0.];
        }
    }
    (positions, energy)
}

#[cfg(test)]
mod fade_tests {
    use super::*;
    #[test]
    fn power_changes_take_one_second_and_reverse_from_current_level() {
        let mut fade = PowerFade::default();
        assert_eq!(fade.step(0., 1.), (1., false));
        assert_eq!(fade.step(10., 0.), (1., true));
        assert_eq!(fade.step(510., 0.), (0.5, true));
        assert_eq!(fade.step(1010., 0.), (0., false));
        assert_eq!(fade.step(1100., 1.), (0., true));
        assert_eq!(fade.step(1600., 1.), (0.5, true));
        assert_eq!(fade.step(1600., 0.), (0.5, true));
        assert_eq!(fade.step(2100., 0.), (0.25, true));
        assert_eq!(fade.step(2600., 0.), (0., false));
        fade.reset(0.35);
        assert_eq!(fade.step(3000., 0.), (0.35, true));
        assert_eq!(fade.step(4000., 0.), (0., false));
    }
    #[test]
    fn all_room_fixtures_and_groups_fade_without_changing_their_colors() {
        for count in COUNTS {
            let mut fade = FixtureFades::default();
            let mut target = [Bulb {
                color: Some(0x806040),
                kelvin: 0,
                dimmed: 0,
            }; 30];
            assert!(!fade.step(0., target).1);
            for bulb in target.iter_mut().take(count) {
                bulb.dimmed = 100;
            }
            assert!(fade.step(10., target).1);
            let (middle, active) = fade.step(510., target);
            assert!(active);
            for (i, bulb) in middle.iter().enumerate() {
                assert_eq!(bulb.dimmed, if i < count { 50 } else { 0 });
                assert_eq!(bulb.color, Some(0x806040));
            }
            let (final_bulbs, moving) = fade.step(1010., target);
            assert!(final_bulbs == target && !moving);
            target[0].dimmed = 20;
            assert!(fade.step(1200., target).1);
            assert_eq!(fade.step(1700., target).0[0].dimmed, 60);
            assert_eq!(fade.step(2200., target).0[0].dimmed, 20);
        }
    }
}
