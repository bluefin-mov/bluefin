//! Harbour craft in local metres. Positive Z is forward, positive X port.
//! The same model transform places every deck fitting and optical emitter.
use super::super::super::marine::PASSAGES;
use super::*;

const IRON: u32 = 0x243447;
const RUBBER: u32 = 0x15202c;
const ENAMEL: u32 = 0xece9db;
const OCHRE: u32 = 0xf08129;
const DECK: u32 = 0x718087;
const WINDOW: u32 = 0x284763;

struct Vessel<'a> {
    mesh: &'a mut Mesh,
    id: usize,
    tag: f32,
}
impl Vessel<'_> {
    // Station pairs for the flare of the hull and the rounded corners
    // of the weather decks. Caps share the same four cross sections.
    fn course(&mut self, [x, y, z]: V, [width, h, length]: V, [aft, bow]: [f32; 2], finish: u32) {
        let w = width / 2.;
        let l = length / 2.;
        let stations = [(-l, w * aft), (-l * 0.64, w), (l * 0.58, w), (l, w * bow)];
        let rim = |j: usize, top: bool, k: f32| {
            let (a, b) = stations[j];
            let keel = if top || y >= 0. { 1. } else { 0.65 };
            [x + b * k * keel, if top { y + h } else { y }, z + a]
        };
        let line = |i: usize, top| {
            if i < 4 {
                rim(i, top, 1.)
            } else {
                rim(7 - i, top, -1.)
            }
        };
        for i in 0..8 {
            let j = (i + 1) % 8;
            let a = line(i, true);
            let b = line(j, true);
            let d = [b[2] - a[2], 0., a[0] - b[0]];
            if d[0].hypot(d[2]) < 0.001 {
                continue;
            }
            self.mesh.harbor_quad(
                [line(i, false), line(j, false), b, a],
                unit(d),
                self.tag,
                finish,
                d[0].hypot(d[2]),
            );
        }
        for j in 0..3 {
            self.mesh.harbor_quad(
                [
                    rim(j, true, -1.),
                    rim(j, true, 1.),
                    rim(j + 1, true, 1.),
                    rim(j + 1, true, -1.),
                ],
                [0., 1., 0.],
                self.tag,
                finish,
                width,
            );
        }
    }
    fn deck(&mut self, y: f32, z: f32, w: f32, h: f32, l: f32, c: u32) {
        self.course([0., y, z], [w, h, l], [0.92, 0.88], c);
    }
    fn cabin(&mut self, y: f32, z: f32, w: f32, l: f32, c: u32) {
        self.deck(y, z, w, 0.99, l, c);
        self.deck(y + 0.99, z, w, 1.51, l, WINDOW);
        self.deck(y + 2.5, z, w + 0.42, 0.39, l + 0.55, c);
    }
    fn mast(&mut self, start: f32, z: f32, tip: f32) {
        self.deck(start, z, 0.27, tip - start, 0.30, ENAMEL);
        self.deck(tip - 1.31, z, 2.31, 0.24, 0.42, DECK);
        self.lamp([0., tip, z], 0);
    }
    fn lamp(&mut self, p: V, kind: u32) {
        let first = self.mesh.count() as u32;
        for uv in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
            self.mesh
                .point(p, [0., 1., 0.], uv, 74. + self.id as f32, kind << 8);
        }
        for k in [0, 1, 2, 0, 2, 3] {
            self.mesh
                .indices
                .extend_from_slice(&(first + k).to_le_bytes());
        }
    }
    fn build(&mut self) {
        let route = &PASSAGES[self.id];
        let w = route.beam;
        let l = route.length;
        let [rail, station, tip, mast] = route.lamps;
        let offset = match self.id {
            0 | 6 => {
                for k in [-1., 1.] {
                    self.course([3.17 * k, -1.36, 0.], [2.02, 3.27, l], [0.74, 0.07], IRON);
                }
                self.course([0., 1.7, 0.], [w, 0.78, 25.5], [1., 0.5], 0x2778a9);
                self.cabin(2.46, -0.52, 7.9, 21., ENAMEL);
                self.cabin(5.35, 4.6, 6.2, 8.4, ENAMEL);
                self.deck(5.35, -5., 7.7, 0.9, 10., 0xb7cdde);
                self.mast(8.24, mast, tip);
                4.02
            }
            1 => {
                // Double-ended orange commuter ferry, open boarding ends,
                // paired pilot houses, promenade overhangs and twin stacks.
                self.course([0., -4.2, 0.], [w, 6.9, l], [0.57, 0.57], RUBBER);
                self.course([0., 2.65, 0.], [w, 0.68, l], [0.59, 0.59], OCHRE);
                for level in 0..3 {
                    let y = 3.33 + 2.89 * level as f32;
                    self.cabin(
                        y,
                        0.,
                        20.2 - 0.99 * level as f32,
                        86. - level as f32 * 7.,
                        OCHRE,
                    );
                }
                for k in [-1., 1.] {
                    self.cabin(12., k * 29., 12.2, 11., OCHRE);
                    self.deck(12., k * 12., 5.1, 5.97, 6.1, OCHRE);
                    self.deck(17.96, k * 12., 5.3, 1.14, 6.2, RUBBER);
                    for j in 0..10 {
                        self.course(
                            [k * 10.12, 3.24, (j as f32 - 4.5) * 8.],
                            [0.3, 5.85, 0.38],
                            [1., 1.],
                            OCHRE,
                        );
                    }
                }
                self.mast(14.89, mast, tip);
                self.mast(14.89, -28., 25.5);
                10.2
            }
            2 | 4 => {
                // Harbour tug, either running light or pushing a deck barge.
                let z = if self.id == 2 { -36. } else { 0. };
                if self.id == 2 {
                    self.course([0., -2.1, 13.5], [w, 5.1, 72.], [0.96, 0.75], 0x642821);
                    self.deck(2.98, 13.5, w, 0.64, 72., IRON);
                    self.deck(3.62, 11., 13.8, 1.68, 63., 0x625a4f);
                    self.lamp([0., 5.7, 46.], 4);
                }
                self.course([0., -2.46, z], [10., 5.26, 27.], [0.68, 0.38], RUBBER);
                self.deck(2.8, z, 10., 0.49, 24., 0x963b25);
                self.deck(3.28, z, 7.2, 3.15, 14., ENAMEL);
                self.cabin(6.4, z + 2.1, 7.8, 7.6, 0xf5c050);
                self.deck(6.41, z - 4., 3., 4.44, 3., 0xb0391a);
                self.mast(9.29, mast, tip);
                if self.id == 2 {
                    self.lamp([0., 12.8, z + 2.], 0);
                }
                4.
            }
            3 | 8 => {
                self.course([0., -1.7, 0.], [w, 4.3, l], [0.85, 0.21], IRON);
                self.deck(2.6, 0., w, 0.42, l, 0x2b806d);
                self.cabin(3., -0.9, 9.6, 27., ENAMEL);
                self.cabin(5.89, -0.8, 8.88, 20., ENAMEL);
                self.cabin(8.78, 5.4, 6.3, 6.1, ENAMEL);
                self.mast(11.67, mast, tip);
                4.6
            }
            7 => {
                // Sightseeing yacht with raked bow, wraparound promenade,
                // forward bridge, upper sun deck and a pair of vents.
                self.course([0., -2.1, 0.], [w, 5.48, l], [0.76, 0.09], 0x213c52);
                self.course([0., 3.38, 0.], [w, 0.46, l], [0.76, 0.09], ENAMEL);
                self.cabin(3.84, -1.9, 11.28, 39., ENAMEL);
                self.cabin(6.73, -1.3, 10.94, 36., ENAMEL);
                self.cabin(9.62, 8.4, 8.2, 9., ENAMEL);
                self.deck(9.62, -5., 2.4, 3.15, 4.7, 0x423535);
                self.deck(9.62, -12., 3.1, 1.8, 6., ENAMEL);
                for side in [-1., 1.] {
                    for j in 0..11 {
                        self.course(
                            [side * 5.68, 3.72, j as f32 * 3.25 - 17.],
                            [0.19, 5.54, 0.21],
                            [1., 1.],
                            ENAMEL,
                        );
                    }
                }
                self.mast(12.51, mast, tip);
                5.46
            }
            9 => {
                // Anchored product tanker. A raised forecastle and stern
                // house flank the pipe rack, manifolds and deck gantries.
                self.course([0., -6., 0.], [w, 8.15, l], [0.76, 0.12], 0x853526);
                self.course([0., 2.15, 0.], [w, 5.05, l], [0.76, 0.12], 0x243139);
                self.course([0., 7.2, 62.], [w * 0.84, 2.25, 30.], [1., 0.16], IRON);
                self.deck(7.2, -52., 20., 10., 21., ENAMEL);
                self.cabin(17.2, -52., 22.5, 16., ENAMEL);
                self.cabin(20.09, -50., 23.9, 14., ENAMEL);
                self.deck(17.2, -64., 6.1, 8.8, 5.4, 0xa53b24);
                self.deck(26., -64., 6.24, 1.34, 5.6, IRON);
                for j in -2..=2 {
                    self.course([j as f32 * 1.25, 7.2, 3.], [1.1, 0.92, 88.], [1., 1.], DECK);
                }
                for z in [-34., -10., 14., 38.] {
                    for side in [-1., 1.] {
                        self.course([side * 5.3, 7.2, z], [1.12, 4.8, 1.1], [1., 1.], DECK);
                        self.course([side * 9.3, 7.2, z], [1.7, 1.82, 3.1], [1., 1.], 0x954329);
                    }
                    self.deck(12., z, 12., 0.96, 1.23, ENAMEL);
                    self.lamp([0., 13., z], 5);
                }
                // All-round white at the bow and a lower one aft. No
                // running lights, propeller wash or wake at anchor.
                for (y, z, start) in [(tip, mast, 9.45), (rail, station, 7.2)] {
                    self.deck(start, z, 0.38, y - start, 0.48, ENAMEL);
                    self.lamp([0., y, z], 4);
                }
                return;
            }
            _ => {
                self.course([0., -4.8, 0.], [w, 7., l], [0.86, 0.20], 0x893926);
                self.course([0., 2.2, 0.], [w, 4.4, l], [0.86, 0.20], IRON);
                self.deck(6.58, -39., 16.4, 11., 18., ENAMEL);
                self.cabin(17.58, -39., 19.4, 12., ENAMEL);
                self.deck(17.58, -47., 5.3, 5., 6., 0xa63f27);
                for row in 0..5 {
                    for col in 0..3 {
                        for tier in 0..2 + (row + col) % 2 {
                            let c = [0x88382c, 0x366378, 0xadae9e, 0x96682e, 0x385856]
                                [(row + col + tier * 3) % 5];
                            self.course(
                                [
                                    (col as f32 - 1.) * 5.34,
                                    6.6 + tier as f32 * 2.64,
                                    -20. + row as f32 * 12.28,
                                ],
                                [5.22, 2.59, 12.1],
                                [1., 1.],
                                c,
                            );
                        }
                    }
                }
                self.mast(6.6, mast, tip);
                self.mast(20.47, -39., 26.);
                9.6
            }
        };
        let side = [offset, rail, station];
        self.lamp(side, 1);
        self.lamp([-side[0], side[1], side[2]], 2);
        self.lamp([0., 3.76, -l / 2.], 3);
    }
}
impl Mesh {
    pub(super) fn fleet(&mut self) {
        for id in 0..PASSAGES.len() {
            let tag = 64. + id as f32;
            Vessel {
                mesh: self,
                id,
                tag,
            }
            .build();
        }
    }
}
