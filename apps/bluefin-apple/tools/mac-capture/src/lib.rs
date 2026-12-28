//! Hardware H.264 encoding for an already authorized macOS video source.
//! No source enumeration, permission prompts, input injection or networking.
//! The experimental backend is compiled only for tests or a synthetic benchmark.
#![cfg(any(test, feature = "bench"))]
#[cfg(target_os = "macos")]
mod apple;
#[cfg(target_os = "macos")]
pub use apple::Encoder;
#[cfg(all(target_os = "macos", feature = "bench"))]
pub use apple::synthetic;

#[derive(Debug, PartialEq, Eq)]
pub struct AccessUnit {
    pub pts_us: i64,
    /// An independently decodable IDR with in-band SPS and PPS.
    pub keyframe: bool,
    /// One H.264 access unit with four-byte Annex B start codes.
    pub annex_b: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Configuration,
    InvalidBuffer,
    Timestamp,
    HardwareUnavailable,
    Dropped,
    InvalidSample,
    Platform(&'static str, i32),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "macOS H.264 encoder: {self:?}")
    }
}
impl std::error::Error for Error {}

#[cfg(any(test, target_os = "macos"))]
mod avc {
    use super::{AccessUnit, Error};

    const START: [u8; 4] = [0, 0, 0, 1];

    /// Read length-prefixed NAL units without assuming a single slice per frame.
    pub(crate) fn unpack(
        pts_us: i64,
        mut bytes: &[u8],
        length_size: usize,
        sps: &[u8],
        pps: &[u8],
    ) -> Result<AccessUnit, Error> {
        if !matches!(length_size, 1 | 2 | 4) {
            return Err(Error::InvalidSample);
        }
        let mut annex_b = Vec::with_capacity(bytes.len() + sps.len() + pps.len() + 8);
        let mut idr = None;
        while !bytes.is_empty() {
            let (prefix, rest) = bytes
                .split_at_checked(length_size)
                .ok_or(Error::InvalidSample)?;
            let size = prefix.iter().fold(0usize, |n, &b| (n << 8) | b as usize);
            let (nal, tail) = rest.split_at_checked(size).ok_or(Error::InvalidSample)?;
            let header = *nal.first().ok_or(Error::InvalidSample)?;
            if header & 0x80 != 0 {
                return Err(Error::InvalidSample);
            }
            let kind = header & 31;
            if matches!(kind, 1 | 5) {
                let key = kind == 5;
                if idr.is_some_and(|old| old != key) {
                    return Err(Error::InvalidSample);
                }
                if key && idr.is_none() {
                    for (set, expected) in [(sps, 7), (pps, 8)] {
                        if set.first().map(|b| b & 0x9f) != Some(expected) {
                            return Err(Error::InvalidSample);
                        }
                        annex_b.extend_from_slice(&START);
                        annex_b.extend_from_slice(set);
                    }
                }
                idr = Some(key);
            }
            annex_b.extend_from_slice(&START);
            annex_b.extend_from_slice(nal);
            bytes = tail;
        }
        Ok(AccessUnit {
            pts_us,
            keyframe: idr.ok_or(Error::InvalidSample)?,
            annex_b,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn multi_slice_idr_includes_parameter_sets_once() {
            let au = unpack(72, &[0, 2, 0x65, 1, 0, 2, 0x65, 2], 2, &[0x67], &[0x68]).unwrap();
            assert_eq!(au.pts_us, 72);
            assert!(au.keyframe);
            assert_eq!(
                au.annex_b,
                [
                    0, 0, 0, 1, 0x67, 0, 0, 0, 1, 0x68, 0, 0, 0, 1, 0x65, 1, 0, 0, 0, 1, 0x65, 2
                ]
            );
        }

        #[test]
        fn predicted_frames_do_not_resend_parameters() {
            for input in [&[2, 0x41, 3][..], &[0, 2, 0x41, 3], &[0, 0, 0, 2, 0x41, 3]] {
                let au = unpack(7, input, input.len() - 2, &[], &[]).unwrap();
                assert!(!au.keyframe);
                assert_eq!(au.annex_b, [0, 0, 0, 1, 0x41, 3]);
            }
        }

        #[test]
        fn malformed_lengths_missing_slices_or_parameters_fail_closed() {
            for bad in [
                &[][..],
                &[0],
                &[2, 0x41],
                &[1, 0x65],
                &[1, 6],
                &[1, 0xc1],
                &[1, 0x41, 1, 0x65],
                &[1, 0x41, 3],
            ] {
                assert_eq!(unpack(0, bad, 1, &[], &[]), Err(Error::InvalidSample));
            }
            for n in [0, 3, 5, usize::MAX] {
                assert_eq!(
                    unpack(0, &[1, 0x41], n, &[], &[]),
                    Err(Error::InvalidSample)
                );
            }
        }
    }
}
