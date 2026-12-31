//! View-only desktop media adapter for Bluefin Native Remote.
//!
//! Supply `renderer` to `Call::view` on a worker. One call owns one
//! decoder. Its callback returns only after the sink consumes the picture.
#![forbid(unsafe_code)]

use rust_h264::{
    decoder::{ChromaFormat, Decoder},
    nal::{NalUnit, NalUnitType, parse_avcc, parse_sps_info},
    pps::{Pps, parse_pps},
    slice::{SliceType, parse_slice_header},
    sps::{Sps, parse_sps},
};
use std::panic::{AssertUnwindSafe, catch_unwind};

mod display;
pub use display::{Display, Update, latest};
pub use rust_h264::{decoder::Frame, nal::SpsInfo};

/// Tightly packed 8-bit I420, with source timestamp and colour metadata.
/// The output owns the planes. Moving a picture to the UI needs no copy.
pub struct Picture {
    pub pts_us: i64,
    pub format: SpsInfo,
    pub frame: Frame,
}

/// A worker-side upload target. Return false to end playback.
/// Clear any retained copy and invalidate pending presentation work on close.
pub trait Surface {
    fn present(&mut self, picture: Picture) -> bool;
    fn clear(&mut self);
}

/// Build a fresh callback for a single `Call::view`. A rejected picture
/// terminates the stream without a receipt. Closing or cancelling the future
/// drops the callback and clears the surface, even before the first frame.
#[cfg(feature = "connect")]
pub fn renderer<'a>(
    call: &'a bluefin_native_remote::Call,
    surface: impl Surface + 'a,
) -> impl FnMut(mesh_connect::native::rooms::native_avc::Sample<'_>, &dyn Fn() -> Option<bool>) -> bool
+ 'a {
    let mut video = Video::new(surface);
    move |sample, _| {
        video.receive(sample.pts_us, sample.parameters, sample.data, || {
            !call.connected()
        })
    }
}

/// Serial media consumer. This type only decodes pictures. It has no transport
/// or authority to start a session. Use the Connect adapter for live playback.
pub struct Video<S: Surface> {
    surface: Option<S>,
    stream: Option<Stream>,
    last_pts: i64,
}

impl<S: Surface> Video<S> {
    pub fn new(surface: S) -> Self {
        Self {
            surface: Some(surface),
            stream: None,
            last_pts: -1,
        }
    }

    /// One AVCC access unit, with separate SPS and PPS on each IDR. Poll for
    /// cancellation around synchronous decode and upload. Failure is terminal.
    pub fn receive(
        &mut self,
        pts_us: i64,
        parameters: Option<(&[u8], &[u8])>,
        data: &[u8],
        revoked: impl Fn() -> bool,
    ) -> bool {
        let Some(surface) = &mut self.surface else {
            return false;
        };
        let ok = catch_unwind(AssertUnwindSafe(|| {
            if revoked() || pts_us <= self.last_pts || data.len() > MAX_PACKET - 10 {
                return None;
            }
            if let Some((sps, pps)) = parameters {
                if sps.len() > 65535
                    || pps.len() > 65535
                    || data.len() + 18 + sps.len() + pps.len() > MAX_PACKET
                {
                    return None;
                }
                // Never retain an old reference or parameter set across an IDR.
                self.stream = Some(Stream::open(sps, pps)?);
            }
            let stream = self.stream.as_mut()?;
            let frame = stream.decode(data, parameters.is_some())?;
            let picture = Picture {
                pts_us,
                format: stream.info,
                frame,
            };
            (!revoked() && surface.present(picture) && !revoked()).then_some(())
        }))
        .is_ok_and(|result| result.is_some());
        if ok {
            self.last_pts = pts_us;
        } else {
            self.close();
        }
        ok
    }

    pub fn close(&mut self) {
        self.stream = None;
        if let Some(mut surface) = self.surface.take() {
            surface.clear();
        }
    }
}

impl<S: Surface> Drop for Video<S> {
    fn drop(&mut self) {
        self.close();
    }
}

const MAX_PACKET: usize = 2 * 1024 * 1024;

struct Stream {
    decoder: Decoder,
    sps: Sps,
    pps: Pps,
    info: SpsInfo,
}

fn parameter(bytes: &[u8], kind: NalUnitType) -> Option<NalUnit<'static>> {
    let mut data = Vec::with_capacity(bytes.len() + 2);
    data.extend(u16::try_from(bytes.len()).ok()?.to_be_bytes());
    data.extend(bytes);
    let unit = parse_avcc(&data, 2).pop()?;
    (unit.nal_unit_type == kind && unit.nal_ref_idc != 0).then(|| NalUnit {
        nal_ref_idc: unit.nal_ref_idc,
        nal_unit_type: kind,
        rbsp: unit.rbsp.into_owned().into(),
    })
}

impl Stream {
    fn open(sequence: &[u8], picture: &[u8]) -> Option<Self> {
        let sequence = parameter(sequence, NalUnitType::Sps)?;
        let picture = parameter(picture, NalUnitType::Pps)?;
        let info = parse_sps_info(&sequence).ok()?;
        // Bound the allocation before decoding a slice, including cropped-away
        // macroblocks. This viewer has no reordering queue or field pairing.
        if !(1..=4096).contains(&info.coded_width)
            || !(1..=4096).contains(&info.coded_height)
            || info.coded_width * info.coded_height > 4096 * 2304
            || info.width == 0
            || info.height == 0
            || !info.progressive
            || info.chroma_format != 1
            || info.bit_depth_luma != 8
            || info.bit_depth_chroma != 8
            || info.reference_frames > 4
            || info.max_reorder_frames.unwrap_or(0) != 0
        {
            return None;
        }
        let sps = parse_sps(&sequence.rbsp).ok()?;
        let pps = parse_pps(&picture.rbsp, Some(&sps)).ok()?;
        if pps.seq_parameter_set_id != sps.seq_parameter_set_id {
            return None;
        }
        let mut decoder = Decoder::new();
        decoder.decode_nal(&sequence).ok()?;
        decoder.decode_nal(&picture).ok()?;
        Some(Self {
            decoder,
            sps,
            pps,
            info,
        })
    }

    fn decode(&mut self, mut data: &[u8], key: bool) -> Option<Frame> {
        let mut previous = None;
        let mut slices = 0;
        let mut units = 0;
        while !data.is_empty() {
            units += 1;
            let (size, body) = data.split_first_chunk::<4>()?;
            let len = u32::from_be_bytes(*size) as usize;
            if units > 256 || len < 2 || len > body.len() {
                return None;
            }
            // Parse exactly one validated unit. parse_avcc by itself accepts
            // a truncated tail and silently skips forbidden NAL headers.
            let unit = parse_avcc(&data[..4 + len], 4).pop()?;
            data = &body[len..];
            match unit.nal_unit_type {
                NalUnitType::Sei | NalUnitType::AccessUnitDelimiter | NalUnitType::FillerData => {
                    continue;
                }
                NalUnitType::SliceIdr if key && unit.nal_ref_idc != 0 => (),
                NalUnitType::Slice if !key => (),
                _ => return None,
            }
            slices += 1;
            let (header, _) = parse_slice_header(
                &unit.rbsp,
                &self.sps,
                &self.pps,
                unit.nal_unit_type,
                unit.nal_ref_idc,
            )
            .ok()?;
            let first = header.first_mb_in_slice;
            let picture = (
                header.frame_num,
                header.pic_order_cnt_lsb,
                header.idr_pic_id,
            );
            if slices > 16
                || header.pic_parameter_set_id != self.pps.pic_parameter_set_id
                || header.redundant_pic_cnt != 0
                || header.slice_type == SliceType::B
                || (key && header.slice_type != SliceType::I)
                || first >= self.info.coded_width * self.info.coded_height / 256
                || previous.map_or(first != 0, |(last, id)| first <= last || id != picture)
                || self.decoder.decode_nal(&unit).ok()?.is_some()
            {
                return None;
            }
            previous = Some((first, picture));
        }
        // Call already delimits complete pictures. Finalize now, retaining
        // reference pictures for deltas, without waiting for the next packet.
        let frame = self.decoder.flush()?;
        let pixels = (self.info.width * self.info.height) as usize;
        (frame.width == self.info.width
            && frame.height == self.info.height
            && frame.chroma_format == ChromaFormat::Yuv420
            && frame.bit_depth == 8
            && frame.y.len() == pixels
            && frame.u.len() == pixels / 4
            && frame.v.len() == pixels / 4)
            .then_some(frame)
    }
}

#[cfg(test)]
mod tests;
