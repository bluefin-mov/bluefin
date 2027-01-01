#if (os(iOS) || os(tvOS)) && (BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS)
import AVFoundation
import SwiftUI
import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class RoomVideoConfigurationTests: XCTestCase {
    func testControlDeadlineRestartsOnInputAndWaitsForGesturesAndEditors() throws {
        let transport = try XCTUnwrap(PlayerControlIdle.deadline(activity: 0, menu: false, held: false, blocked: false))
        XCTAssertEqual(transport.seconds, 4)
        XCTAssertEqual(transport, PlayerControlIdle.deadline(activity: 0, menu: false, held: false, blocked: false))
        XCTAssertNotEqual(transport, PlayerControlIdle.deadline(activity: 1, menu: false, held: false, blocked: false))
        let menu = try XCTUnwrap(PlayerControlIdle.deadline(activity: 1, menu: true, held: false, blocked: false))
        XCTAssertEqual(menu.seconds, 12)
        for isMenu in [false, true] {
            XCTAssertNil(PlayerControlIdle.deadline(activity: 1, menu: isMenu, held: true, blocked: false))
            XCTAssertNil(PlayerControlIdle.deadline(activity: 1, menu: isMenu, held: false, blocked: true))
        }
    }

    func testAutoKeepsHDRNativeButExplicitRoomChoiceWins() {
        XCTAssertTrue(PlayerRoomMode.auto.prefersFlat(constrained: false, nativeHDR: true))
        XCTAssertFalse(PlayerRoomMode.on.prefersFlat(constrained: false, nativeHDR: true))
        XCTAssertFalse(PlayerRoomMode.auto.prefersFlat(constrained: false, nativeHDR: false))
        XCTAssertTrue(PlayerRoomMode.auto.prefersFlat(constrained: true, nativeHDR: false))
        XCTAssertTrue(PlayerRoomMode.off.prefersFlat(constrained: false, nativeHDR: false))
        XCTAssertEqual(VideoDeviceCapabilities.channelBed(32), 2)
        XCTAssertEqual(VideoDeviceCapabilities.channelBed(6), 6)
        XCTAssertEqual(VideoDeviceCapabilities.channelBed(8), 8)
    }
    func testDirectAutoCanRecoverFromSustainedUnderDelivery() {
        var policy = PlaybackWaitPolicy()
        for second in 0...6 {
            let action = policy.poll(waiting: true, at: Double(second), position: 60,
                                     buffered: 0.2, received: Int64(1_000_000 + second * 250_000),
                                     directAutoBitrate: 10_000_000)
            XCTAssertEqual(action, second < 6 ? .wait : .recover)
        }
        XCTAssertEqual(policy.deliveryRate, 2_000_000)
        for (bitrate, bytes) in [(10_000_000, 1_500_000), (nil, 250_000)] as [(Int?, Int)] {
            policy = PlaybackWaitPolicy()
            for second in 0...15 {
                XCTAssertEqual(policy.poll(waiting: true, at: Double(second), position: 60,
                    buffered: 0, received: Int64((second + 1) * bytes), directAutoBitrate: bitrate), .wait)
            }
        }
        // A seek, pause, counter discontinuity or growing buffer breaks the sample.
        policy = PlaybackWaitPolicy()
        for t in 0...20 {
            XCTAssertEqual(policy.poll(waiting: t != 10, at: Double(t), position: t < 5 ? 0 : 90,
                buffered: t == 18 ? 1 : 0, received: Int64((t % 14 + 1) * 40_000),
                directAutoBitrate: 10_000_000), .wait)
        }
    }

    func testDirectStartupWindowLeavesConversionAndRemuxBuffersIntact() {
        XCTAssertEqual(VideoNetworkPolicy.startupSeconds(playMethod: "DirectPlay", localRemux: false), 1.25)
        XCTAssertEqual(VideoNetworkPolicy.startupSeconds(playMethod: "DirectPlay", localRemux: true), 4)
        for method in [nil, "Transcode", "DirectStream"] {
            XCTAssertEqual(VideoNetworkPolicy.startupSeconds(playMethod: method, localRemux: false), 4)
        }
    }

    func testResumeNeedsOneContinuousSecondAtTheSavedPlayhead() {
        func range(_ start: Int64, _ duration: Int64) -> NSValue {
            NSValue(timeRange: CMTimeRange(start: CMTime(value: start, timescale: 1000),
                                           duration: CMTime(value: duration, timescale: 1000)))
        }
        let saved = CMTime(value: 51_250_000, timescale: 10_000_000)
        let opening = range(0, 3000)
        XCTAssertFalse(VideoNetworkPolicy.hasStartupBuffer(at: saved, in: []))
        XCTAssertFalse(VideoNetworkPolicy.hasStartupBuffer(at: saved, in: [opening, range(5126, 3000)]))
        XCTAssertFalse(VideoNetworkPolicy.hasStartupBuffer(at: saved, in: [range(5000, 1124), range(6125, 4000)]))
        XCTAssertTrue(VideoNetworkPolicy.hasStartupBuffer(at: saved, in: [opening, range(5000, 1125)]))
        XCTAssertTrue(VideoNetworkPolicy.hasStartupBuffer(at: saved, in: [range(5125, 1250)]))
        XCTAssertFalse(VideoNetworkPolicy.hasStartupBuffer(at: .invalid, in: [opening]))
    }

    func testLateResumeBufferOnlyAcceleratesAnActiveBufferingWait() {
        for reason in [AVPlayer.WaitingReason.toMinimizeStalls, .evaluatingBufferingRate] {
            XCTAssertTrue(VideoNetworkPolicy.canAccelerateResume(status: .waitingToPlayAtSpecifiedRate, reason: reason, rate: 1))
            XCTAssertFalse(VideoNetworkPolicy.canAccelerateResume(status: .waitingToPlayAtSpecifiedRate, reason: reason, rate: 0))
            XCTAssertFalse(VideoNetworkPolicy.canAccelerateResume(status: .paused, reason: reason, rate: 1))
            XCTAssertFalse(VideoNetworkPolicy.canAccelerateResume(status: .playing, reason: reason, rate: 1))
        }
        XCTAssertFalse(VideoNetworkPolicy.canAccelerateResume(status: .waitingToPlayAtSpecifiedRate, reason: .noItemToPlay, rate: 1))
        XCTAssertFalse(VideoNetworkPolicy.canAccelerateResume(status: .waitingToPlayAtSpecifiedRate, reason: nil, rate: 1))
    }

    func testNetworkRecoveryDoesNotOverrideQualityOrTrustLoopbackThroughput() {
        for mode in [VideoQualityPreference.original, .balanced, .dataSaver] {
            XCTAssertNil(VideoNetworkPolicy.recoveryLimit(quality: mode, source: 12_000_000, throughput: 500_000))
        }
        XCTAssertEqual(VideoNetworkPolicy.recoveryLimit(quality: .automatic, source: 30_000_000, throughput: 4_000_000), 3_000_000)
        XCTAssertEqual(VideoNetworkPolicy.recoveryLimit(quality: .automatic, source: 30_000_000, throughput: 1e12), 20_000_000)
        XCTAssertEqual(VideoNetworkPolicy.recoveryLimit(quality: .automatic, source: nil, throughput: .nan), 8_000_000)
        XCTAssertEqual(VideoNetworkPolicy.forwardSeconds(bitrate: 12_000_000, lowMemory: false), 30)
        XCTAssertEqual(VideoNetworkPolicy.forwardSeconds(bitrate: 100_000_000, lowMemory: true), 5)
    }
    @MainActor func testPlaybackGlassContrastOverBlackAndWhiteVideo() async throws {
        // Sample the same layers used by the transport, including the actual
        // foreground and focus fill. Keep the sample away from rounded edges.
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let original = scene.windows.first(where: \.isKeyWindow)
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true; original?.makeKey() }
        let space = try XCTUnwrap(CGColorSpace(name: CGColorSpace.sRGB))
        for reduced in [false, true] {
            var panels = [[Double]]()
            for white in [false, true] {
                let sample = ZStack {
                    (white ? Color.white : Color.black).ignoresSafeArea()
                    Rectangle().frame(width: 24, height: 24)
                        .frame(width: 160, height: 64)
                        .playerFocus(true, quiet: true)
                        .padding(20).modifier(BluefinPlayerGlass(cornerRadius: 36, opaque: reduced))
                }
                .environment(\.colorScheme, .dark)
                .ignoresSafeArea()
                let host = UIHostingController(rootView: sample)
                window.rootViewController = host
                window.makeKeyAndVisible()
                host.view.layoutIfNeeded()
                try await Task.sleep(nanoseconds: 120_000_000)
                let format = UIGraphicsImageRendererFormat()
                format.scale = 1
                let size = host.view.bounds.size
                let renderer = UIGraphicsImageRenderer(size: CGSize(width: 200, height: 104), format: format)
                let frame = renderer.image { _ in
                    host.view.drawHierarchy(in: CGRect(x: 100 - size.width / 2, y: 52 - size.height / 2,
                                                       width: size.width, height: size.height), afterScreenUpdates: true)
                }
                let image = try XCTUnwrap(frame.cgImage)
                func pixel(_ x: Int) throws -> [Double] {
                    let ctx = try XCTUnwrap(CGContext(data: nil, width: 1, height: 1, bitsPerComponent: 8,
                                                      bytesPerRow: 4, space: space,
                                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
                    ctx.draw(image, in: CGRect(x: -CGFloat(x), y: -52, width: 200, height: 104))
                    let bytes = try XCTUnwrap(ctx.data).assumingMemoryBound(to: UInt8.self)
                    return (0..<3).map { Double(bytes[$0]) / 255 }
                }
                func luminance(_ rgb: [Double]) -> Double {
                    let values = rgb.map { $0 <= 0.04045 ? $0 / 12.92 : pow(($0 + 0.055) / 1.055, 2.4) }
                    return 0.2126 * values[0] + 0.7152 * values[1] + 0.0722 * values[2]
                }
                let icon = try pixel(100), focus = try pixel(62), panel = try pixel(10)
                let ratio = (luminance(icon) + 0.05) / (luminance(focus) + 0.05)
                panels.append(panel)
                print("Glass white=\(white) reduced=\(reduced) contrast=\(ratio) panel=\(panel.map { Int(($0 * 255).rounded()) }) fill=\(focus.map { Int(($0 * 255).rounded()) })")
                XCTAssertGreaterThanOrEqual(ratio, 4.5)
                XCTAssertGreaterThan(luminance(focus), luminance(panel))
                XCTAssertLessThan(focus[2] - focus[0], 0.19, "Avoid a saturated blue focus fill")
                XCTAssertGreaterThan(focus[2] - focus[0], 0.05)
            }
            let transmission = zip(panels[1], panels[0]).map { $0 - $1 }.reduce(0, +) / 3
            if reduced {
                XCTAssertLessThan(transmission, 0.03)
            } else {
                XCTAssertGreaterThan(transmission, 0.20, "The picture should be visible through the glass")
            }
        }
    }

    func testOpeningAndRecenteringUseTheSameSeatInEveryRoom() {
        for kind in 0...10 {
            var settings = RoomSettings(kind: kind)
            XCTAssertEqual(settings.camera, RoomCamera())
            XCTAssertEqual(settings.camera.zoom, 1)
            XCTAssertFalse(settings.fill)
            settings.camera.magnify(3.45)
            settings.camera.pitch = 0.04
            settings.camera.yaw = -0.03
            settings.fit = 1
            settings.centerCamera()
            XCTAssertEqual(settings.camera, RoomCamera())
            XCTAssertEqual(settings.fit, 1)
        }
    }

    @MainActor func testPlayerRoomModesUseExistingPreferencesAndPreserveOtherSettings() async throws {
        let name = "RoomModeTests-" + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        #if os(tvOS)
        defaults.set(Data(#"{"gpui_glass":true,"sources":{"sample":false}}"#.utf8), forKey: PlayerRoomMode.preferenceKey)
        #endif
        XCTAssertEqual(PlayerRoomMode.current(in: defaults), .auto)
        for mode in PlayerRoomMode.allCases {
            XCTAssertTrue(mode.save(in: defaults))
            XCTAssertEqual(PlayerRoomMode.current(in: defaults), mode)
            XCTAssertEqual(RoomPolicy.useRooms(in: defaults, constrained: false), mode != .off)
            XCTAssertEqual(RoomPolicy.useRooms(in: defaults, constrained: true), mode == .on)
        }
        #if os(tvOS)
        let data = try XCTUnwrap(defaults.data(forKey: PlayerRoomMode.preferenceKey))
        let settings = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        XCTAssertEqual(settings["gpui_glass"] as? Bool, true)
        XCTAssertEqual((settings["sources"] as? [String: Bool])?["sample"], false)
        #endif
    }

    func testOnlyDenAndPenthouseOfferPictureFitOnTheRemote() {
        for kind in 0...10 {
            let settings = RoomSettings(kind: kind)
            XCTAssertEqual(settings.hasPictureFit, kind == 0 || kind == 10)
            XCTAssertEqual(settings.fit, 0)
        }
    }
    func testFrameScheduleDoesNotThrottleNormalDisplayTicks() {
        var schedule = RoomFrameSchedule()
        for tick in 1...120 {
            XCTAssertTrue(schedule.begin(Double(tick) / 60))
            XCTAssertNil(schedule.finish())
        }
    }

    func testFrameScheduleImmediatelyRetriesOnlyTheLatestMissedDisplayTick() throws {
        var schedule = RoomFrameSchedule()
        XCTAssertTrue(schedule.begin(1))
        for tick in 1...120 {
            XCTAssertFalse(schedule.begin(1 + Double(tick) / 60))
        }
        let next = try XCTUnwrap(schedule.finish())
        XCTAssertEqual(next, 3)
        XCTAssertTrue(schedule.begin(next))
        XCTAssertNil(schedule.finish(), "A paused frame must not leave a backlog of obsolete draws")
        XCTAssertTrue(schedule.begin(4))
        XCTAssertFalse(schedule.begin(4.017))
        XCTAssertEqual(schedule.finish(), 4.017)
    }

    func testRoomExtendedOutputUsesLinearHalfFloatWithMatchingDrawable() {
        XCTAssertFalse(RoomVideoConfiguration.supportsExtendedVideo(nativeHDR: false, lowPower: false))
        XCTAssertFalse(RoomVideoConfiguration.supportsExtendedVideo(nativeHDR: true, lowPower: true))
        let settings = RoomVideoConfiguration.extendedOutputSettings
        XCTAssertEqual(settings[kCVPixelBufferPixelFormatTypeKey as String] as? UInt32, kCVPixelFormatType_64RGBAHalf)
        let color = settings[AVVideoColorPropertiesKey] as? [String: String]
        XCTAssertEqual(color?[AVVideoTransferFunctionKey], AVVideoTransferFunction_Linear)
        XCTAssertEqual(color?[AVVideoColorPrimariesKey], AVVideoColorPrimaries_ITU_R_709_2)
        XCTAssertNil(settings[kCVPixelBufferWidthKey as String])
        XCTAssertNil(settings[kCVPixelBufferHeightKey as String])
        if #available(iOS 26.0, tvOS 26.0, *) {
            XCTAssertTrue(RoomVideoConfiguration.supportsExtendedVideo(nativeHDR: true, lowPower: false))
            let layer = CAMetalLayer()
            RoomVideoConfiguration.configure(layer, extended: true)
            XCTAssertEqual(layer.pixelFormat, .rgba16Float)
            XCTAssertEqual(layer.colorspace?.name, CGColorSpace.extendedLinearSRGB)
            XCTAssertEqual(layer.preferredDynamicRange, .high)
            XCTAssertGreaterThan(layer.contentsHeadroom, 1)
        }
    }

    func testRoomOutputRequestsHardwareCompatibleSDRConversionAtSourceResolution() {
        let attributes = RoomVideoConfiguration.pixelBufferAttributes
        XCTAssertEqual(attributes[kCVPixelBufferPixelFormatTypeKey as String] as? UInt32, kCVPixelFormatType_32BGRA)
        XCTAssertEqual(attributes[kCVPixelBufferMetalCompatibilityKey as String] as? Bool, true)
        XCTAssertNotNil(attributes[kCVPixelBufferIOSurfacePropertiesKey as String])
        XCTAssertEqual(attributes[kCVImageBufferColorPrimariesKey as String] as? String, kCVImageBufferColorPrimaries_ITU_R_709_2 as String)
        XCTAssertEqual(attributes[kCVImageBufferTransferFunctionKey as String] as? String, kCVImageBufferTransferFunction_ITU_R_709_2 as String)
        XCTAssertEqual(attributes[kCVImageBufferYCbCrMatrixKey as String] as? String, kCVImageBufferYCbCrMatrix_ITU_R_709_2 as String)
        // Decoder pictures retain source dimensions; the view's raster budget
        // must never resize or constrain the decoded movie texture itself.
        XCTAssertNil(attributes[kCVPixelBufferWidthKey as String])
        XCTAssertNil(attributes[kCVPixelBufferHeightKey as String])
    }
}
#endif
