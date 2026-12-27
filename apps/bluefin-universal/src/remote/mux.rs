//! Wrap Moonlight Web 3.1.1's compressed access units for the in-process
//! decoder. No encoder, recording, network listener or unbounded media queue.
use super::Result;
const BAD: &str = "The gateway sent an incompatible video stream.";

fn element(out: &mut Vec<u8>, id: &[u8], data: &[u8]) {
    out.extend_from_slice(id);
    if data.len() < 127 {
        out.push(0x80 | data.len() as u8);
    } else {
        out.extend_from_slice(&(0x10000000u32 | data.len() as u32).to_be_bytes());
    }
    out.extend_from_slice(data);
}
fn preamble(sps: &[u8], pps: &[u8], width: u16, height: u16) -> Result<Vec<u8>> {
    if !(4..=65535).contains(&sps.len()) || !(1..=65535).contains(&pps.len()) {
        return Err(BAD);
    }
    let mut out = Vec::new();
    let mut doc = Vec::new();
    element(&mut doc, &[0x42, 0x82], b"matroska");
    element(&mut doc, &[0x42, 0x87], &[4]);
    element(&mut doc, &[0x42, 0x85], &[2]);
    element(&mut out, &[0x1a, 0x45, 0xdf, 0xa3], &doc);
    out.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0xff]); // Segment of unknown length
    let mut info = Vec::new();
    element(&mut info, &[0x2a, 0xd7, 0xb1], &[0x0f, 0x42, 0x40]); // 1 ms timebase
    element(&mut info, &[0x4d, 0x80], b"Bluefin");
    element(&mut info, &[0x57, 0x41], b"Bluefin");
    element(&mut out, &[0x15, 0x49, 0xa9, 0x66], &info);
    let mut tracks = Vec::new();
    let mut video = vec![0xd7, 0x81, 1, 0x73, 0xc5, 0x81, 1, 0x83, 0x81, 1];
    element(&mut video, &[0x86], b"V_MPEG4/ISO/AVC");
    let mut config = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    config.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    config.extend_from_slice(sps);
    config.push(1);
    config.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    config.extend_from_slice(pps);
    element(&mut video, &[0x63, 0xa2], &config);
    let mut display = Vec::new();
    element(&mut display, &[0xb0], &width.to_be_bytes());
    element(&mut display, &[0xba], &height.to_be_bytes());
    element(&mut video, &[0xe0], &display);
    element(&mut tracks, &[0xae], &video);
    let mut audio = vec![0xd7, 0x81, 2, 0x73, 0xc5, 0x81, 2, 0x83, 0x81, 2];
    element(&mut audio, &[0x86], b"A_OPUS");
    element(
        &mut audio,
        &[0x63, 0xa2],
        b"OpusHead\x01\x02\0\0\x80\xbb\0\0\0\0\0",
    );
    let mut sound = vec![0x9f, 0x81, 2];
    element(&mut sound, &[0xb5], &48000f32.to_be_bytes());
    element(&mut audio, &[0xe1], &sound);
    element(&mut tracks, &[0xae], &audio);
    element(&mut out, &[0x16, 0x54, 0xae, 0x6b], &tracks);
    Ok(out)
}

// A single bounded cluster per packet lets demux start without the next IDR.
fn block(out: &mut Vec<u8>, track: u8, time: u64, key: bool, data: &[u8]) {
    out.reserve(27 + data.len());
    let size = data.len() as u32 + 4;
    out.extend_from_slice(&[0x1f, 0x43, 0xb6, 0x75]);
    out.extend_from_slice(&(0x10000000u32 | (size + 15)).to_be_bytes());
    out.extend_from_slice(&[0xe7, 0x88]);
    out.extend_from_slice(&time.to_be_bytes());
    out.push(0xa3);
    out.extend_from_slice(&(0x10000000u32 | size).to_be_bytes());
    out.extend_from_slice(&[0x80 | track, 0, 0, if key { 0x80 } else { 0 }]);
    out.extend_from_slice(data);
}
#[derive(Default)]
pub(super) struct Mux {
    last: Option<u32>,
    video_us: u64,
    audio_samples: u64,
    pub samples: u64,
}
impl Mux {
    pub fn packet(&mut self, msg: &[u8]) -> Result<Option<Vec<u8>>> {
        let mut out = Vec::new();
        match msg {
            [2, opus @ ..] if !opus.is_empty() && opus.len() <= 8192 => {
                if self.last.is_none() {
                    return Ok(None);
                }
                block(&mut out, 2, self.audio_samples / 48, true, opus);
                self.audio_samples += self.samples;
            }
            [1, key @ 0..=1, a, b, c, d, annex @ ..] if (5..=4194304).contains(&annex.len()) => {
                let mut stamp = u32::from_be_bytes([*a, *b, *c, *d]);
                // Three-byte start codes grow by one byte in the AVC container.
                // Reserve for the maximum allowed NAL count to avoid doubling
                // a large allocation for the last length prefix.
                let mut nals = memchr::memmem::find_iter(annex, &[0, 0, 1]).peekable();
                let mut frame = Vec::with_capacity(annex.len() + 1024);
                let mut picture = false;
                let (mut sps, mut pps) = (&[][..], &[][..]);
                let mut count = 0;
                while let Some(start) = nals.next() {
                    count += 1;
                    if count > 1024 {
                        return Err(BAD);
                    }
                    let mut end = nals.peek().copied().unwrap_or(annex.len());
                    while end > start + 3 && annex[end - 1] == 0 {
                        end -= 1;
                    }
                    let nal = annex
                        .get(start + 3..end)
                        .filter(|v| !v.is_empty())
                        .ok_or(BAD)?;
                    if nal[0] & 0x80 != 0 {
                        return Err(BAD);
                    }
                    match nal[0] & 31 {
                        // Moonlight Web marks IDRs explicitly. Headers or
                        // supplemental data alone never constitute a frame.
                        1 | 5 if nal.len() > 1 && (nal[0] & 31 == 5) == (*key == 1) => {
                            picture = true
                        }
                        1 | 5 => return Err(BAD),
                        7 => sps = nal,
                        8 => pps = nal,
                        _ => {}
                    }
                    frame.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                    frame.extend_from_slice(nal);
                }
                if !picture {
                    return Err(BAD);
                }
                if let Some(last) = self.last {
                    // The gateway can send a late presentation timestamp in
                    // decode order. Keep reference frames and advance by one
                    // Matroska tick until the source catches up. Subtract in
                    // the 32-bit clock domain so normal wrap still works.
                    let delta = stamp.wrapping_sub(last) as i32;
                    if !(-500_000..=5_000_000).contains(&delta) {
                        return Err(BAD);
                    }
                    let delta = delta.max(1_000) as u32;
                    stamp = last.wrapping_add(delta);
                    self.video_us += delta as u64;
                } else {
                    if *key != 1 {
                        return Ok(None);
                    }
                    out = preamble(sps, pps, 1280, 720)?;
                }
                self.last = Some(stamp);
                block(&mut out, 1, self.video_us / 1000, *key == 1, &frame);
            }
            [0, ..] => return Ok(None),
            _ => return Err(BAD),
        }
        Ok(Some(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_and_non_idr_slices_cannot_start_a_desktop() {
        let mut mux = Mux::default();
        let mut data = vec![1, 1, 0, 0, 0, 0, 0, 0, 1, 0x67, 100, 1, 2, 0, 0, 1, 0x68, 1];
        assert!(mux.packet(&data).is_err());
        data.extend([0, 0, 1, 0x41, 1]);
        assert!(mux.packet(&data).is_err());
        assert!(mux.packet(&[2, 1]).unwrap().is_none());
        assert_eq!(mux.last, None);
        data[21] = 0x65;
        assert!(mux.packet(&data).unwrap().is_some());
        assert!(mux.packet(&[1, 0, 0, 0, 0, 1, 0, 0, 1, 0x09, 1]).is_err());
        assert_eq!(mux.last, Some(0));
    }

    #[test]
    fn late_presentations_preserve_decode_order_without_accumulating_delay() {
        let mut mux = Mux {
            last: Some(6_764_822),
            ..Default::default()
        };
        let video = |stamp: u32| {
            let mut data = vec![1, 0];
            data.extend(stamp.to_be_bytes());
            data.extend([0, 0, 1, 0x41, 1]);
            data
        };
        // Timing observed from a paired Sunshine desktop under load.
        assert!(mux.packet(&video(6_635_077)).unwrap().is_some());
        assert_eq!(mux.video_us, 1_000);
        mux.packet(&video(6_784_822)).unwrap();
        assert_eq!(mux.video_us, 20_000);
        assert!(mux.packet(&video(1)).is_err());
        assert!(mux.packet(&video(30_000_000)).is_err());
        mux.last = Some(u32::MAX - 9_999);
        mux.packet(&video(10_000)).unwrap();
        assert_eq!(mux.video_us, 40_000);
    }
}
