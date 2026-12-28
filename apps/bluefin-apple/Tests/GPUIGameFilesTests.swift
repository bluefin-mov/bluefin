#if os(iOS)
import XCTest
import WebKit
@testable import Bluefin

final class GPUIGameFilesTests: XCTestCase {
    private let base = URL(string:"https://games.example.org/library.bluefin-games")!
    func testSourceAddressAndSameOriginRules() {
        XCTAssertEqual(GPUIGameFileRules.sourceURL("maze.bluefin-level",relativeTo:base)?.host,base.host)
        for address in ["http://games.example.org/g.nes","https://user:pass@games.example.org/g.nes","https://games.example.org/g.nes?token=x","https://games.example.org/g.nes#x","https://evil.example.org/g.nes","https://games.example.org:444/g.nes","https://games.example.org/a\\b"] {
            XCTAssertNil(GPUIGameFileRules.sourceURL(address,relativeTo:base),address)
        }
    }
    func testGameFormatsAndBounds() throws {
        for (ext,kind,limit) in [("ch8","chip",3584),("sc8","schip",3584),("sch8","schip",3584),("nes","nes",2097168),("gb","handheld",8388608),("gbc","handheld",8388608),("sms","sms",4194304),("gg","gamegear",4194304),("sg","sg1000",4194304),("SG1000","sg1000",4194304),("pce","pce",4194304),("bluefin-level","level",4096)] {
            let data = try JSONSerialization.data(withJSONObject:["version":1,"games":[["title":"Example","url":"game."+ext,"sha256":String(repeating:"0",count:64)]]])
            let record = try XCTUnwrap(GPUIGameFileRules.records(data,base:base).first)
            XCTAssertEqual(record.kind,kind); XCTAssertEqual(record.limit,limit)
        }
    }
    func testManifestRejectsProgramsForeignHostsAndIncorrectDigests() throws {
        for record in [
            ["title":"Example","url":"game.exe","sha256":String(repeating:"0",count:64)],
            ["title":"Example","url":"https://other.example.org/game.nes","sha256":String(repeating:"0",count:64)],
            ["title":"Example","url":"game.nes","sha256":"deadbeef"],
            ["title":"Example\n","url":"game.nes","sha256":String(repeating:"0",count:64)],
            ["title":"Example","url":"game.nes","sha256":String(repeating:"0",count:64),"script":"run()"]
        ] {
            let data = try JSONSerialization.data(withJSONObject:["version":1,"games":[record]])
            XCTAssertThrowsError(try GPUIGameFileRules.records(data,base:base))
        }
        XCTAssertThrowsError(try GPUIGameFileRules.records(Data(#"{"version":true,"games":[]}"#.utf8),base:base))
        XCTAssertThrowsError(try GPUIGameFileRules.records(Data(repeating:32,count:65537),base:base))
    }
    func testShareRequiresAnEntirePlayableMaze() throws {
        let good: [String:Any] = ["version":1,"kind":"bluefin-maze","title":"Pier walk","rows":["S*E#####","########","########","########","########","########","########","########"]]
        let encode: ([String:Any]) throws -> String = { String(decoding:try JSONSerialization.data(withJSONObject:$0),as:UTF8.self) }
        XCTAssertNotNil(GPUIGameFileRules.level(try encode(good)))
        var invalid = good
        invalid["rows"] = ["S#E#####","########","########","########","########","########","########","*#######"]
        XCTAssertNil(GPUIGameFileRules.level(try encode(invalid)))
        invalid = good; invalid["script"] = "run()"
        XCTAssertNil(GPUIGameFileRules.level(try encode(invalid)))
        invalid = good; invalid["version"] = true
        XCTAssertNil(GPUIGameFileRules.level(try encode(invalid)))
    }
    func testSixFieldProgressAndLegacyMigration() throws {
        let maze: [String:Any] = ["version":1,"kind":"bluefin-maze","title":"Saved maze","rows":["S*E#####","########","########","########","########","########","########","########"]]
        let encoded = String(decoding:try JSONSerialization.data(withJSONObject:maze),as:UTF8.self)
        let links = (0..<16).map { "https://games.example.org/" + String(repeating:"a",count:1000) + String($0) }
        let fields: [Any] = [NSNull(),37,11,encoded,Array(repeating:encoded,count:24),links]
        let data = try JSONSerialization.data(withJSONObject:fields)
        XCTAssertGreaterThan(data.count,12288)
        XCTAssertTrue(GPUIGameFileRules.progress(String(decoding:data,as:UTF8.self)))
        XCTAssertTrue(GPUIGameFileRules.progress("[null,37]"))
        XCTAssertTrue(GPUIGameFileRules.progress("[null,37,11]"))
        var draft = maze; draft["rows"] = Array(repeating:"########",count:8)
        let unfinished = String(decoding:try JSONSerialization.data(withJSONObject:draft),as:UTF8.self)
        let draftOnly: [Any] = [NSNull(),0,0,unfinished,[],[]]
        XCTAssertTrue(GPUIGameFileRules.progress(String(decoding:try JSONSerialization.data(withJSONObject:draftOnly),as:UTF8.self)))
        var invalid = fields; invalid[4] = [unfinished]
        XCTAssertFalse(GPUIGameFileRules.progress(String(decoding:try JSONSerialization.data(withJSONObject:invalid),as:UTF8.self)))
        invalid = fields; invalid[5] = links + ["https://other.example.org/games"]
        XCTAssertFalse(GPUIGameFileRules.progress(String(decoding:try JSONSerialization.data(withJSONObject:invalid),as:UTF8.self)))
        invalid = fields; invalid[5] = ["https://user:secret@games.example.org/library"]
        XCTAssertFalse(GPUIGameFileRules.progress(String(decoding:try JSONSerialization.data(withJSONObject:invalid),as:UTF8.self)))
        for bad in ["[null,true]","[null,-1]","[null,4294967296]","[null,0,0,{},[],[]]","[null,0,0,\"\",[],[],7]"] {
            XCTAssertFalse(GPUIGameFileRules.progress(bad))
        }
    }

    func testAutomaticPreferencesValidateWithoutGrantingPermission() throws {
        let address = "https://games.example.org/library.bluefin-games"
        let encode: ([Any]) throws -> String = { values in
            String(decoding:try JSONSerialization.data(withJSONObject:[NSNull(),0,0,"",[],values]),as:UTF8.self)
        }
        XCTAssertTrue(GPUIGameFileRules.progress(try encode([address,["address":address,"automatic":true]])))
        for invalid: [Any] in [
            [["address":address,"automatic":1]],
            [["address":address,"automatic":false]],
            [["address":address,"automatic":"true"]],
            [["address":address]],
            [["automatic":true]],
            [["address":address,"automatic":true,"grant":true]],
            [["address":"http://games.example.org/games","automatic":true]],
            [["address":"https://user:secret@games.example.org/games","automatic":true]],
            [["address":address+"?token=secret","automatic":true]],
            [NSNull()], [7], Array(repeating:address,count:17)
        ] {
            XCTAssertFalse(GPUIGameFileRules.progress(try encode(invalid)))
        }
    }

    @MainActor func testSyncApprovalIsLocalExactAndRevocable() throws {
        let suite = "bluefin.sync.tests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName:suite))
        defer { defaults.removePersistentDomain(forName:suite) }
        let grants = GPUIGameSyncGrants(defaults:defaults)
        let address = "https://games.example.org/one.bluefin-games"
        XCTAssertFalse(grants.permits(address))
        XCTAssertFalse(grants.approve("http://games.example.org/one.bluefin-games"))
        XCTAssertTrue(grants.approve(address))
        XCTAssertTrue(grants.approve(address))
        XCTAssertTrue(GPUIGameSyncGrants(defaults:defaults).permits(address))
        XCTAssertFalse(grants.permits("https://games.example.org/two.bluefin-games"))
        XCTAssertFalse(grants.permits("https://GAMES.example.org/one.bluefin-games"))
        let stored = try XCTUnwrap(defaults.array(forKey:"bluefin.gpui.gameSourceSync.v1") as? [String])
        XCTAssertEqual(stored.count,1)
        XCTAssertEqual(stored[0].count,64)
        XCTAssertFalse(stored.joined().contains(address))
        for i in 1..<16 { XCTAssertTrue(grants.approve("https://games.example.org/\(i)")) }
        XCTAssertFalse(grants.approve("https://games.example.org/seventeenth"))
        grants.revoke(address)
        XCTAssertFalse(GPUIGameSyncGrants(defaults:defaults).permits(address))
        XCTAssertTrue(grants.approve("https://games.example.org/seventeenth"))
        defaults.set([address],forKey:"bluefin.gpui.gameSourceSync.v1")
        XCTAssertFalse(grants.permits(address))
        defaults.set(["address":address,"automatic":true],forKey:"bluefin.gpui.gameSourceSync.v1")
        XCTAssertFalse(grants.permits(address))
    }

    @MainActor func testAutomaticBridgeFailsClosedWithoutNativeGrant() {
        let receiver = GPUIGameFiles()
        let web = WKWebView()
        let address = "https://unapproved.example.org/" + UUID().uuidString
        let inputs: [[String:Any]] = [
            ["op":"sync","address":address],
            ["op":"sync","address":address,"revision":String(repeating:"0",count:64)],
            ["op":"sync","address":address,"revision":String(repeating:"A",count:64)],
            ["op":"sync","address":address,"revision":false],
            ["op":"sync","address":address,"revision":"short"],
            ["op":"allowSync"],
            ["op":"stopSync","address":address,"revision":String(repeating:"0",count:64)],
            ["op":"source","address":address,"revision":String(repeating:"0",count:64)],
            ["op":"sync","address":address,"script":"run()"],
            ["op":"sync","address":address+"#fragment"]
        ]
        for input in inputs {
            var calls = 0
            receiver.receive(input,view:web) { value,error in
                calls += 1
                XCTAssertNil(value)
                XCTAssertNotNil(error)
            }
            XCTAssertEqual(calls,1)
        }
        var stopped = false
        receiver.receive(["op":"stopSync","address":address],view:web) { value,error in
            XCTAssertNil(error)
            XCTAssertEqual((value as? [String:Bool])?["approved"],true)
            stopped = true
        }
        XCTAssertTrue(stopped)
    }

}
#endif
