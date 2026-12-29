mod ffi;
#[cfg(any(test, feature = "bench"))]
pub mod synthetic;

use super::{AccessUnit, Error, avc};
use ffi::*;
use std::{
    ffi::c_void,
    ptr::null_mut,
    slice,
    sync::{Arc, Mutex},
};

type Output = Mutex<Option<Result<AccessUnit, Error>>>;

fn check(operation: &'static str, status: i32) -> Result<(), Error> {
    if status == 0 {
        Ok(())
    } else {
        Err(Error::Platform(operation, status))
    }
}

// Owns exactly one Create/Copy reference.
struct Owned(Obj);
impl Owned {
    fn new(value: Obj) -> Result<Self, Error> {
        if value.is_null() {
            Err(Error::Configuration)
        } else {
            Ok(Self(value))
        }
    }
    fn number(value: i32) -> Result<Self, Error> {
        // kCFNumberSInt32Type
        Self::new(unsafe { CFNumberCreate(null_mut(), 3, &value) })
    }
    // Pass Core Foundation objects with the standard retain and equality callbacks.
    fn dictionary<const N: usize>(keys: [Obj; N], values: [Obj; N]) -> Result<Self, Error> {
        Self::new(unsafe {
            CFDictionaryCreate(
                null_mut(),
                if N == 0 {
                    std::ptr::null()
                } else {
                    keys.as_ptr()
                },
                if N == 0 {
                    std::ptr::null()
                } else {
                    values.as_ptr()
                },
                N as isize,
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            )
        })
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}

/// Single-worker, single-frame-in-flight H.264 session. Construct on the encode worker.
pub struct Encoder {
    session: Owned,
    encoder_id: String,
    force: Owned,
    width: usize,
    height: usize,
    previous: Option<i64>,
    output: Arc<Output>,
    failed: bool,
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // Tear down the callback before its stable callback context is released.
        unsafe { VTCompressionSessionInvalidate(self.session.0) }
    }
}

impl Encoder {
    /// Requires a hardware encoder with real-time mode.
    pub fn new(width: u32, height: u32, fps: u32, bitrate_bps: u32) -> Result<Self, Error> {
        Self::configure(width, height, fps, bitrate_bps, false)
    }

    /// Prefer Apple's low-delay rate control for interactive displays. Some
    /// devices expose only the regular hardware session for a given resolution.
    pub fn interactive(width: u32, height: u32, fps: u32, bitrate_bps: u32) -> Result<Self, Error> {
        Self::configure(width, height, fps, bitrate_bps, true)
            .or_else(|_| Self::new(width, height, fps, bitrate_bps))
    }

    fn configure(
        width: u32,
        height: u32,
        fps: u32,
        bitrate_bps: u32,
        interactive: bool,
    ) -> Result<Self, Error> {
        if [width, height, fps, bitrate_bps]
            .iter()
            .any(|&n| n == 0 || n > i32::MAX as u32)
            || !width.is_multiple_of(2)
            || !height.is_multiple_of(2)
        {
            return Err(Error::Configuration);
        }
        let output = Arc::new(Mutex::new(None));
        let mut session = null_mut();
        // SAFETY: CF dictionary entries are static, numeric values live through the
        // property calls, and the callback context stays allocated until invalidation.
        unsafe {
            let hardware = kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder;
            let spec = if interactive {
                Owned::dictionary(
                    [
                        hardware,
                        kVTVideoEncoderSpecification_EnableLowLatencyRateControl,
                    ],
                    [kCFBooleanTrue, kCFBooleanTrue],
                )?
            } else {
                Owned::dictionary([hardware], [kCFBooleanTrue])?
            };
            let force =
                Owned::dictionary([kVTEncodeFrameOptionKey_ForceKeyFrame], [kCFBooleanTrue])?;
            check(
                "create",
                VTCompressionSessionCreate(
                    null_mut(),
                    width as i32,
                    height as i32,
                    u32::from_be_bytes(*b"avc1"),
                    spec.0,
                    null_mut(),
                    null_mut(),
                    receive,
                    Arc::as_ptr(&output).cast_mut().cast(),
                    &mut session,
                ),
            )?;
            let mut encoder = Self {
                encoder_id: String::new(),
                session: Owned::new(session)?,
                force,
                width: width as usize,
                height: height as usize,
                previous: None,
                output,
                failed: false,
            };
            let rate = Owned::number(fps as i32)?;
            let bitrate = Owned::number(bitrate_bps as i32)?;
            for (name, key, value) in [
                (
                    "real time",
                    kVTCompressionPropertyKey_RealTime,
                    kCFBooleanTrue,
                ),
                (
                    "no reordering",
                    kVTCompressionPropertyKey_AllowFrameReordering,
                    kCFBooleanFalse,
                ),
                ("fps", kVTCompressionPropertyKey_ExpectedFrameRate, rate.0),
                (
                    "bitrate",
                    kVTCompressionPropertyKey_AverageBitRate,
                    bitrate.0,
                ),
            ] {
                check(name, VTSessionSetProperty(session, key, value))?;
            }
            if interactive {
                // An optional quality preference. Never relax hardware, timing or ordering.
                let _ = VTSessionSetProperty(
                    session,
                    kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality,
                    kCFBooleanTrue,
                );
            }
            check(
                "prepare",
                VTCompressionSessionPrepareToEncodeFrames(session),
            )?;
            encoder.encoder_id = verified_hardware_id(session)?;
            Ok(encoder)
        }
    }

    /// VideoToolbox encoder identifier matched to its hardware capability record.
    pub fn encoder_id(&self) -> &str {
        &self.encoder_id
    }

    /// Encode the selected source's next frame. Timestamps must increase.
    /// A platform error requires recreating the session.
    ///
    /// # Safety
    /// `pixel_buffer` must be a live CVPixelBufferRef from a complete frame.
    /// Keep it alive for this call and never mutate it while retained by VideoToolbox.
    pub unsafe fn encode(
        &mut self,
        pixel_buffer: *mut c_void,
        pts_us: i64,
        force_keyframe: bool,
    ) -> Result<AccessUnit, Error> {
        if self.failed {
            return Err(Error::Configuration);
        }
        if self.previous.is_some_and(|prev| prev >= pts_us) {
            return Err(Error::Timestamp);
        }
        // SAFETY: caller supplies a borrowed CVPixelBufferRef. No mapping or copying
        // of its planes on the CPU. CompleteFrames drains the callback before reuse.
        unsafe {
            if pixel_buffer.is_null()
                || CVPixelBufferGetWidth(pixel_buffer) != self.width
                || CVPixelBufferGetHeight(pixel_buffer) != self.height
                || CVPixelBufferGetPixelFormatType(pixel_buffer) != NV12
            {
                return Err(Error::InvalidBuffer);
            }
            let pts = Time {
                value: pts_us,
                timescale: 1_000_000,
                flags: 1,
                epoch: 0,
            };
            let force = force_keyframe || self.previous.is_none();
            self.failed = true;
            check(
                "encode",
                VTCompressionSessionEncodeFrame(
                    self.session.0,
                    pixel_buffer,
                    pts,
                    kCMTimeInvalid,
                    if force { self.force.0 } else { null_mut() },
                    null_mut(),
                    null_mut(),
                ),
            )?;
            check(
                "complete",
                VTCompressionSessionCompleteFrames(self.session.0, kCMTimeInvalid),
            )?;
            self.previous = Some(pts_us);
            let unit = self
                .output
                .lock()
                .map_err(|_| Error::InvalidSample)?
                .take()
                .ok_or(Error::Dropped)??;
            if unit.pts_us != pts_us || (force && !unit.keyframe) {
                return Err(Error::InvalidSample);
            }
            self.failed = false;
            Ok(unit)
        }
    }
}

unsafe extern "C" fn receive(context: Obj, _: Obj, status: i32, flags: u32, sample: Obj) {
    // SAFETY: the session owns a stable Output for its entire callback lifetime.
    let output = unsafe { &*context.cast::<Output>() };
    let result = std::panic::catch_unwind(|| {
        check("callback", status)?;
        if sample.is_null() || flags & 2 != 0 {
            return Err(Error::Dropped);
        }
        // SAFETY: VideoToolbox guarantees the sample is valid during this callback.
        unsafe { read_sample(sample) }
    })
    .unwrap_or(Err(Error::InvalidSample));
    if let Ok(mut slot) = output.lock() {
        *slot = Some(result);
    }
}

unsafe fn read_sample(sample: Obj) -> Result<AccessUnit, Error> {
    // All format, parameter set and block pointers are borrowed for this callback.
    unsafe {
        let pts = CMSampleBufferGetPresentationTimeStamp(sample);
        let format = CMSampleBufferGetFormatDescription(sample);
        let block = CMSampleBufferGetDataBuffer(sample);
        if format.is_null() || block.is_null() || pts.timescale <= 0 || pts.flags & 1 == 0 {
            return Err(Error::InvalidSample);
        }
        let pts_us = i64::try_from(pts.value as i128 * 1_000_000 / pts.timescale as i128)
            .map_err(|_| Error::Timestamp)?;
        let mut length_size = 0;
        let mut parameters = [&[][..]; 2];
        for (i, set) in parameters.iter_mut().enumerate() {
            let mut ptr = std::ptr::null();
            let mut size = 0;
            check(
                "parameter set",
                CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                    format,
                    i,
                    &mut ptr,
                    &mut size,
                    null_mut(),
                    &mut length_size,
                ),
            )?;
            if ptr.is_null() || size > isize::MAX as usize {
                return Err(Error::InvalidSample);
            }
            *set = slice::from_raw_parts(ptr, size);
        }
        let (mut contiguous, mut total, mut data) = (0, 0, null_mut());
        check(
            "block pointer",
            CMBlockBufferGetDataPointer(block, 0, &mut contiguous, &mut total, &mut data),
        )?;
        if data.is_null() || total > isize::MAX as usize {
            return Err(Error::InvalidSample);
        }
        let mut copy;
        let bytes = if contiguous == total {
            slice::from_raw_parts(data, total)
        } else {
            copy = vec![0; total];
            check(
                "block copy",
                CMBlockBufferCopyDataBytes(block, 0, total, copy.as_mut_ptr()),
            )?;
            &copy
        };
        avc::unpack(
            pts_us,
            bytes,
            length_size as usize,
            parameters[0],
            parameters[1],
        )
    }
}

// Some low-latency encoders do not expose UsingHardwareAcceleratedVideoEncoder.
// Independently verify the active session against VideoToolbox's encoder registry.
fn verified_hardware_id(session: Obj) -> Result<String, Error> {
    unsafe {
        let mut id = null_mut();
        check(
            "encoder ID",
            VTSessionCopyProperty(
                session,
                kVTCompressionPropertyKey_EncoderID,
                null_mut(),
                &mut id,
            ),
        )?;
        let id = Owned::new(id)?;
        let mut entries = null_mut();
        check(
            "encoder list",
            VTCopyVideoEncoderList(null_mut(), &mut entries),
        )?;
        let entries = Owned::new(entries)?;
        for i in 0..CFArrayGetCount(entries.0) {
            let entry = CFArrayGetValueAtIndex(entries.0, i);
            let candidate = CFDictionaryGetValue(entry, kVTVideoEncoderList_EncoderID);
            if !candidate.is_null()
                && CFEqual(id.0, candidate) != 0
                && CFDictionaryGetValue(entry, kVTVideoEncoderList_IsHardwareAccelerated)
                    == kCFBooleanTrue
            {
                let mut bytes = [0; 512];
                if CFStringGetCString(id.0, bytes.as_mut_ptr(), bytes.len() as isize, 0x08000100)
                    != 0
                {
                    let end = bytes
                        .iter()
                        .position(|&b| b == 0)
                        .ok_or(Error::Configuration)?;
                    return Ok(String::from_utf8_lossy(&bytes[..end]).into_owned());
                }
            }
        }
        Err(Error::HardwareUnavailable)
    }
}
