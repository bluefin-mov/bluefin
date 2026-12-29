//! Generated video-range NV12 IOSurfaces. No screen access.
use super::*;

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferIOSurfacePropertiesKey: Obj;
    fn CVPixelBufferCreate(
        allocator: Obj,
        width: usize,
        height: usize,
        format: u32,
        attributes: Obj,
        out: *mut Obj,
    ) -> i32;
    fn CVPixelBufferLockBaseAddress(buffer: Obj, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(buffer: Obj, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddressOfPlane(buffer: Obj, plane: usize) -> *mut u8;
    fn CVPixelBufferGetBytesPerRowOfPlane(buffer: Obj, plane: usize) -> usize;
    fn CVPixelBufferGetIOSurface(buffer: Obj) -> Obj;
}

pub struct Frame(Owned);

impl Frame {
    pub fn new(width: u32, height: u32, phase: usize) -> Result<Self, Error> {
        if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(Error::Configuration);
        }
        let (w, h) = (width as usize, height as usize);
        let mut raw = null_mut();
        // SAFETY: both dictionaries live through creation. Each row uses CoreVideo's
        // actual stride. The allocation remains exclusively locked until initialized.
        unsafe {
            let empty = Owned::dictionary([], [])?;
            let attrs = Owned::dictionary([kCVPixelBufferIOSurfacePropertiesKey], [empty.0])?;
            check(
                "allocate",
                CVPixelBufferCreate(null_mut(), w, h, NV12, attrs.0, &mut raw),
            )?;
            let frame = Self(Owned::new(raw)?);
            if CVPixelBufferGetIOSurface(raw).is_null() {
                return Err(Error::InvalidBuffer);
            }
            check("lock", CVPixelBufferLockBaseAddress(raw, 0))?;
            for plane in 0..2 {
                let base = CVPixelBufferGetBaseAddressOfPlane(raw, plane);
                let stride = CVPixelBufferGetBytesPerRowOfPlane(raw, plane);
                if base.is_null() || stride < w {
                    CVPixelBufferUnlockBaseAddress(raw, 0);
                    return Err(Error::InvalidBuffer);
                }
                for y in 0..(h >> plane) {
                    let row = slice::from_raw_parts_mut(base.add(y * stride), w);
                    if plane == 0 {
                        // A scrolling grid of glyph-like marks and a bright moving block.
                        let line = y + (phase % 1024) * 3;
                        for (x, luma) in row.iter_mut().enumerate() {
                            *luma = if x.abs_diff((phase % 1024) * 47 % w) < 35
                                && y.abs_diff(h / 2) < 45
                            {
                                230
                            } else if line % 24 < 13 && x % 12 < 9 && (x / 12 + line / 24) % 9 < 7 {
                                150 + ((x ^ line) % 64) as u8
                            } else {
                                28 + ((x + line) / 64 % 40) as u8
                            };
                        }
                    } else {
                        for (i, uv) in row.chunks_exact_mut(2).enumerate() {
                            uv.copy_from_slice(&[
                                96 + (i / 64 % 64) as u8,
                                144 - (y / 48 % 48) as u8,
                            ]);
                        }
                    }
                }
            }
            check("unlock", CVPixelBufferUnlockBaseAddress(raw, 0))?;
            Ok(frame)
        }
    }

    pub fn try_submit(
        &self,
        encoder: &mut Encoder,
        pts_us: i64,
        force: bool,
    ) -> Result<bool, Error> {
        // SAFETY: the frame is immutable and VideoToolbox retains it as needed.
        unsafe { encoder.try_submit(self.0.0, pts_us, force) }
    }

    pub fn encode(
        &self,
        encoder: &mut Encoder,
        pts_us: i64,
        force: bool,
    ) -> Result<AccessUnit, Error> {
        // SAFETY: the frame owns the immutable pixel buffer.
        unsafe { encoder.encode(self.0.0, pts_us, force) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_config_before_session_creation() {
        for config in [
            (0, 480, 60, 100),
            (641, 480, 60, 100),
            (640, 480, 0, 100),
            (640, 480, 60, u32::MAX),
        ] {
            assert!(matches!(
                Encoder::new(config.0, config.1, config.2, config.3),
                Err(Error::Configuration)
            ));
        }
    }

    #[test]
    fn bounded_stream_delivers_tail_and_forced_idr_in_order() {
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        let mut enc = Encoder::interactive(1280, 720, 120, 5_000_000)
            .unwrap()
            .with_delivery(move |unit| tx.try_send(unit).is_ok())
            .unwrap();
        for i in 1..=2 {
            // Drop the caller's reference immediately after each submission.
            assert!(
                Frame::new(1280, 720, i)
                    .unwrap()
                    .try_submit(&mut enc, i as i64, false)
                    .unwrap()
            );
        }
        enc.drain().unwrap();
        assert_eq!(enc.pending(), Ok(0));
        for i in 1..=2 {
            let unit = rx.try_recv().unwrap().unwrap();
            assert_eq!(unit.pts_us, i);
            assert_eq!(unit.keyframe, i == 1);
        }
        assert!(
            Frame::new(1280, 720, 3)
                .unwrap()
                .try_submit(&mut enc, 3, true)
                .unwrap()
        );
        enc.drain().unwrap();
        assert!(rx.try_recv().unwrap().unwrap().keyframe);
    }

    #[test]
    fn hardware_idr_delta_recovery_and_input_validation() {
        let mut enc = Encoder::new(1280, 720, 60, 5_000_000).unwrap();
        let a = Frame::new(1280, 720, 0).unwrap();
        let b = Frame::new(1280, 720, 1).unwrap();
        let wrong = Frame::new(640, 480, 0).unwrap();
        assert_eq!(wrong.encode(&mut enc, 0, false), Err(Error::InvalidBuffer));
        let first = a.encode(&mut enc, 0, false).unwrap();
        assert!(first.keyframe);
        assert!(
            first
                .into_annex_b()
                .windows(5)
                .any(|s| s[0..4] == [0, 0, 0, 1] && s[4] & 31 == 7)
        );
        assert_eq!(b.encode(&mut enc, 0, false), Err(Error::Timestamp));
        assert!(!b.encode(&mut enc, 16_667, false).unwrap().keyframe);
        assert!(a.encode(&mut enc, 33_333, true).unwrap().keyframe);
    }
}
