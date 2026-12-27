#if os(iOS) || os(tvOS)
import XCTest
import AVFoundation
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class RemoteDestinationTests: XCTestCase {
    #if os(tvOS)
    func testOpusPacketsAreBoundedAndProduceStereoPCM() throws {
        XCTAssertNil(RemoteOpus(frames: 0))
        let decoder = try XCTUnwrap(RemoteOpus(frames: 240))
        XCTAssertNil(decoder.decode(Data([2])))
        XCTAssertNil(decoder.decode(Data(repeating: 2, count: 8194)))
        let silence = Data([2, 0xec, 0xff, 0xfe])
        _ = decoder.decode(silence) // The system converter can prime on the first packet.
        let pcm = try XCTUnwrap(decoder.decode(silence))
        XCTAssertEqual(pcm.frameLength, 240)
        XCTAssertEqual(pcm.format.channelCount, 2)
    }
    #endif

    func testLateCallbackCannotOwnANewerConnection() {
        var owner = RemoteSessionOwnership()
        let first = owner.begin()
        XCTAssertTrue(owner.owns(first))
        owner.stop()
        XCTAssertFalse(owner.owns(first))
        let second = owner.begin()
        XCTAssertFalse(owner.owns(first))
        XCTAssertTrue(owner.owns(second))
        owner.stop()
        XCTAssertFalse(owner.owns(second))
    }

    func testTrustedEndpointShape() throws {
        let origin = "https://desk.example.org:8443"
        let stream = "/stream.html?hostId=0&appId=4294967295"
        let target = try XCTUnwrap(RemoteDestination(origin + stream))
        XCTAssertEqual(target.authority, "desk.example.org:8443")
        XCTAssertEqual(target.hostID, 0)
        XCTAssertEqual(target.appID, UInt32.max)
        #if os(tvOS)
        XCTAssertNil(RemoteDestination(origin + "/remote.html"))
        #else
        XCTAssertNotNil(RemoteDestination(origin + "/remote.html"))
        #endif
        for badOrigin in ["http://desk.example.org", "https://user@desk.example.org",
                          "https://desk.example.org:0", "https://desk.example.org:65536"] {
            XCTAssertNil(RemoteDestination(badOrigin + stream))
        }
        for badPath in ["/", "/remote.html?token=x", "/remote.html#id", "/%72emote.html",
                        "/stream.html", stream + "1", stream + "&token=test", stream + "#id"] {
            XCTAssertNil(RemoteDestination(origin + badPath))
        }
    }
}
#endif
