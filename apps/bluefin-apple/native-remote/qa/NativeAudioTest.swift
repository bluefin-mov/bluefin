#if BLUEFIN_NATIVE_REMOTE
import AVFoundation
import CoreMedia
import Foundation

// Synthetic planes and offline rendering only. No screen, microphone or device output.
@main struct NativeAudioTest {
    private static func sample(rate: Double = 48_000, channels: UInt32 = 2) throws -> CMSampleBuffer {
        let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: channels)!
        let source = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 962)!
        source.frameLength = 962
        for i in 0..<962 {
            source.floatChannelData![0][i] = 0.5
            if channels == 2 { source.floatChannelData![1][i] = -0.25 }
        }
        source.floatChannelData![0][0] = -2
        source.floatChannelData![0][480] = 2
        source.floatChannelData![0][960] = .nan
        source.floatChannelData![0][961] = .infinity
        let description = try CMAudioFormatDescription(audioStreamBasicDescription: format.streamDescription.pointee)
        var timing = CMSampleTimingInfo(duration: CMTime(value: 1, timescale: Int32(rate)),
            presentationTimeStamp: CMTime(value: 48_001, timescale: 48_000), decodeTimeStamp: .invalid)
        var sample: CMSampleBuffer?
        let status = CMSampleBufferCreate(allocator: kCFAllocatorDefault, dataBuffer: nil, dataReady: false,
            makeDataReadyCallback: nil, refcon: nil, formatDescription: description, sampleCount: 962,
            sampleTimingEntryCount: 1, sampleTimingArray: &timing, sampleSizeEntryCount: 1, sampleSizeArray: [4],
            sampleBufferOut: &sample)
        guard status == noErr, let sample else { throw CocoaError(.fileReadCorruptFile) }
        try sample.setDataBuffer(fromAudioBufferList: source.audioBufferList)
        precondition(CMSampleBufferSetDataReady(sample) == noErr)
        return sample
    }

    private static func capture() throws {
        var chunks: [(Int64, Data)] = []
        let input = try sample()
        precondition(NativeRemoteAudio.capture(input) { chunks.append(($0, $1)); return true })
        precondition(chunks.map { $0.0 } == [1_000_021, 1_010_021, 1_020_021])
        precondition(chunks.map { $0.1.count } == [1_920, 1_920, 8])
        precondition(chunks[0].1.prefix(8) == Data([0, 128, 0, 224, 0, 64, 0, 224]))
        precondition(chunks[1].1.prefix(4) == Data([255, 127, 0, 224]))
        precondition(chunks[2].1 == Data([0, 0, 0, 224, 0, 0, 0, 224]))
        var calls = 0
        precondition(!NativeRemoteAudio.capture(input) { _, _ in calls += 1; return false })
        precondition(calls == 1)
        for invalid in [try sample(rate: 44_100), try sample(channels: 1)] {
            precondition(!NativeRemoteAudio.capture(invalid) { _, _ in fatalError() })
        }
    }

    private static func timing() {
        var clock = NativeRemoteAudio.Timeline()
        clock.video(1_000_000, now: 0)
        precondition(clock.schedule(900_000, frames: 480, rendered: 0, now: 0) == nil)
        precondition(clock.schedule(.max, frames: 480, rendered: 0, now: 0) == nil)
        precondition(clock.schedule(1_030_000, frames: 480, rendered: 0, now: 10_000) == 960)
        precondition(clock.schedule(1_030_000, frames: 480, rendered: 0, now: 10_000) == nil)
        precondition(clock.schedule(1_040_000, frames: 480, rendered: 960, now: 30_000) == 1_440)
        precondition(clock.schedule(3_000_000, frames: 480, rendered: 96_000, now: 2_000_000) == 96_000)
        clock.video(3_200_000, now: 2_000_000)
        precondition(clock.schedule(3_010_000, frames: 480, rendered: 96_000, now: 2_000_000) == nil)
        precondition(clock.schedule(3_210_000, frames: 480, rendered: 96_000, now: 2_000_000) == 96_480)
    }

    @MainActor private static func playback() throws {
        let format = AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 2)!
        let engine = AVAudioEngine()
        try engine.enableManualRenderingMode(.offline, format: format, maximumFrameCount: 480)
        let output = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 480)!
        let audio = NativeRemoteAudio()
        var bytes = Data([0])
        for _ in 0..<480 { bytes.append(contentsOf: [0, 64, 0, 224]) }
        let packet = bytes.dropFirst() // byte alignment is not guaranteed on the wire
        precondition(!audio.play(0, packet))
        try audio.start(engine: engine)
        defer { audio.stop() }
        precondition(!audio.play(0, bytes))
        precondition(!audio.play(0, Data([0, 1, 2])))
        for i in 0..<9 { precondition(audio.play(Int64(i * 10_000), packet)) }
        for i in 0..<9 {
            let status = try engine.renderOffline(480, to: output)
            precondition(status == .success && output.frameLength == 480)
            let channels = output.floatChannelData!
            precondition(channels[0][240] == (i < 8 ? 0.5 : 0))
            precondition(channels[1][240] == (i < 8 ? -0.25 : 0))
        }
        precondition(audio.play(90_000, packet))
        let status = try engine.renderOffline(480, to: output)
        precondition(status == .success && output.floatChannelData![0][240] == 0.5)
        precondition(audio.play(100_000, packet))
        for i in 11..<75 {
            precondition(audio.play(Int64(i * 10_000), packet))
            let result = try engine.renderOffline(480, to: output)
            precondition(result == .success && output.floatChannelData![0][240] == 0.5)
        }
        audio.stop()
        precondition(!engine.isRunning && !audio.play(750_000, packet))
        do {
            try audio.start(engine: engine)
            fatalError("a retired call cannot resume")
        } catch is CancellationError {}
    }

    @MainActor static func main() throws {
        try capture()
        timing()
        try playback()
        print("Native Remote PCM conversion, timestamps, synchronization, queue bound and offline playback passed")
    }
}
#endif
