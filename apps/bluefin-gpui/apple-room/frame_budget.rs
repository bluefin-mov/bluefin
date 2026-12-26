//! Budget only expensive room shading; the drawable and decoded movie stay at
//! full resolution. GPU recovery refines the room without resizing the surface.

#[derive(Default)]
pub struct FrameBudget {
    pose: Option<[f32; 6]>,
    changed: f64,
    waiting_since: Option<f64>,
    last_pressure: Option<f64>,
    recovered: f64,
    tier: usize,
    pub moving: bool,
}

impl FrameBudget {
    /// A paused movie has no decoder frame to wake the host for recovery.
    pub fn refine_at(&self) -> Option<f64> {
        (self.tier > 0)
            .then(|| (self.last_pressure.unwrap_or(0.) + 4500.).max(self.recovered + 1500.))
    }

    pub fn saturated(&mut self, now: f64) {
        let since = *self.waiting_since.get_or_insert(now);
        if now - since >= 48. && self.last_pressure.is_none_or(|last| now - last >= 300.) {
            self.tier = (self.tier + 1).min(2);
            self.last_pressure = Some(now);
            self.recovered = now;
        }
    }

    pub fn extent(
        &mut self,
        now: f64,
        size: [u32; 2],
        eye: [f32; 3],
        look: [f32; 2],
        zoom: f32,
    ) -> [u32; 2] {
        self.waiting_since = None;
        let pose = [eye[0], eye[1], eye[2], look[0], look[1], zoom];
        if self.pose.replace(pose).is_some_and(|old| old != pose) {
            self.changed = now;
            self.moving = true;
        } else if now - self.changed >= 220. {
            self.moving = false;
        }
        if self.tier > 0
            && self.last_pressure.is_some_and(|last| now - last >= 4500.)
            && now - self.recovered >= 1500.
        {
            self.tier -= 1;
            self.recovered = now;
        }
        let pixels = if self.moving {
            [921_600., 518_400., 360_000.][self.tier]
        } else {
            [1_440_000., 921_600., 518_400.][self.tier]
        };
        let scale = (pixels / (f64::from(size[0]) * f64::from(size[1])))
            .sqrt()
            .min(1.);
        size.map(|v| ((f64::from(v) * scale).round() as u32).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(budget: &mut FrameBudget, time: f64, yaw: f32) -> [u32; 2] {
        budget.extent(time, [3840, 2160], [0.; 3], [yaw, 0.], 1.)
    }

    #[test]
    fn movie_cadence_does_not_change_the_room_budget() {
        let mut budget = FrameBudget::default();
        for time in [0., 41.7, 83.4, 125.1, 250., 1000., 5000.] {
            assert_eq!(draw(&mut budget, time, 0.), [1600, 900]);
        }
    }

    #[test]
    fn motion_is_inexpensive_and_refines_after_input_stops() {
        let mut budget = FrameBudget::default();
        draw(&mut budget, 0., 0.);
        for step in 1..20 {
            let size = draw(&mut budget, step as f64 * 50., step as f32);
            assert_eq!(size, [1280, 720]);
            assert!((size[0] as f64 / size[1] as f64 - 16. / 9.).abs() < 0.002);
        }
        assert_eq!(draw(&mut budget, 1170., 19.), [1600, 900]);
    }

    #[test]
    fn only_sustained_gpu_backlog_reduces_still_resolution_and_it_recovers() {
        let mut budget = FrameBudget::default();
        draw(&mut budget, 0., 0.);
        budget.saturated(10.);
        budget.saturated(30.);
        assert_eq!(draw(&mut budget, 40., 0.), [1600, 900]);
        budget.saturated(100.);
        budget.saturated(150.);
        let reduced = draw(&mut budget, 160., 0.);
        assert_eq!(reduced, [1280, 720]);
        assert_eq!(budget.refine_at(), Some(4650.));
        budget.saturated(500.);
        budget.saturated(550.);
        assert_eq!(draw(&mut budget, 560., 0.), [960, 540]);
        assert_eq!(draw(&mut budget, 700., 0.), [960, 540]);
        assert_eq!(draw(&mut budget, 5050., 0.), reduced);
        assert_eq!(budget.refine_at(), Some(6550.));
        assert_eq!(draw(&mut budget, 6550., 0.), [1600, 900]);
        assert_eq!(budget.refine_at(), None);
    }

    #[test]
    fn never_enlarges_a_small_display_and_keeps_portrait_aspect() {
        let mut budget = FrameBudget::default();
        assert_eq!(
            budget.extent(0., [640, 360], [0.; 3], [0.; 2], 1.),
            [640, 360]
        );
        assert_eq!(
            budget.extent(20., [640, 360], [0.; 3], [1.; 2], 1.),
            [640, 360]
        );
        let size = budget.extent(40., [2160, 3840], [0.; 3], [2.; 2], 1.);
        assert_eq!(size, [720, 1280]);
        assert!((size[0] as f64 / size[1] as f64 - 9. / 16.).abs() < 0.002);
    }
}
