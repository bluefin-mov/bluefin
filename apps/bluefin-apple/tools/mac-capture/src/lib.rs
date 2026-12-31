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
    /// Native header followed by length-prefixed AVC units. Built only
    /// by the checked VideoToolbox unpacker. Never scan compressed data.
    packet: Vec<u8>,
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

    fn push_unit(packet: &mut Vec<u8>, nal: &[u8]) -> Result<(), Error> {
        let len = u32::try_from(nal.len()).map_err(|_| Error::InvalidSample)?;
        packet.extend_from_slice(&len.to_be_bytes());
        packet.extend_from_slice(nal);
        Ok(())
    }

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
        let mut packet = Vec::with_capacity(bytes.len() + sps.len() + pps.len() + 18);
        packet.extend_from_slice(&[11, 0]);
        packet.extend_from_slice(&pts_us.to_be_bytes());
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
                    let prefix = packet.len() - 10;
                    for (set, expected) in [(sps, 7), (pps, 8)] {
                        if set.first().map(|b| b & 0x9f) != Some(expected) {
                            return Err(Error::InvalidSample);
                        }
                        push_unit(&mut packet, set)?;
                    }
                    packet[10..].rotate_left(prefix);
                    packet[1] = 1;
                }
                idr = Some(key);
            }
            push_unit(&mut packet, nal)?;
            bytes = tail;
        }
        Ok(AccessUnit {
            pts_us,
            keyframe: idr.ok_or(Error::InvalidSample)?,
            packet,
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
                au.into_annex_b(),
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
                assert_eq!(au.into_annex_b(), [0, 0, 0, 1, 0x41, 3]);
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

pub const MAX_NATIVE_PACKET: usize = 2 * 1024 * 1024;

impl AccessUnit {
    pub fn oversized(&self) -> bool {
        self.packet.len() > MAX_NATIVE_PACKET
    }

    pub fn encoded_len(&self) -> usize {
        self.packet.len() - 10
    }

    /// Only synthetic benchmarks need Annex B. The stream retains the
    /// length prefixes supplied by the encoder and transfers the allocation.
    #[cfg(any(test, feature = "bench"))]
    pub fn into_annex_b(mut self) -> Vec<u8> {
        let mut start = 10;
        while start < self.packet.len() {
            let length = &mut self.packet[start..start + 4];
            let size = u32::from_be_bytes(length[..].try_into().unwrap()) as usize;
            length.copy_from_slice(&[0, 0, 0, 1]);
            start += size + 4;
        }
        self.packet.drain(..10);
        self.packet
    }

    pub fn into_native_packet(self) -> Result<Vec<u8>, Error> {
        if self.pts_us < 0 || self.oversized() || self.packet.len() <= 10 {
            return Err(Error::InvalidSample);
        }
        let mut rest = &self.packet[10..];
        while !rest.is_empty() {
            let (len, body) = rest.split_first_chunk::<4>().ok_or(Error::InvalidSample)?;
            let size = u32::from_be_bytes(*len) as usize;
            if size < 2 {
                return Err(Error::InvalidSample);
            }
            rest = body.get(size..).ok_or(Error::InvalidSample)?;
        }
        Ok(self.packet)
    }
}

#[test]
fn native_packet_preserves_payload_and_moves_the_same_allocation() {
    let sample = avc::unpack(1, &[0, 0, 0, 7, 0x41, 0, 0, 3, 0, 0, 2], 4, &[], &[]).unwrap();
    let address = sample.packet.as_ptr();
    let packet = sample.into_native_packet().unwrap();
    assert_eq!(address, packet.as_ptr());
    assert_eq!(&packet[10..], &[0, 0, 0, 7, 0x41, 0, 0, 3, 0, 0, 2]);
    for extra in [0, 1] {
        let size = MAX_NATIVE_PACKET - 14 + extra;
        let mut bytes = (size as u32).to_be_bytes().to_vec();
        bytes.resize(size + 4, 0x41);
        let sample = avc::unpack(2, &bytes, 4, &[], &[]).unwrap();
        assert_eq!(sample.oversized(), extra == 1);
        assert_eq!(sample.into_native_packet().is_ok(), extra == 0);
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
