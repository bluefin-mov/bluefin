//! One clock for the hulls, navigation lamps, reflections and wakes.
//! Dimensions and lanes are metres in the same frame as the NYC shoreline.
pub struct Passage {
    pub length: f32,
    pub beam: f32,
    /// Height and longitudinal station of the sidelights, then the masthead.
    pub lamps: [f32; 4],
    x: f32,
    start: f32,
    end: f32,
    cycles: f32,
    phase: f32,
}
impl Passage {
    const fn new(size: [f32; 2], lane: [f32; 3], cycles: f32, phase: f32, lamps: [f32; 4]) -> Self {
        let [length, beam] = size;
        let [x, start, end] = lane;
        Self {
            length,
            beam,
            x,
            start,
            end,
            cycles,
            phase,
            lamps,
        }
    }
    pub fn pose(&self, seconds: f32) -> [f32; 4] {
        if self.cycles == 0. {
            let a = seconds * (std::f32::consts::TAU / 256.);
            return [
                self.x + 2.3 * a.sin(),
                self.start + 1.8 * (2. * a).sin(),
                self.length,
                self.beam,
            ];
        }
        let t = (self.phase + seconds * (self.cycles / 1024.)).fract();
        [
            self.x,
            self.start + (self.end - self.start) * t,
            self.length * (self.end - self.start).signum(),
            self.beam,
        ]
    }
}
// Follow open water between the islands. The two commuter runs cross
// the sightline half a passage apart. Wrap only outside the seated view.
pub const PASSAGES: [Passage; 10] = [
    Passage::new(
        [26., 8.5],
        [-670., -1080., 750.],
        4.,
        0.39,
        [5.6, 6., 11.2, 3.7],
    ),
    Passage::new(
        [97.54, 21.34],
        [-846., 799., -1175.],
        4.,
        0.89,
        [9.2, 26., 21., 28.],
    ),
    Passage::new(
        [99., 15.],
        [-970., -1300., 695.],
        2.,
        0.19,
        [9.4, -34., 14., -34.],
    ),
    Passage::new(
        [33., 10.],
        [410., -495., 780.],
        4.,
        0.55,
        [6.1, 7., 15.2, 4.7],
    ),
    Passage::new(
        [27., 10.],
        [580., 920., -540.],
        4.,
        0.22,
        [9.4, 2., 14., 2.],
    ),
    Passage::new(
        [119., 20.],
        [1240., -1550., 845.],
        2.,
        0.48,
        [18., -39., 19., 43.],
    ),
    Passage::new(
        [26., 8.5],
        [-740., -1170., 859.],
        4.,
        0.54,
        [5.6, 6., 11.2, 3.7],
    ),
    Passage::new(
        [48., 12.],
        [-907., 741., -1198.],
        4.,
        0.68,
        [9.6, 10., 17.6, 7.],
    ),
    Passage::new(
        [33., 10.],
        [655., 1021., -930.],
        4.,
        0.72,
        [6.1, 7., 15.2, 4.7],
    ),
    // Upper Bay anchorage 20-D. The small surge about the anchor
    // leaves the full length of this ship clear of the island ferry.
    Passage::new(
        [154., 24.],
        [1510., -105., -105.],
        0.,
        0.,
        [13., -72., 22., 69.],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_commuter_is_always_visible_and_routes_wrap_out_of_sight() {
        for ship in &PASSAGES {
            assert_eq!(ship.pose(0.)[0], ship.pose(1024.)[0]);
            assert!((ship.pose(0.)[1] - ship.pose(1024.)[1]).abs() < 0.001);
            assert!((ship.end - ship.start).abs() * ship.cycles / 1024. < 13.);
        }
        for tick in 0..4096 {
            let visible = PASSAGES[..2].iter().any(|s| {
                let [x, z, len, _] = s.pose(tick as f32 / 4.);
                let span = len.abs() * 0.5;
                z - span > x * 1.07 && z + span < -x * 0.61
            });
            assert!(visible, "no ferry at tick {tick}");
            for bank in [-1., 1.] {
                // Include the interruptions from the mullions in the
                // centre of each window, in angular coordinates.
                assert!(
                    PASSAGES.iter().any(|ship| {
                        let [x, z, _, _] = ship.pose(tick as f32 / 4.);
                        if x * bank < 0. {
                            return false;
                        }
                        let q = z / x.abs();
                        if bank < 0. {
                            (-0.569..0.551).contains(&q)
                                && (q + 0.05).abs() > 0.036
                                && (q - 0.29).abs() > 0.033
                                && (q + 0.32).abs() > 0.033
                        } else {
                            // The sill and sofa hide near water. Require the entire
                            // hull in an unobstructed sector of the narrower pane.
                            let half = ship.length / (2. * x);
                            x > 650.
                                && q - half > -0.169
                                && q + half < 0.331
                                && (q - 0.099).abs() > half + 0.016
                        }
                    }),
                    "empty traffic lane at tick {tick} on bank {bank}"
                );
            }
        }
    }
}
