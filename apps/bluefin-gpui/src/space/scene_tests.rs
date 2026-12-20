//! Compile the actual browser geometry and validate every supported combination.
#![allow(dead_code)]
#[path = "geometry.rs"]
mod geometry;
#[path = "lounge.rs"]
mod lounge;
#[path = "show.rs"]
mod show;
use geometry::{Kit, Mesh, STRIDE};
const SCENE: &[u8] = include_bytes!("../../assets/cabinets/furnishings.bin");
const MODEL: &[u8] = include_bytes!("../../assets/cabinets/heritage.bin");
fn float(v: &[u8]) -> f32 {
    f32::from_le_bytes(v[..4].try_into().unwrap())
}

#[test]
fn decoded_media_and_all_receiver_variants_share_valid_walkable_geometry() {
    let kit = Kit::read(SCENE).unwrap();
    let mut seen = [false; 6];
    for screen in [false, true] {
        for kind in 0..if screen { 11 } else { 10 } {
            let id = if screen && kind == 10 {
                5
            } else {
                geometry::era(screen, kind)
            };
            let mesh = Mesh::build(&kit, kind, screen, 16. / 9., !screen, MODEL, id).unwrap();
            assert!(mesh.actor > mesh.split && mesh.count() > mesh.actor);
            if screen {
                assert!(mesh.plane[3] > 0. && mesh.plane[4] > 0.);
            }
            assert_eq!(
                mesh.receivers * 6 + 640,
                miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
                    kit.lights[id],
                    65536 * 6 + 640
                )
                .unwrap()
                .len()
            );
            assert!(mesh.receivers <= 65536);
            if matches!(id, 0 | 2 | 5) {
                assert!(mesh.split as usize > mesh.receivers);
                assert_eq!(mesh.indices.len() % 12, 0);
                assert!(mesh.mirror_start > 0 && mesh.mirror_start % 3 == 0);
                if id == 0 {
                    assert!(mesh.split as usize > mesh.receivers * 2);
                    assert!(mesh.indices.len() > mesh.mirror_start as usize * 4);
                } else {
                    assert_eq!(mesh.indices.len(), mesh.mirror_start as usize * 4);
                }
                for i in mesh.indices.chunks_exact(4) {
                    assert!(u32::from_le_bytes(i.try_into().unwrap()) < mesh.split as u32);
                }
            } else {
                assert_eq!(mesh.mirror_start, 0);
                assert_eq!(mesh.receivers, mesh.split as usize);
                assert_eq!(mesh.indices.len() % 6, 0);
                for i in mesh.indices.chunks_exact(2) {
                    assert!((u16::from_le_bytes([i[0], i[1]]) as i32) < mesh.split);
                }
            }
            assert!(
                mesh.data
                    .chunks_exact(STRIDE)
                    .all(|v| v[..48].chunks_exact(4).all(|x| float(x).is_finite()))
            );
            let vertices = || mesh.data.chunks_exact(STRIDE).take(mesh.split as usize);
            for axis in 0..3 {
                assert!(vertices().any(|v| float(&v[12 + axis * 4..]) > 0.99));
                assert!(vertices().any(|v| float(&v[12 + axis * 4..]) < -0.99));
            }
            if id == 5 {
                let mut depths = vertices()
                    .filter(|v| float(&v[32..]) == 53.)
                    .map(|v| float(v).to_bits())
                    .collect::<Vec<_>>();
                depths.sort_unstable();
                depths.dedup();
                assert!(depths.len() > 20);
            }
            seen[id] = true;
        }
    }
    assert!(seen.iter().all(|b| *b));
}

#[test]
fn reject_truncated_lighting_or_out_of_range_blender_indices() {
    let mut kit = Kit::read(SCENE).unwrap();
    let lengths = kit.lights.iter().map(|s| s.len()).sum::<usize>();
    kit.lights[0] = &[];
    assert!(Mesh::build(&kit, 0, true, 1., false, MODEL, 0).is_none());
    let (_, _, _, _, _, _, forms, _) = crate::cabinets::room_pack(SCENE).unwrap();
    let mut corrupted = SCENE.to_vec();
    let start = SCENE.len() - forms.len() - lengths - 24;
    let first = start + 4 + 9 * u16::from_le_bytes([forms[0], forms[1]]) as usize;
    corrupted[first..first + 2].fill(255);
    assert!(Kit::read(&corrupted).is_none());
}

#[test]
fn outside_light_uses_the_local_clock_and_keeps_night_and_day_distinct() {
    use geometry::{sun, zone};
    let clock = |hour| sun(80, 365, hour * 60, 0, None);
    for hour in 0..24 {
        let sky = clock(hour);
        assert!((sky[4..7].iter().map(|f| f * f).sum::<f32>() - 1.).abs() < 1e-5);
        assert_eq!(sky[4], sky[3]);
    }
    assert!(clock(0)[5] < 0. && clock(12)[5] > 0.);
    assert_eq!(clock(0)[0], 0.);
    assert_eq!(clock(12)[0], 1.);
    assert!(clock(6)[1] > 0. && clock(6)[3] > 0. && clock(18)[3] < 0.);
    assert!(clock(6)[0] < clock(7)[0] && clock(17)[0] > clock(18)[0]);
    assert!(sun(80, 365, 331, 0, None)[2] > 0.8);
    assert_eq!(zone("US/Eastern"), zone("America/New_York"));
    assert_eq!(zone("Asia/Katmandu"), Some([27.7, 85.3]));
    assert_eq!(zone("Etc/Unknown"), None);
    let arctic = zone("Arctic/Longyearbyen").unwrap();
    assert!(sun(172, 365, 0, 120, Some(arctic))[0] > 0.25);
    assert_eq!(sun(355, 365, 720, 60, Some(arctic))[0], 0.);
    let city = zone("America/New_York");
    // A change of legal clock time must leave the same sun direction.
    assert!((sun(90, 365, 420, -240, city)[3] - sun(90, 365, 360, -300, city)[3]).abs() < 0.002);
}

#[test]
fn phosphor_is_on_the_crowned_faceplate_for_all_tubes() {
    let kit = Kit::read(SCENE).unwrap();
    for kind in [0, 5, 6, 7, 8] {
        for ratio in [4. / 3., 16. / 9., 2.39, 9. / 16.] {
            let mesh = Mesh::build(
                &kit,
                kind,
                true,
                ratio,
                false,
                MODEL,
                geometry::era(true, kind),
            )
            .unwrap();
            let tube = mesh
                .data
                .chunks_exact(STRIDE)
                .filter(|v| float(&v[32..]) == 26.);
            let mut near = f32::NEG_INFINITY;
            let mut far = f32::INFINITY;
            let mut shift = 0f32;
            for v in tube {
                near = near.max(float(&v[8..]));
                far = far.min(float(&v[8..]));
                for j in [24, 28] {
                    let offset = float(&v[j..]) - 0.5;
                    let beam = float(&v[j + 12..]) - 0.5;
                    assert!(beam * offset >= -1e-6);
                    shift = shift.max((beam - offset).abs());
                }
            }
            assert!((near - mesh.plane[2]).abs() < 0.001);
            assert!(near - far > 0.03 * mesh.plane[3].min(mesh.plane[4]));
            assert!((0.003..0.05).contains(&shift));
        }
    }
}

#[test]
fn both_loudspeakers_have_recessed_cones_and_separate_finish_groups() {
    let kit = Kit::read(SCENE).unwrap();
    let mesh = Mesh::build(&kit, 10, true, 16. / 9., false, MODEL, 5).unwrap();
    for side in [-1., 1.] {
        let group = |code: u8| {
            mesh.data
                .chunks_exact(STRIDE)
                .take(mesh.split as usize)
                .filter(move |v| {
                    float(v) * side > 0. && (float(&v[44..]) * 255.).round() as u8 == code
                })
        };
        for code in 208..=212 {
            assert!(group(code).next().is_some());
        }
        for center in [0.7685, 0.9995, 1.2305] {
            let driver = |code| group(code).filter(move |v| (float(&v[4..]) - center).abs() < 0.1);
            let depth = |v: &[u8]| float(&v[8..]);
            assert!(driver(209).any(|v| depth(v) < -1.36));
            assert!(driver(210).any(|v| depth(v) > -1.344));
            assert!(driver(211).any(|v| depth(v) > -1.348));
        }
    }
}

#[test]
fn penthouse_sightlines_meet_the_surveyed_bank() {
    // Intersect actual packed terrain edges. Testing for nearby vertices
    // alone cannot detect triangles cutting across a bend in the Hudson.
    let map = include_bytes!("../../assets/harbor.bin");
    let count = u16::from_le_bytes([map[0], map[1]]) as usize;
    let (points, indices) = map[2..].split_at(7 * count);
    let vertex = |id: usize| &points[id * 7..][..7];
    assert_eq!(indices.len() % 6, 0);
    // Bearings from the seat and first landfall in metres, sampled from
    // the unreduced TIGER/Line water boundaries. The close pair straddles
    // a pier. Liberty Island is drawn by its own mesh.
    for (heading, expected) in [
        (4.4_f64, 1276.),
        (9.4, 1394.),
        (13.54, 2565.),
        (13.56, 8813.),
        (18.5, 12391.),
        (28., 4022.),
        (44.22, 2221.),
        (67.5, 1976.),
        (84., 3208.),
        (247., 3272.),
        (248.5, 2982.),
    ] {
        let (s, c) = (heading - 36.5).to_radians().sin_cos();
        let mut nearest = f64::INFINITY;
        for tri in indices.chunks_exact(6) {
            let corners =
                [0, 2, 4].map(|i| vertex(u16::from_le_bytes([tri[i], tri[i + 1]]) as usize));
            if corners[0][6] != 0 {
                continue;
            }
            let projected = corners.map(|p| {
                let x = f64::from(i16::from_le_bytes([p[0], p[1]]));
                let z = f64::from(i16::from_le_bytes([p[4], p[5]]));
                (-x * c - z * s, z * c - x * s)
            });
            for i in 0..3 {
                let (a, u) = projected[i];
                let (b, v) = projected[(i + 1) % 3];
                if (u < 0.) != (v < 0.) {
                    let range = a + (b - a) * u / (u - v);
                    if range > 0. {
                        nearest = nearest.min(range);
                    }
                }
            }
        }
        assert!(
            (nearest - expected).abs() < 25.,
            "bearing {heading} reached {nearest} m"
        );
    }
}

#[test]
fn skyline_profiles_survive_compaction() {
    let bytes = include_bytes!("../../assets/skyline.bin");
    assert_eq!(bytes.len() % 10, 0);
    let mut seen = std::collections::HashSet::new();
    let mut profiles = [0; 25];
    for row in bytes.chunks_exact(10) {
        assert!(seen.insert(&row[..9]), "overlapping duplicate building");
        profiles[row[9] as usize] += 1;
    }
    assert_eq!(profiles[0], 0);
    assert!(profiles[1..=17].iter().all(|n| *n == 1));
    assert!(profiles[18..].iter().all(|n| *n > 0));
}

#[test]
fn window_banks_and_sleeves_are_geometry() {
    let kit = Kit::read(SCENE).unwrap();
    for (kind, id, sleeves) in [(0, 0, 3 * 38 + 5), (4, 2, 150), (10, 5, 0)] {
        let mesh = Mesh::build(&kit, kind, true, 16. / 9., false, MODEL, id).unwrap();
        let points = || mesh.data.chunks_exact(STRIDE).take(mesh.split as usize);
        let material = |v: &[u8], code: u8| {
            float(&v[32..]) == 52. && (float(&v[44..]) * 255.).round() as u8 == code
        };
        assert_eq!(points().filter(|v| material(v, 219)).count(), sleeves * 24);
        assert!(points().any(|v| material(v, 218)));
        if id == 0 {
            for code in [240, 241, 242] {
                assert!(points().any(|v| material(v, code)));
            }
            assert!(points().any(|v| material(v, 240) && float(v) < -6.));
            for side in [-1., 1.] {
                assert!(points().any(|v| material(v, 60) && float(&v[8..]) * side > 0.8));
            }
        }
        if id == 5 {
            // The OLED surround, both window returns and rear wall share
            // a continuous plaster material. Cushions use their own finish.
            for (axis, sign, extent) in [(0, 1., 1.7), (8, -1., 1.67), (8, 1., 1.2)] {
                assert!(points().any(|v| material(v, 221) && float(&v[axis..]) * sign > extent));
            }
            // No opaque sill or header on the west face. Verify the
            // corner posts meet both slabs and the entire star catalogue loads.
            assert!(!points().any(|v| material(v, 221)
                && float(v) < -1.72
                && float(&v[8..]) > -1.68
                && float(&v[8..]) < 1.19));
            for z in [-1.786, 1.236] {
                for y in [0.425, 2.035] {
                    assert!(points().any(|v| material(v, 220)
                        && float(v) < -1.70
                        && (float(&v[4..]) - y).abs() < 0.002
                        && (float(&v[8..]) - z).abs() < 0.02));
                }
            }
            assert_eq!(points().filter(|v| float(&v[32..]) == 57.).count(), 233 * 4);
            assert!(points().any(|v| material(v, 105)));
            assert!(points().any(|v| material(v, 223)));
            for side in [-1., 1.] {
                let exterior =
                    || points().filter(|v| float(&v[32..]) == 53. && side * float(v) > 5.);
                assert!(exterior().any(|v| float(&v[36..]) == 0.));
                // Lower Manhattan has towers. The opposite sightline has
                // Liberty Island, low-rise buildings and Fort Wood.
                assert!(exterior().any(|v| float(&v[36..]) > 0.93));
                // The room overlooks the river from 60 m above the surface
                // in the compressed exterior coordinate system.
                assert!(exterior().any(|v| float(&v[16..]) > 0.99
                    && (float(&v[4..]) - 0.82).abs() < 0.001
                    && (float(&v[36..]) - 119. / 255.).abs() < 0.001));
                if side < 0. {
                    assert!(exterior().filter(|v| float(&v[36..]) > 0.93).count() > 4000);
                }
            }
            // Independent WGS84 bearings from the harbour viewpoint.
            // Check the actual mesh, including the mast and torch, and
            // ensure the line of sight clears the nearest pane dividers.
            let bearing = |v: &[u8]| {
                let x = float(v);
                let z = float(&v[8..]) - 0.13;
                (36.5 + (-z).atan2(-x).to_degrees()).rem_euclid(360.)
            };
            let top = |tag: f32| {
                points()
                    .filter(|v| float(&v[32..]) == tag)
                    .max_by(|a, b| float(&a[4..]).total_cmp(&float(&b[4..])))
                    .unwrap()
            };
            let torch = top(61.);
            let needle = points()
                .filter(|v| float(&v[32..]) == 53. && float(&v[36..]) == 1.)
                .max_by(|a, b| float(&a[4..]).total_cmp(&float(&b[4..])))
                .unwrap();
            assert!((bearing(needle) - 44.216).abs() < 0.08);
            assert!((bearing(torch) - 228.247).abs() < 1.);
            assert!((float(&torch[4..]) - (0.82 + 95.3 * 0.0076)).abs() < 0.001);
            for (v, lo, hi) in [(needle, -0.55, -0.005), (torch, 0.34, 0.74)] {
                let pane = 0.13 + 1.755 * (float(&v[8..]) - 0.13) / float(v).abs();
                assert!((lo..hi).contains(&pane));
            }
            // The tower heads sit on the surveyed East River axis.
            // Distant land, bridge cables and buildings use separate faces.
            let far = || points().filter(|v| float(&v[32..]) == 62.);
            for part in 0..=6 {
                assert!(far().any(|v| float(&v[28..]) == part as f32));
            }
            // A bridge floating over open water or an island against
            // empty sky would pass a test of the landmarks alone. Check
            // depth layers on those same sightlines from the seat.
            let behind = |heading: f32, kind: f32, range: std::ops::Range<f32>, height: f32| {
                far().any(|v| {
                    let metres = float(v).hypot(float(&v[8..]) - 0.13) / 0.0076;
                    (bearing(v) - heading).abs() < 0.7
                        && float(&v[28..]) == kind
                        && range.contains(&metres)
                        && float(&v[24..]) > height
                })
            };
            assert!(behind(67.5, 0., 4200.0..11000.0, -4.));
            assert!(behind(67.5, 4., 6000.0..7000.0, 100.));
            assert!(behind(228.25, 6., 3900.0..4400.0, 12.));
            assert!(behind(228.25, 5., 3900.0..4400.0, 65.));
            assert!(behind(228.25, 4., 10000.0..15000.0, 15.));
            for (bearing_deg, metres) in [(66.2, 83.), (67.5, 102.4), (180.8, 211.)] {
                assert!(far().any(|v| float(&v[28..]) == 2.
                    && (float(&v[24..]) - metres).abs() < 1.
                    && (bearing(v) - bearing_deg).abs() < 0.5));
            }
            assert_eq!(points().filter(|v| float(&v[32..]) == 63.).count(), 192 * 4);
            assert!(points().any(|v| float(&v[32..]) == 53. && v[56] > 0));
            for lane in 0..geometry::marine::PASSAGES.len() {
                let tag = 64. + lane as f32;
                assert!(points().filter(|v| float(&v[32..]) == tag + 10.).count() >= 16);
                assert!(points().filter(|v| float(&v[32..]) == tag).count() > 150);
            }
        }
    }
}

#[test]
fn phosphor_sources_follow_the_actual_tube_for_each_aspect() {
    let kit = Kit::read(SCENE).unwrap();
    for kind in [0, 5, 6, 7, 8] {
        for aspect in [4. / 3., 16. / 9., 2.39] {
            let mesh = Mesh::build(
                &kit,
                kind,
                true,
                aspect,
                false,
                MODEL,
                geometry::era(true, kind),
            )
            .unwrap();
            let [x, y, z, w, h] = mesh.plane;
            for (j, pair) in mesh.phosphor.chunks_exact(2).enumerate() {
                let [px, py, pz, quality] = pair[0];
                let [_, _, nz, area] = pair[1];
                assert!(
                    quality > 0.85 && nz > 0.5 && area > 0.,
                    "{kind} {aspect} {j} {pair:?}"
                );
                // Reconstruct the outer sample by traversing the glass
                // along its normal. It must land on an actual tube vertex.
                let depth = 0.031 * h.min(w);
                let outer: [f32; 3] = std::array::from_fn(|i| pair[0][i] + depth * pair[1][i]);
                assert!(mesh.data.chunks_exact(STRIDE).any(|vertex| {
                    float(&vertex[32..]) == 26.
                        && (0..3).all(|i| (float(&vertex[4 * i..]) - outer[i]).abs() < 1e-5)
                }));
                assert!(z - pz > 0.5 * depth && z - pz < h.min(w) * 0.16);
                assert!(((px - x) / w - (j % 3) as f32 / 3. + 1. / 3.).abs() < 0.12);
                assert!(((py - y) / h + (j / 3) as f32 / 2. - 0.25).abs() < 0.12);
            }
        }
    }
}

#[test]
fn light_profiles_preserve_white_and_resolve_shadowed_screen_regions() {
    let kit = Kit::read(SCENE).unwrap();
    for (id, kind) in [0, 5, 4, 1, 2, 10].into_iter().enumerate() {
        let mesh = Mesh::build(&kit, kind, true, 16. / 9., false, MODEL, id).unwrap();
        let gain = if id == 0 { 51 } else { 50 };
        let lit = || {
            mesh.data
                .chunks_exact(STRIDE)
                .take(mesh.split as usize)
                .filter(|v| float(&v[32..]) != 53. && v[gain] > 7)
        };
        // A white picture must reproduce the traced energy irrespective
        // of source direction, within the rounding of the six weights.
        assert!(
            lit().all(
                |v| (252..=258).contains(&v[52..58].iter().map(|&x| u16::from(x)).sum::<u16>())
            )
        );
        // RGB transport is stored separately from the normalized lobe.
        // A purely direct path preserves the source. Coloured intermediate
        // surfaces filter the return even for an initially white screen.
        assert!(
            lit().any(|v| v[60].abs_diff(v[62]) > 4),
            "room {id} lacks colour transfer"
        );
        for v in lit().filter(|v| v[58] == 255) {
            assert!(
                v[60..63].iter().all(|c| c.abs_diff(96) <= 2),
                "direct path tinted in {id}"
            );
        }
        for patch in 0..6 {
            assert!(
                lit().any(|v| v[52 + patch] > 120),
                "room {id}, patch {patch}"
            );
        }
        assert!(
            lit().any(|v| v[58] < 5),
            "missing indirect return in room {id}"
        );
        if id == 0 {
            assert!(
                lit().all(|v| v[58] == 0),
                "direct tube light is computed at playback"
            );
        } else {
            assert!(
                lit().any(|v| v[58] > 170),
                "missing direct illumination in room {id}"
            );
        }
    }
}

#[test]
fn penthouse_candle_and_drinks_have_independent_geometry_and_lighting() {
    let kit = Kit::read(SCENE).unwrap();
    let mesh = Mesh::build(&kit, 10, true, 16. / 9., false, MODEL, 5).unwrap();
    let section = |tag: u8| {
        mesh.data
            .chunks_exact(STRIDE)
            .take(mesh.split as usize)
            .filter(move |v| {
                float(&v[32..]) == 52. && (float(&v[44..]) * 255.).round() as u8 == tag
            })
    };
    for tag in 151..=153 {
        assert!(section(tag).count() > 1200);
        assert!(section(tag).any(|v| float(&v[28..]) > 0.55));
    }
    let points = |tag| section(tag).map(|v| [float(v), float(&v[4..]), float(&v[8..])]);
    let top = |tag| points(tag).map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
    let slab = top(159);
    let plate = slab + 0.004;
    assert!((slab - 0.731).abs() < 0.00001);
    assert!(
        points(168)
            .filter(|[x, _, z]| (x - 0.268).hypot(z + 0.757) < 0.151)
            .all(|[_, y, _]| (y - plate).abs() < 0.00001 || y < slab + 0.001)
    );
    // A single low vertex is not a stable base. Require distributed
    // contact in all quadrants and no vertex below the supporting face.
    for (tag, cx, cz, plane) in [
        (159, 0., -0.765, top(160)),
        (161, -0.263, -0.707, slab),
        (162, -0.275, -0.717, top(161)),
        (156, -0.1, -0.781, slab),
        (157, 0.014, -0.596, slab),
        (168, 0.268, -0.757, slab),
        (155, 0.242, -0.728, plate),
        (165, 0.362, -0.762, plate),
    ] {
        let mut contact = 0u8;
        for [x, y, z] in points(tag) {
            assert!(y >= plane - 0.00001, "interpenetration on {tag}");
            let yaw: f32 = match tag {
                161 => 0.5,
                162 => 0.52,
                _ => 0.,
            };
            let (sn, cs) = yaw.sin_cos();
            let u = cs * (x - cx) + sn * (z - cz);
            let v = cs * (z - cz) - sn * (x - cx);
            if (y - plane).abs() < 0.00001 && u.abs() > 0.005 && v.abs() > 0.005 {
                contact |= 1 << ((u > 0.) as u8 + 2 * (v > 0.) as u8);
            }
            if tag == 159 {
                continue;
            }
            // Account for the chords of the faceted table and rolled tray.
            assert!((x / 0.496).hypot((z + 0.765) / 0.2735) < 0.996);
            let to_tray = (x - 0.268).hypot(z + 0.757);
            if matches!(tag, 155 | 165) {
                assert!(to_tray < 0.153);
                if tag == 155 {
                    assert!(x < 0.306);
                } else {
                    assert!(x > 0.31);
                }
            } else if tag != 168 {
                assert!(to_tray > 0.158);
            }
            if tag == 162 {
                let (sn, cs) = 0.50_f32.sin_cos();
                let (dx, dz) = (x + 0.263, z + 0.707);
                assert!((cs * dx + sn * dz).abs() < 0.119);
                assert!((cs * dz - sn * dx).abs() < 0.074);
            }
        }
        assert_eq!(contact, 15, "unstable base on {tag}");
    }
    // Six stems must enter the water without clipping through the vase.
    let submerged: Vec<_> = points(154).filter(|p| p[1] < 0.769).collect();
    assert_eq!(submerged.len(), 6 * 7);
    assert!(
        submerged
            .iter()
            .all(|[x, y, z]| *y > slab + 0.008 && (x + 0.1).hypot(z + 0.781) < 0.036)
    );
    for (tag, height) in [(158, 0.759), (169, 0.769), (170, 0.794)] {
        assert!(section(tag).any(|v| (float(&v[4..]) - height).abs() < 0.0001));
    }
    let tip = top(167) - top(165);
    assert!((0.003..0.004).contains(&tip));
    assert!(
        section(168).any(|v| v[59] > 40),
        "candle should illuminate brass"
    );
    assert!(
        section(159).any(|v| v[59] > 10),
        "candle should illuminate marble"
    );
    assert!(
        section(155).any(|v| v[59] > 15),
        "candle should reach crystal"
    );
}

#[test]
fn penthouse_bloom_silhouettes_and_flame_follow_the_reference_camera() {
    let kit = Kit::read(SCENE).unwrap();
    let mesh = Mesh::build(&kit, 10, true, 16. / 9., false, MODEL, 5).unwrap();
    // Reference bounds are measured in the 1712 by 919 composition. Check
    // the raw control cage before petal subdivision and partial occlusion.
    let (sn, cs) = 0.304_f32.sin_cos();
    for (tag, skip, count, expected) in [
        (151, 0, 1360, [586., 294., 717., 398.]),
        (152, 0, 1360, [673., 210., 870., 342.]),
        (153, 0, 1360, [847., 282., 952., 379.]),
        (151, 1360, 225, [601., 218., 646., 262.]),
        (151, 1585, 225, [775., 345., 846., 406.]),
        (153, 1360, 225, [540., 272., 617., 333.]),
        (167, 0, 150, [1302., 397., 1314., 416.]),
    ] {
        let mut bounds = [1712_f32, 919., 0., 0.];
        let mut seen = 0;
        for p in mesh
            .data
            .chunks_exact(STRIDE)
            .take(mesh.split as usize)
            .filter(|p| float(&p[32..]) == 52. && (float(&p[44..]) * 255.).round() as u8 == tag)
            .skip(skip)
            .take(count)
        {
            let (x, y, z) = (float(p), float(&p[4..]) - 1.262, float(&p[8..]) - 0.886);
            let scale = 2140. / (-sn * y - cs * z);
            let (u, v) = (856. + x * scale, 459.5 - (cs * y - sn * z) * scale);
            bounds = [
                bounds[0].min(u),
                bounds[1].min(v),
                bounds[2].max(u),
                bounds[3].max(v),
            ];
            seen += 1;
        }
        assert_eq!(seen, count);
        let tolerance = if tag == 167 { 2. } else { 11. };
        for (measured, reference) in bounds.into_iter().zip(expected) {
            assert!(
                (measured - reference).abs() <= tolerance,
                "{tag} at {skip}: {bounds:?}"
            );
        }
    }
}

#[test]
fn a_corrupt_direction_index_cannot_address_another_light_record() {
    let mut kit = Kit::read(SCENE).unwrap();
    let mut decoded =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(kit.lights[0], 65536 * 6 + 640)
            .unwrap();
    *decoded.last_mut().unwrap() = 64;
    let damaged = miniz_oxide::deflate::compress_to_vec_zlib(&decoded, 1);
    kit.lights[0] = &damaged;
    assert!(Mesh::build(&kit, 0, true, 1., false, MODEL, 0).is_none());
}

#[test]
fn den_transfer_distinguishes_shadow_from_light_bounced_around_furniture() {
    let kit = Kit::read(SCENE).unwrap();
    let field =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(kit.lights[0], 65536 * 6 + 640)
            .unwrap();
    let count = (field.len() - 640) / 6;
    let samples =
        || (0..count).map(|i| std::array::from_fn::<_, 4, _>(|channel| field[channel * count + i]));
    assert!(samples().any(|v| v[2] > 150 && v[3] > 0));
    assert!(samples().any(|v| v[2] == 0 && v[3] >= 5));
    assert!(samples().any(|v| v[2] > 0 && v[2] < 100));
    assert!(samples().any(|v| v[1] > 40 && v[2] == 0));
}

#[path = "chair.rs"]
mod chair;

#[test]
fn den_reading_chair_and_throw_face_the_rug_clear_of_the_sideboard() {
    let kit = Kit::read(SCENE).unwrap();
    let mesh = Mesh::build(&kit, 0, true, 16. / 9., false, MODEL, 0).unwrap();
    let room = || mesh.data.chunks_exact(STRIDE).take(mesh.split as usize);
    let shawl =
        || room().filter(|v| (float(&v[44..]) * 255.).round() == 60. && float(&v[8..]) < 0.);
    // Check the final interpolated surface and its rolled binding.
    assert!(shawl().count() >= (chair::COLS * 3 + 1) * (chair::ROWS * 3 + 1));
    let mut contacts = [0; 5];
    let (sine, cosine) = (-0.655_f32).sin_cos();
    let mut hem = ([0.; 2], 0);
    let mut crown = ([0.; 2], 0);
    for v in shawl() {
        let (x, y, z) = (float(v), float(&v[4..]), float(&v[8..]));
        assert!(x < 2.90 && z > -2.04 && z < -0.34);
        let dx = x - 2.05;
        let dz = z + 1.205;
        let local = [
            2.315 + dx * cosine - dz * sine,
            y,
            -1.352 + dx * sine + dz * cosine,
        ];
        for (k, (centre, extent)) in chair::CUSHIONS.iter().enumerate() {
            let r = (extent[0].min(extent[1]).min(extent[2]) * 0.38).min(0.152);
            let delta =
                [0, 1, 2].map(|i| ((local[i] - centre[i]).abs() - extent[i] * 0.5 + r).max(0.));
            let distance = delta[0].hypot(delta[1]).hypot(delta[2]) - r;
            // Include the shallow crown and keep the yarn above the core.
            assert!(distance > 0.006, "throw entered cushion {k} at {local:?}");
            if distance < 0.029 {
                contacts[k] += 1;
            }
        }
        // UV is measured on the unstrained sheet, even around the arm.
        let length = chair::ROWS as f32 * chair::STEP;
        let part = if y < 0.34 && float(&v[24..]) * 0.096 > length - 0.08 {
            &mut hem
        } else if y > 1.34 {
            &mut crown
        } else {
            continue;
        };
        part.0[0] += x;
        part.0[1] += z;
        part.1 += 1;
    }
    assert!(
        contacts[1] > 100 && contacts[2] > 1000 && contacts[4] > 500,
        "{contacts:?}"
    );
    assert!(hem.1 > 0 && crown.1 > 0);
    let direction = |i: usize| hem.0[i] / (hem.1 as f32) - crown.0[i] / (crown.1 as f32);
    // The free corner falls over the outside of the arm. Test its
    // travel in the chair frame so the fabric may gather to one side.
    assert!(direction(0) * sine + direction(1) * cosine > 0.47);
    // All four feet remain on the carpet and under the turned seat.
    for dx in [-0.379, 0.379] {
        for dz in [-0.325, 0.328] {
            let x = 2.05 + 0.793 * dx - 0.609 * dz;
            let z = -1.205 + 0.609 * dx + 0.793 * dz;
            assert!(
                room().any(|v| float(&v[4..]).abs() < 0.001
                    && (float(v) - x).hypot(float(&v[8..]) - z) < 0.06)
            );
        }
    }
}

#[test]
fn each_interior_has_independent_light_paths_and_room_materials() {
    let kit = Kit::read(SCENE).unwrap();
    for (id, kind) in [0, 5, 4, 1, 2, 10].into_iter().enumerate() {
        let mesh = Mesh::build(&kit, kind, true, 16. / 9., false, MODEL, id).unwrap();
        let room = || mesh.data.chunks_exact(STRIDE).take(mesh.split as usize);
        for channel in [0, 2, 3] {
            if id == 4 && channel == 3 {
                assert!(
                    room().all(|v| v[51] == 0),
                    "no LEDs behind the theater screen"
                );
                continue;
            }
            assert!(
                room().any(|v| v[48 + channel] > 0),
                "room {id}, emitter {channel}"
            );
        }
        if matches!(id, 0 | 1 | 2 | 5) {
            assert!(room().any(|v| v[49] > 0), "missing window in {id}");
        }
        let finish = |v: &[u8]| (float(&v[44..]) * 255.).round() as u8;
        if id == 4 {
            for material in 224..=232 {
                assert!(
                    room().any(|v| finish(v) == material),
                    "auditorium material {material}"
                );
            }
            assert!(room().any(|v| finish(v) == 231 && float(&v[8..]) > 3.5));
            let curtains = mesh
                .data
                .chunks_exact(STRIDE)
                .filter(|v| float(&v[32..]) == 54.);
            assert_eq!(curtains.count(), 2 * 144 * 10 * 6);
        } else if id == 5 {
            // Every mitre meets along its entire diffuser edge. There
            // must be no hanging return, overlap or segment above the TV.
            let strip: Vec<_> = room()
                .filter(|v| float(&v[32..]) == 52. && finish(v) == 233)
                .collect();
            assert_eq!(strip.len(), 5 * 4);
            for seam in 0..4 {
                let j = seam * 4;
                for k in [0, 2] {
                    assert_eq!(&strip[j + 1 + k][..12], &strip[j + 4 + k][..12]);
                }
            }
            for v in &strip {
                let (x, y, z) = (float(v).abs(), float(&v[4..]), float(&v[8..]));
                assert!((2.019..2.035).contains(&y));
                assert!(x > 1.70 || z > 1.23 || (z < -1.61 && x >= 1.14));
            }
            assert!(strip.iter().all(|v| float(&v[8..]) > -1.64));
            let strip = mesh
                .data
                .chunks_exact(STRIDE)
                .filter(|v| float(&v[32..]) == 56.);
            assert_eq!(strip.clone().count(), 36);
            for v in strip {
                assert!((0.6609..=0.6711).contains(&(float(&v[4..]) + 0.722)));
                assert!((-1.684..=-1.64).contains(&(float(&v[8..]) - 1.59)));
                assert!(float(v).abs() <= 1.105);
            }
        } else {
            assert!(room().any(|v| matches!(finish(v), 189 | 190)
                && float(&v[8..]) > if id == 0 { 1.02 } else { 1.5 }));
            assert!(room().any(|v| finish(v) == 191));
        }
        if matches!(id, 0 | 1) {
            assert!(
                room().any(|v| finish(v) == 126 && float(&v[24..]) > 1. && float(&v[28..]) > 2.)
            );
        }
    }
}

#[path = "camera.rs"]
mod camera;

#[test]
fn room_rotation_is_rigid_and_seated_lens_keeps_the_screen_in_frame() {
    let kit = Kit::read(SCENE).unwrap();
    for kind in 0..11 {
        let id = if kind == 10 {
            5
        } else {
            geometry::era(true, kind)
        };
        let seat = geometry::seat(id);
        for ratio in [4. / 3., 16. / 9., 2.39, 9. / 16.] {
            let mesh = Mesh::build(&kit, kind, true, ratio, false, MODEL, id).unwrap();
            for aspect in [0.45, 0.462, 0.75, 1., 1.78, 2.16] {
                let cam = |look| camera::Camera::new(id, seat, look, aspect, 1., true, mesh.plane);
                if kind != 0 {
                    let [cy, depth, w, h] = mesh.strip;
                    assert!(depth < mesh.plane[2] && cy > 0. && w > 0. && h > 0.);
                    assert!(depth > [-1.09, -1.09, -1.09, -1.09, -3.29, -0.094][id]);
                }
                let front = cam([0., 0.]);
                let [x, y, z, w, h] = mesh.plane;
                // The expanded picture uses the available rectangle even
                // with different amounts of scenery behind each toolbar.
                let mut close = cam([0., 0.]);
                let fill = if matches!(kind, 0 | 5..=8) {
                    0.92
                } else {
                    0.985
                };
                close.focus(mesh.plane, aspect, 1., fill);
                let viewport = [aspect * 480., 480.];
                close.viewport([viewport[0] + 56., 643.], [47., 64., viewport[0], 480.]);
                let edge = |s: f32| {
                    let [px, py, d] = close.project(
                        [
                            x + s * w * 0.5,
                            y + 0.722 + s * h * 0.5,
                            z + geometry::cabinet_z(id),
                        ],
                        viewport[0] + 56.,
                        643.,
                    );
                    [(px / d - 47.) / viewport[0], (py / d - 64.) / 480.]
                };
                let a = edge(-1.);
                let b = edge(1.);
                for axis in 0..2 {
                    assert!((a[axis] + b[axis] - 1.).abs() < 0.0001);
                    assert!((0. ..=1.).contains(&a[axis]) && (0. ..=1.).contains(&b[axis]));
                }
                assert!(((b[0] - a[0]).max(a[1] - b[1]) - fill).abs() < 0.0001);
                assert!(((b[0] - a[0]) * aspect / (a[1] - b[1]) - w / h).abs() < 0.001);
                if kind == 2 {
                    let projected = |u: f32, v: f32| {
                        let [px, py, d] = front.project(
                            [x + u * w, 0.722 + y + v * h, z + geometry::cabinet_z(id)],
                            aspect,
                            1.,
                        );
                        [px / d, py / d]
                    };
                    let a = projected(-0.5, -0.5);
                    let b = projected(0.5, 0.5);
                    assert!(((b[0] - a[0]) / (a[1] - b[1]) - ratio).abs() < 0.0001);
                    assert_eq!([w, h], [mesh.strip[2], mesh.strip[3]]);
                    // No headrest should cover a lower corner in portrait.
                    let low = a[1];
                    for vertex in mesh.data.chunks_exact(STRIDE).take(mesh.split as usize) {
                        if (float(&vertex[44..]) * 255.).round() as u8 != 224
                            || float(&vertex[8..]) < -1.6
                        {
                            continue;
                        }
                        let pos = [float(vertex), float(&vertex[4..]), float(&vertex[8..])];
                        let [px, py, d] = front.project(pos, aspect, 1.);
                        if d > 0. && (a[0]..=b[0]).contains(&(px / d)) {
                            assert!(
                                py / d >= low,
                                "seat intersects aperture at {pos:?} for {aspect} and {ratio}"
                            );
                        }
                    }
                }
                for sign in [-1., 1.] {
                    let [px, py, d] = front.project(
                        [
                            x + sign * w * 0.5,
                            0.722 + y + sign * h * 0.5,
                            z + geometry::cabinet_z(id),
                        ],
                        aspect,
                        1.,
                    );
                    assert!(
                        d > 0.
                            && (0.0..=aspect).contains(&(px / d))
                            && (0.0..=1.).contains(&(py / d)),
                        "kind {kind}, aspect {aspect}, ratio {ratio}, at {},{}",
                        px / d,
                        py / d
                    );
                }
                for look in [[0., -0.93], [1.4, 0.37], [-2.6, -0.78], [3.14, 1.31]] {
                    let c = cam(look);
                    assert_eq!(c.projection, front.projection);
                    assert!(c.projection[0] >= 1. && c.projection[5] >= 1.);
                    let delta = |i: usize| c.eye[i] - front.eye[i];
                    let displacement = delta(0).hypot(delta(1)).hypot(delta(2));
                    assert!((0.04..0.25).contains(&displacement));
                    for i in 0..3 {
                        for j in 0..3 {
                            let dot: f32 = (0..3)
                                .map(|axis| c.view[i + 4 * axis] * c.view[j + 4 * axis])
                                .sum();
                            assert!((dot - f32::from(i == j)).abs() < 1e-5);
                        }
                    }
                    // The equivalent native projection stays on the same
                    // perspective line as the GPU quad for every head pose.
                    let points = [-1., 0., 1.].map(|offset| {
                        c.project(
                            [x + w * offset * 0.5, y + 0.722, z + geometry::cabinet_z(id)],
                            aspect,
                            1.,
                        )
                    });
                    for j in 0..3 {
                        assert!((points[0][j] + points[2][j] - 2. * points[1][j]).abs() < 1e-5);
                    }
                }
            }
        }
    }
}

#[test]
fn den_remote_changes_the_raster_without_scaling_the_receiver() {
    use geometry::PictureFit::{Original, Stretch, Zoom};
    let kit = Kit::read(SCENE).unwrap();
    let reference = Mesh::build(&kit, 0, true, 4. / 3., false, MODEL, 0).unwrap();
    let [_, _, _, w, h] = reference.plane;
    assert!((w / h - 4. / 3.).abs() < 1e-6);
    for (width, height) in [(768, 576), (1920, 1080), (2390, 1000), (720, 1280)] {
        let aspect = width as f32 / height as f32;
        let mesh = Mesh::build(&kit, 0, true, aspect, false, MODEL, 0).unwrap();
        assert_eq!(reference.plane, mesh.plane);
        assert_eq!(reference.feet, mesh.feet);
        assert_eq!(reference.phosphor, mesh.phosphor);
        assert_eq!(
            &reference.data[reference.split as usize * STRIDE..],
            &mesh.data[mesh.split as usize * STRIDE..]
        );
        for fit in [Original, Zoom, Stretch] {
            let [x, y] = fit.scale(width, height);
            match fit {
                Original => assert_eq!(x.min(y), 1.),
                Zoom => assert_eq!(x.max(y), 1.),
                Stretch => assert_eq!([x, y], [1., 1.]),
            }
            if fit != Stretch {
                assert!((w * y / (h * x) - aspect).abs() < 1e-5);
            }
        }
    }
    assert_eq!(Original.next().next().next(), Original);
    assert_eq!(Original.scale(0, 0), [1., 1.]);
}

#[test]
fn den_case_clears_wall_and_both_feet_rest_on_the_slab() {
    let kit = Kit::read(SCENE).unwrap();
    let mesh = Mesh::build(&kit, 0, true, 16. / 9., false, MODEL, 0).unwrap();
    let mut foot = [false; 2];
    for v in mesh
        .data
        .chunks_exact(STRIDE)
        .take(mesh.actor as usize)
        .skip(mesh.split as usize)
    {
        let (x, y, z) = (
            float(v),
            float(&v[4..]),
            float(&v[8..]) + geometry::cabinet_z(0),
        );
        assert!(z > -2.68 && y >= -0.00001);
        if y.abs() < 0.00001 {
            assert!(x.abs() < 1.082 && (-2.65..-1.65).contains(&z));
            foot[usize::from(x > 0.)] = true;
        }
    }
    assert_eq!(foot, [true, true]);
}

#[test]
fn den_mat_meets_the_recessed_print_and_opal_glass_surrounds_the_bulb() {
    let kit = Kit::read(SCENE).unwrap();
    let mesh = Mesh::build(&kit, 0, true, 16. / 9., false, MODEL, 0).unwrap();
    let points = |code: u8| {
        mesh.data
            .chunks_exact(STRIDE)
            .take(mesh.split as usize)
            .filter(move |v| {
                float(&v[32..]) == 52. && (float(&v[44..]) * 255.).round() as u8 == code
            })
    };
    let bounds = |code: u8, at: usize| {
        points(code)
            .map(|v| float(&v[at..]))
            .fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], x| {
                [lo.min(x), hi.max(x)]
            })
    };
    let print = bounds(242, 8);
    let frame = bounds(243, 8);
    assert!(frame[0] >= -2.68 && print[0] == print[1] && frame[1] > print[1]);
    assert!(
        points(243)
            .any(|v| float(&v[8..]) < -2.6 && float(&v[8..]) > print[1] && float(v).abs() < 0.81)
    );
    assert!(
        points(244)
            .filter(|v| float(&v[8..]) < -2.6)
            .all(|v| float(&v[8..]) > bounds(245, 8)[1])
    );
    assert!((bounds(246, 8)[0] - print[0]).abs() < 1e-5);
    for x in bounds(242, 0) {
        for y in bounds(242, 4) {
            assert!(points(246).any(|v| (float(v) - x).abs() < 1e-5
                && (float(&v[4..]) - y).abs() < 1e-5
                && (float(&v[8..]) - print[0]).abs() < 1e-5));
        }
    }
    let shade = bounds(189, 4);
    let bulb = bounds(194, 4);
    assert!(shade[0] < bulb[0] && shade[1] > bulb[1]);
    let diffuser = bounds(250, 4);
    assert!(diffuser[0] > shade[0] && diffuser[1] < bulb[0]);
    assert!(bounds(250, 0)[0] < 5.04 && bounds(250, 0)[1] > 5.66);
    assert!(points(189).all(|v| (float(v) - 5.35).hypot(float(&v[8..]) - 1.03) <= 0.3541));
}

#[test]
fn den_gallery_uses_the_reference_prints_and_the_restored_coast() {
    let kit = Kit::read(SCENE).unwrap();
    let mesh = Mesh::build(&kit, 0, true, 16. / 9., false, MODEL, 0).unwrap();
    let mut seen = [false; 2];
    let mut coast = false;
    let mut cushions = [false; 3];
    for v in mesh.data.chunks_exact(STRIDE).take(mesh.split as usize) {
        let (x, y, z) = (float(v), float(&v[4..]), float(&v[8..]));
        match (float(&v[44..]) * 255.).round() as u8 {
            145 if x > 2.9 && z < 0. => coast = true,
            248 => {
                let u = float(&v[24..]) * 512.;
                let v = float(&v[28..]) * 384.;
                if x < -4.05 {
                    assert!((319.9..330.1).contains(&u) && (1.9..20.1).contains(&v));
                    seen[1] = true;
                } else {
                    assert!(x < -3. && z < -1.1);
                    assert!((257.9..308.1).contains(&u) && (1.9..98.1).contains(&v));
                    seen[0] = true;
                }
            }
            253 if x < 3. => cushions[if z > 0. { 2 } else { usize::from(x > 0.) }] = true,
            60 => assert!(y > 0.),
            _ => {}
        }
    }
    assert!(coast && seen.into_iter().all(|x| x) && cushions.into_iter().all(|x| x));
}

#[test]
fn den_walk_continues_into_the_dining_area_and_down_the_hall() {
    let origin = [0., 0.64];
    let right = camera::den_step(origin, [4., 0.]);
    assert!(right[0] > 3.8);
    assert!(camera::den_step(right, [1.4, 0.])[0] < 4.3);
    let left = camera::den_step(origin, [-5., 0.]);
    assert!(left[0] < -4.9);
    assert!(camera::den_step(left, [0., 1.8])[1] < 1.24);
    assert!(camera::den_step(origin, [0., -2.])[1] > -1.41);
}

#[test]
fn den_dining_bay_and_hall_are_open_and_backed_by_real_surfaces() {
    let kit = Kit::read(SCENE).unwrap();
    let mesh = Mesh::build(&kit, 0, true, 16. / 9., false, MODEL, 0).unwrap();
    let room = || mesh.data.chunks_exact(STRIDE).take(mesh.split as usize);
    let surface = |v: &[u8]| (float(&v[44..]) * 255.).round() as u8;
    assert!(room().any(|v| surface(v) == 57 && float(v) > 7.01));
    assert!(room().any(|v| surface(v) == 193 && float(v) > 6.6));
    assert!(room().any(|v| surface(v) == 240 && float(v) < -7.69));
    assert!(room().any(|v| surface(v) == 241 && float(v).abs() < 0.1 && float(&v[8..]) < -1.14));
    // No partition or floor-to-ceiling return divides the dining table
    // from the seating. The sideboard stands against the long front wall.
    assert!(!room().any(|v| surface(v) == 240
        && (3.0..7.0).contains(&float(v))
        && (-2.67..3.43).contains(&float(&v[8..]))));
    assert!(room().any(|v| surface(v) == 145 && float(v) > 3.8 && float(&v[8..]) < -2.6));
    for (x, z) in [
        (-1.712, -2.415),
        (-2.884, -0.959),
        (5.35, 1.03),
        (6.81, 1.43),
    ] {
        assert!(
            room()
                .filter(|v| surface(v) == 252 && (float(v) - x).hypot(float(&v[8..]) - z) < 0.31)
                .count()
                > 300
        );
    }
    for (x, z) in [
        (0., -1.48),
        (-5.27, 0.66),
        (-6.91, 0.66),
        (-2.135, -2.19),
        (6.56, 1.92),
    ] {
        assert!(room().any(|v| surface(v) == 188
            && (float(v) - x).hypot(float(&v[8..]) - z) < 0.1
            && float(&v[4..]) > 2.));
    }
    for a in [-0.732_f32, 0.837, 2.303, 3.991] {
        let (s, c) = a.sin_cos();
        assert!(room().any(|v| surface(v) == 249
            && (float(v) - 5.35 + 0.625 * s).hypot(float(&v[8..]) - 1.03 + 0.625 * c) < 0.17));
    }
}

#[test]
fn den_silver_reflects_only_the_room_in_a_visible_aperture() {
    let kit = Kit::read(SCENE).unwrap();
    let den = Mesh::build(&kit, 0, true, 16. / 9., false, MODEL, 0).unwrap();
    eprintln!(
        "Den receivers {} vertices {} triangles {} mirror triangles {}",
        den.receivers,
        den.split,
        den.mirror_start / 3,
        (den.indices.len() / 4 - den.mirror_start as usize) / 3
    );
    let seat = geometry::seat(0);
    let yaw = std::f32::consts::FRAC_PI_2;
    for aspect in [0.46, 1., 1.78, 2.4] {
        for (look, visible) in [(0., false), (-yaw, true), (yaw, false)] {
            let c = camera::Camera::new(0, seat, [look, 0.], aspect, 1., true, den.plane);
            assert_eq!(camera::sees_mirror(&c.projection, &c.view, c.eye), visible);
        }
    }
    let surface = |i: usize| {
        let start = i * STRIDE;
        (float(&den.data[start + 44..]) * 255.).round() as u8
    };
    // The brass frame and silver are physical surfaces. The mirror must
    // never include a second copy of itself in its reflected index range.
    let mut silver = false;
    let mut dining = false;
    for (j, b) in den.indices.chunks_exact(4).enumerate() {
        let k = u32::from_le_bytes(b.try_into().unwrap()) as usize;
        if j >= den.mirror_start as usize {
            assert_ne!(surface(k), 251);
            dining |= surface(k) == 189;
        } else if surface(k) == 251 && (float(&den.data[k * STRIDE..]) + 7.621).abs() < 0.0001 {
            silver = true;
        }
    }
    assert!(silver && dining);
}

#[test]
fn den_keeps_the_original_glass_finish_and_directional_reflections() {
    let sheet = image::load_from_memory(include_bytes!("../../assets/cabinets/moon-print.webp"))
        .unwrap()
        .to_rgb8();
    assert_eq!(sheet.dimensions(), (512, 1024));
    // Check the mean of each quadrant. Individual highlights can be
    // neutral, and WebP decoders differ in chroma upsampling.
    for (x, y) in [(356, 44), (408, 44), (356, 82), (408, 82)] {
        let tile = image::imageops::crop_imm(&sheet, x, y, 52, 38).to_image();
        for (k, expected) in [57, 61, 55].into_iter().enumerate() {
            let mean = tile.pixels().map(|p| i32::from(p[k])).sum::<i32>() / (52 * 38);
            assert!(
                (mean - expected).abs() <= 3,
                "glass channel {k} averaged {mean}"
            );
        }
    }
    let probe = image::imageops::crop_imm(&sheet, 260, 196, 248, 56).to_image();
    let rays = probe.pixels().map(|p| p.0[0]);
    assert!(rays.clone().any(|l| l > 220));
    assert!(rays.clone().any(|l| l < 90));
    // Bilinear filtering across the azimuth seam needs both guard columns.
    let seam: u32 = (0..56)
        .map(|y| u32::from(probe.get_pixel(0, y)[0].abs_diff(probe.get_pixel(246, y)[0])))
        .sum();
    assert!(seam < 56 * 8);
}

#[test]
fn lazy_harbour_matches_the_embedded_mesh_and_rejects_incomplete_records() {
    let mut kit = Kit::read(SCENE).unwrap();
    let sections: [&[u8]; 5] = [
        include_bytes!("../../assets/harbor.bin"),
        include_bytes!("../../assets/liberty.bin"),
        include_bytes!("../../assets/rooflines.bin"),
        include_bytes!("../../assets/facades.bin"),
        include_bytes!("../../assets/obstacles.bin"),
    ];
    let packet = |short: Option<usize>| {
        let mut bytes = b"NYH1".to_vec();
        for (i, section) in sections.iter().enumerate() {
            let size = section.len() - usize::from(Some(i) == short);
            bytes.extend((size as u32).to_le_bytes());
            bytes.extend(&section[..size]);
        }
        miniz_oxide::deflate::compress_to_vec_zlib(&bytes, 1)
    };
    let embedded = Mesh::build(&kit, 10, true, 16. / 9., false, MODEL, 5).unwrap();
    let pack = packet(None);
    kit.bay = Some(&pack);
    let lazy = Mesh::build(&kit, 10, true, 16. / 9., false, MODEL, 5).unwrap();
    assert!(embedded.data == lazy.data && embedded.indices == lazy.indices);
    for i in 0..sections.len() {
        let short = packet(Some(i));
        let mut truncated = Kit::read(SCENE).unwrap();
        truncated.bay = Some(&short);
        assert!(Mesh::build(&truncated, 10, true, 16. / 9., false, MODEL, 5).is_none());
    }
}
