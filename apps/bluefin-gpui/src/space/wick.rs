//! Local candle time, independent of playback speed, UTC and house lights.
//! Both graphics paths use one pose for the mesh and its irradiance.
pub const STILL: [f32; 4] = [0., 0., 1., 1.];

// Smooth value noise models successive puffs of warm air. Different
// timescales drive the lateral draught and the faster plume oscillation.
fn gust(t: f64, seed: u32) -> f32 {
    let sample = |i: u32| {
        let mut h = i.wrapping_add(seed).wrapping_mul(0x9e3779b9);
        h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
        (h ^ (h >> 15)) as f32 * (2. / u32::MAX as f32) - 1.
    };
    let i = t.floor() as u32;
    let f = t.fract() as f32;
    let a = sample(i);
    a + (sample(i.wrapping_add(1)) - a) * f * f * (3. - 2. * f)
}

pub fn pose(seconds: f64) -> [f32; 4] {
    let drift = gust(seconds * 1.8, 181);
    let plume = gust(seconds * 6.2, 91);
    let eddy = gust(seconds * 11.7, 37);
    let lean = drift * 0.0038 + gust(seconds * 4.23, 401) * 0.0019;
    let depth = gust(seconds * 2.7, 311) * 0.0026;
    let height = 1. + plume * 0.17 + eddy * 0.052 - 0.05 * drift.abs();
    // A longer luminous column brightens the wax and every receiver.
    let power = 1. + plume * 0.154 + eddy * 0.061 + gust(seconds * 2.15, 73) * 0.075;
    [lean, depth, height, power]
}

#[test]
fn flame_does_not_jump_detach_or_go_out() {
    let mut last = pose(0.);
    let mut dim = 1_f32;
    let mut peak = 1_f32;
    for i in 1..7201 {
        let [x, z, h, p] = pose(i as f64 / 120.);
        assert!(x.hypot(z) < 0.0065 && (0.72..1.23).contains(&h));
        assert!((0.7..1.3).contains(&p));
        assert!((last[3] - p).abs() < 0.055 && (last[0] - x).abs() < 0.0005);
        last = [x, z, h, p];
        dim = dim.min(p);
        peak = peak.max(p);
    }
    assert!(dim < 0.83 && peak > 1.17);
}

// Dimensions from the glass jar and its paraffin fill in table.py. The
// residual heel keeps the flame above the base. A fresh votive is placed
// when the player first enters the Penthouse in each playback session.
const POOL_RADIUS: f64 = 0.030;
const USABLE_DEPTH: f64 = 0.026;
const DENSITY: f64 = 900.; // kg/m³
const HEAT: f64 = 43.8e6; // J/kg, NIST effective heat of combustion
const THERMAL_WATTS: f64 = 44.; // assumed for this short, single wick
const KG_PER_METRE: f64 = std::f64::consts::PI * POOL_RADIUS * POOL_RADIUS * DENSITY;
const LIFETIME: f64 = USABLE_DEPTH * KG_PER_METRE * HEAT / THERMAL_WATTS;

// Fuel consumption follows mean thermal power. The visible emission
// fluctuates much faster than the molten pool can respond thermally.
// Return tip deflection, length and power, then melt depth and RGB gain.
pub fn burn(seconds: f64, reduced: bool) -> [f32; 8] {
    let age = seconds.clamp(0., LIFETIME);
    let [x, z, h, p] = if reduced { STILL } else { pose(age) };
    let level = age * THERMAL_WATTS / (HEAT * KG_PER_METRE);
    let remaining = ((LIFETIME - age) / 12.).min(1.) as f32;
    let strength = remaining * remaining * (3. - 2. * remaining);
    // Relative Planck radiance in three bands, referenced to the Cycles
    // bake. In the visible Wien tail the omitted term is below 0.003%.
    let kelvin = 1850. + (p - 1.) * 246. - (1. - strength) * 190.;
    let delta = 0.014387769 * (1. / 1850. - 1. / kelvin);
    let r = (delta / 650e-9).exp();
    let g = (delta / 550e-9).exp();
    let b = (delta / 455e-9).exp();
    let gain = 1. / (0.213 * r + 0.715 * g + 0.072 * b);
    [
        x,
        z,
        h * strength,
        p * strength,
        level as f32,
        r * gain,
        g * gain,
        b * gain,
    ]
}

#[test]
fn fuel_is_finite_and_motion_preference_preserves_the_burn_rate() {
    let start = burn(0., true);
    assert_eq!(&start[..5], &[0., 0., 1., 1., 0.]);
    assert_eq!(burn(7200., true)[4], burn(7200., false)[4]);
    assert!((burn(LIFETIME / 2., false)[4] - 0.013).abs() < 1e-6);
    assert!((3600. * THERMAL_WATTS / HEAT - 0.003616).abs() < 1e-6);
    let end = burn(LIFETIME + 10., false);
    assert_eq!(&end[2..5], &[0., 0., 0.026]);
    for age in [1., 100., 900., LIFETIME - 1.] {
        let [_, _, _, _, _, r, g, b] = burn(age, false);
        assert!((0.213 * r + 0.715 * g + 0.072 * b - 1.).abs() < 1e-5);
    }
}
