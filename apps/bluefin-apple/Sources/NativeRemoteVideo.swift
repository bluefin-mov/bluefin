#if BLUEFIN_NATIVE_REMOTE
import Foundation
import CoreMedia
import CoreVideo
import VideoToolbox
import Metal
import CoreImage
#if os(macOS) || targetEnvironment(macCatalyst)
import ScreenCaptureKit
#endif

struct NativeRemoteRights: OptionSet, Sendable {
    let rawValue: UInt8
    static let control = Self(rawValue: 1)
    static let sound = Self(rawValue: 2)
}

#if BLUEFIN_NATIVE_PERSONAL_REMOTE
// Only the native Rust custody adapter supplies this handle after protected
// key access, verified membership and exact foreground review. It contains no
// serializable credential and must never be passed through web content.
final class NativePersonalRemoteApproval: @unchecked Sendable {
    let handle: OpaquePointer
    init(adopting handle: OpaquePointer) { self.handle = handle }
    deinit { bf_native_personal_free(handle) }
}
#endif

// Each call owns one Rust connection. A caller must keep this value alive on
// both serial queues. Stop immediately on authorization or display withdrawal.
final class NativeRemoteVideo: @unchecked Sendable {
    let handle = bf_native_call()!
    let bound: @Sendable (Data) -> Void
    let ready: @Sendable (Int32, UInt64) -> Void
    let present: (@Sendable (CVPixelBuffer, Int64) -> Bool)?
    let offered: NativeRemoteRights
    private let receive: (@Sendable (Int64, Data) -> Bool)?
    var permissions: NativeRemoteRights { NativeRemoteRights(rawValue: bf_native_permissions(handle)) }
    private let decoder = NativeRemoteDecoder()
    init(offered: NativeRemoteRights = [], receive: (@Sendable (Int64, Data) -> Bool)? = nil,
         bound: @escaping @Sendable (Data) -> Void = { _ in },
         ready: @escaping @Sendable (Int32, UInt64) -> Void,
         present: (@Sendable (CVPixelBuffer, Int64) -> Bool)? = nil) {
        self.offered = offered
        self.receive = receive
        self.bound = bound
        self.ready = ready
        self.present = present
    }
    // A saved share has a different key on every ordered device pair.
    // Never pass the personal proof root to persistent storage.
    static func savedKey(seed: Data, root: Data, route: Data, hosting: Bool) -> Data? {
        guard seed.count == 32, root.count == 32 else { return nil }
        var result = Data(count: 32)
        let ok = seed.withUnsafeBytes { device in
            root.withUnsafeBytes { proof in
                route.withUnsafeBytes { peer in
                    result.withUnsafeMutableBytes { output in
                        bf_native_saved_key(device.bindMemory(to: UInt8.self).baseAddress,
                            proof.bindMemory(to: UInt8.self).baseAddress,
                            peer.bindMemory(to: UInt8.self).baseAddress, route.count, hosting,
                            output.bindMemory(to: UInt8.self).baseAddress)
                    }
                }
            }
        }
        return ok ? result : nil
    }

    deinit { bf_native_free(handle) }
    #if BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
    private let personalLock = NSLock()
    private weak var personalLease: PersonalRemoteLease?
    private var retired = false
    private var hostRelays: Data?

    func attachPersonal(_ lease: PersonalRemoteLease, hostRelays: Data?) -> Bool {
        personalLock.lock()
        defer { personalLock.unlock() }
        guard !retired, personalLease == nil else { return false }
        personalLease = lease
        self.hostRelays = hostRelays
        return true
    }

    private func personalVideoBound() {
        personalLock.lock()
        defer { personalLock.unlock() }
        if !retired, let hostRelays {
            personalLease?.didBind(video: self, relays: hostRelays)
            self.hostRelays = nil
        }
    }

    func detachPersonal() {
        personalLock.lock()
        personalLease = nil
        hostRelays = nil
        retired = true
        personalLock.unlock()
    }
    #endif

    func stop() {
        #if BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
        personalLock.lock()
        let active = personalLease
        retired = true
        personalLock.unlock()
        active?.retire()
        #endif
        bf_native_stop(handle)
    }

    func input(_ bytes: [UInt8]) -> Bool {
        bytes.withUnsafeBufferPointer { bf_native_input(handle, $0.baseAddress, $0.count) }
    }

    func audio(_ pts: Int64, _ bytes: Data) -> Bool {
        bytes.withUnsafeBytes { bf_native_audio(handle, pts, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
    }

    // Blocking. Only use on a dedicated worker, never the main thread.
    func run(seed: Data, proofKey: Data, route: Data, approvedRelays: Data, fps: UInt32, browser: Bool = false) -> Bool {
        guard seed.count == 32, proofKey.count == 32 else { return false }
        return runCallbacks(fps: fps) { context, bound, ready, render, service in
            seed.withUnsafeBytes { a in proofKey.withUnsafeBytes { b in
                route.withUnsafeBytes { r in approvedRelays.withUnsafeBytes { l in
                    bf_native_run_authorized(handle, a.bindMemory(to: UInt8.self).baseAddress,
                        b.bindMemory(to: UInt8.self).baseAddress,
                        r.bindMemory(to: UInt8.self).baseAddress, r.count,
                        l.bindMemory(to: UInt8.self).baseAddress, l.count, fps,
                        context, bound, ready, render, offered.rawValue, service, browser)
                }}
            }}
        }
    }

    #if BLUEFIN_NATIVE_PERSONAL_REMOTE
    // Uses the same hardware decoder, presentation, sound and input callbacks
    // as existing Remote. No provider login, proof-root cache or JS authority.
    // Rust consumes the approval and refuses peer, role or rights substitution.
    func runPersonal(approval: NativePersonalRemoteApproval, route: Data, approvedRelays: Data, fps: UInt32) -> Bool {
        withExtendedLifetime(approval) {
            runCallbacks(fps: fps) { context, bound, ready, render, service in
                route.withUnsafeBytes { r in approvedRelays.withUnsafeBytes { l in
                    bf_native_run_personal(handle, approval.handle,
                        r.bindMemory(to: UInt8.self).baseAddress, r.count,
                        l.bindMemory(to: UInt8.self).baseAddress, l.count, fps,
                        context, bound, ready, render, offered.rawValue, service)
                }}
            }
        }
    }
    #endif

    private func runCallbacks(fps: UInt32,
        invoke: (UnsafeMutableRawPointer, BFRoute, BFReady, BFRender?, BFService?) -> Bool) -> Bool {
        guard (fps == 0) == (present != nil) else { return false }
        let render: BFRender = { ctx, pts, sps, ns, pps, np, packet, count in
            guard let ctx, let packet else { return false }
            let link = Unmanaged<NativeRemoteVideo>.fromOpaque(ctx).takeUnretainedValue()
            guard let present = link.present else { return false }
            return autoreleasepool {
                link.decoder.receive(pts, sps, ns, pps, np, packet, count, present)
            }
        }
        let service: BFService = { ctx, pts, data, count in
            guard let ctx, let data else { return false }
            let link = Unmanaged<NativeRemoteVideo>.fromOpaque(ctx).takeUnretainedValue()
            return link.receive?(pts, Data(bytes: data, count: count)) ?? false
        }
        let bound: BFRoute = { ctx, data, count in
            guard let ctx, let data else { return }
            let video = Unmanaged<NativeRemoteVideo>.fromOpaque(ctx).takeUnretainedValue()
            #if BLUEFIN_NATIVE_PERSONAL_REMOTE && os(iOS)
            video.personalVideoBound()
            #endif
            video.bound(Data(bytes: data, count: count))
        }
        let ready: BFReady = { ctx, relay, micros in
            guard let ctx else { return }
            Unmanaged<NativeRemoteVideo>.fromOpaque(ctx).takeUnretainedValue().ready(relay, micros)
        }
        return withExtendedLifetime(self) {
            invoke(Unmanaged.passUnretained(self).toOpaque(), bound, ready,
                   present == nil ? nil : render, receive == nil ? nil : service)
        }
    }

}

private final class NativeRemoteDecoder {
    private var decoder: VTDecompressionSession?
    private var format: CMVideoFormatDescription?
    deinit { if let decoder { VTDecompressionSessionInvalidate(decoder) } }

    private func configure(_ sps: UnsafePointer<UInt8>, _ ns: Int, _ pps: UnsafePointer<UInt8>, _ np: Int) -> Bool {
        var desc: CMFormatDescription?
        guard CMVideoFormatDescriptionCreateFromH264ParameterSets(allocator: kCFAllocatorDefault,
            parameterSetCount: 2, parameterSetPointers: [sps, pps], parameterSetSizes: [ns, np],
            nalUnitHeaderLength: 4, formatDescriptionOut: &desc) == noErr, let desc else { return false }
        let dim = CMVideoFormatDescriptionGetDimensions(desc)
        guard dim.width > 0, dim.height > 0, dim.width <= 4096, dim.height <= 4096,
              dim.width * dim.height <= 4096 * 2304 else { return false }
        if let format, let decoder, CMFormatDescriptionEqual(format, otherFormatDescription: desc),
           VTDecompressionSessionCanAcceptFormatDescription(decoder, formatDescription: desc) { return true }
        let specs = [kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder: true] as CFDictionary
        let attributes = [kCVPixelBufferMetalCompatibilityKey: true,
                          kCVPixelBufferIOSurfacePropertiesKey: [:] as NSDictionary] as CFDictionary
        var next: VTDecompressionSession?
        guard VTDecompressionSessionCreate(allocator: kCFAllocatorDefault, formatDescription: desc,
            decoderSpecification: specs, imageBufferAttributes: attributes,
            outputCallback: nil, decompressionSessionOut: &next) == noErr, let next else {return false}
        if let decoder { VTDecompressionSessionInvalidate(decoder) }
        decoder = next
        format = desc
        VTSessionSetProperty(next, key: kVTDecompressionPropertyKey_RealTime, value: kCFBooleanTrue)
        return true
    }

    func receive(_ pts: Int64, _ sps: UnsafePointer<UInt8>?, _ ns: Int, _ pps: UnsafePointer<UInt8>?, _ np: Int,
                 _ packet: UnsafePointer<UInt8>, _ count: Int, _ present: @escaping @Sendable (CVPixelBuffer, Int64) -> Bool) -> Bool {
        if ns != 0 || np != 0 {
            guard let sps, let pps, configure(sps,ns,pps,np) else { return false }
        }
        guard let decoder, let format, count > 0 else { return false }
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator: kCFAllocatorDefault, memoryBlock: nil,
            blockLength: count, blockAllocator: kCFAllocatorDefault, customBlockSource: nil,
            offsetToData: 0, dataLength: count, flags: 0, blockBufferOut: &block) == noErr, let block,
            CMBlockBufferReplaceDataBytes(with: packet, blockBuffer: block, offsetIntoDestination: 0,
                                          dataLength: count) == noErr else {return false}
        var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: CMTime(value: pts, timescale: 1_000_000),
                                        decodeTimeStamp: .invalid)
        var sample: CMSampleBuffer?
        guard CMSampleBufferCreateReady(allocator: kCFAllocatorDefault, dataBuffer: block, formatDescription: format,
            sampleCount: 1, sampleTimingEntryCount: 1, sampleTimingArray: &timing, sampleSizeEntryCount: 1,
            sampleSizeArray: [count], sampleBufferOut: &sample) == noErr, let sample else { return false }
        // No temporal processing or frame reordering. Backpressure includes decode.
        let result = DecodeResult()
        let rc = VTDecompressionSessionDecodeFrame(decoder, sampleBuffer: sample, flags: [],
            infoFlagsOut: nil) { status, _, pixel, _, _ in
                guard status == noErr, let pixel else {return}
                result.set(present(pixel,pts))
            }
        return rc == noErr && VTDecompressionSessionWaitForAsynchronousFrames(decoder) == noErr && result.value
    }
    private final class DecodeResult: @unchecked Sendable {
        private let lock = NSLock()
        private var ok = false
        func set(_ value: Bool) { lock.withLock {ok = value} }
        var value: Bool {lock.withLock {ok}}
    }
}

#if os(macOS) || targetEnvironment(macCatalyst)
/// The UI supplies only the filter returned by the system picker. No
/// automatic source enumeration. Sound requires simultaneous consent.
@available(macOS 14.0, *)
final class NativeRemoteCapture: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    private let queue = DispatchQueue(label: "mov.bluefin.remote.capture", qos: .userInteractive)
    private let soundQueue = DispatchQueue(label: "mov.bluefin.remote.system-sound", qos: .userInteractive)
    private let call: NativeRemoteVideo
    private let fps: UInt32
    private var encoder: OpaquePointer?
    private var count: UInt64 = 0
    private var complete: UInt64 = 0
    private var skipped: UInt64 = 0
    private var flushScheduled = false
    private var callbacks: UInt64 = 0, idle: UInt64 = 0, blank: UInt64 = 0
    private var sourceGaps: UInt64 = 0, callbackGaps: UInt64 = 0
    private var lastSource: Int64?, lastCallback: UInt64?
    private var encodeUs: UInt64 = 0, encodeMaxUs: UInt64 = 0

    // Fixed-size counters distinguish source cadence from callback scheduling.
    // Read on the producer queue so a diagnostic snapshot owns no sample buffers.
    @MainActor func cadence() -> (callbacks: UInt64, idle: UInt64, blank: UInt64,
        sourceGaps: UInt64, callbackGaps: UInt64, encodeUs: UInt64, encodeMaxUs: UInt64) {
        queue.sync { (callbacks, idle, blank, sourceGaps, callbackGaps, encodeUs, encodeMaxUs) }
    }

    @MainActor func totals() -> (complete: UInt64, submitted: UInt64, skipped: UInt64) {
        queue.sync { (complete, count, skipped) }
    }
    private var stream: SCStream?

    init(call: NativeRemoteVideo, fps: UInt32) { self.call = call; self.fps = fps }
    deinit { if let encoder {bf_native_encoder_free(encoder)} }
    @MainActor func start(selection: SCContentFilter, width: Int, height: Int, showCursor: Bool = true, nativeRefresh: Bool = false) async throws {
        guard stream == nil, fps > 0, fps <= Int32.max, width > 0, height > 0, width <= 4096,
              height <= 4096, width * height <= 4096 * 2304, width.isMultiple(of: 2), height.isMultiple(of: 2)
        else { throw CocoaError(.featureUnsupported) }
        let config = SCStreamConfiguration()
        config.width = width
        config.height = height
        config.pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        config.minimumFrameInterval = nativeRefresh ? .zero : CMTime(value: 1, timescale: Int32(fps))
        config.queueDepth = 3
        let sound = call.permissions.contains(.sound)
        config.capturesAudio = sound
        if sound {
            config.sampleRate = 48_000
            config.channelCount = 2
            config.excludesCurrentProcessAudio = true
        }
        config.showsCursor = showCursor
        let capture = SCStream(filter: selection, configuration: config, delegate: self)
        try capture.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        if sound { try capture.addStreamOutput(self, type: .audio, sampleHandlerQueue: soundQueue) }
        stream = capture
        do {try await capture.startCapture()} catch { await stop(); throw error }
    }
    @MainActor func stop() async {
        call.stop()
        let current = stream
        stream = nil
        try? await current?.stopCapture()
        try? current?.removeStreamOutput(self, type: .screen)
        try? current?.removeStreamOutput(self, type: .audio)
        soundQueue.sync {}
        queue.sync { if let encoder {bf_native_encoder_free(encoder); self.encoder = nil} }
    }
    func stream(_ stream: SCStream, didStopWithError error: Error) { call.stop() }
    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        if type == .audio {
            guard call.permissions.contains(.sound) else { return }
            if sample.isValid && sample.numSamples > 0 && !NativeRemoteAudio.capture(sample, emit: call.audio) {
                call.stop()
            }
            return
        }
        guard type == .screen, sample.isValid,
            let metadata = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false)
                as? [[SCStreamFrameInfo: Any]],
            let status = metadata.first?[.status] as? Int else {return}
        callbacks += 1
        if status == SCFrameStatus.idle.rawValue {idle += 1}
        if status == SCFrameStatus.blank.rawValue {blank += 1}
        let arrived = DispatchTime.now().uptimeNanoseconds
        if let prior = lastCallback, arrived > prior, arrived - prior > 1_500_000_000 / UInt64(fps) {
            callbackGaps += 1
        }
        lastCallback = arrived
        if status == SCFrameStatus.stopped.rawValue { call.stop();return }
        guard status == SCFrameStatus.complete.rawValue,
            let pixel = sample.imageBuffer, sample.presentationTimeStamp.isNumeric else {return}
        complete += 1
        let pts = sample.presentationTimeStamp.convertScale(1_000_000, method: .default).value
        if let prior = lastSource, pts > prior, pts - prior > 1_500_000 / Int64(fps) {sourceGaps += 1}
        lastSource = pts
        let begin = DispatchTime.now().uptimeNanoseconds
        if encode(pixel, pts: pts) == 1 { scheduleIdleFlush() }
        let cost = (DispatchTime.now().uptimeNanoseconds - begin) / 1000
        encodeUs += cost
        encodeMaxUs = max(encodeMaxUs, cost)
    }

    // A fallback encoder may buffer its last sample until another arrives.
    // At most one timer is outstanding, even if the hardware window stalls.
    private func scheduleIdleFlush() {
        guard !flushScheduled else { return }
        flushScheduled = true
        let submitted = count
        queue.asyncAfter(deadline: .now() + .milliseconds(50)) { [weak self] in
            guard let self else { return }
            self.flushScheduled = false
            guard self.encoder != nil else { return }
            if self.count == submitted { _ = self.drain() }
            else { self.scheduleIdleFlush() }
        }
    }

    // On the same serial producer as encode. Stop revokes without flushing.
    var discarded: UInt64 { encoder.map { bf_native_discarded($0) } ?? 0 }
    func drain() -> Bool {
        guard let encoder else { return false }
        return bf_native_drain(encoder)
    }

    // Only the serial SCStream callback or the isolated generated-frame harness calls this.
    func encode(_ pixel: CVPixelBuffer, pts: Int64) -> Int32 {
        if encoder == nil {
            let w = UInt32(CVPixelBufferGetWidth(pixel)), h = UInt32(CVPixelBufferGetHeight(pixel))
            encoder = bf_native_stream_encoder(call.handle, w, h, fps, w >= 3840 ? 32_000_000 : 12_000_000)
        }
        guard let encoder else {call.stop();return -1}
        let submitted = withExtendedLifetime(pixel) {
            bf_native_submit(encoder, Unmanaged.passUnretained(pixel).toOpaque(), pts,
                             count.isMultiple(of: UInt64(fps) * 2))
        }
        if submitted == 1 {count += 1}
        if submitted == 0 {skipped += 1}
        return submitted
    }
}
#endif
#endif
