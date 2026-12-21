//! Playback cues are tied to the media timeline. Curtain movement uses a
//! separate clock so a stopped decoder can finish the closing sequence.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub(super) enum Phase {
    #[default]
    Feature,
    Credits,
    End,
}

pub(super) fn phase(
    duration: f64,
    time: f64,
    ended: bool,
    marker: Option<f64>,
    episode: bool,
) -> Phase {
    if !duration.is_finite() || duration <= 0. || !time.is_finite() {
        return Phase::Feature;
    }
    if ended {
        return Phase::End;
    }
    let start = marker.filter(|&s| s > 0. && s < duration).or_else(|| {
        // An unmarked feature has no reliable frame-accurate credits cue.
        // Limit the estimate to the tail of long-form on-demand titles.
        (duration >= 600.).then(|| {
            duration
                - if episode {
                    (duration * 0.0375).clamp(25., 90.)
                } else {
                    (duration * 0.045).clamp(30., 270.)
                }
        })
    });
    if start.is_some_and(|s| time >= s) {
        Phase::Credits
    } else {
        Phase::Feature
    }
}

pub(super) fn plan_marker(plan: &serde_json::Value) -> Option<f64> {
    let start = |item: &serde_json::Value| {
        item["creditsStartSeconds"]
            .as_f64()
            .or_else(|| item["creditsStartMs"].as_f64().map(|v| v / 1000.))
            .or_else(|| {
                item["MediaSegments"].as_array()?.iter().find_map(|s| {
                    if !credit_label(s["Type"].as_str()?) {
                        return None;
                    }
                    Some(s["StartTicks"].as_f64()? / 10_000_000.)
                })
            })
            .or_else(|| {
                item["Chapters"].as_array()?.iter().find_map(|c| {
                    if !credit_label(c["Name"].as_str()?) {
                        return None;
                    }
                    Some(c["StartPositionTicks"].as_f64()? / 10_000_000.)
                })
            })
            .filter(|s| s.is_finite() && *s > 0.)
    };
    start(plan).or_else(|| start(&plan["item"]))
}

pub(super) fn credit_label(label: &str) -> bool {
    let tag = label.trim().to_ascii_lowercase().replace(['_', '-'], " ");
    matches!(
        tag.as_str(),
        "credits"
            | "end credits"
            | "closing credits"
            | "final credits"
            | "endcredits"
            | "closing titles"
            | "outro"
            | "générique de fin"
            | "créditos finales"
            | "abspann"
            | "titoli di coda"
            | "エンドロール"
    )
}

#[derive(Default, Clone, Copy)]
pub(super) struct Curtains {
    pub at: f64,
    pub from: [f32; 2],
    pub closing: bool,
}
impl Curtains {
    pub fn change(self, now: f64, closing: bool) -> Self {
        if closing == self.closing {
            return self;
        }
        Self {
            at: now,
            from: self.position(now, false),
            closing,
        }
    }
    pub fn position(self, now: f64, reduced: bool) -> [f32; 2] {
        let elapsed = (now - self.at) as f32;
        let end = if self.closing { 0. } else { 1. };
        let ramp = |i: usize, delay: f32, seconds: f32| {
            let t = if reduced {
                1.
            } else {
                ((elapsed - delay) / seconds).clamp(0., 1.)
            };
            self.from[i] + (end - self.from[i]) * t * t * (3. - 2. * t)
        };
        if self.closing {
            [ramp(0, 420., 4800.), ramp(1, 0., 850.)]
        } else {
            [ramp(0, 140., 1950.), ramp(1, 280., 1400.)]
        }
    }
}

// With a pending video frame callback, currentTime can advance for many
// display frames without the decoder presenting a different picture. Keep
// the texture and its lighting in sync. Poll time only on fallback hosts.
pub(super) fn picture_due(last: f64, now: f64, refresh: bool, waiting: bool) -> bool {
    last < 0. || refresh || (!waiting && last != now)
}

// Weight a new decoded picture by elapsed playback time. Keep the same
// light response at different refresh rates and discard history on seeks.
pub(super) fn light_mix(last: f64, now: f64, paused: bool, rate: f64) -> f32 {
    let delta = (now - last) / rate.abs().max(0.1);
    if paused || last < 0. || !(0.0..0.45).contains(&delta) {
        1.
    } else {
        1. - (-delta as f32 / 0.115).exp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_motion_reuses_the_picture_until_the_decoder_advances() {
        assert!(picture_due(-1., 0., false, true));
        assert!(!picture_due(1., 1.016, false, true));
        // A callback or paused seek can supply a picture at the same timestamp.
        assert!(picture_due(1., 1., true, true));
        assert!(picture_due(1., 1., true, false));
        assert!(picture_due(1., 1.016, false, false));
        assert!(!picture_due(1., 1., false, false));
    }

    #[test]
    fn markers_override_estimates_and_seeking_reverses_the_cue() {
        for (t, cue) in [
            (790., Phase::Feature),
            (808., Phase::Credits),
            (799., Phase::Feature),
            (999., Phase::Credits),
        ] {
            assert_eq!(phase(1000., t, false, Some(800.), true), cue);
        }
        assert_eq!(phase(1000., 1000., false, Some(800.), true), Phase::Credits);
        assert_eq!(phase(1000., 1000., true, Some(800.), true), Phase::End);
        assert_eq!(phase(3600., 3550., false, None, true), Phase::Credits);
        assert_eq!(phase(90., 89., false, None, false), Phase::Feature);
        assert_eq!(
            phase(f64::INFINITY, 9000., true, None, false),
            Phase::Feature
        );
        assert_eq!(
            plan_marker(
                &serde_json::json!({"item":{"MediaSegments":[{"Type":"Outro","StartTicks":8000000000u64}]}})
            ),
            Some(800.)
        );
        assert!(credit_label(" End_Credits "));
        assert!(!credit_label("Opening Credits"));
        assert!(!credit_label("Post-Credits Scene"));
    }
    #[test]
    fn curtain_and_projector_finish_after_the_decoder_and_reopen_on_replay() {
        let c = Curtains::default();
        assert_eq!(c.position(2400., false), [1.; 2]);
        let close = c.change(5000., true);
        assert_eq!(close.position(5000., false), [1.; 2]);
        let half = close.position(7800., false);
        assert!(half[0] > 0.45 && half[0] < 0.55 && half[1] == 0.);
        assert_eq!(close.position(10300., false), [0.; 2]);
        assert_eq!(close.position(5000., true), [0.; 2]);
        let replay = close.change(7800., false);
        assert_eq!(replay.position(7800., false), half);
        assert_eq!(replay.position(10100., false), [1.; 2]);
    }
    #[test]
    fn light_filter_uses_elapsed_time_and_never_ghosts_after_seek() {
        let keep = 1. - light_mix(0., 1. / 24., false, 1.);
        let fast = 1. - light_mix(0., 1. / 120., false, 1.);
        assert!((keep - fast.powi(5)).abs() < 0.00001);
        assert_eq!(light_mix(0., 300., false, 1.), 1.);
        assert_eq!(light_mix(3., 3.01, true, 1.), 1.);
        assert_eq!(light_mix(3., 2.98, false, 1.), 1.);
    }
}
