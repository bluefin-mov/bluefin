#if (os(iOS) || os(tvOS)) && (BLUEFIN_GPUI_FIRST || BLUEFIN_GPUI_TV || BLUEFIN_ROOMS)
import AVFoundation
import XCTest
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class RoomVideoConfigurationTests: XCTestCase {
    #if os(tvOS)
    func testWatchingDenKeepsAWideViewForExploration() {
        var settings = RoomSettings.watching(kind: 0)
        XCTAssertGreaterThan(settings.camera.zoom, 3)
        XCTAssertGreaterThan(settings.camera.pitch, 0)
        XCTAssertLessThan(settings.camera.yaw, 0)
        settings.walking = true
        settings.centerCamera()
        XCTAssertEqual(settings.camera, RoomCamera())
        XCTAssertEqual(RoomSettings.watching(kind: 10).camera, RoomCamera())
    }
    #endif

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
