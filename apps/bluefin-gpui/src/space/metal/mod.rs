//! Offline bridge. The renderer gets the usual BFK9 asset, never this process.
use super::{Emitter, Mesh, Transport, World, tube};
use std::{
    ffi::OsStr,
    io::{self, Write},
    process::{Command, Stdio},
};

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

// The native helper reads exactly this room's receivers, emitters and faces.
// Use float4 records throughout so MSL and the host agree on alignment.
pub(super) fn input(
    mut w: impl Write,
    mesh: &Mesh,
    scene: &World,
    cabinet: Option<&World>,
    lights: &[Emitter],
) -> io::Result<()> {
    w.write_all(b"BFM1")?;
    for n in [
        mesh.vertices.len(),
        scene.faces.len(),
        cabinet.map_or(0, |c| c.faces.len()),
        lights.len(),
    ] {
        w.write_all(&(n as u32).to_le_bytes())?;
    }
    let mut row = |v: [f32; 3], a: f32| {
        for x in v.into_iter().chain([a]) {
            w.write_all(&x.to_le_bytes())?;
        }
        Ok::<_, io::Error>(())
    };
    for (&(p, n, _, _), &exterior) in mesh.vertices.iter().zip(&mesh.exterior) {
        row(p, if exterior { 0. } else { 1. })?;
        row(n, 0.)?;
    }
    for s in lights {
        row(s.p, s.power)?;
        row(s.x, s.channel as f32)?;
        row(
            s.y,
            if s.projected {
                -1.
            } else if cabinet.is_some() && s.channel == 2 {
                tube::DEPTH * s.y[1]
            } else {
                0.
            },
        )?;
    }
    for f in scene
        .faces
        .iter()
        .chain(cabinet.into_iter().flat_map(|w| &w.faces))
    {
        row(f.a, f.transmission)?;
        row(super::at(f.a, f.ab), f.albedo.mean.min(1. - f.transmission))?;
        row(super::at(f.a, f.ac), 0.)?;
        row(f.albedo.rgb, f.albedo.finish as f32)?;
    }
    w.flush()
}

// Retain uncompressed, linear irradiance until after validation. The Den
// evaluates direct tube emission live and carries indirect in the fourth slot.
fn unpack(record: &[u8], den: bool) -> io::Result<Transport> {
    let v: [f32; 16] =
        std::array::from_fn(|i| f32::from_le_bytes(record[4 * i..4 * i + 4].try_into().unwrap()));
    if v.iter().any(|x| !x.is_finite() || *x < 0.) {
        return Err(invalid("invalid Metal energy"));
    }
    let mut gains: [f32; 5] = v[..5].try_into().unwrap();
    let energy = gains[if den { 3 } else { 2 }];
    if den {
        gains[2] = (gains[2] / v[15].max(1e-7)).min(1.);
    }
    let mut profile = [0.; 10];
    if energy > 0.000004 {
        let sum = v[5..11].iter().sum::<f32>();
        if (sum - energy).abs() > 0.0002 * energy || v[11] > energy * 1.0002 || (den && v[11] != 0.)
        {
            return Err(invalid("inconsistent screen transport"));
        }
        for j in 0..7 {
            profile[j] = v[j + 5] / energy;
        }
        for j in 7..10 {
            profile[j] = (v[j + 5] / energy - 1.) * 0.20;
        }
    }
    Ok(Transport {
        gains: gains.map(|v| ((v / (1. + v)).sqrt() * 255.).round() as u8),
        profile,
    })
}

pub(super) fn bake(
    executable: &OsStr,
    mesh: &Mesh,
    scene: &World,
    cabinet: Option<&World>,
    lights: &[Emitter],
) -> io::Result<Vec<Transport>> {
    let mut process = Command::new(executable)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = input(
        io::BufWriter::new(process.stdin.take().unwrap()),
        mesh,
        scene,
        cabinet,
        lights,
    );
    let output = process.wait_with_output()?;
    if !output.status.success() {
        return Err(invalid("Metal room lighting failed"));
    }
    sent?;
    if output.stdout.len() != mesh.vertices.len() * 64 {
        return Err(invalid("incomplete Metal output"));
    }
    let result = output
        .stdout
        .chunks_exact(64)
        .map(|record| unpack(record, cabinet.is_some()))
        .collect::<io::Result<Vec<_>>>()?;
    if lights.iter().any(|lamp| lamp.channel == 2)
        && !result
            .iter()
            .any(|t| t.gains[if cabinet.is_some() { 3 } else { 2 }] > 0)
    {
        return Err(invalid("room has no screen illumination"));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_and_missing_screen_energy_are_rejected() {
        let mut v = [0u8; 64];
        v[8..12].copy_from_slice(&1f32.to_le_bytes());
        assert!(unpack(&v, false).is_err());
        v[20..24].copy_from_slice(&1f32.to_le_bytes());
        assert_eq!(unpack(&v, false).unwrap().profile[0], 1.);
        v[..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(unpack(&v, false).is_err());
    }
}
