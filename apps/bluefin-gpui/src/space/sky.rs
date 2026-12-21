//! Apparent sky for the Penthouse. UTC in, room-space unit vectors out.
//! Solar and lunar periodic series, rotating WGS84 observer and clear-air optics.
//! The independent test fixtures use JPL DE440s.
use std::f64::consts::{PI, TAU};

type V = [f64; 3];
fn unit(p: V) -> V {
    let r = dot(p, p).sqrt();
    p.map(|a| a / r)
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn angle(d: f64) -> f64 {
    d.to_radians().rem_euclid(TAU)
}
fn tilt([x, y, z]: V, eps: f64) -> V {
    let (s, c) = eps.sin_cos();
    [x, y * c - z * s, y * s + z * c]
}
fn spin([x, y, z]: V, a: f64) -> V {
    let (s, c) = a.sin_cos();
    [x * c - y * s, x * s + y * c, z]
}
fn prec([x, y, z]: V, t: f64) -> V {
    // Apply the inverse J2000 -> date precession to the three local
    // basis vectors once, rather than rotating every star on the CPU.
    let sec = PI / (180. * 3600.);
    let a = (2306.2181 + 0.30188 * t) * t * sec;
    let b = (2306.2181 + 1.09468 * t) * t * sec;
    let (s, c) = ((2004.3109 - 0.42665 * t) * t * sec).sin_cos();
    let [x, y, z] = spin([x, y, z], -b);
    spin([c * x + s * z, y, c * z - s * x], -a)
}

// Viewpoint above Upper New York Bay. Bearings are clockwise from true
// north. The skyline, harbour and Liberty Island share this projection.
const LAT: f64 = 40.69430;
pub const LONGITUDE: f64 = -74.03710;
const HEADING: f64 = 36.5;

// Truncated lunar periodic series in D, M, M' and F (Meeus, ch. 47).
// Units are microdegrees and metres. Keep distance terms for parallax,
// angular size, the inverse-square light path and Earth's shadow.
fn lunar(t: f64, m: f64) -> (f64, f64, f64) {
    let l = angle(218.3164477 + t * (481267.88123421 - t * 0.0015786));
    let d = angle(297.8501921 + t * (445267.1114034 - t * 0.0018819));
    let p = angle(134.9633964 + t * (477198.8675055 + t * 0.0087414));
    let f = angle(93.272095 + t * (483202.0175233 - t * 0.0036539));
    let e = 1. - t * (0.002516 + 0.0000074 * t);
    let arg = |[a, b, c, k]: [i8; 4]| {
        let scale = match b.abs() {
            0 => 1.,
            1 => e,
            _ => e * e,
        };
        (
            a as f64 * d + b as f64 * m + c as f64 * p + k as f64 * f,
            scale,
        )
    };
    let a1 = angle(119.75 + 131.849 * t);
    let a2 = angle(53.09 + 479264.29 * t);
    let a3 = angle(313.45 + 481266.484 * t);
    let mut dl = 3958. * a1.sin() + 1962. * (l - f).sin() + 318. * a2.sin();
    let mut dr = 0.;
    for (index, longitude, range) in [
        ([0, 0, 1, 0], 6288774, -20905355),
        ([2, 0, -1, 0], 1274027, -3699111),
        ([2, 0, 0, 0], 658314, -2955968),
        ([0, 0, 2, 0], 213618, -569925),
        ([0, 1, 0, 0], -185116, 48888),
        ([0, 0, 0, 2], -114332, -3149),
        ([2, 0, -2, 0], 58793, 246158),
        ([2, -1, -1, 0], 57066, -152138),
        ([2, 0, 1, 0], 53322, -170733),
        ([2, -1, 0, 0], 45758, -204586),
        ([0, 1, -1, 0], -40923, -129620),
        ([1, 0, 0, 0], -34720, 108743),
        ([0, 1, 1, 0], -30383, 104755),
        ([2, 0, 0, -2], 15327, 10321),
        ([0, 0, 1, 2], -12528, 0),
        ([0, 0, 1, -2], 10980, 79661),
        ([4, 0, -1, 0], 10675, -34782),
        ([0, 0, 3, 0], 10034, -23210),
        ([4, 0, -2, 0], 8548, -21636),
        ([2, 1, -1, 0], -7888, 24208),
        ([2, 1, 0, 0], -6766, 30824),
        ([1, 0, -1, 0], -5163, -8379),
        ([1, 1, 0, 0], 4987, -16675),
        ([2, -1, 1, 0], 4036, -12831),
        ([2, 0, 2, 0], 3994, -10445),
        ([4, 0, 0, 0], 3861, -11650),
        ([2, 0, -3, 0], 3665, 14403),
        ([0, 1, -2, 0], -2689, -7003),
        ([2, 0, -1, 2], -2602, 0),
        ([2, -1, -2, 0], 2390, 10056),
        ([1, 0, 1, 0], -2348, 6322),
        ([2, -2, 0, 0], 2236, -9884),
        ([0, 1, 2, 0], -2120, 5751),
        ([0, 2, 0, 0], -2069, 0),
        ([2, -2, -1, 0], 2048, -4950),
        ([2, 0, 1, -2], -1773, 4130),
        ([2, 0, 0, 2], -1595, 0),
        ([4, -1, -1, 0], 1215, -3958),
        ([0, 0, 2, 2], -1110, 0),
        ([3, 0, -1, 0], -892, 3258),
        ([2, 1, 1, 0], -810, 2616),
        ([4, -1, -2, 0], 759, -1897),
        ([0, 2, -1, 0], -713, -2117),
        ([2, 2, -1, 0], -700, 2354),
        ([2, 1, -2, 0], 691, 0),
        ([2, -1, 0, -2], 596, 0),
        ([4, 0, 1, 0], 549, -1423),
        ([0, 0, 4, 0], 537, -1117),
        ([4, -1, 0, 0], 520, -1571),
        ([1, 0, -2, 0], -487, -1739),
        ([2, 1, 0, -2], -399, 0),
        ([0, 0, 2, -2], -381, -4421),
        ([1, 1, 1, 0], 351, 0),
        ([3, 0, -2, 0], -340, 0),
        ([4, 0, -3, 0], 330, 0),
        ([2, -1, 2, 0], 327, 0),
        ([0, 2, 1, 0], -323, 1165),
        ([1, 1, -1, 0], 299, 0),
        ([2, 0, 3, 0], 294, 0),
        ([2, 0, -1, -2], 0, 8752),
    ] {
        let (a, w) = arg(index);
        let (s, c) = a.sin_cos();
        dl += w * s * (longitude as f64);
        dr += w * c * (range as f64);
    }
    let mut db = -2235. * l.sin()
        + 382. * a3.sin()
        + 175. * ((a1 - f).sin() + (a1 + f).sin())
        + 127. * (l - p).sin()
        - 115. * (l + p).sin();
    for (index, latitude) in [
        ([0, 0, 0, 1], 5128122),
        ([0, 0, 1, 1], 280602),
        ([0, 0, 1, -1], 277693),
        ([2, 0, 0, -1], 173237),
        ([2, 0, -1, 1], 55413),
        ([2, 0, -1, -1], 46271),
        ([2, 0, 0, 1], 32573),
        ([0, 0, 2, 1], 17198),
        ([2, 0, 1, -1], 9266),
        ([0, 0, 2, -1], 8822),
        ([2, -1, 0, -1], 8216),
        ([2, 0, -2, -1], 4324),
        ([2, 0, 1, 1], 4200),
        ([2, 1, 0, -1], -3359),
        ([2, -1, -1, 1], 2463),
        ([2, -1, 0, 1], 2211),
        ([2, -1, -1, -1], 2065),
        ([0, 1, -1, -1], -1870),
        ([4, 0, -1, -1], 1828),
        ([0, 1, 0, 1], -1794),
        ([0, 0, 0, 3], -1749),
        ([0, 1, -1, 1], -1565),
        ([1, 0, 0, 1], -1491),
        ([0, 1, 1, 1], -1475),
        ([0, 1, 1, -1], -1410),
        ([0, 1, 0, -1], -1344),
        ([1, 0, 0, -1], -1335),
        ([0, 0, 3, 1], 1107),
        ([4, 0, 0, -1], 1021),
        ([4, 0, -1, 1], 833),
        ([0, 0, 1, -3], 777),
        ([4, 0, -2, 1], 671),
        ([2, 0, 0, -3], 607),
        ([2, 0, 2, -1], 596),
        ([2, -1, 1, -1], 491),
        ([2, 0, -2, 1], -451),
        ([0, 0, 3, -1], 439),
        ([2, 0, 2, 1], 422),
        ([2, 0, -3, -1], 421),
        ([2, 1, -1, 1], -366),
        ([2, 1, 0, 1], -351),
        ([4, 0, 0, 1], 331),
        ([2, -1, 1, 1], 315),
        ([2, -2, 0, -1], 302),
        ([0, 0, 1, 3], -283),
        ([2, 1, 1, -1], -229),
        ([1, 1, 0, -1], 223),
        ([1, 1, 0, 1], 223),
        ([0, 1, -2, -1], -220),
        ([2, 1, -1, -1], -220),
        ([1, 0, 1, 1], -185),
        ([2, -1, -2, -1], 181),
        ([0, 1, 2, 1], -177),
        ([4, 0, -2, -1], 176),
        ([4, -1, -1, -1], 166),
        ([1, 0, 1, -1], -164),
        ([4, 0, 1, -1], 132),
        ([1, 0, -1, -1], -119),
        ([4, -1, 0, -1], 115),
        ([2, -2, 0, 1], 107),
    ] {
        let (a, w) = arg(index);
        db += w * a.sin() * (latitude as f64);
    }
    (
        l + (dl * 1e-6).to_radians(),
        (db * 1e-6).to_radians(),
        385000.56 + dr * 0.001,
    )
}
const EARTH: f64 = 6378.137; // WGS84 semi-major axis, kilometres
const AU: f64 = 149_597_870.7;
pub const WORDS: usize = 72 + 8 * super::marine::PASSAGES.len();
pub type Uniforms = [f32; WORDS];

const SUN_RADIUS: f64 = 695700.;
const MOON_RADIUS: f64 = 1737.4;
const LUNAR_ALBEDO: f64 = 0.12;
const EARTH_ALBEDO: f64 = 0.434;
const FLATTENING: f64 = 1. / 298.257223563;
// A Lambert disc with unit albedo has radiance E/pi. The projected
// solid angle of the photosphere is pi*(R_sun/distance)^2. This gives
// full Moon surface radiance in units of mean photospheric radiance.
const LUNAR_RADIANCE: f64 = LUNAR_ALBEDO * (SUN_RADIUS / AU) * (SUN_RADIUS / AU);
const FULL_MOON: f64 = LUNAR_ALBEDO * (MOON_RADIUS / 384400.) * (MOON_RADIUS / 384400.);

// IAU pole and prime meridian from JPL NAIF pck00011 BODY301. Columns
// are the Moon's mean Earth, east and north axes, expressed in J2000.
fn lunar_axes(days: f64) -> [V; 3] {
    let t = days / 36525.;
    let mut ra = 269.9949 + 0.0031 * t;
    let mut dec = 66.5392 + 0.0130 * t;
    let mut w = 38.3213 + days * (13.17635815 - 1.4e-12 * days);
    for [start, rate, a, b, c] in [
        [125.045, -1935.5364525, -3.8787, 1.5419, 3.5610],
        [250.089, -3871.072905, -0.1204, 0.0239, 0.1208],
        [260.008, 475263.3328725, 0.0700, -0.0278, -0.0642],
        [176.625, 487269.629985, -0.0172, 0.0068, 0.0158],
        [357.529, 35999.0509575, 0., 0., 0.0252],
        [311.589, 964468.49931, 0.0072, -0.0029, -0.0066],
        [134.963, 477198.869325, 0., 0.0009, -0.0047],
        [276.617, 12006.300765, 0., 0., -0.0046],
        [34.226, 63863.5132425, 0., 0., 0.0028],
        [15.134, -5806.6093575, -0.0052, 0.0008, 0.0052],
        [119.743, 131.84064, 0., 0., 0.0040],
        [239.961, 6003.1503825, 0., 0., 0.0019],
        [25.053, 473327.79642, 0.0043, -0.0009, -0.0044],
    ] {
        let (s, k) = angle(start + rate * t).sin_cos();
        ra += a * s;
        dec += b * k;
        w += c * s;
    }
    [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
        .map(|p| spin(tilt(spin(p, angle(w)), angle(90. - dec)), angle(90. + ra)))
}

// Visual phase function after Krisciunas & Schaefer (degrees). Taper
// the empirical fit at conjunction where the illuminated area vanishes.
fn phase_law(alpha: f64) -> f64 {
    let deg = alpha.to_degrees();
    10_f64.powf(-0.4 * (0.026 * deg + 4e-9 * deg.powi(4))) * mix_edge((180. - deg) / 8.)
}

fn lambert(alpha: f64) -> f64 {
    ((alpha.sin() + (PI - alpha) * alpha.cos()) / PI).clamp(0., 1.)
}

// Visible-band flux relative to sunlight at one AU. A full lit hemisphere
// returns geometric albedo times squared angular radius. Successive bounces
// see the same side of the other body. Sum that geometric series explicitly.
// The first solar bounce at Earth uses a Lambert phase approximation.
struct Reflection {
    solar: f64,
    terrestrial: f64,
    received: f64,
}

fn moonlight(
    solar_output: f64,
    sun_earth: f64,
    sun_moon: f64,
    dist: f64,
    earth_phase: f64,
    phase: f64,
    shadow: f64,
    radius: f64,
) -> Reflection {
    let solar = solar_output * (AU / sun_moon).powi(2);
    let sky_at_earth = solar_output * (AU / sun_earth).powi(2);
    let earth = EARTH_ALBEDO * (EARTH / dist).powi(2);
    let moon = LUNAR_ALBEDO * (MOON_RADIUS / dist).powi(2);
    let primary = solar * shadow * phase_law(phase);
    let terrestrial =
        earth * (sky_at_earth * lambert(earth_phase) + moon * primary) / (1. - earth * moon);
    Reflection {
        solar,
        terrestrial,
        received: LUNAR_ALBEDO * radius.sin().powi(2) * (primary + terrestrial),
    }
}

// Normalized disc integral for the Lommel-Seeliger surface law.
fn regolith(alpha: f64) -> f64 {
    if alpha < 1e-6 {
        return 1.;
    }
    let half = alpha * 0.5;
    let integrated = 1. + half.sin() * half.tan() * (alpha * 0.25).tan().ln();
    phase_law(alpha) / integrated.max(1e-6)
}

// Integrate the solar photosphere in concentric rings. The limb is
// dimmer than the centre, including during partial and annular eclipses.
fn photosphere(r: f64, b: f64, d: f64) -> f64 {
    if d >= r + b {
        return 1.;
    }
    if d + r <= b {
        return 0.;
    }
    let mut energy = 0.;
    let mut last = 0.;
    for k in 1..=24 {
        let a = k as f64 / 24.;
        let cumulative = a * visible(r * a.sqrt(), b, d);
        energy += (cumulative - last) * (0.4 + 0.6 * (1. - a + 0.5 / 24.).sqrt());
        last = cumulative;
    }
    (energy / 0.8).clamp(0., 1.)
}

// Unused area in the existing city texture, outside all façade filters.
// Use constant neutral terrain when an optional asset cannot be fetched.
pub fn install_surface(atlas: &mut image::RgbaImage, grid: Option<&[u8]>) {
    if atlas.dimensions() != (1536, 512) {
        return;
    }
    let mut pairs = grid
        .filter(|v| v.len() == 21760)
        .unwrap_or_default()
        .chunks_exact(2);
    for w in [128, 64, 32, 16] {
        for y in 0..w / 2 {
            for x in 0..w {
                let pair = pairs.next().unwrap_or(&[128, 128]);
                atlas.put_pixel(
                    1284 + x,
                    388 - w + y,
                    image::Rgba([pair[0], pair[1], 0, 255]),
                );
            }
        }
    }
}

fn difference(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn length(v: V) -> f64 {
    dot(v, v).sqrt()
}
fn mix_edge(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Visible area of a circular source behind a nearer opaque sphere.
// All arguments are angular radii or angular separation, in radians.
fn visible(r: f64, b: f64, d: f64) -> f64 {
    if d >= r + b {
        return 1.;
    }
    if d <= (r - b).abs() {
        return (1. - (b / r).powi(2)).max(0.);
    }
    let x = (d * d + r * r - b * b) / (2. * d);
    let segment = |radius: f64, s: f64| {
        let a = (s / radius).clamp(-1., 1.).acos();
        radius * radius * (a - 0.5 * (2. * a).sin())
    };
    (1. - (segment(r, x) + segment(b, d - x)) / (PI * r * r)).clamp(0., 1.)
}

// Standard clear air at the seat. The low-altitude limit keeps the
// Saemundsson expression out of its singularity below the horizon.
fn bend(alt: f64) -> f64 {
    let h = alt.to_degrees().max(-1.);
    let correction = (1.02 / 60.) / angle(h + 10.3 / (h + 5.11)).tan();
    alt + correction.max(0.).to_radians() * 0.993 * mix_edge(alt.to_degrees() + 2.)
}

fn direction(v: V, alt: f64) -> V {
    let (s, c) = alt.sin_cos();
    let xz = v[0].hypot(v[2]).max(1e-14);
    [v[0] * c / xz, s, v[2] * c / xz]
}

// Relative air mass (Kasten & Young 1989). Optical depths approximate
// clear maritime air at red, green and blue wavelengths. Calibrate to
// zenith white. Geometric phase and orbital positions remain airless.
fn transmission(alt: f64, radius: f64) -> V {
    let h = alt.max(0.);
    let depth = 1. / (h.sin() + 0.50572 * (h.to_degrees() + 6.07995).powf(-1.6364));
    let horizon = -(2. * 0.060 / EARTH).sqrt();
    let up = mix_edge(0.5 + (alt - horizon) / (2. * radius));
    [0.086, 0.155, 0.305].map(|tau| up * ((1. - depth) * tau).exp())
}

// Approximate the fraction of a disc visible from the windows using
// the same surveyed footprints as the city. Rendering uses depth tests
// against the detailed mesh. This separate mask avoids casting direct
// light through towers without needing a shadow pass each frame.
fn skyline(v: V, r: f64) -> [f64; 2] {
    if v[1] > 0.38 || v[1] < -0.012 {
        return [1.; 2];
    }
    let run = v[0].hypot(v[2]);
    let (dx, dz) = (v[0] / run, v[2] / run);
    let mut open = [1.; 2];
    for row in include_bytes!("../../assets/skyline.bin").chunks_exact(10) {
        let metres = |i: usize| i16::from_le_bytes([row[i], row[i + 1]]) as f64 * 0.25;
        let x = metres(0);
        let z = metres(2);
        let along = x * dx + z * dz;
        if along <= 0. {
            continue;
        }
        let across = (x * dz - z * dx).abs();
        let size = along * r;
        if across > f64::from(row[6].max(row[7])) + size {
            continue;
        }
        let above = v[1] / run * along - metres(4);
        if above - 60. >= size {
            continue;
        }
        let (s, c) = (row[8] as f64 * PI / 512.).sin_cos();
        let width = 0.5
            * ((c * dz - s * dx).abs() * row[6] as f64 + (s * dz + c * dx).abs() * row[7] as f64);
        // A reflection in a horizontal plane is seen from the virtual
        // seat 60 m below water. A rooftop can hide the reflected disc
        // before it hides the direct one. Reuse the same footprint pass.
        for (visibility, height) in open.iter_mut().zip([60., -60.]) {
            let gap = (above + height).max(across - width);
            *visibility = f64::min(*visibility, mix_edge(0.5 + gap / (2. * size)));
        }
        if open[0] == 0. {
            break;
        }
    }
    open
}

fn room([east, up, north]: V) -> V {
    let (s, c) = angle(HEADING).sin_cos();
    [-s * east - c * north, up, -c * east + s * north]
}

fn solar_orbit(t: f64) -> (f64, f64, f64) {
    let g = angle(357.52911 + t * (35999.05029 - 0.0001537 * t));
    let center = ((1.914602 - t * (0.004817 + 0.000014 * t)) * g.sin()
        + (0.019993 - 0.000101 * t) * (2. * g).sin()
        + 0.000289 * (3. * g).sin())
    .to_radians();
    let ecc = 0.016708634 - t * (0.000042037 + 0.0000001267 * t);
    let au = 1.000001018 * (1. - ecc * ecc) / (1. + ecc * (g + center).cos());
    (g, center, au)
}

// Keep the user's local window direction. The orbital distance, solar
// disc, refraction and spectral extinction use the same model as NYC.
pub fn local_sun(out: &mut Uniforms, seconds: f64) {
    let (_, _, au) = solar_orbit((seconds / 86400. - 10957.5 + 69.184 / 86400.) / 36525.);
    let radius = (SUN_RADIUS / (AU * au)).asin();
    let alt = bend(f64::from(out[5]).clamp(-1., 1.).asin());
    let sun = direction([out[4] as f64, out[5] as f64, out[6] as f64], alt);
    out[4..7].copy_from_slice(&sun.map(|x| x as f32));
    out[7] = radius as f32;
    out[28..31].copy_from_slice(&transmission(alt, radius).map(|x| (x / (au * au)) as f32));
    out[31] = 1.;
}

#[test]
fn local_windows_see_one_sun_with_atmospheric_extinction() {
    let sample = |alt: f32, utc| {
        let mut sky = [0.; WORDS];
        sky[4] = alt.to_radians().cos();
        sky[5] = alt.to_radians().sin();
        local_sun(&mut sky, utc);
        sky
    };
    let low = sample(3., 1767398400.);
    let high = sample(80., 1767398400.);
    let far = sample(80., 1783123200.);
    assert!(low[5] > 3_f32.to_radians().sin());
    assert!(low[28] > low[29] && low[29] > low[30]);
    assert!(high[7] > far[7] && high[28] > far[28] && high[30] > low[30]);
    assert_eq!(&sample(-10., 1767398400.)[28..31], &[0.; 3]);
}

pub fn new_york(seconds: f64) -> Uniforms {
    solve(seconds, true)
}

fn solve(seconds: f64, air: bool) -> Uniforms {
    // UTC approximates UT1 for rotation. Modern TT-UTC for orbital time.
    let ut = seconds / 86400. - 10957.5;
    let t = (ut + 69.184 / 86400.) / 36525.;
    let eps0 = angle(23.43929111 - 0.013004167 * t);
    let mean = angle(280.46646 + t * (36000.76983 + 0.0003032 * t));
    let node = angle(125.04452 - 1934.136261 * t);
    let l = angle(218.3165 + 481267.8813 * t);
    let dp = (-17.20 * node.sin() - 1.32 * (2. * mean).sin() - 0.23 * (2. * l).sin()
        + 0.21 * (2. * node).sin())
    .to_radians()
        / 3600.;
    let eps = eps0
        + (9.20 * node.cos() + 0.57 * (2. * mean).cos() + 0.10 * (2. * l).cos()
            - 0.09 * (2. * node).cos())
        .to_radians()
            / 3600.;
    let sidereal = angle(280.46061837 + 360.98564736629 * ut + 0.000387933 * t * t + LONGITUDE)
        + dp * eps.cos();
    let (s, c) = sidereal.sin_cos();
    let (sl, cl) = LAT.to_radians().sin_cos();
    let local = [[-s, c, 0.], [c * cl, s * cl, sl], [-c * sl, -s * sl, cl]];
    // Rotate the Earth-fixed observer into the equator of date. Subtract
    // the same point from BOTH bodies before projecting the sky.
    let e2 = FLATTENING * (2. - FLATTENING);
    let a = EARTH / (1. - e2 * sl * sl).sqrt();
    let observer = [
        (a + 0.060) * cl * c,
        (a + 0.060) * cl * s,
        (a * (1. - e2) + 0.060) * sl,
    ];
    let horizon = |p: V| room(local.map(|v| dot(v, p)));
    let geocentric = |lon: f64, lat: f64, r: f64| {
        let (s, c) = (lon + dp).sin_cos();
        tilt([r * c * lat.cos(), r * s * lat.cos(), r * lat.sin()], eps)
    };
    let (g, center, au) = solar_orbit(t);
    let solar = geocentric(
        mean + center - (20.4898 / 3600_f64).to_radians() / au,
        0.,
        au * AU,
    );
    let (lon, lat, dist) = lunar(t, g);
    let satellite = geocentric(lon, lat, dist);
    let sun_ray = difference(solar, observer);
    let moon_ray = difference(satellite, observer);
    let sun = horizon(unit(sun_ray));
    let moon = horizon(unit(moon_ray));
    let incoming = difference(solar, satellite);
    let to_sun = horizon(unit(incoming));
    let cosine = (-dot(moon, to_sun)).clamp(-1., 1.);
    let fraction = 0.5 + 0.5 * cosine;
    let rs = (SUN_RADIUS / length(sun_ray)).asin();
    let rm = (MOON_RADIUS / length(moon_ray)).asin();
    let uncovered = photosphere(rs, rm, dot(sun, moon).clamp(-1., 1.).acos());
    // Average incident light over the lunar disc. Integrate the
    // penumbra across the finite solar disc in the rare eclipse case.
    let anti = dot(unit(satellite), unit(solar)).clamp(-1., 1.).acos();
    let penumbra = SUN_RADIUS / length(incoming) * dist;
    let miss = dist * (PI - anti).sin();
    let shadow = if anti < PI - 0.05 || miss >= EARTH + MOON_RADIUS + penumbra {
        1.
    } else {
        let mut total = 0.;
        for i in 0..32 {
            let (s, c) = (i as f64 * 2.39996323).sin_cos();
            let r = penumbra * ((i as f64 + 0.5) / 32.).sqrt();
            total += visible(MOON_RADIUS, EARTH, (miss + c * r).hypot(s * r));
        }
        total / 32.
    };
    let alt = |v: V| v[1].clamp(-1., 1.).asin();
    let apparent = |h: f64| if air { bend(h) } else { h };
    let sh = apparent(alt(sun));
    let mh = apparent(alt(moon));
    let s = direction(sun, sh);
    let m = direction(moon, mh);
    let mut out = [0.; WORDS];
    out[..8].copy_from_slice(&super::illumination(s[1] as f32, s[0] as f32, s[2] as f32));
    out[7] = rs as f32;
    out[8..11].copy_from_slice(&m.map(|x| x as f32));
    out[11] = rm as f32;

    // True equator -> mean equator -> J2000, applied once to the rows
    // of the observer basis. The vertex shader applies stellar motion.
    let basis = local.map(|v| prec(tilt(spin(tilt(v, -eps), -dp), eps0), t));
    for k in 0..3 {
        let column = room(basis.map(|row| row[k]));
        for i in 0..3 {
            out[12 + 4 * i + k] = column[i] as f32;
        }
    }
    out[15] = fraction as f32;
    out[19] = mix_edge((fraction - 0.976) / 0.021) as f32;
    out[23] = tribute(seconds, sun[1]) as f32;
    out[27] = (t * 0.1) as f32; // Julian millennia since J2000
    // Both spectra use the same unit (unattenuated direct sunlight at
    // one AU). Only the display conversion applies night adaptation.
    let direct = transmission(sh, rs).map(|x| x * uncovered * (AU / length(sun_ray)).powi(2));
    let phase = cosine.acos();
    let light = moonlight(1., au * AU, length(incoming), dist, anti, phase, shadow, rm);
    let reflected = transmission(mh, rm).map(|x| x * light.received);
    out[28..31].copy_from_slice(&direct.map(|x| x as f32));
    let [sun_open, sun_water] = skyline(s, rs);
    let [moon_open, moon_water] = skyline(m, rm);
    out[31] = sun_open as f32;
    out[32..35].copy_from_slice(&reflected.map(|x| x as f32));
    out[35] = moon_open as f32;
    out[68..72].copy_from_slice(&[
        sun_water as f32,
        moon_water as f32,
        LUNAR_RADIANCE as f32,
        1.,
    ]);
    // Bend the entire lunar frame together so refraction changes neither
    // the visible surface nor the orientation of the terminator.
    let az = moon[2].atan2(moon[0]);
    let align = |v| spin_xz(spin(spin_xz(v, -az), mh - alt(moon)), az);
    out[36..39].copy_from_slice(&align(to_sun).map(|x| x as f32));
    out[39] = shadow as f32;
    let light_days = length(moon_ray) / (299792.458 * 86400.);
    for (k, axis) in lunar_axes(t * 36525. - light_days).into_iter().enumerate() {
        let projected = room(basis.map(|v| dot(v, axis)));
        out[44 + 4 * k..47 + 4 * k].copy_from_slice(&align(projected).map(|v| v as f32));
    }
    out[47] = (regolith(phase) * light.solar) as f32;
    // Earthshine is strongest on a thin crescent. At the Moon, the Earth
    // presents its own illuminated fraction and solid angle.
    out[51] = light.terrestrial as f32;
    out[55] = (1. / FULL_MOON) as f32;
    // Position of Earth's shadow in lunar radii, perpendicular to the
    // solar rays. Resolve umbra and penumbra across the visible surface.
    if anti > PI - 0.05 {
        let separation = horizon(satellite);
        let along = dot(separation, to_sun);
        let axis = difference(to_sun.map(|a| a * along), separation).map(|a| a / MOON_RADIUS);
        out[56..59].copy_from_slice(&align(axis).map(|v| v as f32));
        out[59] = (SUN_RADIUS / length(incoming) * dist / MOON_RADIUS) as f32;
    }
    let squeeze = |h: f64, r: f64| 2. * r / (apparent(h + r) - apparent(h - r));
    out[40] = squeeze(alt(sun), rs) as f32;
    out[41] = squeeze(alt(moon), rm) as f32;
    out[42] = uncovered as f32;
    out[43] = sun[1] as f32; // geometric elevation for the atmospheric shadow
    out[0] *= (0.08 + 0.92 * uncovered) as f32;
    out
}

fn spin_xz([x, y, z]: V, a: f64) -> V {
    let [x, z, y] = spin([x, z, y], a);
    [x, y, z]
}

// Give occupants a New York wall clock independent of the viewer's
// zone. Current US rules switch at 07 UTC on the second Sunday of March
// and 06 UTC on the first Sunday of November. Astronomy always uses UTC.
pub fn lighting_hour(seconds: f64) -> f32 {
    use chrono::{Datelike, Timelike};
    let Some(utc) = chrono::DateTime::from_timestamp(seconds as i64, 0) else {
        return 0.;
    };
    let sunday = utc.day() as i32 - utc.weekday().num_days_from_sunday() as i32;
    let after = |day, hour| {
        sunday >= day && (sunday >= day + 7 || utc.day() as i32 != sunday || utc.hour() >= hour)
    };
    let summer = match utc.month() {
        3 => after(8, 7),
        4..=10 => true,
        11 => !after(1, 6),
        _ => false,
    };
    let offset = if summer { 4. } else { 5. };
    ((seconds / 3600. - offset).rem_euclid(24.)) as f32
}

// September 11 evening through September 12 dawn in New York.
// Midnight is inside the observance. Daylight and other nights stay dark.
fn tribute(utc: f64, altitude: f64) -> f64 {
    use chrono::Datelike;
    let Some(evening) = chrono::DateTime::from_timestamp(utc as i64 - 16 * 3600, 0) else {
        return 0.;
    };
    // In September, New York's local noon falls at 16:00 UTC.
    if (evening.month(), evening.day()) != (9, 11) {
        return 0.;
    }
    let a = ((-altitude - 0.0145) / 0.079).clamp(0., 1.);
    a * a * (3. - 2. * a)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn building_schedules_follow_eastern_civil_time() {
        for (iso, hour) in [
            ("2026-03-08T06:30:00Z", 1.5),
            ("2026-03-08T07:30:00Z", 3.5),
            ("2026-03-15T06:30:00Z", 2.5),
            ("2026-11-08T05:30:00Z", 0.5),
            ("2026-11-01T05:30:00Z", 1.5),
            ("2026-11-01T06:30:00Z", 1.5),
            ("2026-12-17T00:30:00Z", 19.5),
        ] {
            let utc = chrono::DateTime::parse_from_rfc3339(iso).unwrap();
            assert_eq!(lighting_hour(utc.timestamp() as f64), hour);
        }
    }
    #[test]
    fn lunar_reflectance_is_passive_and_conserves_energy() {
        let r = (MOON_RADIUS / 384400.).asin();
        let flux =
            |power, phase, shadow| moonlight(power, AU, AU, 384400., PI - phase, phase, shadow, r);
        for i in 0..=180 {
            let phase = (i as f64).to_radians();
            let dark = flux(0., phase, 1.);
            assert_eq!((dark.solar, dark.terrestrial, dark.received), (0., 0., 0.));
            let a = flux(1., phase, 1.);
            let b = flux(0.5, phase, 1.);
            assert_eq!(a.received, 2. * b.received);
            assert!(a.received >= 0. && a.received <= FULL_MOON * 1.001);
        }
        let full = flux(1., 0., 1.);
        assert!((full.received / FULL_MOON - 1.).abs() < 1e-9);
        assert!((400000. ..410000.).contains(&(1. / full.received)));
        let new = flux(1., PI, 1.);
        assert!((0.00011..0.00013).contains(&new.terrestrial));
        assert_eq!(new.received, FULL_MOON * new.terrestrial);
        assert!(flux(1., 0., 0.).received < 1e-18);
    }

    #[test]
    fn moon_facing_observer_and_apparent_sizes_match_de440() {
        // Skyfield topocentric vectors, MOON_ME_DE440_ME421 orientation
        // evaluated at emission. East longitude, latitude and distances in km.
        for (stamp, lon, lat, sun, moon) in [
            (1781776800., 6.73713, -1.42381, 151990433., 370539.086),
            (1795649760., 0.93101, -5.05482, 147660476., 358013.165),
            (1788584640., -0.15099, -5.50861, 150845288., 367857.239),
            (1784973120., 1.17094, 6.93680, 151944157., 409800.106),
            (1797483840., -8.51468, -3.24756, 147228647., 390472.053),
            (1712604300., 1.41622, -0.17320, 149820933., 355471.428),
            (1772537640., 4.29404, 1.33547, 148298593., 382751.838),
            (1741935480., 2.75247, 0.24765, 148733877., 397066.310),
            (1798075200., 0.17304, -4.69410, 147147676., 352334.431),
            (1777621680., 2.70559, 6.56565, 150717529., 399415.632),
            (1768856640., -5.39668, 3.75281, 147206536., 390234.923),
        ] {
            let u = new_york(stamp);
            let facing = |i: usize| -(0..3).map(|j| u[8 + j] * u[i + j]).sum::<f32>();
            assert!((facing(48).atan2(facing(44)).to_degrees() - lon).abs() < 0.01);
            assert!((facing(52).asin().to_degrees() - lat).abs() < 0.01);
            assert!((695700. / (u[7] as f64).sin() - sun).abs() < 11000.);
            assert!((1737.4 / (u[11] as f64).sin() - moon).abs() < 50.);
        }
    }

    #[test]
    fn lunar_surface_has_relief_and_a_neutral_fallback() {
        let grid = include_bytes!("../../assets/cabinets/lunar.bin");
        let mut atlas = image::RgbaImage::new(1536, 512);
        install_surface(&mut atlas, Some(grid));
        assert_eq!(&atlas.get_pixel(1284, 260).0[..2], &grid[..2]);
        assert_eq!(&atlas.get_pixel(1299, 379).0[..2], &grid[21758..]);
        assert!(grid.chunks_exact(2).any(|v| v[1] > 160));
        assert!(grid.chunks_exact(2).any(|v| v[1] < 96));
        install_surface(&mut atlas, Some(&grid[..80]));
        assert_eq!(atlas.get_pixel(1284, 260).0, [128, 128, 0, 255]);
        assert_eq!(atlas.get_pixel(1283, 260).0, [0; 4]);
    }

    #[test]
    fn air_bends_the_horizon_but_not_the_terminator() {
        // Skyfield + DE440s, 10 °C, 1003 mbar, topocentric altitude.
        for (time, axis, expected) in [
            (1784973120., 5, 0.56825),
            (1781776800., 5, 5.14343),
            (1795649760., 9, 11.73159),
            (1788584640., 9, 11.90315),
            (1777621680., 9, 14.79567),
        ] {
            let sky = new_york(time);
            assert!((sky[axis].asin().to_degrees() - expected).abs() < 0.012);
            assert_eq!(sky[15], solve(time, false)[15]);
            let v = |i: usize| [sky[i] as f64, sky[i + 1] as f64, sky[i + 2] as f64];
            let phase = (1. - dot(v(8), v(36))) * 0.5;
            assert!((phase - sky[15] as f64).abs() < 0.000001);
        }
        let sunrise = new_york(1784973120.);
        assert!(sunrise[40] > 1.12);
        assert!(sunrise[28] > sunrise[29] && sunrise[29] > sunrise[30]);
        // The July sunrise is behind a building. The June Sun has risen
        // clear of those roofs. Neither can directly illuminate at night.
        assert_eq!(sunrise[31], 0.);
        assert_eq!(sunrise[68], 0.);
        assert!((380000. ..390000.).contains(&(1. / LUNAR_RADIANCE)));
        for hour in 0..48 {
            let u = new_york(1781776800. + hour as f64 * 3600.);
            assert!(u[68] <= u[31] && u[69] <= u[35]);
        }
        assert_eq!(new_york(1781776800.)[31], 1.);
        assert_eq!(&new_york(1797483840.)[28..31], &[0.; 3]);
        assert_eq!(&new_york(1797483840.)[32..35], &[0.; 3]);
        assert_eq!(bend(angle(90.)), angle(90.));
        assert_eq!(bend(-angle(15.)), -angle(15.));
    }

    #[test]
    fn eclipses_use_three_body_geometry_and_distance() {
        let partial = new_york(1712604300.); // 2024-04-08 19:25 UTC
        // A central occultation masks brighter photospheric regions.
        assert!((0.065..0.10).contains(&partial[42]));
        let total = new_york(1741935480.); // 2025-03-14 06:58 UTC
        assert!(total[15] > 0.999 && total[9] > 0.);
        assert!(total[39] < 0.001);
        assert!(total[33] < 1e-10 * FULL_MOON as f32);
        let bright = new_york(1798075200.);
        let waning = new_york(1788584640.);
        assert!(bright[33] > 0.7 * FULL_MOON as f32 && bright[33] > waning[33] * 8.);
        assert_eq!(visible(1., 1., 0.), 0.);
        assert_eq!(visible(1., 0.5, 0.), 0.75);
        assert_eq!(visible(1., 1., 2.), 1.);
    }

    #[test]
    fn sky_is_continuous_across_civil_clock_changes() {
        use chrono::DateTime;
        for (utc, before, after) in [
            (
                "2026-03-08T07:00:00Z",
                "2026-03-08T01:59:59-05:00",
                "2026-03-08T03:00:00-04:00",
            ),
            (
                "2026-11-01T06:00:00Z",
                "2026-11-01T01:59:59-04:00",
                "2026-11-01T01:00:00-05:00",
            ),
        ] {
            let sky = |s| new_york(DateTime::parse_from_rfc3339(s).unwrap().timestamp() as f64);
            let a = sky(before);
            let b = sky(after);
            assert_eq!(sky(utc), b);
            for i in [4, 5, 6, 8, 9, 10, 12, 13, 14, 16, 17, 18, 20, 21, 22] {
                assert!((a[i] - b[i]).abs() < 0.00008);
            }
        }
    }

    #[test]
    fn tribute_follows_the_local_evening_across_midnight() {
        let on = |month, day, h| {
            use chrono::TimeZone;
            let stamp = chrono::Utc
                .with_ymd_and_hms(2026, month, day, h, 0, 0)
                .unwrap();
            new_york(stamp.timestamp() as f64)[23]
        };
        for (month, day, h) in [
            (9, 11, 2),
            (9, 11, 17),
            (9, 12, 14),
            (9, 13, 2),
            (10, 12, 3),
        ] {
            assert_eq!(on(month, day, h), 0.);
        }
        assert_eq!(on(9, 12, 2), 1.);
        assert_eq!(on(9, 12, 7), 1.);
    }
    #[test]
    fn sky_agrees_with_jpl_from_upper_new_york_bay() {
        // Skyfield + DE440s. UTC, unrefracted topocentric altitude/azimuth
        // of Sun, Moon and Sirius (fixed J2000), and illuminated fraction.
        let direction = |alt: f64, az: f64| {
            let (sa, ca) = angle(alt).sin_cos();
            let (sz, cz) = angle(az - 36.5).sin_cos();
            [-ca * cz, sa, -ca * sz]
        };
        let (s, c) = angle(6.75248 * 15.).sin_cos();
        let (a, b) = angle(-16.71612).sin_cos();
        for (utc, sa, sz, ma, mz, sta, stz, phase) in [
            (
                1797628500.0,
                1.67981,
                236.67805,
                41.78392,
                117.63184,
                -40.43173,
                76.49533,
                0.672249,
            ),
            (
                1782036000.0,
                4.89245,
                63.07151,
                -48.68949,
                347.5688,
                -30.40329,
                86.32753,
                0.450927,
            ),
            (
                1790499600.0,
                -21.16306,
                73.0885,
                29.55694,
                253.5842,
                24.26235,
                143.54227,
                0.994662,
            ),
            (
                1768780800.0,
                -23.00963,
                262.31236,
                -23.36444,
                258.25315,
                11.84528,
                124.65345,
                0.001074,
            ),
            (
                1786555800.0,
                63.35915,
                195.69695,
                63.82823,
                195.62173,
                17.30335,
                228.25482,
                1.7e-05,
            ),
            (
                1804226400.0,
                -53.50997,
                22.21808,
                -45.24542,
                75.73974,
                -1.50283,
                249.04545,
                0.090561,
            ),
            (
                1798075200.0,
                -42.02061,
                273.97014,
                43.41046,
                89.49973,
                8.12493,
                120.43776,
                0.999037,
            ),
            (
                1797573600.0,
                -67.64637,
                44.38251,
                -1.58006,
                279.40353,
                32.5505,
                181.40742,
                0.597428,
            ),
        ] {
            let sky = solve(utc, false);
            let v = |i: usize| [sky[i] as f64, sky[i + 1] as f64, sky[i + 2] as f64];
            let star = [12, 16, 20].map(|i| dot(v(i), [c * b, s * b, a]));
            for (actual, expected, limit) in [
                (v(4), direction(sa, sz), 0.02),
                (v(8), direction(ma, mz), 0.012),
                (star, direction(sta, stz), 0.02),
            ] {
                let error = dot(unit(actual), expected)
                    .clamp(-1., 1.)
                    .acos()
                    .to_degrees();
                assert!(error < limit, "{utc} off by {error} degrees");
            }
            assert!((sky[15] as f64 - phase).abs() < 0.00015);
            if phase > 0.998 {
                assert!(sky[19] > 0.999);
            }
            if phase < 0.97 {
                assert_eq!(sky[19], 0.);
            }
        }
    }
}
