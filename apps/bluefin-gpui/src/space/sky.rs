//! Apparent sky for the Penthouse. UTC in, east/up/south unit vectors out.
//! USNO solar coordinates and sidereal time, Schlyter lunar elements with
//! the dominant periodic corrections. The independent fixtures use DE440s.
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

pub fn new_york(seconds: f64) -> [f32; 24] {
    // Greenwich rotation uses UTC. The orbital clock is approximately
    // TT for contemporary dates. No time zone or device position is read.
    let ut = seconds / 86400. - 10957.5;
    let d = ut + 69.184 / 86400.;
    let t = d / 36525.;
    let eps = (23.439291 - 0.013004 * t).to_radians();
    let sidereal = angle(280.46061837 + 360.98564736629 * ut + 0.000387933 * t * t - 74.006);
    let (s, c) = sidereal.sin_cos();
    let (sl, cl) = 40.7128_f64.to_radians().sin_cos();
    let local = [[-s, c, 0.], [c * cl, s * cl, sl], [-c * sl, -s * sl, cl]];
    let horizon = |p: V| local.map(|v| dot(v, p));

    let mean = angle(280.460 + 0.9856474 * d);
    let g = angle(357.528 + 0.9856003 * d);
    let lon = mean + (1.915 * g.sin() + 0.020 * (2. * g).sin()).to_radians();
    let sun = horizon(tilt([lon.cos(), lon.sin(), 0.], eps));
    let au = 1.00014 - 0.01671 * g.cos() - 0.00014 * (2. * g).cos();

    let days = d + 1.5;
    let node = angle(125.1228 - 0.0529538083 * days);
    let peri = angle(318.0634 + 0.1643573223 * days);
    let m = angle(115.3654 + 13.0649929509 * days);
    let elong = node + peri + m - mean;
    let f = peri + m;
    let mut e = m;
    for _ in 0..4 {
        e -= (e - 0.05490 * e.sin() - m) / (1. - 0.05490 * e.cos());
    }
    let orbit = spin(
        tilt(
            spin([e.cos() - 0.05490, 0.998491858 * e.sin(), 0.], peri),
            angle(5.1454),
        ),
        node,
    );
    let twice = 2. * elong;
    let corr = -1.274 * (m - twice).sin() + 0.658 * twice.sin()
        - 0.186 * g.sin()
        - 0.059 * (2. * m - twice).sin()
        - 0.057 * (m - twice + g).sin()
        + 0.053 * (m + twice).sin()
        + 0.046 * (twice - g).sin()
        + 0.041 * (m - g).sin()
        - 0.035 * elong.sin()
        - 0.031 * (m + g).sin()
        - 0.015 * (2. * f - twice).sin()
        + 0.011 * (m - 2. * twice).sin();
    let longitude = orbit[1].atan2(orbit[0]) + corr.to_radians();
    let latitude = unit(orbit)[2].asin()
        + (-0.173 * (f - twice).sin()
            - 0.055 * (m - f - twice).sin()
            - 0.046 * (m + f - twice).sin()
            + 0.033 * (f + twice).sin()
            + 0.017 * (2. * m + f).sin())
        .to_radians();
    let distance =
        60.2666 * (1. - 0.05490 * e.cos()) - 0.58 * (m - twice).cos() - 0.46 * twice.cos();
    let (sb, cb) = latitude.sin_cos();
    let mut q =
        horizon(tilt([longitude.cos() * cb, longitude.sin() * cb, sb], eps)).map(|v| v * distance);
    // WGS84 observer at 60 m. Lunar parallax near the horizon is almost
    // two apparent lunar diameters and cannot be omitted.
    let e2 = 0.00669438;
    let a = 1. / (1. - e2 * sl * sl).sqrt();
    q[1] -= a * (1. - e2 * sl * sl) + 60. / 6378137.;
    q[2] += a * e2 * sl * cl;
    let moon = unit(q);
    let to_sun = unit(std::array::from_fn(|i| sun[i] * (23454.8 * au) - q[i]));
    let fraction = (0.5 - 0.5 * dot(moon, to_sun)).clamp(0., 1.);
    let radius = 0.2724 / dot(q, q).sqrt();
    let mut result = [0.; 24];
    result[..8].copy_from_slice(&super::illumination(
        sun[1] as f32,
        sun[0] as f32,
        sun[2] as f32,
    ));
    result[7] = (0.00465047 / au) as f32;
    result[8..11].copy_from_slice(&moon.map(|v| v as f32));
    result[11] = radius as f32;
    for (axis, slot) in local.into_iter().zip(result[12..].chunks_exact_mut(4)) {
        slot[..3].copy_from_slice(&prec(axis, t).map(|v| v as f32));
    }
    // Alt-azimuth calculations use north. The room is right-handed:
    // x points east, y points up and the camera faces north along -z.
    for i in [6, 10, 20, 21, 22] {
        result[i] = -result[i];
    }
    result[15] = fraction as f32;
    // A continuous opposition surge, confined to nights around full Moon.
    let peak = ((fraction - 0.976) / 0.021).clamp(0., 1.);
    result[19] = (peak * peak * (3. - 2. * peak)) as f32;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sky_agrees_with_jpl_from_lower_manhattan() {
        // Skyfield + DE440s. UTC, unrefracted topocentric altitude/azimuth
        // of Sun, Moon and Sirius (fixed J2000), and illuminated fraction.
        let direction = |alt: f64, az: f64| {
            let (sa, ca) = angle(alt).sin_cos();
            let (sz, cz) = angle(az).sin_cos();
            [ca * sz, sa, -ca * cz]
        };
        let (s, c) = angle(6.75248 * 15.).sin_cos();
        let (a, b) = angle(-16.71612).sin_cos();
        for (utc, sa, sz, ma, mz, sta, stz, phase) in [
            (
                1797628500.,
                1.64994,
                236.69826,
                41.79636,
                117.67717,
                -40.40448,
                76.50498,
                0.672246,
            ),
            (
                1782036000.,
                4.92184,
                63.09229,
                -48.67665,
                347.61913,
                -30.37857,
                86.33787,
                0.450931,
            ),
            (
                1790499600.,
                -21.13513,
                73.10458,
                29.52886,
                253.59798,
                24.26147,
                143.57605,
                0.994662,
            ),
            (
                1768780800.,
                -23.03547,
                262.33909,
                -23.39112,
                258.27896,
                11.85414,
                124.67974,
                0.001074,
            ),
            (
                1786555800.,
                63.33495,
                195.75246,
                63.80368,
                195.67875,
                17.27344,
                228.27569,
                0.000017,
            ),
            (
                1804226400.,
                -53.48393,
                22.25839,
                -45.21832,
                75.74807,
                -1.53146,
                249.06596,
                0.090561,
            ),
            (
                1798075200.,
                -42.04284,
                274.00854,
                43.43449,
                89.53779,
                8.13587,
                120.46202,
                0.999037,
            ),
            (
                1797573600.,
                -67.61666,
                44.41227,
                -1.60029,
                279.42406,
                32.53142,
                181.44245,
                0.597429,
            ),
        ] {
            let sky = new_york(utc);
            let v = |i: usize| [sky[i] as f64, sky[i + 1] as f64, sky[i + 2] as f64];
            let star = [12, 16, 20].map(|i| dot(v(i), [c * b, s * b, a]));
            for (actual, expected, limit) in [
                (v(4), direction(sa, sz), 0.02),
                (v(8), direction(ma, mz), 0.12),
                (star, direction(sta, stz), 0.02),
            ] {
                let error = dot(unit(actual), expected)
                    .clamp(-1., 1.)
                    .acos()
                    .to_degrees();
                assert!(error < limit, "{utc} off by {error} degrees");
            }
            assert!((sky[15] as f64 - phase).abs() < 0.0015);
            if phase > 0.998 {
                assert!(sky[19] > 0.999);
            }
            if phase < 0.97 {
                assert_eq!(sky[19], 0.);
            }
        }
    }
}
