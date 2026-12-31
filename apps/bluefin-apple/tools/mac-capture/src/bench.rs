#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Requires macOS and a hardware H.264 encoder");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use bluefin_remote_mac_capture::{Encoder, synthetic::Frame};
    use std::{
        collections::VecDeque,
        io::Write,
        sync::mpsc::sync_channel,
        time::{Duration, Instant},
    };

    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let paced = args.first().is_some_and(|s| s == "--paced");
    if paced {
        args.remove(0);
    }
    let mode = if args
        .first()
        .is_some_and(|s| matches!(s.as_str(), "--interactive" | "--async"))
    {
        args.remove(0)
    } else {
        String::new()
    };
    let streaming = mode == "--async";
    if args.len() != 5 && args.len() != 6 {
        return Err(
            "usage: mac-encode-bench [--paced] [--interactive|--async] WIDTH HEIGHT FPS BITRATE_BPS FRAMES [OUTPUT.h264]".into(),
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
    let make = if mode.is_empty() {
        Encoder::new
    } else {
        Encoder::interactive
    };
    let mut encoder = make(width, height, fps, bitrate)?;
    let frames = (0..16)
        .map(|i| Frame::new(width, height, i))
        .collect::<Result<Vec<_>, _>>()?;
    let mut output = args.get(5).map(std::fs::File::create_new).transpose()?;
    let mut latency = Vec::with_capacity(n);
    let mut submit = Vec::with_capacity(n);
    let mut bytes = 0;
    let mut keys = 0;
    let (tx, rx) = sync_channel(2);
    if streaming {
        encoder = encoder.with_delivery(move |unit| tx.try_send((unit, Instant::now())).is_ok())?;
    }
    let pts = |i: usize| (i as i64 * 1_000_000) / i64::from(fps);
    let mut first_ms = 0.;
    let mut seconds = 0.;
    let mut late = 0;
    // Measure to callback completion, including time behind the prior frame.
    // Isolate the cold frame and drain warmup before starting the timed batch.
    for (offset, count) in [(0, 1), (1, 31), (32, n)] {
        let start = Instant::now();
        // Keep the exact same sequence even if a deadline is missed. A
        // saturated encoder will fall behind and report lower throughput.
        let mut begin = |index: usize| {
            if paced && offset == 32 {
                // Background command timers can coalesce by >100 ms on macOS.
                // Only the synthetic pacing benchmark uses an active wait.
                let due = start + Duration::from_secs_f64(index as f64 / f64::from(fps));
                while Instant::now() < due {
                    std::hint::spin_loop();
                }
                if due.elapsed().as_secs_f64() * f64::from(fps) >= 1. {
                    late += 1;
                }
            }
            Instant::now()
        };
        let mut starts = VecDeque::with_capacity(2);
        let mut submitted = 0;
        for i in 0..count {
            let (au, elapsed) = if streaming {
                while submitted < count && starts.len() < 2 {
                    let j = submitted + offset;
                    let before = begin(submitted);
                    let force = offset == 32 && submitted.is_multiple_of(2 * fps as usize);
                    if !frames[j % frames.len()].try_submit(&mut encoder, pts(j), force)? {
                        return Err("unexpected full window".into());
                    }
                    if offset == 32 {
                        submit.push(before.elapsed().as_secs_f64() * 1000.);
                    }
                    starts.push_back(before);
                    submitted += 1;
                }
                let (au, end) = rx.recv_timeout(Duration::from_secs(3))?;
                (au?, end.duration_since(starts.pop_front().unwrap()))
            } else {
                let j = offset + i;
                let force = offset == 32 && i.is_multiple_of(2 * fps as usize);
                let before = begin(i);
                let au = frames[j % frames.len()].encode(&mut encoder, pts(j), force)?;
                (au, before.elapsed())
            };
            assert_eq!(au.pts_us, pts(i + offset));
            if offset == 0 {
                first_ms = elapsed.as_secs_f64() * 1000.;
            }
            if offset != 32 {
                continue;
            }
            if !streaming {
                submit.push(elapsed.as_secs_f64() * 1000.);
            }
            latency.push(elapsed.as_secs_f64() * 1000.);
            keys += usize::from(au.keyframe);
            bytes += au.encoded_len();
            if let Some(file) = &mut output {
                file.write_all(&au.into_annex_b())?;
            }
        }
        if streaming {
            encoder.drain()?;
        }
        seconds = start.elapsed().as_secs_f64();
    }
    submit.sort_unstable_by(f64::total_cmp);
    latency.sort_unstable_by(f64::total_cmp);
    let percentile = |p: usize| latency[(n * p).div_ceil(100) - 1];
    println!(
        "encoder={} hardware=true format=420v codec=h264 async={streaming} paced={paced} late_inputs={late} width={width} height={height} target_fps={fps} target_bps={bitrate} frames={n} idr={keys} bytes={bytes} file_output={} first_ms={first_ms:.3} elapsed_s={seconds:.4} fps={:.2} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3} submit_p95_ms={:.3}",
        encoder.encoder_id(),
        output.is_some(),
        n as f64 / seconds,
        percentile(50usize),
        percentile(95),
        percentile(99),
        latency[n - 1],
        submit[(95 * n).div_ceil(100) - 1]
    );
    Ok(())
}
