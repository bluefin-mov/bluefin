#if BLUEFIN_NATIVE_REMOTE
import Foundation
import AVFoundation
import CoreMedia

/// One viewer per call. ScreenCaptureKit conversion is independent of the viewer.
final class NativeRemoteAudio: @unchecked Sendable {
    private static let rate = 48_000
    private static let chunk = 480

    static func capture(_ sample: CMSampleBuffer, emit: (Int64, Data) -> Bool) -> Bool {
        guard sample.isValid, CMSampleBufferDataIsReady(sample),
              let description = sample.formatDescription, description.mediaType == .audio,
              let format = description.audioStreamBasicDescription,
              format.mFormatID == kAudioFormatLinearPCM, format.mSampleRate == Double(rate),
              format.mChannelsPerFrame == 2, format.mBitsPerChannel == 32, format.mBytesPerFrame == 4,
              format.mFormatFlags & kAudioFormatFlagIsFloat != 0,
              format.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0,
              format.mFormatFlags & kAudioFormatFlagIsBigEndian == 0 else { return false }
        let frames = sample.numSamples
        let time = sample.presentationTimeStamp.convertScale(1_000_000, method: .default)
        guard time.isNumeric, time.value >= 0, frames > 0, frames <= Int(UInt32.max) / 4,
              time.value <= Int64.max - Int64((frames - 1) / chunk) * 10_000 else { return false }

        // Keep the retained block and both planes alive through the last conversion.
        return (try? sample.withAudioBufferList(flags: .audioBufferListAssure16ByteAlignment) { planes, _ in
            guard planes.count == 2, planes.allSatisfy({
                $0.mNumberChannels == 1 && $0.mDataByteSize >= frames * 4
            }), let left = planes[0].mData?.assumingMemoryBound(to: Float.self),
               let right = planes[1].mData?.assumingMemoryBound(to: Float.self) else { return false }
            for offset in stride(from: 0, to: frames, by: chunk) {
                let count = min(chunk, frames - offset)
                var pcm = Data(count: count * 4)
                pcm.withUnsafeMutableBytes { (bytes: UnsafeMutableRawBufferPointer) in
                    for i in 0..<count {
                        bytes.storeBytes(of: quantize(left[offset + i]), toByteOffset: i * 4, as: Int16.self)
                        bytes.storeBytes(of: quantize(right[offset + i]), toByteOffset: i * 4 + 2, as: Int16.self)
                    }
                }
                let pts = time.value + Int64(offset) * 1_000_000 / Int64(rate)
                guard emit(pts, pcm) else { return false }
            }
            return true
        }) ?? false
    }

    private static func quantize(_ value: Float) -> Int16 {
        guard value.isFinite else { return 0 }
        return Int16(max(-32_768, min(32_767, (value * 32_768).rounded()))).littleEndian
    }

    // Compare sender PTS only with sender PTS. Advance the last displayed frame
    // by local elapsed time, then let the audio clock run alone on a static screen.
    struct Timeline {
        private var video: (pts: Int64, arrival: Int64)?
        private var lastPTS: Int64 = -1
        private var nextFrame: Int64 = 0

        mutating func video(_ pts: Int64, now: Int64) {
            if pts >= 0 { video = (pts, now) }
        }

        // After an underrun the node can already be rendering past its last
        // reported sample. Start a fresh player timeline before submitting again.
        mutating func resetIfDrained(_ rendered: Int64) -> Bool {
            guard rendered > 0, rendered >= nextFrame else { return false }
            nextFrame = 0
            return true
        }

        // Times are in microseconds except for positions on the 48 kHz player.
        mutating func schedule(_ pts: Int64, frames: Int64, rendered: Int64, now: Int64) -> Int64? {
            guard pts > lastPTS else { return nil }
            let limit: Int64 = 3_840 // 80 ms including any silence before the next packet
            let queued = max(0, nextFrame - rendered)
            var delay = queued
            if let video, now - video.arrival <= 250_000 {
                let elapsed = now - video.arrival
                let difference = pts - video.pts
                guard difference >= elapsed - 80_000, difference <= elapsed + 80_000 else { return nil }
                let lead = (difference - elapsed) * Int64(rate) / 1_000_000
                guard queued - lead <= limit else { return nil }
                delay = max(queued, lead)
            }
            guard delay + frames <= limit else { return nil }
            lastPTS = pts
            nextFrame = rendered + delay + frames
            return rendered + delay
        }
    }

    private final class Output {
        let engine: AVAudioEngine
        let player = AVAudioPlayerNode()
        let format: AVAudioFormat
        var timeline = Timeline()

        init(engine: AVAudioEngine) throws {
            guard let format = AVAudioFormat(standardFormatWithSampleRate: Double(rate), channels: 2)
            else { throw CocoaError(.featureUnsupported) }
            self.engine = engine
            self.format = format
            engine.attach(player)
            engine.connect(player, to: engine.mainMixerNode, format: format)
            engine.prepare()
            try engine.start()
        }

        func stop() {
            player.stop()
            engine.stop()
        }
    }

    private let lock = NSLock()
    private var output: Output?
    private var stopped = false
    private var now: Int64 { Int64(DispatchTime.now().uptimeNanoseconds / 1_000) }

    @MainActor func start() throws {
        try start(engine: AVAudioEngine())
    }

    // Allows qualification with an offline engine that never opens an output device.
    @MainActor func start(engine: AVAudioEngine) throws {
        guard lock.withLock({ !stopped && output == nil }) else { throw CancellationError() }
        let next = try Output(engine: engine)
        // Cancellation can race engine configuration. Never republish a retired call.
        guard lock.withLock({
            guard !stopped else { return false }
            output = next
            return true
        }) else {
            next.stop()
            throw CancellationError()
        }
    }

    func video(_ pts: Int64) {
        lock.withLock { output?.timeline.video(pts, now: now) }
    }

    func play(_ pts: Int64, _ pcm: Data) -> Bool {
        guard pts >= 0, !pcm.isEmpty, pcm.count <= Self.chunk * 4, pcm.count.isMultiple(of: 4)
        else { return false }
        return lock.withLock {
            guard let output, output.engine.isRunning else { return false }
            let player = output.player
            let frames = pcm.count / 4
            // Bound outstanding work against actual render progress. No completion
            // handler can contend for this lock while the engine is stopping.
            var rendered: Int64 = 0
            if player.isPlaying, let time = player.lastRenderTime, time.isSampleTimeValid,
               let position = player.playerTime(forNodeTime: time), position.isSampleTimeValid {
                rendered = max(0, position.sampleTime)
            }
            if output.timeline.resetIfDrained(rendered) {
                player.stop()
                rendered = 0
            }
            guard let start = output.timeline.schedule(pts, frames: Int64(frames),
                rendered: rendered, now: now) else { return true }
            guard let buffer = AVAudioPCMBuffer(pcmFormat: output.format, frameCapacity: AVAudioFrameCount(frames)),
                  let channels = buffer.floatChannelData else { return false }
            buffer.frameLength = AVAudioFrameCount(frames)
            pcm.withUnsafeBytes { (bytes: UnsafeRawBufferPointer) in
                for i in 0..<frames {
                    let left = bytes.loadUnaligned(fromByteOffset: i * 4, as: Int16.self)
                    let right = bytes.loadUnaligned(fromByteOffset: i * 4 + 2, as: Int16.self)
                    channels[0][i] = Float(Int16(littleEndian: left)) / 32_768
                    channels[1][i] = Float(Int16(littleEndian: right)) / 32_768
                }
            }
            let time = AVAudioTime(sampleTime: start, atRate: Double(Self.rate))
            player.scheduleBuffer(buffer, at: time, options: [], completionHandler: nil)
            if !player.isPlaying { player.play() }
            return true
        }
    }

    func stop() {
        let current = lock.withLock {
            stopped = true
            defer { output = nil }
            return output
        }
        current?.stop()
    }

    deinit { stop() }
}
#endif
