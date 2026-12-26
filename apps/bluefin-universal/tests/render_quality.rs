use bluefin_universal::mpv::Decoder;
use std::time::{Duration, Instant};

#[test]
fn render_dimensions_preserve_aspect_and_bound_memory() {
    use bluefin_universal::mpv::render_size;
    assert_eq!(render_size(1920.0, 1080.0), Some([1920, 1080]));
    assert_eq!(render_size(8000.0, 2000.0), Some([4096, 1024]));
    assert_eq!(render_size(1080.0, 3840.0), Some([608, 2160]));
    for (w, h) in [
        (f64::NAN, 10.0),
        (1.0, f64::INFINITY),
        (0.0, 0.0),
        (-1.0, 2.0),
    ] {
        assert_eq!(render_size(w, h), None);
    }
    let s = render_size(1e20, 1e20).unwrap();
    assert!(s[0] * s[1] <= 4096 * 2160);
}

#[test]
#[ignore = "requires original fixture and libmpv; exercises absent GL owner"]
fn unavailable_gl_owner_falls_back_and_retires() {
    bluefin_universal::mpv::enable_gl(true);
    let decoder = Decoder::start(
        std::env::var("BLUEFIN_QUALITY_FIXTURE").unwrap(),
        0.0,
        true,
        false,
    )
    .unwrap();
    bluefin_universal::mpv::enable_gl(false);
    let deadline = Instant::now() + Duration::from_secs(8);
    while decoder.frame().is_none() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(decoder.snapshot().render_path, "Software RGBA8");
    decoder.stop();
    while !decoder.snapshot().stopped {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "requires original task-owned 1080p fixture and libmpv"]
fn source_resolution_is_not_replaced_with_540p() {
    let decoder = Decoder::start(
        std::env::var("BLUEFIN_QUALITY_FIXTURE").unwrap(),
        0.0,
        true,
        false,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(frame) = decoder.frame() {
            decoder.stop();
            assert_eq!(
                frame.size,
                [1920, 1080],
                "1080p source must retain its spatial detail"
            );
            break;
        }
        assert!(Instant::now() < deadline, "no decoded video");
        std::thread::sleep(Duration::from_millis(20));
    }
    while !decoder.snapshot().stopped {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "requires an original seekable 8-second video and libmpv"]
fn opens_at_the_bookmark_and_accepts_the_first_manual_seek() {
    use bluefin_universal::mpv::Command;
    let decoder = Decoder::start(
        std::env::var("BLUEFIN_QUALITY_FIXTURE").unwrap(),
        4.125,
        true,
        false,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut resumed = false;
    loop {
        let snapshot = decoder.snapshot();
        assert!(!snapshot.failed, "{:?}", snapshot.error);
        if snapshot.loaded && snapshot.position > 0.0 && decoder.frame().is_some() {
            if !resumed {
                assert!(snapshot.position >= 4.0, "started at {}", snapshot.position);
                resumed = true;
                decoder.command(Command::Seek(1.0));
            } else if (0.9..2.5).contains(&snapshot.position) {
                break;
            }
        }
        assert!(Instant::now() < deadline, "seek did not settle");
        std::thread::sleep(Duration::from_millis(10));
    }
    decoder.stop();
    while !decoder.snapshot().stopped {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "requires a PQ or HLG HEVC fixture, libmpv and its zscale/tonemap filters"]
fn software_hdr_is_converted_to_sdr_before_presentation() {
    bluefin_universal::mpv::enable_gl(false);
    let decoder = Decoder::start(
        std::env::var("BLUEFIN_QUALITY_FIXTURE").unwrap(),
        0.0,
        true,
        false,
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let state = decoder.snapshot();
        assert!(!state.failed, "{:?}", state.error);
        if let Some(frame) = decoder.frame() {
            assert_eq!(frame.size, [1920, 1080]);
            assert!(
                matches!(state.source_transfer.as_str(), "pq" | "hlg"),
                "{}",
                state.source_transfer
            );
            assert!(state.tone_mapped, "HDR was copied without tone mapping");
            assert_eq!(
                state.output_transfer, "srgb",
                "the GUI surface requires sRGB"
            );
            assert!(frame.rgba.chunks_exact(4).all(|pixel| pixel[3] == 255));
            // The generated bars must retain distinct colored regions.
            let colors: std::collections::HashSet<_> = frame
                .rgba
                .chunks_exact(4)
                .step_by(1024)
                .map(|p| [p[0] / 16, p[1] / 16, p[2] / 16])
                .collect();
            assert!(colors.len() >= 8, "lost color/detail during conversion");
            break;
        }
        assert!(Instant::now() < deadline, "no tone-mapped frame");
        std::thread::sleep(Duration::from_millis(20));
    }
    decoder.stop();
    while !decoder.snapshot().stopped {
        assert!(Instant::now() < deadline, "decoder did not retire");
        std::thread::sleep(Duration::from_millis(10));
    }
}
