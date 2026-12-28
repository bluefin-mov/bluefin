#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Requires macOS and a hardware H.264 encoder");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use bluefin_remote_mac_capture::{Encoder, synthetic::Frame};
    use std::{io::Write, time::Instant};

    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 5 && args.len() != 6 {
        return Err(
            "usage: mac-encode-bench WIDTH HEIGHT FPS BITRATE_BPS FRAMES [OUTPUT.h264]".into(),
        );
    }
    let (width, height, fps, bitrate, n) = (
        args[0].parse()?,
        args[1].parse()?,
        args[2].parse()?,
        args[3].parse()?,
        args[4].parse::<usize>()?,
    );
    if n == 0 {
        return Err("frame count must be positive".into());
    }
    let mut encoder = Encoder::new(width, height, fps, bitrate)?;
    let frames = (0..16)
        .map(|i| Frame::new(width, height, i))
        .collect::<Result<Vec<_>, _>>()?;
    let mut output = args.get(5).map(std::fs::File::create_new).transpose()?;
    let mut latency = Vec::with_capacity(n);
    let mut bytes = 0;
    let mut keys = 0;
    let encode = |encoder: &mut Encoder, i: usize, force| {
        frames[i % frames.len()].encode(encoder, (i as i64 * 1_000_000) / i64::from(fps), force)
    };
    let cold = Instant::now();
    encode(&mut encoder, 0, false)?;
    let first_ms = cold.elapsed().as_secs_f64() * 1000.;
    for i in 1..32 {
        encode(&mut encoder, i, false)?;
    }
    let start = Instant::now();
    for i in 0..n {
        let before = Instant::now();
        let au = encode(&mut encoder, i + 32, i.is_multiple_of(2 * fps as usize))?;
        latency.push(before.elapsed().as_secs_f64() * 1000.);
        keys += usize::from(au.keyframe);
        bytes += au.annex_b.len();
        if let Some(file) = &mut output {
            file.write_all(&au.annex_b)?;
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    latency.sort_unstable_by(f64::total_cmp);
    let percentile = |p: usize| latency[(n * p).div_ceil(100) - 1];
    println!(
        "encoder={} hardware=true format=420v codec=h264 width={width} height={height} target_fps={fps} target_bps={bitrate} frames={n} idr={keys} bytes={bytes} file_output={} first_ms={first_ms:.3} elapsed_s={seconds:.4} fps={:.2} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3}",
        encoder.encoder_id(),
        output.is_some(),
        n as f64 / seconds,
        percentile(50usize),
        percentile(95),
        percentile(99),
        latency[n - 1]
    );
    Ok(())
}
