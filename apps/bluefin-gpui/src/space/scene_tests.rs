//! Compile the actual browser geometry and validate every supported combination.
#![allow(dead_code)]
#[path = "geometry.rs"]
mod geometry;
#[path = "lounge.rs"]
mod lounge;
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
            assert_eq!(mesh.split as usize * 3, kit.lights[id].len());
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
    assert_eq!(geometry::sun(0.), 0.);
    assert_eq!(geometry::sun(12.), 1.);
    assert!(geometry::sun(6.) < geometry::sun(7.));
    assert!(geometry::sun(17.) > geometry::sun(18.));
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
        if id == 5 {
            for side in [-1., 1.] {
                let exterior =
                    || points().filter(|v| float(&v[32..]) == 53. && side * float(v) > 7.);
                assert!(exterior().any(|v| float(&v[36..]) == 0.));
                assert!(exterior().any(|v| float(&v[36..]) == 1.));
                assert!(exterior().any(|v| float(&v[16..]) > 0.99 && float(&v[4..]) < 0.));
            }
        }
    }
}
