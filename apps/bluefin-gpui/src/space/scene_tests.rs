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
                mesh.split as usize * 4,
                miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(kit.lights[id], 65536 * 4)
                    .unwrap()
                    .len()
            );
            assert!(mesh.split <= 65536);
            assert_eq!(mesh.indices.len() % 6, 0);
            for i in mesh.indices.chunks_exact(2) {
                assert!((u16::from_le_bytes([i[0], i[1]]) as i32) < mesh.split);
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
    let (_, _, _, _, _, _, _, forms, _) = crate::cabinets::room_pack(SCENE).unwrap();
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
fn window_banks_and_sleeves_are_geometry() {
    let kit = Kit::read(SCENE).unwrap();
    for (kind, id, sleeves) in [(0, 0, 161), (4, 2, 150), (10, 5, 0)] {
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
                assert!(exterior().any(|v| float(&v[36..]) == 1.));
                // The room overlooks the river from 60 m above the surface
                // in the compressed exterior coordinate system.
                assert!(exterior().any(|v| float(&v[16..]) > 0.99
                    && (float(&v[4..]) - 0.82).abs() < 0.001
                    && (float(&v[36..]) - 119. / 255.).abs() < 0.001));
                if side < 0. {
                    assert!(exterior().filter(|v| float(&v[36..]) == 1.).count() > 4000);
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
            for tag in [58., 60.] {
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
fn den_transfer_distinguishes_shadow_from_light_bounced_around_furniture() {
    let kit = Kit::read(SCENE).unwrap();
    let field =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(kit.lights[0], 65536 * 4).unwrap();
    let samples = || field.chunks_exact(4);
    assert!(samples().any(|v| v[2] > 150 && v[3] > 0));
    assert!(samples().any(|v| v[2] == 0 && v[3] >= 5));
    assert!(samples().any(|v| v[2] > 0 && v[2] < 100));
    assert!(samples().any(|v| v[1] > 40 && v[2] == 0));
}

#[test]
fn den_reading_chair_and_throw_face_the_rug_clear_of_the_sideboard() {
    let kit = Kit::read(SCENE).unwrap();
    let mesh = Mesh::build(&kit, 0, true, 16. / 9., false, MODEL, 0).unwrap();
    let room = || mesh.data.chunks_exact(STRIDE).take(mesh.split as usize);
    let shawl =
        || room().filter(|v| (float(&v[44..]) * 255.).round() == 60. && float(&v[8..]) < 0.);
    assert!(shawl().count() > 4000);
    let mut hem = ([0.; 2], 0);
    let mut crown = ([0.; 2], 0);
    for v in shawl() {
        let (x, y, z) = (float(v), float(&v[4..]), float(&v[8..]));
        assert!(x < 2.79 && z > -1.68 && z < -0.12);
        // Both edges hang low. Use distance along the yarn to distinguish
        // the free edge in front of the seat from the one down its back.
        let part = if y < 0.34 && float(&v[24..]) > 2.4 * 6.7 {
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
    assert!(hem.1 > 0 && crown.1 > 0);
    let direction = |i: usize| hem.0[i] / (hem.1 as f32) - crown.0[i] / (crown.1 as f32);
    assert!(direction(0) < -0.38 && direction(1) > 0.34);
    // All four feet remain on the carpet and under the turned seat.
    for dx in [-0.379, 0.379] {
        for dz in [-0.325, 0.328] {
            let x = 1.955 + 0.578 * dx - 0.816 * dz;
            let z = -0.94 + 0.816 * dx + 0.578 * dz;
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
            assert!(room().any(|v| matches!(finish(v), 189 | 190) && float(&v[8..]) > 1.5));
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
                        [x + s * w * 0.5, y + 0.722 + s * h * 0.5, z - 1.59],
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
                        let [px, py, d] =
                            front.project([x + u * w, 0.722 + y + v * h, z - 1.59], aspect, 1.);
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
                        [x + sign * w * 0.5, 0.722 + y + sign * h * 0.5, z - 1.59],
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
                        c.project([x + w * offset * 0.5, y + 0.722, z - 1.59], aspect, 1.)
                    });
                    for j in 0..3 {
                        assert!((points[0][j] + points[2][j] - 2. * points[1][j]).abs() < 1e-5);
                    }
                }
            }
        }
    }
}
