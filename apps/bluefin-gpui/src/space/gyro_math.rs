/// Clockwise horizon angle on the displayed screen, in radians.
/// Keep the last reliable roll when looking nearly straight up or down.
pub(super) fn gravity_roll(beta: f64, gamma: f64, screen_angle: f64) -> Option<f32> {
    if !(-180.0..=180.0).contains(&beta)
        || !(-90.0..=90.0).contains(&gamma)
        || !screen_angle.is_finite()
    {
        return None;
    }

    // Project world up onto the phone, then express it in screen axes.
    // Clockwise roll moves the room's up vector toward screen right.
    let (sb, cb) = beta.to_radians().sin_cos();
    let right = -cb * gamma.to_radians().sin();
    if right.hypot(sb) < 0.1 {
        return None;
    }
    let (ss, cs) = screen_angle.rem_euclid(360.0).to_radians().sin_cos();
    let screen_right = cs * right - ss * sb;
    let screen_top = ss * right + cs * sb;
    Some(screen_right.atan2(screen_top) as f32)
}

#[derive(Default)]
pub(super) struct Motion {
    previous: Option<Pose>,
}

#[derive(Clone, Copy)]
struct Pose {
    alpha: Option<f64>,
    screen: f64,
    // Rear-facing direction before applying alpha, in east/north/down axes.
    east: f64,
    north: f64,
    down: f64,
    // Screen basis for when the rear camera points straight up or down.
    right_heading: f64,
    top_height: f64,
}

impl Pose {
    fn angles(self, flat: bool) -> (f64, f64) {
        if flat {
            (-self.right_heading, self.down.atan2(self.top_height))
        } else {
            (
                self.east.atan2(self.north),
                self.down.atan2(self.east.hypot(self.north)),
            )
        }
    }
}

impl Motion {
    /// DeviceOrientation degrees in, additive room radians (right, down) out.
    /// Keep no absolute camera state so a touch adjustment survives the next event.
    pub(super) fn sample(
        &mut self,
        alpha: Option<f64>,
        beta: f64,
        gamma: f64,
        screen_angle: f64,
    ) -> Option<(f32, f32)> {
        if alpha.is_some_and(|a| !(0.0..=360.0).contains(&a))
            || !(-180.0..=180.0).contains(&beta)
            || !(-90.0..=90.0).contains(&gamma)
            || !screen_angle.is_finite()
        {
            return None;
        }

        // Intrinsic Z-X-Y rotation. Factor out the final world rotation
        // about vertical (alpha) so we can still track tilt without it.
        let screen = screen_angle.rem_euclid(360.0);
        let (sb, cb) = beta.to_radians().sin_cos();
        let (sg, cg) = gamma.to_radians().sin_cos();
        let (ss, cs) = screen.to_radians().sin_cos();
        let pose = Pose {
            alpha: alpha.map(f64::to_radians),
            screen,
            east: -sg,
            north: sb * cg,
            down: cb * cg,
            right_heading: (cs * sb * sg - ss * cb).atan2(cs * cg),
            top_height: cs * sb - ss * cb * sg,
        };
        let previous = self.previous.replace(pose)?;
        if screen != previous.screen {
            return None;
        }

        // Near either pole the forward azimuth is ill-conditioned. Use the
        // same basis at both ends of the step to avoid a jump on transition.
        let flat = pose.down.abs().max(previous.down.abs()) > 0.97;
        let (yaw, pitch) = pose.angles(flat);
        let (old_yaw, old_pitch) = previous.angles(flat);
        let dy = match (pose.alpha, previous.alpha) {
            (Some(a), Some(b)) => {
                let turn = yaw - old_yaw - (a - b);
                turn.sin().atan2(turn.cos())
            }
            _ => 0.0,
        };
        let dp = pitch - old_pitch;
        // Suppress roundoff at equivalent Euler representations, with no
        // perceptual dead zone for slow turns.
        (dy.abs() + dp.abs() > 1e-12).then_some((dy as f32, dp as f32))
    }
}

/// A deliberate two-finger twist calibrates level. Ordinary pinch
/// jitter stays inside a four-degree dead zone.
pub(super) fn twist(start: f32, angle: f32, dx: f32, dy: f32) -> f32 {
    if dx.hypot(dy) < 12. {
        return start;
    }
    let turn = dy.atan2(dx) - angle;
    let delta = turn.sin().atan2(turn.cos());
    let trim = start + delta.signum() * (delta.abs() - 4_f32.to_radians()).max(0.);
    trim.sin().atan2(trim.cos())
}

#[cfg(test)]
mod tests {
    use super::{Motion, gravity_roll};

    #[test]
    fn horizon_stays_level_in_portrait_and_both_landscapes() {
        for (beta, gamma, screen) in [
            (90., 0., 0.),
            (65., 0., 0.),
            (0., -90., 90.),
            (0., 90., 270.),
            (0., 72., -90.),
            (-90., 0., 180.),
        ] {
            assert!(gravity_roll(beta, gamma, screen).unwrap().abs() < 1e-6);
        }
    }

    #[test]
    fn horizon_is_clockwise_when_the_right_edge_is_raised() {
        for (beta, gamma, screen, expected) in [
            (45., -90., 0., 45.),
            (45., 90., 0., -45.),
            (30., -90., 90., -30.),
            (30., 90., 270., 30.),
        ] {
            let degrees = gravity_roll(beta, gamma, screen).unwrap().to_degrees();
            assert!((degrees - expected).abs() < 0.0001);
        }
        let inverted = gravity_roll(-90., 0., 0.).unwrap();
        assert!((inverted.abs() - std::f32::consts::PI).abs() < 1e-6);
    }

    #[test]
    fn horizon_ignores_unreliable_gravity_and_invalid_readings() {
        for (beta, gamma, screen) in [
            (0., 0., 0.),
            (1., 1., 90.),
            (179., 0., 270.),
            (f64::NAN, 1., 0.),
            (181., 0., 0.),
            (90., -91., 0.),
            (90., 0., f64::INFINITY),
        ] {
            assert_eq!(gravity_roll(beta, gamma, screen), None);
        }
    }

    fn check(delta: Option<(f32, f32)>, right: f32, down: f32) {
        let (yaw, pitch) = delta.expect("camera should move");
        assert!((yaw.to_degrees() - right).abs() < 0.0001, "{yaw} rad");
        assert!((pitch.to_degrees() - down).abs() < 0.0001, "{pitch} rad");
    }

    #[test]
    fn portrait_wraps_in_both_directions_and_uses_each_new_pose() {
        let mut m = Motion::default();
        assert_eq!(m.sample(Some(359.), 90., 0., 0.), None);
        check(m.sample(Some(1.), 80., 0., 0.), -2., 10.);
        check(m.sample(Some(358.), 95., 0., 0.), 3., -15.);
        assert_eq!(m.sample(Some(358.), 95., 0., 0.), None);
    }

    #[test]
    fn portrait_vertical_uses_combined_alpha_and_gamma() {
        let mut m = Motion::default();
        m.sample(Some(20.), 90., 0., 0.);
        assert_eq!(m.sample(Some(0.), 90., 20., 0.), None);
        check(m.sample(Some(0.), 90., 10., 0.), 10., 0.);
    }

    #[test]
    fn landscape_tilt_crosses_the_euler_boundary_on_both_sides() {
        for sign in [1., -1.] {
            let mut m = Motion::default();
            let screen = sign * 90.;
            let a = 180. - screen;
            m.sample(Some(a), 0., -sign * 80., screen);
            check(m.sample(Some(a - 5.), 0., -sign * 90., screen), 5., -10.);
            check(
                m.sample(Some(360. - a - 5.), 180., sign * 80., screen),
                0.,
                -10.,
            );
        }
    }

    #[test]
    fn screen_change_rebases_once() {
        let mut m = Motion::default();
        m.sample(Some(30.), 45., 0., 0.);
        assert_eq!(m.sample(Some(270.), 0., 90., -90.), None);
        check(m.sample(Some(260.), 0., 82., 270.), 10., 8.);
    }

    #[test]
    fn flat_crossings_do_not_flip_heading() {
        let mut m = Motion::default();
        m.sample(Some(30.), -1., 0., 0.);
        check(m.sample(Some(28.), 1., 0., 0.), 2., -2.);
        m.sample(Some(30.), 0., 1., 90.);
        check(m.sample(Some(28.), 0., -1., 90.), 2., -2.);
    }

    #[test]
    fn invalid_events_do_not_poison_the_reference_and_missing_alpha_keeps_tilt() {
        let mut m = Motion::default();
        m.sample(Some(200.), 90., 0., 0.);
        assert_eq!(m.sample(Some(f64::NAN), 20., 0., 0.), None);
        assert_eq!(m.sample(Some(3.), f64::INFINITY, 0., 0.), None);
        assert_eq!(m.sample(Some(3.), 10., 91., 0.), None);
        assert_eq!(m.sample(Some(3.), 10., 0., f64::NAN), None);
        check(m.sample(Some(198.), 90., 0., 0.), 2., 0.);
        check(m.sample(None, 80., 0., 0.), 0., 10.);
        check(m.sample(Some(2.), 75., 0., 0.), 0., 5.);
        check(m.sample(Some(7.), 75., 0., 0.), -5., 0.);
    }

    #[test]
    fn small_samples_accumulate_a_slow_turn() {
        let mut m = Motion::default();
        m.sample(Some(0.), 90., 0., 0.);
        let mut yaw = 0.;
        for i in 1..=1000 {
            yaw += m.sample(Some(i as f64 * 0.001), 90., 0., 0.).unwrap().0;
        }
        check(Some((yaw, 0.)), -1., 0.);
    }

    #[test]
    fn pinch_jitter_does_not_rotate_and_twist_wraps() {
        let initial = 0.2;
        assert_eq!(super::twist(initial, 0., 1., 1.), initial);
        let turn = |a: f32, b: f32| {
            let (sn, cs) = b.to_radians().sin_cos();
            (super::twist(initial, a.to_radians(), cs * 100., sn * 100.) - initial).to_degrees()
        };
        assert!(turn(179., -179.).abs() < 0.001);
        assert!((turn(170., -170.) - 16.).abs() < 0.001);
        assert!((turn(-170., 170.) + 16.).abs() < 0.001);
    }
}
