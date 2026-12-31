//! Hardware H.264 encoding for an already authorized macOS video source.
//! No source enumeration, permission prompts, input injection or networking.
//! The synthetic frame generator is available only in tests and the benchmark.
#[cfg(any(target_os = "macos", target_abi = "macabi"))]
mod apple;
#[cfg(any(test, target_os = "macos", target_abi = "macabi"))]
mod delivery;
#[cfg(any(target_os = "macos", target_abi = "macabi"))]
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

#[cfg(any(test, target_os = "macos", target_abi = "macabi"))]
mod avc {
    use super::{AccessUnit, Error};

    const START: [u8; 4] = [0, 0, 0, 1];

    /// Read length-prefixed NAL units without assuming a single slice per frame.
    #[cfg(any(target_os = "macos", target_abi = "macabi", test))]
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
                    // Put the parameter sets before any prefix SEI or delimiter.
                    let prefix = annex_b.len();
                    for (set, expected) in [(sps, 7), (pps, 8)] {
                        if set.first().map(|b| b & 0x9f) != Some(expected) {
                            return Err(Error::InvalidSample);
                        }
                        annex_b.extend_from_slice(&START);
                        annex_b.extend_from_slice(set);
                    }
                    annex_b.rotate_left(prefix);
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

impl AccessUnit {
    /// Transfer the compressed allocation into a native Connect packet. Our
    /// unpacker normalizes every start code to four bytes. The emulation
    /// prevention bytes in the intervening EBSP remain untouched.
    pub fn into_native_packet(self) -> Result<Vec<u8>, Error> {
        let mut bytes = self.annex_b;
        if self.pts_us < 0
            || bytes.len() > 2 * 1024 * 1024 - 10
            || !bytes.starts_with(&[0, 0, 0, 1])
        {
            return Err(Error::InvalidSample);
        }
        let mut pos = 0;
        loop {
            let begin = pos + 4;
            let end = bytes[begin..]
                .windows(4)
                .position(|s| s == [0, 0, 0, 1])
                .map_or(bytes.len(), |offset| begin + offset);
            if end - begin < 2 {
                return Err(Error::InvalidSample);
            }
            bytes[pos..begin].copy_from_slice(&((end - begin) as u32).to_be_bytes());
            if end == bytes.len() {
                break;
            }
            pos = end;
        }
        bytes.resize(bytes.len() + 10, 0);
        bytes.rotate_right(10);
        bytes[0] = 11;
        bytes[1] = self.keyframe as u8;
        bytes[2..10].copy_from_slice(&self.pts_us.to_be_bytes());
        Ok(bytes)
    }
}
#[test]
fn native_packet_keeps_parameters_before_sei_and_slices() {
    let sample = avc::unpack(
        41,
        &[2, 6, 9, 2, 0x65, 1, 2, 0x65, 2],
        1,
        &[0x67, 1],
        &[0x68, 2],
    )
    .unwrap();
    let bytes = sample.into_native_packet().unwrap();
    assert_eq!(bytes[..10], [11, 1, 0, 0, 0, 0, 0, 0, 0, 41]);
    assert_eq!(
        bytes[10..],
        [
            0, 0, 0, 2, 0x67, 1, 0, 0, 0, 2, 0x68, 2, 0, 0, 0, 2, 6, 9, 0, 0, 0, 2, 0x65, 1, 0, 0,
            0, 2, 0x65, 2
        ]
    );
}
