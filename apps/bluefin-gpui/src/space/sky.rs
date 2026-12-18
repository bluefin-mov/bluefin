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
pub const WORDS: usize = 44;
pub type Uniforms = [f32; WORDS];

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
fn skyline(v: V, r: f64) -> f64 {
    if v[1] > 0.38 || v[1] < -0.012 {
        return 1.;
    }
    let run = v[0].hypot(v[2]);
    let (dx, dz) = (v[0] / run, v[2] / run);
    let mut open = 1.;
    for row in include_bytes!("../../assets/skyline.bin").chunks_exact(9) {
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
        let above = v[1] / run * along + 60. - metres(4);
        if above >= size {
            continue;
        }
        let (s, c) = (row[8] as f64 * PI / 512.).sin_cos();
        let width = 0.5
            * ((c * dz - s * dx).abs() * row[6] as f64 + (s * dz + c * dx).abs() * row[7] as f64);
        open = f64::min(
            open,
            mix_edge(0.5 + above.max(across - width) / (2. * size)),
        );
        if open == 0. {
            break;
        }
    }
    open
}

fn room([east, up, north]: V) -> V {
    let (s, c) = angle(HEADING).sin_cos();
    [-s * east - c * north, up, -c * east + s * north]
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
    let g = angle(357.52911 + t * (35999.05029 - 0.0001537 * t));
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
    let e2 = 0.00669437999;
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
    let center = ((1.914602 - t * (0.004817 + 0.000014 * t)) * g.sin()
        + (0.019993 - 0.000101 * t) * (2. * g).sin()
        + 0.000289 * (3. * g).sin())
    .to_radians();
    let ecc = 0.016708634 - t * (0.000042037 + 0.0000001267 * t);
    let au = 1.000001018 * (1. - ecc * ecc) / (1. + ecc * (g + center).cos());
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
    let rs = (695700. / length(sun_ray)).asin();
    let rm = (1737.4 / length(moon_ray)).asin();
    let uncovered = visible(rs, rm, dot(sun, moon).clamp(-1., 1.).acos());
    // Apparent umbra as seen from Earth, including a narrow penumbra.
    let anti = dot(unit(satellite), unit(solar)).clamp(-1., 1.).acos();
    let shadow = visible(
        (1737.4 / dist).asin(),
        (EARTH / dist).asin() - rs,
        PI - anti,
    );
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
    let direct = transmission(sh, rs).map(|x| x * uncovered / (au * au));
    let phase = cosine.acos();
    // Integrate the lit part of the visible sphere. Preserve the sharp
    // opposition brightening of lunar regolith at low phase angles.
    let lambert = (phase.sin() + (PI - phase) * cosine).max(0.) / PI;
    let power = lambert
        * (0.54 + 0.46 * (-phase * 6.).exp())
        * (384400. / length(moon_ray)).powi(2)
        * shadow
        * (AU / length(incoming)).powi(2);
    let reflected = transmission(mh, rm).map(|x| x * power);
    out[28..31].copy_from_slice(&direct.map(|x| x as f32));
    out[31] = skyline(s, rs) as f32;
    out[32..35].copy_from_slice(&reflected.map(|x| x as f32));
    out[35] = skyline(m, rm) as f32;
    // Rotate the geometric incident direction along with the refracted
    // disc. The terminator must not shift as the Moon crosses the horizon.
    let az = moon[2].atan2(moon[0]);
    let local_sun = spin_xz(to_sun, -az);
    let aligned = spin_xz(spin(local_sun, mh - alt(moon)), az);
    out[36..39].copy_from_slice(&aligned.map(|x| x as f32));
    out[39] = shadow as f32;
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
        assert_eq!(new_york(1781776800.)[31], 1.);
        assert_eq!(&new_york(1797483840.)[28..31], &[0.; 3]);
        assert_eq!(&new_york(1797483840.)[32..35], &[0.; 3]);
        assert_eq!(bend(angle(90.)), angle(90.));
        assert_eq!(bend(-angle(15.)), -angle(15.));
    }

    #[test]
    fn eclipses_use_three_body_geometry_and_distance() {
        let partial = new_york(1712604300.); // 2024-04-08 19:25 UTC
        assert!((0.08..0.14).contains(&partial[42]));
        let total = new_york(1741935480.); // 2025-03-14 06:58 UTC
        assert!(total[15] > 0.999 && total[9] > 0.);
        assert!(total[39] < 0.001);
        assert_eq!(&total[32..35], &[0.; 3]);
        let bright = new_york(1798075200.);
        let waning = new_york(1788584640.);
        assert!(bright[33] > 0.9 && bright[33] > waning[33] * 8.);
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
