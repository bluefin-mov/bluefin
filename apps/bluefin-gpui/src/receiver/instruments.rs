//! Simulation parameters are independent of display refresh and sound device rate.
//! Reference for the VU step response: ITU-R BS.2103-1, meter characteristics.
//! The drive is average rectified voltage. In this receiver a -18 dBFS peak
//! sine is 0 VU. The right-hand mechanical stop is +3 VU.
#[derive(Default)]
pub(crate) struct Movement {
    last: Option<f64>,
    position: [f32; 2],
    velocity: [f32; 2],
}

#[cfg(any(test, target_family = "wasm"))]
pub(crate) fn rectified(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.;
    }
    let voltage = samples.iter().map(|x| x.abs()).sum::<f32>() / samples.len() as f32;
    // Sine peak at full travel is 10^((-18 + 3)/20).
    voltage * std::f32::consts::FRAC_PI_2 / 0.177_827_94
}

// A 9 dB input pad on the meter branch gives compressed broadcasts room
// above nominal level. Do not attenuate the audio sent to the speakers.
#[cfg(any(test, target_family = "wasm"))]
pub(crate) fn broadcast_level(samples: &[f32]) -> f32 {
    rectified(samples) * 0.354_813_4
}

/// Decorative modulation for unsampled broadcasts. Sample the same smooth
/// envelope at any refresh rate. Both channels share the main dynamics, with
/// smaller independent accents. No input samples or audio nodes are needed.
pub(crate) fn simulated(millis: f64, volume: f32) -> [f32; 2] {
    fn envelope(t: f64, seed: u32) -> f32 {
        let random = |n: u32| {
            let x = (n ^ seed).wrapping_mul(0x9e37_79b9);
            let x = (x ^ (x >> 16)).wrapping_mul(0x85eb_ca6b);
            (x >> 8) as f32 / 16_777_216.
        };
        let n = t as u64 as u32;
        let f = t.fract() as f32;
        let a = random(n);
        a + (random(n.wrapping_add(1)) - a) * f * f * (3. - 2. * f)
    }
    let body = 0.08 + 0.34 * envelope(millis / 527., 19) + 0.42 * envelope(millis / 137., 23);
    [41, 71].map(|seed| volume.clamp(0., 1.) * (body + 0.16 * envelope(millis / 103., seed)))
}

impl Movement {
    pub(crate) fn update(&mut self, now: f64, signal: [f32; 2]) -> [f32; 2] {
        // Exact damped oscillator with a held input. These poles solve
        // y(0.300) = 0.99 and exp(-decay * PI / frequency) = 0.0125.
        let dt = ((now - self.last.replace(now).unwrap_or(now)) * 0.001).clamp(0., 2.) as f32;
        let decay = 10.981_361;
        let frequency = 7.872_833;
        let k = decay * decay + frequency * frequency;
        let damping = (-decay * dt).exp();
        let (sin, cos) = (frequency * dt).sin_cos();
        for (i, level) in signal.into_iter().enumerate() {
            let target = level.clamp(0., 1.);
            let error = self.position[i] - target;
            let v = self.velocity[i];
            let x = target + damping * (error * cos + (v + decay * error) * sin / frequency);
            self.velocity[i] = if (0.0..=1.0).contains(&x) {
                damping * (v * cos - (k * error + decay * v) * sin / frequency)
            } else {
                0.
            };
            self.position[i] = x.clamp(0., 1.);
        }
        self.position
    }
}

// Synthetic off-station noise only. No access to the microphone or an RF
// receiver. The AM profile uses a narrow IF and impulsive interference.
// FM discriminator noise rises with frequency before BS.450 de-emphasis.
#[cfg(any(test, target_family = "wasm"))]
pub(crate) fn hiss(
    samples: &mut [f32],
    seed: &mut u32,
    rate: f32,
    volume: f32,
    am: bool,
    north_america: bool,
) {
    if samples.is_empty() {
        return;
    }
    let mut random = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        (*seed as i32) as f32 / i32::MAX as f32
    };
    let pole = |hz: f32| 1. - (-std::f32::consts::TAU * hz / rate).exp();
    let bandwidth = pole(if am { 4500. } else { 15000. });
    let dc = pole(if am { 140. } else { 30. });
    let tau = if north_america { 75e-6 } else { 50e-6 };
    let deemphasis = 1. - (-1. / (rate * tau)).exp();
    let (mut slow, mut previous, mut baseband, mut filtered, mut output) = (0., 0., 0., 0., 0.);
    let mut impulse = 0.;
    let impulse_decay = (-1. / (rate * 0.00068)).exp();
    let last = samples.len() - 1;
    let mut power = 0.;
    for sample in samples.iter_mut() {
        let noise = (random() + random() + random() + random()) * 0.5;
        if am {
            if random().abs() < 28. / rate {
                impulse = random() * 3.2;
            }
            impulse *= impulse_decay;
            baseband = noise + impulse;
        } else {
            let slope = noise - previous;
            previous = noise;
            baseband += deemphasis * (slope - baseband);
        }
        filtered += bandwidth * (baseband - filtered);
        output += bandwidth * (filtered - output);
        slow += dc * (output - slow);
        *sample = output - slow;
        power += *sample * *sample;
    }
    // Normalize before the short raised-cosine squelch ramps. Changing the
    // hardware sample rate should change neither the envelope nor loudness.
    let gain = 0.024 * volume.clamp(0., 1.) / (power / samples.len() as f32).sqrt().max(0.001);
    for (i, sample) in samples.iter_mut().enumerate() {
        let ramp = (i as f32 / (rate * 0.008))
            .min((last - i) as f32 / (rate * 0.032))
            .min(1.);
        let window = 0.5 - 0.5 * (ramp * std::f32::consts::PI).cos();
        *sample = (*sample * gain).clamp(-0.155, 0.155) * window;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_tone_and_needle_ballistics() {
        let tone: Vec<_> = (0..4800)
            .map(|i| 0.12589254 * (i as f32 * std::f32::consts::TAU / 48.).sin())
            .collect();
        let target = rectified(&tone);
        assert!((target - 0.70795).abs() < 0.002);
        for hz in [30, 60, 90, 120, 144, 240] {
            let mut vu = Movement::default();
            for i in 0..hz {
                let t = i as f64 * 1000. / hz as f64;
                if t < 300. {
                    vu.update(t, [target, 0.]);
                }
            }
            let [left, right] = vu.update(300., [target, 0.]);
            assert!((left / target - 0.99).abs() < 0.0001);
            assert_eq!(right, 0.);
            let peak = vu.update(399., [target, 0.])[0] / target;
            assert!((1.01..=1.015).contains(&peak));
            vu.update(2400., [target, 0.]);
            assert!((vu.update(2700., [0., 0.])[0] / target - 0.01).abs() < 0.0001);
            assert_eq!(vu.update(2800., [0., 0.])[0], 0.);
        }
    }
    #[test]
    fn loud_broadcasts_leave_travel_and_the_dial_changes_the_measured_level() {
        let tone = |peak: f32| {
            let wave: Vec<_> = (0..4800)
                .map(|i| peak * (i as f32 * std::f32::consts::TAU / 48.).sin())
                .collect();
            broadcast_level(&wave)
        };
        let loud = tone(0.44);
        assert!((0.85..0.90).contains(&loud));
        assert!((tone(0.22) - loud * 0.5).abs() < 0.001);
        assert_eq!(tone(0.), 0.);
        let mut vu = Movement::default();
        assert_eq!(vu.update(30000., [loud, 0.]), [0., 0.]);
        assert!(vu.update(30300., [loud, 0.])[0] > 0.8);
        // Release starts with forward velocity. For a 300 ms pulse the
        // response at 600 ms is step(0.6) - step(0.3).
        let residual = vu.update(30600., [0., 0.])[0] / loud;
        assert!((residual - 0.011903).abs() < 0.0001);
        assert_eq!(vu.update(30700., [0., 0.]), [0., 0.]);
    }

    #[test]
    fn simulated_stereo_tracks_volume_and_settles_when_silent() {
        let mut movement = Movement::default();
        let (mut lo, mut hi) = (1_f32, 0_f32);
        for frame in 0..600 {
            let t = frame as f64 * 1000. / 60.;
            let full = simulated(t, 1.);
            assert_eq!(simulated(t, 0.5), full.map(|n| n / 2.));
            assert_eq!(simulated(t, 0.), [0.; 2]);
            let [l, r] = movement.update(t, full);
            assert!((l - r).abs() < 0.17);
            if frame > 30 {
                lo = lo.min(l);
                hi = hi.max(l);
            }
        }
        assert!(hi - lo > 0.3);
        assert_eq!(movement.update(10_500., simulated(10_500., 0.)), [0.; 2]);
    }
    #[test]
    fn detuning_is_windowed_rate_aware_and_band_limited() {
        for rate in [44100., 48000., 96000.] {
            let mut energy = [0.; 2];
            for (i, am) in [true, false].into_iter().enumerate() {
                let mut samples = vec![0.; (rate * 0.118) as usize];
                hiss(&mut samples, &mut 42, rate, 1., am, true);
                assert!(samples.iter().all(|x| x.abs() <= 0.155));
                assert_eq!(samples[0], 0.);
                assert_eq!(samples.last(), Some(&0.));
                let rms =
                    (samples.iter().map(|v| v * v).sum::<f32>() / samples.len() as f32).sqrt();
                assert!((0.015..0.026).contains(&rms));
                energy[i] = samples
                    .windows(2)
                    .map(|p| (p[1] - p[0]).powi(2))
                    .sum::<f32>();
                hiss(&mut samples, &mut 123, rate, 0., am, false);
                assert!(samples.iter().all(|x| *x == 0.));
            }
            assert!(energy[1] > energy[0] * 2.);
        }
    }
}
