//! Minimal ABI surface from the macOS SDK. CF objects are opaque references.
#![allow(non_upper_case_globals)]
use std::ffi::c_void;

pub type Obj = *mut c_void;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Time {
    pub value: i64,
    pub timescale: i32,
    pub flags: u32,
    pub epoch: i64,
}

pub const NV12: u32 = u32::from_be_bytes(*b"420v");

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub static kCFBooleanTrue: Obj;
    // The callbacks are exported structs. Only their addresses are passed to CF.
    pub static kCFTypeDictionaryKeyCallBacks: c_void;
    pub static kCFTypeDictionaryValueCallBacks: c_void;
    pub static kCFBooleanFalse: Obj;
    pub fn CFDictionaryCreate(
        allocator: Obj,
        keys: *const Obj,
        values: *const Obj,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> Obj;
    pub fn CFNumberCreate(allocator: Obj, kind: isize, value: *const i32) -> Obj;
    pub fn CFRelease(value: Obj);
    pub fn CFArrayGetCount(array: Obj) -> isize;
    pub fn CFArrayGetValueAtIndex(array: Obj, index: isize) -> Obj;
    pub fn CFDictionaryGetValue(dict: Obj, key: Obj) -> Obj;
    pub fn CFEqual(a: Obj, b: Obj) -> u8;
    pub fn CFStringGetCString(string: Obj, dest: *mut u8, size: isize, encoding: u32) -> u8;
}

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    pub static kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder: Obj;
    pub static kVTVideoEncoderSpecification_EnableLowLatencyRateControl: Obj;
    pub static kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality: Obj;
    pub static kVTCompressionPropertyKey_EncoderID: Obj;
    pub static kVTVideoEncoderList_EncoderID: Obj;
    pub static kVTVideoEncoderList_IsHardwareAccelerated: Obj;
    pub fn VTCopyVideoEncoderList(options: Obj, encoders: *mut Obj) -> i32;
    pub static kVTCompressionPropertyKey_RealTime: Obj;
    pub static kVTCompressionPropertyKey_AllowFrameReordering: Obj;
    pub static kVTCompressionPropertyKey_ExpectedFrameRate: Obj;
    pub static kVTCompressionPropertyKey_AverageBitRate: Obj;
    pub static kVTEncodeFrameOptionKey_ForceKeyFrame: Obj;

    pub fn VTCompressionSessionCreate(
        allocator: Obj,
        width: i32,
        height: i32,
        codec: u32,
        spec: Obj,
        attributes: Obj,
        data_allocator: Obj,
        callback: unsafe extern "C" fn(Obj, Obj, i32, u32, Obj),
        context: Obj,
        session: *mut Obj,
    ) -> i32;
    pub fn VTCompressionSessionInvalidate(session: Obj);
    pub fn VTCompressionSessionPrepareToEncodeFrames(session: Obj) -> i32;
    pub fn VTSessionSetProperty(session: Obj, key: Obj, value: Obj) -> i32;
    pub fn VTSessionCopyProperty(session: Obj, key: Obj, allocator: Obj, result: *mut Obj) -> i32;
    pub fn VTCompressionSessionEncodeFrame(
        session: Obj,
        buffer: Obj,
        pts: Time,
        duration: Time,
        properties: Obj,
        frame_context: Obj,
        flags: *mut u32,
    ) -> i32;
    pub fn VTCompressionSessionCompleteFrames(session: Obj, until: Time) -> i32;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    pub static kCMTimeInvalid: Time;
    pub fn CMSampleBufferGetPresentationTimeStamp(sample: Obj) -> Time;
    pub fn CMSampleBufferGetDataBuffer(sample: Obj) -> Obj;
    pub fn CMSampleBufferGetFormatDescription(sample: Obj) -> Obj;
    pub fn CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
        format: Obj,
        index: usize,
        bytes: *mut *const u8,
        size: *mut usize,
        count: *mut usize,
        length_size: *mut i32,
    ) -> i32;
    pub fn CMBlockBufferGetDataPointer(
        buffer: Obj,
        offset: usize,
        contiguous: *mut usize,
        total: *mut usize,
        data: *mut *mut u8,
    ) -> i32;
    pub fn CMBlockBufferCopyDataBytes(
        buffer: Obj,
        offset: usize,
        length: usize,
        data: *mut u8,
    ) -> i32;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    pub fn CVPixelBufferGetWidth(buffer: Obj) -> usize;
    pub fn CVPixelBufferGetHeight(buffer: Obj) -> usize;
    pub fn CVPixelBufferGetPixelFormatType(buffer: Obj) -> u32;
}
