#if os(iOS) || os(tvOS)
import XCTest
import AVFoundation
#if os(tvOS)
@testable import BluefinTV
#else
@testable import Bluefin
#endif

final class RemoteDestinationTests: XCTestCase {
    func testTapExpiresOneSecondAfterTheLastPictureEvenWhileQueued() {
        XCTAssertFalse(RemoteInputFreshness.allows(lastFrame: nil, now: 10))
        XCTAssertTrue(RemoteInputFreshness.allows(lastFrame: 10, now: 10))
        XCTAssertTrue(RemoteInputFreshness.allows(lastFrame: 10, now: 10.999))
        XCTAssertFalse(RemoteInputFreshness.allows(lastFrame: 10, now: 11))
        XCTAssertFalse(RemoteInputFreshness.allows(lastFrame: 10, now: 15))
        XCTAssertTrue(RemoteInputFreshness.allows(lastFrame: 15, now: 15.1))
        XCTAssertFalse(RemoteInputFreshness.allows(lastFrame: 15, now: 14))
    }

    func testOnlyPicturesMayKeepTheVideoSessionAlive() throws {
        let delta = Data([1,0,0,0,0,0, 0,0,1,0x41,1])
        XCTAssertNil(try RemoteVideoPacket(delta, waitingForKeyframe: true))
        XCTAssertEqual(try RemoteVideoPacket(delta, waitingForKeyframe: false)?.frame, Data([0,0,0,2,0x41,1]))
        let header = Data([1,1,0,0,0,0])
        let parameters = Data([0,0,0,1,0x67,1,2,3, 0,0,1,0x68,1])
        let metadata = header + parameters + Data([0,0,1,6,1])
        for waiting in [true, false] {
            XCTAssertNil(try RemoteVideoPacket(metadata, waitingForKeyframe: waiting))
        }
        let key = header + parameters + Data([0,0,0,1,0x65,1,2])
        let picture = try XCTUnwrap(RemoteVideoPacket(key, waitingForKeyframe: true))
        XCTAssertEqual(picture.frame, Data([0,0,0,3,0x65,1,2]))
        XCTAssertEqual(picture.sps, Data([0x67,1,2,3]))
        XCTAssertEqual(picture.pps, Data([0x68,1]))
        XCTAssertThrowsError(try RemoteVideoPacket(header, waitingForKeyframe: true))
        XCTAssertThrowsError(try RemoteVideoPacket(header + Data(repeating: 1, count: 4_194_305), waitingForKeyframe: true))
        XCTAssertThrowsError(try RemoteVideoPacket(header + Data([0,0,1,0x65,0]), waitingForKeyframe: true))
    }

    func testReviewUsesTheExactAuthorityTheViewerWillOpen() throws {
        let stream = "/stream.html?hostId=1&appId=2"
        let reviewed = try XCTUnwrap(RemoteDestination("https://DESK.Example.org:443" + stream))
        XCTAssertEqual(reviewed.authority, "desk.example.org")
        XCTAssertEqual(reviewed.url.absoluteString, "https://desk.example.org" + stream)
        XCTAssertEqual(RemoteDestination("https://127.0.0.1:8443" + stream)?.authority, "127.0.0.1:8443")
        for host in ["127.1", "010.0.0.1", "0x7f000001", "2130706433", "0x7f.0.0.1",
                     "desk.example.org.", "-desk.example.org", String(repeating: "a", count: 64) + ".example.org"] {
            XCTAssertNil(RemoteDestination("https://" + host + stream), host)
        }
    }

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
