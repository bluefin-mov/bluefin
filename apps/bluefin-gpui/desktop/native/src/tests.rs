use super::*;
use std::{cell::Cell, io::Read, time::Instant};

// Generated solid red, 30 Hz, libx264, one thread, zerolatency, ref=1.
const SPS: &[u8] =
    b"\x67\x64\x00\x0a\xac\xb4\xf6\x02\x20\x00\x00\x03\x00\x20\x00\x00\x07\x91\xe2\x44\xd4";
const PPS: &[u8] = b"\x68\xef\x0f\x2c\x8b";
const IDR: &[u8] =
    b"\x65\x88\x84\x04\xbf\xfe\xe8\xc9\xfc\xcb\x2b\x2f\xe3\xd4\x37\xb3\x46\x29\xb3\x4d";
const DELTA: &[u8] = b"\x41\x9a\x26\x20\x97\xff\xfe\xe0";
const WIDE: &[u8] =
    b"\x67\x64\x00\x2a\xac\xb4\x00\x80\xf6\x02\x20\x00\x00\x03\x00\x20\x00\x00\x07\x91\xe3\x06\x54";

fn avcc(unit: &[u8]) -> Vec<u8> {
    let mut data = (unit.len() as u32).to_be_bytes().to_vec();
    data.extend(unit);
    data
}

#[derive(Default)]
struct Target {
    frames: Vec<(i64, u32, u32)>,
    closed: usize,
    refuse: bool,
}

impl Surface for &mut Target {
    fn present(&mut self, picture: Picture) -> bool {
        let frame = picture.frame;
        assert!(frame.y.iter().all(|y| *y == 81));
        assert!(frame.u.iter().all(|u| *u == 90));
        assert!(frame.v.iter().all(|v| *v == 240));
        self.frames
            .push((picture.pts_us, frame.width, frame.height));
        !self.refuse
    }
    fn clear(&mut self) {
        self.closed += 1;
    }
}

#[test]
fn same_packet_output_delta_and_reconfiguration() {
    let mut target = Target::default();
    {
        let mut video = Video::new(&mut target);
        assert!(video.receive(0, Some((SPS, PPS)), &avcc(IDR), || false));
        assert!(video.receive(30, None, &avcc(DELTA), || false));
        let sps = b"\x67\x64\x00\x0a\xac\xb4\x4b\xf1\x18\x08\x80\x00\x00\x03\x00\x80\x00\x00\x1e\x47\x89\x13\x50";
        let idr = b"\x65\x88\x84\x04\xbf\xfe\xe8\xc9\xfc\xcb\x2b\x2f\xe3\xd4\x37\xb3\x46\x29\xb3\x49\xa7\x1b\xb0\x70\x2f\xe1";
        assert!(video.receive(60, Some((sps, PPS)), &avcc(idr), || false));
        assert!(!video.receive(60, Some((SPS, PPS)), &avcc(IDR), || false));
        assert!(!video.receive(90, Some((SPS, PPS)), &avcc(IDR), || false));
    }
    assert_eq!(target.frames, [(0, 16, 16), (30, 16, 16), (60, 32, 18)]);
    assert_eq!(target.closed, 1);
}

#[test]
fn invalid_packets_close_without_upload() {
    let key = Some((SPS, PPS));
    for (params, packet) in [
        (None, avcc(DELTA)),
        (None, avcc(IDR)),
        (key, avcc(DELTA)),
        (key, avcc(&[0x65, 0])),
        (key, avcc(&[0xe5, 1])),
        (key, [avcc(IDR), avcc(IDR)].concat()),
        (key, [avcc(IDR), vec![0]].concat()),
        (key, vec![0xff; 4]),
        (key, vec![0; MAX_PACKET]),
        (Some((WIDE, PPS)), avcc(IDR)),
        (Some((SPS, SPS)), avcc(IDR)),
        (Some((&SPS[..4], PPS)), avcc(IDR)),
    ] {
        let mut target = Target::default();
        {
            let mut video = Video::new(&mut target);
            assert!(!video.receive(1, params, &packet, || false));
            assert!(!video.receive(2, key, &avcc(IDR), || false));
        }
        assert_eq!(target.closed, 1);
        assert!(target.frames.is_empty());
    }
}

#[test]
fn stop_before_decode_before_upload_or_during_upload_is_terminal() {
    for stop in 1..=3 {
        let mut target = Target::default();
        let checks = Cell::new(0);
        {
            let mut video = Video::new(&mut target);
            assert!(!video.receive(0, Some((SPS, PPS)), &avcc(IDR), || {
                checks.set(checks.get() + 1);
                checks.get() == stop
            }));
            video.close();
        }
        assert_eq!(target.closed, 1);
        assert_eq!(target.frames.len(), usize::from(stop == 3));
    }
}

#[test]
fn lost_surface_and_dropped_callback_clear_once() {
    for refuse in [true, false] {
        let mut target = Target {
            refuse,
            ..Default::default()
        };
        {
            let mut video = Video::new(&mut target);
            assert_eq!(
                video.receive(0, Some((SPS, PPS)), &avcc(IDR), || false),
                !refuse
            );
        }
        assert_eq!(target.closed, 1);
    }
}

#[cfg(feature = "connect")]
#[test]
fn revoked_call_never_presents() {
    use mesh_connect::native::rooms::native_avc::Sample;
    let call = bluefin_native_remote::Call::default();
    let mut target = Target::default();
    {
        let mut render = renderer(&call, &mut target);
        call.revoke();
        let sample = Sample {
            pts_us: 0,
            parameters: Some((SPS, PPS)),
            data: &avcc(IDR),
        };
        assert!(!render(sample, &|| None));
    }
    assert!(target.frames.is_empty());
    assert_eq!(target.closed, 1);
}

#[test]
#[ignore = "requires generated single-slice Annex B and reference I420, see README"]
fn generated_stream() {
    struct Compare {
        raw: std::fs::File,
        start: Instant,
        timings: Vec<u128>,
        pixels: Vec<u8>,
    }
    impl Surface for &mut Compare {
        fn present(&mut self, picture: Picture) -> bool {
            self.timings.push(self.start.elapsed().as_micros());
            let frame = picture.frame;
            for plane in [&frame.y, &frame.u, &frame.v] {
                self.pixels.resize(plane.len(), 0);
                self.raw.read_exact(&mut self.pixels).unwrap();
                assert!(
                    self.pixels == *plane,
                    "plane differs at picture {}",
                    self.timings.len()
                );
            }
            true
        }
        fn clear(&mut self) {}
    }
    let bytes = std::fs::read(std::env::var_os("GENERATED_H264").unwrap()).unwrap();
    let mut sink = Compare {
        raw: std::fs::File::open(std::env::var_os("REFERENCE_I420").unwrap()).unwrap(),
        start: Instant::now(),
        timings: Vec::new(),
        pixels: Vec::new(),
    };
    let mut video = Video::new(&mut sink);
    let mut params = (None, None);
    let mut data = Vec::new();
    let mut count = 0;
    let mut starts = bytes
        .windows(3)
        .enumerate()
        .filter_map(|(at, b)| (b == [0, 0, 1]).then_some(at))
        .chain([bytes.len()])
        .peekable();
    while let Some(at) = starts.next() {
        let Some(&end) = starts.peek() else { break };
        let mut unit = &bytes[at + 3..end];
        while unit.last() == Some(&0) {
            unit = &unit[..unit.len() - 1];
        }
        match unit[0] & 31 {
            7 => params.0 = Some(unit),
            8 => params.1 = Some(unit),
            1 | 5 => {
                data.extend(avcc(unit));
                video.surface.as_mut().unwrap().start = Instant::now();
                assert!(
                    video.receive(count, params.0.zip(params.1), &data, || false),
                    "picture {count}"
                );
                data.clear();
                params = (None, None);
                count += 1;
                if count == 64 {
                    break;
                }
            }
            _ => data.extend(avcc(unit)),
        }
    }
    drop(video);
    let times = &mut sink.timings;
    assert_eq!(times.len(), 64);
    times.sort_unstable();
    eprintln!(
        "64 matching I420 pictures, decode to callback p50={} µs p95={} µs",
        times[31], times[60]
    );
}

#[test]
fn slow_ui_keeps_only_newest_picture_and_clears_pending_work() {
    let wakes = Cell::new(0);
    let (display, surface) = latest(|| wakes.set(wakes.get() + 1));
    let mut video = Video::new(surface);
    assert!(matches!(display.take(), Update::Unchanged));
    assert!(video.receive(1, Some((SPS, PPS)), &avcc(IDR), || false));
    assert!(video.receive(2, None, &avcc(DELTA), || false));
    assert_eq!(wakes.get(), 1);
    assert!(matches!(
        display.take(),
        Update::Frame(Picture { pts_us: 2, .. })
    ));
    assert!(matches!(display.take(), Update::Unchanged));
    assert!(video.receive(3, Some((SPS, PPS)), &avcc(IDR), || false));
    drop(video);
    assert_eq!(wakes.get(), 3);
    assert!(matches!(display.take(), Update::Closed));
    assert!(matches!(display.take(), Update::Closed));
}

#[test]
fn ui_loss_rejects_the_pending_receipt() {
    let (display, surface) = latest(|| {});
    let mut video = Video::new(surface);
    drop(display);
    assert!(!video.receive(1, Some((SPS, PPS)), &avcc(IDR), || false));
}
